//! A synthetic 32-bit menu with transparent margins and a translucent shadow.
//! All surfaces and test pixels belong to the test process.
use super::*;
use windows_sys::Win32::{
    Foundation::{POINT, SIZE},
    Graphics::Gdi::*,
};

pub(super) const SHOW: u32 = WM_APP + 191;

pub(super) const DISMISS: u32 = WM_APP + 192;

pub(super) unsafe fn show(owner: HWND, slot: Rect) -> HWND {
    unsafe {
        let style = WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW;
        let item = CreateWindowExW(
            style,
            windows_sys::w!("STATIC"),
            windows_sys::w!(""),
            WS_POPUP,
            0,
            0,
            336,
            230,
            owner,
            null_mut(),
            null_mut(),
            std::ptr::null(),
        );
        assert!(!item.is_null());
        let memory = CreateCompatibleDC(null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 336,
                biHeight: -230,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw = null_mut();
        let bitmap = CreateDIBSection(memory, &info, DIB_RGB_COLORS, &mut raw, null_mut(), 0);
        assert!(!memory.is_null() && !bitmap.is_null() && !raw.is_null());
        let old = SelectObject(memory, bitmap);
        let pixels = std::slice::from_raw_parts_mut(raw.cast::<u32>(), 336 * 230);
        for (i, p) in pixels.iter_mut().enumerate() {
            let (x, y) = (i % 336, i / 336);
            let edge = x.min(335 - x).min(y.min(229 - y));
            *p = match edge {
                0..=11 => 0,
                12..=23 => 0x60000000,
                24..=35 => 0x80103040,
                36..=47 => 0xff000000,
                _ => 0xff1e448c,
            };
        }
        let origin = POINT {
            x: slot.x + 100 + 128,
            y: slot.y + 120 + 104,
        };
        let size = SIZE { cx: 336, cy: 230 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let painted = UpdateLayeredWindow(
            item,
            null_mut(),
            &origin,
            &size,
            memory,
            &POINT::default(),
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(memory, old);
        DeleteObject(bitmap);
        DeleteDC(memory);
        assert_ne!(painted, 0);
        ShowWindow(item, SW_SHOWNOACTIVATE);
        item
    }
}

#[test]
#[ignore = "briefly opens an isolated translucent menu fixture"]
fn transparent_menu_edges() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    const WHITE_RECT: u32 = 6;
    let panel = Panel::create(
        Rect::default(),
        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        WS_POPUP | WHITE_RECT,
    );
    assert_eq!(unsafe { md_test_popup_owner(panel.src) }, 1);
    // Tearing down the final apartment and re-opening capture must also
    // work in a fresh worker for the very next window.
    for _ in 0..2 {
        let src = panel.src;
        thread::spawn(move || exercise(src)).join().unwrap();
    }
}

fn exercise(src: Source) {
    let hwnd = src.window as usize as HWND;
    let mut camera = Camera::new(src).unwrap();
    let sample = |frame: &Shot<'_>| {
        assert!(frame.w >= 600 && frame.h >= 400);
        [5, 17, 29, 41, 80]
            .map(|i: usize| frame.bytes[(104 + 90) * frame.stride + (128 + i) * 4 + 1])
    };
    let mut clean = [0; 5];
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(280) {
        if let Some(frame) = camera.next_frame().unwrap() {
            clean = sample(&frame);
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(clean.iter().all(|&c| c >= 220));
    assert_ne!(unsafe { PostMessageW(hwnd, SHOW, 0, 0) }, 0);
    let mut valid = 0;
    let mut invalid = 0;
    let mut last = [0u8; 5];
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(460) {
        if let Some(frame) = camera.next_frame().unwrap() {
            let test = sample(&frame);
            if test[4].abs_diff(clean[4]) > 15 {
                last = test;
                if test[0].abs_diff(clean[0]) <= 2
                    && test[1].abs_diff(159) <= 8
                    && test[2].abs_diff(175) <= 8
                    && test[3] <= 2
                    && test[4].abs_diff(68) <= 6
                {
                    valid += 1;
                } else {
                    invalid += 1;
                }
            }
        }
        thread::sleep(Duration::from_millis(8));
    }
    eprintln!(
        "Translucent menu: background={clean:?}, edge/shadow/tint/black/center={last:?}, good={valid} bad={invalid}"
    );
    assert!(valid > 0 && invalid == 0);
    assert_ne!(unsafe { PostMessageW(hwnd, DISMISS, 0, 0) }, 0);
    let start = Instant::now();
    loop {
        if let Some(frame) = camera.next_frame().unwrap()
            && sample(&frame) == clean
            && unsafe { md_test_popup_state(camera.0) } & 6 == 0
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "shadow left behind"
        );
        thread::sleep(Duration::from_millis(8));
    }
}
