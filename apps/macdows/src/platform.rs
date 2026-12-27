use crate::net::Input;
use eframe::egui::{self, Event};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::{
        Foundation::POINT,
        UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
    };
    pub fn access() -> bool {
        true
    }
    pub fn screen() -> bool {
        true
    }
    pub fn settings(_: bool) {}
    pub fn down() -> bool {
        unsafe { GetAsyncKeyState(1) < 0 }
    }
    pub fn size() -> (i32, i32) {
        unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
    }
    pub fn cursor() -> (i32, i32) {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            (p.x, p.y)
        }
    }
    pub fn warp(x: i32, y: i32) {
        unsafe {
            SetCursorPos(x, y);
        }
    }
    pub fn activate(id: u32, _pid: u32) {
        unsafe {
            SetForegroundWindow(id as usize as _);
        }
    }
    pub fn hit(id: u32, x: i32, y: i32) -> bool {
        unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) as usize as u32 == id }
    }
}
#[cfg(target_os = "macos")]
mod imp {
    unsafe extern "C" {
        fn md_access() -> i32;
        fn md_screen() -> i32;
        fn md_request_screen();
        fn md_down() -> i32;
        fn md_bounds(w: *mut i32, h: *mut i32);
        fn md_cursor(x: *mut i32, y: *mut i32);
        fn md_warp(x: i32, y: i32);
        fn md_activate(pid: i32);
    }
    pub fn access() -> bool {
        unsafe { md_access() != 0 }
    }
    pub fn screen() -> bool {
        unsafe { md_screen() != 0 }
    }
    pub fn settings(video: bool) {
        if video {
            unsafe { md_request_screen() }
        } else {
            let _ = enigo::Enigo::new(&enigo::Settings::default());
        }
        let pane = if video {
            "ScreenCapture"
        } else {
            "Accessibility"
        };
        let _ = std::process::Command::new("/usr/bin/open")
            .arg(format!(
                "x-apple.systempreferences:com.apple.preference.security?Privacy_{pane}"
            ))
            .status();
    }
    pub fn down() -> bool {
        unsafe { md_down() != 0 }
    }
    pub fn size() -> (i32, i32) {
        let (mut w, mut h) = (0, 0);
        unsafe { md_bounds(&mut w, &mut h) };
        (w, h)
    }
    pub fn cursor() -> (i32, i32) {
        let (mut x, mut y) = (0, 0);
        unsafe { md_cursor(&mut x, &mut y) };
        (x, y)
    }
    pub fn warp(x: i32, y: i32) {
        unsafe { md_warp(x, y) }
    }
    pub fn activate(_: u32, pid: u32) {
        unsafe { md_activate(pid as i32) }
    }
    pub fn hit(id: u32, x: i32, y: i32) -> bool {
        xcap::Window::all()
            .unwrap_or_default()
            .into_iter()
            .find(|w| {
                let (Ok(l), Ok(t), Ok(a), Ok(b)) = (w.x(), w.y(), w.width(), w.height()) else {
                    return false;
                };
                (l..l + a as i32).contains(&x) && (t..t + b as i32).contains(&y)
            })
            .and_then(|w| w.id().ok())
            == Some(id)
    }
}
pub use imp::*;

pub fn translate(e: &Event) -> Option<Input> {
    match e {
        Event::Text(t) | Event::Ime(egui::ImeEvent::Commit(t))
            if t.len() <= 1024 && !t.contains('\0') =>
        {
            Some(Input::Text(t.clone()))
        }
        Event::Copy => Some(Input::Key("C".into(), true, false, false)),
        Event::Cut => Some(Input::Key("X".into(), true, false, false)),
        Event::Paste(_) => Some(Input::Key("V".into(), true, false, false)),
        Event::Key {
            key,
            pressed: true,
            modifiers: m,
            ..
        } => {
            let name = format!("{key:?}");
            if special(&name).is_some() || (m.command || m.alt) && name.len() == 1 {
                Some(Input::Key(name, m.command, m.shift, m.alt))
            } else {
                None
            }
        }
        Event::PointerButton {
            button, pressed, ..
        } => {
            let b = match button {
                egui::PointerButton::Primary => 0,
                egui::PointerButton::Secondary => 1,
                egui::PointerButton::Middle => 2,
                _ => return None,
            };
            Some(Input::Button(b, *pressed))
        }
        Event::MouseWheel { unit, delta, .. } if delta.y != 0.0 => {
            let dy = if *unit == egui::MouseWheelUnit::Point {
                delta.y / 30.
            } else {
                delta.y
            };
            Some(Input::Scroll(
                (-dy.signum() * dy.abs().round().clamp(1., 6.)) as i32,
            ))
        }
        _ => None,
    }
}
fn special(k: &str) -> Option<Key> {
    Some(match k {
        "ArrowLeft" => Key::LeftArrow,
        "ArrowRight" => Key::RightArrow,
        "ArrowDown" => Key::DownArrow,
        "ArrowUp" => Key::UpArrow,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Enter" => Key::Return,
        "Delete" => Key::Delete,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        _ => return None,
    })
}
const BUTTONS: [Button; 3] = [Button::Left, Button::Right, Button::Middle];
pub struct Controls {
    device: Enigo,
    held: [bool; 3],
}
impl Controls {
    pub fn new() -> Option<Self> {
        let device = Enigo::new(&Settings {
            open_prompt_to_get_permissions: false,
            ..Default::default()
        })
        .ok()?;
        Some(Self {
            device,
            held: [false; 3],
        })
    }
    pub fn release(&mut self) {
        for (i, b) in BUTTONS.iter().enumerate() {
            if self.held[i] {
                let _ = self.device.button(*b, Direction::Release);
                self.held[i] = false;
            }
        }
    }
    pub fn move_to(&mut self, x: i32, y: i32) {
        let _ = self.device.move_mouse(x, y, Coordinate::Abs);
    }
    pub fn apply(&mut self, input: Input) {
        use Direction::{Click, Press, Release};
        match input {
            Input::Scroll(n) => {
                let _ = self.device.scroll(n.clamp(-10, 10), Axis::Vertical);
            }
            Input::Button(b, down) if b < 3 => {
                let idx = b as usize;
                if self.held[idx] != down {
                    let _ = self
                        .device
                        .button(BUTTONS[idx], if down { Press } else { Release });
                    self.held[idx] = down;
                }
            }
            Input::Text(s) if s.len() <= 1024 && !s.contains('\0') => {
                let _ = self.device.text(&s);
            }
            Input::Key(k, cmd, shift, alt) => {
                let Some(key) = special(&k).or_else(|| {
                    if k.len() == 1 && (cmd || alt) && k.as_bytes()[0].is_ascii_alphabetic() {
                        Some(Key::Unicode(k.as_bytes()[0].to_ascii_lowercase() as char))
                    } else {
                        None
                    }
                }) else {
                    return;
                };
                let command = if cfg!(target_os = "macos") {
                    Key::Meta
                } else {
                    Key::Control
                };
                let mods = [(cmd, command), (shift, Key::Shift), (alt, Key::Alt)];
                for (active, m) in mods {
                    if active {
                        let _ = self.device.key(m, Press);
                    }
                }
                let _ = self.device.key(key, Click);
                for (active, m) in mods.into_iter().rev() {
                    if active {
                        let _ = self.device.key(m, Release);
                    }
                }
            }
            _ => {}
        }
    }
}
impl Drop for Controls {
    fn drop(&mut self) {
        self.release();
    }
}
