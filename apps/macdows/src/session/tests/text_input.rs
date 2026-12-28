use super::*;

fn target(p: &Pair) -> (u64, u64, Point) {
    let Role::Guest(g) = p.b.role else {
        panic!("guest missing")
    };
    (g.seq, p.b.view.as_ref().unwrap().id, g.point)
}

fn physical(p: &mut Pair, scan: u16, down: bool) {
    let Role::Guest(g) = p.b.role else {
        panic!("guest missing")
    };
    assert!(p.b.receive(Msg::Action(g.seq, Input::Physical(scan, down))));
}

fn direct(p: &mut Pair) -> (u64, u64, Point) {
    point_at_original(p);
    p.until(|p| p.a.d.direct);
    p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
    assert!(p.b.d.focus_requests.is_empty());
    target(p)
}

#[test]
fn windows_controller_keeps_the_keyboard_while_the_viewer_edits_its_own_source() {
    for edge in Edge::ALL {
        let mut p = Pair::new(false, edge);
        p.a.d.controller = true;
        let (_, view) = point_at_original(&mut p);
        p.until(|p| p.a.d.targets.iter().any(|(_, _, action)| action.is_none()));
        assert!(!p.a.d.direct && p.a.d.captured);
        let pos = p.a.d.hardware;
        p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
        let (_, id, _) = target(&p);
        for x in [view.w / 2, view.w / 3, view.w / 2] {
            p.steer(Point::new(view.x + x, view.y + view.h / 2));
            p.a.d.targets.clear();
            p.hold(true);
            p.hold(false);
            p.until(|p| matches!(p.b.role, Role::Guest(g) if g.keyboard == ime::Target::View(id)));
            // The native event enters through the test host's key map,
            // even though the simulated controller always runs Windows.
            let key = if crate::MAC { 45 } else { 0x31 };
            p.a.event(event(false, native::PHYSICAL, key, 1, ZERO, ""));
            p.a.event(event(false, native::PHYSICAL, key, 0, ZERO, ""));
            p.until(|p| p.b.d.keyboard.len() == 2);
            assert_eq!(
                p.b.d.keyboard,
                [Input::Physical(0x31, true), Input::Physical(0x31, false)]
            );
            p.b.d.keyboard.clear();
            p.b.event(event(true, native::TEXT, 0, 0, ZERO, "你"));
            p.until(|p| {
                p.a.d
                    .targets
                    .iter()
                    .any(|(_, _, i)| matches!(i, Some(Input::Text(_))))
            });
            let sent: Vec<_> =
                p.a.d
                    .targets
                    .iter()
                    .filter_map(|(_, _, i)| i.clone())
                    .collect();
            assert_eq!(
                sent,
                [
                    Input::Button(0, true),
                    Input::Button(0, false),
                    Input::Text("你".into())
                ]
            );
            assert!(!p.a.d.direct && p.a.d.captured && p.a.d.keyboard.is_empty());
            assert_eq!(p.a.d.hardware, pos);
        }
        p.back();
        assert!(!p.a.d.captured);
    }
}

#[test]
fn native_menu_returns_an_editor_to_projected_ime_after_dismissal() {
    let mut p = Pair::new(false, Edge::Left);
    p.a.d.controller = true;
    let (_, view) = point_at_original(&mut p);
    p.until(|p| !p.a.d.targets.is_empty());
    let (_, id, _) = target(&p);
    assert!(!p.a.d.direct);
    p.a.d.native_content = true;
    p.until(|p| p.a.d.direct);
    p.a.d.buttons = 1;
    p.until(|p| !p.b.d.focus_requests.is_empty());
    p.a.d.native_content = false;
    p.a.d.buttons = 0;
    p.until(|p| !p.a.d.direct);
    assert!(p.a.d.captured);
    p.steer(Point::new(view.x + 120, view.y + 130));
    p.hold(true);
    p.hold(false);
    p.until(|p| matches!(p.b.role,Role::Guest(g) if g.keyboard == ime::Target::View(id)));
    p.b.event(event(true, native::TEXT, 0, 0, ZERO, "测"));
    p.until(|p| {
        p.a.d
            .targets
            .iter()
            .any(|(_, _, i)| matches!(i, Some(Input::Text(_))))
    });
    assert!(!p.a.d.direct);
    assert_eq!(
        p.a.d
            .targets
            .iter()
            .filter(|(_, _, i)| matches!(i, Some(Input::Button(..))))
            .count(),
        2
    );
    p.back();
}

#[test]
fn stationary_hardware_click_hands_the_ime_to_the_viewer_without_a_second_click() {
    for edge in Edge::ALL {
        let mut p = Pair::new(false, edge);
        let (seq, id, point) = direct(&mut p);
        assert!(!p.b.view.as_ref().unwrap().focus, "hover stole focus");
        p.b.d.focus_pending = true;
        p.a.d.buttons = 1;
        p.until(|p| !p.b.d.focus_requests.is_empty());
        p.a.d.buttons = 0;
        for _ in 0..4 {
            assert!(p.a.step() && p.b.step());
        }
        assert_eq!(p.b.d.focus_requests, [point]);
        assert!(
            matches!(p.b.role, Role::Guest(g) if g.buttons==0 && g.keyboard==ime::Target::View(id))
        );
        assert!(p.a.d.direct && p.a.d.targets.is_empty());
        // Only the physical positions cross to the viewer. The first two
        // pairs arrive while its key window is still changing.
        let input = [
            Input::Physical(0x31, true),
            Input::Physical(0x31, false),
            Input::Physical(0x17, true),
            Input::Physical(0x17, false),
        ];
        for i in &input {
            p.a.send(Msg::Action(seq, i.clone()));
        }
        p.until(|p| p.b.pending_keys.is_some());
        assert!(p.b.d.keyboard.is_empty() && p.a.d.targets.is_empty());
        p.b.d.focus_pending = false;
        p.until(|p| p.b.d.keyboard.len() == input.len());
        assert_eq!(p.b.d.keyboard, input);
        assert!(p.a.d.targets.is_empty());
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "你"));
        p.until(|p| !p.a.d.targets.is_empty());
        assert_eq!(p.a.d.targets.len(), 1);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Text("你".into())));
        assert!(p.a.d.keyboard.is_empty());
    }
}

#[test]
fn remote_ime_never_accepts_a_driver_commit_or_a_late_viewer_commit() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        let (seq, _, _) = target(&p);
        assert!(p.b.receive(Msg::Action(seq, Input::Text("wrong".into()))));
        assert!(p.b.receive(Msg::Action(seq, Input::Key(65, 2))));
        assert!(translate(event(false, native::TEXT, 0, 0, ZERO, "wrong")).is_none());
        assert!(translate(event(false, native::KEY, 65, 2, ZERO, "")).is_none());
        physical(&mut p, 0x2a, true);
        p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "late"));
        p.b.event(event(true, native::KEY, 65, 2, ZERO, ""));
        physical(&mut p, 0x2a, false);
        physical(&mut p, 0x1e, true);
        physical(&mut p, 0x1e, false);
        assert_eq!(
            p.b.d.keyboard,
            [Input::Physical(0x2a, true), Input::Physical(0x2a, false)]
        );
        p.b.event(event(true, native::ACTIVATE, 0, 0, ZERO, ""));
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "本地确认"));
        p.until(|p| !p.a.d.targets.is_empty());
        assert_eq!(p.a.d.targets.len(), 1);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Text("本地确认".into())));
    }
}

#[test]
fn first_keys_cannot_outlive_blur_minimize_close_retarget_or_disconnect() {
    for mode in 0..6 {
        let mut p = Pair::new(false, Edge::Right);
        p.transfer();
        let (seq, id, _) = target(&p);
        p.b.d.focus_pending = true;
        physical(&mut p, 0x31, true);
        physical(&mut p, 0x31, false);
        assert!(p.b.pending_keys.is_some() && p.b.d.keyboard.is_empty());
        match mode {
            0 => p.b.event(event(true, native::BLUR, 0, 0, ZERO, "")),
            1 => p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, "")),
            2 => {
                assert!(p.b.receive(Msg::End(id)));
            }
            3 => {
                let outside = Point::new(85, 210);
                assert!(p.b.receive(Msg::Move(seq, outside)));
                for down in [true, false] {
                    assert!(p.b.receive(Msg::Action(seq, Input::Button(0, down))));
                }
            }
            4 => p.b.stop_motion(false),
            5 => {
                for _ in 0..32 {
                    physical(&mut p, 0x17, true);
                }
            }
            _ => unreachable!(),
        }
        assert!(p.b.pending_keys.is_none());
        p.b.d.focus_pending = false;
        assert!(p.b.step());
        assert!(p.b.d.keyboard.is_empty());
        if mode == 3 {
            physical(&mut p, 0x12, true);
            physical(&mut p, 0x12, false);
            assert_eq!(
                p.b.d.keyboard,
                [Input::Physical(0x12, true), Input::Physical(0x12, false)]
            );
        }
    }
}

#[test]
fn stale_or_obscured_direct_focus_cannot_activate_another_application() {
    let mut p = Pair::new(false, Edge::Right);
    let (seq, id, point) = direct(&mut p);
    for m in [
        Msg::FocusView(seq + 2, id, point),
        Msg::FocusView(seq, id + 2, point),
        Msg::FocusView(seq, id, ZERO),
    ] {
        assert!(p.b.receive(m));
    }
    p.b.d.covered = true;
    assert!(p.b.receive(Msg::FocusView(seq, id, point)));
    physical(&mut p, 0x1e, true);
    physical(&mut p, 0x1e, false);
    assert!(p.b.d.focus_requests.is_empty() && p.b.d.keyboard.is_empty());
    assert!(!p.b.view.as_ref().unwrap().focus);
    p.b.d.covered = false;
    assert!(p.b.receive(Msg::FocusView(seq, id, point)));
    physical(&mut p, 0x1e, true);
    physical(&mut p, 0x1e, false);
    assert_eq!(p.b.d.focus_requests, [point]);
    assert_eq!(p.b.d.keyboard.len(), 2);
}

#[test]
fn retargeting_while_a_modifier_release_waits_never_leaves_it_pressed() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        let (seq, _, _) = target(&p);
        physical(&mut p, 0x2a, true);
        p.b.d.focus_pending = true;
        physical(&mut p, 0x2a, false);
        assert!(p.b.pending_keys.is_some());
        assert!(p.b.receive(Msg::Move(seq, Point::new(100, 220))));
        for down in [true, false] {
            assert!(p.b.receive(Msg::Action(seq, Input::Button(0, down))));
        }
        assert!(p.b.pending_keys.is_none());
        physical(&mut p, 0x2a, false);
        assert_eq!(
            p.b.d.keyboard,
            [Input::Physical(0x2a, true), Input::Physical(0x2a, false)]
        );
    }
}

#[test]
fn editing_deactivates_once_on_blur_minimize_or_a_click_outside() {
    for mode in 0..3 {
        let mut p = Pair::new(false, Edge::Left);
        p.transfer();
        let (seq, id, _) = target(&p);
        assert!(p.a.receive(Msg::ViewBlur(id + 2)));
        assert_eq!(p.a.d.ended_edits, 0);
        match mode {
            0 => p.b.event(event(true, native::BLUR, 0, 0, ZERO, "")),
            1 => p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, "")),
            _ => {
                assert!(p.b.receive(Msg::Move(seq, Point::new(101, 220))));
                for down in [true, false] {
                    assert!(p.b.receive(Msg::Action(seq, Input::Button(0, down))));
                }
            }
        }
        p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
        p.until(|p| p.a.d.ended_edits > 0);
        assert_eq!(p.a.d.ended_edits, 1);
    }
}

#[test]
fn direct_mouse_updates_the_ibeam_while_moving_and_on_reentry() {
    let mut p = Pair::new(false, Edge::Left);
    let (original, view) = point_at_original(&mut p);
    p.until(|p| p.a.d.direct);
    for moves in 1..=500 {
        p.a.d.hardware = Point::new(original.x + 144 + (moves % 102), original.y + 147);
        assert!(p.a.step() && p.b.step());
        if p.b.d.shape == 1 {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(p.b.d.shape, 1);
    let caption = Point::new(original.x + 144, original.y + 19);
    p.a.d.hardware = caption;
    p.until(|p| !p.a.d.direct && p.b.d.hardware.distance(original.map(caption, view)) < 3);
    p.b.d.shape = 0;
    p.steer(Point::new(view.x + 140, view.y + 168));
    p.until(|p| p.a.d.direct && p.b.d.shape == 1);
}

#[test]
fn direct_release_empty_field_then_typing_newline_and_left_follow_the_caret() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Left);
        let (src, view) = point_at_original(&mut p);
        p.until(|p| p.a.d.direct);
        let local = src.at(0, 0);
        let viewer = view.at(0, 0);
        let at = |x, y| Rect::new(x, y, 1, 23);
        p.a.d.source_caret = Some(at(51, 131));
        p.a.d.buttons = 1;
        p.until(|p| !p.b.d.focus_requests.is_empty());
        p.a.d.buttons = 0;
        p.until(|p| !p.b.d.view_carets.is_empty());
        let first = p.b.d.view_carets[0];
        assert!(
            first
                .origin()
                .distance(local.map(Point::new(51, 131), viewer))
                <= 1
        );
        let mouse = p.b.d.hardware;
        for (x, y, kind, key, text) in [
            (112, 131, native::TEXT, 0, "你好"),
            (51, 162, native::KEY, 269, ""),
            (118, 162, native::TEXT, 0, "输入"),
            (87, 162, native::KEY, 293, ""),
        ] {
            p.a.d.source_caret = Some(at(x, y));
            let count = p.b.d.view_carets.len();
            p.b.event(event(true, kind, key, 0, ZERO, text));
            p.until(|p| p.b.d.view_carets.len() > count);
            let caret = *p.b.d.view_carets.last().unwrap();
            assert!(caret.origin().distance(local.map(Point::new(x, y), viewer)) <= 1);
            assert_eq!(p.b.d.hardware, mouse);
        }
        assert_eq!(p.a.d.targets.len(), 4);
        assert!(p.a.d.keyboard.is_empty());
    }
}

#[test]
fn caret_replies_cannot_outlive_a_click_blur_or_minimize() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        let (_, id, _) = target(&p);
        let ticket = p.b.serial;
        p.b.watch_caret();
        let deliver =
            |p: &mut Pair, id, t| assert!(p.b.receive(Msg::Caret(id, t, 4000, 9000, 15000)));
        deliver(&mut p, id + 2, ticket);
        assert!(p.b.d.view_carets.is_empty());
        deliver(&mut p, id, ticket);
        assert_eq!(p.b.d.view_carets.len(), 1);
        let newer = p.b.serial;
        p.b.watch_caret();
        deliver(&mut p, id, ticket);
        assert!(p.b.receive(Msg::Caret(id, newer, 5000, 9000, 8000)));
        assert_eq!(p.b.d.view_carets.len(), 1);
        deliver(&mut p, id, newer);
        assert_eq!(p.b.d.view_carets.len(), 2);
        p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
        p.b.event(event(true, native::ACTIVATE, 0, 0, ZERO, ""));
        deliver(&mut p, id, newer);
        let third = p.b.serial;
        p.b.watch_caret();
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        deliver(&mut p, id, third);
        assert_eq!(p.b.d.view_carets.len(), 2);
        p.until(|p| p.a.d.ended_edits > 0);
    }
}

#[test]
fn a_focus_timeout_never_replays_typing_after_late_activation() {
    let mut p = Pair::new(true, Edge::Left);
    p.transfer();
    p.b.d.focus_pending = true;
    physical(&mut p, 0x31, true);
    physical(&mut p, 0x31, false);
    assert!(p.b.pending_keys.is_some());
    thread::sleep(Duration::from_millis(235));
    p.b.d.focus_pending = false;
    assert!(p.b.step());
    assert!(p.b.pending_keys.is_none() && p.b.d.keyboard.is_empty());
}

#[test]
fn guest_ime_owns_physical_keys_until_release_and_disconnect() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        let Role::Drive(a) = p.a.role else { panic!() };
        for i in [
            Input::Physical(0x31, true),
            Input::Physical(0x31, false),
            Input::Physical(0x17, true),
            Input::Physical(0x17, false),
            Input::Physical(0x2a, true),
        ] {
            p.a.send(Msg::Action(a.seq, i));
        }
        p.until(|p| p.b.d.keyboard.len() == 5);
        assert!(
            p.a.d.targets.is_empty(),
            "the driver must never pre-compose text"
        );
        p.b.event(event(true, native::TEXT, 0, 0, ZERO, "你"));
        p.until(|p| p.a.d.targets.len() == 1);
        assert_eq!(p.a.d.targets[0].2, Some(Input::Text("你".into())));
        p.back();
        assert_eq!(p.b.d.keyboard.last(), Some(&Input::Physical(0x2a, false)));
        p.enter();
        let Role::Drive(driver) = p.a.role else {
            panic!()
        };
        p.a.send(Msg::Action(driver.seq, Input::Physical(0x1d, true)));
        p.until(|p| p.b.d.keyboard.len() == 7);
        p.b.reset();
        assert_eq!(p.b.d.keyboard.last(), Some(&Input::Physical(0x1d, false)));
    }
}

#[test]
fn origin_activation_pauses_keys_and_keeps_the_mouse_on_the_peer() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let code = if crate::MAC { 56 } else { 0x2a };
    p.a.event(event(false, native::PHYSICAL, code, 1, ZERO, ""));
    p.a.event(event(false, native::PAUSE_KEYS, 0, 0, ZERO, ""));
    p.a.event(event(false, native::PHYSICAL, code, 0, ZERO, ""));
    p.until(|p| p.b.d.keyboard.len() == 2);
    assert_eq!(
        p.b.d.keyboard,
        [Input::Physical(0x2a, true), Input::Physical(0x2a, false)]
    );
    let r = p.b.d.visible.unwrap().0;
    p.steer(Point::new(r.x + 150, r.y + 160));
    p.hold(true);
    p.hold(false);
    p.until(|p| p.a.d.targets.len() == 2);
    assert!(p.a.d.captured && p.b.view.as_ref().unwrap().interactive());
    p.a.event(event(false, native::BLUR, 0, 0, ZERO, ""));
    p.settled();
}
