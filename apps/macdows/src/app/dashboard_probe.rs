//! Opt-in presentation test. No discovery, pairing, clipboard worker or
//! stored preferences. Only inspect the colours of this process's test panel.
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};

#[derive(Default)]
struct Probe {
    started: AtomicBool,
    done: AtomicBool,
    redraws: AtomicUsize,
    stress: AtomicBool,
    idle: AtomicUsize,
    requested: AtomicUsize,
    frames: AtomicUsize,
    blanks: AtomicUsize,
}

struct TestPanel {
    app: App,
    state: Arc<Probe>,
}

impl eframe::App for TestPanel {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        input.events.clear();
        input.hovered_files.clear();
        input.dropped_files.clear();
    }

    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(v)
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.state.done.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if self.state.started.load(Ordering::Relaxed) {
            self.state.redraws.fetch_add(1, Ordering::Relaxed);
            if !self.state.stress.load(Ordering::Relaxed) {
                self.state.idle.fetch_add(1, Ordering::Relaxed);
                if !ctx.repaint_causes().is_empty() {
                    self.state.requested.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        self.app.update(ctx, frame);
        if self.state.stress.load(Ordering::Relaxed) {
            ctx.request_repaint();
        }
    }
}

fn sample(title: &str, state: &Probe, ctx: &egui::Context) {
    let title: Vec<_> = title.encode_utf16().chain([0]).collect();
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    let mut pid = 0;
    if hwnd.is_null()
        || unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0
        || pid != std::process::id()
    {
        return;
    }
    let Some(mut camera) = native::Camera::new(native::Source {
        window: hwnd as usize as u32,
        pid,
    }) else {
        return;
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if start.elapsed() >= Duration::from_secs(4) && !state.stress.swap(true, Ordering::Relaxed)
        {
            ctx.request_repaint();
        }
        if let Ok(Some(frame)) = camera.next_frame() {
            if frame.w < 200 || frame.h < 200 {
                continue;
            }
            let mut light = 0;
            let mut dark = 0;
            for y in 2..18 {
                for x in 2..18 {
                    let offset = y * frame.h / 20 * frame.stride + x * frame.w / 20 * 4;
                    let sample = &frame.bytes[offset..offset + 3];
                    light += usize::from(sample.iter().all(|&v| v > 224));
                    dark += usize::from(sample.iter().all(|&v| v < 64));
                }
            }
            state.frames.fetch_add(1, Ordering::Relaxed);
            if light > 250 || dark > 250 {
                state.blanks.fetch_add(1, Ordering::Relaxed);
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
}

pub(super) fn run() -> std::process::ExitCode {
    let state = Arc::new(Probe::default());
    let panel = state.clone();
    let title = format!("Macdows · 主窗口重绘测试 {}", std::process::id());
    let mut options = dashboard_options();
    options.viewport = options.viewport.with_title(&title).with_active(false);
    if std::env::var_os("MACDOWS_TEST_GLOW").is_some() {
        options.renderer = eframe::Renderer::Glow;
    }
    println!("Dashboard renderer: {}", options.renderer);
    eframe::run_native(
        &title.clone(),
        options,
        Box::new(move |cc| {
            ui::style(&cc.egui_ctx);
            let observer = panel.clone();
            let ctx = cc.egui_ctx.clone();
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(950));
                observer.started.store(true, Ordering::Relaxed);
                sample(&title, &observer, &ctx);
                observer.done.store(true, Ordering::Relaxed);
                ctx.request_repaint();
            });
            let app = App {
                page: Page::Home,
                language: Language::System,
                share_clipboard: true,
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
            };
            Ok(Box::new(TestPanel { app, state: panel }))
        }),
    )
    .unwrap();
    let frames = state.frames.load(Ordering::Relaxed);
    let blanks = state.blanks.load(Ordering::Relaxed);
    let redraws = state.redraws.load(Ordering::Relaxed);
    let idle = state.idle.load(Ordering::Relaxed);
    let requested = state.requested.load(Ordering::Relaxed);
    println!(
        "Dashboard probe: idle={idle} requested={requested} redraws={redraws} captured_frames={frames} blank_frames={blanks}"
    );
    if frames == 0 || blanks > 0 {
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
