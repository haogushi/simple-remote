//! 构建入口只分派目标平台；Windows 专属清单逻辑保留在 Windows 目录。
#[path = "src/platform/windows/build.rs"]
// 独立平台构建模块不依赖运行时桌面能力。
mod windows;

// 根据实际目标系统选择平台构建步骤。
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 只有 Windows 目标需要嵌入 UAC 与 DPI 清单。
    if std::env::var("CARGO_CFG_TARGET_OS")? == "windows" {
        // 平台清单由对应平台模块生成与链接。
        windows::configure()?;
    }
    // 其他平台维持各自原生打包流程。
    Ok(())
}
