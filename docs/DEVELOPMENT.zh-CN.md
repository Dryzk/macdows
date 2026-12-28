# 构建、签名和回归测试

[项目首页](../README.zh-CN.md) · [English](DEVELOPMENT.md)

## 构建前准备

请在**两台电脑上分别构建**。Macdows 用 Rust 编写客户端和会话逻辑，通过 C++ 调用 Windows 原生接口，通过 Objective-C 调用 macOS 原生接口。因此两边都要安装 Rust 和各自的系统开发工具。编译 Windows 客户端无需安装虚拟显示器驱动。

[Windows](#windows) · [macOS](#macos) · [签名和升级](#签名和升级) · [构建排错](#构建排错) · [回归测试](#回归测试)

### 获取同一份源码

安装 [Git](https://git-scm.com/downloads) 后，在两台电脑上分别打开可写目录，运行以下命令。新装的 Mac 可以先按 [macOS](#macos) 部分安装 Apple 命令行工具。

```sh
git clone https://github.com/Dryzk/macdows.git
cd macdows
git rev-parse --short HEAD
```

请核对两端输出的提交号。如果只有一台电脑能访问 GitHub，可以[下载一份源码 ZIP](https://github.com/Dryzk/macdows/archive/refs/heads/main.zip)，复制到另一台电脑，两端分别解压。使用 ZIP 时跳过 Git 命令。后续命令均在包含 `Cargo.toml`、`Cargo.lock` 和 `packaging/` 的目录执行。

本项目使用 **Rust 2024 版次**，建议安装当前稳定版 Rust。两端打包脚本都通过 `--locked` 使用仓库中的依赖版本，请保留 `Cargo.lock`。首次构建时 Cargo 会联网下载缺少的依赖。

## Windows

1. 安装 [Visual Studio Build Tools 或 Visual Studio](https://learn.microsoft.com/zh-cn/cpp/build/vscpp-step-0-installation)。选择「使用 C++ 的桌面开发」工作负载，在安装详情中勾选 **MSVC x64/x86 生成工具**和较新的 **Windows SDK**。SDK 提供生成应用图标和版本信息所需的资源编译器。已有 Visual Studio 时，在 Visual Studio Installer 中选择「修改」即可添加组件。
2. 打开 [Rust 官方安装页](https://rust-lang.org/tools/install/)，下载并运行 **rustup-init.exe（x64）**，选择稳定版 MSVC 工具链。rustup 会安装编译器 `rustc` 和构建工具 `cargo`。已有 rustup 时，可按需执行 `rustup update stable`。
3. **重新打开 PowerShell**，进入源码目录并检查环境。

```powershell
rustup show active-toolchain
rustc -vV
cargo --version
```

确认输出中包含 `host: x86_64-pc-windows-msvc`。如果以 `gnu` 结尾，在仓库内运行以下两行，为本项目选择 MSVC 工具链。

```powershell
rustup toolchain install stable-x86_64-pc-windows-msvc
rustup override set stable-x86_64-pc-windows-msvc
```

4. 在同一个 PowerShell 窗口中运行 [Windows 打包脚本](../packaging/windows.ps1)，并核对文件版本。

```powershell
.\packaging\windows.ps1
(Get-Item .\dist\Macdows.exe).VersionInfo | Select-Object ProductVersion, FileVersion
```

脚本会生成静态链接 C 运行库的发布版本，核对版本信息并复制到 `dist\Macdows.exe`。运行 `.\dist\Macdows.exe` 启动客户端。打开「设置 → 虚拟显示器 → 重新检测」可以检查可选驱动，不会创建屏幕。

### Windows 安装版与便携版

在 MSVC 环境中安装 PowerShell 7、Node.js 和 Inno Setup 6.5 或更新版本，运行 `pwsh -File packaging/windows-installer.ps1`。脚本会校验下载文件和驱动组件，在 `dist/` 中生成中英文安装程序和便携版 ZIP。打包过程不会安装驱动。

安装器按硬件 ID 检测设备，包括已禁用或断开的适配器。只有确认驱动缺失时才提供选装项。静默安装跳过驱动，卸载 Macdows 时保留共享驱动和证书。

## macOS

1. 使用装有 macOS 14 或更高版本的 Apple 芯片 Mac。如果还没有安装 [Apple 命令行工具](https://developer.apple.com/documentation/xcode/installing-the-command-line-tools/)，请在终端执行以下命令，等系统安装完成再继续。

```sh
xcode-select --install
```

2. 验证系统工具。预期分别输出 `arm64`、Clang 所在路径和 macOS SDK 版本。打包脚本还会使用系统自带的 `sips`、`iconutil`、`codesign` 和 `ditto`。

```sh
uname -m
xcrun --find clang
xcrun --sdk macosx --show-sdk-version
```

3. 按 [Rust 官方说明](https://rust-lang.org/tools/install/) 安装 rustup。如果已用 rustup 管理 Rust，可以跳过安装，按需运行 `rustup update stable`。

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

4. 重新打开终端，回到源码根目录，确认 `rustc -vV` 输出中包含 `host: aarch64-apple-darwin`。

```sh
rustup show active-toolchain
rustc -vV
cargo --version
```

5. 运行 [Mac 打包脚本](../packaging/macos.sh)，检查压缩包并在访达中定位它。

```sh
bash packaging/macos.sh
unzip -tq dist/Macdows-macOS-arm64.zip
open -R dist/Macdows-macOS-arm64.zip
```

脚本会为应用签名，解压生成的 ZIP 验签，并比对打包前后的可执行文件。最终产物是 ZIP。将它解压，把 `Macdows.app` 移入「应用程序」后从那里打开。按提示允许本地网络和辅助功能。要传送 Mac 窗口，还需允许录制屏幕。核对两个客户端的版本号和构建号，再[配对使用](../README.zh-CN.md#配对使用)。

### Mac 磁盘映像

安装 Node.js 和 Python 3.12 后，在仓库根目录执行以下命令。

```sh
mkdir -p target
python3.12 -m venv target/dmg-env
source target/dmg-env/bin/activate
python -m pip install dmgbuild==1.6.7
bash packaging/macos.sh --dmg
```

脚本会在签名前加入依赖许可说明，生成 DMG 后以只读方式挂载并再次验签。用于分发的 DMG 位于 `dist/`，文件名中包含版本号。

## 签名和升级

[工作区版本](../Cargo.toml) 和 [Mac 应用版本](../packaging/Info.plist) 必须一致。两端的构建号都取自后者。开发时可用 `cargo run --locked --release -p macdows` 快速启动本机客户端。授予 macOS 权限时请使用正式打包的应用。

Mac 打包优先使用 `MACDOWS_SIGN_IDENTITY` 指定的签名身份，其次使用本机 `~/Library/Developer/Macdows/signing-identity` 中的证书指纹。都未配置时，脚本自动使用临时签名，可以直接在本机开发。升级时尽量保持签名身份一致。签名私钥应保留在钥匙串中，切勿提交到仓库。详见 [Apple 的代码身份说明](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/)。

升级前先让窗口归位，在 Windows 系统托盘和 Mac 菜单栏分别选择「退出 Macdows」。单击主窗口的叉只会让客户端在后台继续运行。退出后在两台电脑上原位替换客户端并重开。

## 构建排错

| 现象 | 优先检查 |
| --- | --- |
| 找不到 `cargo` 或 `rustc` | 安装 rustup 后重新打开终端，检查 PATH 是否包含 Windows 的 `%USERPROFILE%\.cargo\bin` 或 Mac 的 `~/.cargo/bin`。 |
| 无法解析 Rust 2024 版次或依赖要求更新的工具链 | 执行 `rustup update stable`，再用 `rustup show active-toolchain` 检查当前目录是否固定了旧版本。 |
| 缺少 `link.exe`、`cl.exe`、`rc.exe` 或 Windows 头文件 | 按 [MSVC 工具链说明](https://rust-lang.github.io/rustup/installation/windows-msvc.html) 补齐 C++ 工具和 Windows SDK，再用 x64 开发者 PowerShell 重试。 |
| 打包脚本找不到或无法替换 Windows EXE | 从系统托盘完全退出客户端。脚本使用 Cargo 默认输出目录，请检查是否设置了 `CARGO_TARGET_DIR`。 |
| `xcrun` 找不到 Clang 或 SDK | 用 `xcode-select -p` 检查命令行工具，完成系统安装。若 Apple 芯片 Mac 上的 `uname -m` 显示 `x86_64`，请用原生模式重新打开终端。 |
| Mac 升级后反复要求授权 | 确认已在固定路径给安装后的应用授权。临时签名可能需要在换包后重新授权。 |
| 两端无法配对 | 检查版本号和构建号，确认局域网允许 UDP 和 TCP 45967，再尝试输入 Mac 端显示的地址。 |

## 代码导览

几何计算和边界判断在 `crates/macdows-core`。客户端从 [main.rs](../apps/macdows/src/main.rs) 启动，各目录的入口、线程和窗口生命周期见[客户端代码导览](../apps/macdows/ARCHITECTURE.md)。

- `app/` 负责启动、配对界面、设备排列和自检。
- `session/` 处理键鼠归属、切换和输入法。`session/transfer/` 负责拖动、缩放、最小化、关闭和取回。
- `wire/` 负责发现、配对、连接和流量控制。`media/` 负责图像差分、压缩和解码。
- `platform/` 统一桌面操作和采集接口。`native/windows/` 和 `native/macos/` 分别实现两套系统的窗口、输入、显示器和渲染逻辑。

## 回归测试

```sh
cargo fmt --all --check
cargo test --release --workspace --all-features --locked
cargo clippy --release --workspace --all-targets --all-features --locked -- -D warnings
```

### 无需接入显示器的检查

在 Visual Studio 的 x64 开发者 PowerShell 中运行 `./apps/macdows/examples/desktop/windows-tests.ps1`。`display_model.cpp`、`pointer_model.cpp`、`wheel_model.cpp` 和 `surface_model.cpp` 分别用模拟接口检查显示器、指针、滚轮和接收窗口，不操作桌面。滚轮测试覆盖拆分上报、横纵方向、精度和前台切换。接收窗口测试覆盖移动、最小化、直接最大化和任务栏还原。显示器测试覆盖四个方向、驱动拒绝设置、主屏变化、出现其他虚拟屏以及清理失败时的保护。加上 `-BuildManualWindow` 还会编译 Windows 空白测试窗口，脚本不会打开它。手动运行测试窗口时可加 `--ime-report`，将标准输出重定向到测试日志。报告只记录测试框的点击轮次、焦点所在位置，以及是否收到本机按键、本机组词或跨屏提交，不记录按键值、输入内容和坐标。

Mac 在仓库根目录运行 `sh apps/macdows/examples/desktop/mac-tests.sh`。这些模型分别验证输入法组词与提交、失焦、连续拖动和更换最小化窗口、输入线程反复启停、窗口位置与悬浮、采集尺寸变化、滚轮的窗口编号和局部坐标、重开窗口能否安全回到主屏，以及 Retina 窗口中输入光标闪动时其他区域的清晰度。模型用合成事件和图像，不会接入临时屏或操作桌面上的应用。滚轮模型还会验证序列化和进程内 AppKit 队列。跨进程投递效果另用安装版和空白窗口验证。加上 `--sanitize` 可启用地址和未定义行为检查。

### 单独验证 Windows 右键菜单

在 Windows 桌面执行以下命令。测试会短暂打开两个同进程、完全重叠的空白窗口，分别在其中一个窗口中间和右下角弹出标准菜单。接下来，测试会在白底空窗上打开带透明边距和半透明阴影的菜单，关闭后重启采集并重复一次。测试只统计自建窗口的像素差异、命中和关闭后的恢复结果，不会注入键鼠事件或保存图片。

```powershell
cargo test --release --locked --all-features -p macdows --bin macdows native::tests::stack_windows:: -- --ignored --skip overlapping_native_windows --skip paired_client_recovers --test-threads=1 --nocapture
```

### 单独验证 Mac Dock

Macdows 断开连接后，在 Mac 登录桌面的终端运行 `sh apps/macdows/examples/desktop/mac-tests.sh --dock`。这一项会显示短暂的测试窗口并切换焦点，不需要临时屏或配对。窗口 A 最小化、还原，再次最小化后结束传送。窗口 B 随后从拖动状态落下。输出应是 `minimized=2 restored=1 replacement=visible-without-restore`。

### 在两台电脑上检查窗口

1. 在 Windows 打开 `target/Macdows-WindowTest.exe`。在 Mac 工作目录执行 `clang -fobjc-arc apps/macdows/examples/desktop/interactive.m -framework AppKit -o target/md-window-test`，再打开 `target/md-window-test`。这两个可选的空白窗口只统计各自收到的操作，不保存输入内容，均不随客户端安装。
2. 打开两端客户端，核对配对码、确认连接和排列。检查两端是否显示「临时扩展屏」。如果 Windows 显示「兼容模式」，请单独记录，不能据此判断扩展屏上的原生输入。
3. 先让普通应用位于 Macdows 前面。用触控板和鼠标分别过界、停留、返回。然后用同一台电脑的鼠标或触控板从标题栏一次拖过接缝，在另一端松手。先用刚才拖动的设备点击蓝色区域，松开后轻移一点，确认指针从刚才的位置继续移动。点标题栏空白处，移回内容区，确认仍在目标屏。再换用接收端本机设备点按钮、右键、拖选、滚动和输入测试文字。检查每次点击只计一次，输入框有插入光标。
4. 鼠标悬停时蓝色区域应变绿，移开后恢复蓝色。拖动边缘，观察区域内的实际尺寸读数跟着改变。在接收端最小化，直接点「最大化」再点「还原大小」。再次最小化，用 Dock、任务栏或「恢复窗口」还原。用标题栏拖回，换方向重复。最后将空白窗口留在另一端，断开连接，确认窗口回到原主屏、临时屏消失。

请先传送 Windows 文件资源管理器，再传送 Windows 设置。在 Mac 上让两个窗口各露出一部分，先用 Windows 鼠标，再用 Mac 触控板交替悬停、单击和滚动两边的内容区。在资源管理器空白位置右击，检查菜单是否在 Mac 对应的窗口内，菜单边缘应保留阴影，移到菜单项应显示高亮。单击空白处关闭菜单后应能继续操作另一个窗口。交替测试移入后立即右击、停住再右击和按住一秒后松开。检查菜单和指针都留在对应窗口，随后试一次正常跨屏返回。点入搜索框后让光标闪几次，确认其他文字没有随之闪烁或变模糊。

配对后的多窗口回归测试需要两端均已连接，Windows 使用本次会话创建的临时屏，且没有正在传送的窗口。运行以下命令只会创建测试用空白窗口，检查重叠时的命中、未传送窗口的遮挡保护，以及受保护的原窗口和同进程新窗口的找回结果。主屏会短暂出现空白窗口。不要同时操作测试窗口。

```powershell
cargo test --release --locked -p macdows --bin macdows --features desktop-test native::tests::stack_windows:: -- --ignored --skip native_menu_visible_in_own_capture --skip transparent_menu_edges --nocapture --test-threads=1
```

独立的扩展屏检查请与配对测试分开进行。先取回窗口并断开两端连接。`display_probe.cpp` 默认只读，以 `--temporary-left` 启动才会请求管理员许可，短暂接入 Windows 左侧扩展屏，检查自建测试窗口后移除。Mac 安装版以 `--diagnostics` 启动可读取权限状态，以 `--self-test` 启动仅测试自己创建的临时编辑器。传送前先模拟系统在重连时把窗口移到临时屏，检查 `reconnect_on_aux=true` 和 `reconnect_returned=true`。在空白编辑器里的插入点应随输入和换行移动，检查 `caret_empty=true advances=true newline=true chinese=true`。窗口内点击、拖动和右键自检应显示 `roundtrip_mask=31`、`exact=true`、`pointer_stationary=true`。滚轮自检分别在点击后、悬停时和桌面路径检查方向、净移动量和绝对移动量。一格滚轮对应 40 个逻辑点。`observed_ms` 包含编辑器处理和自检轮询时间。分栏和菜单测试应显示 `split_right=true split_left=true popup=true selected_second=true dismissed=true`。最后，编辑器在临时屏关闭并重建窗口，`original_protected`、`replacement_on_aux`、`replacement_returned` 和 `same_display` 都应为 `true`。

排查触控板过界后弹回或滚轮无响应时，先退出 Macdows。Mac 用 `open --stderr "$HOME/Library/Logs/Macdows-routing.log" "$HOME/Applications/Macdows.app" --args --routing-check` 启动。Windows 可在仓库根目录的 PowerShell 中用 `Start-Process -FilePath .\dist\Macdows.exe -ArgumentList '--routing-check' -RedirectStandardError .\target\routing.log` 启动。诊断行以 `route` 开头，包含控制权变更原因、滚动经过的路径与相对时间，不记录坐标、按键、滚动方向和距离、画面或应用名称。按正常方式重开即可停止诊断。排查后可删除该日志。

局域网合成画面测试使用独立的 45969 端口。两端先用相同参数编译测试程序。先在 Mac 执行 `cargo test --release lan_roundtrip -- --ignored --nocapture`，Windows 把环境变量 `MACDOWS_TEST_IP` 设为 Mac 的局域网地址，再执行相同命令。两端都设置 `MACDOWS_TEST_RETINA=1` 可测 2940 × 1912，设置 `MACDOWS_TEST_COMPLEX=1` 可测复杂动态图。比较时两端使用相同的合成画面参数。这项测试报告移动和两种滚轮消息的往返时间、平均编码帧大小以及解码帧数，不包括实际输入设备和最终显示延迟。原生窗口集成测试代码在 `apps/macdows/examples`，需要显式启用 `desktop-test` 功能，发行包不包含双机测试入口。

### 托盘与主窗口

两端可单独运行 `cargo run --release --locked -p macdows --bin macdows --features desktop-test -- --tray-probe`。测试打开一个独立窗口，反复收起、打开设置、恢复首页，从菜单退出。不会发起配对或启动剪贴板服务。Windows 可将最后一个参数改成 `--dashboard-probe`，在静置和连续重绘时检查测试窗口是否出现整帧黑白画面。

### 公开反馈

只需说明平台、版本、窗口移动方向、所用键鼠和复现步骤。请先移除地址、主机名、用户名、配对码、私人文件路径、窗口标题以及剪贴板内容。
