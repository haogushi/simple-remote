//! 远控输入按当前原生视口的焦点放行，避免旧焦点事件误屏蔽鼠标和键盘。
use eframe::egui;
// 原生窗口信息每帧刷新；嵌入视口没有该信息时才退回原始输入状态。
pub(super) fn focused(input: &egui::InputState) -> bool {
    input.viewport().focused.unwrap_or(input.focused)
}
// 使用无窗口的 egui 输入帧复现焦点事件与原生快照不一致，不注入系统键鼠。
#[cfg(test)]
mod tests {
    use super::*;
    // 陈旧的失焦事件不能吞掉已聚焦远控窗口的点击，真正失焦则必须停止转发。
    #[test]
    fn native_focus_controls_pointer_forwarding_when_event_state_is_stale() {
        let context = egui::Context::default();
        for (raw_focus, native_focus, expected) in [
            (false, Some(true), true),
            (true, Some(false), false),
            (true, None, true),
            (false, None, false),
        ] {
            // 两个焦点来源故意相反，单独按 raw.focused 判断会错误拦住第一种情况。
            let mut raw = egui::RawInput {
                focused: raw_focus,
                ..Default::default()
            };
            raw.viewports.entry(raw.viewport_id).or_default().focused = native_focus;
            raw.events.push(egui::Event::PointerButton {
                pos: egui::pos2(80.0, 80.0),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            // 事件通过真实 egui 帧处理后再按生产门控筛选，保留点击事件本身。
            let mut forwarded = 0;
            let mut output = context.run_ui(raw, |ui| {
                ui.input(|input| {
                    if focused(input) {
                        forwarded = input
                            .events
                            .iter()
                            .filter(|event| {
                                matches!(event, egui::Event::PointerButton { pressed: true, .. })
                            })
                            .count();
                    }
                });
            });
            // 无GPU的测试不上传字体纹理，必须显式释放框架产生的待处理纹理增量。
            output.textures_delta.clear();
            assert_eq!(forwarded, usize::from(expected));
        }
    }
}
