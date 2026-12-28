# Building and testing Macdows

[Overview](../README.md) · [简体中文](DEVELOPMENT.zh-CN.md) · [Architecture](../apps/macdows/ARCHITECTURE.md)

## Matched builds

Use the same revision on both machines. Rust edition 2024 and a current stable compiler are required. The workspace version and [app bundle version](../packaging/Info.plist) must agree. The build scripts also check the Windows file version.

| Target | Prerequisites | Packaging command |
| --- | --- | --- |
| x86-64 Windows | Rust MSVC target, MSVC C++ toolchain, Windows SDK | `.\packaging\windows.ps1` |
| Apple silicon, macOS 14 or later | Rust and Apple command line tools | `bash packaging/macos.sh` |

Build from the repository root. The Windows package is a portable executable. The Mac script verifies the signature and creates a ZIP file. Both write to `dist/`. For an upgrade, choose **Quit Macdows** on each device and replace both clients in place.

Mac packaging uses a signing identity specified by `MACDOWS_SIGN_IDENTITY` or a local fingerprint in `~/Library/Developer/Macdows/signing-identity`. Without either, the development build receives an ad-hoc signature. Keep signing keys out of the repository. See [Apple's guide to code identity](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/).

## Regression checks

```sh
cargo fmt --all --check
cargo test --release --workspace --all-features --locked
cargo clippy --release --workspace --all-targets --all-features --locked -- -D warnings
```

Run `.\apps\macdows\examples\desktop\windows-tests.ps1` in the x64 Visual Studio developer PowerShell or `sh apps/macdows/examples/desktop/mac-tests.sh` on macOS. The native models replace interactive inputs. The Windows suite covers display detection, layout changes, window recovery, pointer routing, clipboard formats and menu ownership.

### Isolated desktop tests

Run these from an unlocked desktop while other clients are closed. They are excluded from regular builds. The tray test opens a temporary dashboard, hides it, reopens settings and the home screen, then exits through the menu. It never starts discovery or clipboard sharing.

```sh
cargo run --release --locked -p macdows --bin macdows --features desktop-test -- --tray-probe
```

On Windows, replace the final argument with `--dashboard-probe` for idle and forced repaint checks. This reports sampled frame counts and near-black or near-white frames for its own test window. Use `--diagnostics` with a normal build to get platform readiness, including the Windows adapter check.

### Paired checks

On a trusted network, compare both pairing codes before accepting. Use disposable documents. Test transfers in both directions with each pointing device. Verify that clicking the dashboard close button leaves both windows interactive, returning all windows keeps the session alive, and quitting releases temporary displays. Test clipboard pause and resume with distinct non-sensitive samples.

The ignored `lan_roundtrip` test exchanges synthetic images and movement messages on port 45969. First build tests on both machines. Run `cargo test --release --locked lan_roundtrip -- --ignored --nocapture` on the Mac, then run it on Windows with `MACDOWS_TEST_IP` set to the test Mac's LAN address. Use the same optional `MACDOWS_TEST_RETINA` or `MACDOWS_TEST_COMPLEX` setting on both. The timing excludes physical device and display latency.

## Reporting a problem

Include the version, platform, direction of transfer, input device and steps to reproduce. Remove pairing codes, device addresses, account and machine names, local paths, window titles and clipboard contents from anything you share.
