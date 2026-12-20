//! 窗口、主界面与托盘使用同一品牌来源，尺寸资源在打包前生成。
use anyhow::Result;
// 图像解码后转换为 eframe 原生图标所需像素格式。
use eframe::egui;

// 主窗口和界面品牌使用清晰的 256 像素图标。
pub fn window_icon() -> Result<egui::IconData> {
    // 编译时嵌入资源，安装后无需依赖额外文件路径。
    decode(include_bytes!("../../assets/app-icon.png"))
}
// 托盘单独使用小尺寸，保证系统状态栏缩放清晰。
pub fn tray_icon() -> Result<egui::IconData> {
    // 托盘像素与主窗口来自同一黑金 Logo。
    decode(include_bytes!("../../assets/tray-icon.png"))
}
// 对两个资源使用一致的标准 PNG 解码。
fn decode(bytes: &[u8]) -> Result<egui::IconData> {
    // 图像仅来自项目内嵌资源，不读取用户输入。
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?.to_rgba8();
    // 宽高由实际 PNG 声明确定。
    let (width, height) = image.dimensions();
    // 返回原生窗口与托盘共同使用的数据形式。
    Ok(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}
