//! 全屏顶栏按真实悬停范围与离开宽限期显隐，防止按钮点击途中闪退。
use super::egui;

// 鼠标进入顶部24逻辑像素即可唤出，不要求精确碰到屏幕边缘。
const REVEAL_HEIGHT: f32 = 24.0;
// 离开后留出一秒返回或移动到子菜单，避免瞬间消失。
const HIDE_DELAY: f64 = 1.0;
// 浮层的实际范围可能受字体和缩放影响，不以固定栏高代替命中区域。
#[derive(Default)]
pub(super) struct FullscreenBar {
    // 上一帧已显示时允许完整顶栏及周边少量容差保持悬停。
    visible: bool,
    // 实际绘制范围由浮层绘制完成后更新。
    rect: Option<egui::Rect>,
    // 单调UI时间记录最后一次悬停或菜单交互。
    last_hover: Option<f64>,
}
// 主窗口与网络状态均不参与全屏顶栏计时。
impl FullscreenBar {
    // 每帧先判断显示状态，再绘制浮层并记录真实范围。
    pub(super) fn show(
        &mut self,
        context: &egui::Context,
        fullscreen: bool,
        menu_open: bool,
    ) -> bool {
        // 同一快照内读取本视口时间、指针和尺寸。
        context.input(|input| {
            // 状态机可用可控时间验证短暂指针丢失与移入移出。
            self.update(
                fullscreen,
                input.time,
                input.pointer.hover_pos(),
                input.content_rect(),
                menu_open,
                input.pointer.any_down(),
            )
        })
    }
    // 记录完整外框，包含边距和实际按钮高度。
    pub(super) fn record_rect(&mut self, rect: egui::Rect) {
        self.rect = Some(rect);
    }
    // 输入拦截与顶栏显隐使用同一实际范围，防止点击漏到远端。
    pub(super) fn contains(&self, point: egui::Pos2) -> bool {
        self.visible
            && self
                .rect
                .is_some_and(|rect| rect.expand(6.0).contains(point))
    }
    // 退出全屏或结束会话后不沿用旧窗口坐标和计时。
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
    // 菜单或按住窗口按钮时保持显示，离开后才开始隐藏宽限期。
    fn update(
        &mut self,
        fullscreen: bool,
        now: f64,
        pointer: Option<egui::Pos2>,
        viewport: egui::Rect,
        menu_open: bool,
        pointer_down: bool,
    ) -> bool {
        // 普通窗口始终显示固定栏，全屏下一次重新判断。
        if !fullscreen {
            self.reset();
            return true;
        }
        // 顶部整条宽区域接收唤出动作。
        let trigger =
            egui::Rect::from_min_size(viewport.min, egui::vec2(viewport.width(), REVEAL_HEIGHT));
        // 已展示时使用实际浮层外框和六像素容差，而不是只有顶部触发带。
        let hovered = pointer.is_some_and(|point| trigger.contains(point) || self.contains(point));
        // 持续悬停持续刷新时间，不会在停留期间自动隐藏。
        if hovered || menu_open || (self.visible && pointer_down) {
            self.last_hover = Some(now);
            self.visible = true;
        } else {
            // 短暂丢失鼠标位置也经过宽限期，防止边缘事件导致闪烁。
            self.visible = self.last_hover.is_some_and(|last| now - last < HIDE_DELAY);
        }
        // 浮层绘制逻辑读取这一帧稳定的结果。
        self.visible
    }
}

// 回归实际交互轨迹，覆盖用户反馈的难唤出和移向按钮时消失。
#[cfg(test)]
mod tests {
    // 测试只使用内存坐标和可控时钟，不访问真实桌面或凭据。
    use super::*;
    // 同一个窗口内经历顶部悬停、按钮移动、边缘丢帧与真正离开。
    #[test]
    fn hovering_buttons_keeps_bar_until_mouse_leaves_and_grace_expires() {
        // 模拟字体缩放后实际浮层比名义32像素稍高。
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        // 隐藏状态不需要先精确触顶。
        let mut bar = FullscreenBar::default();
        assert!(bar.update(
            true,
            0.0,
            Some(egui::pos2(600.0, 20.0)),
            viewport,
            false,
            false
        ));
        // 记录本帧真实外框，用于后续移动到右侧退出全屏按钮。
        bar.record_rect(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1280.0, 42.0),
        ));
        // 停留很久也保持可见，不按首次显示时间强制隐藏。
        assert!(bar.update(
            true,
            30.0,
            Some(egui::pos2(1100.0, 38.0)),
            viewport,
            false,
            false
        ));
        // 原生边缘暂时缺失一帧指针位置，不能立刻消失。
        assert!(bar.update(true, 30.05, None, viewport, false, false));
        // 重新进入按钮时重新计时。
        assert!(bar.update(
            true,
            30.1,
            Some(egui::pos2(1100.0, 38.0)),
            viewport,
            false,
            true
        ));
        // 移开后提供操作宽限期。
        assert!(bar.update(
            true,
            30.5,
            Some(egui::pos2(1100.0, 200.0)),
            viewport,
            false,
            false
        ));
        // 明确离开超过一秒后才隐藏。
        assert!(!bar.update(
            true,
            31.2,
            Some(egui::pos2(1100.0, 200.0)),
            viewport,
            false,
            false
        ));
    }
    // 右键子菜单可伸出顶栏范围，必须保持父栏。
    #[test]
    fn submenu_outside_toolbar_keeps_it_visible() {
        // 模拟全屏窗口和展开到画面区域的菜单。
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        // 菜单交互可独立维持显示。
        let mut bar = FullscreenBar::default();
        assert!(bar.update(
            true,
            1.0,
            Some(egui::pos2(200.0, 200.0)),
            viewport,
            true,
            false
        ));
        // 菜单关闭后保留相同宽限期。
        assert!(bar.update(true, 1.5, None, viewport, false, false));
        // 最终离开才恢复隐藏。
        assert!(!bar.update(true, 2.1, None, viewport, false, false));
    }
}
