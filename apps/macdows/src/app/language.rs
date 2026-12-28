//! Language is a device preference. Only transfer options belong on the wire.
use super::layout;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Language {
    #[default]
    System,
    Chinese,
    English,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn md_language(english: i32);
    #[cfg(target_os = "macos")]
    fn md_prefers_chinese() -> i32;
}

fn chinese_system() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // PRIMARYLANGID includes both Simplified and Traditional Chinese.
        unsafe { GetUserDefaultUILanguage() & 0x03ff == 4 }
    }
    #[cfg(target_os = "macos")]
    unsafe {
        md_prefers_chinese() != 0
    }
}

impl Language {
    pub fn load() -> Self {
        let choice: Self = layout::path()
            .and_then(|p| std::fs::read(p.with_file_name("language.json")).ok())
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        choice.apply();
        choice
    }

    pub fn save(self) -> bool {
        self.apply();
        layout::store("language.json", &self)
    }

    fn prefers_english(self, chinese: bool) -> bool {
        match self {
            Self::System => !chinese,
            Self::English => true,
            Self::Chinese => false,
        }
    }

    pub(super) fn apply(self) {
        let english = self.prefers_english(chinese_system());
        ENGLISH.store(english, Ordering::Relaxed);
        unsafe {
            md_language(i32::from(english));
        }
    }
}

pub(super) fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

pub(super) fn tr(label: &str) -> &str {
    if english() { translate(label) } else { label }
}

// Look up UI labels only. Never translate application names or input text.
fn translate(label: &str) -> &str {
    match label {
        "已连接" => "Connected",
        "待确认" => "Pending",
        "未连接" => "Offline",
        "找回屏外窗口" => "Find lost windows",
        "局域网直连   /   已加密" => "Local network   /   Encrypted",
        "局域网直连   /   无需账号" => "Local network   /   No account required",
        "只把选中的窗口移到 Windows 主屏中央。" => {
            "Center a selected window on the main Windows display."
        }
        "没有发现可找回的屏外窗口。" => "No offscreen windows found.",
        "移回主屏" => "Move to main display",
        "刷新" => "Refresh",
        "虚拟显示器" => "Virtual display",
        "重新检测" => "Check again",
        "未检测到 ZakoVDD" => "ZakoVDD not detected",
        "ZakoVDD 已安装，未启用" => "ZakoVDD installed · Inactive",
        "ZakoVDD 已安装，可用" => "ZakoVDD installed · Ready",
        "ZakoVDD 已安装，已占用" => "ZakoVDD installed · Busy",
        "已安装，需要单屏" => "Installed · Use one screen",
        "无法确认驱动状态" => "Could not check driver",
        "Macdows 正在使用 ZakoVDD" => "ZakoVDD in use by Macdows",
        "关闭" => "Close",
        "已请求把窗口移回主屏，请检查原应用。" => {
            "Check the original window on the main display."
        }
        "窗口位置已改变或应用无响应，请刷新后重试。" => {
            "Window moved or unresponsive. Refresh and retry."
        }
        "在 Windows 上发起配对" => "Start pairing on Windows",
        "两台电脑接入同一局域网。若没有自动发现，请在 Windows 输入下方地址。" => {
            "Use the same network. If discovery fails, enter this address on Windows."
        }
        "双向使用键鼠需要辅助功能。从 Mac 拖出窗口需要屏幕录制。" => {
            "Allow Accessibility for input and Screen Recording to share Mac windows."
        }
        "允许辅助功能后，就能在两台电脑间共用键鼠。" => {
            "Allow Accessibility to share the mouse and keyboard."
        }
        "键鼠已就绪。从 Mac 拖出窗口还需要允许屏幕录制。" => {
            "Input is ready. Allow Screen Recording to share Mac windows."
        }
        "允许辅助功能" => "Allow Accessibility",
        "允许录制屏幕" => "Screen Recording",
        "在系统设置中开启 Macdows，按提示退出并重新打开。" => {
            "Enable Macdows in System Settings. Quit and reopen the app if prompted."
        }
        "已就绪，等待连接" => "Ready to connect",
        "连接你的 Mac" => "Connect to your Mac",
        "在同一局域网的 Mac 上打开 Macdows，或输入客户端显示的地址。" => {
            "Open Macdows on a Mac on this network or enter the address shown there."
        }
        "Mac 的局域网地址" => "Mac IP address",
        "发起配对" => "Pair",
        "正在连接…" => "Connecting…",
        "已自动发现 Mac，确认地址后即可配对" => {
            "Mac found. Check the address and select Pair."
        }
        "正在查找附近的 Mac…" => "Looking for a nearby Mac…",
        "核对两台电脑的配对码" => "Compare pairing codes",
        "确认后 Windows 将请求创建临时扩展屏。取消系统提示可继续使用兼容模式。" => {
            "Allow a temporary display on Windows or cancel the prompt for compatibility mode."
        }
        "连接后启用双向键鼠和临时扩展屏。请先核对两端配对码。" => {
            "Match the codes to share input and enable a temporary display."
        }
        "两边一致再确认。连接后可跨屏使用键鼠，部分窗口仅支持兼容模式。" => {
            "Match both codes to share input. Some windows need compatibility mode."
        }
        "等待对方确认…" => "Waiting for confirmation…",
        "配对码一致，允许连接" => "Codes match, connect",
        "取消" => "Cancel",
        "已取消配对。" => "Pairing canceled.",
        "Mac 在 Windows 的哪一侧？" => "Where is the Mac relative to Windows?",
        "左边" => "Left",
        "右边" => "Right",
        "上方" => "Above",
        "下方" => "Below",
        "正在接入两端的屏幕…" => "Connecting displays…",
        "需要在 Mac 允许辅助功能，才能双向使用键鼠" => {
            "Allow Accessibility on the Mac to share the mouse and keyboard."
        }
        "打开辅助功能设置" => "Open Accessibility",
        "已允许时，请退出并重新打开 Macdows。" => {
            "If already enabled, quit and reopen Macdows."
        }
        "鼠标越过相邻边缘就能切换电脑" => {
            "Move the pointer across the shared edge to switch computers"
        }
        "正在直接操作移出的原窗口" => "Controlling the shared window directly",
        "从 Mac 拖出窗口需要录屏权限" => "Allow Screen Recording to share Mac windows",
        "可将本机窗口拖到 Mac。从 Mac 拖出需要在那边允许屏幕录制。" => {
            "To share Mac windows, allow Screen Recording on the Mac."
        }
        "已移出" => "Sent",
        "已移入" => "Received",
        "已最小化" => "Minimized",
        "临时扩展屏未接入，可继续使用跨屏键鼠。" => {
            "Temporary display unavailable. Mouse and keyboard sharing is ready."
        }
        "兼容模式   ·   部分应用可能无法操作，按 Esc 返回本机。" => {
            "Compatibility mode   ·   Some apps may be limited. Press Esc to return."
        }
        "取回窗口" => "Bring back",
        "恢复窗口" => "Restore",
        "显示窗口" => "Show",
        "还原大小" => "Unzoom",
        "最大化" => "Maximize",
        "送回窗口" => "Send back",
        "断开连接" => "Disconnect",
        "已断开连接。" => "Disconnected.",
        "未接入局域网" => "No network",
        "无法建立连接，请在另一端重新发起配对" => {
            "Connection failed. Start pairing again on the other computer."
        }
        "连接失败，请检查 Mac 地址、局域网和防火墙" => {
            "Check the Mac address, network and firewall."
        }
        "配对失败，请在 Mac 端检查是否已有连接" => {
            "Pairing failed. Check for an active connection on the Mac."
        }
        "动态图编码失败" => "Video encoding failed.",
        "预览帧过大" => "Preview too large.",
        "图像编码失败" => "Image encoding failed.",
        "画面过大" => "Frame too large.",
        "请输入 Mac 显示的局域网 IPv4 地址。" => {
            "Enter the local IPv4 address shown on the Mac."
        }
        "配对已取消或超时。" => "Pairing canceled or timed out.",
        "连接已断开，键鼠已返回本机。" => {
            "Disconnected. Input returned to this computer."
        }
        "请点一下要输入的窗口。" => "Click the window you want to type in.",
        "窗口没有获得键盘焦点，请点一下输入框。" => {
            "Window out of focus. Click the text field."
        }
        "键鼠未能接入，已回到本机。" => "Input unavailable. Local control restored.",
        "另一台电脑没有响应，键鼠已返回。" => {
            "No response. Local control restored."
        }
        "临时扩展屏已断开，原窗口已取回。" => {
            "Temporary display lost. Windows returned."
        }
        "对方无法继续显示这个窗口，已结束这次传送。" => {
            "The other computer could no longer display the window."
        }
        "原应用拒绝了这次缩放，已同步实际大小。" => {
            "The app declined the resize. Actual size restored."
        }
        "已按原应用实际允许的大小显示。" => {
            "Adjusted to a size supported by the app."
        }
        "原应用暂时无法还原，可以再次恢复窗口。" => {
            "The app could not restore the window. Retry Restore."
        }
        "正在等待原应用恢复，可以再试一次。" => {
            "Waiting for the original app. Retry Restore."
        }
        "应用没有接收这次输入。可拖回原屏继续操作。" => {
            "Input failed. Drag the window back to continue."
        }
        "应用仍在运行，请检查是否有保存提示。" => {
            "App still running. Check for a save prompt."
        }
        "原窗口已在本机显示，已结束这次传送。" => {
            "The window is back on its original display."
        }
        "无法继续传送这个窗口，请检查应用和屏幕录制权限。" => {
            "Check the application and Screen Recording access."
        }
        "窗口已关闭或无法复位，请从原应用重新打开。" => {
            "Window closed or unavailable. Reopen it in the app."
        }
        "已达窗口上限，可在设置中调整。" => {
            "Window limit reached. Adjust it in Settings."
        }
        "无法保证原窗口能够取回，已取消这次传送。" => {
            "Transfer canceled. Window recovery is unavailable."
        }
        "端口不可用，检查是否已经打开 Macdows。" => {
            "Port unavailable. Is Macdows already open?"
        }
        "本机" => "This device",
        "设置" => "Settings",
        "返回" => "Back",
        "窗口管理" => "Windows",
        "仅共享键鼠" => "Input only",
        "语言" => "Language",
        "剪贴板共享" => "Share clipboard",
        "剪贴板已开启" => "Clipboard on",
        "剪贴板已暂停" => "Clipboard off",
        "双向共享新复制的文字和图片。复制敏感信息前请关闭。" => {
            "Share new text and images both ways. Pause before copying secrets."
        }
        "两端都开启时，共享新复制的文字和图片。" => {
            "New text and images are shared when enabled on both computers."
        }
        "本机已关闭剪贴板共享。" => "Clipboard sharing is off on this device.",
        "此设备不会发送或接收剪贴板内容。" => {
            "This device will not send or receive clipboard data."
        }
        "已在本机开启，等待另一台电脑开启。" => {
            "Enabled here. Waiting for the other computer to enable sharing."
        }
        "剪贴板内容太大，未同步。" => "Clipboard item too large to share.",
        "剪贴板未能同步，请重新复制。" => {
            "Clipboard unavailable. Copy again to retry."
        }
        "跟随系统" => "System",
        "窗口传送" => "Share windows",
        "允许拖动" => "Enabled",
        "每个方向的窗口上限" => "Windows per direction",
        "画面帧率上限" => "Frame rate limit",
        "恢复默认设置" => "Reset defaults",
        "当前没有跨屏窗口" => "No shared windows",
        "窗口传送已关闭，键鼠仍可跨屏使用。" => {
            "Window sharing is off. The mouse and keyboard still work across displays."
        }
        "已关闭窗口传送，可在设置中开启。" => {
            "Window sharing is off. Enable it in Settings."
        }
        "语言设置未能保存。" => "Could not save the language setting.",
        "设置未能保存。" => "Could not save settings.",
        _ => label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_is_default_and_can_be_overridden_locally() {
        assert!(!Language::default().prefers_english(true));
        assert!(Language::System.prefers_english(false));
        assert!(!Language::Chinese.prefers_english(false));
        assert!(Language::English.prefers_english(true));
        for value in [Language::System, Language::Chinese, Language::English] {
            let bytes = serde_json::to_vec(&value).unwrap();
            assert_eq!(serde_json::from_slice::<Language>(&bytes).unwrap(), value);
        }
        assert_eq!(translate("已最小化"), "Minimized");
    }
}
