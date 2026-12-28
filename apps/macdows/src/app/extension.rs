//! Only the local pairing button can request a display lease. The helper
//! starts before the connection begins, waits for both approvals, and exits
//! on disconnect or loss of its parent. It never parses network messages.

use std::{env, os::windows::ffi::OsStrExt, process::ExitCode};

unsafe extern "C" {
    fn md_display_state() -> i32;
    fn md_zako_present() -> i32;
    fn md_lease_prepare() -> i32;
    fn md_lease_stop();
    fn md_run_lease(parent: u32, token: *const u16) -> i32;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Adapter {
    Missing,
    Inactive,
    Available,
    Busy,
    MultipleScreens,
    Unknown,
    Active,
}

impl Adapter {
    pub fn detect() -> Self {
        match unsafe { md_display_state() } {
            0 => match unsafe { md_zako_present() } {
                0 => Self::Missing,
                1 => Self::Inactive,
                _ => Self::Unknown,
            },
            1 => Self::Available,
            2 => Self::Busy,
            3 => Self::MultipleScreens,
            _ => Self::Unknown,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Missing => "未检测到 ZakoVDD",
            Self::Inactive => "ZakoVDD 已安装，未启用",
            Self::Available => "ZakoVDD 已安装，可用",
            Self::Busy => "ZakoVDD 已安装，已占用",
            Self::MultipleScreens => "已安装，需要单屏",
            Self::Unknown => "无法确认驱动状态",
            Self::Active => "Macdows 正在使用 ZakoVDD",
        }
    }
}

pub struct ScreenLease {
    pub adapter: Adapter,
    prepared: bool,
}

impl ScreenLease {
    pub fn new() -> Self {
        Self {
            adapter: Adapter::detect(),
            prepared: false,
        }
    }

    pub fn available(&self) -> bool {
        self.adapter == Adapter::Available
    }

    pub fn refresh(&mut self) {
        self.adapter = Adapter::detect();
    }

    pub fn prepare(&mut self) {
        if self.available() && !self.prepared {
            self.prepared = unsafe { md_lease_prepare() != 0 };
        }
    }

    pub fn end(&mut self) {
        if self.prepared {
            unsafe { md_lease_stop() }
            self.prepared = false;
        }
        self.refresh();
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
