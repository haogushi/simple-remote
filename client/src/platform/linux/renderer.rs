//! Linux 后续平台使用 Vulkan 图形路径，保留未验收状态。
// 后续 Linux 使用系统原生驱动。
pub struct RendererRuntime;
// 保持统一平台初始化接口。
pub fn prepare_renderer() -> anyhow::Result<RendererRuntime> {
    // 此平台图形流程仍待后续验收。
    Ok(RendererRuntime)
}
pub fn configure_renderer(options: &mut eframe::NativeOptions) {
    // 共享 UI 不绑定 OpenGL 版本。
    options.renderer = eframe::Renderer::Wgpu;
    // Vulkan 可以由系统硬件或软件驱动提供。
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // Linux 平台图形实现独立于 Windows 与 macOS。
        setup.instance_descriptor.backends = eframe::wgpu::Backends::VULKAN;
    }
}
