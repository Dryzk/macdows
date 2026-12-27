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
