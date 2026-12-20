//! Windows 托盘选项：左键恢复窗口，右键显示菜单。
pub use crate::platform::native_tray::NativeTray as Tray;
// 系统特有选项留在 Windows 目录。
pub fn create_tray(
    context: &eframe::egui::Context,
    icon: eframe::egui::IconData,
) -> anyhow::Result<Tray> {
    // 关闭左键菜单，让左键直接恢复主窗口。
    Tray::create(context, icon, |builder| {
        builder.with_menu_on_left_click(false)
    })
}
