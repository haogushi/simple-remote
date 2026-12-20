//! macOS 原生界面使用 Metal，避免系统弃用的 OpenGL 路径。
// macOS 使用系统框架，不加载 Windows 动态库。
pub struct RendererRuntime;
// 与其他平台保持一致的生命周期接口。
pub fn prepare_renderer() -> anyhow::Result<RendererRuntime> {
    // Metal 图形资源由 eframe 后续初始化。
    Ok(RendererRuntime)
}
pub fn configure_renderer(options: &mut eframe::NativeOptions) {
    // 使用跨平台 wgpu 界面，但本平台后端明确为 Metal。
    options.renderer = eframe::Renderer::Wgpu;
    // 保留 eframe 默认设备与呈现策略。
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // Metal 由系统框架提供，无需额外图形驱动组件。
        setup.instance_descriptor.backends = eframe::wgpu::Backends::METAL;
    }
}
