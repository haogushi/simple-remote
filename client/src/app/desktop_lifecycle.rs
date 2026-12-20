//! 桌面窗口与托盘生命周期：关闭隐藏，恢复聚焦，明确退出才终止程序。
use super::{App, Command, brand, egui};
// 托盘实现通过统一接口接入，平台代码保留在各自目录。
use crate::platform::{self, TrayAction};

// 桌面资源与后台业务生命周期分开维护。
impl App {
    // 在原生 UI 主线程创建品牌纹理与托盘资源。
    pub(super) fn setup_desktop(&mut self, context: &egui::Context, icon: egui::IconData) {
        // 主界面品牌纹理复用窗口图标像素。
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        // 保存纹理句柄，避免每帧重新创建 GPU 资源。
        self.brand =
            Some(context.load_texture("simple-remote-brand", image, egui::TextureOptions::LINEAR));
        // 托盘创建失败时保持主窗口正常关闭，防止留下无法恢复的隐藏进程。
        match brand::tray_icon().and_then(|icon| platform::create_tray(context, icon)) {
            // 原生托盘资源由应用持有直到明确退出。
            Ok(tray) => self.tray = Some(tray),
            // 初始化失败显示在主窗口，不静默吞掉系统错误。
            Err(error) => self.status = format!("托盘初始化失败，关闭窗口将退出：{error:#}"),
        }
    }
    // 每帧先处理原生托盘事件，再决定是否拦截主窗口关闭。
    pub(super) fn desktop_lifecycle(&mut self, context: &egui::Context) {
        // 再次双击客户端时恢复同一个根窗口，包括托盘隐藏状态。
        if self
            .instance
            .as_ref()
            .is_some_and(|instance| instance.take_activation())
        {
            // 此命令不会创建第二条后台设备登记。
            context
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
            // 兼容此前手动最小化的情况。
            context.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
            // 将现有窗口置于前台供用户继续使用。
            context.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        // 有界通道最多保留少量点击，处理不会阻塞事件循环。
        while let Some(action) = self.tray.as_ref().and_then(|tray| tray.action()) {
            // 平台只负责报告意图，窗口操作全部在 UI 主线程执行。
            match action {
                // 打开主界面恢复窗口可见性和键盘焦点。
                TrayAction::Open => {
                    // 恢复被关闭按钮隐藏的根窗口。
                    context.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Visible(true),
                    );
                    // 同时处理用户先前手动最小化的情况。
                    context.send_viewport_cmd_to(
                        egui::ViewportId::ROOT,
                        egui::ViewportCommand::Minimized(false),
                    );
                    // 将主窗口带回可交互状态。
                    context
                        .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
                // 用户明确从托盘退出时停止后台并结束根窗口。
                TrayAction::Quit => {
                    // 标记此次关闭为真实退出，避免再次隐藏到托盘。
                    self.quitting = true;
                    // 通知后台释放连接与会话资源。
                    self.command(Command::Shutdown);
                    // 根窗口退出后 eframe 回收托盘和其他视口。
                    context
                        .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
                }
            }
        }
        // 只有托盘可用且用户没有明确退出时，关闭按钮才表示隐藏。
        if !self.quitting
            && self.tray.is_some()
            && context.input(|input| input.viewport().close_requested())
        {
            // 取消系统关闭事件，保留后台在线登记和已有会话。
            context
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::CancelClose);
            // 从任务栏隐藏主窗口，由托盘作为恢复入口。
            context.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Visible(false),
            );
        }
    }
}
