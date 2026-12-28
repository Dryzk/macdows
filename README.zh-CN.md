<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <img src="docs/media/walkthrough-zh.gif" width="100%" alt="Macdows 功能演示。Windows 笔记窗口拖到 Mac，Mac 画室窗口拖到 Windows，再在两者之间复制粘贴。" />
</p>

<p align="center">
  <strong>Windows x64 &nbsp; × &nbsp; Apple 芯片 Mac，macOS 14 及以上</strong><br>
  预览版 0.7.0 &nbsp; · &nbsp; 第 31 版 &nbsp; · &nbsp; Rust、Win32、AppKit &nbsp; · &nbsp; <a href="LICENSE">MIT</a>
</p>
<p align="center">
  <a href="#快速开始">快速开始</a> &nbsp; · &nbsp;
  <a href="#日常操作">日常操作</a> &nbsp; · &nbsp;
  <a href="#虚拟显示器">虚拟显示器</a> &nbsp; · &nbsp;
  <a href="docs/DEVELOPMENT.zh-CN.md">开发与测试</a> &nbsp; · &nbsp;
  <a href="https://github.com/Dryzk/macdows/commits/main/">开发历程</a>
</p>

# Macdows

把 Windows 窗口拖到 Mac，用触控板接着操作。也可以把 Mac 应用拖到 Windows，用台式机的键盘打字。应用和文件留在原电脑，Macdows 通过局域网传输窗口画面，把操作送回原应用。

动图中，先把 **Windows 的「灵感笔记」拖到 Mac**，再把 **Mac 的「画室」拖到 Windows**，最后把画集名称从笔记复制到画室。两个窗口均为演示绘制。

## 快速开始

**从源码构建时，两台电脑都需要安装 [Rust](https://rust-lang.org/tools/install/)。** 推荐通过 rustup 安装稳定版，其中包含 Rust 编译器和构建工具 Cargo。构建完成后，运行客户端无需安装开发工具。

| 构建平台 | 系统开发工具 | 详细步骤 |
| --- | --- | --- |
| Windows x64 | Visual Studio Build Tools，勾选「使用 C++ 的桌面开发」、MSVC x64/x86 工具和 Windows SDK | [Windows 环境安装与构建](docs/DEVELOPMENT.zh-CN.md#windows) |
| Apple 芯片 Mac，macOS 14 及以上 | 执行 `xcode-select --install` 安装 Apple 命令行工具 | [Mac 环境安装与构建](docs/DEVELOPMENT.zh-CN.md#macos) |

### 获取源码

安装 [Git](https://git-scm.com/downloads) 和上表中的工具后，在两台电脑上分别执行以下命令。也可以只[下载一次源码 ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip)，两端分别解压，在包含 `Cargo.toml` 的目录中打开终端，直接进入对应平台的构建步骤。

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
rustc --version
cargo --version
```

两台电脑的 Git 提交号应当一致。每台电脑只需构建本机客户端。首次构建需要联网下载依赖。

### Windows

在 PowerShell 中执行第一行，看到 **Built** 后再执行第二行，启动生成的便携版客户端。

```powershell
.\packaging\windows.ps1
.\dist\Macdows.exe
```

### macOS

在终端中运行打包脚本，再用第二行在访达中定位已验签的 ZIP。解压后将 `Macdows.app` 移入「应用程序」并打开。

```sh
bash packaging/macos.sh
open -R dist/Macdows-macOS-arm64.zip
```

[构建排错](docs/DEVELOPMENT.zh-CN.md#构建排错) · [Mac 签名和升级](docs/DEVELOPMENT.zh-CN.md#签名和升级)

### 配对使用

1. **打开两端客户端。** 接入同一可信局域网。Mac 端按提示允许本地网络和辅助功能。要把 Mac 窗口拖出去，还需允许录制屏幕。
2. **选择屏幕位置。** 按实际摆放，选择 Mac 在 Windows 的左、右、上或下方。两端会同步排列。
3. **从 Windows 发起配对。** 选择自动发现的 Mac，或输入 Mac 客户端显示的地址。核对两边的四组配对码，只在完全一致且信任对方时分别确认。
4. **试着拖一个空白窗口。** 按住标题栏穿过相邻边缘，松手后点进窗口打字，再拖回来。鼠标原路移回或按 **Esc** 即可回到本机。

> 配对后双方都可以操作对方桌面。剪贴板共享默认开启。复制密码、验证码等敏感内容前，请先在任一端关闭共享。

## 日常操作

| 想做什么 | 怎样操作 |
| --- | --- |
| 收起主窗口，继续跨屏 | 点主窗口的 **×**。Windows 左键点系统托盘图标恢复，右键打开菜单。Mac 点击菜单栏的双矩形图标。 |
| 结束连接或退出 | 「断开连接」保留客户端，「退出 Macdows」完全退出。两者都会先尝试把跨屏窗口放回原电脑。 |
| 一次找回所有窗口 | 从托盘或菜单栏选「全部窗口归位」，连接继续保留。单击跨屏应用自己的叉会请求原应用关闭窗口。 |
| 使用输入法 | 点击输入框。窗口显示在哪台电脑，就用哪台电脑的输入法，两边的键盘都可以用。 |
| 跨机粘贴截图 | Windows 用 **Win + Shift + S**，Mac 用 **Control + Shift + ⌘ + 4**，再到另一端粘贴。仅同步新复制的纯文字和静态图片。 |
| 降低性能和带宽开销 | 在「设置」中把帧率上限从 60 降到 45 或 30 fps。每个方向可同时传送 1 到 6 个窗口，默认 3 个。调低上限会保留现有窗口。 |

界面语言和剪贴板开关只影响本机。屏幕排列、窗口传送开关、窗口上限和帧率在两台电脑间同步。客户端语言默认跟随系统，可单独切换简体中文或英文。

## 虚拟显示器

**Windows** · 打开「设置 → 虚拟显示器 → 重新检测」。检测只读取显示适配器和屏幕状态，不会创建屏幕或更改系统设置。Windows 只有一块活动屏幕，且已有空闲的 [ZakoVDD](https://github.com/qiin2333/zako-vdd) 时，可在配对时确认管理员提示，接入临时扩展屏。不要同时启动依赖该驱动的其他串流。

| 检测结果 | 建议 |
| --- | --- |
| 已安装，可用 / Macdows 正在使用 | 可配对申请临时屏，或继续使用已接入的临时屏。 |
| 已占用 / 需要单屏 | 结束其他占用虚拟屏的串流，或只保留一块活动屏幕，再点「重新检测」。 |
| 未检测到 / 未启用 / 无法确认 | 键鼠与剪贴板仍可使用。Windows 窗口传送会使用兼容模式，部分应用可能拒绝后台输入。 |

Macdows 不依赖 Sunshine 或它的安装目录，也不会自动安装驱动或更改证书信任。如果检测显示「已安装，可用」，就不用重复安装。若想单独安装，请先了解 [ZakoVDD 的安装和证书信任要求](https://github.com/qiin2333/zako-vdd#readme)。

**Mac** 使用系统临时软件显示器，无需额外驱动。部分显示和输入功能依赖未公开的 macOS 接口，系统升级后可能需要重新适配。

## 隐私与限制

- 自动发现使用 UDP 45967，Mac 在同一端口接受加密 TCP 连接。每次连接都需要双方确认，无需云端账号。
- 剪贴板仅在两端都开启时同步，暂停期间的内容不会补发。收到的内容会覆盖本机剪贴板，也可能进入系统历史。单条 UTF-8 文字最多 1 MiB，图片最多 1677 万像素，编码后最多 20 MiB。
- 暂不支持文件、富文本和音频传输。受保护画面、提权应用和独占全屏应用可能无法使用。独立对话框或过大的菜单可能被裁剪，遇到问题可先将窗口送回原电脑。
- 升级时请保留 Mac 应用的安装路径和签名身份。临时签名的版本可能需要重新授权。

## 致谢

感谢 [qiin2333](https://github.com/qiin2333) 和 [ZakoVDD 项目的贡献者](https://github.com/qiin2333/zako-vdd) 开发了 Windows 虚拟显示器驱动。把 Windows 窗口拖到 Mac 时，Macdows 可以通过它的接口创建临时扩展屏，让原窗口在 Windows 上继续运行。该驱动为可选组件，由上游项目单独发布。

## 开源协议

Macdows 采用 [MIT 协议](LICENSE)。第三方项目各自遵循原有许可协议。

[开发与测试](docs/DEVELOPMENT.zh-CN.md) · [客户端架构](apps/macdows/ARCHITECTURE.md) · [反馈问题](https://github.com/Dryzk/macdows/issues)
