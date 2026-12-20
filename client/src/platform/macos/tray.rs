//! macOS 菜单栏选项：保留彩色黑金图标，并通过菜单恢复或退出。
pub use crate::platform::native_tray::NativeTray as Tray;
// 菜单栏行为独立于 Windows 托盘选项。
pub fn create_tray(
    context: &eframe::egui::Context,
    icon: eframe::egui::IconData,
) -> anyhow::Result<Tray> {
    // 彩色图标不作为单色模板，左键保留系统菜单栏习惯。
    Tray::create(context, icon, |builder| {
        builder.with_menu_on_left_click(true)
    })
}
