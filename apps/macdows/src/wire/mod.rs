//! A fresh Noise session for each connection. Both people compare the same
//! transcript fingerprint and approve before either side can send input or video.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(not(test))]
const PORT: u16 = 45967;
#[cfg(test)]
const PORT: u16 = 45969;
const PROBE: &[u8] = b"macdows/discover/10";
const ANSWER: &[u8] = b"macdows/mac/10";
const FRAGMENT: usize = 32 * 1024;
mod feedback;
mod motion;
use feedback::Feedback;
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Text(String),
    Physical(u16, bool),
    Key(u16, u8),
    Button(u8, bool),
    Scroll(i32, i32),
}
impl Input {
    pub fn valid(&self) -> bool {
        match self {
            Self::Physical(scan, _) => macdows_core::keys::valid(*scan),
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
    // The window's actual size and DPI on the virtual desktop. A nonzero
    // revision acknowledges the last requested size after the app reflows.
    Size(u64, i32, i32, i32, u64),
    End(u64),
    Point(u64, u16, u16, Option<Input>),
    Resize(u64, i32, i32, u64),
    Unavailable(u64),
    // Which remote surface is actually visible under this particular
    // pointer. Only an existing transfer ID, never a native window handle.
    Over(u64, Option<(u64, Rect)>),
    Shape(u64, u8),
    Prepared(Layout),
    // A local pointer entering, resting on or leaving an imported window.
    // Coordinates are normalized to that window, never desktop positions.
    Hover(u64, Option<(u16, u16)>),
    SourceMinimized(u64, bool),
    RestoreSource(u64),
    MinimizeSource(u64),
    CloseSource(u64),
    CloseBlocked(u64),
    // A hardware press reached the source directly. The viewer owns the
    // keyboard and the input method, but must not replay that press.
    FocusView(u64, u64, Point),
    // Release only the activation associated with this transfer.
    ViewBlur(u64),
    // A new focus ticket invalidates late geometry for the previous field.
    // Coordinates are fractions of this window only, never global positions.
    WatchCaret(u64, u64),
    Caret(u64, u64, u16, u16, u16),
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
            let result = Link::open(stream, Some(&sock))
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
                Link::open(s, None).map_err(|_| "配对失败，请在 Mac 端检查是否已有连接".into())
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

fn handshake(s: &mut TcpStream, initiator: bool, context: &[u8]) -> Result<(Vec<u8>, Cipher)> {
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
    let code = h.get_handshake_hash().to_vec();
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
    pending: Feedback,
    queue: SyncSender<Out>,
}
impl Video {
    pub fn ready(&self) -> bool {
        self.pending.ready()
    }
    pub fn idle(&self) -> bool {
        self.pending.idle()
    }
    pub fn pressure(&self) -> usize {
        self.pending.level()
    }
    pub fn push(&self, id: u64, packet: Vec<u8>) -> bool {
        if packet.is_empty() || packet.len() > MAX_BODY || id == 0 {
            return false;
        }
        self.pending.enqueue(&self.queue, Out::Frame(id, packet))
    }
}

fn send_record(s: &mut TcpStream, c: &Cipher, buf: &mut [u8], bytes: &[u8]) -> Result<()> {
    let n = c.lock().unwrap().write_message(bytes, &mut buf[2..])?;
    buf[..2].copy_from_slice(&(n as u16).to_be_bytes());
    s.write_all(&buf[..2 + n])?;
    Ok(())
}
fn write_loop(s: &mut TcpStream, cipher: &Cipher, commands: Receiver<Out>) -> Result<()> {
    let mut out = vec![0; FRAGMENT + 64];
    let mut plain = Vec::with_capacity(FRAGMENT + 1);
    loop {
        let m = match commands.recv_timeout(Duration::from_millis(500)) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => Out::Command(Msg::Ping),
        };
        plain.clear();
        match m {
            Out::Command(m) => {
                if !motion::write(&m, &mut plain) {
                    plain.push(CONTROL);
                    serde_json::to_writer(&mut plain, &m)?;
                }
                if plain.len() > 8192 {
                    return Err("oversized event".into());
                }
            }
            Out::Credit => plain.push(ACK),
            Out::Frame(id, data) => {
                let mut offset = 0;
                while offset < data.len() {
                    let first = offset == 0;
                    let room = if first { FRAGMENT - 8 } else { FRAGMENT };
                    let end = (offset + room).min(data.len());
                    let last = end == data.len();
                    plain.clear();
                    plain.push(match (first, last) {
                        (true, true) => FINISH,
                        (true, false) => START,
                        (false, true) => END,
                        (false, false) => MORE,
                    });
                    if first {
                        plain.extend_from_slice(&id.to_be_bytes());
                    }
                    plain.extend_from_slice(&data[offset..end]);
                    send_record(s, cipher, &mut out, &plain)?;
                    offset = end;
                }
                continue;
            }
        }
        send_record(s, cipher, &mut out, &plain)?;
    }
}
type Wake = Arc<OnceLock<thread::Thread>>;
fn notify(wake: &Wake) {
    if let Some(worker) = wake.get() {
        worker.unpark();
    }
}
struct ReceiverState {
    wake: Wake,
    peer: Arc<AtomicBool>,
    media_only: bool,
    events: SyncSender<Msg>,
    video: SyncSender<(u64, Vec<u8>)>,
    approved: Arc<AtomicBool>,
    pending: Feedback,
}
impl ReceiverState {
    fn read_loop(self, s: &mut TcpStream, c: &Cipher) -> Result<()> {
        let started = Instant::now();
        let mut fragments = vec![];
        let mut bytes = vec![0; FRAGMENT + 64];
        let mut plain = vec![0; FRAGMENT + 64];
        loop {
            if !(self.peer.load(Ordering::Acquire) && self.approved.load(Ordering::Acquire))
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
            let peer = self.peer.load(Ordering::Acquire);
            let ready = peer && self.approved.load(Ordering::Acquire);
            match kind {
                motion::POINTER if !self.media_only && ready => {
                    self.events
                        .try_send(motion::read(data).ok_or("bad pointer data")?)?;
                    notify(&self.wake);
                }
                CONTROL if count <= 8192 => {
                    let m = serde_json::from_slice::<Msg>(data)?;
                    match m {
                        Msg::Ping => continue,
                        _ if self.media_only => return Err("command on media stream".into()),
                        Msg::Approve if !peer => self.peer.store(true, Ordering::Release),
                        Msg::Approve => return Err("unexpected approval".into()),
                        _ if !ready => return Err("unpaired".into()),
                        _ => {}
                    }
                    self.events.try_send(m)?;
                    notify(&self.wake);
                }
                ACK if !self.media_only && ready && data.is_empty() => {
                    if !self.pending.acknowledge() {
                        return Err("unexpected acknowledgement".into());
                    }
                }
                START | MORE | END | FINISH if self.media_only && ready => {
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
// Both sockets use the same listening port. The second Noise handshake
// includes the first transcript in its prologue so the single displayed
// pairing code covers both streams. Neither stream can send user data
// before both approvals have arrived on the control connection.
fn second_socket(socket: &TcpStream, listener: Option<&TcpListener>) -> Result<TcpStream> {
    let peer = socket.peer_addr()?;
    let Some(listener) = listener else {
        return Ok(TcpStream::connect_timeout(&peer, Duration::from_secs(3))?);
    };
    listener.set_nonblocking(true)?;
    let start = Instant::now();
    let result = loop {
        if start.elapsed() > Duration::from_secs(3) {
            break Err("second connection timed out".into());
        }
        match listener.accept() {
            Ok((second, addr)) if addr.ip() == peer.ip() => break Ok(second),
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(3))
            }
            Err(e) => break Err(e.into()),
        }
    };
    listener.set_nonblocking(false)?;
    result
}
fn setup(s: &TcpStream) -> io::Result<()> {
    s.set_nonblocking(false)?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    s.set_nodelay(true)
}
struct Duplex {
    controls: TcpStream,
    images: TcpStream,
}
impl Duplex {
    fn close(&self) {
        let _ = self.controls.shutdown(Shutdown::Both);
        let _ = self.images.shutdown(Shutdown::Both);
    }
}
pub struct Link {
    wake: Wake,
    pub ip: String,
    pub code: String,
    pub rx: Receiver<Msg>,
    pub sent: bool,
    pub agreed: bool,
    approved: Arc<AtomicBool>,
    pub incoming: Incoming,
    pub video: Video,
    commands: SyncSender<Out>,
    sockets: Arc<Duplex>,
}
impl Link {
    pub fn wake_worker(&self) {
        let _ = self.wake.set(thread::current());
    }
    fn open(socket: TcpStream, listener: Option<&TcpListener>) -> Result<Self> {
        Self::open_with_context(socket, listener, b"macdows-pair-v10")
    }
    pub(crate) fn open_with_context(
        mut socket: TcpStream,
        listener: Option<&TcpListener>,
        context: &[u8],
    ) -> Result<Self> {
        let initiator = listener.is_none();
        setup(&socket)?;
        let (transcript, control_cipher) = handshake(&mut socket, initiator, context)?;
        let mut images = second_socket(&socket, listener)?;
        setup(&images)?;
        let binding = [context, b"/images/", &transcript].concat();
        let (hash, media_cipher) = handshake(&mut images, initiator, &binding)?;
        let code = hash[..8]
            .chunks(2)
            .map(|x| format!("{:02X}{:02X}", x[0], x[1]))
            .collect::<Vec<_>>()
            .join("  ");
        let sockets = Arc::new(Duplex {
            controls: socket.try_clone()?,
            images: images.try_clone()?,
        });
        let (commands, control_rx) = mpsc::sync_channel(512);
        let (uploads, media_rx) = mpsc::sync_channel(2);
        let (events, rx) = mpsc::sync_channel(512);
        let (video, frames) = mpsc::sync_channel::<(u64, Vec<u8>)>(2);
        let approved = Arc::new(AtomicBool::new(false));
        let peer = Arc::new(AtomicBool::new(false));
        let incoming = Incoming::default();
        let wake = Wake::default();
        let pending = Feedback::default();
        let link = Self {
            ip: socket.peer_addr()?.ip().to_string(),
            sockets: sockets.clone(),
            code,
            rx,
            sent: false,
            agreed: false,
            approved: approved.clone(),
            incoming: incoming.clone(),
            wake: wake.clone(),
            commands: commands.clone(),
            video: Video {
                queue: uploads,
                pending: pending.clone(),
            },
        };
        for (mut s, c, queue, media_only) in [
            (socket, control_cipher, control_rx, false),
            (images, media_cipher, media_rx, true),
        ] {
            let mut writer = s.try_clone()?;
            let stop = sockets.clone();
            let cipher = c.clone();
            thread::spawn(move || {
                let _ = write_loop(&mut writer, &cipher, queue);
                stop.close();
            });
            let stop = sockets.clone();
            let state = ReceiverState {
                wake: wake.clone(),
                events: events.clone(),
                video: video.clone(),
                approved: approved.clone(),
                peer: peer.clone(),
                pending: pending.clone(),
                media_only,
            };
            thread::spawn(move || {
                let _ = state.read_loop(&mut s, &c);
                stop.close();
            });
        }
        thread::spawn(move || {
            let mut decoder = Decoder::default();
            let mut stream = 0;
            while let Ok((id, packet)) = frames.recv() {
                if id != stream {
                    decoder = Decoder::default();
                    stream = id;
                }
                let Some(mut frame) = decoder.decode(&packet) else {
                    break;
                };
                {
                    let mut slot = incoming.lock().unwrap();
                    // A skipped patch is already present in the CPU canvas.
                    // Upload the complete canvas to recover the GPU copy.
                    if slot.is_some() {
                        frame.dirty = None;
                    }
                    *slot = Some((id, frame));
                }
                notify(&wake);
                if commands.try_send(Out::Credit).is_err() {
                    break;
                }
            }
            sockets.close();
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
        if self.commands.try_send(Out::Command(m)).is_err() {
            self.sockets.close();
        }
    }
    pub fn send(&self, m: Msg) {
        if self.paired() {
            self.dispatch(m);
        }
    }
    pub fn frame_for(&self, id: u64) -> Option<Frame> {
        let mut frame = self.incoming.lock().unwrap();
        if frame.as_ref().is_some_and(|(n, _)| *n == id) {
            frame.take().map(|(_, f)| f)
        } else {
            None
        }
    }
    #[cfg(test)]
    pub fn take_frame(&self) -> Option<(u64, Frame)> {
        self.incoming.lock().unwrap().take()
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.sockets.close();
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
        let peer = thread::spawn(move || {
            Link::open(listener.accept().unwrap().0, Some(&listener)).unwrap()
        });
        let a = Link::open(TcpStream::connect(addr).unwrap(), None).unwrap();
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
        // Keep the synthetic keyframe larger than a full media fragment.
        let (w, h) = (2560, 1440);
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
        let complex = std::env::var_os("MACDOWS_TEST_COMPLEX").is_some();
        let (w, h) = if std::env::var_os("MACDOWS_TEST_RETINA").is_some() {
            (2940, 1912)
        } else if complex {
            (1920, 1080)
        } else {
            (1440, 900)
        };
        let frames: Vec<_> = (0..6)
            .map(|n| {
                let mut bgra = image(w, h, n * 4);
                if complex {
                    // Moving full-screen detail, without capturing a user's display.
                    let mut noise = 19_u32;
                    for (at, p) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                        let x = at % w + n * 8;
                        let y = at / w + n * 6;
                        let grain = (noise >> 28) as usize;
                        p[0] = (x / 3 + y / 12 + grain) as u8;
                        p[1] = (y / 4 + grain + (x / 151) * 47) as u8;
                        p[2] = (x / 8 + grain + ((x + y) / 147) * 89) as u8;
                    }
                }
                bgra
            })
            .collect();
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
                enc.set_pressure(send.pressure());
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
        let mut received = 0;
        // Exercise the exact three message shapes used during a swipe over
        // a remote desktop and an imported window. Nothing reaches an OS.
        let probe = |id, n: usize| match n % 3 {
            0 => Msg::Move(id, Point::new(n as i32, 42)),
            1 => Msg::Action(
                id,
                Input::Scroll(if n.is_multiple_of(2) { 120 } else { -120 }, n as i32),
            ),
            _ => Msg::Point(id, n as u16, 30000, Some(Input::Scroll(12, -3))),
        };
        let mut ping = Instant::now();
        let mut got = false;
        let mut acknowledged = false;
        let mut sent = false;
        loop {
            if delay.len() == seq
                && ping.elapsed() > Duration::from_millis(8)
                && start.elapsed() < Duration::from_millis(3900)
            {
                ping = Instant::now();
                link.send(probe(7, seq));
                seq += 1;
            }
            if let Some((_, f)) = link.take_frame() {
                assert!(
                    (f.w, f.h) == (w, h)
                        || (complex && w * h > 3_000_000 && (f.w, f.h) == (w / 2, h / 2))
                );
                processed += 1;
            }
            match link.rx.recv_timeout(Duration::from_millis(1)) {
                Ok(msg @ (Msg::Move(7, _) | Msg::Action(7, _) | Msg::Point(7, ..))) => {
                    assert_eq!(msg, probe(7, received));
                    link.send(probe(8, received));
                    received += 1;
                }
                Ok(msg @ (Msg::Move(8, _) | Msg::Action(8, _) | Msg::Point(8, ..))) => {
                    assert_eq!(msg, probe(8, delay.len()));
                    delay.push(ping.elapsed());
                }
                Ok(Msg::End(7)) => {
                    got = true;
                    link.send(Msg::End(8));
                }
                Ok(Msg::End(8)) => acknowledged = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) if got && sent => break,
                other => panic!("{other:?}"),
            }
            if !sent && encoder.is_finished() && delay.len() == seq {
                link.send(Msg::End(7));
                sent = true;
            }
            if sent && got && acknowledged {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        encoder.join().unwrap();
        assert_eq!(delay.len(), seq);
        for (i, path) in ["move", "scroll-desktop", "scroll-window"]
            .iter()
            .enumerate()
        {
            let mut rtt: Vec<_> = delay.iter().skip(i).step_by(3).collect();
            assert!(!rtt.is_empty());
            rtt.sort();
            eprintln!(
                "{path} {} verified, median {:?}, p95 {:?}",
                rtt.len(),
                rtt[rtt.len() / 2],
                rtt[rtt.len() * 95 / 100]
            );
        }
        delay.sort();
        assert!(processed > 10 && delay.len() > 20);
        eprintln!(
            "{processed} frames received; {} control round trips median {:?}, p95 {:?}, max {:?}",
            delay.len(),
            delay[delay.len() / 2],
            delay[delay.len() * 95 / 100],
            delay.last().unwrap()
        );
    }
}
