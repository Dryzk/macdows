//! Device-local language and shared preferences use different storage paths.
use super::*;
use session::{WindowAction, service::WindowInfo};

pub(super) fn actions(
    row: &WindowInfo,
) -> impl DoubleEndedIterator<Item = (&'static str, WindowAction)> {
    let show = if row.minimized {
        "恢复窗口"
    } else {
        "显示窗口"
    };
    let zoom = if row.zoomed && !row.minimized {
        "还原大小"
    } else {
        "最大化"
    };
    [
        row.outgoing.then_some(("取回窗口", WindowAction::Recall)),
        (!row.outgoing).then_some((show, WindowAction::Reveal)),
        (!row.outgoing).then_some((zoom, WindowAction::Zoom)),
        (!row.outgoing).then_some(("送回窗口", WindowAction::Return)),
    ]
    .into_iter()
    .flatten()
}

use icons::Icon;

fn row(ui: &Ui, w: f32, y: f32, name: &str, icon: Icon, separator: bool) {
    if separator {
        ui.painter()
            .hline(44. ..=w - 44., y - 26., Stroke::new(1.0f32, BORDER));
    }
    icons::draw(ui, pos2(56., y), icon, BLUE, 19.);
    label(ui, 76., y, name, 15., INK);
}

fn toggle(ui: &mut Ui, w: f32, y: f32, label: &str, selected: &mut bool) {
    let r = rect(w - 90., y - 12., 44., 24.);
    let response = action(ui, r.expand(5.), label);
    if response.clicked() {
        *selected = !*selected;
    }
    let t = ui
        .ctx()
        .animate_bool_with_time(response.id, *selected, 0.12);
    let p = ui.painter();
    let fill = if *selected {
        BLUE
    } else {
        C::from_rgb(182, 189, 207)
    };
    p.rect_filled(
        r,
        12,
        if response.hovered() {
            fill.gamma_multiply(0.89)
        } else {
            fill
        },
    );
    let at = pos2(r.left() + 12. + 20. * t, y);
    p.circle_filled(at + vec2(0., 1.), 9., C::from_black_alpha(20));
    p.circle_filled(at, 9., C::WHITE);
    if *selected {
        icons::draw(ui, at, Icon::Check, BLUE, 11.);
    }
}

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    w: f32,
    y: f32,
    title: &str,
    selected: &mut T,
    options: &[(T, &str)],
) {
    let width = (w - 303.).min(378.);
    let track = rect(w - 45. - width, y - 17.5, width, 35.);
    ui.painter()
        .rect_filled(track, 10, C::from_rgb(241, 243, 249));
    let step = (width - 6.) / options.len() as f32;
    for (i, (value, name)) in options.iter().enumerate() {
        let r = rect(track.left() + 3. + step * i as f32, y - 14.5, step, 29.);
        let res = action(ui, r, (title, i));
        if res.clicked() {
            *selected = *value;
        }
        let on = *selected == *value;
        let p = ui.painter();
        if on {
            p.rect_filled(r.translate(vec2(0., 1.)), 8, C::from_black_alpha(12));
            p.rect_filled(r, 8, C::WHITE);
            p.rect_stroke(r, 8, Stroke::new(1.0f32, BORDER), egui::StrokeKind::Inside);
        } else if res.hovered() {
            p.rect_filled(r, 8, PALE);
        }
        center(
            ui,
            r.center().x,
            y,
            name,
            14.,
            if on || res.hovered() { BLUE } else { GRAY },
        );
    }
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui, w: f32) {
        let mut language = self.language;
        let mut options = self.layout.options;
        let mut share = self.share_clipboard;
        label(
            ui,
            32.,
            84.,
            if english() {
                "On this device"
            } else {
                "仅本机"
            },
            14.,
            GRAY,
        );
        panel(
            ui,
            rect(26., 101., w - 52., if MAC { 137. } else { 161. }),
            16,
            C::WHITE,
        );
        row(ui, w, 126., "语言", Icon::Language, false);
        choices(
            ui,
            w,
            126.,
            "语言",
            &mut language,
            &[
                (Language::System, "跟随系统"),
                (Language::Chinese, "简体中文"),
                (Language::English, "English"),
            ],
        );
        row(ui, w, 176., "剪贴板共享", Icon::Clipboard, true);
        toggle(ui, w, 178., "剪贴板共享", &mut share);
        let hint = if !share {
            "此设备不会发送或接收剪贴板内容。"
        } else if self.status.as_ref().is_some_and(|s| !s.sharing) {
            "已在本机开启，等待另一台电脑开启。"
        } else {
            "双向共享新复制的文字和图片。复制敏感信息前请关闭。"
        };
        label(ui, 76., 197., hint, 13., GRAY);
        #[cfg(windows)]
        {
            use extension::Adapter;
            row(ui, w, 238., "虚拟显示器", Icon::Monitor, true);
            if button(ui, rect(w - 152., 222., 106., 32.), "重新检测", INK) {
                self.extension.refresh();
            }
            let driver = if self.status.as_ref().is_some_and(|s| s.display.is_some()) {
                Adapter::Active
            } else {
                self.extension.adapter
            };
            let color = match driver {
                Adapter::Available | Adapter::Active => GREEN,
                Adapter::Unknown | Adapter::Inactive => RED,
                _ => GRAY,
            };
            ui.painter().circle_filled(pos2(239., 238.), 4., color);
            label(ui, 251., 238., driver.label(), 14., color);
        }
        label(
            ui,
            32.,
            282.,
            if english() {
                "Shared between computers"
            } else {
                "两台电脑同步"
            },
            14.,
            GRAY,
        );
        panel(ui, rect(26., 300., w - 52., 138.), 16, C::WHITE);
        row(ui, w, 322., "窗口传送", Icon::Window, false);
        toggle(ui, w, 322., "窗口传送", &mut options.enabled);
        const LIMITS: [(u8, &str); wire::MAX_WINDOWS] =
            [(1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6")];
        row(ui, w, 368., "每个方向的窗口上限", Icon::Layers, true);
        choices(
            ui,
            w,
            368.,
            "每个方向的窗口上限",
            &mut options.limit,
            &LIMITS,
        );
        row(ui, w, 415., "画面帧率上限", Icon::Speed, true);
        choices(
            ui,
            w,
            415.,
            "画面帧率上限",
            &mut options.fps,
            &[(30, "30 fps"), (45, "45 fps"), (60, "60 fps")],
        );
        if button(ui, rect(28., 457., 155., 36.), "恢复默认设置", INK) {
            options = Default::default();
            language = Language::System;
            share = true;
        }
        text(
            ui,
            pos2(w - 32., 475.),
            Align2::RIGHT_CENTER,
            if english() {
                "Changes are saved automatically"
            } else {
                "更改自动保存"
            },
            13.,
            GRAY,
        );
        if self.language != language {
            self.language = language;
            if !language.save() {
                self.note("语言设置未能保存。");
            }
            ui.ctx().request_repaint();
        }
        self.set_sharing(share);
        self.set_options(options);
    }

    pub(super) fn window_page(&self, ui: &mut Ui, w: f32, h: f32) {
        let Some(status) = self.status.as_ref() else {
            return;
        };
        label(ui, 34., 93., "窗口管理", 23., INK);
        if status.windows.is_empty() {
            center(ui, w / 2., 260., "当前没有跨屏窗口", 16., GRAY);
            return;
        }
        let bounds = rect(28., 125., w - 56., h - 194.);
        ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for row in &status.windows {
                        ui.push_id(row.id, |ui| {
                            let (area, _) = ui.allocate_exact_size(
                                vec2(ui.available_width() - 12., 65.),
                                egui::Sense::hover(),
                            );
                            let mut x = area.right();
                            let y = area.center().y;
                            for (label, cmd) in actions(row).rev() {
                                x -= 98.;
                                if button(ui, rect(x, y - 17., 92., 34.), label, INK) {
                                    self.command(Command::Window(row.id, cmd));
                                }
                            }
                            let direction = if row.outgoing {
                                tr("已移出")
                            } else {
                                tr("已移入")
                            };
                            let state = if row.minimized {
                                format!("   ·   {}", tr("已最小化"))
                            } else {
                                String::new()
                            };
                            label(
                                ui,
                                area.left() + 5.,
                                y - 12.,
                                format!("{direction}   #{id}{state}", id = row.id),
                                13.,
                                BLUE,
                            );
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                row.title.clone(),
                                Font::proportional(16.),
                                INK,
                            );
                            job.wrap.max_width = x - area.left() - 16.;
                            job.wrap.max_rows = 1;
                            let title = ui.painter().layout_job(job);
                            ui.painter()
                                .galley(pos2(area.left() + 5., y + 1.), title, INK);
                            ui.painter().hline(
                                area.x_range(),
                                area.bottom(),
                                Stroke::new(1.0f32, BORDER),
                            );
                        });
                    }
                });
        });
    }
}
