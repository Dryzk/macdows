//! A fresh Noise session for each connection. Both people compare the same
//! transcript fingerprint and approve before either side can send input or video.

mod clipboard;
mod discovery;
mod feedback;
mod frames;
mod motion;
mod protocol;
#[cfg(test)]
pub mod tests;

pub(crate) use clipboard::{Clipboard, Epoch, MAX_ITEM};
pub use discovery::*;
pub use protocol::*;

use crate::media::{Decoder, Frame, MAX_BODY};
use feedback::Feedback;
use macdows_core::Point;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(not(test))]
const PORT: u16 = 45967;
#[cfg(test)]
const PORT: u16 = 45969;
const PROBE: &[u8] = b"macdows/discover/12";
const ANSWER: &[u8] = b"macdows/mac/12";
const FRAGMENT: usize = 32 * 1024;
const CONTROL: u8 = 1;
const START: u8 = 2;
const MORE: u8 = 3;
const END: u8 = 4;
const ACK: u8 = 5;
const FINISH: u8 = 6;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Cipher = Arc<Mutex<snow::TransportState>>;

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
    Clipboard,
    Command(Msg),
    Frame(u64, Vec<u8>),
    Credit,
}

use frames::Incoming;
#[derive(Clone)]
pub struct Video {
    pending: Feedback,
    fps: Arc<AtomicU8>,
    queue: SyncSender<Out>,
}

impl Video {
    pub fn fps(&self) -> u8 {
        self.fps.load(Ordering::Relaxed)
    }
    pub fn set_fps(&self, fps: u8) {
        self.fps.store(fps.clamp(30, 60), Ordering::Relaxed);
    }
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
        self.pending.send_frame(&self.queue, Out::Frame(id, packet))
    }
}

fn send_record(s: &mut TcpStream, c: &Cipher, buf: &mut [u8], bytes: &[u8]) -> Result<()> {
    let n = c.lock().unwrap().write_message(bytes, &mut buf[2..])?;
    buf[..2].copy_from_slice(&(n as u16).to_be_bytes());
    s.write_all(&buf[..2 + n])?;
    Ok(())
}

fn write_loop(
    s: &mut TcpStream,
    cipher: &Cipher,
    commands: Receiver<Out>,
    clipboard: &Clipboard,
) -> Result<()> {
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
            Out::Clipboard => {
                if !clipboard.next(&mut plain) {
                    continue;
                }
            }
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
    clipboard: Clipboard,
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
                clipboard::MODE | clipboard::PART | clipboard::CREDIT
                    if self.media_only && ready =>
                {
                    if !self.clipboard.read(kind, data) {
                        return Err("invalid clipboard record".into());
                    }
                }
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
                        Msg::Ready { .. } => self.clipboard.ready(),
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
    clipboard: Clipboard,
    controls: TcpStream,
    images: TcpStream,
}

impl Duplex {
    fn close(&self) {
        self.clipboard.close();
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
    incoming: Incoming,
    pub video: Video,
    commands: SyncSender<Out>,
    sockets: Arc<Duplex>,
}

impl Link {
    pub fn wake_worker(&self) {
        let _ = self.wake.set(thread::current());
    }

    fn open(socket: TcpStream, listener: Option<&TcpListener>) -> Result<Self> {
        Self::open_with_context(socket, listener, b"macdows-pair-v12")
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
            clipboard: Clipboard::default(),
            controls: socket.try_clone()?,
            images: images.try_clone()?,
        });
        let (commands, control_rx) = mpsc::sync_channel(512);
        let (uploads, media_rx) = mpsc::sync_channel(3);
        sockets.clipboard.attach(uploads.clone());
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
                fps: Arc::new(AtomicU8::new(60)),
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
                let _ = write_loop(&mut writer, &cipher, queue, &stop.clipboard);
                stop.close();
            });
            let stop = sockets.clone();
            let state = ReceiverState {
                clipboard: sockets.clipboard.clone(),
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
            while let Ok((id, packet)) = frames.recv() {
                if !incoming.decode(id, &packet) {
                    break;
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

    pub(crate) fn clipboard(&self) -> Clipboard {
        assert!(self.paired());
        self.sockets.clipboard.clone()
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
        self.incoming.take(id)
    }

    pub fn forget_frame(&self, id: u64) {
        self.incoming.retire(id);
    }

    #[cfg(test)]
    pub fn take_frame(&self) -> Option<(u64, Frame)> {
        self.incoming.take_any()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.sockets.close();
    }
}
