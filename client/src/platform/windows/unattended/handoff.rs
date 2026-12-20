//! 设备认证后的原会话接管；只调用系统自带 tscon，不运行 shell 或用户提供的命令。
use super::*;
// 系统工具也归 Job 所有，超时或服务退出不能留下后台子进程。
use win_custody::{Job, JobLimits, Launch, PrimaryToken, WaitOutcome};
// 原生等待采用固定上限，不阻塞到无限期。
use std::time::{Duration, Instant};
// 调用者必须已经收到受信任助手在端到端设备认证后提交的请求。
pub(super) fn attach(state: &State, session: u32) -> Result<()> {
    // Session 0 不是交互桌面，绝不把服务会话当作目标。
    ensure!(
        session > 0 && current_user_sid_string()? == "S-1-5-18",
        "会话接管只能由 SYSTEM 服务执行"
    );
    // 接管前重新校验当前会话归属，防止注销后编号重用。
    let owner = state
        .profile
        .lock()
        .map_err(|_| anyhow::anyhow!("后台设备状态异常"))?
        .as_ref()
        .map(|value| value.owner.clone())
        .ok_or_else(|| anyhow::anyhow!("后台设备尚未登记"))?;
    ensure!(
        PrimaryToken::for_session_user(session)?.user_sid_string()? == owner,
        "原 RDP 会话已不属于登记用户，拒绝接管"
    );
    // 控制台切换中的短暂空值不能被当作成功输出。
    let console = win_custody::active_console_session_id()
        .ok_or_else(|| anyhow::anyhow!("Windows 控制台仍在切换，请稍后重连"))?;
    if console == session {
        return Ok(());
    }
    // 不抢占另一个已经登录的控制台；用户提供的空 console1 才符合此路径。
    match PrimaryToken::for_session_user(console) {
        Ok(token) => ensure!(
            token.user_sid_string()? == "S-1-5-18",
            "控制台已有登录用户，拒绝自动接管"
        ),
        Err(error) if error.raw_os_error() == Some(1008) => {}
        Err(error) => return Err(error.into()),
    }
    // 系统目录通过 Win32 安全接口定位，不接受 PATH 搜索或环境变量替换。
    let system = PathBuf::from(winsafe::GetSystemDirectory()?);
    let executable = system.join("tscon.exe");
    ensure!(
        executable.is_file(),
        "系统缺少 tscon 会话组件，不能恢复原 RDP 显示输出"
    );
    // 参数只有受校验的数字会话号和固定目标，不包含设备或 Windows 密码。
    let job = Job::create(&JobLimits::new().kill_on_close(true).active_processes(1))?;
    let process = Launch::new(executable)
        .args([session.to_string(), "/dest:console".into()])
        .current_dir(system)
        .create_no_window(true)
        .spawn_in_job(&job)?;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        // 服务停止或工具超时均只结束本次拥有的进程，不按名称结束其他程序。
        ensure!(
            !state.stop.load(Ordering::Acquire),
            "服务停止，已取消 RDP 接管"
        );
        ensure!(
            Instant::now() < deadline,
            "系统会话接管超时，已停止本次采集"
        );
        if process.wait(Some(Duration::from_millis(50)))? == WaitOutcome::Signaled {
            ensure!(
                process.exit_code()? == Some(0),
                "系统 tscon 接管失败，退出代码：{:?}",
                process.exit_code()?
            );
            break;
        }
    }
    // 工具返回成功还不足够，必须确认控制台现在确实属于原会话。
    let deadline = Instant::now() + Duration::from_secs(1);
    while win_custody::active_console_session_id() != Some(session) {
        ensure!(
            Instant::now() < deadline,
            "系统未确认原 RDP 会话已接管到控制台"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
