# 构建、签名和回归测试

[项目首页](../README.zh-CN.md) · [English](DEVELOPMENT.md)

请在同一提交上构建两端。准备升级时，在 Windows 托盘和 Mac 菜单栏选择「退出 Macdows」。单击主窗口的关闭按钮会让客户端在后台继续运行。



几何计算和边界判断在 `crates/macdows-core`。客户端从 [main.rs](../apps/macdows/src/main.rs) 启动，各目录的入口、线程和窗口生命周期见[客户端代码导览](../apps/macdows/ARCHITECTURE.md)。

- `app/` 负责启动、配对界面、设备排列和自检。
- `session/` 处理键鼠归属、切换和输入法。`session/transfer/` 负责拖动、缩放、最小化、关闭和取回。
- `wire/` 负责发现、配对、连接和流量控制。`media/` 负责图像差分、压缩和解码。
- `platform/` 统一桌面操作和采集接口。`native/windows/` 和 `native/macos/` 分别实现两套系统的窗口、输入、显示器和渲染逻辑。

Windows 安装 Rust、MSVC 和 Windows SDK，运行 `./packaging/windows.ps1`。Mac 安装 Rust 和 Apple 命令行开发工具，运行 `bash packaging/macos.sh`。构建产物在各自的 `dist` 下。Mac 只保留 `Macdows-macOS-arm64.zip`，打包时会解压验签并清理临时副本。升级时退出旧版，解压后用新版替换原应用。

两端从同一提交打包。构建会校验 Cargo 版本与 `packaging/Info.plist`，Windows 文件属性与 Mac 应用信息使用同一版本和构建号。Mac 优先使用 `MACDOWS_SIGN_IDENTITY`，其次使用本机 `~/Library/Developer/Macdows/signing-identity` 中的 40 位证书指纹。指纹对应的私钥留在登录钥匙串，在已登录的 Mac 会话中打包。配置失效时打包会报错，只有未配置时才默认使用临时签名。升级时保持同一签名身份和应用标识，详见 [Apple 的签名说明](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac/)。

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
