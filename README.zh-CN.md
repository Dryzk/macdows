<p align="center">
  <a href="https://dryzk.github.io/macdows/?lang=zh">官网与交互演示</a> · <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<h1 align="center">Macdows</h1>
<p align="center"><strong>像用双屏一样，在 Windows 和 Mac 之间来回拖动窗口。</strong></p>

<p align="center">
  <img src="docs/media/walkthrough-zh.gif" width="100%" alt="动画演示。把 Windows 的灵感笔记拖到 Mac，把 Mac 的画室拖到 Windows，再跨屏复制粘贴。" />
</p>

<p align="center">
  <strong>Windows x64 &nbsp; × &nbsp; Apple 芯片 Mac，macOS 14 及以上</strong><br>
  预览版 0.7.0 &nbsp; · &nbsp; 第 31 版 &nbsp; · &nbsp; <a href="LICENSE">MIT</a>
</p>
<p align="center">
  <a href="#快速开始">下载客户端</a> &nbsp; · &nbsp;
  <a href="#虚拟显示器">虚拟显示器</a> &nbsp; · &nbsp;
  <a href="#配对使用">配对使用</a> &nbsp; · &nbsp;
  <a href="#日常操作">日常操作</a> &nbsp; · &nbsp;
  <a href="https://github.com/Dryzk/macdows/commits/main/">开发历程</a>
</p>

把 Windows 的文件资源管理器拖到 Mac，或者把 Mac 的访达拖到 Windows。应用留在原电脑上运行，窗口拖到哪边，就用哪边的输入法。

两台电脑通过局域网共享键鼠和剪贴板，文字和截图都能跨设备复制粘贴。

> **推荐在 Windows 上安装 [ZakoVDD 虚拟显示器驱动](#虚拟显示器)。** 这样，更多 Windows 应用能在 Mac 上正常响应点击、滚动和键盘输入。Mac 端无需额外驱动。

## 快速开始

| 下载 | 安装方式 |
| --- | --- |
| [Windows x64 安装版](https://github.com/Dryzk/macdows/releases/download/v0.7.0/Macdows-0.7.0-Windows-x64-Setup.exe) | 运行安装程序，可选装 ZakoVDD。已安装驱动时自动跳过。 |
| [macOS 版 · Apple 芯片](https://github.com/Dryzk/macdows/releases/download/v0.7.0/Macdows-0.7.0-macOS-arm64.dmg) | 打开 DMG，把 Macdows 拖入「应用程序」。支持 macOS 14 及以上。 |
| [Windows x64 便携版](https://github.com/Dryzk/macdows/releases/download/v0.7.0/Macdows-0.7.0-Windows-x64-Portable.zip) | 解压后打开 `Macdows.exe`，保留现有驱动配置。 |

两端安装同一版本后，即可[配对使用](#配对使用)。签名说明、首次打开方法和校验值见[发布页](https://github.com/Dryzk/macdows/releases/tag/v0.7.0)。

<details>
<summary>使用 Rust 从源码构建</summary>

在两台电脑上用 [rustup](https://rust-lang.org/tools/install/) 安装稳定版 **Rust** 和 **Cargo**，再分别构建对应的客户端。

| 平台 | 开发工具 | 详细步骤 |
| --- | --- | --- |
| Windows x64 | Visual Studio Build Tools，勾选「使用 C++ 的桌面开发」、MSVC 和 Windows SDK | [Windows 构建指南](docs/DEVELOPMENT.zh-CN.md#windows) |
| macOS | 在终端运行 `xcode-select --install` 安装 Apple 命令行工具 | [Mac 构建指南](docs/DEVELOPMENT.zh-CN.md#macos) |

### 获取源码

在两台电脑上用 [Git](https://git-scm.com/downloads) 获取同一版源码，核对提交号和工具版本。

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
rustc --version
cargo --version
```

也可以[下载源码 ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip)，在两台电脑上分别解压，进入包含 `Cargo.toml` 的目录。

### Windows

在 PowerShell 中构建并启动客户端。

```powershell
.\packaging\windows.ps1
.\dist\Macdows.exe
```

### macOS

在终端中打包，访达会选中生成的 ZIP。解压后将 `Macdows.app` 移入「应用程序」并打开。

```sh
bash packaging/macos.sh
open -R dist/Macdows-macOS-arm64.zip
```

[构建排错](docs/DEVELOPMENT.zh-CN.md#构建排错) · [Mac 签名和升级](docs/DEVELOPMENT.zh-CN.md#签名和升级)

</details>

### 虚拟显示器

ZakoVDD 让 Windows 在连接期间创建一块临时扩展屏，放置你拖到 Mac 的窗口。

1. Windows 安装程序提供「安装 ZakoVDD」选项时，勾选即可。驱动使用测试证书，请在 Windows 向导中核对后决定是否加入本机受信任的根证书列表。也可以[手动安装](https://github.com/qiin2333/zako-vdd#安装步骤)。
2. 在 Windows 端打开 Macdows，点击 **设置 → 虚拟显示器 → 重新检测**，确认显示「已安装，可用」。
3. 配对时让 Windows 保持一块活动屏幕，按系统提示允许创建临时扩展屏。断开连接后，Macdows 会移除这块屏幕。

如果只需共享键鼠和剪贴板，可以跳过驱动安装。

### 配对使用

1. 两台电脑接入同一局域网。在 Mac 上允许本地网络和辅助功能。要把 Mac 窗口拖到 Windows，再开启屏幕录制权限。
2. 按实际摆放选择 Mac 在 Windows 的左、右、上或下方。
3. 在 Windows 选择发现的 Mac，或输入 Mac 端显示的地址。核对四组配对码，确认一致后在两端接受连接。
4. 按住窗口标题栏拖过屏幕边缘，松手后就能继续操作。把鼠标移回来或按 **Esc** 回到本机。

## 日常操作

| 操作 | 方法 |
| --- | --- |
| 让 Macdows 在后台运行 | 点主窗口的 **×**。从 Windows 托盘或 Mac 菜单栏重新打开。 |
| 取回所有窗口 | 从托盘或菜单栏选「全部窗口归位」，两台电脑保持连接。 |
| 关闭一个跨屏窗口 | 点该窗口自己的关闭按钮，原应用会收到关闭请求。 |
| 传送截图 | 用截图工具将图片复制到剪贴板，就能在另一台电脑上粘贴。 |
| 调整窗口数量和帧率 | 在「设置」中选择每个方向 1–6 个窗口，默认 3 个。帧率可选 30、45 或 60 fps。 |
| 结束使用 | 「断开连接」让窗口归位。「退出 Macdows」同时关闭客户端。 |

配对后双方可以互相操作。剪贴板共享默认开启，在任一端关闭即可暂停同步。界面默认跟随系统，两端可独立选择中文或英文。

<details>
<summary>连接、剪贴板与兼容性</summary>

- 局域网发现使用 UDP 45967，加密连接使用 TCP 45967。每次连接都需要两端确认。
- 剪贴板同步新复制的纯文字和静态图片。文字上限为 1 MiB，图片上限为 1677 万像素、编码后 20 MiB。同步内容会替换当前剪贴板，也可能保留在系统历史中。暂停期间的内容不会补发。
- Windows 的虚拟显示器需要空闲的驱动和一块活动屏幕。驱动不可用时，Windows 窗口使用兼容模式，部分应用可能无法响应输入。
- Mac 使用系统临时显示器。部分显示和输入功能依赖非公开的 macOS 接口。受保护的视频、提权窗口和独占全屏应用可能无法跨屏操作。

</details>

## 致谢

感谢 [qiin2333](https://github.com/qiin2333) 和 [ZakoVDD](https://github.com/qiin2333/zako-vdd) 的贡献者为 Windows 提供虚拟显示器驱动。

## 开源协议

Macdows 采用 [MIT 协议](LICENSE)。

[开发与测试](docs/DEVELOPMENT.zh-CN.md) · [客户端架构](apps/macdows/ARCHITECTURE.md) · [反馈问题](https://github.com/Dryzk/macdows/issues)
