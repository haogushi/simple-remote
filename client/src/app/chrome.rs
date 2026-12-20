//! 无原生装饰的窗口统一提供拖动、最小化、最大化和关闭操作。
use super::egui;

// 普通窗口和全屏浮层共享同一紧凑高度，单位为逻辑像素。
pub const HEIGHT: f32 = 32.0;
// 扣除上下各四像素内边距，控件占据24像素。
const ROW_HEIGHT: f32 = 24.0;
// 标题栏样式只修改当前Ui，不改变表单和弹窗的点击区域。
pub fn compact(ui: &mut egui::Ui) {
    // 明确限制右侧布局可用高度，避免继承浮层的大块剩余空间。
    ui.set_height(ROW_HEIGHT);
    // 顶栏按钮不沿用正文32像素最小高度。
    ui.spacing_mut().interact_size.y = ROW_HEIGHT;
    // 缩小按钮和标签间留白。
    ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
    // 横向分隔保持紧凑且仍便于识别。
    ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
}
// 标题栏面板和全屏浮层使用相同边距，避免显隐时高度不一致。
pub fn frame() -> egui::Frame {
    // 黑金底色上只保留必要的拖动与按钮区域。
    egui::Frame::new()
        .fill(super::theme::BACKGROUND)
        .inner_margin(egui::Margin::symmetric(8, 4))
}

// 后绘制的按钮拥有交互优先级，背景拖动区域不会吞掉控件点击。
pub fn drag_region(ui: &mut egui::Ui) {
    // 标题栏整块空白也能拖动原生窗口。
    let response = ui.interact(
        // 浮层的可用高度可能无限，只允许实际标题栏高度接收拖动。
        egui::Rect::from_min_size(
            ui.max_rect().min,
            egui::vec2(ui.available_width(), ROW_HEIGHT),
        ),
        ui.scope_id().with("window-drag"),
        egui::Sense::click_and_drag(),
    );
    // 双击与系统窗口栏一样切换最大化。
    if response.double_clicked() {
        // 全屏由单独操作控制，不在双击时改变它。
        let maximized = ui
            .ctx()
            .input(|input| input.viewport().maximized.unwrap_or(false));
        // 原生窗口负责实际显示状态。
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    }
    // 只在拖动开始时发送原生拖动命令。
    if response.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}
// 返回关闭按钮是否点击，由调用者区分隐藏到托盘和手动断开。
pub fn controls(ui: &mut egui::Ui) -> bool {
    // 关闭意图不直接退出应用。
    let mut close = false;
    // 当前布局为从右到左，关闭按钮位于最右侧。
    if window_button(ui, 0, "关闭").clicked() {
        close = true;
    }
    // 最大化按钮使用当前原生状态作为切换依据。
    if window_button(ui, 1, "最大化 / 还原").clicked() {
        // 全屏时优先恢复普通窗口。
        let full = ui
            .ctx()
            .input(|input| input.viewport().fullscreen.unwrap_or(false));
        // 全屏和最大化是两个不同的原生状态。
        if full {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        } else {
            // 普通窗口保持标准最大化语义。
            let maximized = ui
                .ctx()
                .input(|input| input.viewport().maximized.unwrap_or(false));
            // 交由窗口管理器调整尺寸。
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
    }
    // 最小化不会结束远控会话。
    if window_button(ui, 2, "最小化").clicked() {
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
    // 根窗口和远控窗口分别处理关闭意图。
    close
}
// 原生操作符号直接绘制，避免字体缺字显示方块或字号撑高按钮。
fn window_button(ui: &mut egui::Ui, icon: u8, tooltip: &str) -> egui::Response {
    // 每个按钮占固定紧凑空间，保留可点击宽度。
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(32.0, ROW_HEIGHT), egui::Sense::click());
    // 悬停时才显示按钮底色，普通状态减少边框干扰。
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 3, ui.visuals().widgets.hovered.bg_fill);
    }
    // 小尺寸线条图标不依赖任何平台字体。
    let symbol = egui::Rect::from_center_size(rect.center(), egui::vec2(10.0, 10.0));
    // 与正文同色，悬停时由按钮底色提供反馈。
    let stroke = egui::Stroke::new(1.0, ui.visuals().text_color());
    // 三个固定图标保持标准窗口语义。
    match icon {
        // 关闭使用两条对角线。
        0 => {
            ui.painter()
                .line_segment([symbol.left_top(), symbol.right_bottom()], stroke);
            ui.painter()
                .line_segment([symbol.right_top(), symbol.left_bottom()], stroke);
        }
        // 最大化使用空心小矩形，绝不填成大方块。
        1 => {
            ui.painter()
                .rect_stroke(symbol, 0, stroke, egui::StrokeKind::Inside);
        }
        // 最小化使用中央水平线。
        _ => {
            ui.painter()
                .line_segment([symbol.left_center(), symbol.right_center()], stroke);
        }
    }
    // 保留可访问名称和操作提示。
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    // 调用者负责具体的窗口操作。
    response.on_hover_text(tooltip)
}
