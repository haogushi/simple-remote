//! Linux 托盘尚未交付；不创建不可恢复的隐藏窗口。
pub struct Tray;
// 保持统一平台接口，但不宣称已实现 Linux 托盘。
impl Tray {
    // 当前无原生托盘资源或事件。
    pub fn action(&self) -> Option<crate::platform::TrayAction> {
        // 没有托盘事件需要处理。
        None
    }
}
// 显式报告能力未就绪，使主窗口关闭仍能正常退出。
pub fn create_tray(_: &eframe::egui::Context, _: eframe::egui::IconData) -> anyhow::Result<Tray> {
    // 后续 Linux 阶段再接入桌面环境的状态通知能力。
    anyhow::bail!("Linux 托盘尚未实现")
}
