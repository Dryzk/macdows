//! Uses a real, disposable editor owned by this executable.
use super::*;
use std::time::{Duration, Instant};
#[path = "../examples/desktop/editor.rs"]
mod editor;
use editor::{Fixture, pump};
#[test]
#[ignore = "creates a temporary test editor on the interactive desktop"]
fn parked_editor() {
    let app = Fixture::new();
    let src = app.src;
    let screen = screen();
    let rect = src.geometry().unwrap();
    eprintln!("Display {screen:?}, editor {rect:?}");
    let mut cam = Camera::new(src).expect("no WGC camera");
    let first = app
        .snapshot(&mut cam, Duration::from_secs(2))
        .expect("no initial capture");
    eprintln!("initial {} bytes", first.len());
    assert!(src.place(rect, Placement::Park));
    pump();
    let away = src.geometry().unwrap();
    eprintln!("parked {away:?}");
    assert!(away.x >= screen.w);
    let p = Point::new(51, 106);
    let mut recent = first;
    for _ in 0..4 {
        if let Some(frame) = app.snapshot(&mut cam, Duration::from_millis(50)) {
            recent = frame;
        }
    }
    assert!(src.target(p, BUTTON, 0, 1, 1, ""));
    assert!(src.target(p, BUTTON, 0, 0, 0, ""));
    pump();
    assert!(src.target(p, TEXT, 0, 0, 0, "Test 012345 · 窗口可编辑"));
    pump();
    eprintln!("typed {:?}", app.text());
    assert_eq!(app.text(), "Test 012345 · 窗口可编辑");
    let start = Instant::now();
    let changes = loop {
        let after = app
            .snapshot(&mut cam, Duration::from_millis(250))
            .expect("no updates while parked");
        let changes = recent
            .iter()
            .zip(after.iter())
            .filter(|(a, b)| a != b)
            .count();
        if changes > 100 {
            break changes;
        }
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "frozen while parked"
        );
    };
    eprintln!("changed bytes = {changes} after {:?}", start.elapsed());
    assert!(src.geometry().unwrap().x >= screen.w);
    let moved = rect.at(97, 107);
    assert!(src.place(moved, Placement::Follow));
    pump();
    let restored = src.geometry().unwrap();
    assert!(
        restored.origin().distance(moved.origin()) < 4,
        "restored to {restored:?}"
    );
}
