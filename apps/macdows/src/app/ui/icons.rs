//! Stroke icons use logical points, so they stay crisp on both desktops.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Settings,
    Back,
    Link,
    Unlink,
    Shield,
    Window,
    Restore,
    Find,
    Left,
    Right,
    Up,
    Down,
    Language,
    Clipboard,
    Speed,
    Layers,
    Reset,
    Monitor,
    Check,
}

pub(super) fn action(label: &str) -> Option<Icon> {
    Some(match label {
        "设置" => Icon::Settings,
        "返回" => Icon::Back,
        "找回屏外窗口" => Icon::Find,
        "断开连接" => Icon::Unlink,
        "发起配对" => Icon::Link,
        "配对码一致，允许连接" => Icon::Shield,
        "恢复默认设置" => Icon::Reset,
        "左边" => Icon::Left,
        "右边" => Icon::Right,
        "上方" => Icon::Up,
        "下方" => Icon::Down,
        "取回窗口" | "送回窗口" | "恢复窗口" => Icon::Restore,
        "显示窗口" | "最大化" | "还原大小" => Icon::Window,
        _ if label.starts_with(tr("窗口管理")) => Icon::Layers,
        _ => return None,
    })
}

pub(super) fn draw(ui: &Ui, at: Pos2, icon: Icon, color: C, size: f32) {
    let p = ui.painter();
    let s = size / 20.;
    let point = |x: f32, y: f32| at + vec2(x - 10., y - 10.) * s;
    let stroke = Stroke::new((1.65 * s).max(1.28), color);
    let line = |path: &[(f32, f32)]| {
        p.add(egui::Shape::line(
            path.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };
    let circle = |x, y, r: f32| {
        p.circle_stroke(point(x, y), s * r, stroke);
    };
    let square = |x, y, w: f32, h: f32| {
        p.rect_stroke(
            Rect::from_min_size(point(x, y), vec2(w, h) * s),
            2,
            stroke,
            egui::StrokeKind::Middle,
        );
    };
    use Icon::*;
    match icon {
        Settings => {
            let mut pts = vec![];
            for i in 0..8 {
                for (d, r) in [
                    (-0.39, 6.4),
                    (-0.24, 6.7),
                    (-0.14, 8.6),
                    (0.14, 8.6),
                    (0.24, 6.7),
                ] {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4 + d;
                    pts.push(at + vec2(a.cos(), a.sin()) * s * r);
                }
            }
            p.add(egui::Shape::closed_line(pts, stroke));
            circle(10., 10., 2.55);
        }
        Find => {
            circle(8.3, 8.3, 5.8);
            line(&[(12.6, 12.6), (18., 18.)]);
        }
        Link | Unlink => {
            line(&[
                (6., 9.),
                (3., 12.),
                (2.6, 14.4),
                (3.7, 16.6),
                (6., 17.5),
                (8., 17.),
                (11., 14.),
            ]);
            line(&[
                (9., 6.),
                (12., 3.),
                (14.4, 2.6),
                (16.6, 3.7),
                (17.5, 6.),
                (17., 8.),
                (14., 11.),
            ]);
            if matches!(icon, Link) {
                line(&[(6.8, 13.2), (13.2, 6.8)]);
            } else {
                line(&[(3., 3.), (6.5, 6.5)]);
                line(&[(13.5, 13.5), (17., 17.)]);
            }
        }
        Shield => {
            line(&[
                (10., 1.5),
                (17., 4.),
                (16.5, 11.),
                (14.6, 14.7),
                (10., 18.),
                (5.4, 14.7),
                (3.5, 11.),
                (3., 4.),
                (10., 1.5),
            ]);
            line(&[(6.7, 9.2), (9., 11.6), (13.4, 7.1)]);
        }
        Language => {
            circle(10., 10., 8.);
            line(&[(2., 10.), (18., 10.)]);
            for a in [-1., 1.] {
                line(&[
                    (10., 2.),
                    (10. + 2.3 * a, 5.),
                    (10. + 3.2 * a, 10.),
                    (10. + 2.3 * a, 15.),
                    (10., 18.),
                ]);
            }
        }
        Window | Monitor => {
            square(2., 3., 16., 12.);
            if matches!(icon, Monitor) {
                line(&[(10., 15.), (10., 18.)]);
                line(&[(6., 18.), (14., 18.)]);
            } else {
                line(&[(2., 6.8), (18., 6.8)]);
            }
        }
        Clipboard => {
            line(&[
                (6., 4.),
                (3.4, 4.),
                (3.4, 17.),
                (4.4, 18.),
                (15.6, 18.),
                (16.6, 17.),
                (16.6, 4.),
                (14., 4.),
            ]);
            square(6.5, 1.8, 7., 4.);
            line(&[(6.5, 10.), (13.5, 10.)]);
            line(&[(6.5, 13.5), (11., 13.5)]);
        }
        Speed => {
            circle(10., 11., 7.4);
            line(&[(10., 11.), (14.5, 7.)]);
            line(&[(7., 1.5), (13., 1.5)]);
        }
        Layers => {
            line(&[(2., 6.), (10., 2.), (18., 6.), (10., 10.), (2., 6.)]);
            for y in [10., 14.] {
                line(&[(2., y), (10., y + 4.), (18., y)]);
            }
        }
        Restore | Reset => {
            line(&[(2.8, 3.), (2.8, 8.), (7.8, 8.)]);
            line(&[
                (3., 8.),
                (5., 4.8),
                (9.5, 2.8),
                (14., 3.9),
                (17., 7.),
                (17.4, 11.5),
                (15., 15.8),
                (10., 17.4),
                (5.7, 16.),
                (3., 13.),
            ]);
        }
        Check => line(&[(2., 10.), (7.4, 15.), (17.5, 4.7)]),
        Left | Right | Up | Down | Back => {
            let d = match icon {
                Left | Back => vec2(-1., 0.),
                Right => vec2(1., 0.),
                Up => vec2(0., -1.),
                _ => vec2(0., 1.),
            };
            let tip = at + d * 7. * s;
            p.line_segment([at - d * 7. * s, tip], stroke);
            for dy in [-5., 5.] {
                p.line_segment([tip, tip + (-d * 5. + vec2(-d.y, d.x) * dy) * s], stroke);
            }
        }
    }
}
