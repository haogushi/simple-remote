//! 设备码支持手动填写；有历史时才显示下拉选择器，选择后同步恢复设备码与密码。
use super::{App, egui};

// 历史选择与输入框集中维护，避免在主界面插入常驻记录列表。
impl App {
    // 绘制设备码输入和可选的历史下拉，空历史不展示额外提示。
    pub(super) fn device_input(&mut self, ui: &mut egui::Ui) {
        // 只复制非敏感设备码，密码在用户选中后才从系统凭据库读取。
        let history = self
            .storage
            .as_ref()
            .map(|storage| storage.state.history.clone())
            .unwrap_or_default();
        // 暂存下拉操作，绘制完成后再更新设备和凭据状态。
        let mut selected = None;
        // 删除入口放入下拉菜单内，不占用主界面空间。
        let mut removed = None;
        // 下拉与设备码输入位于同一行，避免挤占密码输入区域。
        ui.horizontal(|ui| {
            // 没有历史时让手动输入框占满整行。
            let selector_width = if history.is_empty() {
                0.0
            } else {
                132.0 + ui.spacing().item_spacing.x
            };
            // 为历史选择器保留固定宽度，兼容六位新码和九位历史码。
            let input_width = (ui.available_width() - selector_width).max(80.0);
            // 手动输入始终可用，无需依赖已有历史。
            ui.add(
                egui::TextEdit::singleline(&mut self.device)
                    .hint_text("6位远程设备码")
                    .desired_width(input_width),
            );
            // 统一限制手动输入格式，历史数据也不改变设备码规则。
            self.device.retain(|character| character.is_ascii_digit());
            // 旧设备九位码仍可手动输入，其他长度由连接按钮校验拦截。
            self.device.truncate(9);
            // 没有任何已保存记录时，不创建下拉选择器或空状态提示。
            if !history.is_empty() {
                // 已选历史显示设备码，手动填写其他设备时显示历史入口文案。
                let label = if history.iter().any(|item| item.device == self.device) {
                    self.device.clone()
                } else {
                    "历史记录".into()
                };
                // 原生 egui ComboBox 提供下拉、滚动和键盘导航行为。
                egui::ComboBox::from_id_salt("remote-device-history")
                    // 与输入框一同行布局，保持主窗口紧凑。
                    .width(132.0)
                    // 较多记录在菜单内滚动，不撑高主界面。
                    .height(240.0)
                    // 选择器只显示设备码，密码不进入菜单文本。
                    .selected_text(label)
                    // 保持历史原有最近使用优先的顺序。
                    .show_ui(ui, |ui| {
                        // 全部历史均可选择，不因当前输入值隐藏其他设备。
                        for item in &history {
                            // 同一行提供设备选择和已有的单条删除操作。
                            ui.horizontal(|ui| {
                                // 重选同一设备也触发恢复，便于纠正被手工改动的密码。
                                if ui
                                    .selectable_label(self.device == item.device, &item.device)
                                    .clicked()
                                {
                                    // 仅保存选择结果，密码稍后从当前设备对应条目读取。
                                    selected = Some(item.device.clone());
                                }
                                // 保留原来的删除历史能力。
                                if ui.small_button("删除").clicked() {
                                    // 删除操作不自动连接设备。
                                    removed = Some(item.device.clone());
                                }
                            });
                        }
                    });
            }
        });
        // 选择历史后同时更新两个输入框，防止沿用其他设备的密码。
        if let Some(device) = selected {
            // 设备码来自当前选中的记录。
            self.device = device;
            // 先清理旧密码，即使读取失败也不会误用另一个设备的凭据。
            self.password.clear();
            // 系统凭据库仍是连接密码的唯一持久存储。
            if let Some(storage) = &self.storage {
                // 读取与选中设备码完全对应的历史连接密码。
                match storage.password(&self.device) {
                    // 读取成功后直接回填密码输入框。
                    Ok(password) => self.password = password,
                    // 读取失败明确提示用户补填，不做明文存储降级。
                    Err(error) => {
                        self.status = format!("读取历史连接密码失败，请手动填写：{error:#}")
                    }
                }
            }
        }
        // 删除完成后，最后一条记录消失时下一帧自动隐藏选择器。
        if let Some(device) = removed
            // 只有存在已初始化的存储时才更新记录。
            && let Some(storage) = &mut self.storage
            // 删除凭据失败时保持错误可见。
            && let Err(error) = storage.forget(&device)
        {
            // 不把失败的删除误报为成功。
            self.status = format!("删除失败：{error:#}");
        }
    }
}
