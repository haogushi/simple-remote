//! 黑金主题集中定义，主窗口与远控视口共享同一套颜色和控件状态。
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Stroke, TextStyle};

// 香槟金用于主操作、标题与设备码，避免大面积高饱和黄色。
pub const GOLD: Color32 = Color32::from_rgb(213, 181, 113);
// 近黑色作为页面底色，保留轻微暖调。
pub const BACKGROUND: Color32 = Color32::from_rgb(15, 14, 12);
// 输入框比背景稍亮，边界通过暗金描边表达。
const FIELD: Color32 = Color32::from_rgb(27, 25, 21);
// 正文使用暖白，保证深色背景下的可读性。
const TEXT: Color32 = Color32::from_rgb(237, 229, 212);

// 一次设置应用主题，所有原生子窗口自动继承。
pub fn apply(context: &egui::Context) {
    // 从完整暗色控件状态开始，统一覆盖品牌色。
    let mut visuals = egui::Visuals::dark();
    // 主面板和窗口内容使用一致的近黑底色。
    visuals.panel_fill = BACKGROUND;
    // 弹出区域使用略亮的暖黑，便于识别层次。
    visuals.window_fill = Color32::from_rgb(22, 20, 17);
    // 文本输入区域保持独立底色。
    visuals.extreme_bg_color = FIELD;
    // 无强调背景沿用输入区域的色阶。
    visuals.faint_bg_color = FIELD;
    // 用正文颜色覆盖默认冷白文本。
    visuals.override_text_color = Some(TEXT);
    // 窗口边框使用低亮度暗金。
    visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(86, 71, 43));
    // 圆角保持克制，适配紧凑的工具窗口。
    visuals.window_corner_radius = CornerRadius::same(10);
    // 文本选区使用金色底，配近黑文字。
    visuals.selection.bg_fill = GOLD;
    // 选区边界继续使用同一强调色。
    visuals.selection.stroke = Stroke::new(1.0, BACKGROUND);
    // 超链接和可交互文字沿用香槟金。
    visuals.hyperlink_color = GOLD;
    // 非交互区域的分隔线使用暗金色。
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(65, 55, 36));
    // 默认控件底色与页面形成轻微层次。
    visuals.widgets.inactive.bg_fill = FIELD;
    // 默认弱填充用于轻量按钮。
    visuals.widgets.inactive.weak_bg_fill = FIELD;
    // 默认边框避免抢占主按钮的视觉权重。
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(80, 66, 41));
    // 鼠标悬停时提高金色色阶。
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(58, 47, 29);
    // 悬停控件的弱填充与底色一致。
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(58, 47, 29);
    // 悬停描边清晰表达交互反馈。
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, GOLD);
    // 按下状态使用沉稳的深金色。
    visuals.widgets.active.bg_fill = Color32::from_rgb(99, 77, 39);
    // 按下状态的弱填充保持一致。
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(99, 77, 39);
    // 键盘焦点与按下状态共享金色边框。
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, GOLD);
    // 应用所有颜色状态到共享上下文。
    context.set_theme(egui::Theme::Dark);
    // 固定使用暗色主题，使系统明暗切换不会改变黑金配色。
    context.set_visuals(visuals);
    // 调整字号和操作区域，兼顾 Windows 与 Retina 显示。
    context.style_mut_of(egui::Theme::Dark, |style| {
        // 正文字号适合紧凑窗口中阅读。
        style
            // 继续完成当前客户端状态调用并保留错误传播。
            .text_styles
            // 声明或赋值客户端状态所需的明确状态。
            .insert(TextStyle::Body, FontId::proportional(14.0));
        // 标题使用更明显的字号层级。
        style
            // 继续完成当前客户端状态调用并保留错误传播。
            .text_styles
            // 声明或赋值客户端状态所需的明确状态。
            .insert(TextStyle::Heading, FontId::proportional(25.0));
        // 设备码与密码使用稳定等宽字号。
        style
            // 继续完成当前客户端状态调用并保留错误传播。
            .text_styles
            // 声明或赋值客户端状态所需的明确状态。
            .insert(TextStyle::Monospace, FontId::monospace(15.0));
        // 按钮文字与正文保持一致。
        style
            // 继续完成当前客户端状态调用并保留错误传播。
            .text_styles
            // 声明或赋值客户端状态所需的明确状态。
            .insert(TextStyle::Button, FontId::proportional(14.0));
        // 增大文本输入框高度以便点击。
        style.spacing.interact_size.y = 32.0;
        // 为按钮提供适当横向留白。
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        // 结束当前客户端状态分支或调用。
    });
    // 结束当前客户端状态分支或调用。
}

// 主操作采用金底黑字，与次要描边按钮区分层级。
pub fn primary(label: &str) -> egui::Button<'_> {
    // 通过明确文字颜色保持金色填充上的对比度。
    egui::Button::new(RichText::new(label).color(BACKGROUND).strong())
        // 金色填充只用于登录和连接等主要操作。
        .fill(GOLD)
        // 边界保持同色，避免默认浅色描边。
        .stroke(Stroke::new(1.0, GOLD))
        // 主按钮圆角与紧凑布局一致。
        .corner_radius(7)
    // 结束当前客户端状态分支或调用。
}
