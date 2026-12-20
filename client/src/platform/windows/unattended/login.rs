//! 已认证远控中的 Windows 登录；每轮探测重新绑定桌面，凭据永不离开被控端。
use super::*;
// 控件操作只使用维护中的安全 Rust 接口。
use uiautomation::{
    UIAutomation, UIElement, UITreeWalker,
    patterns::{UIInvokePattern, UIValuePattern},
    types::ControlType,
};
// 系统进程句柄固定目标身份，不能只按窗口标题判断。
use win_custody::{PrimaryToken, Process, ProcessAccess};
// 所有探测共用认证流程的总截止时间。
use std::time::{Duration, Instant};
// 卡住的原生调用继续占据唯一额度，不能因超时或重连创建更多线程。
static SLOT: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(1)));
// 上下文只含本地配置及所有者，不携带任何可跨线程使用的原生对象。
struct Context {
    // 用户明确要求的被控端本地 Windows 登录凭据。
    login: super::super::host_config::Login,
    // 系统服务实际登记用户的 SID。
    owner: String,
}
// 轮询只区分继续等待和本轮结束，不把提交成功当作 Windows 已解锁。
enum Step {
    // 登录 UI 尚在切换，不消耗密码提交机会。
    Wait(&'static str),
    // 禁用、已提交或失败闸门阻止时结束本次自动处理。
    Done(&'static str),
}
// 登录目标固定到系统进程及其 Windows 会话。
struct Target {
    // 句柄保留到控件操作结束，阻止 PID 重用。
    process: Process,
    // 只能操作同一交互会话。
    session: u32,
    // 前台窗口必须持续属于此进程。
    pid: u32,
    // 同一 LogonUI 进程中的其他弹窗也不能替代本次认证确认的前台窗口。
    window: winsafe::HWND,
    // 锁屏、解锁或会话变化后立即撤销旧控件的提交资格。
    epoch: u64,
    // 从已校验窗口建立局部 UIA 搜索树。
    root: UIElement,
}
// 诊断单独记录，后续 capture-ready 不得覆盖登录失败原因。
pub(super) fn report(stage: &'static str) {
    // 日志只有固定阶段和数字，不输出账号、路径、控件标签、密码或底层 UIA 错误。
    if let Ok(base) = root() {
        let _ = std::fs::write(
            base.join("windows-login-state.log"),
            format!(
                "阶段={stage}\n目标会话={}\n",
                win_custody::current_session_id().unwrap_or(0)
            ),
        );
    }
}
// 从被控端设置启动自动登录；每轮都在全新线程中打开当前输入桌面和 COM。
pub(super) async fn automatic(deadline: Instant) {
    // 没有 SYSTEM 助手的受信任用户身份时，普通 GUI 不调用本能力。
    let Some(owner) = USER_SID.get().cloned() else {
        return;
    };
    let settings = simple_remote_core::config::executable_dir()
        .and_then(|base| super::super::host_config::load(&base.join("config/config.toml")));
    // 设置读取失败只影响自动登录，不中止已认证的远控连接。
    let Ok(file) = settings else {
        report("configuration-unavailable");
        return;
    };
    let Some(login) = file.windows_login.filter(|value| value.enabled) else {
        report("disabled");
        return;
    };
    // 字段漏填和语义错误必须在后台诊断中可见，但不能使设备登记离线。
    if login.validate().is_err() {
        report("configuration-invalid");
        return;
    }
    if clipboard_allowed() {
        observe_unlocked();
        report("already-unlocked");
        return;
    }
    // 外层连接取消、超时或线程仍阻塞时，Runner 保留原生额度并撤销后续操作。
    let Ok(mut runner) =
        super::super::login_probe::Runner::new(Context { login, owner }, SLOT.clone(), deadline)
    else {
        report("native-busy-or-deadline");
        return;
    };
    loop {
        // 每次闭包返回前销毁 UIA 和 COM；下一轮在线程创建后重新绑定最新输入桌面。
        match runner.probe(probe).await {
            Ok(Ok(Step::Done(stage))) => {
                report(stage);
                return;
            }
            Ok(Ok(Step::Wait(stage))) => report(stage),
            Ok(Err(stage)) => {
                report(stage);
                return;
            }
            Err(_) => {
                report("probe-cancelled-or-timeout");
                return;
            }
        }
        // 共享总预算，不把每次重试变成新的十秒等待。
        if Instant::now() >= deadline {
            report("login-form-timeout");
            return;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}
// 失败闸门跨助手和服务重启保留，避免自动重连重复试错。
fn attempt_path() -> Result<PathBuf> {
    Ok(root()?.join("windows-login-attempt.lock"))
}
// 真实同用户解锁后清除上次尝试；按钮调用成功不能代替这一事件。
pub(super) fn observe_unlocked() {
    if clipboard_allowed()
        && let Ok(path) = attempt_path()
        && path.try_exists().is_ok_and(|value| value)
        && super::super::login_attempt::reset(&path).is_ok()
    {
        report("windows-unlocked");
    }
}
// 安装方只在 Windows 登录字段本身改变后调用。
pub(super) fn reset_after_config_change() -> Result<()> {
    super::super::login_attempt::reset(&attempt_path()?)
}
// 单轮失败仅返回固定阶段；UIA 的底层错误或控件值不能进入日志链。
fn probe(
    context: &Context,
    cancel: &tokio_util::sync::CancellationToken,
    deadline: Instant,
) -> std::result::Result<Step, &'static str> {
    if cancel.is_cancelled() || Instant::now() >= deadline {
        return Err("cancelled-or-deadline");
    }
    if current_user_sid_string().map_err(|_| "system-identity-unavailable")? != "S-1-5-18" {
        return Err("not-system-helper");
    }
    let session = win_custody::current_session_id().map_err(|_| "session-unavailable")?;
    if session == 0 {
        return Err("non-interactive-session");
    }
    if clipboard_allowed() {
        observe_unlocked();
        return Ok(Step::Done("already-unlocked"));
    }
    if attempt_path()
        .map_err(|_| "attempt-path-unavailable")?
        .try_exists()
        .map_err(|_| "attempt-state-unavailable")?
    {
        return Ok(Step::Done("blocked-after-previous-attempt"));
    }
    let login = &context.login;
    // 显式本机域转换为系统实际机器名，不使用环境变量中的不可信名称。
    let domain = if login.domain == "." {
        winsafe::GetComputerName().map_err(|_| "computer-name-unavailable")?
    } else {
        login.domain.clone()
    };
    let account = if domain.is_empty() {
        login.username.clone()
    } else {
        format!("{domain}\\{}", login.username)
    };
    let (_, sid, kind) =
        winsafe::LookupAccountName(None, &account).map_err(|_| "configured-account-unresolved")?;
    if kind != winsafe::co::SID_NAME_USE::User
        || winsafe::ConvertSidToStringSid(&sid).map_err(|_| "configured-account-unresolved")?
            != context.owner
    {
        return Err("configured-account-is-not-owner");
    }
    // 没有登录用户的开机控制台只允许明确的用户名输入表单，不能猜当前用户磁贴。
    let owner_present = match PrimaryToken::for_session_user(session) {
        Ok(token) => {
            if token
                .user_sid_string()
                .map_err(|_| "session-owner-unavailable")?
                != context.owner
            {
                return Err("session-owner-changed");
            }
            true
        }
        Err(error) if error.raw_os_error() == Some(1008) => false,
        Err(_) => return Err("session-owner-unavailable"),
    };
    // 所有 COM 与 UIA 初始化都在绑定之后；本轮结束时先销毁 COM，再释放桌面。
    let _desktop = super::super::desktop_binding::DesktopBinding::open()
        .map_err(|_| "input-desktop-unavailable")?;
    let _com = winsafe::CoInitializeEx(winsafe::co::COINIT::MULTITHREADED)
        .map_err(|_| "com-unavailable")?;
    let automation = UIAutomation::new_direct().map_err(|_| "uia-unavailable")?;
    let Ok(target) = Target::open(&automation, session) else {
        return Ok(Step::Wait("waiting-for-system-logon-ui"));
    };
    let Ok(fields) = target.elements(&automation, cancel, deadline) else {
        // 登录树正重建时销毁本轮 COM，下一线程重新绑定并获取新元素。
        return Ok(Step::Wait("login-tree-changing"));
    };
    let metadata = fields
        .iter()
        .map(|element| -> Result<super::super::login_fields::Field> {
            // 只读取标签、类型和可见性，不读取密码值。
            let kind = match element.get_control_type()? {
                ControlType::Edit => super::super::login_fields::Kind::Edit,
                ControlType::Button => super::super::login_fields::Kind::Button,
                ControlType::Text => super::super::login_fields::Kind::Text,
                _ => super::super::login_fields::Kind::Other,
            };
            Ok(super::super::login_fields::Field {
                kind,
                enabled: element.is_enabled()?,
                visible: !element.is_offscreen()?,
                password: element.is_password()?,
                name: element.get_name()?,
            })
        })
        .collect::<Result<Vec<_>>>();
    let Ok(metadata) = metadata else {
        // UIA 元素失效不消耗提交机会，也不复用旧元素盲目输入。
        return Ok(Step::Wait("login-properties-changing"));
    };
    let form = super::super::login_fields::choose(&metadata).map_err(|_| "ambiguous-login-form")?;
    let Some(form) = form else {
        return Ok(Step::Wait("waiting-for-supported-password-form"));
    };
    if !super::super::login_fields::confirms_account(
        &metadata,
        &form,
        owner_present,
        &login.username,
        &account,
    ) {
        return Err("selected-account-not-confirmed");
    }
    // 获取所有必要模式在前，未知提供程序和只读字段不得消耗密码提交。
    let value: UIValuePattern = fields[form.password]
        .get_pattern()
        .map_err(|_| "password-value-pattern-unavailable")?;
    if value
        .is_readonly()
        .map_err(|_| "password-field-unavailable")?
    {
        return Err("password-field-readonly");
    }
    let invoke: UIInvokePattern = fields[form.submit]
        .get_pattern()
        .map_err(|_| "submit-pattern-unavailable")?;
    if let Some(index) = form.username {
        target
            .check(cancel, deadline)
            .map_err(|_| "login-target-changed")?;
        let username: UIValuePattern = fields[index]
            .get_pattern()
            .map_err(|_| "username-pattern-unavailable")?;
        username
            .set_value(&account)
            .map_err(|_| "username-write-failed")?;
        // 用户名可回读；密码永远不回读。表单拒绝或改写用户名时不提交密码。
        if !username
            .get_value()
            .map_err(|_| "username-verification-failed")?
            .eq_ignore_ascii_case(&account)
        {
            return Err("username-verification-failed");
        }
    }
    target
        .check(cancel, deadline)
        .map_err(|_| "login-target-changed")?;
    // 每个秘密操作边界复查 WTS 用户，避免会话号在等待期间被其他用户接管。
    match PrimaryToken::for_session_user(session) {
        Ok(token)
            if token
                .user_sid_string()
                .is_ok_and(|sid| sid == context.owner) => {}
        Err(error) if !owner_present && error.raw_os_error() == Some(1008) => {}
        _ => return Err("session-owner-changed"),
    }
    super::super::login_attempt::claim(&attempt_path().map_err(|_| "attempt-path-unavailable")?)
        .map_err(|_| "attempt-already-claimed-or-unwritable")?;
    target
        .check(cancel, deadline)
        .map_err(|_| "login-target-changed")?;
    if value.set_value(&login.password).is_err() {
        return Err("password-write-failed");
    }
    if target.check(cancel, deadline).is_err() {
        let _ = value.set_value("");
        return Err("login-target-changed-before-submit");
    }
    // 提交最多一次，报错仍保留标记；不得假设系统没有接收到调用。
    if invoke.invoke().is_err() {
        let _ = value.set_value("");
        return Err("submit-not-confirmed");
    }
    // 返回后立即开始真实画面及心跳，真正成功由同用户 WTS 解锁事件确认。
    Ok(Step::Done("submitted-awaiting-windows-unlock"))
}
impl Target {
    // 精确核验系统路径、PID 和会话，窗口标题与程序名称均不能单独作为依据。
    fn open(automation: &UIAutomation, session: u32) -> Result<Self> {
        // 仅当前前台系统登录窗口可以作为目标。
        let window = winsafe::HWND::GetForegroundWindow()
            .ok_or_else(|| anyhow::anyhow!("没有前台登录窗口"))?;
        let (_, pid) = window.GetWindowThreadProcessId();
        let process = Process::open(pid, ProcessAccess::QueryLimited)?;
        ensure!(
            process.session_id()? == session && process.exit_code()?.is_none(),
            "登录进程会话无效"
        );
        let expected = PathBuf::from(winsafe::GetSystemDirectory()?).join("LogonUI.exe");
        ensure!(
            process
                .image_path()?
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected.to_string_lossy()),
            "前台不是系统 LogonUI"
        );
        let root = automation
            .element_from_handle(uiautomation::types::Handle::from(window.ptr() as isize))?;
        ensure!(root.get_process_id()? == pid, "登录窗口身份不一致");
        Ok(Self {
            process,
            session,
            pid,
            window,
            epoch: super::epoch(),
            root,
        })
    }
    // 设置密码和提交之前再次核对目标，输入不落入其他应用程序。
    fn check(&self, cancel: &tokio_util::sync::CancellationToken, deadline: Instant) -> Result<()> {
        ensure!(
            !cancel.is_cancelled() && Instant::now() < deadline,
            "自动登录已取消或超时"
        );
        ensure!(self.epoch == super::epoch(), "Windows 登录会话状态已变化");
        ensure!(
            self.process.exit_code()?.is_none() && self.process.session_id()? == self.session,
            "登录进程已退出"
        );
        ensure!(
            winsafe::HWND::GetForegroundWindow().is_some_and(|window| {
                window.ptr() == self.window.ptr() && window.GetWindowThreadProcessId().1 == self.pid
            }),
            "登录界面已切换"
        );
        Ok(())
    }
    // 使用自己的有界遍历，避免 UIA 的整棵桌面树搜索造成无限内存或深度。
    fn elements(
        &self,
        automation: &UIAutomation,
        cancel: &tokio_util::sync::CancellationToken,
        deadline: Instant,
    ) -> Result<Vec<UIElement>> {
        let walker: UITreeWalker = automation.create_tree_walker()?;
        let mut pending = vec![(self.root.clone(), 0u8)];
        let mut elements = Vec::new();
        while let Some((element, depth)) = pending.pop() {
            self.check(cancel, deadline)?;
            ensure!(elements.len() < 256, "登录控件树超过 256 项上限");
            // 不进入嵌入的其他进程或离屏树，秘密只面向系统登录进程。
            if element.get_process_id()? != self.pid {
                continue;
            }
            if depth < 16 {
                let mut child = walker.get_first_child(&element);
                while let Ok(value) = child {
                    self.check(cancel, deadline)?;
                    ensure!(
                        pending.len() + elements.len() < 256,
                        "登录控件树超过 256 项上限"
                    );
                    child = walker.get_next_sibling(&value);
                    pending.push((value, depth + 1));
                }
            }
            elements.push(element);
        }
        Ok(elements)
    }
}
