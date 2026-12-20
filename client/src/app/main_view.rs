//! 本机凭据、登录和连接历史输入界面。
use super::*;
// 集中实现主窗口交互的生命周期和行为。
impl App {
    // 声明或赋值主窗口交互所需的明确状态。
    pub(super) fn main_ui(&mut self, ui: &mut egui::Ui) {
        // 构建当前界面控件并处理用户操作。
        ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
        // 构建当前界面控件并处理用户操作。
        ui.add_space(12.0);
        // 构建当前界面控件并处理用户操作。
        // 构建当前界面控件并处理用户操作。
        ui.label(&self.host_status);
        // 构建当前界面控件并处理用户操作。
        ui.separator();
        // 构建当前界面控件并处理用户操作。
        ui.horizontal(|ui| {
            // 构建当前界面控件并处理用户操作。
            ui.label("本机设备码");
            // 执行当前主窗口交互步骤并保持调用顺序。
            let code = self
                // 继续完成当前主窗口交互调用并保留错误传播。
                .storage
                // 继续完成当前主窗口交互调用并保留错误传播。
                .as_ref()
                // 继续完成当前主窗口交互调用并保留错误传播。
                .map(|storage| storage.state.device.as_str())
                // 继续完成当前主窗口交互调用并保留错误传播。
                .unwrap_or("未生成");
            // 构建当前界面控件并处理用户操作。
            ui.label(
                // 声明或赋值主窗口交互所需的明确状态。
                egui::RichText::new(code)
                    // 继续完成当前主窗口交互调用并保留错误传播。
                    .monospace()
                    // 继续完成当前主窗口交互调用并保留错误传播。
                    .strong()
                    // 声明或赋值主窗口交互所需的明确状态。
                    .color(theme::GOLD),
                // 结束当前主窗口交互分支或调用。
            );
            // 构建当前界面控件并处理用户操作。
            if ui
                .add_enabled(
                    self.storage.is_some() && !self.host_password.is_empty(),
                    egui::Button::new("复制").small(),
                )
                .on_hover_text("复制设备码和本机密码")
                .clicked()
            {
                // 一次分享完整连接信息，密码无论是否显示都复制真实值。
                ui.ctx()
                    .copy_text(format!("设备码：{code}\n本机密码：{}", self.host_password));
                // 提示只说明动作，不在状态栏暴露凭据。
                self.status = "设备码和本机密码已复制".into();
                // 结束当前主窗口交互分支或调用。
            }
            // 结束当前主窗口交互分支或调用。
        });
        // 构建当前界面控件并处理用户操作。
        ui.horizontal(|ui| {
            // 构建当前界面控件并处理用户操作。
            ui.label("本机密码");
            // 密码只在当前认证或系统凭据边界内使用。
            ui.monospace(if self.show_password {
                // 密码只在当前认证或系统凭据边界内使用。
                &self.host_password
            // 处理当前条件未满足时的替代路径。
            } else {
                // 执行当前主窗口交互步骤并保持调用顺序。
                "******"
                // 结束当前主窗口交互分支或调用。
            });
            // 按当前状态选择主窗口交互处理路径。
            if ui
                // 密码只在当前认证或系统凭据边界内使用。
                .small_button(if self.show_password {
                    // 执行当前主窗口交互步骤并保持调用顺序。
                    "隐藏"
                // 处理当前条件未满足时的替代路径。
                } else {
                    // 执行当前主窗口交互步骤并保持调用顺序。
                    "显示"
                    // 结束当前主窗口交互分支或调用。
                })
                // 继续完成当前主窗口交互调用并保留错误传播。
                .clicked()
            // 执行当前主窗口交互步骤并保持调用顺序。
            {
                // 密码只在当前认证或系统凭据边界内使用。
                self.show_password = !self.show_password;
                // 结束当前主窗口交互分支或调用。
            }
            // 构建当前界面控件并处理用户操作。
            if ui.small_button("更换").clicked()
                // 执行当前主窗口交互步骤并保持调用顺序。
                && let Some(storage) = &self.storage
            // 执行当前主窗口交互步骤并保持调用顺序。
            {
                // 密码只在当前认证或系统凭据边界内使用。
                match storage.change_host_password() {
                    // 向调用者返回当前主窗口交互处理结果。
                    Ok(value) => {
                        // 密码只在当前认证或系统凭据边界内使用。
                        self.host_password = value.clone();
                        // 声明或赋值主窗口交互所需的明确状态。
                        self.command(Command::Password(value));
                        // 执行当前主窗口交互步骤并保持调用顺序。
                        self.status = "本机密码已更换，下次连接生效".into();
                        // 结束当前主窗口交互分支或调用。
                    }
                    // 声明或赋值主窗口交互所需的明确状态。
                    Err(error) => self.status = format!("更换失败：{error:#}"),
                    // 结束当前主窗口交互分支或调用。
                }
                // 结束当前主窗口交互分支或调用。
            }
            // 结束当前主窗口交互分支或调用。
        });
        // 明确告知默认稳定，避免把手动更换误认为定时轮换。
        ui.weak("设备码和密码永久有效，不会自动更换");
        // 构建当前界面控件并处理用户操作。
        ui.separator();
        // 保留独立的远程设备连接区域。
        ui.label("连接远程设备");
        // 构建当前界面控件并处理用户操作。
        self.device_input(ui);
        // 密码可由历史记录自动回填，也支持手动修改。
        ui.add(
            // 密码只在当前认证或系统凭据边界内使用。
            egui::TextEdit::singleline(&mut self.password)
                // 密码只在当前认证或系统凭据边界内使用。
                .password(true)
                // 继续完成当前主窗口交互调用并保留错误传播。
                .hint_text("远程设备密码")
                // 校验或使用画面宽度边界。
                .desired_width(f32::INFINITY),
            // 结束当前主窗口交互分支或调用。
        );
        // 执行当前主窗口交互步骤并保持调用顺序。
        let enabled = self.logged_in
            // 执行当前主窗口交互步骤并保持调用顺序。
            && !self.connecting
            // 执行当前主窗口交互步骤并保持调用顺序。
            && !self.remote_open
            // 执行当前主窗口交互步骤并保持调用顺序。
            && simple_remote_core::device::valid_device_code(&self.device)
            // 密码只在当前认证或系统凭据边界内使用。
            && !self.password.is_empty();
        // 按当前状态选择主窗口交互处理路径。
        if ui
            // 继续完成当前主窗口交互调用并保留错误传播。
            .add_enabled(
                // 执行当前主窗口交互步骤并保持调用顺序。
                enabled,
                // 声明或赋值主窗口交互所需的明确状态。
                theme::primary(if self.connecting {
                    // 执行当前主窗口交互步骤并保持调用顺序。
                    "连接中…"
                // 处理当前条件未满足时的替代路径。
                } else {
                    // 执行当前主窗口交互步骤并保持调用顺序。
                    "连接"
                    // 结束当前主窗口交互分支或调用。
                })
                // 校验或使用画面宽度边界。
                .min_size(egui::vec2(ui.available_width(), 36.0)),
                // 结束当前主窗口交互分支或调用。
            )
            // 继续完成当前主窗口交互调用并保留错误传播。
            .clicked()
        // 执行当前主窗口交互步骤并保持调用顺序。
        {
            // 按当前状态选择主窗口交互处理路径。
            if self
                // 继续完成当前主窗口交互调用并保留错误传播。
                .storage
                // 继续完成当前主窗口交互调用并保留错误传播。
                .as_ref()
                // 继续完成当前主窗口交互调用并保留错误传播。
                .is_some_and(|storage| storage.state.device == self.device)
            // 执行当前主窗口交互步骤并保持调用顺序。
            {
                // 执行当前主窗口交互步骤并保持调用顺序。
                self.status = "请连接另一台设备".into();
            // 处理当前条件未满足时的替代路径。
            } else {
                // 复用远端画面纹理以避免积压。
                self.texture = None;
                // 执行当前主窗口交互步骤并保持调用顺序。
                self.connecting = true;
                // 标记用户本次确实请求了控制，迟到事件不得复活已取消会话。
                self.connection_requested = true;
                // 密码只在当前认证或系统凭据边界内使用。
                self.command(Command::Connect(self.device.clone(), self.password.clone()));
                // 结束当前主窗口交互分支或调用。
            }
            // 结束当前主窗口交互分支或调用。
        }
        // 构建当前界面控件并处理用户操作。
        ui.label(&self.status);
        // 构建当前界面控件并处理用户操作。
        ui.add_space(5.0);
        // 构建当前界面控件并处理用户操作。
        ui.small(crate::platform::permission_hint());
        // 结束当前主窗口交互分支或调用。
    }
    // 结束当前主窗口交互分支或调用。
}
