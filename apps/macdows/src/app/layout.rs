//! Both machines store the Mac's side relative to the Windows display.
//! Persist presentation preferences, never approvals or pairing keys.

use crate::wire::Layout;
use macdows_core::Edge;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn path() -> Option<PathBuf> {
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
        .filter(|layout: &Layout| layout.options.valid())
        .unwrap_or(Layout {
            options: Default::default(),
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
        options: layout.options,
        mac,
        revision: epoch.max(layout.revision.saturating_add(1)),
    }
}

pub fn save(layout: Layout) -> bool {
    store("layout.json", &layout)
}

// This is local consent, never part of the peer-controlled Layout.
pub(super) fn clipboard() -> bool {
    let Some(path) = path() else {
        return false;
    };
    match std::fs::read(path.with_file_name("clipboard.json")) {
        Ok(data) => serde_json::from_slice(&data).unwrap_or(false),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

pub(super) fn store(name: &str, value: &impl serde::Serialize) -> bool {
    if let Some(p) = path()
        && let Some(dir) = p.parent()
        && std::fs::create_dir_all(dir).is_ok()
        && let Ok(s) = serde_json::to_vec(value)
    {
        return std::fs::write(p.with_file_name(name), s).is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_settings_keep_the_screen_arrangement() {
        let saved = Layout {
            mac: Edge::Left,
            revision: 52,
            options: Default::default(),
        };
        let mut json = serde_json::to_value(saved).unwrap();
        json.as_object_mut().unwrap().remove("options");
        let upgraded: Layout = serde_json::from_value(json).unwrap();
        assert_eq!(upgraded, saved);
        assert_eq!(upgraded.options.capacity(), 3);
        let mut adjusted = saved;
        adjusted.options.limit = 5;
        assert_eq!(update(adjusted, Edge::Bottom).options, adjusted.options);
    }
}
