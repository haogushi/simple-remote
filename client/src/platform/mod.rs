//! 平台目录只提供各自系统能力；共享业务不得嵌入系统条件分支。
#[cfg(target_os = "windows")]
// 声明当前项的目标平台、派生能力或静态约束。
#[path = "windows/mod.rs"]
// 声明独立模块，保持职责与平台边界。
mod current;
// 声明当前项的目标平台、派生能力或静态约束。
#[cfg(target_os = "macos")]
// 声明当前项的目标平台、派生能力或静态约束。
#[path = "macos/mod.rs"]
// 声明独立模块，保持职责与平台边界。
mod current;
// 声明当前项的目标平台、派生能力或静态约束。
#[cfg(target_os = "linux")]
// 声明当前项的目标平台、派生能力或静态约束。
#[path = "linux/mod.rs"]
// 声明独立模块，保持职责与平台边界。
mod current;
// 声明独立模块，保持职责与平台边界。
pub mod desktop;
// 系统剪贴板通过跨平台安全库适配，专有系统调用不进入共享业务。
pub mod clipboard;
// 单实例锁与原生激活通道分层维护。
pub mod instance;
// 共享层按目标平台选择私有IPC实现。
pub use current::{instance_paths, listen_instance, notify_instance};
// Windows 和 macOS 共用原生库的事件与资源封装。
#[cfg(any(target_os = "windows", target_os = "macos"))]
// 平台原生差异仍在各自目录配置。
mod native_tray;
// 所有平台向主线程报告相同的有限托盘操作。
pub enum TrayAction {
    // 恢复隐藏的主窗口。
    Open,
    // 明确退出后台应用。
    Quit,
}
// 引入客户端状态所需的明确依赖。
pub use current::{Tray, capture, create_tray, font_paths, permission_hint, shortcut_key};
// 原生后端由目标平台选择，主界面不混入平台条件。
pub use current::{configure_renderer, prepare_renderer};
// Cmd/Ctrl 的平台选择保留在各自平台目录。
pub use current::clipboard_modifier;
// 无人值守能力由各平台入口分派。
pub use current::{
    DesktopBinding, background_entry, broker_host, clipboard_allowed, is_host_broker,
    managed_host_password, managed_host_status, share_clipboard_files, start_managed_host,
};
// 共享恢复状态机不直接判断平台或调用 Win32。
pub use current::desktop_recovery_limit;
// 私有会话接管不改变主控与被控的桌面流协议。
pub use current::prepare_host_desktop;
// 平台配置扩展不能混入共享协议类型。
pub use current::load_client_config;
// Windows TOML 解析规则在本机使用合成配置执行回归。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/host_config.rs"]
mod host_config_tests;
// 只用合成数据验证安装升级，不触碰本机用户或服务。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/unattended/setup.rs"]
mod windows_setup_tests;
// 自动登录只在合成控件上回归，不操作 macOS 当前桌面。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/login_fields.rs"]
mod login_fields_tests;
// 并发重连提交闸门只在临时目录测试。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/login_attempt.rs"]
mod login_attempt_tests;
// 原生线程生命周期用合成闭包验证，自动测试不访问桌面。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/login_probe.rs"]
mod login_probe_tests;
// 空画面检查在本机使用合成像素测试，不采集真实桌面。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/frame_check.rs"]
mod frame_check_tests;
// Windows 状态机可在本机回归，不调用原生 Windows 服务或桌面。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/session_policy.rs"]
mod session_policy_tests;
// 管道分帧和已读确认只用内存传输测试，不操作真实 Windows 服务。
#[cfg(all(test, not(target_os = "windows")))]
#[path = "windows/pipe_protocol.rs"]
mod pipe_protocol_tests;
