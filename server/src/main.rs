//! 单进程节点：设备登记、账号认证、一次性会话票据、中继及 UDP 地址发现。
use anyhow::{Context, Result, bail, ensure};
// 引入服务端状态所需的明确依赖。
use simple_remote_core::{
    // 声明或赋值服务端状态所需的明确状态。
    config::{self, ServerConfig},
    // 声明或赋值服务端状态所需的明确状态。
    protocol::{Message, VERSION},
    // 声明或赋值服务端状态所需的明确状态。
    secure::Secure,
    // 结束当前服务端状态分支或调用。
};
// 引入服务端状态所需的明确依赖。
use std::{
    // 声明或赋值服务端状态所需的明确状态。
    collections::HashMap,
    // 声明或赋值服务端状态所需的明确状态。
    sync::Arc,
    // 声明或赋值服务端状态所需的明确状态。
    time::{Duration, Instant},
    // 结束当前服务端状态分支或调用。
};
// 引入服务端状态所需的明确依赖。
use tokio::{
    // 声明或赋值服务端状态所需的明确状态。
    net::{TcpListener, TcpStream, UdpSocket},
    // 声明或赋值服务端状态所需的明确状态。
    sync::{Mutex, mpsc, oneshot},
    // 限制等待时间并及时释放连接资源。
    time::timeout,
    // 结束当前服务端状态分支或调用。
};
// 引入服务端状态所需的明确依赖。
use uuid::Uuid;

// 定义服务端状态的数据结构与状态边界。
struct Host {
    // 稳定设备身份用于防止设备码被其他客户端占用。
    identity: String,
    // 声明或赋值服务端状态所需的明确状态。
    generation: String,
    // 把操作投递给有界后台通道。
    sender: mpsc::Sender<Message>,
    // 结束当前服务端状态分支或调用。
}
// 定义服务端状态的数据结构与状态边界。
struct Ticket {
    // 声明或赋值服务端状态所需的明确状态。
    host: String,
    // 声明或赋值服务端状态所需的明确状态。
    controller: String,
    // 声明或赋值服务端状态所需的明确状态。
    expires: Instant,
    // 声明或赋值服务端状态所需的明确状态。
    waiting: Option<(bool, oneshot::Sender<Secure>)>,
    // 结束当前服务端状态分支或调用。
}
// 定义服务端状态的数据结构与状态边界。
struct State {
    // 声明或赋值服务端状态所需的明确状态。
    config: ServerConfig,
    // 声明或赋值服务端状态所需的明确状态。
    hosts: Mutex<HashMap<String, Host>>,
    // 登录令牌决定主动控制权限。
    tokens: Mutex<HashMap<String, Instant>>,
    // 一次性票据绑定会话角色和有效期。
    tickets: Mutex<HashMap<String, Ticket>>,
    // 声明或赋值服务端状态所需的明确状态。
    attempts: Mutex<HashMap<std::net::IpAddr, (Instant, u32)>>,
    // 声明或赋值服务端状态所需的明确状态。
    identities: Mutex<HashMap<String, String>>,
    // 稳定设备身份用于防止设备码被其他客户端占用。
    identity_path: std::path::PathBuf,
    // 结束当前服务端状态分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[tokio::main]
// 实现 main，封装服务端状态的当前操作。
async fn main() -> Result<()> {
    // 声明或赋值服务端状态所需的明确状态。
    let base = config::executable_dir()?;
    // 声明或赋值服务端状态所需的明确状态。
    let path = std::env::args()
        // 继续完成当前服务端状态调用并保留错误传播。
        .nth(1)
        // 声明或赋值服务端状态所需的明确状态。
        .map(std::path::PathBuf::from)
        // 继续完成当前服务端状态调用并保留错误传播。
        .unwrap_or(base.join("config/config.toml"));
    // 声明或赋值服务端状态所需的明确状态。
    let config: ServerConfig = config::load(&path)?;
    // 服务接入密钥必须与节点配置一致。
    config::validate_key(&config.server.auth_key)?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(!config.users.is_empty(), "至少配置一个控制账号");
    // 声明或赋值服务端状态所需的明确状态。
    let mut names = std::collections::HashSet::new();
    // 按有界流程遍历或等待服务端状态事件。
    for user in &config.users {
        // 拒绝不满足当前阶段约束的数据。
        ensure!(
            // 密码只在当前认证或系统凭据边界内使用。
            !user.username.is_empty()
                && user.password.chars().count() >= 6
                && names.insert(&user.username),
            // 执行当前服务端状态步骤并保持调用顺序。
            "用户名不可为空或重复，密码至少 6 个字符" // 结束当前服务端状态分支或调用。
                                                      // 结束当前服务端状态分支或调用。
        );
        // 结束当前服务端状态分支或调用。
    }
    // 声明或赋值服务端状态所需的明确状态。
    let address = format!("{}:{}", config.server.listen, config.server.port);
    // 声明或赋值服务端状态所需的明确状态。
    let listener = TcpListener::bind(&address).await.context("TCP 监听失败")?;
    // 声明或赋值服务端状态所需的明确状态。
    let udp = UdpSocket::bind(&address)
        // 继续完成当前服务端状态调用并保留错误传播。
        .await
        // 补充失败阶段或读取当前界面上下文。
        .context("UDP 地址发现监听失败")?;
    // 声明或赋值服务端状态所需的明确状态。
    std::fs::create_dir_all(base.join("data"))?;
    // 稳定设备身份用于防止设备码被其他客户端占用。
    let identity_path = base.join("data/devices.toml");
    // 稳定设备身份用于防止设备码被其他客户端占用。
    let identities = if identity_path.exists() {
        // 稳定设备身份用于防止设备码被其他客户端占用。
        config::load(&identity_path)?
    // 处理当前条件未满足时的替代路径。
    } else {
        // 声明或赋值服务端状态所需的明确状态。
        HashMap::new()
        // 结束当前服务端状态分支或调用。
    };
    // 声明或赋值服务端状态所需的明确状态。
    let state = Arc::new(State {
        // 执行当前服务端状态步骤并保持调用顺序。
        config,
        // 声明或赋值服务端状态所需的明确状态。
        hosts: Mutex::new(HashMap::new()),
        // 登录令牌决定主动控制权限。
        tokens: Mutex::new(HashMap::new()),
        // 一次性票据绑定会话角色和有效期。
        tickets: Mutex::new(HashMap::new()),
        // 声明或赋值服务端状态所需的明确状态。
        attempts: Mutex::new(HashMap::new()),
        // 声明或赋值服务端状态所需的明确状态。
        identities: Mutex::new(identities),
        // 稳定设备身份用于防止设备码被其他客户端占用。
        identity_path,
        // 结束当前服务端状态分支或调用。
    });
    // 为独立工作创建受生命周期约束的任务。
    tokio::spawn(async move {
        // 执行当前服务端状态步骤并保持调用顺序。
        let mut buffer = [0; 128];
        // 按有界流程遍历或等待服务端状态事件。
        loop {
            // 按当前状态选择服务端状态处理路径。
            if let Ok((size, peer)) = udp.recv_from(&mut buffer).await
                // 执行当前服务端状态步骤并保持调用顺序。
                && size == 64
                // 执行当前服务端状态步骤并保持调用顺序。
                && buffer[..8] == *b"SRDISC01"
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 执行当前服务端状态步骤并保持调用顺序。
                let response = format!("SRADDR01{peer}");
                // 按协议顺序发送消息，失败向上传递。
                let _ = udp.send_to(response.as_bytes(), peer).await;
                // 结束当前服务端状态分支或调用。
            }
            // 结束当前服务端状态分支或调用。
        }
        // 结束当前服务端状态分支或调用。
    });
    // 输出 UTF-8 状态且不包含认证秘密。
    println!("Simple Remote 服务端已启动：{address}（TCP/UDP）");
    // 声明或赋值服务端状态所需的明确状态。
    let permits = Arc::new(tokio::sync::Semaphore::new(1024));
    // 按有界流程遍历或等待服务端状态事件。
    loop {
        // 声明或赋值服务端状态所需的明确状态。
        tokio::select! {
            // 执行当前服务端状态步骤并保持调用顺序。
            accepted = listener.accept() => {
                // 维护当前连接的有序字节流边界。
                let (stream, peer) = accepted?;
                // 执行当前服务端状态步骤并保持调用顺序。
                let Ok(permit) = permits.clone().try_acquire_owned() else { continue; };
                // 执行当前服务端状态步骤并保持调用顺序。
                let state = state.clone();
                // 为独立工作创建受生命周期约束的任务。
                tokio::spawn(async move {
                    // 执行当前服务端状态步骤并保持调用顺序。
                    let _permit = permit;
                    // 维护当前连接的有序字节流边界。
                    if let Err(error) = handle(stream, peer.ip(), state).await { eprintln!("连接结束：{error:#}"); }
                // 结束当前服务端状态分支或调用。
                });
            // 结束当前服务端状态分支或调用。
            }
            // 声明或赋值服务端状态所需的明确状态。
            signal = tokio::signal::ctrl_c() => { signal?; break; }
        // 结束当前服务端状态分支或调用。
        }
        // 结束当前服务端状态分支或调用。
    }
    // 向调用者返回当前服务端状态处理结果。
    Ok(())
    // 结束当前服务端状态分支或调用。
}
// 实现 handle，封装服务端状态的当前操作。
async fn handle(stream: TcpStream, ip: std::net::IpAddr, state: Arc<State>) -> Result<()> {
    // 执行当前服务端状态步骤并保持调用顺序。
    {
        // 在短临界区内访问共享状态。
        let mut attempts = state.attempts.lock().await;
        // 声明或赋值服务端状态所需的明确状态。
        attempts.retain(|_, (time, _)| time.elapsed() < Duration::from_secs(60));
        // 拒绝不满足当前阶段约束的数据。
        ensure!(
            // 执行当前服务端状态步骤并保持调用顺序。
            attempts.len() < 4096 || attempts.contains_key(&ip),
            // 执行当前服务端状态步骤并保持调用顺序。
            "连接来源过多" // 结束当前服务端状态分支或调用。
                           // 结束当前服务端状态分支或调用。
        );
        // 声明或赋值服务端状态所需的明确状态。
        let entry = attempts.entry(ip).or_insert((Instant::now(), 0));
        // 执行当前服务端状态步骤并保持调用顺序。
        entry.1 += 1;
        // 拒绝不满足当前阶段约束的数据。
        ensure!(entry.1 <= 120, "请求过于频繁，请稍后重试");
        // 结束当前服务端状态分支或调用。
    }
    // 维护当前连接的有序字节流边界。
    stream.set_nodelay(true)?;
    // 限制等待时间并及时释放连接资源。
    let mut channel = timeout(
        // 声明或赋值服务端状态所需的明确状态。
        Duration::from_secs(10),
        // 服务接入密钥必须与节点配置一致。
        Secure::handshake(Box::new(stream), &state.config.server.auth_key, false),
        // 结束当前服务端状态分支或调用。
    )
    // 继续完成当前服务端状态调用并保留错误传播。
    .await??;
    // 限制等待时间并及时释放连接资源。
    let request: Message = timeout(Duration::from_secs(10), channel.receive()).await??;
    // 按当前状态选择服务端状态处理路径。
    match request {
        // 声明或赋值服务端状态所需的明确状态。
        Message::Register {
            // 执行当前服务端状态步骤并保持调用顺序。
            version,
            // 执行当前服务端状态步骤并保持调用顺序。
            device,
            // 稳定设备身份用于防止设备码被其他客户端占用。
            identity,
            // 执行当前服务端状态步骤并保持调用顺序。
        } => {
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 执行当前服务端状态步骤并保持调用顺序。
                version == VERSION
                    // 执行当前服务端状态步骤并保持调用顺序。
                    && simple_remote_core::device::valid_device_code(&device)
                    // 稳定设备身份用于防止设备码被其他客户端占用。
                    && identity.len() == 36,
                // 执行当前服务端状态步骤并保持调用顺序。
                "设备登记参数错误" // 结束当前服务端状态分支或调用。
                                   // 结束当前服务端状态分支或调用。
            );
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 在短临界区内访问共享状态。
                let mut identities = state.identities.lock().await;
                // 按当前状态选择服务端状态处理路径。
                if let Some(saved) = identities.get(&device) {
                    // 稳定设备身份用于防止设备码被其他客户端占用。
                    ensure!(saved == &identity, "设备码已被占用");
                // 处理当前条件未满足时的替代路径。
                } else {
                    // 拒绝不满足当前阶段约束的数据。
                    ensure!(identities.len() < 100_000, "设备登记已达容量限制");
                    // 稳定设备身份用于防止设备码被其他客户端占用。
                    identities.insert(device.clone(), identity.clone());
                    // 声明或赋值服务端状态所需的明确状态。
                    let text = toml::to_string(&*identities)?;
                    // 稳定设备身份用于防止设备码被其他客户端占用。
                    std::fs::write(&state.identity_path, text)?;
                    // 结束当前服务端状态分支或调用。
                }
                // 结束当前服务端状态分支或调用。
            }
            // 通过认证通道交换当前阶段的有类型消息。
            let (sender, mut receiver) = mpsc::channel(8);
            // 声明或赋值服务端状态所需的明确状态。
            let generation = Uuid::new_v4().to_string();
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 在短临界区内访问共享状态。
                let mut hosts = state.hosts.lock().await;
                // 拒绝不满足当前阶段约束的数据。
                ensure!(!hosts.contains_key(&device), "设备已在线");
                // 执行当前服务端状态步骤并保持调用顺序。
                hosts.insert(
                    // 执行当前服务端状态步骤并保持调用顺序。
                    device.clone(),
                    // 执行当前服务端状态步骤并保持调用顺序。
                    Host {
                        // 稳定设备身份用于防止设备码被其他客户端占用。
                        identity,
                        // 声明或赋值服务端状态所需的明确状态。
                        generation: generation.clone(),
                        // 把操作投递给有界后台通道。
                        sender,
                        // 结束当前服务端状态分支或调用。
                    },
                    // 结束当前服务端状态分支或调用。
                );
                // 结束当前服务端状态分支或调用。
            }
            // 声明或赋值服务端状态所需的明确状态。
            let result: Result<()> = async {
                // 通过认证通道交换当前阶段的有类型消息。
                channel.send(&Message::Registered).await?;
                // 按有界流程遍历或等待服务端状态事件。
                loop {
                    // 心跳采用请求应答，避免取消半帧读取破坏流边界。
                    if let Ok(Some(message)) =
                        // 限制等待时间并及时释放连接资源。
                        timeout(Duration::from_secs(15), receiver.recv()).await
                    // 执行当前服务端状态步骤并保持调用顺序。
                    {
                        // 通过认证通道交换当前阶段的有类型消息。
                        channel.send(&message).await?;
                    // 处理当前条件未满足时的替代路径。
                    } else {
                        // 通过认证通道交换当前阶段的有类型消息。
                        channel.send(&Message::Ping).await?;
                        // 结束当前服务端状态分支或调用。
                    }
                    // 声明或赋值服务端状态所需的明确状态。
                    let reply: Message =
                        // 限制等待时间并及时释放连接资源。
                        timeout(Duration::from_secs(15), channel.receive()).await??;
                    // 拒绝不满足当前阶段约束的数据。
                    ensure!(matches!(reply, Message::Pong), "设备心跳协议错误");
                    // 结束当前服务端状态分支或调用。
                }
                // 结束当前服务端状态分支或调用。
            }
            // 继续完成当前服务端状态调用并保留错误传播。
            .await;
            // 在短临界区内访问共享状态。
            let mut hosts = state.hosts.lock().await;
            // 按当前状态选择服务端状态处理路径。
            if hosts
                // 继续完成当前服务端状态调用并保留错误传播。
                .get(&device)
                // 继续完成当前服务端状态调用并保留错误传播。
                .is_some_and(|h| h.generation == generation)
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 执行当前服务端状态步骤并保持调用顺序。
                hosts.remove(&device);
                // 结束当前服务端状态分支或调用。
            }
            // 执行当前服务端状态步骤并保持调用顺序。
            result?;
            // 结束当前服务端状态分支或调用。
        }
        // 密码只在当前认证或系统凭据边界内使用。
        Message::Login { username, password } => {
            // 执行当前服务端状态步骤并保持调用顺序。
            let valid =
                // 执行当前服务端状态步骤并保持调用顺序。
                state.config.users.iter().any(|user| {
                    // 密码只在当前认证或系统凭据边界内使用。
                    user.username == username && constant_equal(&user.password, &password)
                // 结束当前服务端状态分支或调用。
                });
            // 按当前状态选择服务端状态处理路径。
            if !valid {
                // 通过认证通道交换当前阶段的有类型消息。
                channel
                    // 按协议顺序发送消息，失败向上传递。
                    .send(&Message::Error("用户名或密码错误".into()))
                    // 继续完成当前服务端状态调用并保留错误传播。
                    .await?;
                // 向调用者返回当前服务端状态处理结果。
                return Ok(());
                // 结束当前服务端状态分支或调用。
            }
            // 登录令牌决定主动控制权限。
            let token = Uuid::new_v4().to_string();
            // 登录令牌决定主动控制权限。
            let mut tokens = state.tokens.lock().await;
            // 登录令牌决定主动控制权限。
            tokens.retain(|_, expiry| *expiry > Instant::now());
            // 登录令牌决定主动控制权限。
            ensure!(tokens.len() < 4096, "登录会话数量已达上限");
            // 登录令牌决定主动控制权限。
            tokens.insert(token.clone(), Instant::now() + Duration::from_secs(43200));
            // 登录令牌决定主动控制权限。
            drop(tokens);
            // 登录令牌决定主动控制权限。
            channel.send(&Message::LoggedIn { token }).await?;
            // 结束当前服务端状态分支或调用。
        }
        // 登录令牌决定主动控制权限。
        Message::Logout { token } => {
            // 登录令牌决定主动控制权限。
            state.tokens.lock().await.remove(&token);
            // 通过认证通道交换当前阶段的有类型消息。
            channel.send(&Message::Ready).await?;
            // 结束当前服务端状态分支或调用。
        }
        // 登录令牌决定主动控制权限。
        Message::Connect { token, device } => {
            // 按当前状态选择服务端状态处理路径。
            if state
                // 登录令牌决定主动控制权限。
                .tokens
                // 在短临界区内访问共享状态。
                .lock()
                // 继续完成当前服务端状态调用并保留错误传播。
                .await
                // 登录令牌决定主动控制权限。
                .get(&token)
                // 声明或赋值服务端状态所需的明确状态。
                .is_none_or(|expiry| *expiry <= Instant::now())
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 通过认证通道交换当前阶段的有类型消息。
                channel
                    // 按协议顺序发送消息，失败向上传递。
                    .send(&Message::Error("请先登录，或登录已过期".into()))
                    // 继续完成当前服务端状态调用并保留错误传播。
                    .await?;
                // 向调用者返回当前服务端状态处理结果。
                return Ok(());
                // 结束当前服务端状态分支或调用。
            }
            // 把操作投递给有界后台通道。
            let sender = state.hosts.lock().await.get(&device).map(|host| {
                // 稳定设备身份用于防止设备码被其他客户端占用。
                let _ = &host.identity;
                // 把操作投递给有界后台通道。
                host.sender.clone()
                // 结束当前服务端状态分支或调用。
            });
            // 把操作投递给有界后台通道。
            let Some(sender) = sender else {
                // 通过认证通道交换当前阶段的有类型消息。
                channel.send(&Message::Error("设备不在线".into())).await?;
                // 向调用者返回当前服务端状态处理结果。
                return Ok(());
                // 结束当前服务端状态分支或调用。
            };
            // 声明或赋值服务端状态所需的明确状态。
            let id = Uuid::new_v4().to_string();
            // 声明或赋值服务端状态所需的明确状态。
            let host = Uuid::new_v4().to_string();
            // 声明或赋值服务端状态所需的明确状态。
            let controller = Uuid::new_v4().to_string();
            // 执行当前服务端状态步骤并保持调用顺序。
            {
                // 一次性票据绑定会话角色和有效期。
                let mut tickets = state.tickets.lock().await;
                // 一次性票据绑定会话角色和有效期。
                tickets.retain(|_, ticket| ticket.expires > Instant::now());
                // 一次性票据绑定会话角色和有效期。
                ensure!(tickets.len() < 1024, "待连接会话过多");
                // 一次性票据绑定会话角色和有效期。
                tickets.insert(
                    // 执行当前服务端状态步骤并保持调用顺序。
                    id.clone(),
                    // 执行当前服务端状态步骤并保持调用顺序。
                    Ticket {
                        // 声明或赋值服务端状态所需的明确状态。
                        host: host.clone(),
                        // 声明或赋值服务端状态所需的明确状态。
                        controller: controller.clone(),
                        // 声明或赋值服务端状态所需的明确状态。
                        expires: Instant::now() + Duration::from_secs(30),
                        // 声明或赋值服务端状态所需的明确状态。
                        waiting: None,
                        // 结束当前服务端状态分支或调用。
                    },
                    // 结束当前服务端状态分支或调用。
                );
                // 结束当前服务端状态分支或调用。
            }
            // 把操作投递给有界后台通道。
            sender
                // 按协议顺序发送消息，失败向上传递。
                .try_send(Message::Incoming {
                    // 声明或赋值服务端状态所需的明确状态。
                    id: id.clone(),
                    // 一次性票据绑定会话角色和有效期。
                    ticket: host,
                    // 结束当前服务端状态分支或调用。
                })
                // 补充失败阶段或读取当前界面上下文。
                .context("被控端繁忙")?;
            // 通过认证通道交换当前阶段的有类型消息。
            channel
                // 按协议顺序发送消息，失败向上传递。
                .send(&Message::Session {
                    // 执行当前服务端状态步骤并保持调用顺序。
                    id,
                    // 一次性票据绑定会话角色和有效期。
                    ticket: controller,
                    // 结束当前服务端状态分支或调用。
                })
                // 继续完成当前服务端状态调用并保留错误传播。
                .await?;
            // 结束当前服务端状态分支或调用。
        }
        // 一次性票据绑定会话角色和有效期。
        Message::Join { id, ticket } => {
            // 通过认证通道交换当前阶段的有类型消息。
            let (tx, rx) = oneshot::channel();
            // 执行当前服务端状态步骤并保持调用顺序。
            let partner = {
                // 一次性票据绑定会话角色和有效期。
                let mut tickets = state.tickets.lock().await;
                // 一次性票据绑定会话角色和有效期。
                let room = tickets.get_mut(&id).context("连接票据无效或已使用")?;
                // 拒绝不满足当前阶段约束的数据。
                ensure!(room.expires > Instant::now(), "连接票据过期");
                // 一次性票据绑定会话角色和有效期。
                let host_role = ticket == room.host;
                // 一次性票据绑定会话角色和有效期。
                ensure!(host_role || ticket == room.controller, "连接票据错误");
                // 把操作投递给有界后台通道。
                if let Some((previous_role, sender)) = room.waiting.take() {
                    // 拒绝不满足当前阶段约束的数据。
                    ensure!(previous_role != host_role, "连接角色重复");
                    // 一次性票据绑定会话角色和有效期。
                    tickets.remove(&id);
                    // 把操作投递给有界后台通道。
                    Some(sender)
                // 处理当前条件未满足时的替代路径。
                } else {
                    // 执行当前服务端状态步骤并保持调用顺序。
                    room.waiting = Some((host_role, tx));
                    // 执行当前服务端状态步骤并保持调用顺序。
                    None
                    // 结束当前服务端状态分支或调用。
                }
                // 结束当前服务端状态分支或调用。
            };
            // 按当前状态选择服务端状态处理路径。
            if let Some(partner) = partner {
                // 执行当前服务端状态步骤并保持调用顺序。
                partner
                    // 通过认证通道交换当前阶段的有类型消息。
                    .send(channel)
                    // 声明或赋值服务端状态所需的明确状态。
                    .map_err(|_| anyhow::anyhow!("对端已断开"))?;
            // 处理当前条件未满足时的替代路径。
            } else {
                // 限制等待时间并及时释放连接资源。
                let mut partner = timeout(Duration::from_secs(30), rx).await??;
                // 通过认证通道交换当前阶段的有类型消息。
                channel.send(&Message::Ready).await?;
                // 按协议顺序发送消息，失败向上传递。
                partner.send(&Message::Ready).await?;
                // 通过认证通道交换当前阶段的有类型消息。
                let mut left = channel.into_stream();
                // 维护当前连接的有序字节流边界。
                let mut right = partner.into_stream();
                // 中继仅复制端到端密文，超时和断开释放两端资源。
                timeout(
                    // 声明或赋值服务端状态所需的明确状态。
                    Duration::from_secs(43200),
                    // 声明或赋值服务端状态所需的明确状态。
                    tokio::io::copy_bidirectional(&mut left, &mut right),
                    // 结束当前服务端状态分支或调用。
                )
                // 继续完成当前服务端状态调用并保留错误传播。
                .await??;
                // 结束当前服务端状态分支或调用。
            }
            // 结束当前服务端状态分支或调用。
        }
        // 终止当前失败路径并向调用者返回原因。
        _ => bail!("不支持的控制消息"),
        // 结束当前服务端状态分支或调用。
    }
    // 向调用者返回当前服务端状态处理结果。
    Ok(())
    // 结束当前服务端状态分支或调用。
}
// 实现 constant_equal，封装服务端状态的当前操作。
fn constant_equal(left: &str, right: &str) -> bool {
    // 引入服务端状态所需的明确依赖。
    use sha2::{Digest, Sha256};
    // 声明或赋值服务端状态所需的明确状态。
    let a = Sha256::digest(left.as_bytes());
    // 声明或赋值服务端状态所需的明确状态。
    let b = Sha256::digest(right.as_bytes());
    // 执行当前服务端状态步骤并保持调用顺序。
    a.iter()
        // 继续完成当前服务端状态调用并保留错误传播。
        .zip(b.iter())
        // 继续完成当前服务端状态调用并保留错误传播。
        .fold(0u8, |diff, (x, y)| diff | (x ^ y))
        // 执行当前服务端状态步骤并保持调用顺序。
        == 0
    // 结束当前服务端状态分支或调用。
}
