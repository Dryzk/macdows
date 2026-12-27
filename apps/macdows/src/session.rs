//! The session runs independently of dashboard redraws. Only the machine with a
//! physical pointer in flight integrates deltas. It can always come home locally.
use crate::{
    native::{self, NativeEvent, Placement, Source, ViewState},
    platform::{Desktop, Feed, System},
    wire::{Aspect, Carry, Input, Layout, Link, Msg},
};
use macdows_core::{Edge, EdgeGate, Grab, Point, Rect, Screen, Step, Travel};
use std::{
    sync::{
        Arc, Mutex,
        mpsc::{self, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
#[path = "direct.rs"]
mod direct;
#[path = "ime.rs"]
mod ime;
#[path = "share.rs"]
mod windows;
use windows::*;
#[cfg(test)]
#[path = "test_session.rs"]
mod tests;

// Opt-in support diagnostics. Only fixed transition names and elapsed times
// reach stderr. No screen positions, app identifiers, keystrokes or frames.
fn route_start() -> Option<Instant> {
    static BEGIN: std::sync::LazyLock<Option<Instant>> = std::sync::LazyLock::new(|| {
        std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == "--routing-check")
            .then(Instant::now)
    });
    *BEGIN
}
fn route_event(label: &'static str) {
    if let Some(t) = route_start() {
        use std::io::Write;
        let _ = writeln!(
            std::io::stderr(),
            "route {} {label}",
            t.elapsed().as_millis()
        );
    }
}
// Report only that the path was used, once per wheel burst. Never log a
// wheel amount, direction, device, position or target.
fn wheel_route(label: &'static str) {
    if route_start().is_none() {
        return;
    }
    thread_local! {
        static LAST: std::cell::RefCell<std::collections::HashMap<&'static str, Instant>> =
            std::cell::RefCell::new(std::collections::HashMap::new());
    }
    LAST.with(|last| {
        // A round trip over the sender's own window alternates two paths.
        // Rate limit each independently, including when they interleave.
        let previous = last.borrow_mut().insert(label, Instant::now());
        if previous.is_none_or(|t| t.elapsed() > Duration::from_millis(450)) {
            route_event(label);
        }
    });
}

// Combine already queued fragments without a timer. Preserve reversals,
// axis changes, invalid-message rejection and the per-packet limit.
fn merge_scroll(first: &Input, next: &mut Input) -> bool {
    let (Input::Scroll(y, x), Input::Scroll(dy, dx)) = (first, &*next) else {
        return false;
    };
    if !first.valid() || !next.valid() || y.signum() != dy.signum() || x.signum() != dx.signum() {
        return false;
    }
    let combined = Input::Scroll(y + dy, x + dx);
    if !combined.valid() {
        return false;
    }
    *next = combined;
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Local,
    Driving,
    Receiving,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub activity: Activity,
    pub layout: Layout,
    pub ready: bool,
    pub display: Option<Rect>,
    pub preparing: bool,
    pub native_pointer: bool,
    pub peer_video: bool,
    pub sending: Option<String>,
    pub receiving: Option<String>,
    pub minimized: bool,
    pub zoomed: bool,
    pub notice: Option<(Instant, &'static str)>,
}
impl Status {
    fn new(layout: Layout) -> Self {
        Self {
            layout,
            ready: false,
            display: None,
            preparing: false,
            native_pointer: false,
            activity: Activity::Local,
            peer_video: false,
            sending: None,
            receiving: None,
            minimized: false,
            zoomed: false,
            notice: None,
        }
    }
}
#[derive(Copy, Clone)]
pub enum Command {
    Layout(Layout),
    Recall,
    Reveal,
    Zoom,
    Return,
    Local,
    Stop,
}
pub struct Service {
    status: Arc<Mutex<Status>>,
    tx: mpsc::Sender<Command>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Service {
    pub fn start(link: Link, layout: Layout) -> Self {
        assert!(link.paired());
        let status = Arc::new(Mutex::new(Status::new(layout)));
        let (tx, rx) = mpsc::channel();
        let state = status.clone();
        let worker = thread::spawn(move || {
            link.wake_worker();
            let mut session = Session::new(System::init(), link, layout, crate::MAC);
            let mut reported = Instant::now() - Duration::from_secs(1);
            loop {
                let start = Instant::now();
                for command in rx.try_iter() {
                    if matches!(command, Command::Stop) {
                        return;
                    }
                    session.command(command);
                }
                native::poll();
                while let Some(event) = native::next_event() {
                    session.event(event);
                }
                if !session.step() {
                    return;
                }
                if reported.elapsed() > Duration::from_millis(40) {
                    *state.lock().unwrap() = session.status();
                    reported = Instant::now();
                }
                let period = if session.ready() {
                    if !session.mac && matches!(session.role,Role::Drive(d) if d.direct.is_none()) {
                        Duration::from_millis(1)
                    } else if !matches!(session.role, Role::Local)
                        || session.hand.is_some()
                        || session.gesture.is_some()
                        || session.view.is_some()
                    {
                        Duration::from_micros(2000)
                    } else {
                        Duration::from_micros(3400)
                    }
                } else {
                    Duration::from_millis(15)
                };
                if let Some(d) = period.checked_sub(start.elapsed()) {
                    thread::park_timeout(d);
                }
            }
        });
        Self {
            status,
            tx,
            worker: Some(worker),
        }
    }
    pub fn snapshot(&self) -> Option<Status> {
        if self.worker.as_ref()?.is_finished() {
            return None;
        }
        Some(self.status.lock().ok()?.clone())
    }
    pub fn send(&self, cmd: Command) {
        let _ = self.tx.send(cmd);
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
struct Display {
    screen: Screen,
    access: bool,
    video: bool,
}
impl Display {
    fn read(d: &impl Desktop) -> Self {
        let (access, video) = d.permissions();
        Self {
            screen: d.screen(),
            access,
            video,
        }
    }
}
#[derive(Debug, Copy, Clone)]
struct Driver {
    seq: u64,
    path: Travel,
    buttons: u8,
    started: Instant,
    accepted: bool,
    carried: Option<u64>,
    last_button_event: Option<Instant>,
    keys: macdows_core::keys::HeldKeys,
    hover: Option<(u64, Rect, Instant)>,
    direct: Option<direct::Contact>,
    retry_after: Instant,
}
#[derive(Debug, Copy, Clone)]
struct Guest {
    seq: u64,
    point: Point,
    buttons: u8,
    /// Physical button presses injected on this machine must each be released once.
    injected: u8,
    over_view: u8,
    surface: Option<(u64, Rect)>,
    checked: Instant,
    last_motion: Instant,
    actual: Point,
    synced: bool,
    // A single OS cursor correction over an imported window is not proof
    // that a person has taken the other mouse.
    pending_shift: Option<(Point, Instant)>,
    keyboard: ime::Target,
    keys: macdows_core::keys::HeldKeys,
}
#[derive(Debug, Copy, Clone, Default)]
enum Role {
    #[default]
    Local,
    Drive(Driver),
    Guest(Guest),
}
pub(crate) struct Session<D: Desktop> {
    pub(crate) d: D,
    link: Link,
    mac: bool,
    layout: Layout,
    here: Display,
    peer: Option<Display>,
    role: Role,
    gate: EdgeGate,
    slot: Option<Rect>,
    arranged: Option<(Edge, Screen, Screen, bool)>,
    peer_ready: Option<Layout>,
    waiting: Instant,
    last_buttons: u8,
    seam_release: Option<(Point, Instant)>,
    pending_return: Option<(u64, Instant)>,
    // The final posted Quartz move may reach the edge after the session
    // has already switched back to local control.
    exit_move: Option<(Point, Instant)>,
    pending_keys: Option<ime::Pending>,
    serial: u64,
    checked: Instant,
    checked_lock: Instant,
    notice: Option<(Instant, &'static str)>,
    out: Option<Outgoing<D::Feed>>,
    view: Option<Portal>,
    probe: Option<Probe>,
    hand: Option<Hand>,
    gesture: Option<Gesture>,
}
impl<D: Desktop> Session<D> {
    pub(crate) fn new(d: D, link: Link, layout: Layout, mac: bool) -> Self {
        let here = Display::read(&d);
        let session = Self {
            last_buttons: d.sample().1,
            seam_release: None,
            d,
            link,
            mac,
            layout,
            here,
            peer: None,
            role: Role::Local,
            gate: EdgeGate::default(),
            slot: None,
            arranged: None,
            peer_ready: None,
            waiting: Instant::now(),
            pending_return: None,
            exit_move: None,
            pending_keys: None,
            serial: if mac { 2 } else { 1 },
            checked: Instant::now(),
            checked_lock: Instant::now() - Duration::from_secs(1),
            notice: None,
            out: None,
            view: None,
            probe: None,
            hand: None,
            gesture: None,
        };
        session.announce();
        session
    }
    fn id(&mut self) -> u64 {
        let n = self.serial;
        self.serial += 2;
        n
    }
    fn other_id(&self, n: u64) -> bool {
        n != 0 && (n % 2 == 1) == self.mac
    }
    fn announce(&self) {
        self.send(Msg::Ready {
            screen: self.here.screen,
            access: self.here.access,
            video: self.here.video,
            layout: self.layout,
        });
    }
    fn send(&self, m: Msg) {
        self.link.send(m);
    }
    pub(crate) fn status(&self) -> Status {
        Status {
            activity: match self.role {
                Role::Local => Activity::Local,
                Role::Drive(_) => Activity::Driving,
                Role::Guest(_) => Activity::Receiving,
            },
            ready: self.ready(),
            display: self.slot,
            preparing: self.here.access
                && (self.peer.is_none() || self.permitted() && !self.ready()),
            native_pointer: matches!(self.role,Role::Drive(d) if d.direct.is_some()),
            peer_video: self.peer.is_some_and(|p| p.video),
            layout: self.layout,
            sending: self.out.as_ref().map(|o| o.title.clone()),
            receiving: self.view.as_ref().map(|v| v.title.clone()),
            minimized: self.view.as_ref().is_some_and(|v| v.minimized),
            zoomed: self.view.as_ref().is_some_and(|v| v.zoomed()),
            notice: self
                .notice
                .filter(|(t, _)| t.elapsed() < Duration::from_secs(7)),
        }
    }
    fn report(&mut self, n: &'static str) {
        self.notice = Some((Instant::now(), n));
    }
    fn permitted(&self) -> bool {
        self.here.access
            && self.here.screen.valid()
            && self.peer.is_some_and(|x| x.access && x.screen.valid())
    }
    fn ready(&self) -> bool {
        self.permitted() && self.peer_ready == Some(self.layout)
    }
    fn edge(&self) -> Edge {
        self.layout.local(self.mac)
    }
    fn command(&mut self, c: Command) {
        match c {
            Command::Layout(l) => {
                let same_edge = l.mac == self.layout.mac;
                if self.layout.mac != l.mac {
                    self.stop_motion(true);
                }
                self.layout = l;
                self.waiting = Instant::now();
                self.gate.reset();
                self.send(Msg::Layout(l));
                if same_edge && self.arranged.is_some() {
                    self.send(Msg::Prepared(l));
                }
            }
            Command::Recall => {
                if let Some(id) = self.out.as_ref().map(|o| o.id) {
                    self.end(id, None, true);
                }
            }
            Command::Reveal => self.reveal(),
            Command::Zoom => self.zoom(),
            Command::Return => {
                if let Some(id) = self.view.as_ref().map(|v| v.id) {
                    self.end(id, None, true);
                }
            }
            Command::Local => self.stop_motion(true),
            Command::Stop => {}
        }
    }
    pub(crate) fn step(&mut self) -> bool {
        if self.checked_lock.elapsed() > Duration::from_millis(200) {
            if !self.d.unlocked() {
                return false;
            }
            self.checked_lock = Instant::now();
        }
        if self.checked.elapsed() > Duration::from_millis(800) {
            let display = Display::read(&self.d);
            if display != self.here {
                self.change_display(self.here, display);
                self.here = display;
                self.announce();
            }
            if self.slot.is_some_and(|r| !self.d.active(r)) {
                self.reset();
                self.close_slot();
                self.report("临时扩展屏已断开，原窗口已取回。");
                return false;
            }
            self.checked = Instant::now();
        }
        let mut pending = None;
        for _ in 0..512 {
            match self.link.rx.try_recv() {
                Ok(m) => {
                    if !self.batch(&mut pending, m) {
                        return false;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if let Some(last) = pending
            && !self.receive(last)
        {
            return false;
        }
        self.arrange();
        if self.probe.is_none() {
            self.d.cancel_capture();
        }
        self.update_windows();
        if !self.ready() {
            // The peer may still be adding its display. Keep the cursor
            // visible until it has explicitly acknowledged this layout.
            if self.permitted() {
                if self.waiting.elapsed() > Duration::from_secs(15) {
                    return false;
                }
                if let Some(r) = self.slot {
                    let (p, _) = self.d.sample();
                    if r.contains(p) && !self.d.borrowed() {
                        let inner = self.edge().at(
                            self.here.screen,
                            if self.edge().horizontal() { p.y } else { p.x },
                            self.here.screen.px(10),
                        );
                        self.d.return_cursor(self.here.screen.work.bound(inner));
                    }
                }
            }
            return true;
        }
        match self.role {
            Role::Local => self.local(),
            Role::Drive(driver) => self.drive(driver),
            Role::Guest(mut guest) => {
                self.flush_keys(&mut guest);
                self.role = Role::Guest(guest);
                self.receiving(guest);
            }
        }
        true
    }
    fn close_slot(&mut self) {
        if let Some(r) = self.slot.take() {
            let (p, _) = self.d.sample();
            if r.contains(p) && !self.d.borrowed() {
                self.d.return_cursor(self.here.screen.work.bound(p));
            }
        }
        self.d.close_slot();
        self.arranged = None;
    }
    fn arrange(&mut self) {
        let wanted = self
            .peer
            .filter(|_| self.permitted())
            .map(|peer| (self.edge(), self.here.screen, peer.screen, self.here.video));
        // Auto-hiding a dock/taskbar and entering full screen can change
        // the usable work area without changing the display topology.
        let same = |a: Screen, b: Screen| a.bounds() == b.bounds() && a.scale == b.scale;
        if wanted == self.arranged
            || matches!((wanted,self.arranged),
                (Some((e,a,b,v)),Some((f,c,d,w))) if e==f && same(a,c) && same(b,d)&&v==w)
        {
            self.arranged = wanted;
            return;
        }
        if self.arranged.is_some() {
            self.reset();
            self.close_slot();
        }
        if let Some((edge, here, there, _)) = wanted {
            self.slot = if self.here.video {
                self.d.arrange(edge, here, there)
            } else {
                None
            };
            self.arranged = wanted;
            self.checked = Instant::now();
            self.waiting = Instant::now();
            self.gate.reset();
            self.send(Msg::Prepared(self.layout));
        } else {
            self.peer_ready = None;
        }
    }
    fn change_display(&mut self, old: Display, new: Display) {
        if old.screen.bounds() != new.screen.bounds()
            || old.screen.scale != new.screen.scale
            || (old.access && !new.access)
            || (old.video && !new.video)
        {
            self.reset();
        }
    }
    fn merge(&mut self, layout: Layout) {
        if layout.revision > self.layout.revision
            || (layout.revision == self.layout.revision
                && self.mac
                && self.layout.mac != layout.mac)
        {
            if self.layout.mac != layout.mac {
                self.stop_motion(true);
            }
            let same_edge = layout.mac == self.layout.mac;
            self.layout = layout;
            self.waiting = Instant::now();
            if same_edge && self.arranged.is_some() {
                self.send(Msg::Prepared(layout));
            }
            self.gate.reset();
        }
    }
    // Collapse only adjacent positions or wheel fragments already queued.
    // Never delay a tick to fill a batch, skip a click, drop a stroke or
    // combine across a change of ownership, visibility or direction.
    fn batch(&mut self, pending: &mut Option<Msg>, next: Msg) -> bool {
        if let Some(prev) = pending.replace(next) {
            if self.mac {
                let merged = match (&prev, pending.as_mut().unwrap()) {
                    (Msg::Action(a, i), Msg::Action(b, j)) if *a == *b => merge_scroll(i, j),
                    (Msg::Point(a, x, y, Some(i)), Msg::Point(b, u, v, Some(j)))
                        if *a == *b && *x == *u && *y == *v =>
                    {
                        merge_scroll(i, j)
                    }
                    _ => false,
                };
                if merged {
                    return true;
                }
            }
            let replace = match (&prev, pending.as_ref().unwrap()) {
                (Msg::Move(a, p), Msg::Move(b, q)) if a == b => {
                    matches!(self.role,Role::Guest(g) if g.seq==*a &&
                        (g.buttons==0 || self.hand.is_some() || matches!(self.gesture,Some(Gesture::Resize{..}))))
                        && self.here.screen.bounds().contains(*p)
                        && self.here.screen.bounds().contains(*q)
                }
                (Msg::Place(a, r, Aspect::Slice), Msg::Place(b, s, Aspect::Slice)) => {
                    a == b && r.valid() && s.valid()
                }
                (Msg::Hover(a, Some(_)), Msg::Hover(b, Some(_))) => a == b,
                _ => false,
            };
            if !replace {
                return self.receive(prev);
            }
        }
        true
    }
    fn receive(&mut self, m: Msg) -> bool {
        match m {
            Msg::Ready {
                screen,
                access,
                video,
                layout,
            } => {
                if !screen.valid() {
                    return false;
                }
                let other = Display {
                    screen,
                    access,
                    video,
                };
                if let Some(old) = self.peer {
                    self.change_display(old, other);
                }
                self.peer = Some(other);
                self.merge(layout);
            }
            Msg::Layout(l) => self.merge(l),
            Msg::Prepared(l) => {
                if l == self.layout {
                    self.peer_ready = Some(l);
                }
            }
            Msg::Approve | Msg::Ping => return false,
            Msg::End(id) => self.end(id, None, false),
            Msg::Unavailable(id) => {
                self.end(id, None, false);
                self.report("对方无法继续显示这个窗口，已结束这次传送。");
            }
            _ if !self.ready() => {}
            Msg::Enter { seq, point, carry } => {
                if !self.other_id(seq) || !self.here.screen.bounds().contains(point) {
                    return false;
                }
                self.accept(seq, point, carry);
            }
            Msg::Granted(seq) => {
                if let Role::Drive(driver) = &mut self.role
                    && driver.seq == seq
                {
                    route_event("peer-granted");
                    driver.accepted = true;
                    if driver.buttons & 1 == 0 {
                        driver.carried = None;
                    }
                }
            }
            Msg::Over(seq, area) => {
                if let Role::Drive(a) = &mut self.role
                    && a.seq == seq
                {
                    let screen = self.peer.unwrap().screen.bounds();
                    a.hover = area
                        .filter(|(id, r)| {
                            r.valid()
                                && r.w >= 60
                                && r.h >= 40
                                && r.fit(screen) == *r
                                && self.out.as_ref().is_some_and(|o| o.id == *id)
                        })
                        .map(|(id, r)| (id, r, Instant::now()));
                }
            }
            Msg::Move(seq, p) => {
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                {
                    if !self.here.screen.bounds().contains(p) {
                        return false;
                    }
                    self.move_guest(&mut guest, p);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::FocusView(seq, id, point) => {
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                    && self.view.as_ref().is_some_and(|v| v.id == id)
                {
                    self.focus_direct(&mut guest, id, point);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::Action(seq, i) => {
                if !i.valid() {
                    return false;
                }
                if let Role::Guest(mut guest) = self.role
                    && seq == guest.seq
                {
                    self.apply(&mut guest, i);
                    self.role = Role::Guest(guest);
                }
            }
            Msg::Exit { seq, point, held } => {
                if let Role::Guest(guest) = self.role
                    && seq == guest.seq
                {
                    if !self.here.screen.bounds().contains(point) {
                        return false;
                    }
                    self.exit(guest, point, held);
                }
            }
            Msg::Returned(seq, carry) => {
                if self.pending_return.is_some_and(|(id, _)| id == seq) {
                    self.pending_return = None;
                    if let Some(c) = carry {
                        if !matches!(self.role, Role::Local) || !self.attach(c) {
                            self.end(c.id, None, true);
                        } else {
                            let (p, b) = self.d.sample();
                            self.follow(p);
                            if b & 1 == 0 {
                                self.drop_here(p);
                            }
                        }
                    }
                } else if let Some(c) = carry {
                    self.end(c.id, None, true);
                }
            }
            Msg::Reclaim(seq, _) | Msg::Leave(seq) => {
                if matches!(self.role,Role::Drive(Driver{seq:s,..})|Role::Guest(Guest{seq:s,..}) if seq==s)
                {
                    route_event(if matches!(m, Msg::Reclaim(..)) {
                        "peer-took-over"
                    } else {
                        "peer-left"
                    });
                    self.stop_motion(false);
                }
            }
            other => self.window_message(other),
        }
        true
    }

    fn local(&mut self) {
        // A short-lived native click on a transferred source cannot also
        // initiate a crossing back to the viewer.
        if self.d.borrowed() {
            return;
        }
        let (raw, buttons) = self.d.sample();
        if let Some((edge_point, sent)) = self.exit_move {
            if buttons != 0 || sent.elapsed() > Duration::from_millis(60) {
                self.exit_move = None;
            } else if raw == edge_point {
                self.exit_move = None;
                self.gate.reset();
                self.last_buttons = buttons;
                return;
            }
        }
        let virtual_point = self.slot.filter(|r| r.contains(raw));
        let p = if virtual_point.is_some() {
            self.here.screen.bounds().bound(raw)
        } else {
            raw
        };
        if let Some((_, since)) = self.pending_return {
            if since.elapsed() < Duration::from_millis(900) {
                self.last_buttons = buttons;
                return;
            }
            self.reset();
        }
        // The compositor can report the cursor reaching the seam and the
        // button coming up before it reports the final title-bar move.
        // Keep the original candidate briefly, never pick a new one here.
        let at_seam =
            self.here.screen.bounds().contains(p) && self.edge().depth(p, self.here.screen) == 0;
        if self
            .seam_release
            .is_some_and(|(at, _)| p != at || buttons != 0)
        {
            self.seam_release = None;
            self.probe = None;
        }
        let released_at_edge = at_seam
            && buttons == 0
            && (self.last_buttons == 1 || self.seam_release.is_some())
            && (self.hand.is_some() || self.probe.is_some() || self.gesture.is_some());
        if released_at_edge {
            self.drag(p);
            if self.hand.is_none() && self.probe.is_some() {
                let when = self
                    .seam_release
                    .get_or_insert_with(|| (p, Instant::now()))
                    .1;
                self.last_buttons = 0;
                self.gate.observe(p, self.here.screen, self.edge());
                if when.elapsed() >= Duration::from_millis(64) {
                    self.probe = None;
                    self.seam_release = None;
                }
                return;
            }
            self.seam_release = None;
        }
        let drop_on_peer = released_at_edge && self.hand.is_some();
        if self.last_buttons & 1 == 0
            && buttons & 1 != 0
            && self.gesture.is_none()
            && self.hand.is_none()
        {
            self.press(p);
        }
        if buttons == 1
            && self.hand.is_none()
            && self.gesture.is_none()
            && self.probe.is_none()
            && at_seam
            && self.out.is_none()
        {
            self.catch_native_move(raw);
        }
        if buttons & 1 != 0 {
            self.drag(p);
        } else if !drop_on_peer
            && (self.last_buttons & 1 != 0 || self.hand.is_some() || self.gesture.is_some())
            && buttons & 1 == 0
        {
            self.release(p);
        }
        self.last_buttons = buttons;
        let crossed =
            self.gate.observe(p, self.here.screen, self.edge()) || virtual_point.is_some();
        // If the window manager acknowledged the drag a frame after the
        // cursor hit the edge, the stationary cursor still carries that window.
        let caught_up = buttons == 1
            && self.hand.is_some()
            && self.edge().depth(p, self.here.screen) == 0
            && self.here.screen.bounds().contains(p);
        if !crossed && !caught_up && !drop_on_peer {
            return;
        }
        // Never turn an ordinary mouse selection, slider or file drag into a
        // window transfer. A title grab is verified against real window motion.
        if buttons != 0 && (buttons != 1 || self.hand.is_none()) {
            if virtual_point.is_some() {
                self.d.return_cursor(p);
            }
            return;
        }
        let peer = self.peer.unwrap().screen;
        let path = if let Some(r) = virtual_point {
            Travel::through(self.here.screen, peer, self.edge(), raw, r)
        } else {
            Travel::start(self.here.screen, peer, self.edge(), p)
        };
        let carry = self.depart();
        if (buttons != 0 || drop_on_peer) && carry.is_none() {
            return;
        }
        if !self.d.grab() {
            if virtual_point.is_some() {
                self.d.return_cursor(self.here.screen.work.bound(p));
            }
            if let Some(c) = carry {
                self.end(c.id, None, true);
            }
            self.report("键鼠未能接入，已回到本机。");
            return;
        }
        let seq = self.id();
        route_event("entered");
        self.role = Role::Drive(Driver {
            seq,
            path,
            buttons,
            started: Instant::now(),
            accepted: false,
            // Until Granted, a fast mouse-up is only a proposed drop. A
            // refusal or timeout must still restore the exact original.
            carried: carry.map(|c| c.id),
            last_button_event: None,
            keys: Default::default(),
            hover: None,
            direct: None,
            retry_after: Instant::now(),
        });
        self.send(Msg::Enter {
            seq,
            point: path.point(),
            carry,
        });
        if drop_on_peer {
            // Enter carries the initial button-down state. A release sampled
            // in the same tick must follow it exactly once, in wire order.
            self.send(Msg::Action(seq, Input::Button(0, false)));
        }
    }
    fn advance_driver(&mut self, driver: &mut Driver, delta: Point, buttons: u8) -> bool {
        if delta != Point::default() {
            let last = driver.path.point();
            match driver.path.advance(delta) {
                Step::Home(home) => {
                    route_event(if self.d.continuous_pointer() {
                        "edge-return-stream"
                    } else {
                        "edge-return-fallback"
                    });
                    // No network round trip is needed to release the local cursor.
                    self.home(home);
                    let pressed = buttons & 1 != 0 && driver.buttons & 1 != 0;
                    if pressed {
                        self.pending_return = Some((driver.seq, Instant::now()));
                    }
                    self.send(Msg::Exit {
                        seq: driver.seq,
                        point: driver.path.point(),
                        held: pressed,
                    });
                    return false;
                }
                Step::Remote(p) if p != last => self.send(Msg::Move(driver.seq, p)),
                _ => {}
            }
        }
        true
    }
    fn drive(&mut self, mut driver: Driver) {
        if !driver.accepted && driver.started.elapsed() > Duration::from_millis(950) {
            route_event("peer-timeout");
            self.stop_motion(true);
            self.report("另一台电脑没有响应，键鼠已返回。");
            return;
        }
        let (delta, buttons) = self.d.delta();
        if driver.direct.is_some() {
            self.drive_source(driver);
            return;
        }
        if !self.advance_driver(&mut driver, delta, buttons) {
            return;
        }
        let buttons = if driver
            .last_button_event
            .is_some_and(|t| t.elapsed() < Duration::from_millis(6))
        {
            driver.buttons
        } else {
            buttons
        };
        for i in 0..3 {
            if (buttons ^ driver.buttons) & (1 << i) != 0 {
                let down = buttons & (1 << i) != 0;
                self.send(Msg::Action(driver.seq, Input::Button(i, down)));
                if i == 0 && !down && driver.accepted {
                    driver.carried = None;
                }
            }
        }
        driver.buttons = buttons;
        self.try_source(&mut driver);
        self.role = Role::Drive(driver);
    }
    fn home(&mut self, p: Point) {
        self.d.release(p);
        self.role = Role::Local;
        self.last_buttons = self.d.sample().1;
        self.gate.reset();
        self.gate.observe(p, self.here.screen, self.edge());
    }
    fn accept(&mut self, seq: u64, point: Point, carry: Option<Carry>) {
        // Resolve a simultaneous crossing deterministically on both machines.
        if matches!(self.role, Role::Drive(_)) && self.mac {
            route_event("simultaneous-entry");
            self.stop_motion(true);
        }
        let refusal = if !matches!(self.role, Role::Local) {
            Some("busy-control")
        } else if self.hand.is_some() || self.pending_return.is_some() || self.gesture.is_some() {
            Some("busy-window")
        } else if self.d.sample().1 != 0 {
            Some("busy-pointer")
        } else if carry.is_some_and(|c| !self.attach(c)) {
            Some("busy-transfer")
        } else {
            None
        };
        if let Some(reason) = refusal {
            route_event(reason);
            // The driver might already be back home, so a Leave alone
            // cannot reliably cancel the in-flight window offer.
            if let Some(c) = carry {
                self.end(c.id, None, true);
            }
            self.send(Msg::Leave(seq));
            return;
        }
        self.probe = None;
        self.seam_release = None;
        self.gate.reset();
        self.release_hover();
        route_event("accepted");
        self.exit_move = None;
        self.send(Msg::Granted(seq));
        self.d.input(point, 0, None);
        self.role = Role::Guest(Guest {
            seq,
            point,
            buttons: u8::from(carry.is_some()),
            injected: 0,
            over_view: 0,
            surface: None,
            checked: Instant::now() - Duration::from_secs(1),
            last_motion: Instant::now(),
            actual: point,
            synced: false,
            pending_shift: None,
            keyboard: ime::Target::Desktop,
            keys: Default::default(),
        });
        if carry.is_some() {
            self.follow(point);
        }
    }
    fn move_guest(&mut self, g: &mut Guest, p: Point) {
        if g.pending_shift.take().is_some() {
            route_event("remote-motion-resumed");
        }
        g.point = p;
        g.actual = p;
        g.synced = false;
        g.last_motion = Instant::now();
        self.d.input(p, g.injected, None);
        if g.buttons & 1 != 0 {
            self.drag(p);
        }
        if g.over_view != 0 && self.gesture.is_none() && self.hand.is_none() {
            self.view_send(p, None);
        }
    }
    fn apply(&mut self, g: &mut Guest, input: Input) {
        let p = g.point;
        match input {
            // Physical events ALWAYS go through the receiving OS, including
            // when an imported window owns focus. Only committed text goes
            // back into that window's original process.
            Input::Physical(scan, down) => self.physical(g, scan, down),
            Input::Button(button, down) => {
                let bit = 1 << button;
                if (g.buttons & bit != 0) == down {
                    return;
                }
                g.buttons ^= bit;
                g.last_motion = Instant::now();
                g.pending_shift = None;
                if down {
                    self.change_input_target(g);
                    if self.on_view(p) || g.over_view != 0 {
                        if let Some(v) = &self.view {
                            g.keyboard = ime::Target::View(v.id);
                        }
                        g.over_view |= bit;
                        self.view_press(p, button, false, true);
                        return;
                    }
                    g.keyboard = ime::Target::Desktop;
                    self.blur_view();
                    if button == 0 {
                        self.press(p);
                    }
                    g.injected |= bit;
                    self.d.input(p, g.injected, Some(&input));
                } else {
                    if g.injected & bit != 0 {
                        g.injected &= !bit;
                        self.d.input(p, g.injected, Some(&input));
                    }
                    if g.over_view & bit != 0 {
                        g.over_view &= !bit;
                        self.view_release(p, button);
                    } else if button == 0 {
                        self.release(p);
                    }
                }
            }
            Input::Scroll(_, _) if self.on_view(p) => {
                g.last_motion = Instant::now();
                g.pending_shift = None;
                wheel_route("scroll-over-view");
                self.view_send(p, Some(input));
            }
            Input::Scroll(_, _) => {
                wheel_route("scroll-desktop");
                self.d.input(p, g.injected, Some(&input));
            }
            // A driver cannot submit its own composition. These inputs
            // are only accepted from a viewer via a transfer-scoped Point.
            Input::Text(_) | Input::Key(_, _) => {}
        }
    }
    fn release_guest(&mut self, g: &mut Guest) {
        self.release_keys(g);
        for i in 0..3 {
            let bit = 1 << i;
            if g.injected & bit != 0 {
                g.injected &= !bit;
                self.d
                    .input(g.point, g.injected, Some(&Input::Button(i, false)));
            }
        }
        if g.over_view != 0 {
            self.cancel_presses();
        }
        self.role = Role::Local;
        self.last_buttons = self.d.sample().1;
        self.gate.reset();
    }
    fn exit(&mut self, mut g: Guest, p: Point, held: bool) {
        if p != g.point {
            self.move_guest(&mut g, p);
        }
        let carry = if held && g.buttons & 1 != 0 && self.hand.is_some() {
            self.depart()
        } else {
            self.release(p);
            None
        };
        self.release_guest(&mut g);
        if self.mac && !held && self.edge().depth(p, self.here.screen) == 0 {
            self.exit_move = Some((p, Instant::now()));
        }
        self.probe = None;
        self.gesture = None;
        self.send(Msg::Returned(g.seq, carry));
    }
    fn takeover_motion(&self, g: &mut Guest, actual: Point, age: Duration) -> bool {
        if actual.distance(g.actual) <= 2 || actual.distance(g.point) <= 2 {
            g.pending_shift = None;
            return false;
        }
        if self.mac || !self.on_view(g.point) {
            route_event("takeover-motion");
            return true;
        }
        // On Windows the compositor or a delayed absolute move can change
        // GetCursorPos after the viewer activates. Prefer real relative
        // movement from our foreground viewer over a shifted coordinate.
        let hardware = self.d.view_motion(age);
        let distance = self.here.screen.px(5) as u32;
        if hardware == Some(true) && actual.distance(g.point) >= distance {
            route_event("takeover-device");
            return true;
        }
        if let Some((anchor, since)) = g.pending_shift {
            // Some devices (including absolute pointers) do not deliver
            // relative reports. A sustained move still takes control.
            if since.elapsed() >= Duration::from_millis(16) && actual.distance(anchor) >= distance {
                route_event("takeover-continued");
                return true;
            }
        } else {
            g.pending_shift = Some((actual, Instant::now()));
            route_event(match hardware {
                Some(false) => "view-position-shift",
                Some(true) => "view-small-shift",
                None => "view-motion-unavailable",
            });
        }
        false
    }
    fn receiving(&mut self, mut g: Guest) {
        // OS window movement can lag a posted drag by one compositor frame.
        if g.buttons & 1 != 0 && self.probe.is_some() {
            self.drag(g.point);
        }
        // Always establish the actual cursor baseline first. Once synced
        // there is no need to query WindowServer again until the physical
        // takeover window opens or another event changes the target.
        if self.mac
            && g.synced
            && g.buttons == 0
            && g.last_motion.elapsed() < Duration::from_millis(32)
        {
            self.advertise_surface(&mut g);
            self.role = Role::Guest(g);
            return;
        }
        let (actual, buttons) = self.d.sample();
        if !self.here.screen.bounds().contains(actual) {
            if self.slot.is_some_and(|slot| slot.contains(actual))
                && !self.d.borrowed()
                && g.buttons == 0
                && g.last_motion.elapsed() >= Duration::from_millis(32)
            {
                route_event("takeover-extension");
                self.send(Msg::Reclaim(g.seq, self.here.screen.bounds().bound(actual)));
                self.release_guest(&mut g);
                self.last_buttons = 0;
                self.local();
            }
            return;
        }
        // WindowServer, DWM and cursor confinement can settle on a point
        // slightly different from the requested warp. An unmoving offset
        // isn't physical takeover. Remember the first settled position and
        // require an actual change from that baseline.
        let age = g.last_motion.elapsed();
        if !g.synced {
            g.actual = actual;
            g.synced = actual.distance(g.point) <= 2 || age >= Duration::from_millis(16);
        }
        if g.buttons == 0
            && age >= Duration::from_millis(32)
            && (buttons != 0 || self.takeover_motion(&mut g, actual, age))
        {
            if buttons != 0 {
                route_event("takeover-press");
            }
            self.send(Msg::Reclaim(g.seq, actual));
            self.release_guest(&mut g);
            self.gate.observe(g.point, self.here.screen, self.edge());
            self.last_buttons = 0;
            self.local();
        } else {
            self.advertise_surface(&mut g);
            self.role = Role::Guest(g);
        }
    }
    pub(crate) fn event(&mut self, e: NativeEvent) {
        #[cfg(target_os = "macos")]
        if e.kind == native::RETURN_RESULT {
            route_event(match e.a {
                1 => "return-position-sent",
                2 => "return-window-unmatched",
                3 => "return-window-excluded",
                _ => "return-position-refused",
            });
            return;
        }
        #[cfg(windows)]
        if e.kind == native::HEADER_RESULT {
            route_event(if e.a == 1 {
                "header-finished"
            } else {
                "header-interrupted"
            });
            return;
        }
        if e.kind == native::WATCHDOG || e.at.elapsed() > Duration::from_secs(1) {
            route_event(if e.kind != native::WATCHDOG {
                "event-backlog"
            } else {
                match e.a {
                    1 => "stream-timeout",
                    2 => "stream-disabled",
                    3 => "stream-heartbeat",
                    4 => "stream-ended",
                    5 => "panel-heartbeat",
                    6 => "fallback-start-failed",
                    7 => "fallback-position-failed",
                    _ => "watchdog",
                }
            });
            self.stop_motion(true);
            return;
        }
        if e.view {
            self.view_event(e);
            return;
        }
        if let Role::Drive(mut a) = self.role {
            if e.at < a.started {
                return;
            }
            // A trackpad's final movement and button-up can both arrive
            // between two worker polls. Commit the position before release.
            if matches!(e.kind, native::BUTTON | native::SCROLL)
                && a.direct.is_none()
                && self.d.continuous_pointer()
            {
                let (delta, buttons) = self.d.delta();
                if !self.advance_driver(&mut a, delta, buttons) {
                    return;
                }
                self.role = Role::Drive(a);
            }
            match e.kind {
                native::BUTTON if (0..=2).contains(&e.a) => {
                    if a.direct.is_some() {
                        return;
                    }
                    // Trackpad taps can begin and end in one poll period.
                    // The native event pair preserves them. The sampled
                    // button mask remains a fallback for an ongoing drag.
                    let bit = 1u8 << e.a;
                    let down = e.b != 0;
                    if (a.buttons & bit != 0) != down {
                        a.buttons ^= bit;
                        if e.a == 0 && !down && a.accepted {
                            a.carried = None;
                        }
                        self.send(Msg::Action(a.seq, Input::Button(e.a as u8, down)));
                    }
                    a.last_button_event = Some(Instant::now());
                    self.role = Role::Drive(a);
                }
                native::PAUSE_KEYS => {
                    for key in a.keys.release() {
                        self.send(Msg::Action(a.seq, Input::Physical(key, false)));
                    }
                    self.role = Role::Drive(a);
                }
                native::DISMISS | native::BLUR => {
                    route_event(match (e.kind, e.a) {
                        (native::BLUR, 1) => "direct-focus-left",
                        (native::BLUR, 2) => "control-focus-left",
                        (native::BLUR, 3) => "control-focus-lost",
                        _ => "control-dismissed",
                    });
                    self.stop_motion(true);
                }
                _ => {
                    if let Some(i) = translate(e) {
                        if matches!(i, Input::Scroll(..)) {
                            wheel_route("scroll-from-control");
                        }
                        if let Input::Physical(scan, down) = i {
                            if !a.keys.update(scan, down) {
                                return;
                            }
                            self.role = Role::Drive(a);
                        }
                        self.send(Msg::Action(a.seq, i));
                    }
                }
            }
        }
    }
    fn stop_motion(&mut self, notify: bool) {
        self.exit_move = None;
        self.pending_return = None;
        self.seam_release = None;
        self.gate.reset();
        self.probe = None;
        self.gesture = None;
        match self.role {
            Role::Drive(d) => {
                let p = self.edge().opposite().project(
                    d.path.point(),
                    self.peer.unwrap().screen,
                    self.here.screen,
                    self.here.screen.px(20),
                );
                self.home(p);
                if notify {
                    self.send(Msg::Leave(d.seq));
                }
                if let Some(id) = d.carried {
                    self.end(id, None, true);
                }
            }
            Role::Guest(mut g) => {
                self.release_guest(&mut g);
                if notify {
                    self.send(Msg::Leave(g.seq));
                }
            }
            Role::Local => {}
        }
        self.cancel_presses();
        if let Some(h) = self.hand.take() {
            self.end(h.c.id, None, true);
        }
    }
    fn reset(&mut self) {
        self.stop_motion(true);
        self.command(Command::Recall);
        self.command(Command::Return);
    }
}
impl<D: Desktop> Drop for Session<D> {
    fn drop(&mut self) {
        self.reset();
        self.close_slot();
    }
}

fn translate(e: NativeEvent) -> Option<Input> {
    let i = match e.kind {
        native::PHYSICAL if !e.view && matches!(e.b, 0 | 1) => {
            let code = u16::try_from(e.a).ok()?;
            let scan = if crate::MAC {
                macdows_core::keys::from_mac(code)?
            } else {
                code
            };
            Input::Physical(scan, e.b == 1)
        }
        native::KEY if e.view => Input::Key(e.a.try_into().ok()?, e.b.try_into().ok()?),
        native::TEXT if e.view => Input::Text(e.text),
        native::SCROLL => Input::Scroll(e.a.clamp(-3840, 3840), e.b.clamp(-3840, 3840)),
        _ => return None,
    };
    i.valid().then_some(i)
}
