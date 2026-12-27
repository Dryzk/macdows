use super::*;

#[test]
fn one_mouse_moves_window_edits_scrolls_then_takes_it_back() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            p.transfer();
            let r = p.b.d.visible.unwrap().0;
            let editor = Point::new(r.x + r.w / 2, r.y + r.h / 2);
            p.steer(editor);
            p.hold(true);
            p.hold(false);
            p.until(|p| p.a.d.targets.len() == 2);
            p.b.event(event(true, native::TEXT, 0, 0, ZERO, "可编辑 · 246"));
            p.b.event(event(true, native::KEY, 65, 2, ZERO, ""));
            p.a.event(event(false, native::SCROLL, -120, 0, ZERO, ""));
            p.until(|p| p.a.d.targets.len() >= 5);
            let events = &p.a.d.targets;
            assert_eq!(events[0].2, Some(Input::Button(0, true)));
            assert!(events[0].0.distance(Point::new(305, 180)) <= 2);
            assert_eq!(events[1].2, Some(Input::Button(0, false)));
            assert_eq!(events[2].2, Some(Input::Text("可编辑 · 246".into())));
            assert_eq!(events[3].2, Some(Input::Key(65, 2)));
            assert_eq!(events[4].2, Some(Input::Scroll(-120, 0)));
            assert!(p.b.d.keyboard.is_empty());
            p.steer(Point::new(r.x + r.w / 2, r.y + p.b.d.s.px(16)));
            p.hold(true);
            let q = p.b.edge().at(p.b.d.s, 410, 7);
            p.steer(q);
            p.until(|p| {
                p.b.hand.is_some() && p.a.d.moves.last().is_some_and(|m| m.1 == Placement::Follow)
            });
            p.back();
            assert!(p.a.hand.is_some());
            p.a.d.hardware = Point::new(574, 292);
            p.a.d.buttons = 0;
            p.until(|p| p.b.view.is_none() && p.a.out.is_none());
            assert!(p.a.d.foreground.unwrap().contains(p.a.d.hardware));
            assert!(p.b.d.visible.is_none());
        }
    }
}

#[test]
fn edit_with_native_keyboard_and_return_using_other_mouse() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.back();
    let win = p.b.d.visible.unwrap().0;
    let editor = Point::new(win.x + 160, win.y + 120);
    for b in [1, 0] {
        p.b.event(event(true, native::BUTTON, 0, b, editor, ""));
    }
    p.b.event(event(true, native::TEXT, 0, 0, ZERO, "原生中文输入"));
    p.until(|p| p.a.d.targets.len() == 3);
    assert_eq!(
        p.a.d.targets.last().unwrap().2,
        Some(Input::Text("原生中文输入".into()))
    );
    p.b.d.hardware = Point::new(win.x + 200, win.y + 16);
    p.b.d.buttons = 1;
    p.b.event(event(true, native::BUTTON, 0, 1, p.b.d.hardware, ""));
    p.b.step();
    p.b.d.hardware = Point::new(0, 250);
    p.until(|p| matches!(p.a.role, Role::Guest(_)) && p.a.hand.is_some());
    p.b.d.relative = Point::new(-724, 140);
    p.until(|p| p.a.d.hardware.x < 1800);
    p.b.d.buttons = 0;
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert!(p.a.d.foreground.unwrap().contains(p.a.d.hardware));
}

#[test]
fn delayed_first_frame_never_parks_the_window_or_flashes_a_blank_surface() {
    let mut p = Pair::new(false, Edge::Right);
    p.a.d.wait_video = true;
    p.start_drag();
    p.hold(false);
    assert!(!p.a.d.moves.iter().any(|m| m.1 == Placement::Park));
    assert!(p.b.d.visible.is_none());
    frame(p.a.out.as_ref().unwrap().id, &p.a.link.video);
    p.until(|p| p.a.d.foreground.unwrap().x > p.a.d.s.w && p.b.d.visible.is_some());
}

#[test]
fn capture_error_and_escape_return_control_without_stuck_buttons() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.a.d.live.store(false, Ordering::SeqCst);
    p.until(|p| p.b.view.is_none() && p.a.out.is_none());
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    p.steer(Point::new(290, 615));
    p.hold(true);
    assert_eq!(p.b.d.injected, 1);
    p.a.event(event(false, native::DISMISS, 0, 0, ZERO, ""));
    p.settled();
}

#[test]
fn stale_events_and_invalid_window_ids_cannot_inject() {
    let mut p = Pair::new(false, Edge::Right);
    assert!(p.b.receive(Msg::Action(500, Input::Text("stale".into()))));
    p.enter();
    assert!(p.b.receive(Msg::Action(500, Input::Text("wrong session".into()))));
    assert!(!p.b.receive(Msg::Action(1, Input::Key(800, 0))));
    p.back();
    assert!(p.b.receive(Msg::Action(1, Input::Text("late".into()))));
    assert!(p.a.receive(Msg::Point(12, 0, 0, Some(Input::Button(0, true)))));
    assert!(p.a.d.targets.is_empty() && p.b.d.keyboard.is_empty());
}

#[test]
fn failure_to_park_rolls_back_both_halves() {
    let mut p = Pair::new(false, Edge::Right);
    p.a.d.refuse_park = true;
    p.start_drag();
    p.hold(false);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    assert!(p.b.d.visible.is_none());
}

#[test]
fn loss_of_permission_or_screen_lock_stops_input() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.b.d.access = false;
    p.b.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| !p.a.ready() && !p.b.ready() && p.a.out.is_none() && p.b.view.is_none());
    assert!(!p.a.d.captured);
    p.a.d.locked = true;
    p.a.checked_lock = Instant::now() - Duration::from_secs(1);
    assert!(!p.a.step());
}

#[test]
fn native_resize_zoom_and_return_keep_application_usable() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    p.back();
    let r = p.b.d.visible.unwrap().0;
    let start = Point::new(r.right() - 2, r.bottom() - 2);
    p.b.d.hardware = start;
    p.b.d.buttons = 1;
    p.b.event(event(true, native::BUTTON, 0, 1, start, ""));
    p.b.step();
    let dest = Point::new(start.x + 85, start.y + 44);
    p.b.d.hardware = dest;
    p.b.step();
    p.b.d.buttons = 0;
    p.b.event(event(true, native::BUTTON, 0, 0, dest, ""));
    p.until(|p| p.a.d.foreground.unwrap().w > EDITOR.w);
    let bigger = p.b.d.visible.unwrap().0;
    assert_eq!(bigger.w, r.w + 85);
    assert_eq!(bigger.h, r.h + 44);
    p.b.event(event(true, native::ZOOM, 0, 0, ZERO, ""));
    assert_eq!(p.b.d.visible.unwrap().0, p.b.d.s.work);
    p.b.event(event(true, native::ZOOM, 0, 0, ZERO, ""));
    assert_eq!(p.b.d.visible.unwrap().0, bigger);
    p.b.single_command(WindowAction::Return);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert!(p.a.d.s.work.contains(p.a.d.foreground.unwrap().origin()));
}

#[test]
fn drop_while_projected_editor_has_a_pressed_button_releases_it() {
    let mut p = Pair::new(false, Edge::Right);
    p.transfer();
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 200, r.y + 145));
    p.hold(true);
    p.until(|p| p.a.d.targets.last().is_some_and(|x| x.1 == 1));
    p.a.reset();
    assert_eq!(p.a.d.targets.last().unwrap().1, 0);
    assert!(!p.a.d.captured);
    assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
}

#[test]
fn quick_minimize_and_reveal_keep_the_same_session_and_image() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        let r = p.b.d.visible.unwrap().0;
        let focus = if mac {
            Point::new(r.x + p.b.d.s.px(35), r.y + p.b.d.s.px(15))
        } else {
            Point::new(r.right() - p.b.d.s.px(112), r.y + p.b.d.s.px(16))
        };
        let id = p.b.view.as_ref().unwrap().id;
        p.steer(focus);
        p.hold(true);
        p.hold(false);
        assert!(p.b.single().minimized);
        assert!(p.b.d.visible.is_none());
        assert!(!p.b.view.as_ref().unwrap().interactive());
        let sent = p.a.d.targets.len();
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "ignored"));
        p.b.single_command(WindowAction::Reveal);
        assert!(!p.b.single().minimized);
        assert_eq!(p.b.d.visible, Some((r, ViewState::Drop)));
        assert_eq!(p.b.view.as_ref().unwrap().id, id);
        p.steer(Point::new(r.x + 108, r.y + 120));
        p.hold(true);
        p.hold(false);
        p.until(|p| p.a.d.targets.len() >= sent + 2);
        assert_eq!(p.a.d.targets[sent].2, Some(Input::Button(0, true)));
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.b.event(event(true, native::MINIMIZED, 0, 0, ZERO, ""));
        assert!(p.b.view.as_ref().unwrap().interactive());
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.b.single_command(WindowAction::Return);
        p.until(|p| p.a.out.is_none() && p.b.view.is_none());
        let back = p.a.d.foreground.unwrap();
        assert_eq!(back.fit(p.a.d.s.work), back);
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    }
}

#[test]
fn unplug_restores_real_window_and_cursor_before_releasing_display() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        p.a.d.attached = false;
        p.a.checked = Instant::now() - Duration::from_secs(1);
        assert!(!p.a.step());
        assert!(!p.a.d.direct && !p.a.d.captured && p.a.d.slot_closed);
        assert!(p.a.d.s.bounds().contains(p.a.d.hardware));
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
        assert!(p.a.d.s.work.contains(p.a.d.foreground.unwrap().origin()));
    }
}

#[test]
fn a_dpi_change_during_landing_does_not_shrink_the_original_on_recall() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let parked = p.a.d.foreground.unwrap();
    p.a.d.foreground = Some(Rect::new(parked.x, parked.y, 488, 288));
    p.until(|p| p.b.view.as_ref().is_some_and(|v| v.original.w == 488));
    p.b.single_command(WindowAction::Return);
    p.until(|p| p.a.out.is_none());
    let actual = p.a.d.foreground.unwrap();
    assert_eq!((actual.w, actual.h), (EDITOR.w, EDITOR.h));
}
