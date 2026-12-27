#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod cli;
#[allow(dead_code)]
mod media;
#[allow(dead_code)]
mod native;
mod net;
mod platform;
mod share;
mod ui;
#[allow(dead_code)]
mod wire;

use eframe::egui::{self, ViewportCommand};
use net::{Link, Msg};
use platform as os;
use share::{Capture, Source, Viewer};
use std::{
    net::Ipv4Addr,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

const MAC: bool = cfg!(target_os = "macos");
const PEER: &str = if MAC { "Windows" } else { "Mac" };

fn main() -> std::process::ExitCode {
    if std::env::args_os().len() > 1 && std::env::args_os().nth(1).is_some_and(|x| x == "map-edge")
    {
        return cli::run();
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([736., 568.])
            .with_min_inner_size([660., 535.])
            .with_icon(ui::icon())
            .with_title("Macdows"),
        centered: true,
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Macdows",
        opts,
        Box::new(|cc| {
            ui::style(&cc.egui_ctx);
            Ok(Box::new(App::new()))
        }),
    ) {
        eprintln!("{err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn ratio(n: i32, len: i32) -> u16 {
    macdows_core::map_edge_offset(
        n.clamp(0, (len - 1).max(0)) as u32,
        len.max(0) as u32,
        65536,
    )
    .unwrap_or(0) as u16
}
fn scale(n: u16, len: i32) -> i32 {
    macdows_core::map_edge_offset(n as u32, 65536, len.max(0) as u32).unwrap_or(0) as i32
}
fn near(x: i32, width: i32, right: bool) -> bool {
    if right {
        x >= width - 2 && x < width
    } else {
        (0..=1).contains(&x)
    }
}
fn inset(width: i32, right: bool) -> i32 {
    if right { width - 20 } else { 19 }
}

type Connecting = Receiver<Result<Link, String>>;
enum Mode {
    Local,
    Request(Instant),
    Control {
        since: Instant,
        center: Option<(i32, i32)>,
    },
    Receiving,
}
struct App {
    discovery: Receiver<Ipv4Addr>,
    found: Vec<Ipv4Addr>,
    addr: String,
    local: String,
    incoming: Option<Connecting>,
    pending: Option<Connecting>,
    link: Option<Link>,
    msg: String,
    notice: Instant,
    mode: Mode,
    right: bool,
    peer_ready: bool,
    controls: Option<os::Controls>,
    cooldown: Instant,
    edge: Option<Instant>,
    edge_armed: bool,
    drag: Option<(Source, i32, i32)>,
    button: bool,
    sharing: Option<Capture>,
    viewer: Option<Viewer>,
    sequence: u64,
    drag_enabled: bool,
    choices: Option<Vec<Source>>,
    access: bool,
    screen: bool,
    checked: Instant,
}
impl App {
    fn new() -> Self {
        let mut msg = String::new();
        let incoming = if MAC {
            net::listen()
                .map_err(|e| msg = format!("端口不可用，检查是否已经打开 Macdows。{e}"))
                .ok()
        } else {
            None
        };
        Self {
            discovery: net::discover(),
            found: vec![],
            addr: String::new(),
            local: net::local_ip(),
            incoming,
            pending: None,
            link: None,
            msg,
            notice: Instant::now(),
            mode: Mode::Local,
            right: !MAC,
            peer_ready: false,
            controls: None,
            cooldown: Instant::now(),
            edge: None,
            edge_armed: false,
            drag: None,
            button: false,
            sharing: None,
            viewer: None,
            sequence: 0,
            drag_enabled: false,
            choices: None,
            access: os::access(),
            screen: os::screen(),
            checked: Instant::now(),
        }
    }
    fn paired(&self) -> bool {
        self.link.as_ref().is_some_and(Link::paired)
    }
    fn send(&self, m: Msg) {
        if let Some(link) = &self.link {
            link.send(m);
        }
    }
    fn note(&mut self, s: impl Into<String>) {
        self.notice = Instant::now();
        self.msg = s.into();
    }
    fn local_control(&mut self) {
        if let Some(c) = &mut self.controls {
            c.release();
        }
        self.mode = Mode::Local;
        self.cooldown = Instant::now() + Duration::from_millis(550);
        self.edge = None;
        self.edge_armed = false;
        self.drag = None;
    }
    fn disconnect(&mut self, reason: &str) {
        self.local_control();
        self.controls = None;
        self.link = None;
        self.sharing = None;
        self.choices = None;
        self.viewer = None;
        self.drag_enabled = false;
        self.peer_ready = false;
        self.note(reason);
    }
    fn toggle(&mut self, on: bool) {
        self.stop_control();
        self.controls = if on && os::access() {
            os::Controls::new()
        } else {
            None
        };
        if on && self.controls.is_none() {
            self.note("请先允许辅助功能，再启用键鼠共享。");
        }
        self.send(Msg::Ready(self.controls.is_some()));
    }
    fn stop_control(&mut self) {
        if !matches!(self.mode, Mode::Local) {
            self.send(Msg::Leave);
        }
        self.local_control();
    }
    fn start_share(&mut self, source: Source) {
        if !self.screen || !self.paired() || !source.valid() {
            self.note("窗口不可用，请重新选择。");
            return;
        }
        self.stop_share();
        self.sequence += 1;
        self.send(Msg::Share(self.sequence, source.title.clone()));
        let slot = self.link.as_ref().unwrap().outgoing.clone();
        self.sharing = Some(Capture::start(self.sequence, source, slot));
        self.edge_armed = false;
        self.choices = None;
        self.drag = None;
    }
    fn stop_share(&mut self) {
        if let Some(cap) = self.sharing.take() {
            self.send(Msg::End(cap.id));
            if let Some(c) = &mut self.controls {
                c.release();
            }
        }
    }
    fn connect(&mut self) {
        if let Ok(ip) = self.addr.trim().parse::<Ipv4Addr>()
            && net::lan(ip)
        {
            self.pending = Some(net::dial(ip));
            self.msg.clear();
        } else {
            self.note("请输入 Mac 显示的局域网 IPv4 地址。");
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.checked = Instant::now();
            if !self.paired() {
                self.local = net::local_ip();
            }
            self.access = os::access();
            self.screen = os::screen();
            if !self.access && self.controls.is_some() {
                self.toggle(false);
            }
            if !self.screen {
                self.drag_enabled = false;
                self.stop_share();
            }
        }
        if self.notice.elapsed() > Duration::from_secs(8) {
            self.msg.clear();
        }
        for addr in self.discovery.try_iter() {
            if !self.found.contains(&addr) && self.found.len() < 16 {
                if self.addr.is_empty() {
                    self.addr = addr.to_string();
                }
                self.found.push(addr);
            }
        }
        if let Some(result) = self
            .incoming
            .as_ref()
            .or(self.pending.as_ref())
            .and_then(|r| r.try_recv().ok())
        {
            self.pending = None;
            match result {
                Ok(link) if self.link.is_none() => {
                    self.link = Some(link);
                    self.msg.clear();
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
                Err(e) if self.link.is_none() => self.note(e),
                _ => {}
            }
        }
        for _ in 0..192 {
            let Some(link) = &mut self.link else { break };
            match link.rx.try_recv() {
                Err(TryRecvError::Disconnected) => {
                    self.disconnect("连接已断开，已恢复本机操作。");
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Ok(Msg::Approve) => {
                    link.agreed = true;
                    if link.paired() {
                        self.begin();
                    }
                }
                Ok(m) if link.paired() => self.receive(ctx, m),
                _ => {}
            }
        }
        if let (Some(view), Some(link)) = (&mut self.viewer, &self.link) {
            let frame = link.incoming.lock().unwrap().take();
            if let Some((id, bytes)) = frame
                && view.id == id
            {
                view.frame(ctx, &bytes);
            }
        }
        if self.sharing.as_ref().is_some_and(|s| !s.alive()) {
            self.stop_share();
            self.note("共享已结束。请保持窗口可见，并检查录屏权限。");
        }
    }
    fn begin(&mut self) {
        self.toggle(self.access);
        if !MAC {
            self.send(Msg::Layout(!self.right));
        }
    }
    fn receive(&mut self, ctx: &egui::Context, m: Msg) {
        match m {
            Msg::Ready(ok) => {
                self.peer_ready = ok;
                if !ok {
                    self.stop_control();
                }
            }
            Msg::Layout(right) => {
                self.stop_control();
                self.right = right;
            }
            Msg::Enter(y)
                if matches!(self.mode, Mode::Local)
                    && self.controls.is_some()
                    && self.peer_ready =>
            {
                self.local_control();
                self.mode = Mode::Receiving;
                let (w, h) = os::size();
                self.controls
                    .as_mut()
                    .unwrap()
                    .move_to(inset(w, self.right), scale(y, h));
                self.send(Msg::Granted);
            }
            Msg::Enter(_) => self.send(Msg::Leave),
            Msg::Granted if matches!(self.mode, Mode::Request(_)) => {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.mode = Mode::Control {
                    since: Instant::now(),
                    center: None,
                };
            }
            Msg::Leave => self.local_control(),
            Msg::Return(y) if matches!(self.mode, Mode::Control { .. }) => {
                self.local_control();
                let (w, h) = os::size();
                os::warp(inset(w, self.right), scale(y, h));
            }
            Msg::Move(dx, dy) if matches!(self.mode, Mode::Receiving) => {
                let (w, h) = os::size();
                let (x, y) = os::cursor();
                let (tx, ty) = (
                    (x + dx.clamp(-1600, 1600)).clamp(0, w - 1),
                    (y + dy.clamp(-1600, 1600)).clamp(0, h - 1),
                );
                if near(tx, w, self.right) && ((dx > 0 && self.right) || (dx < 0 && !self.right)) {
                    self.send(Msg::Return(ratio(ty, h)));
                    self.local_control();
                } else if let Some(c) = &mut self.controls {
                    c.move_to(tx, ty);
                }
            }
            Msg::Action(a) if matches!(self.mode, Mode::Receiving) => {
                if let Some(c) = &mut self.controls {
                    c.apply(a);
                }
            }
            Msg::Point(id, x, y, action) if matches!(self.mode, Mode::Local) => {
                if let (Some(s), Some(c)) = (&self.sharing, &mut self.controls)
                    && s.id == id
                {
                    let click = action.is_some();
                    if !s.src.point(x, y, action, c) && click {
                        self.send(Msg::Note("请在原电脑上将共享窗口置于前台。".into()));
                    }
                }
            }
            Msg::Share(id, title) => {
                self.viewer = Some(Viewer::new(
                    id,
                    title
                        .chars()
                        .filter(|ch| !ch.is_control())
                        .take(90)
                        .collect(),
                ));
            }
            Msg::Close(id) if self.sharing.as_ref().is_some_and(|s| s.id == id) => {
                self.stop_share()
            }
            Msg::End(id) if self.viewer.as_ref().is_some_and(|s| s.id == id) => self.viewer = None,
            Msg::Note(_) => self.note("请在原电脑上将共享窗口置于前台。"),
            _ => {}
        }
    }
    fn request(&mut self, y: i32) {
        if self.peer_ready && self.controls.is_some() && matches!(self.mode, Mode::Local) {
            self.mode = Mode::Request(Instant::now());
            self.send(Msg::Enter(ratio(y, os::size().1)));
        }
    }
    fn edges(&mut self) {
        if Instant::now() < self.cooldown {
            return;
        }
        let (w, h) = os::size();
        let (x, y) = os::cursor();
        let pressed = os::down();
        let at_edge = near(x, w, self.right) && y > 2 && y < h - 3;
        if x > 10 && x < w - 10 && !pressed {
            self.edge_armed = true;
        }
        if self.drag_enabled && self.sharing.is_none() && pressed && !self.button && !at_edge {
            self.drag = share::windows()
                .into_iter()
                .find(|s| {
                    s.win.is_focused().unwrap_or(false)
                        && s.win
                            .x()
                            .is_ok_and(|l| x >= l && x < l + s.win.width().unwrap_or(0) as i32)
                        && s.win.y().is_ok_and(|t| (t..t + 80).contains(&y))
                })
                .and_then(|s| Some((s.clone(), s.win.x().ok()?, s.win.y().ok()?)));
        }
        self.button = pressed;
        if pressed {
            self.edge = None;
            if at_edge
                && self.drag_enabled
                && let Some((src, sx, sy)) = self.drag.take()
                && ((src.win.x().unwrap_or(sx) - sx).abs() > 20
                    || (src.win.y().unwrap_or(sy) - sy).abs() > 20)
                && src.win.is_focused().unwrap_or(false)
            {
                self.start_share(src);
            }
        } else {
            self.drag = None;
            if self.edge_armed && at_edge && self.peer_ready && self.controls.is_some() {
                if self.edge.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(80)
                {
                    self.request(y);
                }
            } else {
                self.edge = None;
            }
        }
    }
    fn drive(&mut self, ctx: &egui::Context) {
        let Mode::Control { since, center } = self.mode else {
            return;
        };
        if !ctx.input(|i| i.focused) {
            if center.is_some() || since.elapsed() > Duration::from_secs(3) {
                self.stop_control();
                self.note("请点击控制按钮让 Macdows 获得焦点。");
            }
            return;
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);
        let Some(p) = ctx.input(|i| i.viewport().inner_rect.map(|r| r.center())) else {
            return;
        };
        let scale = if MAC { 1. } else { ctx.pixels_per_point() };
        let next = ((p.x * scale) as i32, (p.y * scale) as i32);
        let pos = os::cursor();
        if next != pos {
            os::warp(next.0, next.1);
        }
        self.mode = Mode::Control {
            since,
            center: Some(next),
        };
        if let Some(prev) = center {
            let delta = (pos.0 - prev.0, pos.1 - prev.1);
            if delta != (0, 0) {
                self.send(Msg::Move(delta.0, delta.1));
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let Some(a) = os::translate(&event) {
                    self.send(Msg::Action(a));
                }
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.stop_control();
            self.choices = None;
        }
        if self.paired() {
            match self.mode {
                Mode::Control { .. } => self.drive(ctx),
                Mode::Request(t) if t.elapsed() > Duration::from_secs(2) => self.stop_control(),
                Mode::Local if self.controls.is_some() || self.drag_enabled => self.edges(),
                _ => {}
            }
        }
        self.draw(ctx);
        let ms = match self.mode {
            Mode::Control { .. } | Mode::Receiving => 7,
            _ if self.paired() => 15,
            _ => 80,
        };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }
}
