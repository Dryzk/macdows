//! Draw the real pages at minimum size, without starting discovery or pairing.
use super::*;
use session::service::WindowInfo;

fn dashboard() -> App {
    let layout = Layout {
        mac: Edge::Left,
        revision: 0,
        options: Default::default(),
    };
    let mut status = Status::new(layout);
    status.ready = true;
    status.peer_video = true;
    status.windows = (1..=12)
        .map(|id| WindowInfo {
            id,
            title: "Window with a very long title ".repeat(6),
            outgoing: id % 2 == 0,
            minimized: id % 3 == 1,
            zoomed: id % 4 == 1,
        })
        .collect();
    App {
        share_clipboard: true,
        #[cfg(windows)]
        missing: None,
        #[cfg(windows)]
        extension: extension::ScreenLease::new(),
        page: Page::Home,
        language: Language::System,
        discovery: std::sync::mpsc::channel().1,
        found: vec![],
        addr: String::new(),
        local: "192.0.2.101".into(),
        incoming: None,
        pending: None,
        link: None,
        msg: String::new(),
        notice: Instant::now(),
        service: None,
        status: Some(status),
        layout,
        access: false,
        screen: false,
        checked: Instant::now(),
    }
}

#[test]
fn translated_labels_fit_at_minimum_size() {
    let ctx = egui::Context::default();
    style(&ctx);
    let mut app = dashboard();
    let screen = rect(0., 0., 660., 568.);
    for lang in [Language::English, Language::Chinese] {
        app.language = lang;
        lang.apply();
        for (page, expected) in [
            (Page::Home, "设置"),
            (Page::Settings, "剪贴板共享"),
            (Page::Settings, "画面帧率上限"),
            (Page::Windows, "窗口管理"),
        ] {
            app.page = page;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| app.draw(ctx),
            );
            let mut found = false;
            let mut labels = Vec::new();
            for item in &output.shapes {
                let egui::Shape::Text(t) = &item.shape else {
                    continue;
                };
                let label = t.galley.text();
                let r = t.galley.rect.translate(t.pos.to_vec2());
                found |= label == tr(expected);
                if !item.clip_rect.intersects(r) {
                    continue;
                }
                assert!(
                    r.left() >= 0. && r.right() <= screen.right(),
                    "{label} at {r:?}"
                );
                if page != Page::Home {
                    for &(prev, other) in &labels {
                        assert!(
                            !r.shrink(1.).intersects(prev),
                            "overlapping labels {label} and {other}"
                        );
                    }
                    labels.push((r, label));
                }
            }
            assert!(found, "missing {}", tr(expected));
        }
    }
}
