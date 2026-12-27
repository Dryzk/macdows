//! Reusable dashboard controls and device arrangement diagrams.

use super::*;

pub(super) fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub(super) fn text(ui: &Ui, at: Pos2, align: Align2, s: impl AsRef<str>, size: f32, color: C) {
    ui.painter()
        .text(at, align, tr(s.as_ref()), Font::proportional(size), color);
}

pub(super) fn label(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, color: C) {
    text(ui, pos2(x, y), Align2::LEFT_CENTER, s, size, color)
}

pub(super) fn center(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, color: C) {
    text(ui, pos2(x, y), Align2::CENTER_CENTER, s, size, color)
}

pub(super) fn trim(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.to_string()
    }
}

pub(super) fn button(ui: &mut Ui, r: Rect, s: &str, color: C) -> bool {
    let active = color == BLUE;
    let bg = if active {
        BLUE
    } else if color == RED {
        C::from_rgb(254, 237, 238)
    } else {
        PALE
    };
    let resp = ui
        .interact(
            r,
            ui.id().with((r.left() as i32, r.top() as i32, s)),
            egui::Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let bg = if resp.is_pointer_button_down_on() {
        bg.gamma_multiply(0.76)
    } else if resp.hovered() {
        if active {
            C::from_rgb(28, 67, 196)
        } else {
            C::from_rgb(219, 229, 253)
        }
    } else {
        bg
    };
    ui.painter().rect_filled(r, 9, bg);
    text(
        ui,
        r.center(),
        Align2::CENTER_CENTER,
        s,
        15.,
        if active { C::WHITE } else { color },
    );
    resp.clicked()
}

pub(super) fn chip(ui: &Ui, r: Rect, txt: &str, on: bool) {
    let color = if on { GREEN } else { GRAY };
    ui.painter().rect_filled(
        r,
        16,
        if on {
            C::from_rgb(223, 248, 238)
        } else {
            C::from_rgb(236, 241, 247)
        },
    );
    ui.painter()
        .circle_filled(pos2(r.left() + 15., r.center().y), 3.5, color);
    center(ui, r.center().x + 6., r.center().y, txt, 13., color);
}

pub(super) fn mark(ui: &Ui, x: f32, y: f32) {
    let p = ui.painter();
    p.rect_filled(rect(x, y, 32., 32.), 8, BLUE);
    for (a, b, c) in [(5., 7., C::WHITE), (12., 12., C::from_rgb(132, 255, 227))] {
        p.rect_stroke(
            rect(x + a, y + b, 15., 13.),
            2,
            Stroke::new(2.1f32, c),
            egui::StrokeKind::Inside,
        );
    }
}

fn device(ui: &Ui, x: f32, y: f32, mac: bool, local: bool, active: bool) {
    let p = ui.painter();
    let (w, h) = if mac { (136., 87.) } else { (154., 91.) };
    let l = x - w / 2.;
    let top = y - h;
    if !mac {
        p.rect_filled(
            rect(x - 11., y - 4., 22., 17.),
            1,
            C::from_rgb(146, 160, 191),
        );
        p.rect_filled(
            rect(x - 25., y + 10., 50., 4.),
            2,
            C::from_rgb(118, 136, 167),
        );
    }
    p.rect_filled(rect(l, top, w, h), 7, C::from_rgb(29, 41, 67));
    let r = rect(l + 4., top + 4., w - 8., h - 8.);
    let screen = p.with_clip_rect(r);
    let colors = if mac {
        [
            C::from_rgb(255, 212, 159),
            C::from_rgb(254, 147, 115),
            C::from_rgb(221, 97, 109),
            C::from_rgb(117, 80, 158),
        ]
    } else {
        [
            C::from_rgb(169, 220, 255),
            C::from_rgb(101, 174, 251),
            C::from_rgb(62, 120, 237),
            C::from_rgb(53, 75, 194),
        ]
    };
    screen.rect_filled(r, 3, colors[0]);
    for (i, v) in [(-37., 72., 88.), (55., 91., 103.), (-11., 119., 103.)]
        .into_iter()
        .enumerate()
    {
        screen.circle_filled(pos2(x + v.0, top + v.1 + 32.), v.2, colors[i + 1]);
    }
    if mac {
        p.rect_filled(rect(x - 14., top + 1., 28., 7.), 3, INK);
        p.rect_filled(
            rect(l - 11., y - 1., w + 22., 6.),
            4,
            C::from_rgb(128, 141, 170),
        );
        p.rect_filled(rect(x - 15., y - 1., 30., 3.), 2, C::from_rgb(81, 95, 124));
    }
    if active {
        let d = vec2(x - 5., top + 31.);
        let pts = [
            (0., 0.),
            (1., 23.),
            (7., 17.),
            (12., 27.),
            (17., 24.),
            (12., 15.),
            (21., 14.),
        ];
        for k in [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]] {
            p.add(egui::Shape::convex_polygon(
                k.iter().map(|&i| pos2(pts[i].0, pts[i].1) + d).collect(),
                C::WHITE,
                Stroke::NONE,
            ));
        }
    }
    let name = if mac { "Mac" } else { "Windows" };
    center(
        ui,
        x,
        if mac { y + 28. } else { y + 37. },
        if local {
            format!("{name}  ·  {}", tr("本机"))
        } else {
            name.into()
        },
        14.,
        if local { BLUE } else { INK },
    );
}

pub(super) fn diagram(ui: &Ui, x: f32, y: f32, right: bool, paired: bool, remote: bool) {
    let band = rect(26., y, ui.max_rect().width() - 52., 184.);
    let p = ui.painter();
    p.rect_filled(band, 16, C::from_rgb(241, 246, 255));
    let line = y + 82.;
    for n in 0..13 {
        p.circle_filled(
            pos2(x - 60. + 10. * n as f32, line),
            1.8,
            if paired {
                BLUE
            } else {
                C::from_rgb(151, 173, 213)
            },
        );
    }
    p.circle_filled(pos2(x, line), 19., C::WHITE);
    for d in [-1., 1.] {
        let a = pos2(x + 8. * d, line - 4. * d);
        for off in [vec2(16. * d, 0.), vec2(4. * d, -4.), vec2(4. * d, 4.)] {
            p.line_segment([a, a - off], Stroke::new(1.9f32, BLUE));
        }
    }
    for side in [-1., 1.] {
        let local = (side < 0.) == right;
        let mac = local == MAC;
        device(
            ui,
            x + side * 151.,
            y + if mac { 126. } else { 117. },
            mac,
            local,
            local != remote,
        );
    }
}

pub(super) fn vertical(ui: &Ui, x: f32, y: f32, mac_top: bool, remote: bool) {
    let p = ui.painter();
    p.rect_filled(
        rect(26., y, ui.max_rect().width() - 52., 184.),
        16,
        C::from_rgb(241, 246, 255),
    );
    let cx = x - 24.;
    for (top, offset) in [(true, 42.), (false, 140.)] {
        let mac = mac_top == top;
        let cy = y + offset;
        let r = rect(cx - 52., cy - 27., 104., 54.);
        p.rect_filled(r, 5, INK);
        let area = r.shrink(3.);
        let draw = p.with_clip_rect(area);
        let (base, wave, band) = if mac {
            (
                C::from_rgb(255, 193, 146),
                C::from_rgb(232, 114, 110),
                C::from_rgb(151, 94, 167),
            )
        } else {
            (
                C::from_rgb(151, 205, 253),
                C::from_rgb(82, 154, 252),
                C::from_rgb(61, 100, 214),
            )
        };
        draw.rect_filled(area, 3, base);
        draw.circle_filled(pos2(cx + 20., cy + 45.), 58., wave);
        draw.circle_filled(pos2(cx - 20., cy + 61.), 61., band);
        if mac {
            p.rect_filled(rect(cx - 60., cy + 26., 120., 4.), 2, GRAY);
            p.rect_filled(rect(cx - 10., cy - 26., 20., 5.), 1, INK);
        } else {
            p.rect_filled(rect(cx - 9., cy + 25., 18., 8.), 1, GRAY);
            p.rect_filled(rect(cx - 21., cy + 32., 42., 3.), 1, GRAY);
        }
        let name = if mac { "Mac" } else { "Windows" };
        let local = mac == MAC;
        label(
            ui,
            cx + 78.,
            cy,
            if local {
                format!("{name}  ·  {}", tr("本机"))
            } else {
                name.into()
            },
            15.,
            if local { BLUE } else { INK },
        );
        if local != remote {
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(cx - 7., cy - 11.),
                    pos2(cx - 5., cy + 8.),
                    pos2(cx + 8., cy + 2.),
                ],
                C::WHITE,
                Stroke::NONE,
            ));
            p.line_segment(
                [pos2(cx, cy + 2.), pos2(cx + 6., cy + 12.)],
                Stroke::new(3.0f32, C::WHITE),
            );
        }
    }
    for dir in [-1., 1.] {
        let a = pos2(cx - 4. * dir, y + 93. + 9. * dir);
        for d in [vec2(0., 18. * dir), vec2(4., 4. * dir), vec2(-4., 4. * dir)] {
            p.line_segment([a, a - d], Stroke::new(1.8f32, BLUE));
        }
    }
}
