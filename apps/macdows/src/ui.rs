use super::*;
use egui::{Align2, Color32 as C, FontId as Font, Pos2, Rect, Stroke, Ui, pos2, vec2};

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
#[cfg(target_os = "macos")]
fn system_chinese() -> Option<egui::FontData> {
    use std::ffi::{CStr, c_char};
    unsafe extern "C" {
        fn md_chinese_font(path: *mut c_char, capacity: i32) -> i32;
    }
    let mut path = [0 as c_char; 4096];
    let face = unsafe { md_chinese_font(path.as_mut_ptr(), path.len() as i32) };
    if face < 0 {
        return None;
    }
    let name = unsafe { CStr::from_ptr(path.as_ptr()) }.to_str().ok()?;
    let mut font = egui::FontData::from_owned(std::fs::read(name).ok()?);
    font.index = face as u32;
    font.tweak.scale = 1.07;
    Some(font)
}
pub fn style(ctx: &egui::Context) {
    ctx.set_visuals(egui::Visuals::light());
    let mut fonts = egui::FontDefinitions::default();
    #[cfg(target_os = "macos")]
    let chinese = system_chinese().or_else(|| {
        [
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
        ]
        .iter()
        .find_map(|p| std::fs::read(p).ok().map(egui::FontData::from_owned))
    });
    #[cfg(windows)]
    let chinese = std::fs::read(r"C:\Windows\Fonts\msyh.ttc")
        .ok()
        .map(egui::FontData::from_owned);
    if let Some(data) = chinese {
        fonts.font_data.insert("zh".into(), data.into());
        fonts
            .families
            .get_mut(&egui::FontFamily::Proportional)
            .unwrap()
            .insert(1, "zh".into());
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
#[cfg(all(test, target_os = "macos"))]
#[test]
fn chinese_ui_can_render_connection_labels() {
    let ctx = egui::Context::default();
    style(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        ctx.fonts(|fonts| {
            let font = Font::proportional(16.);
            for ch in "允许连接屏幕辅助功能".chars() {
                assert!(fonts.has_glyph(&font, ch));
                assert!(fonts.glyph_width(&font, ch) >= 14.);
            }
        });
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
        let controlling = self
            .status
            .as_ref()
            .is_some_and(|s| s.activity == Activity::Driving);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(C::WHITE))
            .show(ctx, |ui| {
                let size = ui.max_rect().size();
                let w = size.x;
                let h = size.y;
                let x = w / 2.;
                mark(ui, 27., 18.);
                label(ui, 70., 34., "Macdows", 23., INK);
                label(
                    ui,
                    188.,
                    35.,
                    concat!(env!("CARGO_PKG_VERSION"), " (", env!("MACDOWS_BUILD"), ")"),
                    13.,
                    GRAY,
                );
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
                #[cfg(windows)]
                if button(ui, rect(w - 287., 18., 145., 32.), "找回屏外窗口", INK) {
                    self.missing = Some(recovery::scan());
                }
                let bottom = h - 34.;

                if self.paired() {
                    if self.layout.mac.horizontal() {
                        diagram(
                            ui,
                            x,
                            68.,
                            self.layout.local(MAC) == Edge::Right,
                            true,
                            controlling,
                        );
                    } else {
                        vertical(ui, x, 68., self.layout.mac == Edge::Top, controlling);
                    }
                    self.home(ui, w);
                } else {
                    diagram(ui, x, 68., !MAC, false, false);
                    if self.link.is_some() {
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
        #[cfg(windows)]
        if let Some(items) = &self.missing {
            let mut result = None;
            let mut close = false;
            let mut refresh = false;
            egui::Modal::new("recover".into()).show(ctx, |ui| {
                ui.set_width(468.);
                ui.spacing_mut().item_spacing = vec2(10., 12.);
                ui.spacing_mut().button_padding = vec2(12., 7.);
                ui.style_mut().override_font_id = Some(Font::proportional(15.));
                ui.add_space(6.);
                ui.heading("找回屏外窗口");
                ui.add_space(5.);
                ui.label("只把选中的窗口移到 Windows 主屏中央。");
                ui.separator();
                if items.is_empty() {
                    ui.label("没有发现可找回的屏外窗口。");
                }
                egui::ScrollArea::vertical()
                    .max_height(265.)
                    .show(ui, |ui| {
                        for item in items {
                            let r = item.rect;
                            ui.horizontal(|ui| {
                                ui.label(format!(
                                    "{}    {} × {}    ({}, {})",
                                    trim(&item.name(), 22),
                                    r.w,
                                    r.h,
                                    r.x,
                                    r.y
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("移回主屏").clicked() {
                                            result = Some(item.bring_back());
                                        }
                                    },
                                );
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("刷新").clicked() {
                        refresh = true;
                    }
                    if ui.button("关闭").clicked() {
                        close = true;
                    }
                });
            });
            if refresh {
                self.missing = Some(recovery::scan());
            }
            if close || result.is_some() {
                self.missing = None;
            }
            if let Some(ok) = result {
                self.note(if ok {
                    "已请求把窗口移回主屏，请检查原应用。"
                } else {
                    "窗口位置已改变或应用无响应，请刷新后重试。"
                });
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
                    match (self.access, self.screen) {
                        (false, false) => "双向使用键鼠需要辅助功能。从 Mac 拖出窗口需要屏幕录制。",
                        (false, true) => "允许辅助功能后，就能在两台电脑间共用键鼠。",
                        _ => "键鼠已就绪。从 Mac 拖出窗口还需要允许屏幕录制。",
                    },
                    14.,
                    GRAY,
                );
                let both = !self.access && !self.screen;
                if !self.access
                    && button(
                        ui,
                        rect(x - if both { 164. } else { 78. }, 448., 156., 38.),
                        "允许辅助功能",
                        BLUE,
                    )
                {
                    os::settings(false);
                }
                if !self.screen
                    && button(
                        ui,
                        rect(x + if both { 8. } else { -78. }, 448., 156., 38.),
                        "允许录制屏幕",
                        if both { INK } else { BLUE },
                    )
                {
                    os::settings(true);
                }
                center(
                    ui,
                    x,
                    500.,
                    "在系统设置中开启 Macdows，按提示退出并重新打开。",
                    13.,
                    GRAY,
                );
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
        #[cfg(windows)]
        let extra = self.extension.available();
        #[cfg(not(windows))]
        let extra = false;
        center(
            ui,
            x,
            382.,
            if extra {
                "确认后 Windows 将请求创建临时扩展屏。取消系统提示可继续使用兼容模式。"
            } else if MAC {
                "连接后启用双向键鼠和临时扩展屏。请先核对两端配对码。"
            } else {
                "两边一致再确认。连接后可跨屏使用键鼠，部分窗口仅支持兼容模式。"
            },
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
            #[cfg(windows)]
            self.extension.prepare();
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
        let x = w / 2.;
        let Some(s) = self.status.clone() else {
            return;
        };
        center(ui, x, 278., "Mac 在 Windows 的哪一侧？", 17., INK);
        for (i, (edge, name)) in [
            (Edge::Left, "左边"),
            (Edge::Right, "右边"),
            (Edge::Top, "上方"),
            (Edge::Bottom, "下方"),
        ]
        .into_iter()
        .enumerate()
        {
            let color = if self.layout.mac == edge { BLUE } else { INK };
            if button(
                ui,
                rect(x - 197. + 101. * i as f32, 299., 91., 38.),
                name,
                color,
            ) {
                self.choose(edge);
            }
        }
        if s.preparing {
            center(ui, x, 374., "正在接入两端的屏幕…", 16., INK);
        } else if !s.ready {
            center(
                ui,
                x,
                368.,
                "需要在 Mac 允许辅助功能，才能双向使用键鼠",
                16.,
                INK,
            );
            if MAC && !self.access {
                if button(ui, rect(x - 88., 392., 176., 38.), "打开辅助功能设置", BLUE) {
                    os::settings(false);
                }
            } else {
                center(
                    ui,
                    x,
                    406.,
                    "已允许时，请退出并重新打开 Macdows。",
                    14.,
                    GRAY,
                );
            }
        } else {
            let live = match s.activity {
                Activity::Local => "鼠标越过相邻边缘就能切换电脑".into(),
                Activity::Driving if s.native_pointer => "正在直接操作移出的原窗口".into(),
                Activity::Driving => format!("正在使用 {PEER}，沿原路移回即可返回"),
                Activity::Receiving => format!("{PEER} 的键鼠正在这里使用"),
            };
            center(ui, x, 366., live, 17., INK);
            if MAC && !self.screen {
                text(
                    ui,
                    pos2(x - 10., 410.),
                    Align2::RIGHT_CENTER,
                    "从 Mac 拖出窗口需要录屏权限",
                    14.,
                    GRAY,
                );
                if button(ui, rect(x + 10., 391., 144., 38.), "允许录制屏幕", BLUE) {
                    os::settings(true);
                }
            } else if !s.peer_video {
                center(
                    ui,
                    x,
                    404.,
                    "可将本机窗口拖到 Mac。从 Mac 拖出需要在那边允许屏幕录制。",
                    14.,
                    GRAY,
                );
            } else if s.sending.is_some() || s.receiving.is_some() {
                let mut labels = Vec::new();
                if let Some(ref t) = s.sending {
                    labels.push(format!("已移出  {}", trim(t, 16)));
                }
                if let Some(ref t) = s.receiving {
                    labels.push(format!(
                        "{}  {}",
                        if s.minimized {
                            "已最小化"
                        } else {
                            "已移入"
                        },
                        trim(t, 16)
                    ));
                }
                center(ui, x, 404., labels.join("    ·    "), 14., BLUE);
            } else {
                center(
                    ui,
                    x,
                    405.,
                    if let Some(r) = s.display {
                        format!(
                            "临时扩展屏 {} × {}   ·   拖动标题栏跨屏，按 Esc 返回本机",
                            r.w, r.h
                        )
                    } else if MAC {
                        "临时扩展屏未接入，可继续使用跨屏键鼠。".into()
                    } else {
                        "兼容模式   ·   部分应用可能无法操作，按 Esc 返回本机。".into()
                    },
                    14.,
                    GRAY,
                );
            }
        }
        let n = 1 + usize::from(s.sending.is_some()) + 3 * usize::from(s.receiving.is_some());
        let step = ((w - 40.) / n as f32).min(136.);
        let mut left = x - n as f32 * step / 2. + 5.;
        for (enabled, label, cmd) in [
            (s.sending.is_some(), "取回窗口", Command::Recall),
            (
                s.receiving.is_some(),
                if s.minimized {
                    "恢复窗口"
                } else {
                    "显示窗口"
                },
                Command::Reveal,
            ),
            (
                s.receiving.is_some(),
                if s.zoomed && !s.minimized {
                    "还原大小"
                } else {
                    "最大化"
                },
                Command::Zoom,
            ),
            (s.receiving.is_some(), "送回窗口", Command::Return),
        ] {
            if enabled {
                if button(ui, rect(left, 450., step - 10., 38.), label, INK) {
                    self.command(cmd);
                }
                left += step;
            }
        }
        if button(ui, rect(left, 450., step - 10., 38.), "断开连接", RED) {
            self.disconnect("已断开连接。");
        }
    }
}
fn vertical(ui: &Ui, x: f32, y: f32, mac_top: bool, remote: bool) {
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
                format!("{name}  ·  本机")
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
