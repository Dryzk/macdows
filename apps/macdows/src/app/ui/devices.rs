//! Vector illustration shared by the pairing and live arrangement views.
use super::*;
const GLASS: C = C::from_rgb(21, 27, 55);
const SILVER: C = C::from_rgb(207, 217, 242);

fn canvas(ui: &Ui, y: f32) {
    let area = rect(26., y, ui.max_rect().width() - 52., 184.);
    let p = ui.painter();
    p.rect_filled(area, 18, C::from_rgb(31, 39, 80));
    // A tonal grid makes the arrangement legible at both aspect ratios.
    let half = (area.width() / 32.) as i32 - 1;
    for i in -half..=half {
        for j in -4..=4 {
            p.circle_filled(
                area.center() + vec2(i as f32 * 16., j as f32 * 16.),
                0.9,
                C::from_white_alpha(26),
            );
        }
    }
}

fn wallpaper(p: &egui::Painter, r: Rect, mac: bool) {
    let sky = if mac {
        [
            C::from_rgb(115, 102, 220),
            C::from_rgb(251, 143, 157),
            C::from_rgb(255, 196, 140),
            C::from_rgb(255, 221, 172),
        ]
    } else {
        [
            C::from_rgb(80, 107, 241),
            C::from_rgb(45, 201, 235),
            C::from_rgb(150, 183, 255),
            C::from_rgb(117, 239, 235),
        ]
    };
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        r.left_top(),
        r.right_top(),
        r.left_bottom(),
        r.right_bottom(),
    ]
    .into_iter()
    .zip(sky)
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    let paint = p.with_clip_rect(r);
    paint.add(mesh);
    if mac {
        paint.circle_filled(
            r.left_top() + r.size() * vec2(0.72, 0.35),
            r.height() * 0.126,
            C::from_rgb(255, 232, 187),
        );
    }
    let layers = if mac {
        [
            (222, 111, 150),
            (142, 83, 170),
            (79, 67, 154),
            (50, 53, 128),
        ]
    } else {
        [(73, 148, 250), (76, 98, 234), (69, 62, 204), (51, 43, 155)]
    };
    for (i, (red, g, b)) in layers.into_iter().enumerate() {
        let mut wave = egui::Mesh::default();
        for j in 0..=40u32 {
            let u = j as f32 / 40.;
            let t = if mac { u } else { 1. - u };
            let a = i as f32;
            let h = 0.49
                + a * 0.118
                + 0.14 * (t * 4.9 + a * 1.3 - 1.6).sin()
                + 0.026 * (t * 11. + a).cos();
            let x = r.left() + u * r.width();
            wave.colored_vertex(pos2(x, r.top() + h * r.height()), C::from_rgb(red, g, b));
            wave.colored_vertex(
                pos2(x, r.bottom() + 1.),
                C::from_rgb(red / 2, g / 2, b - 24),
            );
            if j > 0 {
                let k = j * 2;
                wave.add_triangle(k - 2, k, k - 1);
                wave.add_triangle(k - 1, k, k + 1);
            }
        }
        paint.add(wave);
    }
}

fn device(ui: &Ui, x: f32, y: f32, mac: bool, active: bool, small: bool) {
    let p = ui.painter();
    let k = if small { 0.59 } else { 1. };
    let size = if mac {
        vec2(146., 95.)
    } else {
        vec2(165., 93.)
    };
    let r = Rect::from_center_size(pos2(x, y), size * k);
    let base = r.bottom();
    if !mac {
        p.rect_filled(
            Rect::from_center_size(pos2(x, base + 6. * k), vec2(21., 15.) * k),
            1,
            C::from_rgb(148, 164, 202),
        );
        p.rect_filled(
            Rect::from_center_size(pos2(x, base + 14. * k), vec2(52., 4.) * k),
            2,
            SILVER,
        );
    }
    p.rect_filled(r, if small { 4 } else { 7 }, GLASS);
    p.rect_stroke(
        r,
        if small { 4 } else { 7 },
        Stroke::new(1.35 * k, SILVER),
        egui::StrokeKind::Outside,
    );
    wallpaper(p, r.shrink(4. * k), mac);
    if mac {
        p.rect_filled(rect(x - 13. * k, r.top() + 1., 26. * k, 7. * k), 3, GLASS);
        p.rect_filled(
            rect(r.left() - 11. * k, base - k, r.width() + 22. * k, 6. * k),
            4,
            SILVER,
        );
        p.rect_filled(rect(x - 14. * k, base - k, 28. * k, 3. * k), 2, GRAY);
    }
    let local = mac == MAC;
    if active {
        let path = [
            (0., 0.),
            (0.5, 21.),
            (6., 16.),
            (11., 25.),
            (15., 23.),
            (10., 14.),
            (18., 13.),
        ]
        .map(|(a, b)| r.center() + vec2(a - 7., b - 10.) * k);
        for idx in [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]] {
            p.add(egui::Shape::convex_polygon(
                idx.map(|i| path[i]).to_vec(),
                C::WHITE,
                Stroke::NONE,
            ));
        }
        p.add(egui::Shape::closed_line(
            path.to_vec(),
            Stroke::new(1.15 * k, GLASS),
        ));
    }
    let name = if mac { "Mac" } else { "Windows" };
    let caption = if local {
        format!("{name}   ·   {}", tr("本机"))
    } else {
        name.to_owned()
    };
    let color = if active {
        C::from_rgb(143, 249, 229)
    } else {
        C::WHITE
    };
    if small {
        label(ui, x + 79., y, caption, 14., color);
    } else {
        center(
            ui,
            x,
            if mac { base + 31. } else { base + 40. },
            caption,
            14.,
            color,
        );
    }
}

fn bridge(ui: &Ui, at: Pos2, vertical: bool, paired: bool) {
    let p = ui.painter();
    let axis = if vertical { vec2(0., 1.) } else { vec2(1., 0.) };
    let color = if paired {
        C::from_rgb(112, 238, 221)
    } else {
        C::from_rgb(184, 193, 236)
    };
    if !vertical {
        for side in [-1., 1.] {
            for n in 0..5 {
                let pos = at + axis * (28. + n as f32 * 9.) * side;
                p.line_segment([pos, pos + axis * 4. * side], Stroke::new(1.6f32, color));
            }
        }
        p.circle_filled(at, 21., C::from_white_alpha(15));
        p.circle_stroke(at, 21., Stroke::new(1.0f32, C::from_white_alpha(45)));
    }
    for sign in [-1., 1.] {
        let icon = match (vertical, sign < 0.) {
            (true, true) => icons::Icon::Up,
            (true, false) => icons::Icon::Down,
            (false, true) => icons::Icon::Left,
            _ => icons::Icon::Right,
        };
        let offset = if vertical {
            vec2(4., 0.)
        } else {
            vec2(0., -4.)
        };
        icons::draw(ui, at + offset * sign, icon, color, 17.);
    }
}

pub(super) fn diagram(ui: &Ui, x: f32, y: f32, right: bool, paired: bool, remote: bool) {
    canvas(ui, y);
    bridge(ui, pos2(x, y + 74.), false, paired);
    for sign in [-1., 1.] {
        let local = (sign < 0.) == right;
        let mac = local == MAC;
        device(
            ui,
            x + sign * 156.,
            y + if mac { 77. } else { 69. },
            mac,
            local != remote,
            false,
        );
    }
}

pub(super) fn vertical(ui: &Ui, x: f32, y: f32, mac_top: bool, remote: bool) {
    canvas(ui, y);
    bridge(ui, pos2(x - 48., y + 92.), true, true);
    for top in [true, false] {
        let mac = top == mac_top;
        device(
            ui,
            x - 48.,
            y + if top { 40. } else { 141. },
            mac,
            (mac == MAC) != remote,
            true,
        );
    }
}
