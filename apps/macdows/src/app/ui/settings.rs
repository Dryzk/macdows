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

fn section(ui: &Ui, w: f32, y: f32, title: &str) {
    label(ui, 36., y, title, 14., GRAY);
    ui.painter().line_segment(
        [pos2(36., y + 19.), pos2(w - 36., y + 19.)],
        Stroke::new(1.0f32, BORDER),
    );
}

fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    w: f32,
    y: f32,
    title: &str,
    selected: &mut T,
    options: &[(T, &str)],
) {
    label(ui, 36., y, title, 16., INK);
    let width = (w - 277.).min(388.);
    let step = (width + 6.) / options.len() as f32;
    for (i, (value, name)) in options.iter().enumerate() {
        let r = rect(w - 36. - width + step * i as f32, y - 18., step - 6., 36.);
        if button(ui, r, name, if *selected == *value { BLUE } else { INK }) {
            *selected = *value;
        }
    }
}

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui, w: f32) {
        let mut language = self.language;
        let mut options = self.layout.options;
        section(
            ui,
            w,
            94.,
            if english() {
                "On this device"
            } else {
                "仅本机"
            },
        );
        choices(
            ui,
            w,
            150.,
            "语言",
            &mut language,
            &[
                (Language::System, "跟随系统"),
                (Language::Chinese, "简体中文"),
                (Language::English, "English"),
            ],
        );
        section(
            ui,
            w,
            210.,
            if english() {
                "Shared between computers"
            } else {
                "两台电脑同步"
            },
        );
        choices(
            ui,
            w,
            265.,
            "窗口传送",
            &mut options.enabled,
            &[(true, "允许拖动"), (false, "仅共享键鼠")],
        );
        const LIMITS: [(u8, &str); wire::MAX_WINDOWS] =
            [(1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6")];
        choices(
            ui,
            w,
            321.,
            "每个方向的窗口上限",
            &mut options.limit,
            &LIMITS,
        );
        choices(
            ui,
            w,
            377.,
            "画面帧率上限",
            &mut options.fps,
            &[(30, "30 fps"), (45, "45 fps"), (60, "60 fps")],
        );
        label(
            ui,
            36.,
            425.,
            if english() {
                "Limits apply to new transfers. Shared windows stay open."
            } else {
                "调整传送开关或上限只影响新传送，已经移出的窗口会保留。"
            },
            14.,
            GRAY,
        );
        if button(ui, rect(36., 456., 148., 36.), "恢复默认设置", INK) {
            options = Default::default();
            language = Language::System;
        }
        text(
            ui,
            pos2(w - 36., 474.),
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
        if options != self.layout.options {
            self.layout = layout::update(self.layout, self.layout.mac);
            self.layout.options = options;
            self.publish_settings();
        }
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
