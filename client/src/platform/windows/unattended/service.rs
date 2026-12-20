//! SCM 生命周期、WTS 事件与受限本地管理端口；服务自身不创建交互窗口。
use super::*;
// 所有 SCM FFI 由维护中的库提供，项目保留 forbid(unsafe_code)。
use windows_service::{
    define_windows_service,
    service::{
        ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus,
        ServiceType, SessionChangeReason,
    },
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};
// 本地字节管道每次只处理一个有界请求。
use win_custody::{PipeDirection, PipeServer, PipeWait};
// 回调不持有网络运行时或阻塞管道。
use std::{ffi::OsString, sync::mpsc, time::Duration};
// 上线策略和 GUI/会话状态由原有后台逻辑产生。
use crate::backend::{Event, Events};
// 会话策略专门处理断开和锁屏边界。
use super::super::session_policy::Change;

// 外部宏生成 ABI 入口，所有手写项目代码保持安全 Rust。
define_windows_service!(ffi_main, main);
// SCM 启动发生在正常用户单实例锁和图形初始化之前。
pub(super) fn dispatch() -> Result<()> {
    Ok(service_dispatcher::start(NAME, ffi_main)?)
}
// 系统服务不拥有终端，失败仅写固定位置 UTF-8 错误日志。
fn main(_: Vec<OsString>) {
    if let Err(error) = run()
        && let Ok(base) = root()
    {
        let _ = std::fs::write(
            base.join("service-error.log"),
            format!("后台服务失败：{error:#}\n"),
        );
    }
}
// 服务完成登记之前仅等待本机管理员，没有匿名网络控制入口。
fn run() -> Result<()> {
    ensure!(
        current_user_sid_string()? == "S-1-5-18",
        "后台服务必须由系统服务管理器以 SYSTEM 启动"
    );
    let state = Arc::new(State {
        profile: Mutex::new(None),
        password: Arc::new(Mutex::new(String::new())),
        policy: Mutex::new(Policy::default()),
        status: Mutex::new("后台服务已启动，等待本机设备登记".into()),
        stop: AtomicBool::new(false),
    });
    ensure!(STATE.set(state.clone()).is_ok(), "后台服务不能重复初始化");
    BROKER.store(true, Ordering::Release);
    // 启用已有 SYSTEM 令牌内的权限，不能通过普通管理员令牌冒充 SYSTEM。
    let _tcb = win_custody::PrivilegeGuard::enable("SeTcbPrivilege")?;
    let _assign = win_custody::PrivilegeGuard::enable("SeAssignPrimaryTokenPrivilege")?;
    let _quota = win_custody::PrivilegeGuard::enable("SeIncreaseQuotaPrivilege")?;
    let event_state = state.clone();
    let handle = service_control_handler::register(NAME, move |control| {
        // 系统回调只更新原子量或短锁，不等待任何原生辅助进程。
        match control {
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            ServiceControl::Stop | ServiceControl::Shutdown => {
                event_state.stop.store(true, Ordering::Release);
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::SessionChange(event) => {
                let change =
                    match event.reason {
                        SessionChangeReason::RemoteConnect
                        | SessionChangeReason::ConsoleConnect => Some(Change::Connect),
                        SessionChangeReason::RemoteDisconnect
                        | SessionChangeReason::ConsoleDisconnect => Some(Change::Disconnect),
                        SessionChangeReason::SessionLock => Some(Change::Lock),
                        SessionChangeReason::SessionUnlock => Some(Change::Unlock),
                        // 初次登录不一定再发 Unlock；Logon 本身已确认 Windows 用户认证成功。
                        SessionChangeReason::SessionLogon => Some(Change::Unlock),
                        SessionChangeReason::SessionLogoff
                        | SessionChangeReason::SessionTerminate => Some(Change::Logoff),
                        _ => None,
                    };
                if let Some(change) = change
                    && let Ok(mut policy) = event_state.policy.lock()
                {
                    policy.change(event.notification.session_id, change);
                }
                ServiceControlHandlerResult::NoError
            }
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    })?;
    // 先创建管道再报告 Running，安装端无需猜测后台何时就绪。
    let pipe = PipeServer::create(
        PIPE,
        PipeDirection::Duplex,
        &SecurityDescriptor::from_sddl(ADMIN_ACL)?,
    )?;
    handle.set_service_status(status(ServiceState::Running, 0))?;
    // 旧档必须完整读取凭据；任何读取故障都不生成或覆盖密码。
    load(&state)?;
    let network_state = state.clone();
    let network = std::thread::spawn(move || network(network_state));
    while !state.stop.load(Ordering::Acquire) {
        // 连入超时后重新等待；连入后不论成功失败均断开该请求。
        if pipe
            .connect(&PipeWait::within(Duration::from_millis(250)))
            .is_err()
        {
            continue;
        }
        let reply = match ipc::read::<Request>(&pipe, &PipeWait::within(Duration::from_secs(3))) {
            Ok(request) => manage(&state, request, pipe.client_process_id().ok()),
            // 不把不可信请求正文或凭据拼入错误日志。
            Err(_) => Response {
                ok: false,
                status: "本地管理请求无效或超时".into(),
            },
        };
        // 写成功只表示进入内核缓冲；等客户端已读回执再断开，避免 ERROR_PIPE_NOT_CONNECTED/233。
        let _ = ipc::respond(&pipe, &reply, &PipeWait::within(Duration::from_secs(3)));
        let _ = pipe.disconnect();
    }
    handle.set_service_status(status(ServiceState::StopPending, 0))?;
    // 主动取消网络后辅助进程收到退出通知，Job 对异常退出兜底。
    worker::shutdown();
    let _ = network.join();
    handle.set_service_status(status(ServiceState::Stopped, 0))?;
    Ok(())
}
// 服务上报所需字段集中维护，避免遗漏可接受的会话事件。
fn status(current_state: ServiceState, code: u32) -> ServiceStatus {
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state,
        controls_accepted: if current_state == ServiceState::Running {
            ServiceControlAccept::STOP
                | ServiceControlAccept::SHUTDOWN
                | ServiceControlAccept::SESSION_CHANGE
        } else {
            ServiceControlAccept::empty()
        },
        exit_code: ServiceExitCode::Win32(code),
        checkpoint: 0,
        wait_hint: Duration::from_secs(10),
        process_id: None,
    }
}
// 非敏感身份与系统凭据必须同时存在才能恢复登记。
fn load(state: &State) -> Result<()> {
    let path = root()?.join("data/service.json");
    if !path.exists() {
        return Ok(());
    }
    let profile: Profile = serde_json::from_slice(&std::fs::read(path)?)?;
    validate(&profile)?;
    let password = credential(&profile)?.get_password()?;
    ensure!(
        valid_password(&password),
        "后台设备凭据格式无效，未更改原凭据"
    );
    *state
        .password
        .lock()
        .map_err(|_| anyhow::anyhow!("后台凭据状态异常"))? = password;
    *state
        .profile
        .lock()
        .map_err(|_| anyhow::anyhow!("后台设备状态异常"))? = Some(profile);
    Ok(())
}
// 所有变更来自仅管理员或 SYSTEM 能连接的本机管道。
fn manage(state: &State, request: Request, peer: Option<u32>) -> Response {
    let result: Result<()> = (|| {
        match request {
            Request::Status => {}
            Request::Enroll {
                mut profile,
                password,
                session,
            } => {
                validate(&profile)?;
                ensure!(
                    valid_password(&password) && session > 0,
                    "设备密码或会话格式无效"
                );
                // 会话编号必须来自管道实际连入的进程，不能仅信任请求自报值。
                let peer = win_custody::Process::open(
                    peer.ok_or_else(|| anyhow::anyhow!("无法核验本机管理进程"))?,
                    win_custody::ProcessAccess::QueryLimited,
                )?;
                ensure!(
                    peer.session_id()? == session,
                    "本机管理进程与登记会话不匹配"
                );
                // UAC 可使用另一管理员账号启动 GUI；桌面所有者必须取该会话的实际用户。
                profile.owner =
                    win_custody::PrimaryToken::for_session_user(session)?.user_sid_string()?;
                validate(&profile)?;
                let mut current = state
                    .profile
                    .lock()
                    .map_err(|_| anyhow::anyhow!("后台设备状态异常"))?;
                // 第二个 Windows 用户或另一个客户端不能把同一服务登记成另一台设备。
                if let Some(old) = current.as_ref() {
                    ensure!(
                        old.identity == profile.identity
                            && old.device == profile.device
                            && old.owner == profile.owner,
                        "此后台服务已绑定其他本机设备身份，请使用原客户端目录"
                    );
                }
                credential(&profile)?.set_password(&password)?;
                let directory = root()?.join("data");
                std::fs::create_dir_all(&directory)?;
                install::write_atomic(
                    &directory.join("service.json"),
                    &serde_json::to_vec(&profile)?,
                )?;
                *state
                    .password
                    .lock()
                    .map_err(|_| anyhow::anyhow!("后台凭据状态异常"))? = password;
                *current = Some(profile);
                state
                    .policy
                    .lock()
                    .map_err(|_| anyhow::anyhow!("后台会话状态异常"))?
                    .enroll(session);
            }
            Request::Password { identity, password } => {
                ensure!(valid_password(&password), "设备密码必须为六位数字");
                let profile = state
                    .profile
                    .lock()
                    .map_err(|_| anyhow::anyhow!("后台设备状态异常"))?
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("后台设备尚未登记"))?;
                ensure!(profile.identity == identity, "拒绝其他设备修改后台密码");
                credential(&profile)?.set_password(&password)?;
                *state
                    .password
                    .lock()
                    .map_err(|_| anyhow::anyhow!("后台凭据状态异常"))? = password;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => Response {
            ok: true,
            status: state
                .status
                .lock()
                .map(|v| v.clone())
                .unwrap_or_else(|_| "后台状态暂不可用".into()),
        },
        Err(error) => Response {
            ok: false,
            status: format!("{error:#}"),
        },
    }
}
// 数据文件不能伪造无效身份或路径，密码不存在普通数据文件中。
fn validate(profile: &Profile) -> Result<()> {
    ensure!(
        simple_remote_core::device::valid_device_code(&profile.device),
        "后台设备码格式无效"
    );
    uuid::Uuid::parse_str(&profile.identity)?;
    win_custody::OwnedSid::from_string(&profile.owner)?;
    ensure!(profile.owner != "S-1-5-18", "后台设备必须绑定交互用户");
    Ok(())
}
// 服务复用原节点登记、设备认证与 P2P/中继流程，不要求重部署节点。
fn network(state: Arc<State>) {
    let result: Result<()> = (|| {
        let config = super::super::host_config::load_client_config(
            &simple_remote_core::config::executable_dir()?.join("config/config.toml"),
        )?;
        let runtime = tokio::runtime::Runtime::new()?;
        runtime.block_on(async {
            // 等待本机 GUI 完成安全登记，不创建未授权的临时身份。
            let profile = loop {
                if state.stop.load(Ordering::Acquire) { return Ok(()); }
                if let Some(profile) = state.profile.lock().map_err(|_| anyhow::anyhow!("后台设备状态异常"))?.clone() { break profile; }
                tokio::time::sleep(Duration::from_millis(250)).await;
            };
            let (sender, receiver) = mpsc::sync_channel(64);
            let events = Events::new(sender, Default::default());
            let status_state = state.clone();
            let monitor = std::thread::spawn(move || {
                while !status_state.stop.load(Ordering::Acquire) {
                    if let Ok(Event::Host(value)) = receiver.recv_timeout(Duration::from_millis(250)) && let Ok(mut status) = status_state.status.lock() { *status = value; }
                }
            });
            let registration = crate::backend::registration(config, profile.device, profile.identity, state.password.clone(), Arc::new(AtomicBool::new(false)), events);
            tokio::pin!(registration);
            loop {
                tokio::select! {
                    _ = &mut registration => break,
                    _ = tokio::time::sleep(Duration::from_millis(250)) => if state.stop.load(Ordering::Acquire) { break; }
                }
            }
            let _ = monitor.join();
            Ok(())
        })
    })();
    if let Err(error) = result
        && let Ok(mut status) = state.status.lock()
    {
        *status = format!("后台网络初始化失败：{error:#}");
    }
}
