use super::*;

#[test]
fn close_button_requests_a_native_close_and_allows_a_veto() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        let v = p.b.view.as_ref().unwrap();
        let id = v.id;
        let r = v.rect;
        let click = Point::new(
            if mac {
                r.x + p.b.d.s.px(15)
            } else {
                r.right() - p.b.d.s.px(20)
            },
            r.y + p.b.d.s.px(16),
        );
        p.a.receive(Msg::CloseSource(id + 2));
        assert_eq!(p.a.d.close_attempts, 0);
        for down in [1, 0] {
            p.b.event(event(true, native::BUTTON, 0, down, click, ""));
        }
        p.until(|p| p.a.out.is_none() && p.b.view.is_none());
        assert_eq!(p.a.d.close_attempts, 1);
        assert!(p.a.d.foreground.is_none() && p.a.ready() && p.b.ready());
        assert!(!p.a.d.moves.iter().any(|(_, m)| *m == Placement::Restore));
        let mut p = Pair::new(mac, Edge::Left);
        p.transfer();
        p.back();
        p.a.d.veto = true;
        for _ in 0..2 {
            p.b.event(event(true, native::DISMISS, 1, 0, ZERO, ""));
        }
        p.until(|p| p.a.d.close_attempts > 0);
        assert!(p.a.out.is_some() && p.b.view.as_ref().unwrap().interactive());
        p.b.single_command(WindowAction::Return);
        p.until(|p| p.a.out.is_none());
        assert_eq!(p.a.d.close_attempts, 1);
        assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
    }
}

#[test]
fn first_taskbar_restore_keeps_the_view_position_size_and_zoom() {
    for mac in [false, true] {
        for zoom in [false, true] {
            let mut p = Pair::new(mac, Edge::Left);
            p.transfer();
            p.back();
            let orig = p.b.d.visible.unwrap().0;
            if zoom {
                p.b.single_command(WindowAction::Zoom);
            }
            let at = p.b.d.visible.unwrap().0;
            let id = p.b.view.as_ref().unwrap().id;
            p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
            p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
            p.until(|p| p.a.out.as_ref().is_some_and(|o| !o.parked) && p.a.d.source_mini);
            assert_eq!(p.a.d.minimizations, 1);
            // A taskbar restore may initially report primary-screen bounds.
            if !mac {
                p.a.d.foreground = Some(EDITOR);
            }
            p.a.d.source_mini = false;
            p.until(|p| {
                !p.b.single().minimized
                    && p.b
                        .view
                        .as_ref()
                        .is_some_and(|v| v.id == id && v.interactive())
            });
            assert_eq!(p.b.d.visible.unwrap().0, at);
            assert_eq!(p.b.single().zoomed, zoom);
            if zoom {
                p.b.single_command(WindowAction::Zoom);
                assert_eq!(p.b.d.visible.unwrap().0, orig);
            }
        }
    }
}

#[test]
fn a_click_after_reveal_waits_for_its_own_source_and_expires_on_blur() {
    for blur in [false, true] {
        let mut p = Pair::new(false, Edge::Left);
        p.transfer();
        p.back();
        p.a.d.defer_minimize = true;
        p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
        p.b.single_command(WindowAction::Reveal);
        p.until(|p| p.a.d.minimizations == 1);
        let r = p.b.view.as_ref().unwrap().rect;
        let pt = Point::new(r.x + 102, r.y + 138);
        p.b.d.hardware = pt;
        let start = p.a.d.targets.len();
        for down in [1, 0] {
            p.b.event(event(true, native::BUTTON, 0, down, pt, ""));
        }
        if blur {
            p.b.event(event(true, native::BLUR, 0, 0, ZERO, ""));
        }
        // Drain the stream with native minimization deliberately incomplete.
        let wait = Instant::now();
        p.until(|_| wait.elapsed() >= Duration::from_millis(45));
        assert_eq!(
            p.a.d.targets.len(),
            start,
            "early input reached the minimizing window"
        );
        p.a.d.source_mini = true;
        p.until(|p| p.a.d.reopenings == 1 && p.a.out.as_ref().unwrap().parked);
        if blur {
            let wait = Instant::now();
            p.until(|_| wait.elapsed() >= Duration::from_millis(95));
            assert_eq!(p.a.d.targets.len(), start);
        } else {
            p.until(|p| p.a.d.targets.len() >= start + 2);
            assert_eq!(p.a.d.targets[start].2, Some(Input::Button(0, true)));
            assert_eq!(p.a.d.targets[start + 1].2, Some(Input::Button(0, false)));
        }
        assert_eq!(p.a.out.as_ref().unwrap().held, 0);
    }
}

#[test]
fn reveal_while_the_os_is_still_minimizing_is_not_lost() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    p.back();
    p.a.d.defer_minimize = true;
    p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
    p.b.single_command(WindowAction::Zoom);
    p.until(|p| p.a.d.minimizations == 1);
    p.a.d.source_mini = true;
    p.until(|p| p.a.d.reopenings == 1 && p.a.out.as_ref().unwrap().parked);
    assert!(p.b.single().zoomed && !p.b.single().minimized);
    assert_eq!(p.b.d.visible.unwrap().0, p.b.d.s.work);
}

#[test]
fn closing_a_window_ends_only_that_transfer_without_reopening_its_app() {
    for mac in [true, false] {
        for asleep in [true, false] {
            let mut p = Pair::new(mac, Edge::Right);
            p.transfer();
            p.back();
            let id = p.b.view.as_ref().unwrap().id;
            if asleep {
                p.a.d.source_mini = true;
                p.until(|p| p.b.single().minimized);
            } else {
                // Closing from the initial button press must not send a
                // release to a stale or re-used native handle.
                p.a.out.as_mut().unwrap().held = 1;
            }
            p.a.d.foreground = None;
            p.a.d.live.store(false, Ordering::Release);
            p.until(|p| p.a.out.is_none() && p.b.view.is_none());
            assert!(p.a.ready() && p.b.ready());
            assert!(p.a.d.foreground.is_none() && p.b.d.visible.is_none());
            assert!(!p.a.d.moves.iter().any(|(_, m)| *m == Placement::Restore));
            assert!(!p.a.d.slot_closed && !p.b.d.slot_closed);
            p.a.receive(Msg::RestoreSource(id));
            assert_eq!(p.a.d.reopenings, 0);
        }
    }
}

#[test]
fn actual_minimize_can_restore_or_maximize_without_recalling() {
    for mac in [true, false] {
        for maximize in [false, true] {
            let mut p = Pair::new(mac, Edge::Right);
            p.transfer();
            p.back();
            let id = p.b.view.as_ref().unwrap().id;
            let r = p.b.d.visible.unwrap().0;
            p.a.d.source_mini = true;
            // A native capture backend can stop before its next size query.
            p.a.d.live.store(false, Ordering::Release);
            p.until(|p| p.b.single().minimized);
            assert!(p.a.out.is_some() && p.b.d.visible.is_none());
            assert!(p.a.d.moves.iter().all(|(_, m)| *m != Placement::Restore));
            p.b.single_command(if maximize {
                WindowAction::Zoom
            } else {
                WindowAction::Reveal
            });
            let expect = if maximize { p.b.d.s.work } else { r };
            p.until(|p| {
                p.a.d.reopenings == 1
                    && p.a.out.as_ref().is_some_and(|o| o.parked)
                    && p.b
                        .view
                        .as_ref()
                        .is_some_and(|v| v.interactive() && v.id == id)
                    && p.b.d.visible == Some((expect, ViewState::Drop))
            });
            if maximize {
                p.until(|p| p.a.d.moves.iter().any(|(_, m)| *m == Placement::Resize));
                assert!(p.b.single().zoomed);
                p.b.single_command(WindowAction::Zoom);
                assert_eq!(p.b.d.visible.unwrap().0, r);
            }
            let q = Point::new(r.x + 100, r.y + 95);
            for b in [1, 0] {
                p.b.event(event(true, native::BUTTON, 0, b, q, ""));
            }
            p.until(|p| p.a.d.targets.len() == 2);
            assert!(!p.a.d.source_mini);
            p.b.single_command(WindowAction::Return);
            p.until(|p| p.a.out.is_none());
            assert_eq!(p.a.d.moves.last().unwrap().1, Placement::Restore);
        }
    }
}

#[test]
fn a_failed_restore_is_retryable_and_never_brings_up_an_unrelated_window() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    p.back();
    p.a.d.source_mini = true;
    p.a.d.refuse_reopen = true;
    p.until(|p| p.b.single().minimized);
    let id = p.b.view.as_ref().unwrap().id;
    p.a.receive(Msg::RestoreSource(id + 2));
    assert_eq!(p.a.d.reopenings, 0);
    p.b.single_command(WindowAction::Reveal);
    p.until(|p| p.a.d.reopenings == 1 && p.b.single().minimized);
    assert_eq!(p.b.view.as_ref().unwrap().id, id);
    p.a.d.refuse_reopen = false;
    p.b.event(event(true, native::ZOOM, 1, 0, ZERO, ""));
    p.until(|p| p.a.d.reopenings == 2 && p.b.single().zoomed && p.a.out.as_ref().unwrap().parked);
    p.b.event(event(true, native::MINIMIZED, 1, 0, ZERO, ""));
    p.b.single_command(WindowAction::Zoom);
    assert_eq!(p.b.d.visible.unwrap().0, p.b.d.s.work);
    p.b.event(event(true, native::ZOOM, 2, 0, ZERO, ""));
    assert!(!p.b.single().zoomed);
    // Finish the quick viewer minimize and wake before independently
    // minimizing the original via its taskbar.
    p.until(|p| p.a.d.reopenings == 3 && p.a.out.as_ref().unwrap().parked);
    p.a.d.source_mini = true;
    p.until(|p| p.b.single().minimized);
    p.a.reset();
    assert!(!p.a.d.source_mini && p.a.out.is_none());
}

#[test]
fn a_drag_resizes_the_native_app_while_held_and_uses_its_actual_dpi() {
    for mac in [false, true] {
        let mut p = Pair::new(mac, Edge::Right);
        p.transfer();
        p.back();
        p.a.d.source_dpi = Some(1000);
        let r = p.b.d.visible.unwrap().0;
        let start = Point::new(r.right() - 2, r.bottom() - 2);
        p.b.d.hardware = start;
        p.b.d.buttons = 1;
        p.b.event(event(true, native::BUTTON, 0, 1, start, ""));
        p.b.step();
        let dragged = Point::new(start.x + 52, start.y + 44);
        p.b.d.hardware = dragged;
        p.until(|p| p.a.d.moves.iter().any(|(_, m)| *m == Placement::Resize));
        let physical = |n: i32| (n * 1000 + p.b.d.s.scale / 2) / p.b.d.s.scale;
        let expected = Point::new(physical(r.w + 52), physical(r.h + 44));
        assert_eq!(p.b.d.buttons, 1);
        let after = p.a.d.foreground.unwrap();
        assert_eq!(Point::new(after.w, after.h), expected);
        // The final position can first arrive in the button-up event.
        let end = Point::new(dragged.x + 33, dragged.y + 23);
        let final_size = Point::new(physical(r.w + 85), physical(r.h + 67));
        p.b.d.buttons = 0;
        p.b.d.hardware = end;
        p.b.event(event(true, native::BUTTON, 0, 0, end, ""));
        p.until(|p| {
            p.a.d
                .foreground
                .is_some_and(|a| Point::new(a.w, a.h) == final_size)
        });
        let measured = p.b.d.visible.unwrap().0;
        assert_eq!(measured.w, r.w + 85);
        assert_eq!(measured.h, r.h + 67);
        p.b.single_command(WindowAction::Return);
        p.until(|p| p.a.out.is_none());
        let returned = p.a.d.foreground.unwrap();
        assert_eq!(returned.w, p.a.d.s.px(final_size.x));
        assert_eq!(returned.h, p.a.d.s.px(final_size.y));
    }
}

#[test]
fn the_original_minimum_size_pins_the_opposite_corner_on_release() {
    let mut p = Pair::new(false, Edge::Left);
    p.transfer();
    p.back();
    let r = p.b.d.visible.unwrap().0;
    let min = Point::new(525, 320);
    p.a.d.minimum = Some(min);
    let start = Point::new(r.x + 2, r.y + 2);
    p.b.d.hardware = start;
    p.b.d.buttons = 1;
    p.b.event(event(true, native::BUTTON, 0, 1, start, ""));
    p.b.step();
    let end = Point::new(start.x + 170, start.y + 118);
    p.b.d.hardware = end;
    p.b.d.buttons = 0;
    p.b.event(event(true, native::BUTTON, 0, 0, end, ""));
    p.until(|p| p.b.d.visible.is_some_and(|(v, _)| v.w == 420 && v.h == 256));
    let aligned = p.b.d.visible.unwrap().0;
    assert_eq!((aligned.right(), aligned.bottom()), (r.right(), r.bottom()));
    assert_eq!(
        (p.a.d.foreground.unwrap().w, p.a.d.foreground.unwrap().h),
        (525, 320)
    );
}
