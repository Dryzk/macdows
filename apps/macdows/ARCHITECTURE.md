# Macdows client

Start at [main.rs](src/main.rs). The dashboard and the desktop session run independently so a slow redraw cannot delay keyboard or pointer delivery. Shared geometry lives in [macdows-core](../../crates/macdows-core/src).

## Finding a change

| Area | Entry point | What it owns |
| --- | --- | --- |
| Startup and pairing | [app](src/app/mod.rs) | Device discovery, consent, layout and the dashboard |
| Device control | [session](src/session/mod.rs) | Pointer ownership, pressed keys, focus and disconnect handling |
| Window transfer | [session/transfer](src/session/transfer/mod.rs) | Source, viewer, drag, resize, minimize and recovery |
| Peer connection | [wire](src/wire/mod.rs) | Discovery, pairing, ordered control messages, video and acknowledgements |
| Clipboard | [worker](src/clipboard/mod.rs) and [records](src/wire/clipboard.rs) | Local consent, revisions, image conversion and bounded transfers |
| Image updates | [media](src/media/mod.rs) | Pixel comparisons, encoding, reconstruction and bounds checks |
| Desktop adapter | [platform](src/platform/mod.rs) | The Desktop interface, capture workers and recovery |
| Native interface | [native](src/native/mod.rs) | Rust bindings and the [shared C header](src/native/native.h) |
| Operating systems | [Windows](src/native/windows) and [macOS](src/native/macos) | Window placement, display leases, capture, rendering and input |

## Dashboard rendering

The Windows dashboard presents opaque frames through a synchronized DirectX 12 swap chain. It retries startup with OpenGL if wgpu initialization fails. This choice does not change the D3D11 capture and viewer paths or the Mac renderer.

Discovery and session workers publish changed state before requesting a repaint. The Mac listener queues a request before waking the dashboard, including when it is hidden. Permission polling runs only while the dashboard is visible.

The [tray](src/app/tray.rs) queues native actions on the UI thread. Closing the dashboard hides only its own window when an icon is available. Menu actions share settings with the dashboard, and returning all windows keeps the display lease and connection alive. Quitting stops the worker and restores the desktop before the display lease ends. On Windows, a hidden window needs an explicit event to drain actions and handle disconnects.

The dashboard reads shared, immutable session snapshots. Local pointer sampling backs off only if there are no transfers or gestures, the pointer is stationary and the seam is far away. Incoming packets and commands wake the worker directly.

On Windows, run `cargo run --release -p macdows --features desktop-test --bin macdows -- --dashboard-probe` to check an isolated dashboard. The probe samples only its own window during idle and forced redraws, reports counts, then exits. Set `MACDOWS_TEST_GLOW=1` for the OpenGL comparison.

## Window identity and preferences

[windows.rs](src/session/windows.rs) routes each native event, dashboard action and transfer message by ID. A single gesture owns the pointer. Background updates temporarily select a sibling and then restore the original selection. Each endpoint keeps a separate pool of incoming and outgoing windows. A change in the transfer limit affects admission only. Shutdown drains both pools before releasing the display.

The [frame pool](src/wire/frames.rs) keeps a decoder and pending image per ID. Retiring an ID discards late packets from the independent media socket. All capture workers share the two transport credits. Native views use a token derived from the transfer ID, reserving 0 for the control panel and 1 for standalone tests.

The [settings page](src/app/ui/settings.rs) stores the [language](src/app/language.rs) in a device-local file. Screen arrangement, capacity, frame rate and transfer enablement use the same versioned layout on both endpoints. Protocol v12 requires both endpoints to upgrade.

## Clipboard sharing

Each endpoint stores its own default-on preference. After both approvals, a Ready message on the control socket allows the media writer to announce the local preference. Every toggle advances an epoch. A transfer is valid only for the current pair of enabled epochs. The clipboard worker takes a fresh OS revision as its baseline on activation. It reads only later changes, ignores file lists and recognized private formats, and checks the revision again before replacing the clipboard. A private format and the newly written OS revision prevent echoes.

Clipboard records use their own credits on the media socket. The writer coalesces notifications into one extra queue entry, leaving two for video. A newer item supersedes older fragments or a pending write. Logical revisions order concurrent changes, with a device bit for ties. Peers exchange bounded UTF-8 or PNG payloads. Receivers decode and rebuild PNG data before publishing it, with a DIBV5 alternative on Windows. Disconnect invalidates pending data. Native tests use a named AppKit pasteboard and a Windows memory model. The LAN test exercises bulk records alongside synthetic video and pointer traffic without accessing either system clipboard.

## Following a window across screens

1. [driver.rs](src/session/driver.rs) handles the local pointer crossing an edge. [guest.rs](src/session/guest.rs) applies incoming motion and detects when a local device takes over. [direct.rs](src/session/direct.rs) deals with a pointer returning to a window that originated on its own machine.
2. [drag.rs](src/session/transfer/drag.rs) checks for a real title drag. The source keeps the application and its local operating system identifiers. The peer gets an opaque transfer ID. The viewer shows the first frame before the source is parked.
3. [viewer.rs](src/session/transfer/viewer.rs) handles interaction on the receiving screen. [ime.rs](src/session/ime.rs) makes the displaying machine responsible for composition. [caret.rs](src/session/transfer/caret.rs) maps the insertion point into the viewer.
4. [state.rs](src/session/transfer/state.rs) coordinates source and viewer state. A minimize pauses capture and preserves the transfer. A close requests normal application shutdown, which the application can veto.
5. [lifecycle.rs](src/session/transfer/lifecycle.rs) ends the transfer. A temporary conceal during a drag keeps the panel alive. A final hide retires its AppKit panel and invalidates pending images. A new transfer starts with a fresh panel even if the previous one was in the Dock.

[Restore handling](src/session/transfer/wake.rs) keeps the last image available while a minimized application reopens. The source confirms the restored window only after checking its placement. An immediate interaction can wait on that viewer for up to 350 ms. A focus change, another minimize, closure, overflow or timeout discards the pending input.

## Windows backing windows

The Windows controller keeps browser and ordinary editor clicks on the projected path. Shell and WinUI surfaces require the real system pointer. [Direct input](src/session/direct.rs) checks the latest viewer rectangle and transfer ID, then [the controller](src/native/windows/surface.cpp) verifies the live display, source and physical hit. It confines the pointer to that source until an edge, occlusion, layout change or loss of ownership. Hover alone cannot end an edit. Each native press goes to the original exactly once. Only its focus request crosses the connection. A quick press that precedes viewer discovery can be completed on release by [the pointer adapter](src/native/windows/pointer.hpp).

Before releasing a relayed right button, the Mac rechecks the topmost viewer and sends its geometry ahead of the release. The Windows session validates that report against the active transfer, current pointer and auxiliary display. A successful deferred click can hand its existing cursor confinement to the session while a menu opens asynchronously. The application receives only one press and one release. Keyboard focus may move independently of pointer confinement. When a window ends, another viewer takes over or the source is obscured, the controller takes the cursor back.

[Menu capture](src/native/windows/popup_capture.hpp) tracks only verified secondary windows of the selected source. Each layer has its own staging resource and shares the owner's capture device. The compositor blends premultiplied Windows Graphics Capture pixels over a clean owner frame before encoding. A GDI fallback has no reliable alpha channel and is copied as opaque. Capture workers acquire WinRT factories for the lifetime of startup so a later worker can restart after the final apartment closes. A recent context click allows a bounded adjustment of a native menu that would otherwise extend beyond the captured window. The last clean source frame remains available while stationary, so dismissing a menu restores it without waiting for application damage. The desktop is never a capture fallback.

[Parking](src/native/windows/parking.hpp) uses the work area of the leased display to minimize source overlap without changing viewer coordinates. [Stacking](src/native/windows/stacking.hpp) can lower a covering transferred sibling behind the requested source. A successful queue operation does not guarantee a hit. The next check must confirm the actual window under the pointer before dispatch. A held gesture belongs to its original source.

The Windows adapter keeps one input route and compatibility worker per process and window pair. An explicit close can retire a hidden frame without restoring it. A minimize keeps the transfer alive. [Recovery](src/native/windows/recovery.hpp) checks both the active transfer set and the crash guard before it moves any stable, untracked replacement. Manual recovery revalidates the private display identity on the dashboard thread. [Native integration tests](src/native/stack_windows.rs) use blank fixture windows and do not inject input.

## Following a frame

The [capture worker](src/platform/capture.rs) waits for a free slot before sampling. The [encoder](src/media/encoder.rs) can reuse verified rows from a lossless base. It sends new pixels for any row that cannot be reused. A busy link can lower the quality of detailed motion previews. During idle time the encoder restores full detail in bands.

The [decoder](src/media/decoder.rs) applies updates in order. It acknowledges a frame after decoding. [feedback.rs](src/wire/feedback.rs) measures that interval on the sender and limits outstanding frames to two. Presentation can skip a frame only after reconstruction. The [Windows renderer](src/native/windows/renderer.hpp) needs a full upload when the previous frame was skipped or the bitmap was replaced.

The [macOS renderer](src/native/macos/image_detail.h) shows an immediate preview during a transfer or resize. Once the geometry settles, it keeps a consistent filter for all updates, including caret blinks and menu highlights. Each panel owns one active render and retains only the newest subsequent source. Layout changes, minimization and retirement invalidate outstanding work. The [offscreen test](examples/desktop/detail_model.m) checks actual pixel stability, separate window updates and restoration at native and scaled resolutions.

## Making changes

- Keep application strings localized and write source comments in English. Explain ownership, ordering and coordinate systems where a later change could easily break them.
- Format Rust with `cargo fmt --all`. Use clang-format 19 with the repository [configuration](../../.clang-format) for C++, Objective-C and their headers.
- Keep [protocol.rs](src/wire/protocol.rs), [motion.rs](src/wire/motion.rs) and the peer version in sync. Update both packages from the same commit.
- Exercise controller changes in [session/tests](src/session/tests). The shared fixture owns two desktop models. Native test programs live under [examples/desktop](examples/desktop). See the [test instructions](../../docs/DEVELOPMENT.md#regression-checks) for model, LAN and interactive checks.
