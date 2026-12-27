# Macdows 0.3.1 预览版

Windows 和 Mac 各打开一个客户端。配对后把鼠标移过相邻边缘就能操作另一台电脑，按住应用标题栏可以连窗口一起拖过去。应用、文件和进程继续留在原电脑。

## 从 0.2 升级

两端都要使用 0.3，版本号在客户端左上角。升级前先取回窗口并退出两端旧版。保留原来的安装位置和排列，启动新版后重新配对。

Mac 预览版使用临时签名，升级后可能需要重新授权。客户端只显示缺少的权限，已显示「已就绪」时无需操作。如果系统开关已打开，退出重开仍未生效，在对应权限列表选中旧版 Macdows，点减号移除，再从当前客户端重新申请。详情见 [Apple 关于代码身份与隐私授权的说明](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/)。

## 第一次连接

1. Windows 双击 `dist/Macdows.exe`。Mac 打开 `~/Applications/Macdows.app`。若使用压缩包，请先解压，再把应用移入「应用程序」。日常使用无需 SSH、Git、Rust 或单独安装服务。
2. 两台电脑接入同一个受信任的局域网。Mac 按系统提示允许本地网络。在 Macdows 里点「允许辅助功能」，以便接收键鼠操作。要把 Mac 的应用拖到 Windows，还需点「允许录制屏幕」。在「系统设置 → 隐私与安全性」核对应用并授权，按系统提示退出再打开。
3. Windows 会自动发现 Mac。核对地址后点「发起配对」。找不到时，输入 Mac 客户端下方的局域网 IPv4 地址。
4. 核对两边的四组配对码。仅在两端完全一致且确认是自己的电脑时，才在两边点「配对码一致，允许连接」。配对后双方均可操作对方已登录的桌面，拖向接缝的窗口会开始传输。
5. 只需选择 Mac 在 Windows 的左边、右边、上方或下方，默认在右边。任一端修改后都会同步并记住排列。新连接需要重新确认配对。跨屏控制只在双方手动确认后开启。

## 使用方法

- **移动鼠标**。直接穿过相邻边缘。沿原路移回即可返回，也可以按 Esc。两边的鼠标、触控板都能发起跨屏操作。
- **键盘和输入法**。Windows 键盘跨到 Mac 后由 Mac 当前输入法处理，Mac 键盘跨到 Windows 后由 Windows 当前输入法处理。普通按键先交给光标所在系统，移入窗口仅把已选定的文字发回原应用。只有控制提示条拥有键盘焦点时才转发实体按键，提示未接入时先单击一次。Esc 留在本机。部分系统快捷键、特殊键盘和输入法的行为取决于系统。
- **移动窗口**。按住普通应用标题栏的空白处往相邻边缘拖。拖动时两边分别显示对应的部分。指针过界后松手，目标端会显示无额外边框的窗口。反向拖动标题栏可以取回。途中松手时以指针所在的屏幕为准。
- **操作窗口**。在移入的窗口里点击、输入、滚动或拖选。可以双击标题栏切换大小，拖边缘调整尺寸。点移入窗口的关闭按钮会把窗口送回原电脑，原应用保留。应用自己的退出命令仍会退出原应用。
- **恢复最小化的窗口**。在接收端用 Dock 或任务栏还原，或在 Macdows 点「恢复窗口」。被其他应用挡住时点「显示窗口」。此操作保留原传送。
- **取回和断开**。在源端点「取回窗口」或在接收端点「送回窗口」。正常退出或断开连接会尝试把原窗口放回工作区。Windows 传送期间会从同一个可执行文件启动一个临时恢复进程，主进程异常退出后也会检查原窗口的可见位置和下次还原位置。不安装常驻服务。
- **找回旧版遗留的屏外窗口**。Windows 上即使没有连接，也能点「找回屏外窗口」。先从任务栏或托盘打开原应用，选择对应的程序和尺寸，再点「移回主屏」。只移动选中的窗口，无需重新启动原应用。

## 工作方式和限制

- 当前支持 Windows x64 和 Apple 芯片 Mac，macOS 14 起。两台电脑各使用主屏，每台同时最多移出一个窗口。两端版本不匹配时无法配对。
- Windows 通过系统窗口捕获和目标窗口绘制取得画面，在收到首帧确认后把原窗口移到所有显示器以外。Mac 通过 ScreenCaptureKit 捕获单个窗口，移出时临时创建一块软件显示器承载原应用，取回或断开时释放。显示器变化时系统可能短暂重排画面。该功能使用 macOS 未公开的 CGVirtualDisplay 接口，系统更新可能影响兼容性。无需安装驱动。
- 键鼠与画面分别走两条加密 TCP 连接，使用同一个监听端口，配对码同时绑定两条连接。接收到操作时立即唤醒会话线程。画面队列最多容纳两个待确认更新。
- 图像按实际像素采集，单边至多 4096 像素，总量至多 4096 × 2160 像素。文字和小区域优先使用无损压缩。高细节大画面快速变化时会临时降低画质，变化停止约 0.2 秒后开始按原尺寸分块补回无损像素。若源应用只提供低分辨率画面，放到 Retina 屏时清晰度仍受源像素限制。帧率随网络和重绘开销变化。暂不支持跨机音频、剪贴板或文件拖放。
- 移出窗口时，Mac 按原窗口编号和窗口内坐标发送鼠标事件，使用未公开的 `CGEventSetWindowLocation` 接口。Windows 向目标窗口和子窗口发送消息，对 XAML 控件还会尝试使用系统 UI 自动化接口执行点击和滚动。应用可能拒绝后台输入，尤其是提权应用、弹出菜单、游戏和部分自绘界面。优先从普通可移动的非全屏窗口开始。
- 自动发现使用 UDP 45967，Mac 监听 TCP 45967。配对码由当次 Noise 握手生成。只保存显示器排列，Windows 位于 `%LOCALAPPDATA%\Macdows\layout.json`，Mac 位于 `~/Library/Application Support/Macdows/layout.json`。客户端不保存配对密钥、画面或输入记录。
- Mac 默认使用本机临时签名，Windows 未做发行签名。

## 开发与检查

两台电脑使用同一份源码。切换电脑前请提交改动，并在另一端同步。

- `crates/macdows-core` 负责边界、缩放、返回路径和跨屏几何。
- `session.rs` 处理键鼠归属和两端状态，`share.rs` 处理窗口拖动、交互和复位。
- `wire.rs` 负责发现、双端确认、加密传输及图像分片，`media.rs` 负责差分编码。
- `native.rs` 与 `platform.rs` 对接 Win32、Direct2D、AppKit 和 ScreenCaptureKit。自动测试使用桌面模型和专用的屏外测试窗口，不向用户正在使用的应用投递键鼠事件。

Windows 安装 Rust、MSVC 和 Windows SDK，运行 `./packaging/windows.ps1`。Mac 安装 Rust 和 Apple 命令行开发工具，运行 `bash packaging/macos.sh`。构建产物在各自的 `dist` 下。Mac 只保留 `Macdows-macOS-arm64.zip`，打包时会解压验签并清理临时副本。升级时退出旧版，解压后用新版替换原应用。

Mac 构建默认使用临时签名。若钥匙串里已有有效的 Apple 代码签名身份，可将 `MACDOWS_SIGN_IDENTITY` 设为该身份的名称或指纹，再运行打包脚本。升级时持续使用相同的签名身份和应用标识，有助于系统识别同一个客户端。详见 [Apple 的签名说明](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac/)。

```sh
cargo fmt --all --check
cargo test --release --workspace --locked
cargo clippy --release --workspace --all-targets --all-features --locked -- -D warnings
```

单机 Windows 实测可运行 `cargo test --release parked_editor -- --ignored --nocapture`。Mac 安装版以 `--diagnostics` 启动可读取权限状态，以 `--self-test` 启动仅测试自己创建的临时编辑器。测试不要求关闭日常客户端。

局域网合成画面测试使用独立的 45969 端口。先在 Mac 执行 `cargo test --release lan_roundtrip -- --ignored --nocapture`，Windows 把环境变量 `MACDOWS_TEST_IP` 设为 Mac 的局域网地址，再执行相同命令。两端都设置 `MACDOWS_TEST_RETINA=1` 可测 2940 × 1912，设置 `MACDOWS_TEST_COMPLEX=1` 可测复杂动态图。这项测试报告的是网络指令往返时间和解码帧数，不包括实际输入设备和最终显示延迟。原生窗口集成测试代码在 `apps/macdows/examples`，需要显式启用 `desktop-test` 功能，发行包不包含双机测试入口。
