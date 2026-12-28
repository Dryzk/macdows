//! Startup, device discovery, pairing and the dashboard lifecycle.

mod cli;
#[cfg(all(windows, feature = "desktop-test"))]
mod dashboard_probe;
#[cfg(windows)]
mod extension;
mod language;
mod layout;
mod tray;
#[cfg(feature = "desktop-test")]
mod tray_probe;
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
        #[cfg(feature = "desktop-test")]
        if arg == "--tray-probe" {
            return tray_probe::run();
        }
        #[cfg(all(windows, feature = "desktop-test"))]
        if arg == "--dashboard-probe" {
            return dashboard_probe::run();
        }
        #[cfg(windows)]
        if arg == "--display-lease" {
            return extension::run();
        }
        #[cfg(windows)]
        if arg == "--window-guard" {
            return recovery::run_guard();
        }
        if arg == "--diagnostics" {
            #[cfg(windows)]
            println!("ZakoVDD: {:?}", extension::Adapter::detect());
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
    #[cfg(windows)]
    if tray::reopen() {
        return std::process::ExitCode::SUCCESS;
    }
    match launch() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            std::process::ExitCode::FAILURE
        }
    }
}

// Keep dashboard rendering independent from the D3D11 window streams.
// The Windows swap chain presents an opaque frame after the entire UI pass.
fn dashboard_options() -> eframe::NativeOptions {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([736., 568.])
            .with_min_inner_size([660., 568.])
            .with_icon(ui::icon())
            .with_title("Macdows"),
        centered: true,
        ..Default::default()
    };
    #[cfg(windows)]
    {
        let mut options = options;
        options.renderer = eframe::Renderer::Wgpu;
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
        {
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
            setup.power_preference = wgpu::PowerPreference::LowPower;
        }
        options.wgpu_options.present_mode = wgpu::PresentMode::Fifo;
        options.wgpu_options.desired_maximum_frame_latency = Some(2);
        options
    }
    #[cfg(not(windows))]
    options
}

fn launch() -> eframe::Result {
    let open = |options| {
        eframe::run_native(
            "Macdows",
            options,
            Box::new(|cc| {
                ui::style(&cc.egui_ctx);
                let mut app = App::new(cc.egui_ctx.clone());
                app.tray = tray::Tray::install(cc);
                app.refresh_menu();
                Ok(Box::new(app))
            }),
        )
    };
    let result = open(dashboard_options());
    // An older driver or a remote session may have no compatible DX12
    // adapter. Keep the previous startup path available on those systems.
    #[cfg(windows)]
    if matches!(result, Err(eframe::Error::Wgpu(_))) {
        let mut fallback = dashboard_options();
        fallback.renderer = eframe::Renderer::Glow;
        return open(fallback);
    }
    result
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
    tray: Option<tray::Tray>,
    share_clipboard: bool,
    page: Page,
    language: Language,
    #[cfg(windows)]
    missing: Option<Vec<recovery::Candidate>>,
    discovery: Receiver<wire::NetworkChange>,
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
    status: Option<std::sync::Arc<Status>>,
    layout: Layout,
    access: bool,
    screen: bool,
    checked: Instant,
}

impl App {
    fn new(ctx: egui::Context) -> Self {
        let mut msg = String::new();
        let incoming = if MAC {
            let wake = ctx.clone();
            wire::listen(move || wake.request_repaint())
                .map_err(|_| msg = "端口不可用，检查是否已经打开 Macdows。".into())
                .ok()
        } else {
            None
        };
        Self {
            tray: None,
            #[cfg(windows)]
            missing: None,
            page: Page::Home,
            language: Language::load(),
            share_clipboard: layout::clipboard(),
            discovery: wire::discover(move || ctx.request_repaint()),
            found: vec![],
            addr: String::new(),
            local: if MAC { wire::local_ip() } else { "…".into() },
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

    fn begin(&mut self, ctx: &egui::Context) {
        let Some(link) = self.link.take() else {
            return;
        };
        let wake = ctx.clone();
        let service = Service::start(link, self.layout, self.share_clipboard, move || {
            tray::wake(&wake)
        });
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

    fn set_sharing(&mut self, share: bool) {
        if self.share_clipboard == share {
            return;
        }
        self.share_clipboard = share;
        if let Some(service) = &self.service {
            service.share_clipboard(share);
        }
        if !layout::store("clipboard.json", &share) {
            self.note("设置未能保存。");
        }
    }

    fn set_options(&mut self, options: wire::TransferOptions) {
        if options != self.layout.options {
            self.layout = layout::update(self.layout, self.layout.mac);
            self.layout.options = options;
            self.publish_settings();
        }
    }

    fn connect(&mut self) {
        #[cfg(windows)]
        self.extension.refresh();
        if let Ok(ip) = self.addr.trim().parse::<Ipv4Addr>()
            && wire::lan(ip)
        {
            self.pending = Some(wire::dial(ip));
            self.msg.clear();
        } else {
            self.note("请输入 Mac 显示的局域网 IPv4 地址。");
        }
    }

    fn open_settings(&mut self) {
        #[cfg(windows)]
        self.extension.refresh();
        self.page = Page::Settings;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if MAC && self.checked.elapsed() > Duration::from_secs(2) {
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
        for change in self.discovery.try_iter() {
            match change {
                wire::NetworkChange::Local(ip) => self.local = ip,
                wire::NetworkChange::Peer(addr) => {
                    if self.addr.is_empty() {
                        self.addr = addr.to_string();
                    }
                    self.found.push(addr);
                }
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
                    self.reveal();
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
                        self.begin(ctx);
                    }
                }
                Err(TryRecvError::Empty) => {}
                _ => self.disconnect("配对已取消或超时。"),
            }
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
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        ui::BACKGROUND.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        if !self.handle_menu(ctx) {
            self.refresh_menu();
            if self.pending.is_some() || self.link.is_some() {
                #[cfg(windows)]
                unsafe {
                    tray::md_tray_pairing_tick()
                };
                #[cfg(target_os = "macos")]
                ctx.request_repaint_after(Duration::from_millis(85));
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.page = Page::Home;
            self.command(Command::Local);
        }
        self.draw(ctx);
        self.refresh_menu();
        // Windows discovery and the session worker wake the dashboard when
        // their visible state changes. egui schedules its own caret and hover.
        if self.link.is_some() || self.pending.is_some() {
            ctx.request_repaint_after(Duration::from_millis(85));
        } else if MAC {
            // The Mac listener wakes us on a pairing request. Poll permission
            // changes only while the dashboard is visible.
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        if !self.msg.is_empty() {
            let remaining = Duration::from_secs(8).saturating_sub(self.notice.elapsed());
            ctx.request_repaint_after(remaining.max(Duration::from_millis(32)));
        }
    }
}
