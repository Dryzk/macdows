//! Fixed-size records for frequent moves. Keyboard input, buttons and all
//! other commands still use the ordinary control format and the same FIFO.

use super::{Input, Msg, Point};

pub(super) const POINTER: u8 = 7;
const DESKTOP: u8 = 1;
const WINDOW: u8 = 2;
const HOVER: u8 = 3;
const WHEEL: u8 = 4;
const WINDOW_WHEEL: u8 = 5;

pub(super) fn write(m: &Msg, out: &mut Vec<u8>) -> bool {
    let (tag, id, x, y, scroll) = match *m {
        Msg::Move(id, Point { x, y }) if u16::try_from(x).is_ok() && u16::try_from(y).is_ok() => {
            (DESKTOP, id, x as u16, y as u16, None)
        }
        Msg::Point(id, x, y, None) => (WINDOW, id, x, y, None),
        Msg::Hover(id, Some((x, y))) => (HOVER, id, x, y, None),
        Msg::Action(id, Input::Scroll(dy, dx)) => (WHEEL, id, 0, 0, Some((dy, dx))),
        Msg::Point(id, x, y, Some(Input::Scroll(dy, dx))) => {
            (WINDOW_WHEEL, id, x, y, Some((dy, dx)))
        }
        _ => return false,
    };
    if scroll.is_some_and(|(dy, dx)| !Input::Scroll(dy, dx).valid()) {
        return false;
    }
    out.extend_from_slice(&[POINTER, tag]);
    out.extend_from_slice(&id.to_be_bytes());
    if tag != WHEEL {
        out.extend_from_slice(&x.to_be_bytes());
        out.extend_from_slice(&y.to_be_bytes());
    }
    if let Some((dy, dx)) = scroll {
        out.extend_from_slice(&(dy as i16).to_be_bytes());
        out.extend_from_slice(&(dx as i16).to_be_bytes());
    }
    true
}

pub(super) fn read(data: &[u8]) -> Option<Msg> {
    let (&tag, body) = data.split_first()?;
    let (id, fields) = body.split_at_checked(8)?;
    let id = u64::from_be_bytes(id.try_into().ok()?);
    let u = |a, b| u16::from_be_bytes([a, b]);
    let wheel = |a, b, c, d| {
        Input::Scroll(
            i16::from_be_bytes([a, b]).into(),
            i16::from_be_bytes([c, d]).into(),
        )
    };
    Some(match (tag, fields) {
        (DESKTOP, &[a, b, c, d]) => Msg::Move(id, Point::new(u(a, b).into(), u(c, d).into())),
        (WINDOW, &[a, b, c, d]) => Msg::Point(id, u(a, b), u(c, d), None),
        (HOVER, &[a, b, c, d]) => Msg::Hover(id, Some((u(a, b), u(c, d)))),
        (WHEEL, &[a, b, c, d]) => Msg::Action(id, wheel(a, b, c, d)),
        (WINDOW_WHEEL, &[a, b, c, d, e, f, g, h]) => {
            Msg::Point(id, u(a, b), u(c, d), Some(wheel(e, f, g, h)))
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_motion_round_trips_and_rejects_truncated_records() {
        for msg in [
            Msg::Move(1, Point::new(1270, 540)),
            Msg::Point(3, 65535, 0, None),
            Msg::Hover(u64::MAX, Some((1, 120))),
            Msg::Action(1, Input::Scroll(-120, 33)),
            Msg::Point(9, 42, 56000, Some(Input::Scroll(-3840, 3840))),
        ] {
            let mut dst = Vec::new();
            assert!(write(&msg, &mut dst));
            assert!(dst.len() < serde_json::to_vec(&msg).unwrap().len() + 1);
            for n in 1..dst.len() {
                assert!(read(&dst[1..n]).is_none());
            }
            assert_eq!(read(&dst[1..]), Some(msg));
            dst.push(0);
            assert!(read(&dst[1..]).is_none());
        }
        let mut dst = Vec::new();
        assert!(!write(&Msg::Move(1, Point::new(-1, 3)), &mut dst));
        assert!(!write(
            &Msg::Action(1, Input::Scroll(i32::MAX, 0)),
            &mut dst
        ));
        assert!(dst.is_empty());
    }
}
