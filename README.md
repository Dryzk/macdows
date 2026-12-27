# Macdows 0.2.0 预览版

Windows 和 Mac 各打开一个客户端。配对后把鼠标移过相邻边缘就能操作另一台电脑，按住应用标题栏可以连窗口一起拖过去。应用、文件和进程继续留在原电脑。

## 第一次连接

1. Windows 双击 `dist/Macdows.exe`。Mac 打开 `~/Applications/Macdows.app`。若使用压缩包，请先解压，再把应用移入「应用程序」。日常使用无需 SSH、Git、Rust 或单独安装服务。
2. 两台电脑接入同一个受信任的局域网。Mac 按系统提示允许本地网络。在 Macdows 里点「允许辅助功能」，以便接收键鼠操作。要把 Mac 的应用拖到 Windows，还需点「允许录制屏幕」。在「系统设置 → 隐私与安全性」核对应用并授权，按系统提示退出再打开。
3. Windows 会自动发现 Mac。核对地址后点「发起配对」。找不到时，输入 Mac 客户端下方的局域网 IPv4 地址。
4. 核对两边的四组配对码。仅在两端完全一致且确认是自己的电脑时，才在两边点「配对码一致，允许连接」。配对后双方均可操作对方已登录的桌面，拖向接缝的窗口会开始传输。
5. 只需选择 Mac 在 Windows 的左边、右边、上方或下方，默认在右边。任一端修改后都会同步并记住排列。新连接需要重新确认配对。

## 使用方法

- **移动鼠标**。直接穿过相邻边缘。沿原路移回即可返回，也可以按 Esc。两边的鼠标、触控板都能发起跨屏操作。
- **移动窗口**。按住普通应用标题栏的空白处往相邻边缘拖。拖动时两边分别显示对应的部分。指针过界后松手，目标端会显示无额外边框的窗口。反向拖动标题栏可以取回。途中松手时以指针所在的屏幕为准。
- **操作窗口**。在移入的窗口里点击、输入、滚动或拖选。可以双击标题栏切换大小，拖边缘调整尺寸。点移入窗口的关闭按钮会把窗口送回原电脑，原应用保留。应用自己的退出命令仍会退出原应用。
- **取回和断开**。在 Macdows 里点「取回窗口」或「送回窗口」。点「断开连接」或正常退出任一客户端，移出的窗口会尝试回到原屏。跨屏期间，键鼠来源电脑显示一个小提示。键盘只在提示窗口或移入窗口有焦点时转发。若 Windows 暂时未给提示窗口键盘焦点，先单击目标位置再输入。

## 工作方式和限制

- 当前支持 Windows x64 和 Apple 芯片 Mac，macOS 14 起。两台电脑各使用主屏，每台同时最多移出一个窗口。两边都要使用 0.2 版协议。
- Windows 通过系统窗口捕获和目标窗口绘制取得画面，在收到首帧确认后把原窗口移到所有显示器以外。Mac 通过 ScreenCaptureKit 捕获单个窗口，移出时临时创建一块软件显示器承载原应用，取回或断开时释放。显示器变化时系统可能短暂重排画面。该功能使用 macOS 未公开的 CGVirtualDisplay 接口，系统更新可能影响兼容性。无需安装驱动。
- 传输使用有界的图像队列。小范围更新优先无损压缩，复杂画面使用 JPEG。上限为 2048 × 1600 且总计 240 万像素。网络速度、原应用的重绘方式和两边缩放会影响帧率与清晰度。无跨机音频、剪贴板或文件拖放。
- 优先从普通可移动的非全屏窗口开始。提权应用、受保护画面、独立弹窗、部分浏览器或 GPU 窗口可能拒绝捕获或后台输入。自绘标题栏、系统快捷键和输入法的表现会因应用而异。
- 自动发现使用 UDP 45967，Mac 监听 TCP 45967。配对码由当次 Noise 握手生成。只保存显示器排列，Windows 位于 `%LOCALAPPDATA%\Macdows\layout.json`，Mac 位于 `~/Library/Application Support/Macdows/layout.json`。客户端不保存配对密钥、画面或输入记录。
- Mac 使用本机临时签名，Windows 未做发行签名。Mac 换版本后若权限已勾选但客户端仍提示未授权，请先退出，在对应的隐私列表移除旧版，再重新添加当前的 Macdows.app。

## 开发与检查

两台电脑使用同一份源码。切换电脑前请提交改动，并在另一端同步。

- `crates/macdows-core` 负责边界、缩放、返回路径和跨屏几何。
- `session.rs` 处理键鼠归属和两端状态，`share.rs` 处理窗口拖动、交互和复位。
- `wire.rs` 负责发现、双端确认、加密传输及图像分片，`media.rs` 负责差分编码。
- `native.rs` 与 `platform.rs` 对接 Win32、Direct2D、AppKit 和 ScreenCaptureKit。普通自动测试用隔离的桌面模型，不向实际桌面投递按键。

Windows 安装 Rust、MSVC 和 Windows SDK，运行 `./packaging/windows.ps1`。Mac 安装 Rust 和 Apple 命令行开发工具，运行 `bash packaging/macos.sh`。构建产物在各自的 `dist` 下。

Mac 构建默认使用临时签名。若钥匙串里已有有效的 Apple 代码签名身份，可将 `MACDOWS_SIGN_IDENTITY` 设为该身份的名称或指纹，再运行打包脚本。升级时持续使用相同的签名身份和应用标识，有助于系统识别同一个客户端。详见 [Apple 的签名说明](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac/)。

```sh
cargo fmt --all --check
cargo test --release --workspace --locked
cargo clippy --release --workspace --all-targets --all-features --locked -- -D warnings
```

单机 Windows 实测可运行 `cargo test --release parked_editor -- --ignored --nocapture`。Mac 安装版以 `--diagnostics` 启动可读取权限状态，以 `--self-test` 启动仅测试自己创建的临时编辑器。测试不要求关闭日常客户端。

局域网合成画面测试使用独立的 45969 端口。先在 Mac 执行 `cargo test --release lan_roundtrip -- --ignored --nocapture`，Windows 把环境变量 `MACDOWS_TEST_IP` 设为 Mac 的局域网地址，再执行相同命令。原生窗口集成测试代码在 `apps/macdows/examples`，需要显式启用 `desktop-test` 功能，发行包不包含双机测试入口。
