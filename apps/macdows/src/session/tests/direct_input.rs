use super::*;

#[test]
fn a_trackpad_tap_shorter_than_a_poll_hits_the_remote_window_exactly_once() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        let r = p.b.d.visible.unwrap().0;
        p.steer(Point::new(r.x + r.w / 2, r.y + r.h / 2));
        for down in [1, 1, 0, 0] {
            p.a.event(event(false, native::BUTTON, 0, down, ZERO, ""));
        }
        p.until(|p| p.a.d.targets.len() == 2);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
        assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
        assert!(p.a.d.targets[0].0.distance(Point::new(305, 180)) <= 2);
        p.back();
        assert_eq!(p.a.d.targets.len(), 2);
    }
}

#[test]
fn a_right_click_that_precedes_native_hover_keeps_the_pointer_on_the_owner() {
    for edge in Edge::ALL {
        let mut p = Pair::new(false, edge);
        p.a.d.controller = true;
        let (source, view) = point_at_original(&mut p);
        if edge == Edge::Right {
            let shift = if crate::MAC { 56 } else { 0x2a };
            p.a.event(event(false, native::PHYSICAL, shift, 1, ZERO, ""));
            assert!(matches!(p.a.role, Role::Drive(a) if !a.keys.is_empty()));
        }
        // A projected press temporarily invalidates the usual hover report.
        p.a.d.buttons = 2;
        p.a.event(event(false, native::BUTTON, 1, 1, ZERO, ""));
        p.until(|p| {
            p.a.out.as_ref().unwrap().held == 2
                && matches!(p.a.role, Role::Drive(a) if a.hover.is_none())
        });
        p.a.d.buttons = 0;
        p.a.event(event(false, native::BUTTON, 1, 0, ZERO, ""));
        p.until(|p| {
            p.a.d
                .targets
                .iter()
                .any(|t| t.2 == Some(Input::Button(1, false)))
        });
        assert!(
            p.a.d.direct && p.a.d.captured,
            "cursor returned before the popup opened"
        );
        if edge == Edge::Right {
            p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
            assert!(matches!(p.a.role, Role::Drive(a) if a.keys.is_empty()));
        }
        let at = view.map(p.b.d.hardware, source);
        assert!(at.distance(p.a.d.hardware) <= 2);
        assert_eq!(p.a.out.as_ref().unwrap().held, 0);
        p.a.d.native_content = true;
        let item = Point::new(at.x + 32, at.y + 20);
        p.a.d.hardware = item;
        p.until(|p| p.b.d.hardware.distance(source.map(item, view)) <= 2);
        assert_eq!(p.a.d.targets.iter().filter(|t| t.2.is_some()).count(), 2);
        p.a.d.native_content = false;
        p.until(|p| !p.a.d.direct);
        assert!(p.a.d.captured && p.a.d.resumed == 1);
        p.back();
    }
}

#[test]
fn right_release_cannot_acquire_a_covered_or_departed_viewer() {
    for obscured in [true, false] {
        let mut p = Pair::new(false, Edge::Left);
        p.a.d.controller = true;
        let (_, view) = point_at_original(&mut p);
        p.a.d.buttons = 2;
        p.a.event(event(false, native::BUTTON, 1, 1, ZERO, ""));
        p.until(|p| p.a.out.as_ref().unwrap().held == 2);
        if obscured {
            p.b.d.covered = true;
        } else {
            let outside = Point::new(
                view.x + view.w / 2,
                if view.y > 40 {
                    view.y - 26
                } else {
                    view.bottom() + 26
                },
            );
            p.steer(outside);
        }
        p.a.d.buttons = 0;
        p.a.event(event(false, native::BUTTON, 1, 0, ZERO, ""));
        p.until(|p| p.a.out.as_ref().unwrap().held == 0);
        assert!(p.a.d.captured && !p.a.d.direct && p.a.d.resumed == 0);
        p.back();
    }
}

#[test]
fn physical_hardware_goes_to_the_original_without_duplicate_clicks() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            let (source, view) = point_at_original(&mut p);
            p.until(|p| p.a.d.direct);
            assert!(
                p.a.d
                    .hardware
                    .distance(source.map(Point::new(source.x + 305, source.y + 180), source))
                    <= 2
            );
            let pos = Point::new(source.x + 180, source.y + 100);
            p.a.d.hardware = pos;
            p.a.d.buttons = 1;
            p.until(|p| p.b.d.hardware.distance(source.map(pos, view)) <= 1);
            assert!(matches!(p.b.role,Role::Guest(g) if g.buttons==0));
            p.a.d.buttons = 0;
            p.a.step();
            assert!(p.a.d.targets.is_empty());
            assert!(p.b.d.actions.iter().all(|(_, _, e)| e.is_none()));
            p.a.d.hardware = Point::new(source.x + 120, source.y + 16);
            p.until(|p| !p.a.d.direct);
            assert_eq!(p.a.d.resumed, 1);
            p.back();
            assert!(p.b.view.as_ref().unwrap().interactive());
        }
    }
}

#[test]
fn both_windows_can_stay_across_the_seam_while_the_two_mice_trade_control() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    let (_, a) = point_at_original(&mut p);
    p.hold(true);
    p.hold(false);
    p.until(|p| p.a.d.targets.len() == 2);
    p.back();
    std::mem::swap(&mut p.a, &mut p.b);
    p.a.d.native_caption = true;
    let (source, b) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let caption = Point::new(source.x + 135, source.y + 22);
    p.a.d.hardware = caption;
    p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(source.map(caption, b)) <= 2);
    p.hold(true);
    p.hold(false);
    p.steer(Point::new(b.x + 152, b.y + 133));
    p.until(|p| p.a.d.direct);
    assert!(p.a.d.targets.is_empty());
    // A real Mac press on B reclaims this viewer only. It must not send
    // either window home or lose the next Mac -> Windows touchpad gesture.
    let on_b = p.b.d.hardware;
    for down in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, down, on_b, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2 && !p.a.d.captured);
    p.settled();
    std::mem::swap(&mut p.a, &mut p.b);
    p.a.d.hardware = p.at(70);
    p.a.step();
    p.enter();
    let on_a = Point::new(a.x + 224, a.y + 180);
    p.steer(on_a);
    p.hold(true);
    p.hold(false);
    p.a.event(event(false, native::SCROLL, -120, 0, ZERO, ""));
    p.until(|p| p.a.d.targets.len() == 5);
    p.steer(Point::new(on_a.x + 3, on_a.y + 4));
    assert!(p.a.d.captured && !p.a.d.direct && p.a.d.continuous_pointer());
    assert_eq!(p.a.d.targets[4].2, Some(Input::Scroll(-120, 0)));
    for side in [&p.a, &p.b] {
        assert!(side.view.as_ref().unwrap().interactive());
        assert!(side.out.as_ref().is_some_and(|o| o.parked && o.held == 0));
    }
    p.back();
    p.a.single_command(WindowAction::Recall);
    p.b.single_command(WindowAction::Recall);
    p.until(|p| p.a.view.is_none() && p.b.view.is_none());
    for side in [&p.a, &p.b] {
        assert!(side.out.is_none());
        assert!(side.d.s.work.contains(side.d.foreground.unwrap().origin()));
    }
}

#[test]
fn windows_mouse_can_click_title_and_tab_on_mac_then_move_back_into_content() {
    for edge in Edge::ALL {
        let mut p = Pair::new(false, edge);
        p.a.d.native_caption = true;
        let (source, view) = point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        let caption = Point::new(source.x + 174, source.y + 22);
        let target = source.map(caption, view);
        p.a.d.hardware = caption;
        p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(target) <= 2);
        p.hold(true);
        assert!(p.b.gesture.is_some());
        p.hold(false);
        // A click on a custom client tab immediately after the caption
        // must still get one complete click. It also fences the earlier up.
        let tab = source.map(Point::new(source.x + 358, source.y + 23), view);
        p.steer(tab);
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() >= 2);
        assert_eq!(p.a.d.targets.len(), 2);
        for (i, (at, held, event)) in p.a.d.targets.iter().enumerate() {
            assert!(at.distance(Point::new(358, 23)) <= 3);
            assert_eq!(*event, Some(Input::Button(0, i == 0)));
            assert_eq!(*held, u8::from(i == 0));
        }
        assert!(p.a.d.captured && matches!(p.b.role, Role::Guest(g) if g.buttons==0));
        p.steer(Point::new(view.x + 177, view.y + 134));
        p.until(|p| p.a.d.direct);
        assert!(p.a.d.captured && p.a.out.as_ref().unwrap().held == 0);
    }
}

#[test]
fn a_late_title_click_cannot_revoke_an_active_original() {
    let mut p = Pair::new(false, Edge::Left);
    p.a.d.native_caption = true;
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    for x in [115, 285] {
        // Both packets can arrive after the pointer has re-entered the
        // native content area. Neither is a second physical mouse.
        let point = Point::new(view.x + x, view.y + 16);
        for down in [true, false] {
            p.b.view_send(point, Some(Input::Button(0, down)));
        }
    }
    p.until(|p| p.a.d.targets.len() >= 2);
    assert!(p.a.d.captured && p.a.d.resumed == 1);
    assert_eq!(p.a.d.targets.len(), 2);
    assert!(p.a.d.targets[0].0.x > EDITOR.w / 2);
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
    assert!(matches!(p.b.role, Role::Guest(_)));
    p.back();
}

#[test]
fn a_late_desktop_click_on_the_view_is_not_a_second_mouse() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Left);
        p.a.d.continuous = mac;
        let (_, view) = point_at_original(&mut p);
        if !mac {
            p.until(|p| p.a.d.direct);
        }
        let q = Point::new(view.x + 170, view.y + 120);
        for down in [1, 0] {
            p.b.event(event(true, native::RELAY_BUTTON, 0, down, q, ""));
        }
        p.until(|p| p.a.d.targets.len() == 2);
        assert!(p.a.d.captured && matches!(p.b.role, Role::Guest(_)));
        assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
        assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
        p.back();
    }
}

#[test]
fn a_real_second_mouse_press_immediately_reclaims_the_viewer() {
    let mut p = Pair::new(false, Edge::Left);
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let q = Point::new(view.x + 180, view.y + 140);
    for down in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, down, q, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2);
    assert!(!p.a.d.captured && !p.a.d.direct && matches!(p.b.role, Role::Local));
    assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
}

#[test]
fn a_transparent_corner_transfers_the_last_position_without_reentering_the_source() {
    let mut p = Pair::new(false, Edge::Left);
    p.a.d.controller = true;
    p.a.d.native_content = true;
    let (source, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let corner = Point::new(source.right() - 1, source.bottom() - 1);
    p.a.d.covered = true;
    p.a.d.hardware = corner;
    thread::sleep(Duration::from_millis(42));
    p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(source.map(corner, view)) <= 2);
    assert!(p.a.d.captured && p.a.d.targets.is_empty());
    p.a.d.covered = false;
    p.steer(Point::new(view.x + view.w / 2, view.y + 12));
    p.until(|p| p.a.d.targets.iter().any(|(_, _, input)| input.is_none()));
    assert!(!p.a.d.direct && p.a.d.captured);
    p.back();
}

#[test]
fn obscuring_either_end_switches_out_of_direct_mode() {
    for viewer in [true, false] {
        let mut p = Pair::new(false, Edge::Left);
        point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        if viewer {
            p.b.d.covered = true;
        } else {
            p.a.d.covered = true;
        }
        p.until(|p| !p.a.d.direct);
        assert_eq!(p.a.d.resumed, 1);
        assert!(p.a.d.targets.is_empty());
        assert!(p.a.d.captured);
        p.back();
    }
}

#[test]
fn another_mouse_can_take_over_an_active_original_without_echo() {
    let mut p = Pair::new(false, Edge::Left);
    let (_, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    let q = Point::new(view.x + 190, view.y + 120);
    if let Role::Guest(g) = &mut p.b.role {
        g.last_motion = Instant::now() - Duration::from_secs(1);
    }
    p.b.d.hardware = q;
    p.settled();
    assert!(!p.a.d.direct && p.a.out.is_some());
    for b in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, b, q, ""));
    }
    p.until(|p| p.a.d.targets.len() == 2);
    assert_eq!(p.a.d.targets[0].2, Some(Input::Button(0, true)));
    assert_eq!(p.a.d.targets[1].2, Some(Input::Button(0, false)));
}

#[test]
fn native_hover_renews_but_leaves_when_hidden_without_mouse_movement() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        let view = p.b.d.visible.unwrap().0;
        let point = Point::new(view.x + 120, view.y + 155);
        p.b.d.hardware = point;
        // A hover from the drop position can already be in flight when
        // p.back() completes. Start counting at the requested test point.
        let expected = view.map(point, EDITOR.at(0, 0));
        p.until(|p| {
            p.a.d
                .hover_events
                .last()
                .is_some_and(|e| e.is_some_and(|at| at.distance(expected) <= 2))
        });
        let first = p.a.d.hover_events.len();
        let renewals = p.a.d.renewals;
        p.until(|p| p.a.d.renewals > renewals);
        assert_eq!(p.b.d.shape, 1);
        let id = p.b.view.as_ref().unwrap().id;
        assert_eq!(p.a.d.hover_events.len(), first);
        assert!(p.a.receive(Msg::Hover(id + 2, None)));
        assert_eq!(p.a.d.hover_events.len(), first);
        p.b.d.covered = true;
        p.until(|p| p.a.d.hover_events.last() == Some(&None));
        assert_eq!(p.b.d.shape, 0);
        p.b.d.covered = false;
        p.until(|p| p.a.d.hover_events.len() == first + 2);
        p.until(|p| p.b.d.shape == 1);
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.until(|p| p.a.d.hover_events.len() == first + 3);
        assert_eq!(p.a.d.hover_events.last(), Some(&None));
        assert!(p.a.d.targets.is_empty());
    }
}

#[test]
fn only_the_current_window_can_choose_a_cursor_shape() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 123, r.y + 185));
    p.b.event(event(
        true,
        native::MOVE,
        0,
        0,
        Point::new(r.x + 123, r.y + 185),
        "",
    ));
    p.until(|p| p.b.d.shape == 1);
    p.b.receive(Msg::Shape(id + 2, 2));
    p.b.receive(Msg::Shape(id, 31));
    assert_eq!(p.b.d.shape, 1);
    p.b.single_command(WindowAction::Return);
    assert_eq!(p.b.d.shape, 0);
    p.b.receive(Msg::Shape(id, 2));
    assert_eq!(p.b.d.shape, 0);
}

#[test]
fn an_unrealistic_viewport_cannot_reposition_the_physical_mouse() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let Role::Drive(a) = p.a.role else { panic!() };
    let area = display_for(&p);
    p.a.slot = Some(area);
    p.a.d.foreground = Some(EDITOR.at(area.x + 34, area.y + 10));
    for invalid in [
        Msg::Over(a.seq, Some((id, Rect::new(0, 0, 65535, 65535)))),
        Msg::Over(a.seq, Some((id + 2, p.b.d.s.bounds()))),
        Msg::Over(a.seq, Some((id, Rect::new(-800, -120, 1920, 1080)))),
    ] {
        assert!(p.a.receive(invalid));
        assert!(matches!(p.a.role,Role::Drive(d) if d.hover.is_none()));
    }
    assert!(!p.a.d.direct);
    p.back();
}
