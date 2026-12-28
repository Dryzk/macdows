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

mod direct;
mod driver;
mod events;
mod guest;
mod ime;
mod messages;
pub mod service;
#[cfg(test)]
mod tests;
mod transfer;
mod windows;

pub use service::{Activity, Command, Status, WindowAction};
use transfer::*;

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
// Only report which path was used, once per burst. Never record amounts,
// direction, devices, position, source identity or event contents.
fn route_burst(label: &'static str) {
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
    still_pointer: Option<(Point, Instant)>,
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
    // Keep the interaction targets hot. Other windows have independent
    // capture, geometry, minimization, caret and rendering state.
    other_sources: Vec<Outgoing<D::Feed>>,
    other_views: Vec<Portal>,
    out: Option<Outgoing<D::Feed>>,
    view: Option<Portal>,
    probe: Option<Probe>,
    hand: Option<Hand>,
    gesture: Option<Gesture>,
}

impl<D: Desktop> Session<D> {
    pub(crate) fn new(d: D, link: Link, layout: Layout, mac: bool) -> Self {
        let here = Display::read(&d);
        link.video.set_fps(layout.options.fps);
        let session = Self {
            last_buttons: d.sample().1,
            still_pointer: None,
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
            other_sources: Vec::new(),
            other_views: Vec::new(),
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
            sharing: self.link.clipboard().epoch().is_some(),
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
            windows: self.window_list(),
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
            Command::Window(id, action) => self.window_command(id, action),
            Command::Layout(l) => {
                if !l.options.valid() {
                    return;
                }
                self.link.video.set_fps(l.options.fps);
                let same_edge = l.mac == self.layout.mac;
                if self.layout.mac != l.mac {
                    self.stop_motion(true);
                }
                if same_edge && self.ready() {
                    self.peer_ready = Some(l);
                }
                self.layout = l;
                self.waiting = Instant::now();
                self.gate.reset();
                self.send(Msg::Layout(l));
                if same_edge && self.arranged.is_some() {
                    self.send(Msg::Prepared(l));
                }
            }
            Command::Local => self.stop_motion(true),
            Command::ReturnAll => self.reset(),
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
            Role::Drive(driver) => {
                self.still_pointer = None;
                self.drive(driver)
            }
            Role::Guest(mut guest) => {
                self.still_pointer = None;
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
        if !layout.options.valid() {
            return;
        }
        if layout.revision > self.layout.revision
            || (layout.revision == self.layout.revision && self.mac && self.layout != layout)
        {
            if self.layout.mac != layout.mac {
                self.stop_motion(true);
            }
            let same_edge = layout.mac == self.layout.mac;
            if same_edge && self.ready() {
                self.peer_ready = Some(layout);
            }
            self.link.video.set_fps(layout.options.fps);
            self.layout = layout;
            self.waiting = Instant::now();
            if same_edge && self.arranged.is_some() {
                self.send(Msg::Prepared(layout));
            }
            self.gate.reset();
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
        while let Some(src) = &self.out {
            self.end(src.id, None, true);
        }
        while let Some(view) = &self.view {
            self.end(view.id, None, true);
        }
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
