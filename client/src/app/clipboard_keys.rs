//! 远控画面接管界面框架的剪贴板快捷键，兼容文件剪贴板没有 Paste 事件的情况。
use super::egui;
// 只传递固定动作，不传界面框架截取的正文或图片副本。
use simple_remote_core::protocol::ClipboardAction;

// 每个远控窗口独立记录按下时是否已经转发粘贴。
#[derive(Default)]
pub(super) struct ClipboardKeys {
    // 释放 V 时避免把同一次文字/图片粘贴再执行一遍。
    paste_forwarded: bool,
}
// 不读取真实系统剪贴板，文件快照由认证后的后台线程处理。
impl ClipboardKeys {
    // 布尔值表示事件已消费，避免后续普通按键逻辑重复发送。
    pub fn handle(&mut self, event: &egui::Event) -> (bool, Option<ClipboardAction>) {
        // 复制、剪切事件是框架对 Ctrl/Cmd 快捷键的转换结果。
        match event {
            // 复制仍由被控应用决定选择内容。
            egui::Event::Copy => (true, Some(ClipboardAction::Copy)),
            // 文件跨设备传输只复制，不从原位置自动删除。
            egui::Event::Cut => (true, Some(ClipboardAction::Cut)),
            // 不使用框架读取的文本，因为文件/图片必须经过同一同步流程。
            egui::Event::Paste(_) | egui::Event::PasteImage(_) => {
                self.paste_forwarded = true;
                (true, Some(ClipboardAction::Paste))
            }
            // 文件列表不能转换为框架 Paste 事件，但释放 V 仍会到达。
            egui::Event::Key {
                key: egui::Key::V,
                pressed: false,
                modifiers,
                ..
            } if modifiers.command || self.paste_forwarded => {
                // 文本/图片已在按下时转发，文件则在释放时补发一次。
                let action = (!self.paste_forwarded).then_some(ClipboardAction::Paste);
                // 下一次快捷键重新判断。
                self.paste_forwarded = false;
                // 此释放不能再作为普通远端 V 键处理。
                (true, action)
            }
            // 框架未截获的平台也可直接使用固定动作。
            egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.command && matches!(key, egui::Key::C | egui::Key::X | egui::Key::V) => {
                // 各平台使用相同语义，被控端自行选择 Ctrl 或 Cmd。
                let action = match key {
                    egui::Key::C => ClipboardAction::Copy,
                    egui::Key::X => ClipboardAction::Cut,
                    _ => {
                        self.paste_forwarded = true;
                        ClipboardAction::Paste
                    }
                };
                // 不再发送重复的普通字符键。
                (true, Some(action))
            }
            // 其他键仍走已有低延迟输入路径。
            _ => (false, None),
        }
    }
}

// 原生快捷键转换回归不读取真实系统剪贴板。
#[cfg(test)]
mod tests {
    // 使用生产转换器模拟框架截获行为。
    use super::*;
    // 文件没有 Paste 事件时仍能粘贴，文本不能在 V 释放时再执行一次。
    #[test]
    fn file_paste_release_and_text_paste_press_each_forward_once() {
        // 模拟按住 Ctrl/Cmd 释放 V，框架只发出这个事件。
        let release = egui::Event::Key {
            key: egui::Key::V,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers {
                command: true,
                ctrl: true,
                ..Default::default()
            },
        };
        // 每个远控窗口独立维护状态。
        let mut keys = ClipboardKeys::default();
        // 文件剪贴板需要在释放时补发一次。
        assert_eq!(keys.handle(&release), (true, Some(ClipboardAction::Paste)));
        // 文本已经有框架转换后的 Paste 事件。
        assert_eq!(
            keys.handle(&egui::Event::Paste("原文不会被转发".into())),
            (true, Some(ClipboardAction::Paste))
        );
        // 对应释放事件只清理状态。
        assert_eq!(keys.handle(&release), (true, None));
        // 复制和剪切仍需转发到被控应用。
        assert_eq!(
            keys.handle(&egui::Event::Copy),
            (true, Some(ClipboardAction::Copy))
        );
        // 剪切只是固定键动作，不在本机执行文件删除。
        assert_eq!(
            keys.handle(&egui::Event::Cut),
            (true, Some(ClipboardAction::Cut))
        );
    }
}
