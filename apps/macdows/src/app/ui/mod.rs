//! Connection, permission and live session screens.

mod devices;
use devices::{diagram, vertical};
mod icons;
mod settings;
#[cfg(test)]
mod tests;
mod widgets;
use super::*;
use egui::{Align2, Color32 as C, FontId as Font, Pos2, Rect, Stroke, Ui, pos2, vec2};
use language::{english, tr};
use widgets::*;

pub(super) const BACKGROUND: C = C::from_rgb(247, 248, 252);
const INK: C = C::from_rgb(28, 34, 59);
const GRAY: C = C::from_rgb(91, 101, 127);
const BORDER: C = C::from_rgb(222, 226, 239);
const BLUE: C = C::from_rgb(78, 82, 221);
const PALE: C = C::from_rgb(237, 238, 255);
const GREEN: C = C::from_rgb(5, 124, 96);
const RED: C = C::from_rgb(182, 54, 61);

pub fn icon() -> egui::IconData {
    let rgba = image::load_from_memory(include_bytes!("../../../../../packaging/macdows.png"))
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

impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let controlling = self
            .status
            .as_ref()
            .is_some_and(|s| s.activity == Activity::Driving);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BACKGROUND))
            .show(ctx, |ui| {
                let size = ui.max_rect().size();
                let w = size.x;
                let h = size.y;
                let x = w / 2.;
                mark(ui, 24., 14.);
                label(ui, 71., 33., "Macdows", 22., INK);
                label(
                    ui,
                    180.,
                    34.,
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
                let home = self.page == Page::Home;
                if button(
                    ui,
                    rect(w - 234., 17., 99., 34.),
                    if home { "设置" } else { "返回" },
                    INK,
                ) {
                    if home {
                        self.open_settings();
                    } else {
                        self.page = Page::Home;
                    }
                }
                #[cfg(windows)]
                if home && button(ui, rect(w - 405., 17., 161., 34.), "找回屏外窗口", INK) {
                    self.missing = Some(recovery::scan());
                }
                let bottom = h - 34.;
                if home {
                    panel(ui, rect(26., 264., w - 52., 238.), 18, C::WHITE);
                }

                if self.page == Page::Settings {
                    self.settings_page(ui, w);
                } else if self.page == Page::Windows {
                    self.window_page(ui, w, h);
                } else {
                    if self.layout.mac.horizontal() {
                        diagram(
                            ui,
                            x,
                            68.,
                            self.layout.local(MAC) == Edge::Right,
                            self.paired(),
                            controlling,
                        );
                    } else {
                        vertical(ui, x, 68., self.layout.mac == Edge::Top, controlling);
                    }
                    if self.paired() {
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
                    label(
                        ui,
                        28.,
                        bottom + 4.,
                        trim(tr(&self.msg), if english() { 60 } else { 32 }),
                        13.,
                        RED,
                    );
                } else {
                    icons::draw(
                        ui,
                        pos2(37., bottom + 4.),
                        if self.paired() {
                            icons::Icon::Shield
                        } else {
                            icons::Icon::Monitor
                        },
                        GRAY,
                        16.,
                    );
                    label(
                        ui,
                        52.,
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
                if self.msg.is_empty() && self.paired() {
                    let sharing = self.status.as_ref().is_some_and(|s| s.sharing);
                    let color = if sharing { GREEN } else { GRAY };
                    let entry = rect(x - 71., bottom - 12., 142., 32.);
                    let resp = action(ui, entry, "open-clipboard-settings");
                    if resp.hovered() {
                        ui.painter().rect_filled(entry, 9, PALE);
                    }
                    icons::draw(
                        ui,
                        pos2(x - 51., bottom + 4.),
                        icons::Icon::Clipboard,
                        color,
                        16.,
                    );
                    center(
                        ui,
                        x + 10.,
                        bottom + 4.,
                        if sharing {
                            "剪贴板已开启"
                        } else {
                            "剪贴板已暂停"
                        },
                        13.,
                        color,
                    );
                    if resp.clicked() {
                        self.open_settings();
                    }
                }
                text(
                    ui,
                    pos2(w - 28., bottom + 4.),
                    Align2::RIGHT_CENTER,
                    format!("{}   {}", tr("本机"), tr(&self.local)),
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
                ui.heading(tr("找回屏外窗口"));
                ui.add_space(5.);
                ui.label(tr("只把选中的窗口移到 Windows 主屏中央。"));
                ui.separator();
                if items.is_empty() {
                    ui.label(tr("没有发现可找回的屏外窗口。"));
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
                                        if ui.button(tr("移回主屏")).clicked() {
                                            result = Some(item.bring_back());
                                        }
                                    },
                                );
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr("刷新")).clicked() {
                        refresh = true;
                    }
                    if ui.button(tr("关闭")).clicked() {
                        close = true;
                    }
                });
            });
            if refresh || close || result.is_some() {
                ctx.request_repaint();
            }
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
            center(ui, x, 385., tr(&self.local), 29., BLUE);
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
                    .hint_text(tr("Mac 的局域网地址")),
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
                                    ui.ctx().request_repaint();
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
            format!("{}   ·   {}", tr("核对两台电脑的配对码"), l.ip),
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
            370.,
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
        center(
            ui,
            x,
            395.,
            if self.share_clipboard {
                "两端都开启时，共享新复制的文字和图片。"
            } else {
                "本机已关闭剪贴板共享。"
            },
            13.,
            BLUE,
        );
        if l.sent {
            center(ui, x, 437., "等待对方确认…", 16., GREEN);
        } else if button(
            ui,
            rect(x - 121., 415., 242., 41.),
            "配对码一致，允许连接",
            BLUE,
        ) {
            #[cfg(windows)]
            self.extension.prepare();
            let l = self.link.as_mut().unwrap();
            l.approve();
            if l.paired() {
                self.begin(ui.ctx());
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
        center(ui, x, 288., "Mac 在 Windows 的哪一侧？", 16., INK);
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
                rect(x - 211. + 108. * i as f32, 310., 98., 37.),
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
                Activity::Driving if english() => {
                    format!("Using {PEER}. Move back across the edge to return.")
                }
                Activity::Receiving if english() => {
                    format!("Using the keyboard and mouse from {PEER}")
                }
                Activity::Driving => format!("正在使用 {PEER}，沿原路移回即可返回"),
                Activity::Receiving => format!("{PEER} 的键鼠正在这里使用"),
            };
            center(ui, x, 380., live, 16., INK);
            if s.windows.len() > 1 {
                let sent = s.windows.iter().filter(|v| v.outgoing).count();
                let received = s.windows.len() - sent;
                center(
                    ui,
                    x,
                    404.,
                    format!(
                        "{}  {sent}     ·     {}  {received}",
                        tr("已移出"),
                        tr("已移入")
                    ),
                    14.,
                    BLUE,
                );
            } else if !self.layout.options.enabled && s.windows.is_empty() {
                center(ui, x, 404., "窗口传送已关闭，键鼠仍可跨屏使用。", 14., GRAY);
            } else if MAC && !self.screen {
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
            } else if let Some(row) = s.windows.first() {
                let state = if row.minimized {
                    "已最小化"
                } else if row.outgoing {
                    "已移出"
                } else {
                    "已移入"
                };
                center(
                    ui,
                    x,
                    404.,
                    format!("{}   {}", tr(state), trim(&row.title, 30)),
                    14.,
                    BLUE,
                );
            } else {
                center(
                    ui,
                    x,
                    405.,
                    if let Some(r) = s.display.filter(|_| english()) {
                        format!(
                            "{} × {}   ·   Drag a title bar across. Press Esc to return.",
                            r.w, r.h
                        )
                    } else if let Some(r) = s.display {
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
        if s.windows.len() > 1 {
            if button(
                ui,
                rect(x - 167., 450., 183., 38.),
                &format!("{}  ({})", tr("窗口管理"), s.windows.len()),
                BLUE,
            ) {
                self.page = Page::Windows;
            }
            if button(ui, rect(x + 26., 450., 141., 38.), "断开连接", RED) {
                self.disconnect("已断开连接。");
            }
            return;
        }
        let row = s.windows.first();
        let count = match row {
            None => 1,
            Some(w) if w.outgoing => 2,
            _ => 4,
        };
        let step = ((w - 40.) / count as f32).min(136.);
        let mut left = x - count as f32 * step / 2. + 5.;
        if let Some(row) = row {
            for (label, action) in settings::actions(row) {
                if button(ui, rect(left, 450., step - 10., 38.), label, INK) {
                    self.command(Command::Window(row.id, action));
                }
                left += step;
            }
        }
        if button(ui, rect(left, 450., step - 10., 38.), "断开连接", RED) {
            self.disconnect("已断开连接。");
        }
    }
}
