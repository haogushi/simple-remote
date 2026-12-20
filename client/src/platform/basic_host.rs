//! 未使用 Windows 系统服务的平台继续通过当前用户桌面运行。
use anyhow::Result;
// 平台适配只接收配置类型，不修改节点协议。
use simple_remote_core::config::ClientConfig;
// 非 Windows 平台保留原有配置格式，不解析 Windows 登录字段。
pub fn load_client_config(path: &std::path::Path) -> Result<ClientConfig> {
    simple_remote_core::config::load(path)
}
// 其他平台无需在入口分派 Windows 服务命令。
pub fn background_entry() -> Result<bool> {
    Ok(false)
}
// 平台差异由此静态选择，不能在共享桌面层放原生调用。
pub fn start_managed_host(_: &ClientConfig, _: &str, _: &str, _: &str) -> Result<bool> {
    Ok(false)
}
// 普通用户后台没有独立服务状态。
pub fn managed_host_status() -> Result<String> {
    Ok("当前用户桌面被控".into())
}
// 没有服务时密码仍由原系统凭据库和本机后台维护。
pub fn managed_host_password(_: &str, _: &str) -> Result<()> {
    Ok(())
}
// 现有会话直接进入共享设备认证流程。
pub fn is_host_broker() -> bool {
    false
}
// 此分支永远不会在非服务平台调用，仍返回可追踪错误。
pub async fn broker_host(_: String, _: String, _: String) -> Result<()> {
    anyhow::bail!("当前平台没有系统被控服务")
}
// 其他平台无需通过 Windows 服务恢复桌面输出。
pub async fn prepare_host_desktop() -> Result<()> {
    Ok(())
}
// 普通已认证用户桌面保持默认剪贴板互通。
pub fn clipboard_allowed() -> bool {
    true
}
// macOS 和 Linux 权限失败继续立即报告，不能伪装桌面权限正常。
pub fn desktop_recovery_limit() -> std::time::Duration {
    std::time::Duration::ZERO
}
// 普通用户的私有缓存已属于当前登录用户。
pub fn share_clipboard_files(_: &std::path::Path) -> Result<()> {
    Ok(())
}
// 其他平台由原生桌面库管理上下文，不执行 Windows 桌面切换。
pub struct DesktopBinding;
impl DesktopBinding {
    // 仍在设备认证完成后创建，保持统一生命周期。
    pub fn open() -> Result<Self> {
        Ok(Self)
    }
    // 非Windows输入继续使用原平台系统授权，不引入Windows桌面权限语义。
    pub fn open_input() -> Result<Self> {
        Self::open()
    }
    // 返回 false 表示没有额外桌面代数变化。
    pub fn refresh(&mut self) -> Result<bool> {
        Ok(false)
    }
}
