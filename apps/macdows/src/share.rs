use crate::{
    net::{Input, Video},
    platform::{self, Controls},
};
use eframe::egui;
use std::{
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use xcap::Window;

#[derive(Clone)]
pub struct Source {
    pub win: Window,
    pub title: String,
    pub id: u32,
    pub pid: u32,
}
pub fn windows() -> Vec<Source> {
    Window::all()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|win| {
            let pid = win.pid().ok()?;
            if pid == std::process::id()
                || win.is_minimized().ok()?
                || win.width().ok()? < 100
                || win.height().ok()? < 70
            {
                return None;
            }
            let title = win.title().unwrap_or_default();
            let title = if title.trim().is_empty() {
                win.app_name().ok()?
            } else {
                title
            };
            if title.trim().is_empty() {
                return None;
            }
            Some(Source {
                pid,
                title: title.chars().filter(|c| !c.is_control()).take(90).collect(),
                id: win.id().ok()?,
                win,
            })
        })
        .collect()
}
impl Source {
    pub fn valid(&self) -> bool {
        self.win.pid().ok() == Some(self.pid) && self.win.is_minimized().ok() == Some(false)
    }
    pub fn point(&self, x: u16, y: u16, action: Option<Input>, device: &mut Controls) -> bool {
        if matches!(action, Some(Input::Button(_, false))) {
            device.release();
            return true;
        }
        let w = &self.win;
        if !self.valid() || !w.is_focused().unwrap_or(false) {
            device.release();
            return false;
        }
        let (Ok(l), Ok(t), Ok(width), Ok(height)) = (w.x(), w.y(), w.width(), w.height()) else {
            return false;
        };
        let px = l + crate::scale(x, width as i32);
        let py = t + crate::scale(y, height as i32);
        if !platform::hit(self.id, px, py) {
            device.release();
            return false;
        }
        device.move_to(px, py);
        if let Some(action) = action {
            device.apply(action);
        }
        true
    }
}
pub struct Capture {
    pub id: u64,
    pub src: Source,
    running: Arc<AtomicBool>,
}
impl Capture {
    pub fn start(id: u64, src: Source, out: Video) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let keep = running.clone();
        let copy = src.clone();
        platform::activate(src.id, src.pid);
        std::thread::spawn(move || {
            let mut camera = Camera::new(&copy);
            let mut failures = 0;
            while keep.load(Ordering::Acquire) && copy.valid() {
                let now = Instant::now();
                if let Some(bytes) = camera.frame(&copy) {
                    if !keep.load(Ordering::Acquire) {
                        break;
                    }
                    *out.lock().unwrap() = Some((id, bytes));
                    failures = 0;
                } else {
                    failures += 1;
                    if failures > 5 {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(75).saturating_sub(now.elapsed()));
            }
            keep.store(false, Ordering::Release);
        });
        Self { id, src, running }
    }
    pub fn alive(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
    }
}

#[cfg(windows)]
struct Camera;
#[cfg(windows)]
impl Camera {
    fn new(_: &Source) -> Self {
        Self
    }
    fn frame(&mut self, src: &Source) -> Option<Vec<u8>> {
        use image::DynamicImage;
        let mut pic = DynamicImage::ImageRgba8(src.win.capture_image().ok()?);
        if pic.width() > 1440 || pic.height() > 960 {
            pic = pic.thumbnail(1440, 960);
        }
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 77)
            .encode_image(&pic.to_rgb8())
            .ok()?;
        (bytes.len() < 1_900_000).then_some(bytes)
    }
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn md_filter(id: u32, pid: i32) -> *mut std::ffi::c_void;
    fn md_jpeg(
        filter: *mut std::ffi::c_void,
        w: i32,
        h: i32,
        bytes: *mut u8,
        capacity: usize,
    ) -> usize;
    fn md_release(filter: *mut std::ffi::c_void);
}
#[cfg(target_os = "macos")]
struct Camera(*mut std::ffi::c_void);
#[cfg(target_os = "macos")]
impl Camera {
    fn new(src: &Source) -> Self {
        Self(unsafe { md_filter(src.id, src.pid as i32) })
    }
    fn frame(&mut self, src: &Source) -> Option<Vec<u8>> {
        if self.0.is_null() {
            return None;
        }
        let (w, h) = (src.win.width().ok()? as i32, src.win.height().ok()? as i32);
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut bytes = vec![0; 1_900_000];
        let n = unsafe { md_jpeg(self.0, w, h, bytes.as_mut_ptr(), bytes.len()) };
        bytes.truncate(n);
        (n > 0).then_some(bytes)
    }
}
#[cfg(target_os = "macos")]
impl Drop for Camera {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { md_release(self.0) }
        }
    }
}

pub fn decode(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1600);
    limits.max_image_height = Some(1100);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as _, rgba.height() as _],
        &rgba,
    ))
}
pub struct Viewer {
    pub id: u64,
    pub title: String,
    pub texture: Option<egui::TextureHandle>,
    pub active: bool,
    pub last: (u16, u16),
    pub pressed: bool,
}
impl Viewer {
    pub fn new(id: u64, title: String) -> Self {
        Self {
            id,
            title,
            texture: None,
            active: false,
            last: (0, 0),
            pressed: false,
        }
    }
    pub fn frame(&mut self, ctx: &egui::Context, jpeg: &[u8]) {
        if let Some(pic) = decode(jpeg) {
            if let Some(t) = &mut self.texture {
                t.set(pic, egui::TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture("window", pic, egui::TextureOptions::LINEAR));
            }
        }
    }
}

#[cfg(all(test, windows))]
mod capture_tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    #[test]
    #[ignore = "requires an interactive Windows session"]
    fn capture_only_our_native_test_window() {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let title: Vec<u16> = "Macdows capture test\0".encode_utf16().collect();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                80,
                80,
                384,
                240,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let (_, win) = Window::all()
            .unwrap()
            .into_iter()
            .enumerate()
            .find(|(_, w)| {
                w.pid().ok() == Some(std::process::id())
                    && w.id().ok() == Some(hwnd as usize as u32)
            })
            .unwrap();
        let src = Source {
            win,
            pid: std::process::id(),
            id: hwnd as usize as u32,
            title: "Macdows capture test".into(),
        };
        let jpeg = Camera::new(&src).frame(&src).unwrap();
        unsafe {
            DestroyWindow(hwnd);
        }
        let pic = decode(&jpeg).unwrap();
        assert!(pic.width() > 300 && pic.height() > 150);
        assert!(pic.pixels.iter().any(|p| p.r() > 100));
    }
}
