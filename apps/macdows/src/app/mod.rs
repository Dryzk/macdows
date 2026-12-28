//! Startup, device discovery, pairing and the dashboard lifecycle.

mod cli;
#[cfg(windows)]
mod extension;
mod language;
mod layout;
use language::Language;
#[cfg(target_os = "macos")]
mod self_test;
mod ui;

#[cfg(windows)]
use crate::platform::recovery;
use crate::{MAC, native, platform as os, session, wire};
use eframe::egui::{self, ViewportCommand};
use macdows_core::Edge;
use session::{Activity, Command, Status, service::Service};
use std::{
    net::Ipv4Addr,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
use wire::{Layout, Link, Msg};

const PEER: &str = if MAC { "Windows" } else { "Mac" };

pub fn run() -> std::process::ExitCode {
    if let Some(arg) = std::env::args_os().nth(1) {
        #[cfg(windows)]
        if arg == "--display-lease" {
            return extension::run();
        }
        #[cfg(windows)]
        if arg == "--window-guard" {
            return recovery::run_guard();
        }
        if arg == "--diagnostics" {
            println!(
                "Macdows {} build={} unlocked={} accessibility={} capture={}",
                env!("CARGO_PKG_VERSION"),
                env!("MACDOWS_BUILD"),
                native::unlocked(),
                os::access(),
                os::screen()
            );
            return std::process::ExitCode::SUCCESS;
        }
        #[cfg(target_os = "macos")]
        if arg == "--self-test" || arg == "--self-test-editor" {
            return self_test::run(arg == "--self-test-editor");
        }
        if arg == "map-edge" {
            return cli::run();
        }
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([736., 568.])
            .with_min_inner_size([660., 568.])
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

type Connecting = Receiver<Result<Link, String>>;
#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Settings,
    Windows,
}

struct App {
    share_clipboard: bool,
    page: Page,
    language: Language,
    #[cfg(windows)]
    missing: Option<Vec<recovery::Candidate>>,
    discovery: Receiver<Ipv4Addr>,
    found: Vec<Ipv4Addr>,
    addr: String,
    local: String,
    incoming: Option<Connecting>,
    pending: Option<Connecting>,
    link: Option<Link>,
    msg: String,
    notice: Instant,
    service: Option<Service>,
    #[cfg(windows)]
    extension: extension::ScreenLease,
    status: Option<Status>,
    layout: Layout,
    access: bool,
    screen: bool,
    checked: Instant,
}

impl App {
    fn new() -> Self {
        let mut msg = String::new();
        let incoming = if MAC {
            wire::listen()
                .map_err(|_| msg = "端口不可用，检查是否已经打开 Macdows。".into())
                .ok()
        } else {
            None
        };
        Self {
            #[cfg(windows)]
            missing: None,
            page: Page::Home,
            language: Language::load(),
            share_clipboard: layout::clipboard(),
            discovery: wire::discover(),
            found: vec![],
            addr: String::new(),
            local: wire::local_ip(),
            incoming,
            pending: None,
            link: None,
            msg,
            notice: Instant::now(),
            service: None,
            #[cfg(windows)]
            extension: extension::ScreenLease::new(),
            status: None,
            layout: layout::read(),
            access: os::access(),
            screen: os::screen(),
            checked: Instant::now(),
        }
    }

    fn paired(&self) -> bool {
        self.service.is_some()
    }

    fn note(&mut self, s: impl Into<String>) {
        self.notice = Instant::now();
        self.msg = s.into();
    }

    fn disconnect(&mut self, s: &str) {
        self.link = None;
        self.service = None;
        #[cfg(windows)]
        self.extension.end();
        if self.page == Page::Windows {
            self.page = Page::Home;
        }
        self.status = None;
        self.note(s);
    }

    fn begin(&mut self) {
        let Some(link) = self.link.take() else {
            return;
        };
        let service = Service::start(link, self.layout, self.share_clipboard);
        self.status = service.snapshot();
        self.service = Some(service);
        self.msg.clear();
    }

    fn command(&self, cmd: Command) {
        if let Some(service) = &self.service {
            service.send(cmd);
        }
    }

    fn choose(&mut self, edge: Edge) {
        if self.layout.mac == edge {
            return;
        }
        self.layout = layout::update(self.layout, edge);
        self.publish_settings();
    }

    fn publish_settings(&mut self) {
        if !layout::save(self.layout) {
            self.note("设置未能保存。");
        }
        self.command(Command::Layout(self.layout));
    }

    fn connect(&mut self) {
        if let Ok(ip) = self.addr.trim().parse::<Ipv4Addr>()
            && wire::lan(ip)
        {
            self.pending = Some(wire::dial(ip));
            self.msg.clear();
        } else {
            self.note("请输入 Mac 显示的局域网 IPv4 地址。");
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.checked = Instant::now();
            if !self.paired() {
                self.local = wire::local_ip();
            }
            self.access = os::access();
            self.screen = os::screen();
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
                Ok(link) if self.link.is_none() && !self.paired() => {
                    self.page = Page::Home;
                    self.link = Some(link);
                    self.msg.clear();
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
                Err(e) if self.link.is_none() && !self.paired() => self.note(e),
                _ => {}
            }
        }

        if let Some(link) = &mut self.link {
            match link.rx.try_recv() {
                Ok(Msg::Approve) => {
                    link.agreed = true;
                    if link.paired() {
                        self.begin();
                    }
                }
                Err(TryRecvError::Empty) => {}
                _ => self.disconnect("配对已取消或超时。"),
            }
        }
        if let Some(note) = self.service.as_ref().and_then(Service::clipboard_notice) {
            self.note(note);
        }
        if let Some(service) = &self.service {
            if let Some(s) = service.snapshot() {
                if s.layout.revision >= self.layout.revision && s.layout != self.layout {
                    self.layout = s.layout;
                    if !layout::save(self.layout) {
                        self.note("设置未能保存。");
                    }
                }
                if let Some((stamp, n)) = s.notice
                    && stamp > self.notice
                {
                    self.note(n);
                }
                self.status = Some(s);
            } else {
                self.disconnect("连接已断开，键鼠已返回本机。");
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.page = Page::Home;
            self.command(Command::Local);
        }
        self.draw(ctx);
        // Session input and capture have their own event loops. The
        // dashboard only needs frequent refreshes while pairing.
        let ms = if self.link.is_some() || self.pending.is_some() {
            85
        } else if self.paired() {
            160
        } else {
            320
        };
        ctx.request_repaint_after(Duration::from_millis(ms));
    }
}
