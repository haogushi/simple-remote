//! SYSTEM 辅助进程在交互会话运行，保留独立端到端认证和会话间文件缓存。
use super::*;
// 进程树退出由 Job 管理，不按名称枚举或结束任何用户进程。
use win_custody::{
    Job, JobLimits, Launch, PipeAccess, PipeClient, PipeDirection, PipeServer, PipeWait,
    PrimaryToken, Process, WaitOutcome,
};
// 控制消息不派生 Debug，票据和设备密码永不输出。
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
// 一个系统服务最多拥有一个桌面辅助进程。
static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
// 助手回写使用短锁，认证门控、锁屏和结束回执不能交错写入一条消息。
static ENDPOINT: OnceLock<Endpoint> = OnceLock::new();
// nonce 防止上次连接迟到的回执串入新会话，待处理请求始终最多一个。
static ACCESS: Mutex<Option<PendingAccess>> = Mutex::new(None);
// 同一 Windows 会话重连只取消本次远控，保留助手及已完成文件。
static HOST_CANCEL: Mutex<Option<tokio_util::sync::CancellationToken>> = Mutex::new(None);
// 回写端只由真实 SYSTEM 助手入口初始化。
struct Endpoint {
    pipe: Arc<PipeClient>,
    writing: Mutex<()>,
}
// 待完成请求不保存任何密码。
struct PendingAccess {
    nonce: uuid::Uuid,
    sender: tokio::sync::oneshot::Sender<std::result::Result<(), String>>,
}
// 认证等待被取消时移除对应槽位，让下一次连接能够重新请求。
struct AccessGuard(uuid::Uuid);
impl Drop for AccessGuard {
    fn drop(&mut self) {
        if let Ok(mut access) = ACCESS.lock()
            && access.as_ref().is_some_and(|v| v.nonce == self.0)
        {
            *access = None;
        }
    }
}
// 服务到辅助进程的私有控制协议不包含文件或视频队列。
#[derive(Serialize, Deserialize)]
enum Control {
    // 初始及后续锁屏/解锁更新不需要重启视频网络。
    State(Selection),
    // 密码仅在受保护本地管道中传递，远端仍需完成原认证。
    Host {
        id: String,
        ticket: String,
        password: String,
    },
    // 服务正常停止时先释放输入、缓存和网络。
    Stop,
    // 显示连接变化不等于用户会话结束，不能直接销毁文件缓存。
    CancelHost,
    // 接管后先从交互 Default 桌面重新锁定工作站。
    LockDesktop {
        nonce: uuid::Uuid,
    },
    // 原会话输出和新的锁屏都已核验后，才允许本次采集。
    DesktopReady {
        nonce: uuid::Uuid,
        error: Option<String>,
        resumed: bool,
    },
}
// 辅助进程回应不包含任何凭据。
#[derive(Serialize, Deserialize)]
enum Reply {
    // 初始化完成之前不能提交会话。
    Ready,
    // 只在端到端密码及流版本协商成功后发送。
    DesktopAccess {
        nonce: uuid::Uuid,
    },
    // 本回执不能替代 SCM 的真实锁屏事件。
    Locked {
        nonce: uuid::Uuid,
        accepted: bool,
    },
    // 只传固定失败类别，不把错误原文、用户名、密码或协议正文带入服务。
    Finished {
        failure: Option<crate::backend::HostFailure>,
    },
}
// 一个进程只拥有一条读取线程和一条服务侧写入路径。
struct Worker {
    // Job 最后释放，异常退出也不会留下 SYSTEM 孤儿进程。
    job: Job,
    // 进程句柄防止 PID 重用绕过核验。
    process: Process,
    // 原生控制管道只有 SYSTEM 可以连接。
    pipe: Arc<PipeServer>,
    // 读取线程只发送至多两条结果，视频不通过此队列。
    replies: mpsc::Receiver<Result<Reply>>,
    // 不让辅助进程跨越 Windows 用户桌面。
    selection: Selection,
}
// 持有 Job 期间所有资源归服务所有；断开后保留助手供文件继续粘贴。
impl Drop for Worker {
    fn drop(&mut self) {
        // 首先要求协作退出，让正常按键释放路径运行。
        let _ = ipc::write(
            self.pipe.as_ref(),
            &Control::Stop,
            &PipeWait::within(Duration::from_millis(250)),
        );
        if self.process.wait(Some(Duration::from_millis(750))).ok() != Some(WaitOutcome::Signaled) {
            let _ = self.job.terminate(1);
        }
    }
}
// 选择当前有效桌面；只允许登记所有者的剪贴板。
fn selection(state: &State) -> Result<Selection> {
    let profile = state
        .profile
        .lock()
        .map_err(|_| anyhow::anyhow!("后台设备状态异常"))?
        .clone()
        .ok_or_else(|| anyhow::anyhow!("后台设备未登记"))?;
    // 枚举的是会话编号，不根据进程名控制或终止用户应用。
    let mut sessions: Vec<_> = win_custody::session_processes()?
        .into_iter()
        .map(|v| v.session_id)
        .filter(|v| *v > 0)
        .collect();
    sessions.sort_unstable();
    sessions.dedup();
    ensure!(sessions.len() <= 64, "Windows 登录会话数超过限制");
    let owners: Vec<_> = sessions
        .into_iter()
        .filter(|id| {
            PrimaryToken::for_session_user(*id)
                .and_then(|token| token.user_sid_string())
                .is_ok_and(|sid| sid == profile.owner)
        })
        .collect();
    state
        .policy
        .lock()
        .map_err(|_| anyhow::anyhow!("后台会话状态异常"))?
        .choose(win_custody::active_console_session_id(), &owners)
        .ok_or_else(|| anyhow::anyhow!("Windows 正在切换登录会话，请稍后重连"))
}
// 一个传入请求完整执行后才接受下一请求，保持原被控并发上限。
pub(super) fn run(id: String, ticket: String, password: String) -> Result<()> {
    let state = STATE
        .get()
        .ok_or_else(|| anyhow::anyhow!("后台服务状态尚未初始化"))?;
    let selected = selection(state)?;
    let mut slot = WORKER
        .lock()
        .map_err(|_| anyhow::anyhow!("桌面辅助进程状态异常"))?;
    // 会话结束、崩溃或用户切换时重建辅助进程，不复用旧显示上下文。
    if slot.as_ref().is_some_and(|worker| {
        worker.selection.session != selected.session
            || worker.process.exit_code().ok().flatten().is_some()
    }) {
        *slot = None;
    }
    if slot.is_none() {
        *slot = Some(spawn(selected)?);
    }
    let worker = slot
        .as_mut()
        .ok_or_else(|| anyhow::anyhow!("桌面辅助进程未启动"))?;
    ipc::write(
        worker.pipe.as_ref(),
        &Control::State(selected),
        &PipeWait::within(Duration::from_secs(3)).with_peer(&worker.process),
    )?;
    ipc::write(
        worker.pipe.as_ref(),
        &Control::Host {
            id,
            ticket,
            password,
        },
        &PipeWait::within(Duration::from_secs(3)).with_peer(&worker.process),
    )?;
    worker.selection = selected;
    // 每秒核对会话，不按帧枚举系统进程。
    let mut refresh = Instant::now();
    // 正常认证拒绝和桌面权限失败不能销毁上一会话已完成的文件缓存。
    let mut healthy = false;
    let result = loop {
        if state.stop.load(Ordering::Acquire) {
            break Err(anyhow::anyhow!("后台服务正在停止"));
        }
        match worker.replies.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(Reply::DesktopAccess { nonce })) => {
                // 未收到这条认证后请求之前，不切换用户会话，也不执行接管工具。
                if let Err(error) = ready_desktop(worker, state, nonce) {
                    let _ = ipc::write(
                        worker.pipe.as_ref(),
                        &Control::DesktopReady {
                            nonce,
                            error: Some(format!("{error:#}")),
                            resumed: false,
                        },
                        &PipeWait::within(Duration::from_secs(1)),
                    );
                    break Err(error);
                }
            }
            Ok(Ok(Reply::Finished { failure: None })) => {
                healthy = true;
                break Ok(());
            }
            Ok(Ok(Reply::Finished {
                failure: Some(failure),
            })) => {
                healthy = true;
                break Err(failure.into());
            }
            Ok(Ok(Reply::Ready | Reply::Locked { .. })) => {
                break Err(anyhow::anyhow!("桌面辅助进程返回了非预期状态"));
            }
            Ok(Err(error)) => break Err(error),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err(anyhow::anyhow!("桌面辅助进程已退出"));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if refresh.elapsed() >= Duration::from_secs(1) {
            refresh = Instant::now();
            let current = match selection(state) {
                Ok(value) => value,
                Err(error) => break Err(error),
            };
            // 切换交互会话需要关闭旧连接，现有主控最多三次自动重连进入新会话。
            if current.session != worker.selection.session {
                // RDP 断开后重新认证，再恢复原会话；不能继续发送空控制台的画面。
                break Err(anyhow::anyhow!(
                    "Windows 显示会话已变化，正在重新认证并恢复原桌面"
                ));
            }
            if current.resume != worker.selection.resume {
                if let Err(error) = cancel_host(worker) {
                    break Err(error);
                }
                worker.selection = current;
                healthy = true;
                break Err(anyhow::anyhow!(
                    "RDP 显示连接已断开，正在重新认证并恢复原会话"
                ));
            }
            if current != worker.selection {
                if let Err(error) = ipc::write(
                    worker.pipe.as_ref(),
                    &Control::State(current),
                    &PipeWait::within(Duration::from_secs(2)).with_peer(&worker.process),
                ) {
                    break Err(error);
                }
                worker.selection = current;
            }
        }
    };
    // 正常断开保留助手和已完成文件，异常结束销毁失效资源供重试重建。
    if !healthy {
        *slot = None;
    }
    result
}
// 已认证请求完成输出接管和锁屏确认，再打开原生采集边界。
fn ready_desktop(worker: &mut Worker, state: &State, nonce: uuid::Uuid) -> Result<()> {
    let before = selection(state)?;
    ensure!(
        before.session == worker.selection.session,
        "认证期间 Windows 用户会话已变化，请重连"
    );
    // 不能把服务重启后没有观察到的状态当作已断开，导致仍活动的 RDP 被意外移走。
    ensure!(
        win_custody::active_console_session_id() == Some(before.session)
            || state
                .policy
                .lock()
                .map_err(|_| anyhow::anyhow!("后台会话状态异常"))?
                .known(before.session),
        "原 RDP 状态尚未确认，请重新连接 RDP 一次再试"
    );
    diagnostic("authenticated", before.session);
    if before.resume {
        // 旧锁屏发生在 RDP 断开前，不能作为这次接管已保护桌面的证据。
        let barrier = state
            .policy
            .lock()
            .map_err(|_| anyhow::anyhow!("后台会话状态异常"))?
            .epoch();
        diagnostic("rdp-resume", before.session);
        let attached = handoff::attach(state, before.session);
        // 即使工具报告失败，也尝试锁定可能刚完成接管的原会话，然后再停止采集。
        ipc::write(
            worker.pipe.as_ref(),
            &Control::LockDesktop { nonce },
            &PipeWait::within(Duration::from_secs(2)).with_peer(&worker.process),
        )?;
        attached?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut acknowledged = false;
        loop {
            ensure!(
                !state.stop.load(Ordering::Acquire),
                "服务停止，已取消桌面就绪等待"
            );
            ensure!(
                Instant::now() < deadline,
                "Windows 未确认原会话已重新锁屏，已停止采集"
            );
            match worker.replies.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(Reply::Locked {
                    nonce: received,
                    accepted,
                })) if received == nonce => {
                    // API 可能因已经锁定而拒绝重复请求，仍以新的 SCM 锁屏事件为准。
                    acknowledged = true;
                    if !accepted {
                        diagnostic("lock-request-not-accepted", before.session);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(Err(error)) => return Err(error),
                _ => anyhow::bail!("等待锁屏期间桌面助手已退出或返回了无效消息"),
            }
            let locked = state
                .policy
                .lock()
                .map_err(|_| anyhow::anyhow!("后台会话状态异常"))?
                .locked_after(before.session, barrier);
            if acknowledged
                && locked
                && win_custody::active_console_session_id() == Some(before.session)
            {
                break;
            }
        }
        diagnostic("rdp-resumed-and-locked", before.session);
    }
    let ready = selection(state)?;
    ensure!(
        ready.session == before.session && !ready.resume,
        "原会话的显示输出尚未就绪"
    );
    // 状态必须先于允许采集的回执抵达，锁屏阶段不启用剪贴板。
    ipc::write(
        worker.pipe.as_ref(),
        &Control::State(ready),
        &PipeWait::within(Duration::from_secs(2)).with_peer(&worker.process),
    )?;
    ipc::write(
        worker.pipe.as_ref(),
        &Control::DesktopReady {
            nonce,
            error: None,
            resumed: before.resume,
        },
        &PipeWait::within(Duration::from_secs(2)).with_peer(&worker.process),
    )?;
    worker.selection = ready;
    Ok(())
}
// 收到结束回执后才允许新请求，避免两次采集或输入重叠。
fn cancel_host(worker: &Worker) -> Result<()> {
    ipc::write(
        worker.pipe.as_ref(),
        &Control::CancelHost,
        &PipeWait::within(Duration::from_secs(1)).with_peer(&worker.process),
    )?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        ensure!(Instant::now() < deadline, "旧 RDP 远控未能及时结束");
        match worker.replies.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(Reply::Finished { .. })) => return Ok(()),
            // 取消中的门控请求不再执行任何系统操作，等待取消后的结束回执。
            Ok(Ok(Reply::DesktopAccess { .. } | Reply::Locked { .. }))
            | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Err(error)) => return Err(error),
            _ => anyhow::bail!("取消旧 RDP 远控时助手管道失效"),
        }
    }
}
// 只有共享认证流程调用本函数，普通 UI 或服务登记不会触发接管。
pub(super) async fn prepare_desktop() -> Result<()> {
    let nonce = uuid::Uuid::new_v4();
    let (sender, receiver) = tokio::sync::oneshot::channel();
    {
        let mut access = ACCESS
            .lock()
            .map_err(|_| anyhow::anyhow!("桌面门控状态异常"))?;
        ensure!(access.is_none(), "桌面门控请求已在处理中");
        *access = Some(PendingAccess { nonce, sender });
    }
    let _guard = AccessGuard(nonce);
    tokio::task::spawn_blocking(move || reply(&Reply::DesktopAccess { nonce })).await??;
    tokio::time::timeout(Duration::from_secs(12), receiver)
        .await
        .map_err(|_| anyhow::anyhow!("等待原 Windows 桌面恢复超时"))??
        .map_err(anyhow::Error::msg)
}
// 同一条管道的写入均串行，锁屏回执不会与会话结束消息混合。
fn reply(message: &Reply) -> Result<()> {
    let endpoint = ENDPOINT
        .get()
        .ok_or_else(|| anyhow::anyhow!("助手管道未初始化"))?;
    let _writing = endpoint
        .writing
        .lock()
        .map_err(|_| anyhow::anyhow!("助手管道写入状态异常"))?;
    ipc::write(
        endpoint.pipe.as_ref(),
        message,
        &PipeWait::within(Duration::from_secs(3)),
    )
}
// 辅助进程没有 GUI，不获取或激活当前用户主窗口的单实例锁。
fn spawn(selection: Selection) -> Result<Worker> {
    let executable = std::env::current_exe()?;
    // 管道随机命名并先创建，禁止外部进程抢占同名端点。
    let name = format!(r"\\.\pipe\SimpleRemoteDesktop-{}", uuid::Uuid::new_v4());
    let pipe = Arc::new(PipeServer::create(
        &name,
        PipeDirection::Duplex,
        &SecurityDescriptor::from_sddl(SYSTEM_ACL)?,
    )?);
    let job = Job::create(&JobLimits::new().kill_on_close(true).active_processes(1))?;
    let mut token = PrimaryToken::duplicate_current_process()?;
    ensure!(
        token.user_sid_string()? == "S-1-5-18",
        "拒绝从非 SYSTEM 进程创建桌面辅助进程"
    );
    token.set_session_id(selection.session)?;
    let process = Launch::new(executable)
        .args([
            "--host-worker".to_string(),
            name,
            std::process::id().to_string(),
        ])
        .as_user(&token)
        .desktop(r"winsta0\default")
        .create_no_window(true)
        .spawn_in_job(&job)?;
    let wait = PipeWait::within(Duration::from_secs(8)).with_peer(&process);
    pipe.connect(&wait)?;
    ensure!(
        pipe.client_process_id()? == process.pid()?,
        "拒绝非目标桌面辅助进程"
    );
    // 辅助进程的用户 SID 从受信任系统令牌查询，不从远端请求获取。
    let state = STATE
        .get()
        .ok_or_else(|| anyhow::anyhow!("后台服务未初始化"))?;
    let owner = state
        .profile
        .lock()
        .map_err(|_| anyhow::anyhow!("后台设备状态异常"))?
        .as_ref()
        .map(|v| v.owner.clone())
        .ok_or_else(|| anyhow::anyhow!("后台设备未登记"))?;
    ipc::write(pipe.as_ref(), &owner, &wait)?;
    ensure!(
        matches!(ipc::read::<Reply>(pipe.as_ref(), &wait)?, Reply::Ready),
        "桌面辅助进程未就绪"
    );
    let (sender, replies) = mpsc::sync_channel(2);
    let incoming = pipe.clone();
    // 单个专属读线程持续复用，无短超时部分读导致的流帧错位。
    std::thread::spawn(move || {
        loop {
            let reply = ipc::read::<Reply>(
                incoming.as_ref(),
                &PipeWait::within(Duration::from_secs(86400)),
            );
            let failed = reply.is_err();
            if sender.send(reply).is_err() || failed {
                break;
            }
        }
    });
    Ok(Worker {
        job,
        process,
        pipe,
        replies,
        selection,
    })
}
// 服务停止时只销毁它实际创建并持有句柄的助手。
pub(super) fn shutdown() {
    if let Ok(mut worker) = WORKER.lock() {
        *worker = None;
    }
}
// Windows 专有错误只提取数值；不把系统、本地配置或登录控件的错误文本带入日志。
fn session_failure(error: &anyhow::Error) -> crate::backend::HostFailure {
    let mut failure = crate::backend::HostFailure::from_error(error);
    if failure.os_error.is_none() {
        failure.os_error = error.chain().find_map(|source| {
            source
                .downcast_ref::<winsafe::co::ERROR>()
                .map(|code| code.raw() as i32)
        });
    }
    failure
}
// 子进程必须是 SCM 服务创建的 SYSTEM 进程，命令行不含秘密。
pub(super) fn entry() -> Result<()> {
    ensure!(
        current_user_sid_string()? == "S-1-5-18",
        "桌面辅助进程只能由后台服务创建"
    );
    let name = std::env::args()
        .nth(2)
        .ok_or_else(|| anyhow::anyhow!("缺少桌面管道"))?;
    let parent: u32 = std::env::args()
        .nth(3)
        .ok_or_else(|| anyhow::anyhow!("缺少服务进程编号"))?
        .parse()?;
    ensure!(
        install::service_pid()? == parent,
        "桌面辅助进程的服务身份无效"
    );
    let pipe = Arc::new(PipeClient::open(
        &name,
        PipeAccess::ReadWrite,
        Instant::now() + Duration::from_secs(8),
        Duration::from_millis(50),
    )?);
    ensure!(
        pipe.server_process_id()? == parent,
        "桌面控制管道服务身份无效"
    );
    let owner: String = ipc::read(pipe.as_ref(), &PipeWait::within(Duration::from_secs(5)))?;
    win_custody::OwnedSid::from_string(&owner)?;
    ensure!(USER_SID.set(owner).is_ok(), "桌面用户不能重复初始化");
    ensure!(
        ENDPOINT
            .set(Endpoint {
                pipe: pipe.clone(),
                writing: Mutex::new(())
            })
            .is_ok(),
        "助手管道不能重复初始化"
    );
    let runtime = tokio::runtime::Runtime::new()?;
    let config = super::super::host_config::load_client_config(
        &simple_remote_core::config::executable_dir()?.join("config/config.toml"),
    )?;
    let (sender, receiver) = mpsc::sync_channel(64);
    let events = crate::backend::Events::new(sender, Default::default());
    // 消费固定状态但不持久化桌面内容、用户文件名或认证秘密。
    std::thread::spawn(move || while receiver.recv().is_ok() {});
    let stop = tokio_util::sync::CancellationToken::new();
    let busy = Arc::new(AtomicBool::new(false));
    reply(&Reply::Ready)?;
    // 独立读循环可在远控中接收锁屏或停止消息。
    let result: Result<()> = (|| loop {
        match ipc::read::<Control>(pipe.as_ref(), &PipeWait::within(Duration::from_secs(86400)))? {
            Control::State(value) => {
                CLIPBOARD.store(value.clipboard, Ordering::Release);
                EPOCH.store(value.epoch, Ordering::Release);
                // 真正解锁且用户一致时解除上次失败提交标记，允许下一次锁屏使用。
                login::observe_unlocked();
            }
            Control::Stop => return Ok(()),
            Control::CancelHost => {
                if let Some(cancel) = HOST_CANCEL
                    .lock()
                    .map_err(|_| anyhow::anyhow!("助手取消状态异常"))?
                    .as_ref()
                {
                    cancel.cancel();
                }
            }
            Control::LockDesktop { nonce } => {
                // 本线程始终位于该会话的交互 Default 桌面，SYSTEM 不在 Session0 锁屏。
                CLIPBOARD.store(false, Ordering::Release);
                let accepted = winsafe::LockWorkStation().is_ok();
                reply(&Reply::Locked { nonce, accepted })?;
            }
            Control::DesktopReady {
                nonce,
                error,
                resumed,
            } => {
                let pending = {
                    let mut access = ACCESS
                        .lock()
                        .map_err(|_| anyhow::anyhow!("桌面门控状态异常"))?;
                    if access.as_ref().is_some_and(|value| value.nonce == nonce) {
                        access.take()
                    } else {
                        None
                    }
                };
                if let Some(pending) = pending {
                    VERIFY_SURFACE.store(resumed && error.is_none(), Ordering::Release);
                    let _ = pending.sender.send(error.map_or(Ok(()), Err));
                }
            }
            Control::Host {
                id,
                ticket,
                password,
            } => {
                ensure!(!busy.swap(true, Ordering::SeqCst), "桌面辅助进程已经被控制");
                // 子令牌取消单次连接，进程令牌仍负责整个助手退出。
                let session_stop = stop.child_token();
                *HOST_CANCEL
                    .lock()
                    .map_err(|_| anyhow::anyhow!("助手取消状态异常"))? = Some(session_stop.clone());
                let (config, events, stop, busy) =
                    (config.clone(), events.clone(), session_stop, busy.clone());
                runtime.spawn(async move {
                    // 手动取消是正常结束，不能再误报设备密码、显示或权限故障。
                    let failure = tokio::select! {
                        result = crate::backend::host_session(&config, id, ticket, password, events) => result.as_ref().err().map(session_failure),
                        _ = stop.cancelled() => None,
                    };
                    // 最近失败独立保留；正常结束或自动重连取消不能抹掉故障证据。
                    if let Some(failure) = failure && let Ok(base) = root() {
                        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
                        let _ = std::fs::write(base.join("host-session-state.log"), format!("时间戳={timestamp}\n阶段={:?}\n结果={failure}\n会话号={}\n", failure.stage, win_custody::current_session_id().unwrap_or(0)));
                    }
                    if let Ok(mut cancel) = HOST_CANCEL.lock() { *cancel = None; }
                    busy.store(false, Ordering::SeqCst);
                    let _ = tokio::task::spawn_blocking(move || reply(&Reply::Finished { failure })).await;
                });
            }
        }
    })();
    // 停止信号先触发 host 的资源 guard，之后再销毁运行时。
    stop.cancel();
    runtime.shutdown_timeout(Duration::from_secs(1));
    result
}
