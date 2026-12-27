//! A fresh Noise session for each connection. Both people compare the same
//! transcript fingerprint and approve before either side can send input or video.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(not(test))]
const PORT: u16 = 45967;
#[cfg(test)]
const PORT: u16 = 45969;
const PROBE: &[u8] = b"macdows/discover/2";
const ANSWER: &[u8] = b"macdows/mac/2";
const FRAGMENT: usize = 16 * 1024;
const CONTROL: u8 = 1;
const START: u8 = 2;
const MORE: u8 = 3;
const END: u8 = 4;
const ACK: u8 = 5;
const FINISH: u8 = 6;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Cipher = Arc<Mutex<snow::TransportState>>;

use crate::media::{Decoder, Frame, MAX_BODY};
use macdows_core::{Edge, Grab, Point, Rect, Screen};
use std::collections::VecDeque;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Text(String),
    Key(u16, u8),
    Button(u8, bool),
    Scroll(i32, i32),
}
impl Input {
    pub fn valid(&self) -> bool {
        match self {
            Self::Text(t) => !t.contains('\0') && t.len() <= 1024,
            Self::Key(k, m) => *m < 16 && matches!(*k,65..=90|264|265|269|289..=296|302|368..=379),
            Self::Button(n, _) => *n <= 2,
            Self::Scroll(y, x) => y.unsigned_abs() <= 3840 && x.unsigned_abs() <= 3840,
        }
    }
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub mac: Edge,
    pub revision: u64,
}
impl Layout {
    pub fn local(self, is_mac: bool) -> Edge {
        if is_mac {
            self.mac.opposite()
        } else {
            self.mac
        }
    }
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carry {
    pub id: u64,
    pub here: Grab,
    pub there: Grab,
}
impl Carry {
    pub fn reversed(self) -> Self {
        Self {
            here: self.there,
            there: self.here,
            ..self
        }
    }
    pub fn valid(self) -> bool {
        self.id != 0 && self.here.valid() && self.there.valid()
    }
}
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    Slice,
    Park,
    Drop,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    Approve,
    Ping,
    Ready {
        screen: Screen,
        access: bool,
        video: bool,
        layout: Layout,
    },
    Layout(Layout),
    Enter {
        seq: u64,
        point: Point,
        carry: Option<Carry>,
    },
    Granted(u64),
    Leave(u64),
    Move(u64, Point),
    Action(u64, Input),
    Exit {
        seq: u64,
        point: Point,
        held: bool,
    },
    Returned(u64, Option<Carry>),
    Reclaim(u64, Point),
    Offer {
        id: u64,
        title: String,
        source: Rect,
    },
    Place(u64, Rect, Aspect),
    Presented(u64),
    Size(u64, i32, i32),
    End(u64),
    Point(u64, u16, u16, Option<Input>),
    Resize(u64, i32, i32),
    Unavailable(u64),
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

fn handshake(s: &mut TcpStream, initiator: bool, context: &[u8]) -> Result<(String, Cipher)> {
    let builder =
        snow::Builder::new("Noise_NN_25519_ChaChaPoly_BLAKE2s".parse()?).prologue(context)?;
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

enum Out {
    Command(Msg),
    Frame(u64, Vec<u8>),
    Credit,
}
type Incoming = Arc<Mutex<Option<(u64, Frame)>>>;
#[derive(Clone)]
pub struct Video {
    pending: Arc<AtomicUsize>,
    queue: SyncSender<Out>,
}
fn change_credits(pending: &AtomicUsize, delta: isize) -> bool {
    let mut n = pending.load(Ordering::Acquire);
    loop {
        let Some(next) = n.checked_add_signed(delta).filter(|x| *x <= 2) else {
            return false;
        };
        match pending.compare_exchange_weak(n, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(v) => n = v,
        }
    }
}
impl Video {
    pub fn ready(&self) -> bool {
        self.pending.load(Ordering::Acquire) < 2
    }
    pub fn push(&self, id: u64, packet: Vec<u8>) -> bool {
        if packet.is_empty() || packet.len() > MAX_BODY || id == 0 {
            return false;
        }
        if !change_credits(&self.pending, 1) {
            return false;
        }
        if self.queue.try_send(Out::Frame(id, packet)).is_err() {
            self.pending.fetch_sub(1, Ordering::AcqRel);
            return false;
        }
        true
    }
}

struct FrameWrite {
    data: Vec<u8>,
    offset: usize,
}
fn send_record(s: &mut TcpStream, c: &Cipher, buf: &mut [u8], bytes: &[u8]) -> Result<()> {
    let n = c.lock().unwrap().write_message(bytes, &mut buf[2..])?;
    buf[..2].copy_from_slice(&(n as u16).to_be_bytes());
    s.write_all(&buf[..2 + n])?;
    Ok(())
}
fn write_loop(s: &mut TcpStream, cipher: &Cipher, commands: Receiver<Out>) -> Result<()> {
    let mut frames: VecDeque<FrameWrite> = VecDeque::new();
    let mut out = vec![0; FRAGMENT + 64];
    let mut plain = Vec::with_capacity(FRAGMENT + 1);
    let mut last = Instant::now();
    loop {
        // Priority for mouse and window positions without starving the picture.
        for i in 0..32 {
            let m = if i == 0 && frames.is_empty() {
                match commands.recv_timeout(Duration::from_millis(500)) {
                    Ok(m) => m,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(_) if last.elapsed() >= Duration::from_millis(450) => {
                        Out::Command(Msg::Ping)
                    }
                    Err(_) => continue,
                }
            } else {
                match commands.try_recv() {
                    Ok(m) => m,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                    Err(_) => break,
                }
            };
            plain.clear();
            match m {
                Out::Command(m) => {
                    plain.push(CONTROL);
                    serde_json::to_writer(&mut plain, &m)?;
                }
                Out::Credit => plain.push(ACK),
                Out::Frame(id, data) => {
                    let mut packet = Vec::with_capacity(data.len() + 8);
                    packet.extend_from_slice(&id.to_be_bytes());
                    packet.extend_from_slice(&data);
                    frames.push_back(FrameWrite {
                        data: packet,
                        offset: 0,
                    });
                    continue;
                }
            }
            if plain.len() > 8192 {
                return Err("oversized event".into());
            }
            send_record(s, cipher, &mut out, &plain)?;
            last = Instant::now();
        }
        if let Some(frame) = frames.front_mut() {
            let end = (frame.offset + FRAGMENT).min(frame.data.len());
            let done = end == frame.data.len();
            let kind = match (frame.offset == 0, done) {
                (true, true) => FINISH,
                (true, false) => START,
                (false, true) => END,
                _ => MORE,
            };
            plain.clear();
            plain.push(kind);
            plain.extend_from_slice(&frame.data[frame.offset..end]);
            send_record(s, cipher, &mut out, &plain)?;
            last = Instant::now();
            frame.offset = end;
            if done {
                frames.pop_front();
            }
        }
    }
}
struct ReceiverState {
    events: SyncSender<Msg>,
    video: SyncSender<(u64, Vec<u8>)>,
    approved: Arc<AtomicBool>,
    pending: Arc<AtomicUsize>,
}
impl ReceiverState {
    fn read_loop(self, s: &mut TcpStream, c: &Cipher) -> Result<()> {
        let started = Instant::now();
        let mut peer = false;
        let mut fragments = vec![];
        let mut bytes = vec![0; FRAGMENT + 64];
        let mut plain = vec![0; FRAGMENT + 64];
        loop {
            if !(peer && self.approved.load(Ordering::Acquire))
                && started.elapsed() > Duration::from_secs(120)
            {
                return Err("pairing expired".into());
            }
            let mut len = [0; 2];
            s.read_exact(&mut len)?;
            let n = u16::from_be_bytes(len) as usize;
            if n > bytes.len() || n <= 16 {
                return Err("invalid record length".into());
            }
            s.read_exact(&mut bytes[..n])?;
            let count = c.lock().unwrap().read_message(&bytes[..n], &mut plain)?;
            let Some((&kind, data)) = plain[..count].split_first() else {
                return Err("empty packet".into());
            };
            let ready = peer && self.approved.load(Ordering::Acquire);
            match kind {
                CONTROL if count <= 8192 => {
                    let m = serde_json::from_slice::<Msg>(data)?;
                    match m {
                        Msg::Ping => continue,
                        Msg::Approve if !peer => peer = true,
                        Msg::Approve => return Err("unexpected approval".into()),
                        _ if !ready => return Err("unpaired".into()),
                        _ => {}
                    }
                    self.events.try_send(m)?;
                }
                ACK if ready && data.is_empty() => {
                    if !change_credits(&self.pending, -1) {
                        return Err("unexpected acknowledgement".into());
                    }
                }
                START | MORE | END | FINISH if ready => {
                    if fragments.is_empty() != matches!(kind, START | FINISH)
                        || data.is_empty()
                        || data.len() > FRAGMENT
                        || matches!(kind, START | MORE) && data.len() != FRAGMENT
                        || fragments.len() + data.len() > 8 + MAX_BODY
                    {
                        return Err("invalid frame".into());
                    }
                    fragments.extend_from_slice(data);
                    if matches!(kind, FINISH | END) {
                        if fragments.len() <= 8 {
                            return Err("truncated frame".into());
                        }
                        let id = u64::from_be_bytes(fragments[..8].try_into()?);
                        if id == 0 {
                            return Err("invalid source".into());
                        }
                        self.video.try_send((id, fragments.split_off(8)))?;
                        fragments.clear();
                    }
                }
                _ => return Err("unexpected packet".into()),
            }
        }
    }
}
pub struct Link {
    pub ip: String,
    pub code: String,
    pub rx: Receiver<Msg>,
    pub sent: bool,
    pub agreed: bool,
    approved: Arc<AtomicBool>,
    pub incoming: Incoming,
    pub video: Video,
    socket: TcpStream,
}
impl Link {
    fn open(socket: TcpStream, initiator: bool) -> Result<Self> {
        Self::open_with_context(socket, initiator, b"macdows-pair-v2")
    }
    pub(crate) fn open_with_context(
        mut socket: TcpStream,
        initiator: bool,
        context: &[u8],
    ) -> Result<Self> {
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
        socket.set_nodelay(true)?;
        let (code, c) = handshake(&mut socket, initiator, context)?;
        let (queue, commands) = mpsc::sync_channel(512);
        let (events, rx) = mpsc::sync_channel(512);
        let (video, frames) = mpsc::sync_channel::<(u64, Vec<u8>)>(2);
        let approved = Arc::new(AtomicBool::new(false));
        let incoming = Incoming::default();
        let pending = Arc::new(AtomicUsize::new(0));
        let mut writer = socket.try_clone()?;
        let decode_socket = socket.try_clone()?;
        let link = Self {
            ip: socket.peer_addr()?.ip().to_string(),
            socket: socket.try_clone()?,
            code,
            rx,
            sent: false,
            agreed: false,
            approved: approved.clone(),
            incoming: incoming.clone(),
            video: Video {
                queue: queue.clone(),
                pending: pending.clone(),
            },
        };
        let cipher = c.clone();
        thread::spawn(move || {
            let _ = write_loop(&mut writer, &cipher, commands);
            let _ = writer.shutdown(Shutdown::Both);
        });
        thread::spawn(move || {
            let mut decoder = Decoder::default();
            let mut stream = 0;
            while let Ok((id, packet)) = frames.recv() {
                if id != stream {
                    decoder = Decoder::default();
                    stream = id;
                }
                let Some(frame) = decoder.decode(&packet) else {
                    break;
                };
                *incoming.lock().unwrap() = Some((id, frame));
                if queue.try_send(Out::Credit).is_err() {
                    break;
                }
            }
            let _ = decode_socket.shutdown(Shutdown::Both);
        });
        thread::spawn(move || {
            let state = ReceiverState {
                events,
                video,
                approved,
                pending,
            };
            let _ = state.read_loop(&mut socket, &c);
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
            self.approved.store(true, Ordering::Release);
            self.dispatch(Msg::Approve);
        }
    }
    fn dispatch(&self, m: Msg) {
        if self.video.queue.try_send(Out::Command(m)).is_err() {
            let _ = self.socket.shutdown(Shutdown::Both);
        }
    }
    pub fn send(&self, m: Msg) {
        if self.paired() {
            self.dispatch(m);
        }
    }
    pub fn take_frame(&self) -> Option<(u64, Frame)> {
        self.incoming.lock().unwrap().take()
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.socket.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{media::Encoder, native::Shot};
    const WAIT: Duration = Duration::from_secs(5);
    pub fn pair() -> (Link, Link) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let peer = thread::spawn(move || Link::open(listener.accept().unwrap().0, false).unwrap());
        let a = Link::open(TcpStream::connect(addr).unwrap(), true).unwrap();
        let b = peer.join().unwrap();
        assert_eq!(a.code, b.code);
        (a, b)
    }
    pub fn paired() -> (Link, Link) {
        let (mut a, mut b) = pair();
        a.approve();
        b.approve();
        assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
        a.agreed = true;
        assert_eq!(b.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
        b.agreed = true;
        (a, b)
    }
    #[test]
    fn requires_both_approvals() {
        let (mut a, mut b) = pair();
        a.send(Msg::Leave(5));
        a.approve();
        assert_eq!(b.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
        b.agreed = true;
        b.send(Msg::Leave(6));
        b.approve();
        assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
        a.agreed = true;
        b.send(Msg::Leave(7));
        assert_eq!(a.rx.recv_timeout(WAIT).unwrap(), Msg::Leave(7));
        drop(a);
        assert!(matches!(
            b.rx.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
    #[test]
    fn blocks_untrusted_data_before_approval() {
        let (a, b) = pair();
        a.dispatch(Msg::Action(5, Input::Text("not approved".into())));
        assert!(matches!(
            b.rx.recv_timeout(WAIT),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
    fn image(w: usize, h: usize, seed: usize) -> Vec<u8> {
        let mut v = vec![0; w * h * 4];
        for (i, p) in v.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = i % w;
            let y = (i / w) + seed;
            let color = if y % 50 < 3 {
                [72, 88, 183, 255]
            } else if x < 90 {
                [13, 26, 48, 255]
            } else if y % 35 < 16 && x % 13 < 9 {
                [52, 46, 28, 255]
            } else {
                [255, 255, 255, 255]
            };
            p.copy_from_slice(&color);
        }
        v
    }
    #[test]
    fn interleaves_small_commands_and_full_images() {
        let (a, b) = paired();
        let (w, h) = (1440, 840);
        let source = image(w, h, 2);
        let mut enc = Encoder::default();
        let frame = enc
            .encode(&Shot {
                bytes: &source,
                w,
                h,
                stride: w * 4,
            })
            .unwrap()
            .unwrap();
        assert!(frame.len() > FRAGMENT);
        assert!(a.video.push(1, frame));
        for i in 0..140 {
            a.send(Msg::Move(3, Point::new(i, i * 2)));
        }
        for i in 0..140 {
            assert_eq!(
                b.rx.recv_timeout(WAIT).unwrap(),
                Msg::Move(3, Point::new(i, i * 2))
            );
        }
        let start = Instant::now();
        loop {
            if let Some((id, f)) = b.take_frame() {
                assert_eq!(id, 1);
                assert_eq!((f.w, f.h), (w, h));
                break;
            }
            assert!(start.elapsed() < WAIT);
            thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    #[ignore = "opt-in two-machine synthetic test; no user input or real windows"]
    fn lan_roundtrip() {
        let discovery = discover();
        eprintln!("local {}", local_ip());
        let timeout = Duration::from_secs(22);
        let mut link = if cfg!(target_os = "macos") {
            listen().unwrap().recv_timeout(timeout).unwrap().unwrap()
        } else {
            let ip: Ipv4Addr = std::env::var("MACDOWS_TEST_IP").unwrap().parse().unwrap();
            assert!(lan(ip));
            eprintln!("discovery {:?}", discovery.recv_timeout(WAIT));
            dial(ip).recv_timeout(timeout).unwrap().unwrap()
        };
        link.approve();
        assert_eq!(link.rx.recv_timeout(WAIT).unwrap(), Msg::Approve);
        link.agreed = true;
        let (w, h) = (1440, 900);
        let frames: Vec<_> = (0..6).map(|n| image(w, h, n * 4)).collect();
        link.send(Msg::Granted(89));
        assert_eq!(link.rx.recv_timeout(WAIT).unwrap(), Msg::Granted(89));
        let send = link.video.clone();
        let encoder = thread::spawn(move || {
            let mut enc = Encoder::default();
            let mut n = 0;
            let mut total = 0;
            let mut work = Duration::ZERO;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(4) {
                if !send.ready() {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let t = Instant::now();
                let v = enc
                    .encode(&Shot {
                        bytes: &frames[n % 6],
                        w,
                        h,
                        stride: w * 4,
                    })
                    .unwrap()
                    .unwrap();
                work += t.elapsed();
                total += v.len();
                assert!(send.push(9, v));
                n += 1;
                if let Some(delay) = Duration::from_micros(16667).checked_sub(t.elapsed()) {
                    thread::sleep(delay);
                }
            }
            eprintln!(
                "{} frames in {:?}, {} bytes avg, {:?} encode",
                n,
                start.elapsed(),
                total / n,
                work / n as u32
            );
        });
        let start = Instant::now();
        let mut processed = 0;
        let mut delay = Vec::new();
        let mut seq = 0;
        let mut ping = Instant::now();
        let mut got = false;
        let mut sent = false;
        loop {
            if delay.len() == seq
                && ping.elapsed() > Duration::from_millis(8)
                && start.elapsed() < Duration::from_millis(3900)
            {
                ping = Instant::now();
                link.send(Msg::Move(7, Point::new(seq as i32, 42)));
                seq += 1;
            }
            if let Some((_, f)) = link.take_frame() {
                assert_eq!((f.w, f.h), (w, h));
                processed += 1;
            }
            match link.rx.recv_timeout(Duration::from_millis(1)) {
                Ok(Msg::Move(7, p)) => link.send(Msg::Move(8, p)),
                Ok(Msg::Move(8, p)) => {
                    assert_eq!(p.x as usize, delay.len());
                    delay.push(ping.elapsed());
                }
                Ok(Msg::End(7)) => got = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) if got && sent => break,
                other => panic!("{other:?}"),
            }
            if !sent && encoder.is_finished() && delay.len() == seq {
                link.send(Msg::End(7));
                sent = true;
            }
            if sent && got {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        encoder.join().unwrap();
        delay.sort();
        assert!(processed > 10 && delay.len() > 20);
        eprintln!(
            "{processed} frames received; {} cursor round trips median {:?}, p95 {:?}, max {:?}",
            delay.len(),
            delay[delay.len() / 2],
            delay[delay.len() * 95 / 100],
            delay.last().unwrap()
        );
    }
}
