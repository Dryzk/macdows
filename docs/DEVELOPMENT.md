# Building and testing Macdows

[Overview](../README.md) · [简体中文](DEVELOPMENT.zh-CN.md) · [Architecture](../apps/macdows/ARCHITECTURE.md)

## Before you build

Build on **each** computer. The client uses Rust for the session and UI, C++ for Win32 integration and Objective-C for AppKit. Each platform needs its own native SDK. A working virtual display driver is optional for the Windows build.

[Windows](#windows) · [macOS](#macos) · [Signing and updates](#signing-and-updates) · [Troubleshooting](#troubleshooting) · [Checks](#regression-checks)

### Source and matching versions

Get the same source on both computers. With [Git](https://git-scm.com/downloads) installed, run the following in a writable folder. On a fresh Mac, install the Apple command line tools in the [macOS section](#macos) first.

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
```

Compare the commit IDs before building. If GitHub is reachable on only one device, copy a single [source ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip) to both machines and extract it. For a ZIP, skip the Git commands. Run all subsequent commands from the folder containing `Cargo.toml`, `Cargo.lock` and `packaging/`.

The workspace uses **Rust edition 2024**. Install a current stable Rust toolchain on each machine. Both packaging scripts run Cargo with `--locked`. Keep the supplied lockfile. Cargo downloads missing dependencies during the first build.

## Windows

1. Install [Visual Studio Build Tools or Visual Studio](https://learn.microsoft.com/en-us/cpp/build/vscpp-step-0-installation) with the **Desktop development with C++** workload. In the installation details, enable the **MSVC x64/x86 build tools** and a current **Windows SDK**. The SDK supplies the resource compiler for the app icon and version information. If Visual Studio is already installed, choose **Modify** in Visual Studio Installer.
2. Open [Install Rust](https://rust-lang.org/tools/install/), download **rustup-init.exe (x64)** and run it. Use the stable MSVC toolchain. Rustup installs `rustc` and `cargo`. If you already have rustup, update with `rustup update stable` if needed.
3. Open a **new PowerShell** in the source folder and check the tools.

```powershell
rustup show active-toolchain
rustc -vV
cargo --version
```

Look for `host: x86_64-pc-windows-msvc`. If the host ends in `gnu`, run these two commands in this checkout to select MSVC for the project.

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup override set stable-x86_64-pc-windows-msvc
```

4. [Package Windows](../packaging/windows.ps1) in that same PowerShell window.

```powershell
.\packaging\windows.ps1
(Get-Item .\dist\Macdows.exe).VersionInfo | Select-Object ProductVersion, FileVersion
```

The script builds a release executable with the static C runtime, verifies the version and copies it to `dist\Macdows.exe`. Run `.\dist\Macdows.exe`. Open **Settings → Virtual display → Check again** to inspect the optional adapter without creating a display.

### Windows installer and portable ZIP

Install PowerShell 7, Node.js and Inno Setup 6.5 or later alongside MSVC. Run `pwsh -File packaging/windows-installer.ps1`. The script verifies pinned downloads, checks the driver payload and builds a bilingual installer and a portable ZIP in `dist/`. Compiling the installer does not install the driver.

The installer checks registered hardware IDs, including disabled and disconnected adapters. Only a confirmed absence enables the optional install. Silent installation always skips it. Uninstalling Macdows preserves the shared driver and its certificate.

## macOS

1. Use an Apple silicon Mac running macOS 14 or later. In Terminal, install [Apple's command line tools](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools/) if needed. Complete the system installer before continuing.

```sh
xcode-select --install
```

2. Verify the native tools. Expect `arm64`, a Clang path and a macOS SDK version. The packaging script also uses the system tools `sips`, `iconutil`, `codesign` and `ditto`.

```sh
uname -m
xcrun --find clang
xcrun --sdk macosx --show-sdk-version
```

3. Install Rust using the [official rustup instructions](https://rust-lang.org/tools/install/). If Rust is already managed by rustup, skip installation and run `rustup update stable` if needed.

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

4. Reopen Terminal, return to the source folder and verify that `rustc -vV` reports `host: aarch64-apple-darwin`.

```sh
rustup show active-toolchain
rustc -vV
cargo --version
```

5. [Package macOS](../packaging/macos.sh) and check the archive.

```sh
bash packaging/macos.sh
unzip -tq dist/Macdows-macOS-arm64.zip
open -R dist/Macdows-macOS-arm64.zip
```

The script signs the app, reopens the ZIP, verifies the signature and compares the packaged executable. The ZIP is the final output. Extract it, move `Macdows.app` to Applications and open it there. Approve Local Network and Accessibility. Enable Screen Recording for sharing Mac windows. Compare the version and build number in both dashboards before [pairing](../README.md#pair-the-computers).

### Mac disk image

With Node.js and Python 3.12 available, run these commands from the repository root.

```sh
mkdir -p target
python3.12 -m venv target/dmg-env
source target/dmg-env/bin/activate
python -m pip install dmgbuild==1.6.7
bash packaging/macos.sh --dmg
```

The script embeds dependency notices before signing and checks the app again on the mounted, read-only DMG. Use the versioned DMG in `dist/` for distribution.

## Signing and updates

The [workspace version](../Cargo.toml) and [Mac bundle version](../packaging/Info.plist) must agree. The build number comes from the plist. For a local smoke test, `cargo run --locked --release -p macdows` starts the development executable. Use the packaged app when granting macOS permissions.

Mac packaging uses the identity named by `MACDOWS_SIGN_IDENTITY` first, then a signing identity fingerprint in `~/Library/Developer/Macdows/signing-identity`. If neither is configured, the script uses an ad-hoc signature for local development. No personal signing identity is needed for that build. Use a stable identity for upgrades and keep signing keys out of Git. See [Apple's code identity guide](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/).

To upgrade, return any transferred windows, then choose **Quit Macdows** in the Windows tray and the Mac menu bar. Clicking **×** keeps the client running. Replace both clients at their existing paths and relaunch.

## Troubleshooting

| Symptom | First check |
| --- | --- |
| `cargo` or `rustc` is missing | Reopen the shell after installing rustup. Check that `%USERPROFILE%\.cargo\bin` on Windows or `~/.cargo/bin` on Mac is on PATH. |
| Rust cannot parse edition 2024 or rejects a dependency | Run `rustup update stable` and inspect `rustup show active-toolchain` in the checkout for a stale override. |
| `link.exe`, `cl.exe`, `rc.exe` or Windows headers are missing | Check the [MSVC prerequisites](https://rust-lang.github.io/rustup/installation/windows-msvc.html), C++ tools and SDK in Visual Studio Installer. Retry from an x64 Developer PowerShell. |
| The Windows script cannot copy or locate the EXE | Fully quit Macdows. Use the default Cargo target directory for this script and check that `CARGO_TARGET_DIR` is unset. |
| `xcrun` cannot locate Clang or the SDK | Run `xcode-select -p` and complete the Apple command line tools installation. If `uname -m` says `x86_64`, reopen Terminal natively on Apple silicon. |
| Mac permissions repeatedly reset | Give permissions to the installed app at a stable path. Ad-hoc builds may prompt again after replacement. |
| Clients cannot pair | Check the version and build on both dashboards. Allow local traffic on UDP and TCP 45967. Try the address shown on the Mac. |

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
