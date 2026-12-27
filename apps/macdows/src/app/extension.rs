//! Only the local pairing button can request a display lease. The helper
//! starts before the connection begins, waits for both approvals, and exits
//! on disconnect or loss of its parent. It never parses network messages.

use std::{env, os::windows::ffi::OsStrExt, process::ExitCode};

unsafe extern "C" {
    fn md_display_supported() -> i32;
    fn md_lease_prepare() -> i32;
    fn md_lease_stop();
    fn md_run_lease(parent: u32, token: *const u16) -> i32;
}

pub struct ScreenLease {
    available: bool,
    prepared: bool,
}

impl ScreenLease {
    pub fn new() -> Self {
        Self {
            available: unsafe { md_display_supported() != 0 },
            prepared: false,
        }
    }

    pub fn available(&self) -> bool {
        self.available
    }

    pub fn prepare(&mut self) {
        if self.available && !self.prepared {
            self.prepared = unsafe { md_lease_prepare() != 0 };
        }
    }

    pub fn end(&mut self) {
        if self.prepared {
            unsafe { md_lease_stop() }
            self.prepared = false;
        }
        self.available = unsafe { md_display_supported() != 0 };
    }
}

impl Drop for ScreenLease {
    fn drop(&mut self) {
        if self.prepared {
            unsafe { md_lease_stop() }
        }
    }
}

pub fn run() -> ExitCode {
    let mut args = env::args_os().skip(2);
    let Some(pid) = args.next().and_then(|s| s.to_str()?.parse::<u32>().ok()) else {
        return ExitCode::FAILURE;
    };
    let Some(id) = args.next() else {
        return ExitCode::FAILURE;
    };
    let guid: Vec<_> = id.encode_wide().chain([0]).collect();
    if args.next().is_some() || guid.len() != 39 {
        return ExitCode::FAILURE;
    }
    let ret = unsafe { md_run_lease(pid, guid.as_ptr()) };
    ExitCode::from(ret.clamp(0, 255) as u8)
}
