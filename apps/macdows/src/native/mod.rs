//! The only boundary that deals in native window identifiers. No HWND, PID,
//! CGWindowID or arbitrary native event number is accepted from the network.

use macdows_core::{Edge, Point, Rect, Screen};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_void},
    sync::Mutex,
    time::Instant,
};

#[repr(C)]
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub window: u32,
    pub pid: u32,
}

#[repr(C)]
#[derive(Default)]
struct Pixels {
    base: *const u8,
    w: i32,
    h: i32,
    stride: i32,
}

pub const MOVE: i32 = 1;
pub const BUTTON: i32 = 2;
pub const SCROLL: i32 = 3;
pub const TEXT: i32 = 4;
pub const KEY: i32 = 5;
pub const BLUR: i32 = 6;
pub const DISMISS: i32 = 7;
pub const WATCHDOG: i32 = 9;
pub const ACTIVATE: i32 = 10;
pub const ZOOM: i32 = 11;
pub const MINIMIZED: i32 = 12;
pub const PHYSICAL: i32 = 13;
pub const PAUSE_KEYS: i32 = 14;
pub const RELAY_BUTTON: i32 = 15;
#[cfg(windows)]
pub const DEFERRED_RESULT: i32 = 16;
#[cfg(target_os = "macos")]
pub const RETURN_RESULT: i32 = 17;

#[repr(i32)]
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Placement {
    Follow,
    Park,
    Restore,
    Resize,
}

#[repr(i32)]
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum ViewState {
    Transit,
    Window,
    Drop,
}

unsafe extern "C" {
    fn md_display() -> Screen;
    fn md_pointer() -> Point;
    fn md_buttons() -> i32;
    fn md_mouse(p: Point, kind: i32, a: i32, b: i32, held: i32);
    fn md_physical(code: i32, down: i32);
    fn md_unlocked() -> i32;
    fn md_pick(p: Point) -> Source;
    fn md_bounds_of(src: Source, r: *mut Rect) -> i32;
    fn md_source_state(src: Source) -> i32;
    fn md_source_scale(src: Source) -> i32;
    fn md_reopen_source(src: Source) -> i32;
    fn md_minimize_source(src: Source) -> i32;
    fn md_close_source(src: Source) -> i32;
    #[cfg(windows)]
    fn md_closed_frame(src: Source) -> i32;
    #[cfg(windows)]
    fn md_native_content(src: Source) -> i32;
    #[cfg(windows)]
    fn md_context_active(src: Source) -> i32;
    #[cfg(windows)]
    fn md_context_release(src: Source, local: Point, at: *mut Point) -> i32;
    fn md_caption(src: Source, out: *mut c_char, n: i32) -> i32;
    fn md_end_drag(src: Source);
    fn md_moving(src: Source) -> i32;
    fn md_place(src: Source, r: Rect, mode: Placement) -> i32;
    fn md_forget(src: Source);
    #[cfg(target_os = "macos")]
    fn md_recovery_prepare(only_pid: u32);
    #[cfg(target_os = "macos")]
    fn md_recovery_watch(src: Source, home: Rect);
    #[cfg(target_os = "macos")]
    fn md_recovery_release(src: Source);
    fn md_recovery_poll();
    fn md_recovery_stop();
    fn md_hover_state(src: Source, keep: i32);
    fn md_target(
        src: Source,
        p: Point,
        kind: i32,
        a: i32,
        b: i32,
        held: i32,
        text: *const c_char,
    ) -> i32;
    fn md_arrange(edge: i32, width: i32, height: i32, out: *mut Rect) -> i32;
    fn md_slot_active(expected: Rect) -> i32;
    fn md_borrowing_pointer() -> i32;
    #[cfg(windows)]
    fn md_view_motion(since_ms: u32) -> i32;
    fn md_return_cursor(point: Point);
    fn md_close_slot();
    fn md_over_source(src: Source, p: Point) -> i32;
    #[cfg(windows)]
    fn md_frame_hit(src: Source, local: Point) -> i32;
    fn md_direct_begin(src: Source, p: Point) -> i32;
    fn md_direct_end() -> i32;
    #[cfg(windows)]
    fn md_end_edit(s: Source);
    fn md_shape(s: Source, p: Point) -> i32;
    fn md_view_shape(value: i32);
    fn md_read_caret(s: Source, out: *mut Rect) -> i32;
    fn md_view_caret(r: Rect);
    fn md_local_target(
        src: Source,
        p: Point,
        kind: i32,
        a: i32,
        b: i32,
        held: i32,
        text: *const c_char,
    ) -> i32;
    fn md_camera(src: Source) -> *mut c_void;
    fn md_next_frame(cam: *mut c_void, out: *mut Pixels) -> i32;
    fn md_close_camera(cam: *mut c_void);
    fn md_init();
    fn md_select_view(token: i32);
    fn md_poll();
    fn md_shutdown();
    fn md_start_pad() -> i32;
    fn md_stop_pad(p: Point);
    fn md_delta() -> Point;
    #[cfg(target_os = "macos")]
    fn md_drive_buttons() -> i32;
    #[cfg(target_os = "macos")]
    fn md_pointer_stream() -> i32;
    fn md_view_position(r: Rect, phase: ViewState, name: *const c_char);
    fn md_view_pixels(bgra: *const u8, w: i32, h: i32);
    #[cfg(windows)]
    fn md_view_patch(bgra: *const u8, w: i32, h: i32, dirty: Rect);
    fn md_view_hide();
    fn md_view_conceal();
    fn md_view_minimize();
    fn md_view_focus(p: Point);
    fn md_view_focused() -> i32;
    fn md_view_at(p: Point) -> i32;
}

pub fn screen() -> Screen {
    unsafe { md_display() }
}

pub fn over_source(src: Source, p: Point) -> bool {
    unsafe { md_over_source(src, p) != 0 }
}

#[cfg(windows)]
pub fn frame_hit(src: Source, local: Point) -> bool {
    unsafe { md_frame_hit(src, local) != 0 }
}

pub fn direct_begin(src: Source, p: Point) -> bool {
    unsafe { md_direct_begin(src, p) != 0 }
}

pub fn direct_end() -> bool {
    unsafe { md_direct_end() != 0 }
}

#[cfg(windows)]
pub fn end_edit(s: Source) {
    unsafe { md_end_edit(s) }
}

pub fn shape(s: Source, p: Point) -> u8 {
    unsafe { md_shape(s, p).clamp(0, 3) as u8 }
}

pub fn read_caret(src: Source) -> Option<Rect> {
    let mut r = Rect::default();
    (unsafe { md_read_caret(src, &mut r) } != 0 && r.valid()).then_some(r)
}

pub fn view_caret(r: Rect) {
    unsafe { md_view_caret(r) }
}

pub fn view_shape(value: u8) {
    unsafe { md_view_shape(value.min(3).into()) }
}

#[cfg(target_os = "macos")]
pub fn prepare_recovery(only: Option<Source>) {
    unsafe { md_recovery_prepare(only.map_or(0, |s| s.pid)) }
}

pub fn arrange(edge: Edge, here: Screen, peer: Screen) -> Option<Rect> {
    let side = match edge {
        Edge::Left => 0,
        Edge::Right => 1,
        Edge::Top => 2,
        Edge::Bottom => 3,
    };
    let convert = |n: i32| ((n * here.scale + peer.scale / 2) / peer.scale).clamp(480, 4096);
    let mut out = Rect::default();
    let ok = unsafe { md_arrange(side, convert(peer.w), convert(peer.h), &mut out) };
    (ok == 1 && edge.adjacent(here, out)).then_some(out)
}

pub fn active(expected: Rect) -> bool {
    unsafe { md_slot_active(expected) != 0 }
}

pub fn borrowed() -> bool {
    unsafe { md_borrowing_pointer() != 0 }
}

#[cfg(windows)]
pub fn view_motion(age: std::time::Duration) -> Option<bool> {
    let ms = age.as_millis().min(140) as u32;
    match unsafe { md_view_motion(ms) } {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn return_cursor(p: Point) {
    unsafe { md_return_cursor(p) }
}

pub fn close_slot() {
    unsafe { md_recovery_stop() }
    unsafe { md_close_slot() }
}

pub fn pointer() -> Point {
    unsafe { md_pointer() }
}

pub fn buttons() -> u8 {
    unsafe { md_buttons() as u8 & 7 }
}

pub fn mouse(p: Point, kind: i32, a: i32, b: i32, held: u8) {
    unsafe { md_mouse(p, kind, a, b, held.into()) }
}

pub fn physical(scan: u16, down: bool) {
    #[cfg(target_os = "macos")]
    let Some(code) = macdows_core::keys::to_mac(scan) else {
        return;
    };
    #[cfg(windows)]
    let code = scan;
    if macdows_core::keys::valid(scan) {
        unsafe { md_physical(code.into(), down.into()) }
    }
}

pub fn unlocked() -> bool {
    unsafe { md_unlocked() != 0 }
}

pub fn pick(p: Point) -> Option<Source> {
    let s = unsafe { md_pick(p) };
    (s.window != 0 && s.pid != 0 && s.pid != std::process::id()).then_some(s)
}

impl Source {
    pub fn minimized(self) -> Option<bool> {
        match unsafe { md_source_state(self) } {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn scale(self) -> i32 {
        unsafe { md_source_scale(self) }
    }

    pub fn minimize(self) -> bool {
        unsafe { md_minimize_source(self) != 0 }
    }

    pub fn close(self) -> bool {
        unsafe { md_close_source(self) != 0 }
    }

    #[cfg(windows)]
    pub fn closed_frame(self) -> bool {
        unsafe { md_closed_frame(self) != 0 }
    }

    #[cfg(windows)]
    pub fn native_content(self) -> bool {
        unsafe { md_native_content(self) != 0 }
    }

    #[cfg(windows)]
    pub fn context_active(self) -> bool {
        unsafe { md_context_active(self) != 0 }
    }

    #[cfg(windows)]
    pub fn context_release(self, local: Point) -> (bool, Option<Point>) {
        const CONTEXT_HELD: i32 = 2;
        let mut at = Point::default();
        let result = unsafe { md_context_release(self, local, &mut at) };
        (result > 0, (result == CONTEXT_HELD).then_some(at))
    }

    pub fn reopen(self) -> bool {
        unsafe { md_reopen_source(self) != 0 }
    }

    pub fn moving(self) -> bool {
        unsafe { md_moving(self) != 0 }
    }

    pub fn geometry(self) -> Option<Rect> {
        let mut r = Rect::default();
        let status = unsafe { md_bounds_of(self, &mut r) };
        (status == 1 && r.valid()).then_some(r)
    }

    pub fn title(self) -> String {
        let mut b = [0u8; 768];
        let n = unsafe { md_caption(self, b.as_mut_ptr().cast(), b.len() as i32) };
        if n <= 0 || n as usize > b.len() {
            return "Macdows".into();
        }
        let t: String = String::from_utf8_lossy(&b[..n as usize])
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        if t.is_empty() { "Macdows".into() } else { t }
    }

    pub fn place(self, r: Rect, mode: Placement) -> bool {
        r.valid() && unsafe { md_place(self, r, mode) != 0 }
    }

    pub fn end_drag(self) {
        unsafe { md_end_drag(self) }
    }

    #[cfg(target_os = "macos")]
    pub fn watch_replacements(self, home: Rect) {
        unsafe { md_recovery_watch(self, home) }
    }

    pub fn forget(self) {
        #[cfg(target_os = "macos")]
        unsafe {
            md_recovery_release(self)
        }
        unsafe { md_forget(self) }
    }

    pub fn hover_state(self, keep: bool) {
        unsafe { md_hover_state(self, i32::from(keep)) }
    }

    pub fn target(self, p: Point, kind: i32, a: i32, b: i32, held: u8, text: &str) -> bool {
        let Ok(t) = CString::new(text) else {
            return false;
        };
        unsafe { md_target(self, p, kind, a, b, held.into(), t.as_ptr()) != 0 }
    }

    pub fn local_target(self, p: Point, kind: i32, a: i32, b: i32, held: u8, text: &str) -> bool {
        let Ok(t) = CString::new(text) else {
            return false;
        };
        unsafe { md_local_target(self, p, kind, a, b, held.into(), t.as_ptr()) != 0 }
    }
}

pub struct Camera(*mut c_void);
pub struct Shot<'a> {
    pub bytes: &'a [u8],
    pub w: usize,
    pub h: usize,
    pub stride: usize,
}

impl Camera {
    pub fn new(src: Source) -> Option<Self> {
        let h = unsafe { md_camera(src) };
        if h.is_null() { None } else { Some(Camera(h)) }
    }

    /// The mapped surface is valid until the next mutable read or drop.
    pub fn next_frame(&mut self) -> Result<Option<Shot<'_>>, ()> {
        let mut pixels = Pixels::default();
        match unsafe { md_next_frame(self.0, &mut pixels) } {
            0 => Ok(None),
            1 if !pixels.base.is_null()
                && (1..=16384).contains(&pixels.w)
                && (1..=16384).contains(&pixels.h)
                && (4 * pixels.w..=131072).contains(&pixels.stride) =>
            {
                let (w, h, stride) = (pixels.w as usize, pixels.h as usize, pixels.stride as usize);
                let bytes =
                    unsafe { std::slice::from_raw_parts(pixels.base, stride * (h - 1) + 4 * w) };
                Ok(Some(Shot {
                    bytes,
                    w,
                    h,
                    stride,
                }))
            }
            _ => Err(()),
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        unsafe { md_close_camera(self.0) }
    }
}

#[derive(Debug)]
pub struct NativeEvent {
    /// None is the control strip or the standalone single-window test host.
    pub transfer: Option<u64>,
    pub view: bool,
    pub kind: i32,
    pub a: i32,
    pub b: i32,
    pub p: Point,
    pub text: String,
    pub at: Instant,
}
static QUEUE: Mutex<VecDeque<NativeEvent>> = Mutex::new(VecDeque::new());
#[unsafe(no_mangle)]
unsafe extern "C" fn md_emit(
    target: i32,
    kind: i32,
    a: i32,
    b: i32,
    x: i32,
    y: i32,
    utf8: *const c_char,
) {
    let text = if utf8.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(utf8) }
            .to_string_lossy()
            .into_owned()
    };
    let Ok(mut q) = QUEUE.lock() else { return };
    let view = target > 0;
    let transfer = (target > 1).then(|| (target - 1) as u64);
    if kind == MOVE
        && q.back()
            .is_some_and(|v| v.view == view && v.transfer == transfer && v.kind == MOVE)
    {
        q.pop_back();
    }
    if q.len() >= 512 {
        q.clear();
        q.push_back(NativeEvent {
            transfer: None,
            view: false,
            kind: WATCHDOG,
            a: 0,
            b: 0,
            p: Point::default(),
            text: String::new(),
            at: Instant::now(),
        });
        return;
    }
    q.push_back(NativeEvent {
        transfer,
        view,
        kind,
        a,
        b,
        p: Point::new(x, y),
        text,
        at: Instant::now(),
    });
}

pub fn next_event() -> Option<NativeEvent> {
    QUEUE.lock().ok()?.pop_front()
}

pub fn select_view(id: u64) {
    // 0 is the shared controller. 1 is reserved for standalone native tests.
    if let Ok(token) = i32::try_from(id.saturating_add(1)) {
        unsafe { md_select_view(token) }
    }
}

pub fn init() {
    QUEUE.lock().unwrap().clear();
    unsafe { md_init() }
}

pub fn poll() {
    unsafe { md_recovery_poll() }
    unsafe { md_poll() }
}

pub fn shutdown() {
    unsafe { md_shutdown() }
}

pub fn start_pad() -> bool {
    unsafe { md_start_pad() != 0 }
}

pub fn stop_pad(p: Point) {
    unsafe { md_stop_pad(p) }
}

pub fn delta() -> Point {
    unsafe { md_delta() }
}

pub fn driven_buttons() -> u8 {
    #[cfg(target_os = "macos")]
    unsafe {
        md_drive_buttons() as u8 & 7
    }

    #[cfg(windows)]
    buttons()
}

pub fn continuous_pointer() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        md_pointer_stream() != 0
    }

    #[cfg(windows)]
    false
}

pub fn display(r: Rect, phase: ViewState, title: &str) {
    let Ok(t) = CString::new(title) else {
        return;
    };
    if r.valid() {
        unsafe { md_view_position(r, phase, t.as_ptr()) }
    }
}

pub fn image(pixels: &[u8], w: i32, h: i32, dirty: Option<Rect>) {
    if (1..=4096).contains(&w) && (1..=4096).contains(&h) && pixels.len() == (w * h * 4) as usize {
        #[cfg(windows)]
        if let Some(patch) = dirty {
            unsafe { md_view_patch(pixels.as_ptr(), w, h, patch) }
            return;
        }
        #[cfg(target_os = "macos")]
        let _ = dirty;
        unsafe { md_view_pixels(pixels.as_ptr(), w, h) }
    }
}

pub fn hide() {
    unsafe { md_view_hide() }
}

pub fn conceal() {
    unsafe { md_view_conceal() }
}

pub fn focus_view(p: Point) {
    unsafe { md_view_focus(p) }
}

pub fn view_focused() -> bool {
    unsafe { md_view_focused() != 0 }
}

pub fn minimize() {
    unsafe { md_view_minimize() }
}

pub fn view_at(p: Point) -> bool {
    unsafe { md_view_at(p) != 0 }
}

#[cfg(all(test, windows))]
mod tests;
