//! 原生托盘的共享生命周期与事件通道；系统专属选项由平台目录配置。
use super::TrayAction;
// 统一报告托盘创建失败，避免把主窗口隐藏到不可恢复的状态。
use anyhow::Result;
// 托盘回调只投递小型有界事件，不直接操作应用状态。
use std::sync::mpsc::{self, Receiver};
// 原生图标、菜单与事件使用维护中的安全封装。
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

// 保持托盘对象存活到应用退出，并保存当前实例的事件接收端。
pub struct NativeTray {
    // 原生资源依靠 Rust 生命周期回收。
    _icon: TrayIcon,
    // 有界消息用于唤醒主窗口事件循环。
    receiver: Receiver<TrayAction>,
}
// 创建与事件读取在 UI 主线程执行，满足 Windows/macOS 原生要求。
impl NativeTray {
    // 平台目录通过闭包设置左键菜单与图标模板等系统差异。
    pub fn create(
        context: &eframe::egui::Context,
        icon: eframe::egui::IconData,
        configure: impl FnOnce(TrayIconBuilder) -> TrayIconBuilder,
    ) -> Result<Self> {
        // 菜单仅保留恢复窗口与明确退出两个必要操作。
        let menu = Menu::new();
        // 使用稳定标识将打开操作映射为应用事件。
        let open = MenuItem::with_id("simple-remote.open", "打开主界面", true, None);
        // 只有用户点击退出才真正终止后台被控能力。
        let quit = MenuItem::with_id("simple-remote.quit", "退出程序", true, None);
        // 原生菜单拥有每个条目的生命周期。
        menu.append_items(&[&open, &quit])?;
        // 窗口与托盘统一使用黑金品牌图标。
        let icon = tray_icon::Icon::from_rgba(icon.rgba, icon.width, icon.height)?;
        // 各平台只调整具体原生行为，不复制共享事件处理。
        let builder = configure(
            TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip("Simple Remote · 后台在线")
                .with_menu(Box::new(menu)),
        );
        // 创建失败向上传递，主窗口继续保留可见退出行为。
        let icon = builder.build()?;
        // 回调消息最多积累十六个操作，重复点击不会无限占用内存。
        let (sender, receiver) = mpsc::sync_channel(16);
        // 菜单回调不持有主界面借用。
        let menu_sender = sender.clone();
        // 隐藏主窗口时也可唤醒 eframe 事件循环。
        let wake = context.clone();
        // 直接注册原生回调，避免隐藏窗口暂停重绘后无法接收操作。
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            // 只响应属于当前应用的菜单标识。
            let action = match event.id.as_ref() {
                // 恢复隐藏的主窗口。
                "simple-remote.open" => Some(TrayAction::Open),
                // 明确退出请求交由主线程处理。
                "simple-remote.quit" => Some(TrayAction::Quit),
                // 不处理其他菜单组件的事件。
                _ => None,
            };
            // 仅对明确的应用操作投递消息。
            if let Some(action) = action {
                // 消息队列繁忙时丢弃重复点击，不阻塞系统菜单线程。
                let _ = menu_sender.try_send(action);
                // 唤醒隐藏窗口以完成恢复或退出操作。
                wake.request_repaint();
            }
        }));
        // 左键点击回调使用独立的上下文副本。
        let wake = context.clone();
        // Windows 支持左键恢复；macOS 平台默认左键展开原生菜单。
        TrayIconEvent::set_event_handler(Some(move |event| {
            // 按下与抬起只处理一次，兼容系统双击事件。
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                // 恢复操作仍通过 UI 主线程执行。
                let _ = sender.try_send(TrayAction::Open);
                // 主窗口不可见时也能立即处理托盘点击。
                wake.request_repaint();
            }
        }));
        // 菜单与回调就绪后才向应用报告托盘可用。
        Ok(Self {
            _icon: icon,
            receiver,
        })
    }
    // 每帧从有界通道读取待处理操作。
    pub fn action(&self) -> Option<TrayAction> {
        // 无操作时不等待，保持 UI 线程响应。
        self.receiver.try_recv().ok()
    }
}
