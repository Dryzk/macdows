use super::*;

#[test]
fn dragging_can_reverse_before_button_up() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            p.start_drag();
            p.back();
            assert!(p.a.hand.is_some());
            p.a.d.hardware = Point::new(460, 218);
            p.a.d.buttons = 0;
            p.until(|p| p.b.view.is_none() && p.a.out.is_none());
            assert_eq!(p.a.d.foreground.unwrap().origin(), Point::new(240, 198));
            assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
            assert!(p.b.d.visible.is_none());
        }
    }
}

#[test]
fn delayed_mac_seam_position_during_title_return_does_not_request_control_again() {
    for side in Edge::ALL {
        let mut p = Pair::new(false, side);
        p.transfer();
        let r = p.b.view.as_ref().unwrap().rect;
        p.steer(Point::new(r.x + 180, r.y + 14));
        p.hold(true);
        p.steer(p.b.edge().at(p.b.d.s, 300, 24));
        p.until(|p| p.b.hand.is_some());
        p.b.d.delay_move = true;
        p.back();
        assert!(p.a.hand.is_some());
        let edge = p.b.d.actions.last().unwrap().0;
        assert_eq!(p.b.edge().depth(edge, p.b.d.s), 0);
        p.b.d.delay_move = false;
        p.b.d.move_window(edge);
        assert!(p.b.step());
        assert!(matches!(p.b.role, Role::Local) && !p.b.d.captured);
        p.a.d.hardware = Point::new(720, 388);
        p.a.d.buttons = 0;
        p.until(|p| p.a.out.is_none() && p.b.view.is_none());
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
        assert!(p.a.d.foreground.unwrap().contains(p.a.d.hardware));
    }
}

#[test]
fn drag_a_remote_native_window_back_through_the_entry_edge() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.enter();
        p.steer(Point::new(475, 240));
        p.hold(true);
        p.steer(Point::new(25, 300));
        p.until(|p| p.b.hand.is_some() && p.a.d.visible.is_some());
        p.back();
        assert!(p.a.hand.is_some());
        p.a.d.hardware = Point::new(694, 432);
        p.a.d.buttons = 0;
        p.until(|p| {
            p.a.view.as_ref().is_some_and(|v| v.interactive())
                && p.b.d.foreground.unwrap().x > p.b.d.s.w
        });
        assert!(p.a.d.visible.unwrap().0.contains(p.a.d.hardware));
    }
}

#[test]
fn selecting_text_dragging_file_and_clicking_a_tab_do_not_share() {
    let mut p = Pair::new(false, Edge::Right);
    for start in [
        Point::new(370, 234),
        Point::new(510, 442),
        Point::new(23, 170),
    ] {
        p.a.d.hardware = start;
        p.a.d.buttons = 1;
        p.a.step();
        p.a.d.hardware = p.at(0);
        p.a.step();
        assert!(p.a.out.is_none() && !p.a.d.captured);
        p.a.d.buttons = 0;
        p.a.step();
        assert!(!p.a.d.captured);
    }
    assert!(p.b.view.is_none() && p.b.d.frames == 0);
}

#[test]
fn title_motion_one_frame_after_the_cursor_still_transfers() {
    let mut p = Pair::new(false, Edge::Right);
    let start = p.at(145);
    let rect = EDITOR.at(start.x - 220, start.y - 20);
    p.a.d.foreground = Some(rect);
    p.a.d.hardware = start;
    p.a.d.buttons = 1;
    p.a.step();
    p.a.d.hardware = p.at(0);
    p.a.step();
    assert!(!p.a.d.captured);
    p.a.d.foreground = Some(rect.at(rect.x + 145, rect.y));
    p.until(|s| s.b.hand.is_some() && s.a.d.captured);
}

#[test]
fn title_and_press_coalesced_at_the_seam_do_not_lose_the_grab() {
    let mut p = Pair::new(false, Edge::Right);
    let at = p.at(0);
    let rect = EDITOR.at(at.x - 450, at.y - 20);
    p.a.d.foreground = Some(rect);
    p.a.d.hardware = at;
    p.a.d.buttons = 1;
    p.a.step();
    assert!(!p.a.d.captured);
    p.a.d.foreground = Some(rect.at(rect.x + 230, rect.y));
    p.until(|p| p.b.hand.is_some() && p.a.d.captured);
    let h = p.b.hand.unwrap();
    assert_eq!(h.c.there.offset, Point::new(220, 20));
}

#[test]
fn a_busy_receiver_cannot_strand_a_window_released_before_the_grant() {
    for mac in [false, true] {
        for released_on_entry in [false, true] {
            let mut p = Pair::new(mac, if mac { Edge::Right } else { Edge::Left });
            let start = p.at(330);
            let first = EDITOR.at(start.x - 225, start.y - 22);
            p.a.d.foreground = Some(first);
            p.a.d.hardware = start;
            p.a.d.motion = Some(Grab::new(first, start));
            p.a.d.buttons = 1;
            p.a.step();
            p.a.d.move_window(p.at(7));
            p.until(|p| matches!(p.b.d.visible, Some((_, ViewState::Transit))));
            p.b.d.buttons = 2; // An existing local right click cannot be stolen.
            p.a.d.move_window(p.at(0));
            p.a.d.buttons = u8::from(!released_on_entry);
            p.a.step();
            assert!(p.a.d.captured);
            if !released_on_entry {
                p.a.d.buttons = 0;
                p.a.step();
            }
            p.settled();
            assert!(p.a.out.is_none(), "sender retained an unaccepted window");
            assert_eq!(p.a.d.foreground, Some(first.fit(p.a.d.s.work)));
            p.b.d.buttons = 0;
            p.until(|p| p.b.view.is_none());
            assert!(p.b.d.visible.is_none());
            assert!(p.a.d.targets.is_empty() && p.b.d.actions.is_empty());
            p.transfer();
            p.back();
        }
    }
}

#[test]
fn fast_release_at_the_seam_is_one_drop_not_a_cancel() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            for delayed in [false, true] {
                let mut p = Pair::new(mac, edge);
                let start = p.at(330);
                let rect = EDITOR.at(start.x - 225, start.y - 22);
                p.a.d.foreground = Some(rect);
                p.a.d.hardware = start;
                p.a.d.motion = Some(Grab::new(rect, start));
                p.a.d.buttons = 1;
                p.a.step();
                let end = p.at(0);
                p.a.d.hardware = end;
                p.a.d.buttons = 0;
                if delayed {
                    p.a.step();
                    assert!(p.a.out.is_none() && p.a.seam_release.is_some());
                }
                p.a.d.move_window(end);
                p.until(|p| {
                    p.b.view.as_ref().is_some_and(|v| v.interactive())
                        && p.a.d.moves.last().is_some_and(|m| m.1 == Placement::Park)
                });
                assert!(matches!(p.b.role,Role::Guest(g) if g.buttons==0 && g.injected==0));
                assert!(p.b.hand.is_none() && p.a.seam_release.is_none());
                assert_eq!(
                    p.a.d
                        .moves
                        .iter()
                        .filter(|m| m.1 == Placement::Park)
                        .count(),
                    1
                );
                assert!(p.a.d.targets.is_empty());
                p.back();
                assert!(p.b.view.as_ref().unwrap().interactive());
            }
        }
    }
}

#[test]
fn expired_or_reversed_seam_release_cannot_claim_a_later_window_move() {
    for moved in [false, true] {
        let mut p = Pair::new(false, Edge::Left);
        let start = p.at(332);
        let rect = EDITOR.at(start.x - 200, start.y - 18);
        p.a.d.foreground = Some(rect);
        p.a.d.hardware = start;
        p.a.d.buttons = 1;
        p.a.step();
        let end = p.at(0);
        p.a.d.hardware = end;
        p.a.d.buttons = 0;
        p.a.step();
        assert!(p.a.seam_release.is_some());
        if moved {
            p.a.d.hardware = p.at(10);
        } else {
            p.a.seam_release = Some((end, Instant::now() - Duration::from_millis(95)));
        }
        p.a.step();
        p.a.d.foreground = Some(rect.at(rect.x - 332, rect.y));
        p.a.step();
        assert!(p.a.seam_release.is_none() && p.a.out.is_none() && !p.a.d.captured);
    }
}

#[test]
fn verified_native_move_can_start_on_first_edge_sample() {
    let mut p = Pair::new(false, Edge::Left);
    let at = p.at(0);
    let initial = EDITOR.at(at.x - 120, at.y - 15);
    p.a.d.foreground = Some(initial);
    p.a.d.hardware = at;
    p.a.d.buttons = 1;
    p.a.d.native_move = true;
    p.a.step();
    assert!(p.a.d.captured);
    p.until(|p| p.b.hand.is_some());
    p.hold(false);
    p.until(|p| p.b.view.as_ref().is_some_and(|v| v.interactive()));
    p.back();
}

#[test]
fn late_window_manager_move_during_handoff_retries_but_manual_recall_wins() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    let id = p.b.view.as_ref().unwrap().id;
    let parked = p.a.d.foreground.unwrap();
    p.a.d.foreground = Some(EDITOR.at(-60, 310));
    p.until(|p| {
        p.a.d
            .moves
            .iter()
            .filter(|m| m.1 == Placement::Park)
            .count()
            == 2
    });
    assert_eq!(p.b.view.as_ref().unwrap().id, id);
    assert!(p.b.view.as_ref().unwrap().interactive());
    assert_eq!(p.a.d.foreground.unwrap(), parked);
    thread::sleep(Duration::from_millis(170));
    p.a.step();
    let recalled = EDITOR.at(85, 162);
    p.a.d.foreground = Some(recalled);
    p.until(|p| p.a.out.is_none() && p.b.view.is_none());
    assert_eq!(p.a.d.foreground, Some(recalled));
    assert_eq!(
        p.a.d
            .moves
            .iter()
            .filter(|m| m.1 == Placement::Park)
            .count(),
        2
    );
}
