//! 固定顶部栏：左侧品牌，右上角登录入口或当前账号。
use super::{App, Command, egui, theme};

// 账号入口独立于可滚动内容，始终位于窗口右上角。
impl App {
    // 在固定顶部面板绘制品牌与账户操作。
    pub(super) fn account_header(&mut self, ui: &mut egui::Ui) {
        // 顶栏使用局部紧凑样式，正文输入框高度保持原样。
        super::chrome::compact(ui);
        // 在按钮之前建立背景拖动交互，控件仍正常接收点击。
        super::chrome::drag_region(ui);
        // 将品牌与账户操作放到同一水平行。
        ui.horizontal(|ui| {
            // 品牌符号与黑金标题组成完整的应用标识。
            if let Some(brand) = &self.brand {
                // 用固定尺寸保持窗口右上角登录入口的空间。
                ui.add(egui::Image::new(brand).fit_to_exact_size(egui::vec2(20.0, 20.0)));
            }
            // 品牌标题保持统一的黑金视觉。
            ui.label(
                egui::RichText::new("Simple Remote")
                    .size(14.0)
                    .strong()
                    .color(theme::GOLD),
            );
            // 剩余空间从右向左排列，使账户操作贴近窗口右侧。
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // 主窗口关闭仍由桌面生命周期转为托盘隐藏。
                if super::chrome::controls(ui) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                // 已登录时在相同位置显示账号和退出操作。
                if self.logged_in {
                    // 从右侧开始先放置退出入口。
                    if ui.small_button("退出").clicked() {
                        // 后台撤销令牌并终止本客户端发起的控制会话。
                        self.command(Command::Logout);
                        // 退出登录禁止旧会话的迟到成功事件重新打开远控窗口。
                        self.connection_requested = false;
                        // 即时更新界面，避免继续开放新的控制操作。
                        self.logged_in = false;
                        // 主界面状态与账号入口同步。
                        self.status = "已退出登录".into();
                    }
                    // 当前用户名不再显示在设备码输入区域。
                    ui.label(&self.username);
                } else {
                    // 未登录时只展示一个紧凑的金色登录按钮。
                    if ui.add(theme::primary("登录")).clicked() {
                        // 点击后才创建居中的账户密码弹窗。
                        self.login_open = true;
                        // 不沿用上次认证错误。
                        self.login_error.clear();
                        // 打开时自动定位账号或密码输入框。
                        self.login_focus = true;
                        // 新一次登录不保留之前取消的密码。
                        self.login_password.clear();
                    }
                }
            });
        });
    }
}
