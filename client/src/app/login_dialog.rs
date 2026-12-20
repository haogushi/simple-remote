//! 点击登录后显示黑金模态表单，认证成功关闭，失败保留并允许重试。
use super::{App, Command, egui, theme};

// 登录表单与主窗口布局分离，避免主界面常驻账号密码输入框。
impl App {
    // 展示当前登录弹窗；初始状态不创建遮罩或表单控件。
    pub(super) fn login_dialog(&mut self, context: &egui::Context) {
        // 未打开或已完成登录时无需显示登录弹窗。
        if !self.login_open || self.logged_in {
            // 将本帧控制权交还主界面。
            return;
        }
        // 收集按钮操作后统一处理关闭，避免闭包借用影响弹窗状态。
        let mut cancel = false;
        // 使用真正的模态遮罩阻止账号输入期间操作背景。
        let response = egui::Modal::new(egui::Id::unique("account-login"))
            // 深色遮罩保持黑金主题，同时弱化背景内容。
            .backdrop_color(egui::Color32::from_black_alpha(180))
            // 表单在当前原生主窗口居中显示。
            .show(context, |ui| {
                // 限制弹窗宽度，在较小主窗口中也保留适当边距。
                ui.set_width((context.content_rect().width() - 64.0).clamp(240.0, 320.0));
                // 输入框与按钮之间保持易读的垂直间距。
                ui.spacing_mut().item_spacing = egui::vec2(10.0, 12.0);
                // 标题沿用主界面的香槟金强调色。
                ui.heading(egui::RichText::new("账号登录").color(theme::GOLD));
                // 说明登录只用于发起远程控制。
                ui.weak("登录后可控制其他设备");
                // 发送期间冻结表单，避免认证账号与显示账号不一致。
                ui.add_enabled_ui(!self.logging_in, |ui| {
                    // 账户标签与占位提示同时表达输入用途。
                    ui.label("账号");
                    // 单行账户输入保留上次使用的用户名。
                    let account = ui.add(
                        egui::TextEdit::singleline(&mut self.username)
                            .hint_text("请输入账号")
                            .desired_width(f32::INFINITY),
                    );
                    // 密码始终使用掩码显示。
                    ui.label("密码");
                    // 密码仅留在当前表单内存中，提交结束或取消后清理。
                    let password = ui.add(
                        egui::TextEdit::singleline(&mut self.login_password)
                            .password(true)
                            .hint_text("请输入密码")
                            .desired_width(f32::INFINITY),
                    );
                    // 打开时优先补齐账号，已有账号时直接定位密码。
                    if self.login_focus {
                        // 未填写账号时先定位账户输入框。
                        if self.username.is_empty() {
                            // 只在打开或失败重试时申请焦点，避免每帧抢焦点。
                            account.request_focus();
                        } else {
                            // 已有账号时方便直接输入或修正密码。
                            password.request_focus();
                        }
                        // 本次焦点初始化已完成。
                        self.login_focus = false;
                    }
                });
                // 错误原因展示在表单内，保留重试所需上下文。
                if !self.login_error.is_empty() {
                    // 颜色使用主题提供的错误色，确保深色背景下可读。
                    ui.colored_label(ui.visuals().error_fg_color, &self.login_error);
                }
                // 后台未初始化时明确说明当前无法提交。
                if self.sender.is_none() {
                    // 引导用户先处理主界面已经给出的配置或凭据错误。
                    ui.weak("客户端尚未就绪，请先处理主界面提示的问题。");
                }
                // 登录期间给出持续反馈，并限制重复提交。
                if self.logging_in {
                    // 忙碌图标和文字一起表达正在等待服务端。
                    ui.horizontal(|ui| {
                        // 使用原生主题自带的等待动画。
                        ui.spinner();
                        // 认证超时由后台请求统一控制。
                        ui.label("正在登录…");
                    });
                }
                // 只有后台可用且表单完整时才接受点击或回车。
                let ready = self.sender.is_some()
                    && !self.logging_in
                    && !self.username.trim().is_empty()
                    && !self.login_password.is_empty();
                // 将回车与按钮提交合并，单帧最多发起一次认证。
                let enter = ready && ui.input(|input| input.key_pressed(egui::Key::Enter));
                // 取消与主操作并列显示，登录期间避免悬空认证结果。
                ui.horizontal(|ui| {
                    // 取消不会影响被控设备的在线登记。
                    cancel = ui
                        .add_enabled(!self.logging_in, egui::Button::new("取消"))
                        .clicked();
                    // 主操作沿用黑金主题按钮样式。
                    let submit = ui.add_enabled(ready, theme::primary("登录")).clicked();
                    // 点击或回车通过同一个提交路径处理。
                    if submit || enter {
                        // 去除意外输入的账号两侧空白。
                        self.username = self.username.trim().to_owned();
                        // 发送克隆的凭据，当前表单继续受忙碌状态保护。
                        let command =
                            Command::Login(self.username.clone(), self.login_password.clone());
                        // 队列错误直接留在弹窗内，避免出现永久等待状态。
                        if let Some(sender) = &self.sender {
                            // 使用非阻塞投递，界面线程不等待网络。
                            match sender.try_send(command) {
                                // 投递成功才进入登录中的状态。
                                Ok(()) => {
                                    // 立即阻止双击或连续回车重复提交。
                                    self.logging_in = true;
                                    // 新提交开始后清理旧的认证错误。
                                    self.login_error.clear();
                                }
                                // 用户可以稍后直接重试，不需要关闭重开弹窗。
                                Err(_) => self.login_error = "操作队列繁忙，请稍后重试".into(),
                            }
                        }
                    }
                });
            });
        // 空闲时允许取消、点击遮罩或按 Escape 关闭。
        if !self.logging_in && (cancel || response.should_close()) {
            // 关闭只改变登录表单状态，不影响免登录被控功能。
            self.login_open = false;
            // 主动取消后不保留未提交的密码。
            self.login_password.clear();
            // 重新打开时从干净的错误状态开始。
            self.login_error.clear();
        }
    }
}
