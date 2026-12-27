use super::*;

#[test]
fn prepare_only_a_verified_mac_title_drag_and_send_nothing_until_spill() {
    for crossing in [true, false] {
        let mut p = Pair::new(true, Edge::Right);
        let begin = Point::new(450, 236);
        p.a.d.hardware = begin;
        p.a.d.buttons = 1;
        p.a.d.motion = Some(Grab::new(EDITOR, begin));
        assert!(p.a.step());
        p.a.d.move_window(Point::new(810, 236));
        p.until(|p| p.a.d.primed);
        for _ in 0..3 {
            assert!(p.a.step() && p.b.step());
        }
        assert_eq!(p.a.d.preparations, 1);
        assert!(p.a.out.is_none() && p.b.view.is_none() && p.b.d.frames == 0);
        if crossing {
            p.a.d.move_window(Point::new(1090, 236));
            p.until(|p| p.b.d.frames > 0);
            assert_eq!(p.a.d.reused, 1);
            assert!(!p.a.d.primed);
        } else {
            p.a.d.buttons = 0;
            p.until(|p| !p.a.d.primed);
            assert_eq!(p.a.d.reused, 0);
            assert!(p.a.out.is_none() && p.b.view.is_none());
        }
    }
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.hardware = Point::new(450, 236);
    p.a.d.buttons = 1;
    assert!(p.a.step());
    // A selection or tab drag didn't move the original window.
    p.a.d.hardware = Point::new(900, 236);
    assert!(p.a.step());
    assert_eq!(p.a.d.preparations, 0);
}

fn run_batch(b: &mut Client, messages: impl IntoIterator<Item = Msg>) -> bool {
    let mut pending = None;
    for msg in messages {
        if !b.batch(&mut pending, msg) {
            return false;
        }
    }
    pending.is_none_or(|last| b.receive(last))
}

#[test]
fn windows_wheel_on_mac_preserves_amount_target_changes_and_reversals() {
    let mut p = Pair::new(false, Edge::Left);
    p.enter();
    let Role::Guest(g) = p.b.role else {
        unreachable!()
    };
    let wheel = |y| Msg::Action(g.seq, Input::Scroll(y, 0));
    p.b.d.actions.clear();
    let here = Point::new(220, 154);
    assert!(run_batch(
        &mut p.b,
        (0..10).map(|_| wheel(12)).chain([
            wheel(-40),
            wheel(-80),
            Msg::Move(g.seq, here),
            wheel(-30),
            wheel(-3840),
            Msg::Action(g.seq, Input::Scroll(0, -90))
        ])
    ));
    assert_eq!(
        p.b.d.actions,
        vec![
            (g.point, 0, Some(Input::Scroll(120, 0))),
            (g.point, 0, Some(Input::Scroll(-120, 0))),
            (here, 0, None),
            (here, 0, Some(Input::Scroll(-30, 0))),
            (here, 0, Some(Input::Scroll(-3840, 0))),
            (here, 0, Some(Input::Scroll(0, -90)))
        ]
    );
    assert!(!run_batch(&mut p.b, [wheel(i32::MAX), wheel(120)]));
    let mut p = Pair::new(true, Edge::Right);
    p.transfer();
    p.back();
    let id = p.b.view.as_ref().unwrap().id;
    let moved = |x| Msg::Point(id, x, 24000, Some(Input::Scroll(12, 0)));
    assert!(run_batch(
        &mut p.a,
        (0..10).map(|_| moved(15000)).chain([moved(35000)])
    ));
    assert_eq!(p.a.d.targets.len(), 2);
    assert_ne!(p.a.d.targets[0].0, p.a.d.targets[1].0);
    assert_eq!(p.a.d.targets[0].2, Some(Input::Scroll(120, 0)));
    assert_eq!(p.a.d.targets[1].2, Some(Input::Scroll(12, 0)));
}

#[test]
fn queued_idle_motion_keeps_the_latest_position_and_all_button_and_stroke_events() {
    let mut p = Pair::new(true, Edge::Right);
    p.enter();
    let Role::Guest(g) = p.b.role else {
        unreachable!()
    };
    let at = |n| Point::new(60 + n, 720);
    let m = |n| Msg::Move(g.seq, at(n));
    let button = |down| Msg::Action(g.seq, Input::Button(0, down));
    p.b.d.actions.clear();
    assert!(run_batch(
        &mut p.b,
        (0..128).map(m).chain([
            button(true),
            m(128),
            m(129),
            m(130),
            button(false),
            m(131),
            m(132)
        ])
    ));
    assert_eq!(
        p.b.d.actions,
        vec![
            (at(127), 0, None),
            (at(127), 1, Some(Input::Button(0, true))),
            (at(128), 1, None),
            (at(129), 1, None),
            (at(130), 1, None),
            (at(130), 0, Some(Input::Button(0, false))),
            (at(132), 0, None),
        ]
    );
    assert!(!run_batch(&mut p.b, [m(30), m(-10000), m(31)]));
}

#[test]
fn queued_drag_positions_collapse_before_release_without_an_old_slice_after_drop() {
    let mut p = Pair::new(true, Edge::Right);
    p.start_drag();
    let Role::Guest(g) = p.b.role else {
        unreachable!()
    };
    let id = p.b.view.as_ref().unwrap().id;
    p.b.d.actions.clear();
    let at = |n| Point::new(100 + n, 550);
    assert!(run_batch(
        &mut p.b,
        (0..160)
            .map(|n| Msg::Move(g.seq, at(n)))
            .chain([Msg::Action(g.seq, Input::Button(0, false))])
    ));
    assert_eq!(p.b.d.actions, vec![(at(159), 0, None)]);
    assert!(p.b.hand.is_none());
    assert!(p.b.d.visible.unwrap().0.contains(at(159)));
    p.a.d.buttons = 0;
    p.until(|p| p.a.out.as_ref().unwrap().parked);
    let r = EDITOR.at(1240, 200);
    assert!(run_batch(
        &mut p.a,
        [
            Msg::Place(id, r, Aspect::Slice),
            Msg::Place(id, r, Aspect::Drop)
        ]
    ));
    let before = p.a.d.moves.len();
    p.a.update_windows();
    assert!(
        !p.a.d.moves[before..]
            .iter()
            .any(|(_, mode)| *mode == Placement::Follow)
    );
    assert!(p.a.out.as_ref().unwrap().parked);
}

#[test]
fn stale_source_dimensions_do_not_drop_a_valid_returning_window() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        let id = p.a.out.as_ref().unwrap().id;
        let old = Rect::new(50, 80, 920, 560);
        let here = Grab::new(old, Point::new(510, 110));
        let there = here.on(p.a.d.s, p.b.d.s);
        let mut carry = Carry { id, here, there };
        carry.id += 2;
        assert!(!p.a.attach(carry));
        carry.id = id;
        assert!(p.a.attach(carry));
        let c = p.a.hand.unwrap().c;
        assert_eq!(c.here.original.w, EDITOR.w);
        assert_eq!(c.here.original.h, EDITOR.h);
        assert!(c.here.offset.distance(Point::new(305, 19)) <= 1);
    }
}

#[test]
fn dragging_a_maximized_view_restores_the_original_layout_on_drop() {
    for mac in [true, false] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        let initial = p.b.d.visible.unwrap().0;
        p.b.single_command(WindowAction::Zoom);
        p.until(|p| {
            p.a.d.foreground.unwrap().w > EDITOR.w + 300
                && p.b.view.as_ref().unwrap().original.w > EDITOR.w + 300
        });
        let work = p.b.d.s.work;
        let start = Point::new(work.x + work.w / 2, work.y + p.b.d.s.px(16));
        let finish = Point::new(start.x + 38, start.y + 115);
        p.b.view_press(start, 0, false, false);
        p.b.drag(finish);
        p.b.view_release(finish, 0);
        assert!(!p.b.single().zoomed);
        let visible = p.b.d.visible.unwrap().0;
        assert_eq!((visible.w, visible.h), (initial.w, initial.h));
        p.until(|p| {
            let r = p.a.d.foreground.unwrap();
            (r.w - EDITOR.w).abs() <= 1 && (r.h - EDITOR.h).abs() <= 1
        });
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Resize);
    }
}

#[test]
fn the_last_trackpad_delta_lands_before_a_button_up_in_the_same_poll() {
    let mut p = Pair::new(true, Edge::Right);
    p.a.d.continuous = true;
    p.start_drag();
    let Role::Drive(mut a) = p.a.role else {
        panic!()
    };
    let grab = p.b.hand.unwrap().c.here;
    let delta = Point::new(88, 74);
    assert!(matches!(a.path.advance(delta), Step::Remote(_)));
    let expected = grab.under(a.path.point()).fit(p.b.d.s.work);
    p.a.d.relative = delta;
    p.a.d.buttons = 0;
    p.a.event(event(false, native::BUTTON, 0, 0, ZERO, ""));
    p.until(|p| p.b.hand.is_none() && p.b.view.as_ref().unwrap().interactive());
    assert_eq!(p.b.d.visible.unwrap().0, expected);
    assert_eq!(p.a.d.relative, ZERO);
}
