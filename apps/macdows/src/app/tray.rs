//! The tray and the dashboard use the same settings and session commands.
//! Native callbacks enqueue work so a nested menu loop never mutates App.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{CString, c_char, c_void};
use std::sync::mpsc::{Sender, channel};

const HOME: i32 = 1;
const SETTINGS: i32 = 2;
const WINDOWS: i32 = 3;
const CLIPBOARD: i32 = 4;
const TRANSFER: i32 = 5;
const RETURN_ALL: i32 = 6;
const DISCONNECT: i32 = 7;
const EXIT: i32 = 8;

#[repr(C)]
struct Item {
    label: *const c_char,
    action: i32,
    enabled: i32,
    checked: i32,
}

unsafe extern "C" {
    fn md_tray_start(
        window: *mut c_void,
        context: *const c_void,
        callback: extern "C" fn(*const c_void, i32),
    ) -> i32;
    fn md_tray_update(tip: *const c_char, items: *const Item, count: usize);
    fn md_tray_show(visible: i32) -> i32;
    fn md_tray_stop();
    #[cfg(windows)]
    fn md_tray_reopen() -> i32;
    #[cfg(windows)]
    fn md_tray_wake();
    #[cfg(windows)]
    pub(super) fn md_tray_pairing_tick();
}

#[cfg(windows)]
pub(super) fn reopen() -> bool {
    unsafe { md_tray_reopen() != 0 }
}

struct Events {
    actions: Sender<i32>,
    ctx: egui::Context,
}

pub(super) fn wake(ctx: &egui::Context) {
    ctx.request_repaint();
    #[cfg(windows)]
    unsafe {
        md_tray_wake()
    };
}

extern "C" fn enqueue(context: *const c_void, action: i32) {
    // The box stays at a fixed address until md_tray_stop removes all
    // callbacks on this same UI thread. No session pointers cross the FFI.
    let events = unsafe { &*context.cast::<Events>() };
    if events.actions.send(action).is_ok() {
        wake(&events.ctx);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Menu {
    english: bool,
    paired: bool,
    clipboard: bool,
    transfer: bool,
    windows: bool,
}

impl Menu {
    fn render(self) {
        let Self {
            english,
            paired,
            clipboard,
            transfer,
            windows,
        } = self;
        let tip = match (english, paired) {
            (true, true) => c"Macdows · Connected",
            (true, false) => c"Macdows · Not connected",
            (false, true) => c"Macdows · 已连接",
            (false, false) => c"Macdows · 未连接",
        };
        let sep = (0, "", "", false, false);
        let definitions = [
            (HOME, "Open Macdows", "打开 Macdows", true, false),
            (SETTINGS, "Settings…", "设置…", true, false),
            (WINDOWS, "Manage windows…", "窗口管理…", paired, false),
            sep,
            (CLIPBOARD, "Share clipboard", "剪贴板共享", true, clipboard),
            (
                TRANSFER,
                "Allow window transfers",
                "窗口传送",
                true,
                transfer,
            ),
            sep,
            (
                RETURN_ALL,
                "Return all windows",
                "全部窗口归位",
                windows,
                false,
            ),
            (DISCONNECT, "Disconnect", "断开连接", paired, false),
            sep,
            (EXIT, "Quit Macdows", "退出 Macdows", true, false),
        ];
        let labels = definitions
            .map(|(_, en, zh, _, _)| CString::new(if english { en } else { zh }).unwrap());
        let items: Vec<_> = definitions
            .iter()
            .zip(&labels)
            .map(|(&(action, _, _, enabled, checked), text)| Item {
                label: text.as_ptr(),
                action,
                enabled: enabled.into(),
                checked: checked.into(),
            })
            .collect();
        unsafe { md_tray_update(tip.as_ptr(), items.as_ptr(), items.len()) };
    }
}

pub(super) struct Tray {
    _events: Box<Events>,
    actions: Receiver<i32>,
    last: Option<Menu>,
    hidden: bool,
    pub(super) exiting: bool,
}

impl Tray {
    pub(super) fn install(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let window = match cc.window_handle().ok()?.as_raw() {
            #[cfg(windows)]
            RawWindowHandle::Win32(w) => w.hwnd.get() as *mut c_void,
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(w) => w.ns_view.as_ptr(),
            _ => return None,
        };
        let (tx, actions) = channel();
        let events = Box::new(Events {
            actions: tx,
            ctx: cc.egui_ctx.clone(),
        });
        if unsafe { md_tray_start(window, std::ptr::from_ref(&*events).cast(), enqueue) } == 0 {
            return None;
        }
        Some(Self {
            _events: events,
            actions,
            last: None,
            hidden: false,
            exiting: false,
        })
    }

    fn show(&mut self, show: bool) {
        self.hidden = unsafe { md_tray_show(show.into()) } == 0;
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe { md_tray_stop() }
    }
}

impl App {
    pub(super) fn refresh_menu(&mut self) {
        let state = Menu {
            english: language::english(),
            paired: self.paired(),
            clipboard: self.share_clipboard,
            transfer: self.layout.options.enabled,
            windows: self.status.as_ref().is_some_and(|s| !s.windows.is_empty()),
        };
        if let Some(tray) = &mut self.tray
            && tray.last != Some(state)
        {
            state.render();
            tray.last = Some(state);
        }
    }

    pub(super) fn reveal(&mut self) {
        if let Some(tray) = &mut self.tray {
            tray.show(true);
        }
    }

    // Return whether the dashboard should be drawn. Closing a transferred
    // application never enters this path.
    pub(super) fn handle_menu(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut tray) = self.tray.take() else {
            return true;
        };
        if !tray.exiting && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            tray.show(false);
        }
        while let Ok(action) = tray.actions.try_recv() {
            match action {
                HOME | SETTINGS | WINDOWS => {
                    match action {
                        SETTINGS => self.open_settings(),
                        WINDOWS if self.paired() => self.page = Page::Windows,
                        _ => self.page = Page::Home,
                    }
                    #[cfg(windows)]
                    {
                        self.missing = None;
                    }
                    tray.show(true);
                }
                CLIPBOARD => self.set_sharing(!self.share_clipboard),
                TRANSFER => {
                    let mut options = self.layout.options;
                    options.enabled = !options.enabled;
                    self.set_options(options);
                }
                RETURN_ALL if self.paired() => self.command(Command::ReturnAll),
                DISCONNECT if self.paired() => self.disconnect("已断开连接。"),
                EXIT => {
                    tray.exiting = true;
                    self.disconnect("");
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    wake(ctx);
                    break;
                }
                _ => {}
            }
        }
        let draw = !tray.hidden && !tray.exiting;
        self.tray = Some(tray);
        draw
    }
}
