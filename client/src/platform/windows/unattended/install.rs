//! 服务只从 Program Files 下受保护的程序副本启动，不能以 SYSTEM 执行可随意替换的下载文件。
use super::*;
// 安装接口不调用 PowerShell、计划任务或外部提权工具。
use windows_service::{
    service::{
        Service, ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl,
        ServiceFailureActions, ServiceFailureResetPeriod, ServiceInfo, ServiceStartType,
        ServiceState, ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};
// 安装日志只包含 UTF-8 状态，不输出配置正文。
use anyhow::Context;
// 哈希用于区别正在运行的旧版本，避免覆盖已加载的 EXE。
use sha2::{Digest, Sha256};
// 文件创建、写入和系统等待都有明确边界。
use std::{
    ffi::OsString,
    fs,
    io::Write,
    os::windows::fs::MetadataExt,
    time::{Duration, Instant},
};

// 管理命令沿用当前用户的设备码、身份和凭据。
pub(super) fn enroll_current() -> Result<()> {
    let base = simple_remote_core::config::executable_dir()?;
    let config = super::super::host_config::load_client_config(&base.join("config/config.toml"))?;
    let store = crate::storage::Storage::open(&base, &config.server.address)?;
    ensure(&config)?;
    let reply = ipc::request(&Request::Enroll {
        profile: Profile {
            device: store.state.device.clone(),
            identity: store.state.identity.clone(),
            owner: current_user_sid_string()?,
        },
        password: store.host_password()?,
        session: win_custody::current_session_id()?,
    })?;
    anyhow::ensure!(reply.ok, "后台服务登记失败：{}", reply.status);
    // 只有登记成功才撤销此前的明确停用选择。
    let disabled = root()?.join("unattended.disabled");
    if disabled.exists() {
        fs::remove_file(disabled)?;
    }
    Ok(())
}
// 正常发行版首次启动自动安装，后续启动只校验或更新自己的程序副本。
pub(super) fn ensure(config: &ClientConfig) -> Result<()> {
    anyhow::ensure!(
        win_custody::is_elevated()?,
        "启用后台服务需要发行版的管理员授权"
    );
    simple_remote_core::config::validate_key(&config.server.auth_key)?;
    let base = root()?;
    // 系统目录不能被重解析点引向用户可写目录。
    reject_reparse(base.parent().context("安装根目录无父级")?)?;
    if !base.exists() {
        fs::create_dir(&base)?;
    }
    reject_tree(&base, 0)?;
    let acl = SecurityDescriptor::from_sddl("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")?;
    acl.apply_to_tree(&base, true)?;
    // 只复制自己的 EXE，后台辅助进程不初始化 GUI 和 SwiftShader。
    let bytes = fs::read(std::env::current_exe()?)?;
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let executable = base.join(format!("simple-remote-host-{digest}.exe"));
    if executable.exists() {
        anyhow::ensure!(
            Sha256::digest(fs::read(&executable)?).as_slice() == Sha256::digest(&bytes).as_slice(),
            "后台程序副本校验失败"
        );
    } else {
        write_atomic(&executable, &bytes)?;
    }
    // 配置仍在程序同目录 config/config.toml；配置包含节点接入密钥，目录仅管理员和 SYSTEM 可读。
    let directory = base.join("config");
    fs::create_dir_all(&directory)?;
    let config_path = directory.join("config.toml");
    let config_bytes = super::super::host_config::installed_bytes(config)?;
    let previous_config = fs::read(&config_path).ok();
    let changed = previous_config.as_deref() != Some(&config_bytes);
    // 与接入密钥、P2P 或 TOML 排版无关，只有 Windows 登录字段修改才允许再次提交。
    let login_changed =
        super::super::host_config::login_changed(previous_config.as_deref(), &config_bytes);
    let manager = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let access = ServiceAccess::QUERY_STATUS
        | ServiceAccess::QUERY_CONFIG
        | ServiceAccess::CHANGE_CONFIG
        | ServiceAccess::START
        | ServiceAccess::STOP;
    let info = ServiceInfo {
        name: NAME.into(),
        display_name: "Simple Remote 后台被控服务".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: executable,
        launch_arguments: vec!["--service".into()],
        dependencies: vec![],
        account_name: Some("LocalSystem".into()),
        account_password: None,
    };
    let service = match manager.open_service(NAME, access) {
        Ok(service) => {
            // API 返回的可执行字段是完整的 Windows 命令行，路径必须由服务库统一转义。
            let old = service.query_config()?;
            let command = format!("\"{}\" --service", info.executable_path.display());
            let same_binary = old.executable_path == Path::new(&command)
                && old.start_type == ServiceStartType::AutoStart
                && old
                    .account_name
                    .as_ref()
                    .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("LocalSystem"));
            if !same_binary || changed {
                stop(&service)?;
                if changed {
                    write_atomic(&config_path, &config_bytes)?;
                }
                service.change_config(&info)?;
            }
            service
        }
        Err(windows_service::Error::Winapi(error)) if error.raw_os_error() == Some(1060) => {
            write_atomic(&config_path, &config_bytes)?;
            manager.create_service(&info, access)?
        }
        Err(error) => return Err(error.into()),
    };
    acl.apply_to_tree(&base, true)?;
    // 管理员修改配置后才重置失败尝试，不因普通网络重连反复提交错误密码。
    if login_changed {
        login::reset_after_config_change()?;
    }
    service.set_description(
        "认证后提供 Windows 桌面控制，支持锁屏与会话切换；不绕过 Windows 登录验证。",
    )?;
    // 系统服务异常退出采用低频恢复，不循环快速重启。
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(86400)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(5),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(15),
            },
            ServiceAction {
                action_type: ServiceActionType::Restart,
                delay: Duration::from_secs(60),
            },
        ]),
    })?;
    if service.query_status()?.current_state == ServiceState::Stopped {
        service.start::<OsString>(&[])?;
    }
    let deadline = Instant::now() + Duration::from_secs(12);
    while service.query_status()?.current_state != ServiceState::Running {
        anyhow::ensure!(
            Instant::now() < deadline,
            "后台服务启动超时，请查看 service-error.log"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
// 稳定 PID 来自 SCM，不信任管道发来的自报身份。
pub(super) fn service_pid() -> Result<u32> {
    let service =
        manager(ServiceManagerAccess::CONNECT)?.open_service(NAME, ServiceAccess::QUERY_STATUS)?;
    service
        .query_status()?
        .process_id
        .filter(|id| *id > 0)
        .context("后台服务尚未启动")
}
// 卸载只撤销服务和当前运行的辅助进程，保留用户设备身份与凭据以便重装。
pub(super) fn uninstall() -> Result<()> {
    let service = manager(ServiceManagerAccess::CONNECT)?.open_service(
        NAME,
        ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE,
    )?;
    stop(&service)?;
    service.delete()?;
    // 退出后普通客户端继续走当前用户模式，不在下次启动重新安装。
    write_atomic(&root()?.join("unattended.disabled"), b"disabled\n")?;
    Ok(())
}
// 本机 SCM 接口无需远程权限或网络端口。
fn manager(access: ServiceManagerAccess) -> Result<ServiceManager> {
    Ok(ServiceManager::local_computer(None::<&str>, access)?)
}
// 停止时给辅助进程释放输入和私有缓存的时间，超时明确报错。
fn stop(service: &Service) -> Result<()> {
    if service.query_status()?.current_state == ServiceState::Stopped {
        return Ok(());
    }
    let _ = service.stop()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    while service.query_status()?.current_state != ServiceState::Stopped {
        anyhow::ensure!(Instant::now() < deadline, "后台服务停止超时");
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}
// 写入先落唯一临时文件，失败不覆盖已有完整设置。
pub(super) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    output.write_all(bytes)?;
    output.sync_all()?;
    drop(output);
    fs::rename(&temporary, path)?;
    Ok(())
}
// 读取前检查重解析点，防止服务沿链接执行下载目录中的代码。
fn reject_reparse(path: &Path) -> Result<()> {
    anyhow::ensure!(
        fs::symlink_metadata(path)?.file_attributes() & 0x400 == 0,
        "后台安装目录包含不允许的重解析点"
    );
    Ok(())
}
// 仅在自己的小型安装目录遍历，任何超额结构都要求人工处理。
pub(super) fn reject_tree(path: &Path, depth: usize) -> Result<()> {
    anyhow::ensure!(depth <= 4, "后台安装目录层级异常");
    reject_reparse(path)?;
    if path.is_dir() {
        for (count, entry) in fs::read_dir(path)?.enumerate() {
            anyhow::ensure!(count < 128, "后台安装目录条目过多");
            reject_tree(&entry?.path(), depth + 1)?;
        }
    }
    Ok(())
}
