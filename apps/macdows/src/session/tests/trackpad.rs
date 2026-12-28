//! Use the paired session model. Neither endpoint has access to an OS cursor.

use super::*;

fn pause(p: &mut Pair) {
    p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
}

fn tap(p: &mut Pair) {
    for down in [1, 0] {
        p.a.event(event(false, native::BUTTON, 0, down, ZERO, ""));
    }
}

fn actions(events: &[(Point, u8, Option<Input>)]) -> Vec<(u8, Input)> {
    events
        .iter()
        .filter_map(|(_, held, i)| Some((*held, i.clone()?)))
        .collect()
}

const CLICK: [(u8, Input); 2] = [(1, Input::Button(0, true)), (0, Input::Button(0, false))];

fn still_driving(p: &Pair) {
    assert!(p.a.d.captured && !p.a.d.direct);
    assert_eq!(p.a.d.resumed, 0);
    assert!(matches!(p.a.role, Role::Drive(a) if a.accepted && a.direct.is_none()));
    assert!(matches!(p.b.role, Role::Guest(g) if g.injected == 0));
}

fn hover(p: &mut Pair, view: Rect, original: Rect, point: Point) {
    p.steer(point);
    let local = view.map(point, original.at(0, 0));
    p.until(|p| matches!(p.a.d.hover_events.last(), Some(Some(at)) if at.distance(local) <= 2));
    // A hover on the original moves the Mac system cursor independently.
    p.a.d.hardware = view.map(point, original);
    still_driving(p);
}

#[test]
fn unfocused_mac_trackpad_crosses_title_content_and_desktop_without_reclaim() {
    for edge in Edge::ALL {
        let mut p = Pair::new(true, edge);
        p.a.d.continuous = true;
        let (original, view) = point_at_original(&mut p);
        let desktop = Point::new(view.right() + 40, view.y + 140);
        let title = Point::new(view.x + view.w / 2, view.y + WIN.px(18));
        let content = Point::new(title.x, view.y + view.h / 2);
        assert!(WIN.work.contains(desktop));
        for _ in 0..4 {
            pause(&mut p);
            hover(&mut p, view, original, title);
            p.steer(desktop);
            p.until(|p| p.a.d.hover_events.last() == Some(&None));
            p.a.d.hardware = p.at(30);
            tap(&mut p);
            p.until(|p| {
                matches!(
                    p.b.d.actions.last(),
                    Some((_, 0, Some(Input::Button(0, false))))
                )
            });
            assert!(!p.b.view.as_ref().unwrap().focus);
            hover(&mut p, view, original, title);
            hover(&mut p, view, original, content);
            assert!(!p.b.view.as_ref().unwrap().focus);
            tap(&mut p);
            pause(&mut p);
            p.a.event(event(false, native::SCROLL, 105, -27, ZERO, ""));
            p.until(|p| p.a.d.targets.len() >= 3);
            assert_eq!(actions(&p.b.d.actions), CLICK);
            assert_eq!(p.a.d.targets.len(), 3);
            assert_eq!(actions(&p.a.d.targets[..2]), CLICK);
            assert_eq!(p.a.d.targets[2].2, Some(Input::Scroll(105, -27)));
            let local = view.map(content, original.at(0, 0));
            assert!(
                p.a.d
                    .targets
                    .iter()
                    .all(|(at, _, _)| at.distance(local) <= 2)
            );
            assert!(
                p.b.view
                    .as_ref()
                    .is_some_and(|v| v.focus && v.interactive())
            );
            assert!(matches!(p.b.role, Role::Guest(g) if g.buttons == 0 && g.over_view == 0));
            assert_eq!(p.b.d.visible.unwrap().0, view);
            still_driving(&p);
            p.b.d.actions.clear();
            p.a.d.targets.clear();
        }
        p.back();
        assert!(p.a.d.targets.is_empty());
    }
}

#[test]
fn losing_focus_mid_drag_releases_once_on_the_original_even_outside_the_view() {
    for edge in Edge::ALL {
        let mut p = Pair::new(true, edge);
        p.a.d.continuous = true;
        let (original, view) = point_at_original(&mut p);
        let x = view.x + view.w / 2;
        hover(&mut p, view, original, Point::new(x, view.y + 120));
        p.hold(true);
        p.until(|p| !p.a.d.targets.is_empty());
        pause(&mut p);
        for y in [view.y + WIN.px(18), view.y - 20] {
            let point = Point::new(x, y);
            let local = view.map(point, original.at(0, 0));
            p.steer(point);
            p.until(
                |p| matches!(p.a.d.targets.last(), Some((at, 1, None)) if at.distance(local) <= 2),
            );
            still_driving(&p);
        }
        p.hold(false);
        p.until(|p| {
            matches!(
                p.a.d.targets.last(),
                Some((_, 0, Some(Input::Button(0, false))))
            )
        });
        still_driving(&p);
        p.back();
        assert_eq!(actions(&p.a.d.targets), CLICK);
        assert!(actions(&p.b.d.actions).is_empty());
        assert_eq!(p.b.d.visible.unwrap().0, view);
    }
}

#[test]
fn mac_trackpad_can_alternate_between_native_windows_and_its_own_transferred_window() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (source, view) = point_at_original(&mut p);
    let a = Point::new(view.x + 150, view.y + 120);
    let b = Point::new(WIN.w - 100, WIN.h - 200);
    assert!(view.contains(a) && !view.contains(b));
    p.b.d.actions.clear();
    for point in [b, a, b, a, b] {
        p.steer(point);
        if point == a {
            p.a.d.hardware = view.map(point, source);
            p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
            p.a.event(event(false, native::SCROLL, -36, 0, ZERO, ""));
        }
        p.hold(true);
        p.hold(false);
        assert!(p.a.d.captured && !p.a.d.direct);
        assert!(matches!(p.b.role, Role::Guest(g) if g.buttons == 0));
    }
    p.until(|p| p.a.d.targets.len() >= 6);
    let local: Vec<_> =
        p.b.d
            .actions
            .iter()
            .filter_map(|(at, _, input)| input.as_ref().inspect(|_| assert!(at.distance(b) <= 2)))
            .cloned()
            .collect();
    let remote: Vec<_> =
        p.a.d
            .targets
            .iter()
            .filter_map(|(_, _, i)| i.clone())
            .collect();
    let click = [Input::Button(0, true), Input::Button(0, false)];
    assert_eq!(
        local,
        click.iter().cycle().take(6).cloned().collect::<Vec<_>>()
    );
    assert_eq!(
        remote,
        [
            Input::Scroll(-36, 0),
            Input::Button(0, true),
            Input::Button(0, false)
        ]
        .iter()
        .cycle()
        .take(6)
        .cloned()
        .collect::<Vec<_>>()
    );
    p.back();
}

#[test]
fn after_a_click_and_scroll_one_viewer_correction_cannot_eject_the_trackpad() {
    for evidence in [None, Some(false)] {
        let mut p = Pair::new(true, Edge::Right);
        p.a.d.continuous = true;
        p.b.d.mouse_move = evidence;
        let (_, view) = point_at_original(&mut p);
        for n in 0..4 {
            p.hold(true);
            p.hold(false);
            p.a.event(event(false, native::SCROLL, 12, 0, ZERO, ""));
            p.until(|p| p.a.d.targets.len() == 3 * (n + 1));
            let Role::Guest(mut g) = p.b.role else {
                panic!()
            };
            g.last_motion = Instant::now() - Duration::from_millis(70);
            p.b.d.hardware.x += 51;
            p.b.receiving(g);
            let Role::Guest(mut g) = p.b.role else {
                panic!("shift revoked control")
            };
            assert!(g.pending_shift.is_some());
            g.pending_shift.as_mut().unwrap().1 -= Duration::from_millis(600);
            p.b.receiving(g);
            assert!(matches!(p.b.role, Role::Guest(_)));
            p.steer(Point::new(view.x + 225, view.y + 135 + 17 * n as i32));
            assert!(matches!(p.b.role,Role::Guest(g) if g.pending_shift.is_none()));
            assert!(p.a.d.captured);
        }
        let Role::Guest(mut g) = p.b.role else {
            panic!()
        };
        g.last_motion = Instant::now() - Duration::from_secs(1);
        p.b.d.hardware.x += 13;
        if evidence.is_some() {
            p.b.d.mouse_move = Some(true);
        } else {
            p.b.receiving(g);
            let Role::Guest(next) = p.b.role else {
                panic!()
            };
            g = next;
            g.pending_shift.as_mut().unwrap().1 -= Duration::from_millis(25);
            p.b.d.hardware.x += 21;
        }
        p.b.receiving(g);
        assert!(matches!(p.b.role, Role::Local));
        p.settled();
        assert!(p.a.out.is_some() && p.b.view.as_ref().unwrap().interactive());
    }
}

#[test]
fn a_continuous_trackpad_stays_on_windows_across_its_own_mac_application() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (original, view) = point_at_original(&mut p);
    p.until(|p| !p.a.d.hover_events.is_empty());
    for i in 0..4 {
        let pt = Point::new(view.x + 165 + 19 * i, view.y + 132);
        p.steer(pt);
        p.until(|p| {
            p.a.d.hover_events.last().is_some_and(|event| {
                event.is_some_and(|at| at.distance(view.map(pt, original.at(0, 0))) <= 2)
            })
        });
        // A real OS cursor on the virtual screen is independent of the
        // continuous trackpad deltas used to control Windows.
        p.a.d.hardware = view.map(pt, original);
        p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() == (i as usize + 1) * 2);
        assert!(p.a.d.captured && !p.a.d.direct);
        assert_eq!(p.a.d.resumed, 0);
        p.steer(Point::new(view.right() + 35, view.y + 125));
        p.until(|p| p.a.d.hover_events.last() == Some(&None));
        assert!(p.a.d.captured && p.b.view.as_ref().unwrap().interactive());
    }
    p.back();
    assert_eq!(
        p.a.d
            .targets
            .iter()
            .filter(|(_, _, i)| *i == Some(Input::Button(0, true)))
            .count(),
        4
    );
}
