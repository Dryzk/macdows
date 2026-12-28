<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<h1 align="center">Macdows</h1>
<p align="center"><strong>Windows and Mac, side by side. Drag app windows both ways.</strong></p>

<p align="center">
  <img src="docs/media/walkthrough.gif" width="100%" alt="Animated demo. Field notes moves from Windows to Mac, Studio moves from Mac to Windows, then text is copied between the two windows." />
</p>

<p align="center">
  <strong>Windows x64 &nbsp; × &nbsp; macOS 14+ on Apple silicon</strong><br>
  Preview 0.7.0 &nbsp; · &nbsp; Build 31 &nbsp; · &nbsp; <a href="LICENSE">MIT</a>
</p>
<p align="center">
  <a href="#get-started">Get started</a> &nbsp; · &nbsp;
  <a href="#virtual-displays">Virtual displays</a> &nbsp; · &nbsp;
  <a href="#pair-the-computers">Pairing</a> &nbsp; · &nbsp;
  <a href="#everyday-controls">Controls</a> &nbsp; · &nbsp;
  <a href="https://github.com/Dryzk/macdows/commits/main/">History</a>
</p>

Drag File Explorer onto your Mac or move Finder to Windows. Each app keeps running on its original computer. Use either keyboard and the input method follows the window.

Share your keyboard and mouse over the local network. Copy text or a screenshot on one computer and paste it on the other.

> **We recommend [ZakoVDD for Windows](#virtual-displays).** Its virtual display lets more Windows apps respond to clicks, scrolling and typing on your Mac. macOS needs no extra driver.

## Get started

Install stable **Rust** and **Cargo** with [rustup](https://rust-lang.org/tools/install/) on both computers. Build each client on the system where it will run.

| Platform | Native tools | Instructions |
| --- | --- | --- |
| Windows x64 | Visual Studio Build Tools with **Desktop development with C++**, MSVC and the Windows SDK | [Windows build guide](docs/DEVELOPMENT.md#windows) |
| macOS | Install Apple Command Line Tools with `xcode-select --install` | [Mac build guide](docs/DEVELOPMENT.md#macos) |

### Get the source

Use [Git](https://git-scm.com/downloads) to get the same revision on both computers. Check the commit IDs and tool versions.

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
rustc --version
cargo --version
```

You can also [download the source ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip), extract it on both computers and open a terminal in the folder containing `Cargo.toml`.

### Windows

Build and launch the client in PowerShell.

```powershell
.\packaging\windows.ps1
.\dist\Macdows.exe
```

### macOS

Build the app in Terminal and reveal the ZIP in Finder. Unzip it, move `Macdows.app` to Applications and open it.

```sh
bash packaging/macos.sh
open -R dist/Macdows-macOS-arm64.zip
```

[Build troubleshooting](docs/DEVELOPMENT.md#troubleshooting) · [Mac signing and updates](docs/DEVELOPMENT.md#signing-and-updates)

### Virtual displays

ZakoVDD lets Windows create a temporary display for the windows you move to your Mac.

1. In Macdows on Windows, open **Settings → Virtual display → Check again**. If you see **ZakoVDD installed · Ready**, go straight to pairing.
2. If you see **ZakoVDD not detected**, [download the driver](https://github.com/qiin2333/zako-vdd/releases/latest), follow the [installation guide](https://github.com/qiin2333/zako-vdd#安装步骤) and check again. Installation requires administrator access and adds the driver certificate to the trusted root store.
3. Pair with one active display on Windows. Approve the prompt to create a temporary display. Macdows removes it when you disconnect.

You can skip the driver if you only want to share your keyboard, mouse and clipboard.

### Pair the computers

1. Connect both computers to the same local network. On the Mac, allow Local Network and Accessibility. Enable Screen Recording to share Mac windows.
2. Choose where the Mac sits relative to Windows, matching your screen layout.
3. On Windows, select the Mac or enter the address shown on it. Compare all four code groups and approve the connection on both computers if they match.
4. Drag a window by its title bar across the shared edge. Release it and keep working. Move the pointer back across the edge or press **Esc** to return.

## Everyday controls

| Action | How |
| --- | --- |
| Keep Macdows running in the background | Click **×** on the dashboard. Reopen it from the Windows tray or Mac menu bar. |
| Bring every window home | Choose **Return all windows** in the tray or menu bar. The connection stays open. |
| Close one shared window | Click the window’s own close button to send a close request to the original app. |
| Paste a screenshot | Capture with **Win + Shift + S** or **Control + Shift + Command + 4**, then paste on the other computer. |
| Adjust window count and frame rate | In **Settings**, choose 1–6 windows per direction (default 3) and 30, 45 or 60 fps. |
| End a session | **Disconnect** returns the windows. **Quit Macdows** also closes the client. |

Pairing lets each computer control the other. Clipboard sharing is on by default. Switch it off on either device to pause syncing. The interface follows the system language, with English and Simplified Chinese available on each device.

<details>
<summary>Network, clipboard and compatibility</summary>

- Discovery uses UDP 45967. Encrypted sessions use TCP 45967. Both computers confirm each connection.
- The clipboard syncs newly copied plain text up to 1 MiB and still images up to 16 megapixels and 20 MiB encoded. Items copied while paused stay local. Synced items replace the current clipboard and may appear in system history.
- Windows needs an idle driver and one active screen to create a virtual display. When unavailable, Windows apps use compatibility mode. Some apps may ignore input in this mode.
- Macdows uses a temporary software display on macOS. Some display and input features use private macOS APIs. Protected video, elevated windows and exclusive full-screen apps may not work across screens.

</details>

## Acknowledgments

Thanks to [qiin2333](https://github.com/qiin2333) and the [ZakoVDD](https://github.com/qiin2333/zako-vdd) contributors for the Windows virtual display driver.

## License

Macdows is available under the [MIT License](LICENSE).

[Build and test notes](docs/DEVELOPMENT.md) · [Client architecture](apps/macdows/ARCHITECTURE.md) · [Report a problem](https://github.com/Dryzk/macdows/issues)
