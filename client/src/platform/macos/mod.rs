//! macOS 系统适配；权限由系统隐私面板管理。
#[path = "../basic_host.rs"]
// 无系统服务的平台维持已有当前用户桌面行为。
mod host;
// 平台门面保持同一接口。
pub use host::*;
// 菜单栏托盘使用本平台的交互选项。
mod tray;
// 本机套接字与文件锁不混入共享UI。
mod instance;
// 统一对外提供单实例平台入口。
pub use instance::{instance_paths, listen_instance, notify_instance};
// Metal 图形后端在 macOS 目录内配置。
mod renderer;
// macOS 原生复制与粘贴使用 Command，不能沿用主控系统的 Ctrl。
pub fn clipboard_modifier() -> enigo::Key {
    enigo::Key::Meta
}
// 向共享 UI 暴露一致的渲染设置入口。
pub use renderer::{configure_renderer, prepare_renderer};
// 向共享 UI 暴露统一平台接口。
pub use tray::{Tray, create_tray};
pub fn capture(monitor: &xcap::Monitor) -> anyhow::Result<image::RgbaImage> {
    // 引入客户端状态所需的明确依赖。
    use anyhow::Context;
    // 执行当前客户端状态步骤并保持调用顺序。
    monitor
        // 继续完成当前客户端状态调用并保留错误传播。
        .capture_image()
        // 补充失败阶段或读取当前界面上下文。
        .context("macOS 屏幕采集失败，请授予屏幕录制权限并重启")
    // 结束当前客户端状态分支或调用。
}
// 实现 font_paths，封装客户端状态的当前操作。
pub fn font_paths() -> &'static [&'static str] {
    // 执行当前客户端状态步骤并保持调用顺序。
    &[
        // 执行当前客户端状态步骤并保持调用顺序。
        "/System/Library/Fonts/PingFang.ttc",
        // 执行当前客户端状态步骤并保持调用顺序。
        "/System/Library/Fonts/STHeiti Medium.ttc",
        // 结束当前客户端状态分支或调用。
    ]
    // 结束当前客户端状态分支或调用。
}
// 实现 permission_hint，封装客户端状态的当前操作。
pub fn permission_hint() -> &'static str {
    // 执行当前客户端状态步骤并保持调用顺序。
    "被控需在系统设置 → 隐私与安全性，允许屏幕录制与辅助功能；授权后重启应用。"
    // 结束当前客户端状态分支或调用。
}
// 实现 shortcut_key，封装客户端状态的当前操作。
pub fn shortcut_key(value: char) -> enigo::Key {
    // 声明或赋值客户端状态所需的明确状态。
    enigo::Key::Unicode(value)
    // 结束当前客户端状态分支或调用。
}
