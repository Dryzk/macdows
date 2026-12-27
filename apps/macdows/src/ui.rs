use super::*;
use egui::{
    Align2, Color32 as C, FontId as Font, Pos2, Rect, RichText, Stroke, Ui, Vec2, pos2, vec2,
};

const INK: C = C::from_rgb(25, 37, 61);
const GRAY: C = C::from_rgb(84, 101, 126);
const BORDER: C = C::from_rgb(222, 230, 241);
const BLUE: C = C::from_rgb(46, 89, 222);
const PALE: C = C::from_rgb(234, 240, 255);
const GREEN: C = C::from_rgb(5, 124, 96);
const RED: C = C::from_rgb(182, 54, 61);

pub fn icon() -> egui::IconData {
    let rgba = image::load_from_memory(include_bytes!("../../../packaging/macdows.png"))
        .unwrap()
        .resize(128, 128, image::imageops::FilterType::Triangle)
        .into_rgba8();
    egui::IconData {
        width: 128,
        height: 128,
        rgba: rgba.into_raw(),
    }
}
pub fn style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::light());
    let mut fonts = egui::FontDefinitions::default();
    for path in [
        r"C:\Windows\Fonts\msyh.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
    ] {
        if let Ok(b) = std::fs::read(path) {
            fonts
                .font_data
                .insert("zh".into(), egui::FontData::from_owned(b).into());
            fonts
                .families
                .get_mut(&egui::FontFamily::Proportional)
                .unwrap()
                .insert(1, "zh".into());
            break;
        }
    }
    ctx.set_fonts(fonts);
    ctx.style_mut(|s| {
        s.visuals.override_text_color = Some(INK);
        s.visuals.selection.bg_fill = BLUE;
        s.visuals.selection.stroke.color = C::WHITE;
        s.visuals.text_cursor.stroke.color = BLUE;
        s.spacing.item_spacing = vec2(8., 6.);
    });
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn text(ui: &Ui, at: Pos2, align: Align2, s: impl AsRef<str>, size: f32, color: C) {
    ui.painter()
        .text(at, align, s.as_ref(), Font::proportional(size), color);
}
fn label(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, color: C) {
    text(ui, pos2(x, y), Align2::LEFT_CENTER, s, size, color)
}
fn center(ui: &Ui, x: f32, y: f32, s: impl AsRef<str>, size: f32, color: C) {
    text(ui, pos2(x, y), Align2::CENTER_CENTER, s, size, color)
}
fn trim(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n).collect::<String>())
    } else {
        s.to_string()
    }
}
fn button(ui: &mut Ui, r: Rect, s: &str, color: C) -> bool {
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
fn chip(ui: &Ui, r: Rect, txt: &str, on: bool) {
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
fn mark(ui: &Ui, x: f32, y: f32) {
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
            format!("{name}  ·  本机")
        } else {
            name.into()
        },
        14.,
        if local { BLUE } else { INK },
    );
}
fn diagram(ui: &Ui, x: f32, y: f32, right: bool, paired: bool, remote: bool) {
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
impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let controlling = matches!(self.mode, Mode::Control { .. });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(C::WHITE))
            .show(ctx, |ui| {
                let size = ui.max_rect().size();
                let w = size.x;
                let h = size.y;
                let x = w / 2.;
                mark(ui, 27., 18.);
                label(ui, 70., 34., "Macdows", 23., INK);
                chip(
                    ui,
                    rect(w - 125., 19., 98., 30.),
                    if self.paired() {
                        "已连接"
                    } else if self.link.is_some() {
                        "待确认"
                    } else {
                        "未连接"
                    },
                    self.paired(),
                );
                let bottom = h - 34.;
                if self.choices.is_some() {
                    self.picker(ui, size);
                } else {
                    diagram(ui, x, 68., self.right, self.paired(), controlling);
                    if controlling {
                        center(ui, x, 321., format!("正在控制 {PEER}"), 27., INK);
                        center(ui, x, 373., "移回连接边缘，或按 Esc 返回本机", 17., BLUE);
                        center(ui, x, 422., "切换到其他应用也会结束本次控制", 14., GRAY);
                    } else if self.paired() {
                        self.home(ui, w);
                    } else if self.link.is_some() {
                        self.pair(ui, w);
                    } else {
                        self.welcome(ui, w);
                    }
                }
                ui.painter().line_segment(
                    [pos2(27., bottom - 22.), pos2(w - 27., bottom - 22.)],
                    Stroke::new(1.0f32, BORDER),
                );
                if !self.msg.is_empty() {
                    label(ui, 28., bottom + 4., trim(&self.msg, 44), 13., RED);
                } else {
                    label(
                        ui,
                        28.,
                        bottom + 4.,
                        if self.paired() {
                            "局域网直连   /   已加密"
                        } else {
                            "局域网直连   /   无需账号"
                        },
                        13.,
                        GRAY,
                    );
                }
                text(
                    ui,
                    pos2(w - 28., bottom + 4.),
                    Align2::RIGHT_CENTER,
                    format!("本机   {}", self.local),
                    13.,
                    GRAY,
                );
            });
        if let (Some(view), Some(link)) = (&mut self.viewer, &self.link) {
            let allow = self.peer_ready && matches!(self.mode, Mode::Local);
            let alert = if self.msg.is_empty() {
                None
            } else {
                Some(self.msg.as_str())
            };
            if show_viewer(ctx, view, link, allow, alert) {
                link.send(Msg::Close(view.id));
                self.viewer = None;
            }
        }
    }
    fn welcome(&mut self, ui: &mut Ui, w: f32) {
        let x = w / 2.;
        if MAC {
            center(ui, x, 292., "在 Windows 上发起配对", 24., INK);
            center(
                ui,
                x,
                332.,
                "两台电脑接入同一局域网。若没有自动发现，请在 Windows 输入下方地址。",
                14.,
                GRAY,
            );
            center(ui, x, 385., &self.local, 29., BLUE);
            if !self.access || !self.screen {
                center(
                    ui,
                    x,
                    430.,
                    "允许辅助功能后可接收键鼠操作。仅在发送窗口时需要录屏权限。",
                    14.,
                    GRAY,
                );
                if !self.access && button(ui, rect(x - 164., 451., 156., 38.), "允许辅助功能", BLUE)
                {
                    os::settings(false);
                }
                if !self.screen && button(ui, rect(x + 8., 451., 156., 38.), "允许录制屏幕", INK)
                {
                    os::settings(true);
                }
            } else {
                center(ui, x, 456., "已就绪，等待连接", 15., GREEN);
            }
        } else {
            center(ui, x, 293., "连接你的 Mac", 25., INK);
            center(
                ui,
                x,
                331.,
                "在同一局域网的 Mac 上打开 Macdows，或输入客户端显示的地址。",
                15.,
                GRAY,
            );
            let r = rect(x - 211., 368., 267., 48.);
            ui.painter()
                .rect_stroke(r, 9, Stroke::new(1.2f32, BORDER), egui::StrokeKind::Inside);
            let reply = ui.put(
                r.shrink2(vec2(14., 7.)),
                egui::TextEdit::singleline(&mut self.addr)
                    .font(Font::proportional(18.))
                    .frame(false)
                    .char_limit(15)
                    .hint_text("Mac 的局域网地址"),
            );
            if self.pending.is_none() {
                if button(ui, rect(x + 68., 368., 143., 48.), "发起配对", BLUE)
                    || reply.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    self.connect();
                }
            } else {
                center(ui, x + 138., 392., "正在连接…", 16., BLUE);
            }
            if self.found.len() > 1 {
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(rect(x - 211., 431., 480., 38.)),
                    |ui| {
                        ui.horizontal(|ui| {
                            for ip in self.found.iter().take(4) {
                                if ui.button(ip.to_string()).clicked() {
                                    self.addr = ip.to_string();
                                }
                            }
                        });
                    },
                );
            } else if self.found.iter().any(|n| self.addr == n.to_string()) {
                center(
                    ui,
                    x,
                    451.,
                    "已自动发现 Mac，确认地址后即可配对",
                    14.,
                    GREEN,
                );
            } else {
                center(ui, x, 451., "正在查找附近的 Mac…", 14., GRAY);
            }
        }
    }
    fn pair(&mut self, ui: &mut Ui, w: f32) {
        let x = w / 2.;
        let l = self.link.as_ref().unwrap();
        center(
            ui,
            x,
            285.,
            format!("核对两台电脑的配对码   ·   {}", l.ip),
            20.,
            INK,
        );
        ui.painter().text(
            pos2(x, 335.),
            Align2::CENTER_CENTER,
            &l.code,
            Font::monospace(26.),
            BLUE,
        );
        center(
            ui,
            x,
            382.,
            "仅在两边完全一致时确认。配对后对方可控制本机键鼠，窗口由你手动共享。",
            14.,
            GRAY,
        );
        if l.sent {
            center(ui, x, 426., "等待对方确认…", 16., GREEN);
        } else if button(
            ui,
            rect(x - 121., 405., 242., 44.),
            "配对码一致，允许连接",
            BLUE,
        ) {
            let l = self.link.as_mut().unwrap();
            l.approve();
            if l.paired() {
                self.begin();
            }
        }
        if button(ui, rect(x - 55., 458., 110., 32.), "取消", INK) {
            self.disconnect("已取消配对。");
        }
    }
    fn home(&mut self, ui: &mut Ui, w: f32) {
        let right = w - 28.;
        let x = 30.;
        let dir = if self.right { "右" } else { "左" };
        let name = match self.mode {
            Mode::Receiving => format!("{PEER} 正在控制这台电脑"),
            Mode::Request(_) => "等待对方响应…".into(),
            _ => format!("{PEER} 在本机{dir}侧"),
        };
        label(ui, x, 284., name, 20., INK);
        label(
            ui,
            x,
            315.,
            if self.controls.is_none() {
                "本机已暂停键鼠共享"
            } else if !self.peer_ready {
                "等待对方开启键鼠共享"
            } else {
                "鼠标移到连接边缘即可切换，按 Esc 返回"
            },
            14.,
            GRAY,
        );
        if button(ui, rect(right - 253., 275., 106., 39.), "交换左右", INK) {
            self.stop_control();
            self.right = !self.right;
            self.send(Msg::Layout(!self.right));
        }
        if matches!(self.mode, Mode::Receiving) {
            if button(ui, rect(right - 136., 275., 136., 39.), "收回控制", RED) {
                self.stop_control();
            }
        } else if self.peer_ready && self.controls.is_some() {
            if button(
                ui,
                rect(right - 136., 275., 136., 39.),
                &format!("控制 {PEER}"),
                BLUE,
            ) {
                self.request(os::cursor().1);
            }
        } else if self.controls.is_none()
            && button(ui, rect(right - 136., 275., 136., 39.), "启用键鼠", BLUE)
        {
            if self.access {
                self.toggle(true);
            } else {
                os::settings(false);
            }
        }
        ui.painter().line_segment(
            [pos2(x, 341.), pos2(right, 341.)],
            Stroke::new(1.0f32, BORDER),
        );
        if let Some(cap) = &self.sharing {
            label(ui, x, 372., "正在共享窗口", 19., GREEN);
            label(ui, x, 402., trim(&cap.src.title, 32), 14., GRAY);
            if button(ui, rect(right - 136., 365., 136., 39.), "停止共享", RED) {
                self.stop_share();
            }
        } else {
            label(ui, x, 372., "共享一个窗口", 19., INK);
            if self.screen {
                ui.put(
                    rect(x - 2., 386., 390., 33.),
                    egui::Checkbox::new(
                        &mut self.drag_enabled,
                        RichText::new(format!("允许拖动标题栏到{dir}边缘时自动共享")).size(14.),
                    ),
                );
                if button(ui, rect(right - 136., 365., 136., 39.), "选择窗口", BLUE) {
                    self.choices = Some(share::windows());
                }
            } else {
                label(
                    ui,
                    x,
                    402.,
                    "请允许录制屏幕。如果授权后未生效，请重启客户端。",
                    14.,
                    GRAY,
                );
                if button(
                    ui,
                    rect(right - 136., 365., 136., 39.),
                    "打开权限设置",
                    BLUE,
                ) {
                    os::settings(true);
                }
            }
        }
        if self.controls.is_some() && button(ui, rect(x, 445., 114., 36.), "暂停键鼠", INK) {
            self.toggle(false);
        }
        if button(ui, rect(right - 114., 445., 114., 36.), "断开连接", RED) {
            self.disconnect("已断开连接。");
        }
    }
    fn picker(&mut self, ui: &mut Ui, size: Vec2) {
        label(
            ui,
            28.,
            93.,
            format!("选择要发送到 {PEER} 的窗口"),
            21.,
            INK,
        );
        if button(ui, rect(size.x - 205., 74., 82., 36.), "刷新", INK) {
            self.choices = Some(share::windows());
        }
        if button(ui, rect(size.x - 112., 74., 82., 36.), "返回", INK) {
            self.choices = None;
            return;
        }
        label(
            ui,
            28.,
            131.,
            "共享后请保持源窗口在前台。关闭对端预览或点击停止共享即可结束。",
            14.,
            GRAY,
        );
        let mut selected = None;
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(rect(28., 158., size.x - 56., size.y - 228.)),
            |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let list = self.choices.as_ref().unwrap();
                        if list.is_empty() {
                            ui.label("没有可共享的窗口，请先打开一个应用并点击刷新。");
                        }
                        for source in list {
                            if ui
                                .add_sized(
                                    [ui.available_width(), 43.],
                                    egui::Button::new(
                                        RichText::new(trim(&source.title, 43)).size(15.),
                                    )
                                    .fill(PALE)
                                    .corner_radius(8),
                                )
                                .clicked()
                            {
                                selected = Some(source.clone());
                            }
                        }
                    });
            },
        );
        if let Some(src) = selected {
            self.start_share(src);
        }
    }
}

fn show_viewer(
    ctx: &egui::Context,
    viewer: &mut Viewer,
    link: &Link,
    allow: bool,
    note: Option<&str>,
) -> bool {
    let id = viewer.id;
    let builder = egui::ViewportBuilder::default()
        .with_title(format!("{}  ·  {}  |  Macdows", viewer.title, PEER))
        .with_inner_size([870., 580.])
        .with_min_inner_size([400., 260.])
        .with_active(true);
    ctx.show_viewport_immediate(
        egui::ViewportId::from_hash_of(("viewer", id)),
        builder,
        |ctx, _| {
            let mut close = ctx.input(|i| i.viewport().close_requested());
            let focused = ctx.input(|i| i.focused);
            let point = |p: (u16, u16), input| link.send(Msg::Point(id, p.0, p.1, input));
            if !allow || !focused || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if viewer.pressed {
                    point(viewer.last, Some(net::Input::Button(0, false)));
                    viewer.pressed = false;
                }
                viewer.active = false;
            }
            egui::TopBottomPanel::top("viewer-head")
                .exact_height(45.)
                .frame(egui::Frame::NONE.fill(C::WHITE))
                .show(ctx, |ui| {
                    let w = ui.max_rect().width();
                    let status = if let Some(msg) = note {
                        msg
                    } else if !allow {
                        "正在查看窗口"
                    } else if viewer.active {
                        "正在操作   ·   Esc 退出输入"
                    } else {
                        "点击画面开始操作"
                    };
                    label(
                        ui,
                        13.,
                        22.,
                        trim(status, 25),
                        14.,
                        if viewer.active { GREEN } else { INK },
                    );
                    if button(ui, rect(w - 101., 6., 92., 33.), "结束共享", RED) {
                        close = true;
                    }
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(C::from_rgb(16, 24, 40)))
                .show(ctx, |ui| {
                    let area = ui.max_rect();
                    let Some(t) = viewer.texture.as_ref() else {
                        text(
                            ui,
                            area.center(),
                            Align2::CENTER_CENTER,
                            "正在接收窗口…",
                            18.,
                            C::WHITE,
                        );
                        return;
                    };
                    let v = t.size_vec2();
                    let r = Rect::from_center_size(
                        area.center(),
                        v * (area.width() / v.x).min(area.height() / v.y),
                    );
                    ui.painter()
                        .image(t.id(), r, rect(0., 0., 1., 1.), C::WHITE);
                    if !allow || !focused {
                        return;
                    }
                    let mapped = |pos: Pos2| {
                        let rel = (pos - r.min) / r.size();
                        (
                            (rel.x.clamp(0., 1.) * 65535.).round() as u16,
                            (rel.y.clamp(0., 1.) * 65535.).round() as u16,
                        )
                    };
                    let mut moved = false;
                    for e in ctx.input(|i| i.events.clone()) {
                        match &e {
                            egui::Event::PointerMoved(pos)
                                if viewer.active && (r.contains(*pos) || viewer.pressed) =>
                            {
                                viewer.last = mapped(*pos);
                                moved = true;
                            }
                            egui::Event::PointerButton { pos, pressed, .. } => {
                                if *pressed {
                                    viewer.active = r.contains(*pos);
                                }
                                if viewer.active || viewer.pressed {
                                    viewer.pressed = *pressed;
                                    viewer.last = mapped(*pos);
                                    point(viewer.last, os::translate(&e));
                                    moved = false;
                                }
                            }
                            _ if viewer.active => {
                                if let Some(a) = os::translate(&e) {
                                    point(viewer.last, Some(a));
                                }
                            }
                            _ => {}
                        }
                    }
                    if moved {
                        point(viewer.last, None);
                    }
                });
            close
        },
    )
}
