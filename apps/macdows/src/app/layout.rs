//! Both machines store the Mac's side relative to the Windows display.
//! The only persisted preference is the arrangement. Never persist approvals.

use crate::wire::Layout;
use macdows_core::Edge;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn path() -> Option<PathBuf> {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    #[cfg(target_os = "macos")]
    let root = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    Some(root.join("Macdows").join("layout.json"))
}

pub fn read() -> Layout {
    path()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or(Layout {
            mac: Edge::Right,
            revision: 0,
        })
}

pub fn update(layout: Layout, mac: Edge) -> Layout {
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    Layout {
        mac,
        revision: epoch.max(layout.revision.saturating_add(1)),
    }
}

pub fn save(layout: Layout) {
    if let Some(p) = path()
        && let Some(dir) = p.parent()
        && std::fs::create_dir_all(dir).is_ok()
        && let Ok(s) = serde_json::to_vec(&layout)
    {
        let _ = std::fs::write(p, s);
    }
}
