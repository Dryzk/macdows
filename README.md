<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <img src="docs/media/walkthrough.gif" width="100%" alt="Macdows demo. A window travels from Windows to macOS, accepts text, shares a selection with Windows, and returns." />
</p>

<p align="center">
  <strong>Windows x64 &nbsp; × &nbsp; macOS 14+ on Apple silicon</strong><br>
  Preview 0.7.0 &nbsp; · &nbsp; Build 31 &nbsp; · &nbsp; Rust, Win32 and AppKit
</p>
<p align="center">
  <a href="#get-started">Get started</a> &nbsp; · &nbsp;
  <a href="#everyday-controls">Controls</a> &nbsp; · &nbsp;
  <a href="#virtual-displays">Virtual displays</a> &nbsp; · &nbsp;
  <a href="apps/macdows/ARCHITECTURE.md">Architecture</a> &nbsp; · &nbsp;
  <a href="README.zh-CN.md">中文说明</a>
</p>

# Macdows

Drag a Windows app onto your Mac and keep working with the trackpad. Drag a Mac app back and type with your Windows keyboard. Each app keeps running on its original computer. Macdows streams the window over your local network and sends your input back to it.

The animation above is an illustrated walkthrough using fictional documents.

## Get started

**This repository is a source preview.** [Download the source](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip) or clone it on both computers. Build the same revision on each machine with a current stable Rust toolchain.

| Computer | Also install | Run from the repository root | Output |
| --- | --- | --- | --- |
| Windows x64 | MSVC C++ tools and Windows SDK | `.\packaging\windows.ps1` in PowerShell | `dist/Macdows.exe` |
| Apple silicon Mac | Xcode Command Line Tools | `bash packaging/macos.sh` | `dist/Macdows-macOS-arm64.zip` |

1. **Open both clients** on a trusted LAN. Unzip the Mac app and move it to Applications. Grant Local Network and Accessibility when prompted. Screen Recording is needed to send Mac windows.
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

Macdows does not install a driver, require Sunshine or change certificate trust. Review the upstream driver's signing and installation requirements before deciding to use it. **Mac** creates a temporary software display without an extra driver. Some macOS display and input APIs are private and may change with OS updates.

## Privacy and limits

- Discovery uses UDP 45967. The Mac listens for encrypted TCP sessions on the same port. Pairing requires confirmation on both computers for each session. No cloud account is needed.
- Sharing requires both clipboard switches. Disabled content is never queued for later. Synced content replaces the local clipboard and may remain in OS history. The limits are 1 MiB of UTF-8 text, 16 megapixels and 20 MiB per encoded image.
- Files, rich text, audio, protected video, privileged windows and exclusive full-screen apps are outside the preview's scope. Separate dialogs and oversized menus may be clipped. If an app appears stuck, return it to its original screen.
- Keep the Mac app at the same path with the same signing identity across builds. Ad-hoc builds may require new permissions.

[Build and test notes](docs/DEVELOPMENT.md) · [Client architecture](apps/macdows/ARCHITECTURE.md) · [Report a problem](https://github.com/Dryzk/macdows/issues)
