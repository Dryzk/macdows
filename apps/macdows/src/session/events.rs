//! Translate input from the native controller and viewer windows.

use super::*;

impl<D: Desktop> Session<D> {
    pub(crate) fn event(&mut self, e: NativeEvent) {
        #[cfg(target_os = "macos")]
        if e.kind == native::RETURN_RESULT {
            route_event(match e.a {
                1 => "return-position-sent",
                2 => "return-window-unmatched",
                3 => "return-window-excluded",
                _ => "return-position-refused",
            });
            return;
        }
        #[cfg(windows)]
        if e.kind == native::DEFERRED_RESULT {
            route_event(if e.a == 1 {
                "deferred-finished"
            } else {
                "deferred-interrupted"
            });
            return;
        }
        if e.kind == native::WATCHDOG || e.at.elapsed() > Duration::from_secs(1) {
            route_event(if e.kind != native::WATCHDOG {
                "event-backlog"
            } else {
                match e.a {
                    1 => "stream-timeout",
                    2 => "stream-disabled",
                    3 => "stream-heartbeat",
                    4 => "stream-ended",
                    5 => "panel-heartbeat",
                    6 => "fallback-start-failed",
                    7 => "fallback-position-failed",
                    _ => "watchdog",
                }
            });
            self.stop_motion(true);
            return;
        }
        if e.view {
            self.native_view_event(e);
            return;
        }
        if let Role::Drive(mut a) = self.role {
            if e.at < a.started {
                return;
            }
            // A trackpad's final movement and button-up can both arrive
            // between two worker polls. Commit the position before release.
            if matches!(e.kind, native::BUTTON | native::SCROLL)
                && a.direct.is_none()
                && self.d.continuous_pointer()
            {
                let (delta, buttons) = self.d.delta();
                if !self.advance_driver(&mut a, delta, buttons) {
                    return;
                }
                self.role = Role::Drive(a);
            }
            match e.kind {
                native::BUTTON if (0..=2).contains(&e.a) => {
                    if a.direct.is_some() {
                        return;
                    }
                    // Trackpad taps can begin and end in one poll period.
                    // The native event pair preserves them. The sampled
                    // button mask remains a fallback for an ongoing drag.
                    let bit = 1u8 << e.a;
                    let down = e.b != 0;
                    if (a.buttons & bit != 0) != down {
                        a.buttons ^= bit;
                        if e.a == 0 && !down && a.accepted {
                            a.carried = None;
                        }
                        self.send(Msg::Action(a.seq, Input::Button(e.a as u8, down)));
                    }
                    a.last_button_event = Some(Instant::now());
                    self.role = Role::Drive(a);
                }
                native::PAUSE_KEYS => {
                    for key in a.keys.release() {
                        self.send(Msg::Action(a.seq, Input::Physical(key, false)));
                    }
                    self.role = Role::Drive(a);
                }
                native::DISMISS | native::BLUR => {
                    route_event(match (e.kind, e.a) {
                        (native::BLUR, 1) => "direct-focus-left",
                        (native::BLUR, 2) => "control-focus-left",
                        (native::BLUR, 3) => "control-focus-lost",
                        _ => "control-dismissed",
                    });
                    self.stop_motion(true);
                }
                _ => {
                    if let Some(i) = translate(e) {
                        if matches!(i, Input::Scroll(..)) {
                            route_burst("scroll-from-control");
                        }
                        if let Input::Physical(scan, down) = i {
                            if !a.keys.update(scan, down) {
                                return;
                            }
                            self.role = Role::Drive(a);
                        }
                        self.send(Msg::Action(a.seq, i));
                    }
                }
            }
        }
    }
}
