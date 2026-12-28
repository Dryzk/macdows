<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <img src="docs/media/walkthrough.gif" width="100%" alt="Macdows demo. A Windows notebook moves to the Mac. A Mac design app moves to Windows. Text is copied between the two windows." />
</p>

<p align="center">
  <strong>Windows x64 &nbsp; × &nbsp; macOS 14+ on Apple silicon</strong><br>
  Preview 0.7.0 &nbsp; · &nbsp; Build 31 &nbsp; · &nbsp; Rust, Win32 and AppKit &nbsp; · &nbsp; <a href="LICENSE">MIT</a>
</p>
<p align="center">
  <a href="#get-started">Get started</a> &nbsp; · &nbsp;
  <a href="#everyday-controls">Controls</a> &nbsp; · &nbsp;
  <a href="#virtual-displays">Virtual displays</a> &nbsp; · &nbsp;
  <a href="apps/macdows/ARCHITECTURE.md">Architecture</a> &nbsp; · &nbsp;
  <a href="https://github.com/Dryzk/macdows/commits/main/">History</a>
</p>

# Macdows

Drag a Windows app onto your Mac and keep working with the trackpad. Move a Mac app to Windows and type with your Windows keyboard. Each app keeps running on its original computer. Macdows streams the window over your local network and sends your input back to it.

The illustrated demo moves **Field notes from Windows to Mac** and **Studio from Mac to Windows**, then copies the collection name between them.

## Get started

**Building from source requires [Rust](https://rust-lang.org/tools/install/) on both computers.** Install the stable toolchain with rustup. It includes the Rust compiler and Cargo. The finished clients run without development tools.

| Build on | Native tools | Detailed instructions |
| --- | --- | --- |
| Windows x64 | Visual Studio Build Tools with **Desktop development with C++**, MSVC x64/x86 tools and the Windows SDK | [Windows setup and build](docs/DEVELOPMENT.md#windows) |
| macOS 14+ on Apple silicon | Apple Command Line Tools, installed with `xcode-select --install` | [Mac setup and build](docs/DEVELOPMENT.md#macos) |

### Get the source

Run these commands on each computer after installing [Git](https://git-scm.com/downloads) and the tools above. Alternatively, [download one source ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip), extract it on both machines and open each folder containing `Cargo.toml`.

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
rustc --version
cargo --version
```

The two Git revisions should match. Each computer builds its own client. The first build downloads dependencies.

### Windows

In PowerShell, build the portable client and run it once the script prints **Built**.

```powershell
.\packaging\windows.ps1
.\dist\Macdows.exe
```

### macOS

In Terminal, build the app and reveal the verified ZIP in Finder. Unzip it, move `Macdows.app` to Applications and open it.

```sh
bash packaging/macos.sh
open -R dist/Macdows-macOS-arm64.zip
```

[Build troubleshooting](docs/DEVELOPMENT.md#troubleshooting) · [Mac signing and updates](docs/DEVELOPMENT.md#signing-and-updates)

### Pair the computers

1. **Open both clients** on a trusted LAN. On the Mac, grant Local Network and Accessibility when prompted. Screen Recording is needed to send Mac windows.
2. **Arrange the screens.** Choose where the Mac sits relative to Windows. Both clients use the same arrangement.
3. **Pair from Windows.** Select the discovered Mac or enter the address shown on the Mac. Compare all four code groups on both screens. Approve only if they match and you trust the other device.
4. **Try a blank window.** Drag its title bar through the shared edge and let go. Click inside, type, then drag it back. Move the pointer back across the edge or press **Esc** to regain local control.

> Both computers can send input after pairing. Clipboard sharing starts on by default. Turn it off on either device before copying passwords or other sensitive material.

## Everyday controls

| You want to… | Do this |
| --- | --- |
| Keep working with the dashboard closed | Click its **×**. On Windows, left-click the notification icon to reopen or right-click for actions. On macOS, use the overlapping rectangles in the menu bar. |
| End a session | Choose **Disconnect** to keep the app running, or **Quit Macdows** to exit. Both try to return transferred windows first. |
| Bring every window home | Choose **Return all windows** from the tray or menu bar. The connection stays open. Closing an individual transferred window asks the original app to close it. |
| Type in another language | Click the text field. The computer displaying the window handles composition, even with the other computer's keyboard. |
| Paste a screenshot | Copy with **Win + Shift + S** or **Control + Shift + Command + 4**, then paste on the other computer. Only newly copied plain text and static images sync. |
| Reduce traffic | In **Settings**, lower the cap from 60 to 45 or 30 fps. Set a limit of 1–6 windows per direction. The default is 3. Lowering it keeps existing windows open. |

Interface language and clipboard consent are local. Screen placement, window transfer, window limits and frame rate are shared. The app follows the system language by default and supports English and Simplified Chinese.

## Virtual displays

**Windows** · Open **Settings → Virtual display → Check again**. The check reads local adapter and display state without changing your desktop. Macdows can use an existing, idle [ZakoVDD](https://github.com/qiin2333/zako-vdd) adapter with one active screen. Confirm the Windows elevation prompt at pairing time to create a temporary display. Avoid running another stream on that driver concurrently.

| Status | What to do |
| --- | --- |
| Ready / in use by Macdows | Pair to request a temporary display, or keep working if it is already active. |
| Busy / multiple screens | Stop the other virtual display session or use a single active screen, then check again. |
| Missing / inactive / unknown | Keyboards, pointers and the clipboard still work. Windows window transfers fall back to compatibility mode. Some apps reject background input. |

Macdows works independently of Sunshine and its installation folder. It never installs a driver or changes certificate trust. If the adapter is already listed as ready, you can skip installation. Otherwise, review [ZakoVDD’s installation and certificate requirements](https://github.com/qiin2333/zako-vdd#readme) before deciding whether to install it.

**Mac** creates a temporary software display without an extra driver. Some macOS display and input APIs are private and may change with OS updates.

## Privacy and limits

- Discovery uses UDP 45967. The Mac listens for encrypted TCP sessions on the same port. Pairing requires confirmation on both computers for each session. No cloud account is needed.
- Sharing requires both clipboard switches. Disabled content is never queued for later. Synced content replaces the local clipboard and may remain in OS history. The limits are 1 MiB of UTF-8 text, 16 megapixels and 20 MiB per encoded image.
- Files, rich text, audio, protected video, privileged windows and exclusive full-screen apps are outside the preview's scope. Separate dialogs and oversized menus may be clipped. If an app appears stuck, return it to its original screen.
- Keep the Mac app at the same path with the same signing identity across builds. Ad-hoc builds may require new permissions.

## Acknowledgments

Thanks to [qiin2333](https://github.com/qiin2333) and the [ZakoVDD contributors](https://github.com/qiin2333/zako-vdd) for the Windows virtual display driver. Its interface lets Macdows place a Windows app on a temporary extended desktop while you use it on your Mac. The driver is optional and distributed separately.

## License

Macdows is available under the [MIT License](LICENSE). Third-party projects retain their own licenses.

[Build and test notes](docs/DEVELOPMENT.md) · [Client architecture](apps/macdows/ARCHITECTURE.md) · [Report a problem](https://github.com/Dryzk/macdows/issues)
