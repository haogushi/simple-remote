//! Windows 使用随包提供的 SwiftShader CPU Vulkan，不依赖 OpenGL 或 DirectX 适配器。
use anyhow::{Context, Result, ensure};
// 所有系统加载操作只调用安全封装。
use winsafe::HINSTANCE;
// 加载前核对固定来源组件的摘要。
use sha2::{Digest, Sha256};
// 标准 wgpu 负责真实图形呈现。
use eframe::{NativeOptions, egui_wgpu::WgpuSetup, wgpu};
// 适配器回调跨初始化线程共享。
use std::sync::Arc;

// 来源与许可保存在软件运行库目录。
const SHA256: &str = "e7ec19c0508a16568a37e18ee4565f5823fcb4473851f23e7b9c8c963de0c058";
// 动态库生命周期必须覆盖全部 wgpu 资源。
pub struct RendererRuntime {
    // 原生库在图形资源释放后由 RAII 回收。
    _library: winsafe::guard::FreeLibraryGuard,
}
// 启动前加载固定 CPU 组件，不更改系统驱动或全局环境。
pub fn prepare_renderer() -> Result<RendererRuntime> {
    // 运行库必须与便携包一起完整解压。
    let path = simple_remote_core::config::executable_dir()?.join("renderer/vulkan-1.dll");
    // 缺少组件时返回可操作的解压提示。
    let metadata =
        std::fs::metadata(&path).context("缺少内置 CPU 渲染器，请完整解压新的客户端 ZIP")?;
    // 限制组件大小，避免读取异常的大文件。
    ensure!(
        metadata.len() == 5_396_992,
        "内置 CPU 渲染器大小不匹配，请重新解压客户端"
    );
    // 核对摘要，禁止加载同名替换组件。
    ensure!(
        format!("{:x}", Sha256::digest(std::fs::read(&path)?)) == SHA256,
        "内置 CPU 渲染器摘要不匹配，请重新解压客户端"
    );
    // 完整路径确保加载来自当前包。
    let binary = path.canonicalize()?;
    // 禁止已经加载的其他同名 Vulkan 组件混入。
    if let Ok(existing) = HINSTANCE::GetModuleHandle(Some("vulkan-1.dll")) {
        // 实际模块路径必须与经过摘要校验的目标一致。
        ensure!(
            std::path::Path::new(&existing.GetModuleFileName()?).canonicalize()? == binary,
            "进程已加载其他 Vulkan 组件"
        );
    }
    // 只通过安全平台接口按绝对路径加载。
    let library =
        HINSTANCE::LoadLibrary(binary.to_str().context("软件渲染器路径不是有效 Unicode")?)
            .context("无法加载内置 CPU 渲染器")?;
    // 系统实际加载的模块不能与指定文件不同。
    ensure!(
        std::path::Path::new(&library.GetModuleFileName()?).canonicalize()? == binary,
        "软件渲染器实际加载路径不匹配"
    );
    // 验证标准入口存在，不手写 FFI 或解引用函数指针。
    library
        .GetProcAddress("vkGetInstanceProcAddr")
        .context("内置 CPU 渲染器缺少 Vulkan 入口")?;
    // 保持组件直到原生事件循环完整退出。
    Ok(RendererRuntime { _library: library })
}
// 配置独立于硬件显卡的真实 CPU 图形后端。
pub fn configure_renderer(options: &mut NativeOptions) {
    // 完全绕过原来的 OpenGL 窗口创建路径。
    options.renderer = eframe::Renderer::Wgpu;
    // 保留 eframe 的标准设备限制与呈现策略。
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // 已加载的 SwiftShader 提供完整 Vulkan 入口。
        setup.instance_descriptor.backends = wgpu::Backends::VULKAN;
        // 只接受明确的 CPU SwiftShader，避免误选未知系统驱动。
        setup.native_adapter_selector = Some(Arc::new(|adapters, surface| {
            // 同时验证身份和实际窗口呈现能力。
            adapters
                .iter()
                .find(|adapter| {
                    // 实际运行身份由 wgpu 查询。
                    let info = adapter.get_info();
                    // 找不到适配器时明确失败，不显示无绘制能力的空窗口。
                    info.device_type == wgpu::DeviceType::Cpu
                        && info.name.contains("SwiftShader")
                        && surface.is_none_or(|surface| adapter.is_surface_supported(surface))
                })
                .cloned()
                .ok_or_else(|| "内置 CPU 渲染器无法呈现当前窗口".into())
        }));
    }
}
