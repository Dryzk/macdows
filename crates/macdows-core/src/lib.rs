//! Geometry shared by the Windows and macOS clients.
#![forbid(unsafe_code)]

mod desktop;
pub mod keys;
pub use desktop::*;

/// Map a zero-based position between two full screen edges, preserving endpoints.
/// Both edges must start at the same end (top or left). A single source position
/// maps to the middle of the destination. Empty edges and invalid offsets fail.
pub fn map_edge_offset(offset: u32, source_len: u32, target_len: u32) -> Option<u32> {
    if offset >= source_len || target_len == 0 {
        return None;
    }
    if source_len == 1 {
        return Some(target_len / 2);
    }

    // Round to the nearest position without using platform-specific DPI units.
    let span = u64::from(source_len - 1);
    let scaled = u64::from(offset) * u64::from(target_len - 1);
    Some(((scaled + span / 2) / span) as u32)
}

#[cfg(test)]
mod tests {
    use super::map_edge_offset;

    #[test]
    fn keeps_corners_aligned() {
        assert_eq!(map_edge_offset(0, 1080, 1800), Some(0));
        assert_eq!(map_edge_offset(1079, 1080, 1800), Some(1799));
    }

    #[test]
    fn rounds_in_both_directions() {
        assert_eq!(map_edge_offset(540, 1080, 1800), Some(900));
        assert_eq!(map_edge_offset(900, 1800, 1080), Some(540));
    }

    #[test]
    fn handles_single_position_edges() {
        assert_eq!(map_edge_offset(0, 1, 5), Some(2));
        assert_eq!(map_edge_offset(2, 5, 1), Some(0));
    }

    #[test]
    fn rejects_positions_outside_the_edge() {
        assert_eq!(map_edge_offset(0, 0, 10), None);
        assert_eq!(map_edge_offset(0, 10, 0), None);
        assert_eq!(map_edge_offset(10, 10, 20), None);
    }
}
