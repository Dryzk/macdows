//! Peer-visible commands, value bounds and layout conventions.

use macdows_core::{Edge, Grab, Point, Rect, Screen};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Text(String),
    Physical(u16, bool),
    Key(u16, u8),
    Button(u8, bool),
    Scroll(i32, i32),
}

impl Input {
    pub fn valid(&self) -> bool {
        match self {
            Self::Physical(scan, _) => macdows_core::keys::valid(*scan),
            Self::Text(t) => !t.contains('\0') && t.len() <= 1024,
            Self::Key(k, m) => *m < 16 && matches!(*k,65..=90|264|265|269|289..=296|302|368..=379),
            Self::Button(n, _) => *n <= 2,
            Self::Scroll(y, x) => y.unsigned_abs() <= 3840 && x.unsigned_abs() <= 3840,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub mac: Edge,
    #[serde(default)]
    pub options: TransferOptions,
    pub revision: u64,
}

/// Each computer can export this many independent windows. Keep the hard
/// ceiling in sync with the decoder pool and the native recovery registry.
pub const MAX_WINDOWS: usize = 6;
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(default)]
pub struct TransferOptions {
    pub limit: u8,
    pub fps: u8,
    pub enabled: bool,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self {
            limit: 3,
            fps: 60,
            enabled: true,
        }
    }
}

impl TransferOptions {
    pub fn valid(self) -> bool {
        (1..=MAX_WINDOWS as u8).contains(&self.limit) && matches!(self.fps, 30 | 45 | 60)
    }

    pub fn capacity(self) -> usize {
        if self.enabled {
            usize::from(self.limit).min(MAX_WINDOWS)
        } else {
            0
        }
    }
}

impl Layout {
    pub fn local(self, is_mac: bool) -> Edge {
        if is_mac {
            self.mac.opposite()
        } else {
            self.mac
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carry {
    pub id: u64,
    pub here: Grab,
    pub there: Grab,
}

impl Carry {
    pub fn reversed(self) -> Self {
        Self {
            here: self.there,
            there: self.here,
            ..self
        }
    }

    pub fn valid(self) -> bool {
        self.id != 0 && self.here.valid() && self.there.valid()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    Slice,
    Park,
    Drop,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    Approve,
    Ping,
    Ready {
        screen: Screen,
        access: bool,
        video: bool,
        layout: Layout,
    },
    Layout(Layout),
    Enter {
        seq: u64,
        point: Point,
        carry: Option<Carry>,
    },
    Granted(u64),
    Leave(u64),
    Move(u64, Point),
    Action(u64, Input),
    Exit {
        seq: u64,
        point: Point,
        held: bool,
    },
    Returned(u64, Option<Carry>),
    Reclaim(u64, Point),
    Offer {
        id: u64,
        title: String,
        source: Rect,
    },
    Place(u64, Rect, Aspect),
    Presented(u64),
    // The window's actual size and DPI on the virtual desktop. A nonzero
    // revision acknowledges the last requested size after the app reflows.
    Size(u64, i32, i32, i32, u64),
    End(u64),
    Point(u64, u16, u16, Option<Input>),
    Resize(u64, i32, i32, u64),
    Unavailable(u64),
    // Which remote surface is actually visible under this particular
    // pointer. Only an existing transfer ID, never a native window handle.
    Over(u64, Option<(u64, Rect)>),
    Shape(u64, u8),
    Prepared(Layout),
    // A local pointer entering, resting on or leaving an imported window.
    // Coordinates are normalized to that window, never desktop positions.
    Hover(u64, Option<(u16, u16)>),
    SourceMinimized(u64, bool),
    RestoreSource(u64),
    MinimizeSource(u64),
    CloseSource(u64),
    CloseBlocked(u64),
    // A hardware press reached the source directly. The viewer owns the
    // keyboard and the input method, but must not replay that press.
    FocusView(u64, u64, Point),
    // Release only the activation associated with this transfer.
    ViewBlur(u64),
    // A new focus ticket invalidates late geometry for the previous field.
    // Coordinates are fractions of this window only, never global positions.
    WatchCaret(u64, u64),
    Caret(u64, u64, u16, u16, u16),
}
