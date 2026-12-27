//! Two identical windows from one process share a connection in each direction.
use super::*;

fn two(mac: bool) -> (Pair, u64, u64) {
    let mut p = Pair::new(mac, Edge::Right);
    p.transfer();
    let first = p.a.out.as_ref().unwrap().id;
    p.back();
    p.a.d.previous = p.a.d.foreground.take();
    p.transfer();
    let second = p.a.out.as_ref().unwrap().id;
    p.back();
    assert_ne!(first, second);
    assert_eq!(p.a.window_list().len(), 2);
    assert_eq!(p.b.window_list().len(), 2);
    assert!(p.b.other_views[0].interactive());
    (p, first, second)
}

#[test]
fn an_early_frame_survives_a_sibling_visit_before_the_first_placement() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        let first = p.a.id();
        let second = p.a.id();
        let offer = |id| Msg::Offer {
            id,
            title: "fixture".into(),
            source: EDITOR,
        };
        assert!(p.b.receive(offer(first)));
        frame(first, &p.a.link.video);
        p.until(|p| p.b.d.frames == 1);
        assert!(p.b.d.visible.is_none());
        assert!(p.b.receive(offer(second)));
        assert_eq!(p.b.d.frames, 0);
        assert!(p.b.receive(Msg::Place(first, EDITOR, Aspect::Slice)));
        assert_eq!(p.b.d.selected, second);
        assert!(p.b.d.visible.is_none());
        assert_eq!(p.b.d.frames, 0);
        assert!(p.b.select_portal(first));
        assert_eq!(p.b.d.frames, 1);
        assert_eq!(p.b.d.visible, Some((EDITOR, ViewState::Transit)));
        p.b.reset();
        assert!(p.b.d.surfaces.is_empty());
    }
}

#[test]
fn changing_limits_preserves_windows_and_id_routed_input() {
    for mac in [false, true] {
        let (mut p, first, second) = two(mac);
        let mut layout = p.a.layout;
        layout.options.limit = 1;
        layout.options.fps = 30;
        layout.revision += 1;
        p.b.command(Command::Layout(layout));
        p.until(|p| p.a.layout == layout);
        assert!(!p.a.can_export());
        assert_eq!(p.a.window_list().len(), 2);
        for (id, expected) in [(first, WINDOW), (second, SECOND), (first, WINDOW)] {
            let mut activate = event(true, native::ACTIVATE, 0, 0, ZERO, "");
            activate.transfer = Some(id);
            p.b.event(activate);
            assert_eq!(p.b.view.as_ref().unwrap().id, id);
            let mut input = event(true, native::TEXT, 0, 0, ZERO, "abc");
            input.transfer = Some(id);
            let count = p.a.d.targets.len();
            p.b.event(input);
            p.until(|p| p.a.d.targets.len() > count);
            assert_eq!(p.a.d.target_windows.last(), Some(&expected));
        }
        p.a.command(Command::Window(second, WindowAction::Recall));
        p.until(|p| p.b.window_list().len() == 1);
        assert!(!p.a.can_export());
        assert_eq!(p.b.window_list()[0].id, first);
        assert_eq!(p.b.d.selected, first);
        let mut stale = event(true, native::BUTTON, 0, 1, ZERO, "");
        stale.transfer = Some(second);
        p.b.event(stale);
        assert!(p.b.gesture.is_none());
        p.b.command(Command::Window(first, WindowAction::Return));
        p.until(|p| p.a.window_list().is_empty());
        assert!(p.a.can_export());
        assert!(p.a.d.previous.unwrap().x < p.a.d.s.w);
        assert!(p.a.d.foreground.unwrap().x < p.a.d.s.w);
    }
}

#[test]
fn minimizing_and_restoring_one_window_preserves_the_other() {
    for mac in [false, true] {
        let (mut p, first, second) = two(mac);
        let original = p.b.other_views[0].rect;
        let mut minimize = event(true, native::MINIMIZED, 1, 0, ZERO, "");
        minimize.transfer = Some(second);
        p.b.event(minimize);
        p.until(|p| {
            p.a.d.source_mini
                && p.a
                    .window_list()
                    .iter()
                    .any(|w| w.id == second && w.minimized)
        });
        p.b.command(Command::Window(first, WindowAction::Reveal));
        p.b.command(Command::Window(second, WindowAction::Reveal));
        p.until(|p| {
            p.a.d.reopenings == 1
                && p.b
                    .view
                    .as_ref()
                    .is_some_and(|v| v.id == second && v.interactive())
        });
        let sibling = &p.b.other_views[0];
        assert_eq!(sibling.id, first);
        assert_eq!(sibling.rect, original);
        assert!(sibling.interactive());
    }
}

fn clicks(p: &Pair) -> Vec<(Source, bool)> {
    p.a.d
        .target_windows
        .iter()
        .zip(&p.a.d.targets)
        .filter_map(|(&src, (_, _, input))| match input {
            Some(Input::Button(0, down)) => Some((src, *down)),
            _ => None,
        })
        .collect()
}

#[test]
fn both_mice_can_alternate_between_live_windows_without_losing_the_first_click() {
    let (mut p, first, second) = two(false);
    // Split the imported surfaces. Their native backing rectangles overlap.
    let pos = [(first, WINDOW, 80), (second, SECOND, 800)];
    for (id, _, x) in pos {
        p.b.visit(id, |side| {
            let view = side.view.as_mut().unwrap();
            view.rect = view.rect.at(x, 160);
            side.d.show(view.rect, ViewState::Window, "");
        });
    }
    let mut expected = vec![];
    for crossed in [false, true, false] {
        if crossed {
            p.a.d.controller = true;
            p.enter();
        }
        for index in [0, 1, 0, 1, 0] {
            let (id, source, x) = pos[index];
            let at = Point::new(x + 180, 310);
            if crossed {
                p.steer(at);
                p.hold(true);
                p.hold(false);
            } else {
                p.b.d.hardware = at;
                for down in [1, 0] {
                    let mut button = event(true, native::BUTTON, 0, down, at, "");
                    button.transfer = Some(id);
                    p.b.event(button);
                }
            }
            expected.extend([(source, true), (source, false)]);
            p.until(|p| clicks(p).len() >= expected.len());
            assert_eq!(clicks(&p), expected);
            assert_eq!(p.b.view.as_ref().unwrap().id, id);
            assert_eq!(p.a.window_list().len(), 2);
        }
        if crossed {
            p.back();
        }
    }
}

#[test]
fn a_rejected_down_does_not_create_a_stray_release_or_block_the_next_window() {
    let (mut p, first, second) = two(false);
    p.a.d.refuse_down = Some(WINDOW);
    let point = |id, down| Msg::Point(id, 20000, 30000, Some(Input::Button(0, down)));
    assert!(p.a.receive(point(first, true)));
    assert!(p.a.receive(point(second, true)));
    assert!(p.a.receive(point(first, false)));
    assert!(p.a.receive(point(second, false)));
    assert_eq!(clicks(&p), [(SECOND, true), (SECOND, false)]);
    p.a.d.refuse_down = None;
    assert!(p.a.receive(point(first, true)));
    assert!(p.a.receive(point(first, false)));
    assert_eq!(&clicks(&p)[2..], [(WINDOW, true), (WINDOW, false)]);
}

#[test]
fn a_reusable_hidden_frame_after_close_neither_reopens_nor_consumes_a_slot() {
    let (mut p, first, second) = two(false);
    p.a.d.hidden_close = Some(SECOND);
    let mut close = event(true, native::DISMISS, 1, 0, ZERO, "");
    close.transfer = Some(second);
    p.b.event(close);
    p.until(|p| p.b.window_list().len() == 1);
    assert_eq!(p.a.d.close_attempts, 1);
    assert_eq!(p.a.d.reopenings, 0);
    assert_eq!(p.b.view.as_ref().unwrap().id, first);
    assert!(p.b.view.as_ref().unwrap().interactive());
    assert!(!p.a.has_source(second));
    assert!(p.a.has_source(first));
    assert!(p.a.can_export());
    assert!(p.a.receive(Msg::RestoreSource(second)));
    assert_eq!(p.a.d.reopenings, 0);
}

#[test]
fn disconnect_recovers_every_window() {
    for mac in [false, true] {
        let (mut p, _, _) = two(mac);
        p.a.reset();
        assert!(p.a.window_list().is_empty());
        assert_eq!(
            p.a.d
                .moves
                .iter()
                .filter(|(_, m)| *m == Placement::Restore)
                .count(),
            2
        );
        p.b.reset();
        assert!(p.b.window_list().is_empty());
        assert!(p.b.d.surfaces.is_empty());
        assert!(p.b.d.visible.is_none());
    }
}

#[test]
fn input_only_returns_a_blocked_drag_and_allows_pointer_crossing() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        let mut layout = p.a.layout;
        layout.options.enabled = false;
        layout.revision += 1;
        p.a.command(Command::Layout(layout));
        p.until(|p| p.b.layout == layout);
        let start = p.at(420);
        let r = EDITOR.at(start.x - 200, start.y - 20);
        p.a.d.foreground = Some(r);
        p.a.d.hardware = start;
        p.a.d.buttons = 1;
        p.a.d.motion = Some(Grab::new(r, start));
        assert!(p.a.step());
        p.a.d.move_window(p.at(0));
        p.until(|p| p.a.d.motion.is_none());
        assert!(p.a.window_list().is_empty());
        assert_eq!(p.a.d.foreground, Some(r));
        p.a.d.buttons = 0;
        p.a.d.hardware = start;
        assert!(p.a.step());
        p.enter();
        p.back();
    }
}
