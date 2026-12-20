//! Linux 后续适配入口，当前仅作为桌面依赖支持的实验性实现。
#[path = "../basic_host.rs"]
// 后续平台不隐式安装任何系统服务。
mod host;
// 平台门面保持同一接口。
pub use host::*;
// Linux 未实现的托盘能力保持显式边界。
mod tray;
// 后续Linux平台保持相同的本地激活接口。
mod instance;
// 共享层不直接访问Unix套接字。
pub use instance::{instance_paths, listen_instance, notify_instance};
// 后续 Linux Vulkan 适配保留独立平台边界。
mod renderer;
// 实验性 Linux 桌面复制与粘贴使用 Control。
pub fn clipboard_modifier() -> enigo::Key {
    enigo::Key::Control
}
// 图形设置与其他平台使用相同接口。
pub use renderer::{configure_renderer, prepare_renderer};
// 后续平台接入保持与桌面 UI 相同的接口。
pub use tray::{Tray, create_tray};
pub fn capture(monitor: &xcap::Monitor) -> anyhow::Result<image::RgbaImage> {
    // 向调用者返回当前客户端状态处理结果。
    Ok(monitor.capture_image()?)
    // 结束当前客户端状态分支或调用。
}
// 实现 font_paths，封装客户端状态的当前操作。
pub fn font_paths() -> &'static [&'static str] {
    // 执行当前客户端状态步骤并保持调用顺序。
    &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"]
    // 结束当前客户端状态分支或调用。
}
// 实现 permission_hint，封装客户端状态的当前操作。
pub fn permission_hint() -> &'static str {
    // 执行当前客户端状态步骤并保持调用顺序。
    "Linux 尚未验收；Wayland 输入权限取决于桌面环境。"
    // 结束当前客户端状态分支或调用。
}
// 实现 shortcut_key，封装客户端状态的当前操作。
pub fn shortcut_key(value: char) -> enigo::Key {
    // 声明或赋值客户端状态所需的明确状态。
    enigo::Key::Unicode(value)
    // 结束当前客户端状态分支或调用。
}
