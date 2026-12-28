use super::*;

#[test]
fn only_a_stationary_local_pointer_away_from_the_edge_can_back_off() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Right);
        let idle = Instant::now() - Duration::from_secs(1);
        let interior = p.at(180);
        p.a.still_pointer = Some((p.at(1), idle));
        assert!(!p.a.idle_pointer());
        p.a.still_pointer = Some((interior, idle));
        assert!(p.a.idle_pointer());
        p.a.d.hardware = p.at(150);
        p.a.local();
        assert!(!p.a.idle_pointer());
        p.a.still_pointer = Some((p.a.d.hardware, idle));
        p.a.d.buttons = 1;
        p.a.local();
        assert!(!p.a.idle_pointer());
    }
}

#[test]
fn immediate_crossings_and_reversals_both_devices_all_edges() {
    for mac in [false, true] {
        for edge in Edge::ALL {
            let mut p = Pair::new(mac, edge);
            for _ in 0..3 {
                p.enter();
                let target = edge.project(p.at(0), p.a.d.s, p.b.d.s, p.b.d.s.px(3));
                assert_eq!(p.b.d.hardware, target);
                p.back();
                assert_eq!(p.a.edge().depth(p.a.d.hardware, p.a.d.s), p.a.d.s.px(5));
            }
        }
    }
}

#[test]
fn physical_touchpad_can_take_over_and_cross_back() {
    let mut p = Pair::new(false, Edge::Right);
    p.enter();
    p.steer(Point::new(850, 420));
    if let Role::Guest(g) = &mut p.b.role {
        g.last_motion = Instant::now() - Duration::from_secs(1);
    }
    p.b.d.hardware = Point::new(0, 482);
    p.until(|p| {
        matches!(p.b.role, Role::Drive(Driver { accepted: true, .. }))
            && matches!(p.a.role, Role::Guest(_))
    });
    assert!(p.b.d.captured && !p.a.d.captured);
    p.b.d.relative = Point::new(70, 0);
    p.settled();
}

#[test]
fn a_late_mac_exit_move_does_not_start_a_second_trip() {
    for (side, held) in Edge::ALL
        .into_iter()
        .flat_map(|side| [(side, false), (side, true)])
    {
        let mut pair = Pair::new(false, side);
        pair.enter();
        let mac = &mut pair.b;
        let Role::Guest(mut guest) = mac.role else {
            panic!("expected guest")
        };
        let edge = mac.edge().at(mac.d.s, 300, 0);
        // A returning title drag also places the pointer at the seam.
        // Its final asynchronous cursor update can lag behind the release.
        guest.buttons = u8::from(held);
        mac.exit(guest, edge, held);
        let inside = mac.edge().at(mac.d.s, 300, 38);
        mac.d.hardware = inside;
        mac.local();
        mac.d.hardware = edge;
        mac.local();
        assert!(
            matches!(mac.role, Role::Local),
            "spurious trip for {side:?}, held={held}"
        );
        // No blanket cooldown. A fresh physical trip can follow immediately.
        mac.d.hardware = inside;
        mac.local();
        mac.d.hardware = edge;
        mac.local();
        assert!(matches!(mac.role, Role::Drive(_)));
    }
}

#[test]
fn layout_sync_reconfigures_both_without_enabling_a_control_switch() {
    let mut p = Pair::new(false, Edge::Right);
    p.enter();
    p.b.command(Command::Layout(Layout {
        options: Default::default(),
        mac: Edge::Bottom,
        revision: 42,
    }));
    p.until(|p| p.a.edge() == Edge::Bottom && p.b.edge() == Edge::Top);
    p.settled();
    // Both can be local before the new display arrangement is acknowledged.
    // Sample the starting point only once edge detection is active again.
    p.until(|p| p.a.ready() && p.b.ready());
    p.a.d.hardware = p.at(300);
    p.a.step();
    p.enter();
    p.back();
    p.b.receive(Msg::Layout(Layout {
        options: Default::default(),
        mac: Edge::Right,
        revision: 41,
    }));
    assert_eq!(p.b.edge(), Edge::Top);
}

#[test]
fn a_stationary_os_offset_is_not_physical_takeover() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.enter();
        let Role::Guest(mut g) = p.b.role else {
            panic!()
        };
        g.synced = false;
        let offset = Point::new(g.point.x + 7, g.point.y + 4);
        p.b.d.hardware = offset;
        for ms in [4, 18, 36, 65, 120, 750] {
            g.last_motion = Instant::now() - Duration::from_millis(ms);
            p.b.receiving(g);
            let Role::Guest(new) = p.b.role else {
                panic!("bounced at {ms}")
            };
            g = new;
        }
        p.b.d.hardware.x += 21;
        p.settled();
    }
}

#[test]
fn a_local_click_on_the_extension_is_not_a_second_crossing() {
    let mut p = Pair::new(false, Edge::Left);
    let slot = display_for(&p);
    p.a.slot = Some(slot);
    p.a.d.hardware = Point::new(slot.x + 800, slot.y + 530);
    p.a.d.borrowed = true;
    for b in [0, 1, 1, 0] {
        p.a.d.buttons = b;
        p.a.step();
        assert!(!p.a.d.captured && p.a.hand.is_none());
    }
    p.a.d.hardware = p.at(95);
    p.a.d.borrowed = false;
    p.a.step();
    p.enter();
    p.back();
}

#[test]
fn virtual_display_crossings_preserve_overshoot_in_all_directions() {
    for mac in [false, true] {
        for e in Edge::ALL {
            let mut p = Pair::new(mac, e);
            let slot = display_for(&p);
            p.a.slot = Some(slot);
            let raw = e.at(p.a.d.s, 368, -95);
            let depth = e.opposite().depth(slot.map(raw, p.b.d.s.bounds()), p.b.d.s);
            let expected = e.project(e.at(p.a.d.s, 368, 0), p.a.d.s, p.b.d.s, depth);
            p.a.d.hardware = raw;
            p.until(|p| matches!(p.b.role, Role::Guest(_)));
            assert_eq!(p.b.d.hardware, expected);
            assert!(e.opposite().depth(expected, p.b.d.s) > 10);
            p.back();
        }
    }
}

#[test]
fn work_area_changes_do_not_end_a_transfer() {
    let mut p = Pair::new(true, Edge::Right);
    p.transfer();
    p.a.d.s.work = p.a.d.s.bounds();
    p.b.d.s.work.h -= 16;
    p.a.checked = Instant::now() - Duration::from_secs(1);
    p.b.checked = Instant::now() - Duration::from_secs(1);
    p.until(|p| p.a.peer.unwrap().screen == p.b.d.s && p.b.peer.unwrap().screen == p.a.d.s);
    assert!(p.a.out.is_some() && p.b.view.as_ref().unwrap().interactive());
    assert!(!p.a.d.slot_closed && !p.b.d.slot_closed);
    p.back();
}

#[test]
fn same_side_layout_revision_and_access_recovery_complete_the_handshake() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.command(Command::Layout(Layout {
        options: Default::default(),
        mac: p.a.layout.mac,
        revision: 108,
    }));
    p.until(|p| p.a.ready() && p.b.ready() && p.b.layout.revision == 108);
    p.a.d.access = false;
    p.a.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| !p.a.ready() && !p.b.ready());
    p.a.d.access = true;
    p.a.checked = Instant::now() - Duration::from_secs(2);
    p.until(|p| p.a.ready() && p.b.ready());
    p.enter();
    p.back();
}
