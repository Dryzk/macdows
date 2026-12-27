//! A fresh Noise session for each connection. Both people compare the same
//! transcript fingerprint and approve before either side can send input or video.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const PORT: u16 = 45967;
const PROBE: &[u8] = b"macdows/discover/1";
const ANSWER: &[u8] = b"macdows/mac/1";
const LIMIT: usize = 2_000_000;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Cipher = Arc<Mutex<snow::TransportState>>;
type Slot<T> = Arc<Mutex<Option<T>>>;
pub type Video = Slot<(u64, Vec<u8>)>;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Input {
    Text(String),
    Key(String, bool, bool, bool),
    Button(u8, bool),
    Scroll(i32),
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum Msg {
    Approve,
    Ping,
    Ready(bool),
    Layout(bool),
    Enter(u16),
    Granted,
    Return(u16),
    Leave,
    Move(i32, i32),
    Action(Input),
    Share(u64, String),
    End(u64),
    Close(u64),
    Point(u64, u16, u16, Option<Input>),
    Note(String),
}

fn networks() -> Vec<if_addrs::Ifv4Addr> {
    let mut nets: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| {
            let up = i.is_oper_up();
            let if_addrs::IfAddr::V4(a) = i.addr else {
                return None;
            };
            if !lan(a.ip) || i.is_p2p || a.prefixlen >= 31 {
                return None;
            }
            let name = i.name.to_lowercase();
            let virtual_device = ["vmware", "vethernet", "virtualbox", "docker"]
                .iter()
                .any(|v| name.contains(v));
            Some((
                (
                    !up,
                    a.ip.is_link_local(),
                    virtual_device,
                    a.ip.octets()[3] == 1,
                ),
                a,
            ))
        })
        .collect();
    nets.sort_by_key(|e| e.0);
    nets.into_iter().map(|e| e.1).collect()
}
pub fn local_ip() -> String {
    networks()
        .first()
        .map(|a| a.ip.to_string())
        .unwrap_or_else(|| "未接入局域网".to_owned())
}
pub fn lan(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}
pub fn discover() -> Receiver<Ipv4Addr> {
    let (tx, rx) = mpsc::sync_channel(8);
    thread::spawn(move || {
        if cfg!(target_os = "macos") {
            let Ok(s) = UdpSocket::bind(("0.0.0.0", PORT)) else {
                return;
            };
            let mut buf = [0; 64];
            while let Ok((n, SocketAddr::V4(addr))) = s.recv_from(&mut buf) {
                if lan(*addr.ip()) && &buf[..n] == PROBE {
                    let _ = s.send_to(ANSWER, addr);
                }
            }
        } else {
            let Ok(s) = UdpSocket::bind("0.0.0.0:0") else {
                return;
            };
            let _ = s.set_broadcast(true);
            let _ = s.set_read_timeout(Some(Duration::from_millis(1200)));
            let mut buf = [0; 64];
            loop {
                for dest in networks().iter().filter_map(|n| n.broadcast) {
                    let _ = s.send_to(PROBE, (dest, PORT));
                }
                let start = Instant::now();
                while start.elapsed() < Duration::from_secs(1) {
                    let Ok((n, SocketAddr::V4(addr))) = s.recv_from(&mut buf) else {
                        break;
                    };
                    if lan(*addr.ip()) && addr.port() == PORT && &buf[..n] == ANSWER {
                        let _ = tx.try_send(*addr.ip());
                    }
                }
                thread::sleep(Duration::from_secs(2));
            }
        }
    });
    rx
}

pub fn listen() -> io::Result<Receiver<std::result::Result<Link, String>>> {
    let sock = TcpListener::bind(("0.0.0.0", PORT))?;
    let (tx, rx) = mpsc::sync_channel(0);
    thread::spawn(move || {
        for stream in sock.incoming().flatten() {
            let Ok(SocketAddr::V4(peer)) = stream.peer_addr() else {
                continue;
            };
            if !lan(*peer.ip()) {
                continue;
            }
            let result = Link::open(stream, false)
                .map_err(|_| "无法建立连接，请在另一端重新发起配对".into());
            if tx.send(result).is_err() {
                break;
            }
        }
    });
    Ok(rx)
}
pub fn dial(ip: Ipv4Addr) -> Receiver<std::result::Result<Link, String>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let result = TcpStream::connect_timeout(&(ip, PORT).into(), Duration::from_secs(4))
            .map_err(|_| "连接失败，请检查 Mac 地址、局域网和防火墙".to_string())
            .and_then(|s| {
                Link::open(s, true).map_err(|_| "配对失败，请在 Mac 端检查是否已有连接".into())
            });
        let _ = tx.send(result);
    });
    rx
}
fn write_block(s: &mut TcpStream, bytes: &[u8]) -> Result<()> {
    s.write_all(&u16::try_from(bytes.len())?.to_be_bytes())?;
    s.write_all(bytes)?;
    Ok(())
}
fn read_block(s: &mut TcpStream) -> Result<Vec<u8>> {
    let mut header = [0; 2];
    s.read_exact(&mut header)?;
    let mut b = vec![0; u16::from_be_bytes(header) as usize];
    s.read_exact(&mut b)?;
    Ok(b)
}

fn handshake(s: &mut TcpStream, initiator: bool) -> Result<(String, Cipher)> {
    let builder = snow::Builder::new("Noise_NN_25519_ChaChaPoly_BLAKE2s".parse()?)
        .prologue(b"macdows-pair-v1")?;
    let mut h = if initiator {
        builder.build_initiator()?
    } else {
        builder.build_responder()?
    };
    let mut buf = [0; 1024];
    while !h.is_handshake_finished() {
        if h.is_my_turn() {
            let n = h.write_message(&[], &mut buf)?;
            write_block(s, &buf[..n])?;
        } else if h.read_message(&read_block(s)?, &mut buf)? != 0 {
            return Err("unexpected handshake payload".into());
        }
    }
    let code = h.get_handshake_hash()[..8]
        .chunks(2)
        .map(|x| format!("{:02X}{:02X}", x[0], x[1]))
        .collect::<Vec<_>>()
        .join("  ");
    Ok((code, Arc::new(Mutex::new(h.into_transport_mode()?))))
}
fn send_packet(s: &mut TcpStream, c: &Cipher, bytes: &[u8]) -> Result<()> {
    let mut out = vec![0; 65535];
    let mut b = Vec::with_capacity(60001);
    for (index, chunk) in bytes.chunks(60000).enumerate() {
        b.clear();
        b.push(u8::from((index + 1) * 60000 >= bytes.len()));
        b.extend_from_slice(chunk);
        let n = c.lock().unwrap().write_message(&b, &mut out)?;
        write_block(s, &out[..n])?;
    }
    Ok(())
}
fn receive_packet(s: &mut TcpStream, c: &Cipher, max: usize) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    let mut msg = vec![0; 65535];
    loop {
        let raw = read_block(s)?;
        let n = c.lock().unwrap().read_message(&raw, &mut msg)?;
        if !(2..=60001).contains(&n) || n - 1 + b.len() > max || msg[0] > 1 {
            return Err("invalid packet".into());
        }
        b.extend_from_slice(&msg[1..n]);
        if msg[0] == 1 {
            return Ok(b);
        }
        if n != 60001 {
            return Err("short fragment".into());
        }
    }
}

pub struct Link {
    pub ip: String,
    pub code: String,
    pub rx: Receiver<Msg>,
    tx: SyncSender<Msg>,
    pub sent: bool,
    pub agreed: bool,
    trusted: Arc<AtomicBool>,
    pub incoming: Video,
    pub outgoing: Video,
    socket: TcpStream,
}
impl Link {
    fn open(mut socket: TcpStream, initiator: bool) -> Result<Self> {
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        socket.set_write_timeout(Some(Duration::from_secs(3)))?;
        socket.set_nodelay(true)?;
        let (code, c) = handshake(&mut socket, initiator)?;
        let (tx, commands) = mpsc::sync_channel(192);
        let (events, rx) = mpsc::sync_channel(192);
        let trusted = Arc::new(AtomicBool::new(false));
        let (incoming, outgoing) = (Video::default(), Video::default());
        let link = Self {
            ip: socket.peer_addr()?.ip().to_string(),
            socket: socket.try_clone()?,
            code,
            tx,
            rx,
            sent: false,
            agreed: false,
            trusted: trusted.clone(),
            incoming: incoming.clone(),
            outgoing: outgoing.clone(),
        };
        let mut writer = socket.try_clone()?;
        let cipher = c.clone();
        thread::spawn(move || {
            let mut last = Instant::now();
            loop {
                let packet = match commands.recv_timeout(Duration::from_millis(9)) {
                    Ok(m) => serde_json::to_vec(&m).unwrap(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => {
                        if let Some((id, jpeg)) = outgoing.lock().unwrap().take() {
                            let mut b = vec![0];
                            b.extend_from_slice(&id.to_be_bytes());
                            b.extend(jpeg);
                            b
                        } else if last.elapsed() > Duration::from_secs(1) {
                            serde_json::to_vec(&Msg::Ping).unwrap()
                        } else {
                            continue;
                        }
                    }
                };
                if packet.len() > LIMIT || send_packet(&mut writer, &cipher, &packet).is_err() {
                    break;
                }
                last = Instant::now();
            }
            let _ = writer.shutdown(Shutdown::Both);
        });
        thread::spawn(move || {
            let started = Instant::now();
            let mut peer_approved = false;
            loop {
                let ready = peer_approved && trusted.load(Ordering::Acquire);
                if !ready && started.elapsed() > Duration::from_secs(120) {
                    break;
                }
                // Local approval can change while read_exact is waiting for a packet.
                let Ok(b) =
                    receive_packet(&mut socket, &c, if peer_approved { LIMIT } else { 4096 })
                else {
                    break;
                };
                if b[0] == 0 && b.len() > 9 && peer_approved && trusted.load(Ordering::Acquire) {
                    *incoming.lock().unwrap() = Some((
                        u64::from_be_bytes(b[1..9].try_into().unwrap()),
                        b[9..].to_vec(),
                    ));
                } else {
                    if b.len() > 8192 {
                        break;
                    }
                    let Ok(m) = serde_json::from_slice::<Msg>(&b) else {
                        break;
                    };
                    match m {
                        Msg::Ping => continue,
                        Msg::Approve if !peer_approved => peer_approved = true,
                        Msg::Approve => break,
                        _ if !peer_approved || !trusted.load(Ordering::Acquire) => break,
                        _ => {}
                    }
                    if events.try_send(m).is_err() {
                        break;
                    }
                }
            }
            let _ = socket.shutdown(Shutdown::Both);
        });
        Ok(link)
    }
    pub fn paired(&self) -> bool {
        self.sent && self.agreed
    }
    pub fn approve(&mut self) {
        if !self.sent {
            self.sent = true;
            self.trusted.store(true, Ordering::Release);
            if self.tx.try_send(Msg::Approve).is_err() {
                let _ = self.socket.shutdown(Shutdown::Both);
            }
        }
    }
    pub fn send(&self, m: Msg) {
        if self.paired() && self.tx.try_send(m).is_err() {
            let _ = self.socket.shutdown(Shutdown::Both);
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // This opt-in LAN test has no access to the desktop or input device.
    #[test]
    #[ignore = "run on two test machines simultaneously"]
    fn lan_roundtrip() {
        let timeout = Duration::from_secs(18);
        let discovery = discover();
        eprintln!("local {}", local_ip());
        let mut peer = if cfg!(target_os = "macos") {
            listen().unwrap().recv_timeout(timeout).unwrap().unwrap()
        } else {
            let addr: Ipv4Addr = std::env::var("MACDOWS_TEST_IP").unwrap().parse().unwrap();
            assert!(lan(addr));
            let found = discovery.recv_timeout(Duration::from_secs(5)).ok();
            eprintln!("discovery {found:?}");
            dial(addr).recv_timeout(timeout).unwrap().unwrap()
        };
        eprintln!("test connection {} / {}", peer.ip, peer.code);
        peer.approve();
        assert_eq!(peer.rx.recv_timeout(timeout).unwrap(), Msg::Approve);
        peer.agreed = true;
        let start = Instant::now();
        let width = if cfg!(windows) { 1280 } else { 1024 };
        let pic = image::RgbImage::from_fn(width, 720, |x, y| {
            image::Rgb([x as u8, y as u8, (x * y) as u8])
        });
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 77)
            .encode_image(&pic)
            .unwrap();
        let n = jpeg.len();
        *peer.outgoing.lock().unwrap() = Some((44, jpeg));
        peer.send(Msg::Action(Input::Text("测试".into())));
        assert_eq!(
            peer.rx.recv_timeout(timeout).unwrap(),
            Msg::Action(Input::Text("测试".into()))
        );
        loop {
            if let Some((id, bytes)) = peer.incoming.lock().unwrap().take() {
                assert_eq!(id, 44);
                let view = crate::share::decode(&bytes).unwrap();
                assert_eq!(view.size, [if cfg!(windows) { 1024 } else { 1280 }, 720]);
                eprintln!(
                    "sent {n}, received {} in {:?}",
                    bytes.len(),
                    start.elapsed()
                );
                break;
            }
            assert!(start.elapsed() < timeout);
            thread::sleep(Duration::from_millis(5));
        }
        // Confirm delivery before either test thread drops its live connection.
        if cfg!(windows) {
            peer.send(Msg::End(44));
            assert_eq!(peer.rx.recv_timeout(timeout).unwrap(), Msg::Close(44));
        } else {
            assert_eq!(peer.rx.recv_timeout(timeout).unwrap(), Msg::End(44));
            peer.send(Msg::Close(44));
            assert!(matches!(
                peer.rx.recv_timeout(timeout),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ));
        }
    }
    #[test]
    fn pairing_and_large_frame() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = thread::spawn(move || Link::open(listener.accept().unwrap().0, false).unwrap());
        let mut a = Link::open(TcpStream::connect(addr).unwrap(), true).unwrap();
        let mut b = peer.join().unwrap();
        verify(&mut a, &mut b);
    }
    fn verify(a: &mut Link, b: &mut Link) {
        let wait = Duration::from_secs(3);
        assert_eq!(a.code, b.code);
        a.send(Msg::Enter(42));
        a.approve();
        assert_eq!(b.rx.recv_timeout(wait).unwrap(), Msg::Approve);
        b.agreed = true;
        assert!(!b.paired());
        b.approve();
        assert_eq!(a.rx.recv_timeout(wait).unwrap(), Msg::Approve);
        a.agreed = true;
        b.send(Msg::Move(10, 22));
        assert_eq!(a.rx.recv_timeout(wait).unwrap(), Msg::Move(10, 22));
        *a.outgoing.lock().unwrap() = Some((7, vec![5; 150000]));
        let now = Instant::now();
        while a.paired() && now.elapsed() < wait && b.incoming.lock().unwrap().is_none() {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            b.incoming.lock().unwrap().take().unwrap(),
            (7, vec![5; 150000])
        );
        drop(a.socket.shutdown(Shutdown::Both));
        assert!(matches!(
            b.rx.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}
