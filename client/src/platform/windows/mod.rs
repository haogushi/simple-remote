//! Windows 系统适配；系统服务、交互会话和桌面采集分别管理。
mod session_policy;
// 管理管道在客户端完整读取响应后才断开，避免未读响应被系统丢弃。
mod pipe_protocol;
// 无人值守系统能力保持在 Windows 目录。
mod unattended;
// 原生线程各自绑定当前输入桌面。
mod desktop_binding;
// 接管后的首批空画面不能当作正常桌面发送。
mod frame_check;
// Windows 登录字段只在本地配置边界解析。
mod host_config;
// 表单选择规则独立回归，PIN 和密码更改界面不接受自动填入。
mod login_fields;
// 失败提交闸门跨原生助手重启保留。
mod login_attempt;
// 登录探测线程不能复用旧桌面，超时仍保留卡住线程额度。
mod login_probe;
// 界面读取配置时允许 Windows 专有分组，不传播其中的密码。
pub use host_config::load_client_config;
// 共享业务只调用平台门面，不包含 Windows 系统调用。
pub use desktop_binding::DesktopBinding;
// 系统服务入口在初始化图形和网络前执行。
pub use unattended::{
    clipboard_allowed, entry as background_entry, host as broker_host, is_broker as is_host_broker,
    password as managed_host_password, share_clipboard_files, start as start_managed_host,
    status as managed_host_status,
};
// 此门控只有在端到端设备认证后调用。
pub use unattended::prepare_host_desktop;
mod capture;
// Windows 原生复制与粘贴使用 Control。
pub fn clipboard_modifier() -> enigo::Key {
    enigo::Key::Control
}
// Windows 原生托盘配置独立维护。
mod tray;
// 单实例命名管道仅在Windows平台使用。
mod instance;
// 共享单实例层只调用平台接口。
pub use instance::{instance_paths, listen_instance, notify_instance};
// DirectX 12 渲染策略由 Windows 平台独立维护。
#[path = "software_renderer.rs"]
// CPU 图形路径在 Windows 平台目录独立实现。
mod renderer;
// 共享 UI 仅调用统一的渲染配置接口。
pub use renderer::{configure_renderer, prepare_renderer};
// 向共享 UI 暴露统一平台接口。
pub use tray::{Tray, create_tray};
// 引入客户端状态所需的明确依赖。
pub use capture::capture;
// 桌面切换最多等待30秒，持续无显示输出明确报错。
pub fn desktop_recovery_limit() -> std::time::Duration {
    std::time::Duration::from_secs(30)
}
// 实现 font_paths，封装客户端状态的当前操作。
pub fn font_paths() -> &'static [&'static str] {
    // 声明或赋值客户端状态所需的明确状态。
    &["C:/Windows/Fonts/msyh.ttc", "C:/Windows/Fonts/simhei.ttf"]
    // 结束当前客户端状态分支或调用。
}
// 实现 permission_hint，封装客户端状态的当前操作。
pub fn permission_hint() -> &'static str {
    // 执行当前客户端状态步骤并保持调用顺序。
    "发行版自动启用后台被控服务；锁屏仍需输入 Windows 登录密码，RDP 会话切换时会自动重连。"
    // 结束当前客户端状态分支或调用。
}
// 实现 shortcut_key，封装客户端状态的当前操作。
pub fn shortcut_key(value: char) -> enigo::Key {
    // 按当前状态选择客户端状态处理路径。
    if value.is_ascii_alphanumeric() {
        // 声明或赋值客户端状态所需的明确状态。
        enigo::Key::Other(u32::from(value.to_ascii_uppercase()))
    // 处理当前条件未满足时的替代路径。
    } else {
        // 声明或赋值客户端状态所需的明确状态。
        enigo::Key::Unicode(value)
        // 结束当前客户端状态分支或调用。
    }
    // 结束当前客户端状态分支或调用。
}
