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

pub(super) fn panel(ui: &Ui, area: Rect, radius: u8, fill: C) {
    let p = ui.painter();
    p.rect_filled(area.translate(vec2(0., 2.)), radius, C::from_black_alpha(5));
    p.rect_filled(area, radius, fill);
    p.rect_stroke(
        area,
        radius,
        Stroke::new(1.0f32, BORDER),
        egui::StrokeKind::Inside,
    );
}

pub(super) fn action(ui: &mut Ui, r: Rect, id: impl std::hash::Hash) -> egui::Response {
    let response = ui
        .interact(r, ui.id().with(id), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        ui.ctx().request_repaint();
    }
    response
}

pub(super) fn button(ui: &mut Ui, r: Rect, s: &str, color: C) -> bool {
    let active = color == BLUE;
    let response = action(ui, r, (r.left() as i32, r.top() as i32, s));
    let hot = response.hovered();
    let bg = match (color, hot) {
        (BLUE, true) => C::from_rgb(62, 66, 198),
        (BLUE, false) => BLUE,
        (RED, true) => C::from_rgb(255, 229, 230),
        (RED, false) => C::from_rgb(255, 245, 245),
        (_, true) => PALE,
        _ => C::WHITE,
    };
    let p = ui.painter();
    let bg = if response.is_pointer_button_down_on() {
        bg.gamma_multiply(0.88)
    } else {
        bg
    };
    if active {
        p.rect_filled(
            r.translate(vec2(0., 2.)),
            10,
            C::from_rgba_unmultiplied(61, 65, 195, 38),
        );
    }
    p.rect_filled(r, 10, bg);
    if !active {
        let outline = if color == RED {
            C::from_rgb(249, 214, 215)
        } else if hot {
            C::from_rgb(198, 201, 252)
        } else {
            BORDER
        };
        p.rect_stroke(
            r,
            10,
            Stroke::new(1.0f32, outline),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if active {
        C::WHITE
    } else if hot && color != RED {
        BLUE
    } else {
        color
    };
    let mut size = if r.height() >= 42. {
        16.
    } else if r.height() < 35. {
        13.5
    } else {
        14.5
    };
    let icon = icons::action(s);
    let mut width = p
        .layout_no_wrap(tr(s).into(), Font::proportional(size), fg)
        .size()
        .x;
    if width + 12. > r.width() {
        size = (size * (r.width() - 12.) / width).max(11.5);
        width = p
            .layout_no_wrap(tr(s).into(), Font::proportional(size), fg)
            .size()
            .x;
    }
    let mut at = r.center();
    if let Some(icon) = icon.filter(|_| width + 32. <= r.width()) {
        icons::draw(ui, at - vec2(width / 2. + 3.5, 0.), icon, fg, 16.);
        at.x += 11.5;
    }
    text(ui, at, Align2::CENTER_CENTER, s, size, fg);
    response.clicked()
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
    let id = egui::Id::new("macdows-mark");
    let handle = ui
        .ctx()
        .data_mut(|d| d.get_temp::<egui::TextureHandle>(id))
        .unwrap_or_else(|| {
            let image = super::icon();
            let handle = ui.ctx().load_texture(
                "Macdows",
                egui::ColorImage::from_rgba_unmultiplied([128, 128], &image.rgba),
                egui::TextureOptions::LINEAR,
            );
            ui.ctx().data_mut(|d| d.insert_temp(id, handle.clone()));
            handle
        });
    ui.painter().image(
        handle.id(),
        rect(x, y, 38., 38.),
        Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        C::WHITE,
    );
}
