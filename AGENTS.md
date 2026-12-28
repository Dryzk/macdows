# Working on Macdows

Macdows shares windows, input and clipboard data between Windows and macOS over a local network. A shared app keeps running on its **source** computer. The **viewer** presents that window on the other computer. Either computer can own the physical keyboard or pointer.

Start with [the architecture guide](apps/macdows/ARCHITECTURE.md) for event flows and [the development guide](docs/DEVELOPMENT.md) for toolchains, signing and test fixtures. Run commands from the workspace root.

## Where to make a change

| Area | Start here |
| --- | --- |
| Screen edges, coordinate mapping and key codes | [macdows-core](crates/macdows-core/src/lib.rs). Keep this crate platform independent and free of unsafe code. |
| Dashboard, settings, language and tray actions | [app](apps/macdows/src/app/mod.rs) and [UI](apps/macdows/src/app/ui). Keep native menus and dashboard actions consistent. |
| Pointer ownership, focus and text composition | [session](apps/macdows/src/session) and [IME routing](apps/macdows/src/session/ime.rs). Trace both the physical input device and the viewer. |
| Window identity, drag, resize and recovery | [window registry](apps/macdows/src/session/windows.rs) and [transfer lifecycle](apps/macdows/src/session/transfer). |
| Pairing, message order, frames and clipboard | [wire](apps/macdows/src/wire), [media](apps/macdows/src/media) and [clipboard](apps/macdows/src/clipboard). |
| OS integration | [platform](apps/macdows/src/platform), [Rust bindings](apps/macdows/src/native/mod.rs), [C interface](apps/macdows/src/native/native.h), [Win32](apps/macdows/src/native/windows) and [AppKit](apps/macdows/src/native/macos). |

## Editing conventions

- Inspect the working tree first. Preserve unrelated edits and keep changes in the module that owns the behavior.
- Write code comments in English. Explain ordering, ownership, coordinate spaces and native lifetimes where they affect correctness.
- Keep the Rust declarations, C header and native implementations aligned. Check [build.rs](apps/macdows/build.rs) when adding native files. Format native changes with clang-format 19 and the repository's [.clang-format](.clang-format).
- Provide English and Simplified Chinese for user-facing strings. Language follows the system by default and stays local to each device. Keep the two READMEs and development guides in sync when their instructions change.

## Behavior to preserve

- **Input.** One gesture has one owner. Route a press and its release to the same target exactly once. Verify the actual hit before dispatching native input. A missed hit must never click the desktop. Hover and scroll must preserve editing focus.
- **Typing.** The computer displaying the window owns IME composition, regardless of which keyboard is used. Keep the candidate panel aligned with the caret after resizing, scrolling and line breaks. Deliver committed text once.
- **Window state.** Route events and frames by transfer ID. Show the first frame before parking the source. Resize the real window. Minimize preserves the transfer and viewer geometry. Close requests a normal application close and respects cancellation. Lowering the window limit affects future transfers only.
- **Recovery.** Closing the dashboard hides it when the tray or menu bar is available. Returning all windows keeps the session connected. On disconnect or quit, release held input and restore windows before removing temporary displays. Only manage displays owned by the session.
- **Streaming.** Capture only the selected window and verified related surfaces, including menus. Keep [decoder state](apps/macdows/src/wire/frames.rs) per transfer and [video credits](apps/macdows/src/wire/feedback.rs) ordered per connection. Reconstruct dependent frames before skipping presentation. Keep queues bounded and input independent of redraws and encoding.
- **Pairing.** Require approval on both computers before sharing. For incompatible wire changes, update the discovery and handshake versions together in [wire/mod.rs](apps/macdows/src/wire/mod.rs). Check message encoding, motion handling and peer compatibility on both platforms.
- **Clipboard.** Sync only while both sides enable sharing. Start each activation at the current OS revision so paused items stay local. Preserve size limits, private-format exclusions and echo suppression.

## Validate the change

Use stable Rust with edition 2024 support. Build Windows x64 with MSVC and the Windows SDK. Build macOS on Apple silicon with Apple's command line tools. Use the committed lockfile.

Start with the smallest relevant test. For a session regression, add a case to the [two-endpoint fixture](apps/macdows/src/session/tests) and run the affected module. For example, this exercises multi-window behavior without controlling the desktop.

```sh
cargo test --release --locked -p macdows session::tests::multiple
```

For client changes, run the workspace checks on the affected platforms.

```sh
cargo fmt --all --check
cargo test --release --workspace --all-features --locked
cargo clippy --release --workspace --all-targets --all-features --locked -- -D warnings
```

| Change | Additional checks |
| --- | --- |
| Windows native code | Run `.\apps\macdows\examples\desktop\windows-tests.ps1` in an x64 Visual Studio Developer PowerShell. |
| macOS native code | Run `sh apps/macdows/examples/desktop/mac-tests.sh` on the Mac. |
| Dashboard, tray or transport | Follow the [isolated probes and paired checks](docs/DEVELOPMENT.md#regression-checks). Select ignored tests by name. Some open real windows or require a second machine. |
| Documentation only | Verify links, paths and commands against the checkout. Run `git diff --check` and check staged changes with `git diff --cached --check`. |

For interactive tests, use disposable windows and non-sensitive samples. Coordinate focus changes and display tests with the user. Keep pairing confirmation and system permission prompts under user control.

- Test Windows to Mac and Mac to Windows. Switch between two shared windows using each computer's input devices. Check hover, right-click menus, scrolling and IME composition.
- Verify resize, minimize, one-click restore, close, return and disconnect. Check that no window remains stranded on a temporary display.
- Report which platforms and checks ran, what passed and what remains unverified. Distinguish model tests from paired desktop tests.

## Website

Serve [website/](website) over local HTTP. With Python 3 installed, run `python3 -m http.server 8000 --bind 127.0.0.1 --directory website`. Use `python` if that is the Python 3 launcher on the host.

- Check `?lang=en` and `?lang=zh` at desktop and mobile widths. Drag the demo in both directions. Each display clips its own window and shadow at the inner bezel. Keep the demo independent of the visitor's real clipboard.
- Keep asset URLs relative so they work under `/macdows/`. [GitHub Pages](.github/workflows/pages.yml) publishes on relevant pushes to main, release events and manual runs. [The download resolver](.github/pages.cjs) rewrites `website/index.html` in place. Test it in a disposable copy.

## Packaging and publishing

| Host | Local package | Distribution |
| --- | --- | --- |
| Windows x64 | `.\packaging\windows.ps1` | `pwsh -File packaging/windows-installer.ps1` builds [Setup and the portable ZIP](docs/DEVELOPMENT.md#windows-installer-and-portable-zip). |
| macOS arm64 | `bash packaging/macos.sh` | `bash packaging/macos.sh --dmg` builds the [disk image](docs/DEVELOPMENT.md#mac-disk-image). |

- Package both clients from the same revision. Match the [workspace version](Cargo.toml) to `CFBundleShortVersionString` in [Info.plist](packaging/Info.plist). The numeric `CFBundleVersion` supplies the build number for both platforms. Keep the Mac signing identity outside the repository.
- Use `--diagnostics` on the packaged executable to check version, permissions and Windows adapter status. Keep ZakoVDD optional. Preserve existing adapters and skip driver installation when detection is inconclusive.
- For a `vX.Y.Z` release, verify Windows Setup, the portable ZIP, the Apple silicon DMG and `SHA256SUMS.txt` against the filenames expected by the website. Build both packages before replacing either installed client. Return shared windows, disconnect and quit from the tray or menu bar before an upgrade.
- Before publishing, verify the destination remote, branch and outgoing history. A development checkout may have a different history from the public repository. Keep private history, signing material, device identifiers, local paths, pairing codes, window contents and clipboard data out of public commits, logs and screenshots. Keep generated builds in `target/` and `dist/`.
