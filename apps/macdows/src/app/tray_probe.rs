//! Exercise this process's real native close button and tray actions without
//! opening a listener, connecting to another computer or reading preferences.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

unsafe extern "C" {
    fn md_test_tray_schedule(action: i32);
    fn md_test_tray_visible() -> i32;
}

pub(super) fn fixture() -> App {
    App {
        tray: None,
        page: Page::Home,
        language: Language::System,
        share_clipboard: true,
        #[cfg(windows)]
        missing: None,
        discovery: std::sync::mpsc::channel().1,
        found: vec![],
        addr: String::new(),
        local: "192.0.2.10".into(),
        incoming: None,
        pending: None,
        link: None,
        msg: String::new(),
        notice: Instant::now(),
        service: None,
        #[cfg(windows)]
        extension: extension::ScreenLease::new(),
        status: None,
        layout: Layout {
            mac: Edge::Left,
            options: Default::default(),
            revision: 0,
        },
        access: true,
        screen: true,
        checked: Instant::now(),
    }
}

struct Probe {
    app: App,
    phase: i32,
    success: Arc<AtomicBool>,
}

impl eframe::App for Probe {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
        input.hovered_files.clear();
        input.dropped_files.clear();
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.app.tray.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.app.update(ctx, frame);
        let visible = unsafe { md_test_tray_visible() } != 0;
        let action = match self.phase {
            0 if visible => 0,
            1 if !visible => 2,
            2 if visible && self.app.page == Page::Settings => 0,
            3 if !visible => 1,
            4 if visible && self.app.page == Page::Home => 0,
            5 if !visible => 8,
            6 if self.app.tray.as_ref().is_some_and(|t| t.exiting) => {
                self.success.store(true, Ordering::Relaxed);
                return;
            }
            _ => return,
        };
        println!("tray test step {} visible={visible}", self.phase);
        self.phase += 1;
        unsafe { md_test_tray_schedule(action) };
    }
}

pub(super) fn run() -> std::process::ExitCode {
    let success = Arc::new(AtomicBool::new(false));
    let result = success.clone();
    let mut opts = dashboard_options();
    opts.viewport = opts
        .viewport
        .with_active(false)
        .with_title("Macdows · Tray test");
    // No test process may be left behind if a platform drops a wake-up.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(10));
        std::process::exit(2);
    });
    let run = eframe::run_native(
        "Macdows tray test",
        opts,
        Box::new(move |cc| {
            ui::style(&cc.egui_ctx);
            let mut app = fixture();
            app.tray = tray::Tray::install(cc);
            app.refresh_menu();
            Ok(Box::new(Probe {
                app,
                phase: 0,
                success: result,
            }))
        }),
    );
    if run.is_ok() && success.load(Ordering::Relaxed) {
        println!("tray test passed");
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}
