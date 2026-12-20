//! Windows 无人值守入口：系统服务负责在线，受保护辅助进程负责交互桌面。
mod ipc;
// 安装目录、服务注册和卸载只在明确启动客户端或管理命令时执行。
mod install;
// 安装向导只在受保护目录准备节点配置和原有设备身份。
mod setup;
// 会话与辅助进程的生命周期由独立模块管理。
mod worker;
// SCM 回调和本地凭据管理集中维护。
mod service;
// 已认证的原 RDP 会话通过系统组件恢复到控制台。
mod handoff;
// Windows 账号密码由被控端本地配置提供，只在认证后尝试一次登录。
mod login;
// 错误不得携带设备密码或接入密钥。
use anyhow::{Result, ensure};
// 服务设置仅包含非密码身份，秘密只写系统凭据库。
use serde::{Deserialize, Serialize};
// 并发状态均有明确所有者和上限。
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
// 原生进程与管道通过维护的安全封装访问。
use win_custody::{SecurityDescriptor, current_user_sid_string};
// 配置保持与节点现有协议兼容。
use simple_remote_core::config::ClientConfig;
// 纯会话策略不依赖原生句柄。
use super::session_policy::{Policy, Selection};

// 所有安装共用一个明确的系统服务，拒绝并行登记同一设备。
const NAME: &str = "SimpleRemoteHost";
// 管理端口仅为本机管理员与 SYSTEM 可访问的管道。
const PIPE: &str = r"\\.\pipe\SimpleRemoteHost-v1";
// 管理管道不能由普通用户或远程计算机访问。
const ADMIN_ACL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)";
// 辅助进程控制管道只有 SYSTEM 可以访问。
const SYSTEM_ACL: &str = "D:P(A;;GA;;;SY)";
// 测试或普通界面不会被错误当成服务。
static BROKER: AtomicBool = AtomicBool::new(false);
// 工作者初始禁用剪贴板，只有服务确认同一用户解锁后才打开。
static CLIPBOARD: AtomicBool = AtomicBool::new(false);
// 桌面代数让输入线程及时释放旧状态。
static EPOCH: AtomicU64 = AtomicU64::new(0);
// 文件缓存的读取权限只授予这一名登录用户。
static USER_SID: OnceLock<String> = OnceLock::new();
// 全局服务状态只在服务入口初始化一次。
static STATE: OnceLock<Arc<State>> = OnceLock::new();
// 接管后的首批纯色空桌面必须等待实际登录界面，不能当作正常首帧。
static VERIFY_SURFACE: AtomicBool = AtomicBool::new(false);

// 普通 JSON 只保存稳定设备身份和登记所有者，禁止加入密码字段。
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    // 六位设备码延续原客户端值。
    device: String,
    // 稳定身份延续原节点登记，不生成另一台设备。
    identity: String,
    // 剪贴板不能跨 Windows 用户共享。
    owner: String,
}
// 系统服务和 SCM 回调共同持有的小型状态。
struct State {
    // 缺少登记信息时服务等待本机客户端，不生成临时密码。
    profile: Mutex<Option<Profile>>,
    // 密码只驻留内存和系统凭据库。
    password: Arc<Mutex<String>>,
    // 回调更新策略，工作线程读取快照。
    policy: Mutex<Policy>,
    // 界面可查询真实上线或故障状态。
    status: Mutex<String>,
    // SCM 退出可打断所有循环。
    stop: AtomicBool,
}
// 管理操作不派生 Debug，避免密码被意外记录。
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Request {
    // 首次登记从当前用户凭据库安全移交到 SYSTEM 凭据库。
    Enroll {
        profile: Profile,
        password: String,
        session: u32,
    },
    // 用户手动改密需同步系统服务，但设备码和身份保持不变。
    Password {
        identity: String,
        password: String,
    },
    // 本地界面只读取非敏感状态。
    Status,
}
// 响应不包含任何凭据。
#[derive(Serialize, Deserialize)]
struct Response {
    // 固定错误状态明确阻止降级和重复登记。
    ok: bool,
    // UTF-8 状态只用于当前本地界面。
    status: String,
}
// 入口在图形和网络初始化之前分派服务或辅助进程。
pub fn entry() -> Result<bool> {
    // 仅精确匹配已知管理命令，普通配置路径仍交给界面。
    match std::env::args().nth(1).as_deref() {
        // 安装阶段不启动界面，不登记设备，也不接收命令行秘密。
        Some("--prepare-install") => {
            // 失败时让安装向导明确中止，不带着旧地址启动。
            setup::prepare()?;
            // 不继续进入普通客户端入口。
            Ok(true)
        }
        Some("--service") => {
            service::dispatch()?;
            Ok(true)
        }
        Some("--host-worker") => {
            worker::entry()?;
            Ok(true)
        }
        Some("--install-service") => {
            install::enroll_current()?;
            Ok(true)
        }
        Some("--uninstall-service") => {
            install::uninstall()?;
            Ok(true)
        }
        _ => Ok(false),
    }
}
// 正常发行版启动即接管被控登记；开发构建和测试不安装系统服务。
pub fn start(config: &ClientConfig, device: &str, identity: &str, password: &str) -> Result<bool> {
    // Debug 自动运行不得操作用户已有服务。
    if cfg!(debug_assertions) {
        return Ok(false);
    }
    // 用户明确卸载后保持停用，直到再次执行安装命令。
    if root()?.join("unattended.disabled").exists() {
        return Ok(false);
    }
    // 本次 UAC 授权沿用发行版管理员启动约定。
    install::ensure(config)?;
    // 敏感内容不进入命令行、环境变量或安装文件。
    let reply = ipc::request(&Request::Enroll {
        profile: Profile {
            device: device.into(),
            identity: identity.into(),
            owner: current_user_sid_string()?,
        },
        password: password.into(),
        session: win_custody::current_session_id()?,
    })?;
    // 服务失败不能悄悄再建立一个同设备登记连接。
    ensure!(reply.ok, "后台服务登记失败：{}", reply.status);
    Ok(true)
}
// 后台查询通过短超时本地管道，不读取服务凭据。
pub fn status() -> Result<String> {
    let reply = ipc::request(&Request::Status)?;
    ensure!(reply.ok, "后台服务不可用：{}", reply.status);
    Ok(reply.status)
}
// 手动改密只有服务凭据写入成功才报告完成。
pub fn password(identity: &str, value: &str) -> Result<()> {
    let reply = ipc::request(&Request::Password {
        identity: identity.into(),
        password: value.into(),
    })?;
    ensure!(reply.ok, "后台服务密码同步失败：{}", reply.status);
    Ok(())
}
// 被控登记选择原生辅助进程，其他客户端继续使用普通桌面适配。
pub fn is_broker() -> bool {
    BROKER.load(Ordering::Acquire)
}
// 辅助进程只执行已有端到端认证路径，不另开远控协议。
pub async fn host(id: String, ticket: String, password: String) -> Result<()> {
    tokio::task::spawn_blocking(move || worker::run(id, ticket, password)).await?
}
// 普通用户客户端不需要服务回执，SYSTEM 助手必须先完成认证后的桌面门控。
pub async fn prepare_host_desktop() -> Result<()> {
    if USER_SID.get().is_some() {
        // 每次已认证连接先更新诊断，桌面接管失败不能留下上次登录的旧阶段。
        login::report("authenticated-awaiting-desktop");
        // 预处理总预算小于现有控制端 15 秒收包超时，RDP 恢复不能叠加无限登录等待。
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
        match tokio::time::timeout_at(deadline, worker::prepare_desktop()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                login::report("desktop-preparation-failed");
                return Err(error);
            }
            Err(_) => {
                login::report("desktop-preparation-timeout");
                anyhow::bail!("Windows 桌面准备超过总等待预算");
            }
        }
        // 自动登录失败仍显示真实登录界面，允许用户继续手动操作。
        if tokio::time::timeout_at(deadline, login::automatic(deadline.into_std()))
            .await
            .is_err()
        {
            // 独立登录诊断不能被后续首帧捕获状态覆盖。
            login::report("preparation-timeout");
        }
    }
    Ok(())
}
// 空帧检查仅对本次接管生效，第一张有效画面之后允许用户显示正常纯色内容。
pub(super) fn verify_surface(frame: &image::RgbaImage) -> Result<()> {
    if VERIFY_SURFACE.load(Ordering::Acquire) {
        if super::frame_check::uniform(frame) {
            diagnostic(
                "capture-empty",
                win_custody::current_session_id().unwrap_or(0),
            );
            anyhow::bail!("原 RDP 接管后仍为空桌面，正在等待 Windows 登录界面或显示输出");
        }
        VERIFY_SURFACE.store(false, Ordering::Release);
        diagnostic(
            "capture-ready",
            win_custody::current_session_id().unwrap_or(0),
        );
    }
    Ok(())
}
// 诊断只保留最新阶段和数字会话号，不写密码、票据、用户名称或画面内容。
fn diagnostic(stage: &'static str, session: u32) {
    if let Ok(base) = root() {
        let _ = std::fs::write(
            base.join("desktop-state.log"),
            format!(
                "阶段={stage}\n目标会话={session}\n当前控制台={:?}\n",
                win_custody::active_console_session_id()
            ),
        );
    }
}
// 输入线程观察服务传来的桌面代数。
pub fn epoch() -> u64 {
    EPOCH.load(Ordering::Acquire)
}
// 普通桌面客户端保持原本默认开启；SYSTEM 辅助进程按会话状态控制。
pub fn clipboard_allowed() -> bool {
    let Some(owner) = USER_SID.get() else {
        return true;
    };
    // WTS 消息转发存在短延迟，读写前再次核验实际会话用户，拒绝会话号重用或快速用户切换。
    CLIPBOARD.load(Ordering::Acquire)
        && win_custody::current_session_id()
            .and_then(win_custody::PrimaryToken::for_session_user)
            .and_then(|token| token.user_sid_string())
            .is_ok_and(|sid| sid == *owner)
}
// SYSTEM 暂存的完整文件必须能由同一用户 Explorer 读取。
pub fn share_clipboard_files(path: &Path) -> Result<()> {
    if let Some(sid) = USER_SID.get() {
        // 文件仅授权对应用户读取，系统和管理员负责清理。
        SecurityDescriptor::from_sddl(&format!(
            "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;{sid})"
        ))?
        .apply_to_tree(path, true)?;
    }
    Ok(())
}
// 安装根目录由系统已知文件夹定位，不信任当前工作目录或环境变量。
fn root() -> Result<PathBuf> {
    Ok(PathBuf::from(winsafe::SHGetKnownFolderPath(
        &winsafe::co::KNOWNFOLDERID::ProgramFiles,
        winsafe::co::KF::DEFAULT,
        None,
    )?)
    .join("SimpleRemote"))
}
// 设备凭据的条目名稳定，不随会话或启动轮换。
fn credential(profile: &Profile) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(
        "simple-remote-unattended",
        &profile.identity,
    )?)
}
// 所有密码入口保持六位 ASCII 数字格式。
fn valid_password(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|v| v.is_ascii_digit())
}
