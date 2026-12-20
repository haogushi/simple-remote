//! 后台认证、设备在线登记、低延迟会话与有限自动重连。
mod codec;
// 默认双向剪贴板的系统操作与文件 IO 独立于视频和输入。
mod clipboard;
// 被控采集、网络和输入各自独立。
mod host;
// 后台服务只接收固定阶段及错误码，不传原始错误或凭据正文。
mod host_failure;
// 端到端输入排查只记录计数，不接触坐标、文本或认证秘密。
pub(crate) mod input_diagnostics;
// Windows 私有管道复用共享被控流程的脱敏失败摘要。
#[cfg(target_os = "windows")]
pub(crate) use host_failure::Failure as HostFailure;
// 原生桌面切换时允许有界恢复，不阻塞网络心跳。
mod desktop_recovery;
// 主控收帧、解码、输入发送和自动重试独立编排。
mod controller;
// 仅在隔离的实际节点环境执行会话恢复验收，不访问真实桌面。
#[cfg(test)]
// 测试直接复用生产认证和控制任务。
mod live_tests;
// 统一错误和资源校验。
use anyhow::{Context, Result, bail, ensure};
// 控制信令与业务密文继续使用原节点协议。
use simple_remote_core::{
    config::ClientConfig,
    protocol::{Desktop, Input, Message, VERSION},
    secure::{self, Secure},
};
// UI状态使用短临界区和有界通道。
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::SyncSender,
    },
    time::Duration,
};
// 后台操作不阻塞原生UI线程。
use tokio::sync::mpsc;
// 取消能够中止连接中和自动重试中的会话。
use tokio_util::sync::CancellationToken;
// 账号密码只交给系统凭据库，不写入配置或历史。
use crate::storage::{AccountStore, SavedLogin};

// UI只提交有类型操作，不直接操作网络。
pub enum Command {
    // 主动控制需要服务端账号认证。
    Login(String, String),
    // 清理本机登录态并撤销令牌。
    Logout,
    // 每次手动连接开始一条独立会话。
    Connect(String, String),
    // 手动断开禁止自动重试。
    Disconnect,
    // 修改之后新会话使用的新设备密码。
    Password(String),
    // 传输分辨率与远端系统显示模式分开。
    Resolution(u32, u32),
    // 托盘明确退出时结束后台。
    Shutdown,
}
// 后台结果按需要唤醒UI，包括根窗口隐藏时。
pub enum Event {
    // 一般操作或连接状态。
    Status(String),
    // 登录表单接收独立结果。
    Login(Result<String, String>),
    // 首帧解码后确认连接成功并保存历史。
    Connected {
        device: String,
        password: String,
        direct: bool,
    },
    // 只有重试耗尽或手动断开后真正结束UI会话。
    Disconnected(String),
    // 意外断线时展示最多三次重连进度。
    Reconnecting {
        attempt: u8,
        reason: String,
    },
    // 真实的解码帧率与加密链路往返，不伪造单向延迟。
    Stats {
        fps: u32,
        rtt_ms: u32,
        encode_ms: u32,
        decode_ms: u32,
    },
    // 本机被控在线状态独立于控制账号。
    Host(String),
}
// 画面只保留最新一帧，UI不消费旧帧队列。
pub struct Frame {
    // 明确纹理宽度。
    pub width: u32,
    // 明确纹理高度。
    pub height: u32,
    // 当前帧RGBA字节由UI取得所有权。
    pub rgba: Vec<u8>,
}
// 每次纹理更新后释放旧图像。
pub type LatestFrame = Arc<Mutex<Option<Frame>>>;
// 输入保持键鼠相对顺序，移动可在尾部合并。
pub type Inputs = Arc<Mutex<Vec<Input>>>;
// 状态与重绘统一发送，避免UI固定等待一个30ms周期。
#[derive(Clone)]
pub struct Events {
    // 完成文件跨会话保留，客户端退出时统一清理私有暂存目录。
    clipboard_files: Arc<clipboard::FileCache>,
    // 有界通道不会无限积累状态消息。
    sender: SyncSender<Event>,
    // egui上下文允许安全跨线程唤醒事件循环。
    repaint: eframe::egui::Context,
}
// UI创建后绑定唤醒对象。
impl Events {
    // 不把界面状态本身移动到工作线程。
    pub fn new(sender: SyncSender<Event>, repaint: eframe::egui::Context) -> Self {
        // 只保存通道和线程安全上下文。
        Self {
            sender,
            repaint,
            clipboard_files: Arc::new(clipboard::FileCache::default()),
        }
    }
    // 收到新画面后立即请求呈现，不等定时轮询。
    pub(super) fn wake(&self) {
        // 隐藏窗口仍可接收托盘或会话状态。
        self.repaint.request_repaint();
    }
}
// 小型状态消息按需通知界面。
fn emit(events: &Events, event: Event) {
    // 不让后台阻塞在UI消息队列上。
    let _ = events.sender.try_send(event);
    // 即使根窗口隐藏也及时更新原生视口。
    events.wake();
}
// 单次原子读写同时更新宽高。
fn pack_resolution(width: u32, height: u32) -> u64 {
    (u64::from(width) << 32) | u64::from(height)
}
// 捕获线程不必持锁读取用户分辨率选择。
fn unpack_resolution(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}
// Windows 辅助进程复用同一认证、采集和独立输入流程，不创建第二套网络协议。
#[cfg(target_os = "windows")]
pub(crate) async fn host_session(
    config: &ClientConfig,
    id: String,
    ticket: String,
    password: String,
    events: Events,
) -> Result<()> {
    host::run(config, id, ticket, password, events).await
}
// 本机被控身份和安全账号句柄组成明确的初始化边界。
pub struct LocalIdentity {
    // 被控登记使用稳定设备码。
    pub device: String,
    // 身份用于防止设备码被其他实例占用。
    pub identity: String,
    // 设备密码与控制账号密码互相独立。
    pub password: String,
    // 账号与节点地址和接入密钥绑定。
    pub account: AccountStore,
}
// 启动一条后台运行时，界面只持有有界命令入口。
pub fn start(
    config: ClientConfig,
    local: LocalIdentity,
    events: Events,
    latest: LatestFrame,
    inputs: Inputs,
) -> mpsc::Sender<Command> {
    // 初始化后分别交给账号与被控登记流程。
    let LocalIdentity {
        device,
        identity,
        password,
        account,
    } = local;
    // UI命令最多积累32个。
    let (tx, mut rx) = mpsc::channel(32);
    // 原生UI主线程不运行网络事件循环。
    std::thread::spawn(move || {
        // 运行时初始化失败时明确显示原因。
        let runtime = match tokio::runtime::Runtime::new() {
            Ok(runtime) => runtime,
            Err(error) => {
                emit(&events, Event::Status(error.to_string()));
                return;
            }
        };
        // 所有网络任务由同一后台运行时管理。
        runtime.block_on(async move {
            // 每台设备同一时刻只接受一个被控会话。
            let busy = Arc::new(AtomicBool::new(false));
            // 免登录上线逻辑不会因主控退出账号而停止。
            let managed =
                match crate::platform::start_managed_host(&config, &device, &identity, &password) {
                    Ok(false) => false,
                    Ok(true) => true,
                    Err(error) => {
                        emit(&events, Event::Host(format!("后台服务启动失败：{error:#}")));
                        true
                    }
                };
            // 服务移交完成后再封装共享状态，不能将锁损坏当作空密码。
            let password = Arc::new(Mutex::new(password));
            // 服务模式不重复登记同一设备；主控账号功能仍由当前用户运行。
            if managed {
                let host_events = events.clone();
                tokio::spawn(async move {
                    loop {
                        let result =
                            tokio::task::spawn_blocking(crate::platform::managed_host_status).await;
                        let status = match result {
                            Ok(Ok(value)) => format!("后台服务：{value}"),
                            Ok(Err(error)) => format!("后台服务不可用：{error:#}"),
                            Err(error) => format!("后台状态查询失败：{error}"),
                        };
                        emit(&host_events, Event::Host(status));
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                });
            } else {
                tokio::spawn(registration(
                    config.clone(),
                    device,
                    identity.clone(),
                    password.clone(),
                    busy,
                    events.clone(),
                ));
            }
            // 令牌仅在本次运行使用，重启通过安全保存的账号重新认证。
            let mut token = String::new();
            // 系统凭据读取在后台执行，不阻塞原生UI。
            let mut saved = match account.load() {
                Ok(value) => value,
                Err(_) => {
                    emit(
                        &events,
                        Event::Status("无法读取保存的登录信息，请手动登录".into()),
                    );
                    None
                }
            };
            // 网络尚未就绪时保留账号，每十秒恢复一次，不清空凭据。
            let mut restore = tokio::time::interval(Duration::from_secs(10));
            // 暂停后只重试一次，不积累补发请求。
            restore.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            // 所有手动断开都通过取消令牌通知活动会话。
            let mut cancel = CancellationToken::new();
            // 图像尺寸作为下一次连接及当前会话的共享设置。
            let resolution = Arc::new(AtomicU64::new(pack_resolution(1280, 720)));
            // 只允许一个活动控制会话。
            let mut active: Option<tokio::task::JoinHandle<()>> = None;
            // 顺序处理来自UI的状态操作。
            loop {
                // 用户操作优先于自动恢复，可以随时明确退出或改用其他账号。
                let (command, automatic) = tokio::select! {
                    biased;
                    command = rx.recv() => {
                        let Some(command) = command else { break; };
                        (command, false)
                    }
                    _ = restore.tick(), if saved.is_some() => {
                        let Some(login) = saved.as_ref() else { continue; };
                        (Command::Login(login.username.clone(), login.password.clone()), true)
                    }
                };
                // 控制信令不与视频/输入任务共用阻塞循环。
                match command {
                    // 账号认证与设备密码认证职责明确分开。
                    Command::Login(username, password) => {
                        // 手动登录接管自动恢复，避免两种账号交替覆盖。
                        if !automatic {
                            saved = None;
                        }
                        // 密码只复制给当前服务认证连接和系统凭据库。
                        let login = SavedLogin { username, password };
                        match rpc(
                            &config,
                            Message::Login {
                                username: login.username.clone(),
                                password: login.password.clone(),
                            },
                        )
                        .await
                        {
                            // 保存临时令牌，密码不落盘。
                            Ok(Message::LoggedIn { token: value }) => {
                                token = value;
                                // 成功后停止恢复计时，UI同时还原实际账号。
                                saved = None;
                                emit(&events, Event::Login(Ok(login.username.clone())));
                                // 自动恢复不重复写入；手动认证成功才保存新账号。
                                if !automatic && account.save(&login).is_err() {
                                    emit(
                                        &events,
                                        Event::Status(
                                            "已登录，但系统凭据库保存失败，下次启动需要重新登录"
                                                .into(),
                                        ),
                                    );
                                }
                            }
                            // 错误原因返回登录弹窗。
                            Ok(Message::Error(error)) => {
                                // 明确认证失败才停止自动恢复并删除失效账号。
                                if automatic && error == "用户名或密码错误" {
                                    saved = None;
                                    let _ = account.clear();
                                    emit(
                                        &events,
                                        Event::Status("保存的登录信息已失效，请重新登录".into()),
                                    );
                                } else if automatic {
                                    // 节点暂时拒绝不能误删有效账号。
                                    emit(
                                        &events,
                                        Event::Status(
                                            "自动登录暂未完成，稍后重试，也可手动登录".into(),
                                        ),
                                    );
                                } else {
                                    emit(&events, Event::Login(Err(error)));
                                }
                            }
                            // 不接受未知认证状态。
                            Ok(_) if automatic => {
                                emit(&events, Event::Status("自动登录响应无效，稍后重试".into()))
                            }
                            // 手动登录错误交回当前表单。
                            Ok(_) => emit(&events, Event::Login(Err("登录响应无效".into()))),
                            // 网络失败保留阶段上下文。
                            Err(error) => {
                                // 暂时断网不删除账号，也不打开失败弹窗。
                                if automatic {
                                    emit(
                                        &events,
                                        Event::Status(
                                            "自动登录暂时无法连接服务端，稍后重试，也可手动登录"
                                                .into(),
                                        ),
                                    );
                                } else {
                                    emit(&events, Event::Login(Err(format!("{error:#}"))));
                                }
                            }
                        }
                    }
                    // 退出登录先断开会话，再撤销服务端令牌。
                    Command::Logout => {
                        cancel.cancel();
                        // 先停止自动恢复并清理本机凭据，再进行远端令牌撤销。
                        saved = None;
                        if account.clear().is_err() {
                            emit(
                                &events,
                                Event::Status(
                                    "已退出当前登录，但系统凭据删除失败，请检查系统凭据库".into(),
                                ),
                            );
                        }
                        let old = std::mem::take(&mut token);
                        let _ = rpc(&config, Message::Logout { token: old }).await;
                    }
                    // 换密码只影响后续进入的会话。
                    Command::Password(value) => {
                        // 只有系统凭据写入成功后才让后台采用新密码。
                        if managed {
                            let (host_identity, host_password) = (identity.clone(), value.clone());
                            match tokio::task::spawn_blocking(move || {
                                crate::platform::managed_host_password(
                                    &host_identity,
                                    &host_password,
                                )
                            })
                            .await
                            {
                                Ok(Ok(())) => {}
                                Ok(Err(error)) => {
                                    emit(
                                        &events,
                                        Event::Host(format!("后台密码同步失败：{error:#}")),
                                    );
                                    continue;
                                }
                                Err(error) => {
                                    emit(
                                        &events,
                                        Event::Host(format!("后台密码同步失败：{error}")),
                                    );
                                    continue;
                                }
                            }
                        }
                        if let Ok(mut password) = password.lock() {
                            *password = value;
                        }
                    }
                    // 分辨率限制由公共协议再次校验。
                    Command::Resolution(width, height) => {
                        if simple_remote_core::stream::validate_dimensions(width, height).is_ok() {
                            resolution.store(pack_resolution(width, height), Ordering::Relaxed);
                        }
                    }
                    // 明确手动断开不会进入自动重试。
                    Command::Disconnect => cancel.cancel(),
                    // 应用退出会中止所有活动控制流程。
                    Command::Shutdown => {
                        cancel.cancel();
                        break;
                    }
                    // 手动连接与自动重连共用同一套认证流程。
                    Command::Connect(device, password) => {
                        // 防止重复点击产生多个会话。
                        if active.as_ref().is_some_and(|task| !task.is_finished()) {
                            emit(&events, Event::Status("请先断开当前连接".into()));
                            continue;
                        }
                        // 每条新会话使用新取消状态。
                        cancel = CancellationToken::new();
                        // 后台任务只复制必要句柄和短生命周期凭据。
                        let (config, token, events, latest, inputs, cancel, resolution) = (
                            config.clone(),
                            token.clone(),
                            events.clone(),
                            latest.clone(),
                            inputs.clone(),
                            cancel.clone(),
                            resolution.clone(),
                        );
                        // 自动重试由控制任务管理，命令循环仍能处理取消。
                        active = Some(tokio::spawn(async move {
                            // 所有重试都重新获取票据并重新认证设备密码。
                            let result = controller::run(
                                &config,
                                token,
                                device,
                                password,
                                &events,
                                latest,
                                inputs,
                                cancel.clone(),
                                resolution,
                            )
                            .await;
                            // 最终状态只在手动结束或重试耗尽时发送。
                            emit(
                                &events,
                                Event::Disconnected(if cancel.is_cancelled() {
                                    "已手动断开".into()
                                } else {
                                    match result {
                                        Ok(()) => "已断开连接".into(),
                                        Err(error) => format!("连接结束：{error:#}"),
                                    }
                                }),
                            );
                        }));
                    }
                }
            }
        });
    });
    // UI不持有任何底层网络状态。
    tx
}
// 短期控制请求使用独立的服务认证连接。
async fn rpc(config: &ClientConfig, message: Message) -> Result<Message> {
    // 请求超时不会影响已经运行的输入发送任务。
    tokio::time::timeout(Duration::from_secs(12), async {
        // 密钥只用于服务接入认证。
        let mut channel = secure::connect(&config.server.address, &config.server.auth_key).await?;
        // 发送有类型控制请求。
        channel.send(&message).await?;
        // 等待完整响应，不尝试恢复半帧。
        channel.receive().await
    })
    .await
    .context("服务端请求超时")?
}
// 匹配一次性角色票据后得到端点间的透明中继流。
async fn relay(
    config: &ClientConfig,
    id: String,
    ticket: String,
) -> Result<simple_remote_core::secure::BoxStream> {
    // 等待对端接入有明确期限。
    tokio::time::timeout(Duration::from_secs(35), async {
        // 中继角色也需要服务密钥认证。
        let mut channel = secure::connect(&config.server.address, &config.server.auth_key).await?;
        // 一次性票据由节点校验，不接受任意角色加入。
        channel.send(&Message::Join { id, ticket }).await?;
        // 成功后节点仅复制后续内层密文。
        match channel.receive::<Message>().await? {
            Message::Ready => Ok(channel.into_stream()),
            Message::Error(error) => bail!(error),
            _ => bail!("会话响应错误"),
        }
    })
    .await
    .context("等待被控端超时")?
}
// 被控在线登记与控制账号互相独立。
pub(crate) async fn registration(
    config: ClientConfig,
    device: String,
    identity: String,
    password: Arc<Mutex<String>>,
    busy: Arc<AtomicBool>,
    events: Events,
) {
    // 临时网络中断自动恢复设备在线状态。
    loop {
        // 一次登记只维护一个服务接入连接。
        let result: Result<()> = async {
            // 服务密钥认证后才允许登记。
            let mut channel =
                secure::connect(&config.server.address, &config.server.auth_key).await?;
            // 设备身份用于保持稳定码和防止被替换。
            channel
                .send(&Message::Register {
                    version: VERSION,
                    device: device.clone(),
                    identity: identity.clone(),
                })
                .await?;
            // 未成功登记不能显示在线。
            ensure!(
                matches!(channel.receive::<Message>().await?, Message::Registered),
                "设备登记失败"
            );
            // 此在线状态不要求控制账号登录。
            emit(&events, Event::Host("在线，可接受连接".into()));
            // 按节点心跳与通知顺序处理。
            loop {
                // 每次超时都会完整结束当前控制连接。
                let message =
                    tokio::time::timeout(Duration::from_secs(40), channel.receive::<Message>())
                        .await??;
                // 入站通知与心跳统一确认。
                channel.send(&Message::Pong).await?;
                // 远程控制必须另建端到端设备密码会话。
                if let Message::Incoming { id, ticket } = message {
                    // 一个设备最多接受一个活动被控会话。
                    if busy.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    // 密码只在短临界区内复制，不持锁执行网络。
                    let password = password
                        .lock()
                        .map_err(|_| anyhow::anyhow!("设备密码状态异常"))?
                        .clone();
                    // 独立任务持有当前会话所需句柄。
                    let (config, busy, events) = (config.clone(), busy.clone(), events.clone());
                    // 原生采集与输入只有host内认证完成后才初始化。
                    tokio::spawn(async move {
                        // 对端密码错误或网络失败都释放忙碌状态。
                        let result = if crate::platform::is_host_broker() {
                            crate::platform::broker_host(id, ticket, password).await
                        } else {
                            host::run(&config, id, ticket, password, events.clone()).await
                        };
                        // 下一次连接可以重新进入。
                        busy.store(false, Ordering::SeqCst);
                        // 错误阶段在本机显示，不记录密码。
                        emit(
                            &events,
                            Event::Host(match result {
                                Ok(()) => "在线，可接受连接".into(),
                                Err(error) => format!("被控会话结束：{error:#}"),
                            }),
                        );
                    });
                }
            }
        }
        .await;
        // 被控登记失败不影响主控独立的登录入口。
        if let Err(error) = result {
            emit(&events, Event::Host(format!("离线：{error:#}；3秒后重连")));
        }
        // 服务接入重试保持低频，不形成连接风暴。
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}
