//! 通过实际节点验证三次重连与手动取消；使用合成图像，不采集或注入输入。
use super::*;
// 首帧确认后由测试明确制造网络中断。
use tokio::sync::Notify;
// 合成被控只统计实际收到的连接申请。
use std::sync::atomic::AtomicUsize;

// 使用生产后台入口，只替换系统凭据库为独立内存条目。
fn account_backend(
    config: ClientConfig,
    account: &AccountStore,
    device: &str,
) -> (mpsc::Sender<Command>, std::sync::mpsc::Receiver<Event>) {
    // 有界事件队列和真实UI唤醒路径保持不变。
    let (events, receiver) = std::sync::mpsc::sync_channel(32);
    // 被控登记不触发屏幕采集或输入注入。
    let commands = start(
        config,
        LocalIdentity {
            // 仅使用测试范围的设备码。
            device: device.into(),
            // 每次重新打开保持同一设备身份。
            identity: format!("00000000-0000-4000-8000-{device:0>12}"),
            // 不使用任何用户本机设备密码。
            password: "test-only-host-password".into(),
            // 内存凭据随启动句柄共享，模拟系统凭据跨启动持久化。
            account: account.clone(),
        },
        Events::new(events, eframe::egui::Context::default()),
        Arc::new(Mutex::new(None)),
        Arc::new(Mutex::new(Vec::new())),
    );
    // 由测试明确关闭自己启动的后台。
    (commands, receiver)
}
// 等待真实后台认证结果，忽略免登录设备登记状态。
async fn account_login_event(receiver: &std::sync::mpsc::Receiver<Event>) -> Result<String> {
    // 所有等待有界，不让网络失败永久挂住测试。
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            // UI与测试都消费相同事件。
            while let Ok(event) = receiver.try_recv() {
                if let Event::Login(result) = event {
                    return result.map_err(anyhow::Error::msg);
                }
            }
            // 不阻塞当前异步运行时。
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?
}
// 真节点验证手动登录保存、完全结束后台、再启动恢复及明确退出清除。
#[tokio::test]
// 与其他节点测试一样只允许验收脚本提供回环节点。
#[ignore = "需要脚本启动的隔离实际节点"]
// 函数名沿用脚本筛选前缀，让最终Linux归档验收覆盖此项。
async fn live_stream_account_restores_after_restart_and_logout_clears() -> Result<()> {
    // 真实节点使用测试账号，与任何用户账号无关。
    let config = configuration()?;
    // 系统凭据库行为使用独立的官方内存后端。
    let account = AccountStore::in_memory();
    // 第一次没有保存信息，需要手动登录。
    let (first, events) = account_backend(config.clone(), &account, "987653");
    first
        .send(Command::Login("admin".into(), "acceptance-password".into()))
        .await?;
    assert_eq!(account_login_event(&events).await?, "admin");
    // 关闭后台但不退出登录，保存信息必须仍然存在。
    first.send(Command::Shutdown).await?;
    tokio::time::timeout(Duration::from_secs(5), first.closed()).await?;
    assert_eq!(
        account.load()?.context("成功登录后未保存账号")?.username,
        "admin"
    );
    // 不再发送任何Login命令，应自动重新向真实节点认证。
    let (second, events) = account_backend(config.clone(), &account, "987653");
    assert_eq!(account_login_event(&events).await?, "admin");
    // 明确退出登录必须删掉自动恢复凭据。
    second.send(Command::Logout).await?;
    // 等待命令顺序执行，Shutdown不会清除或创建凭据。
    second.send(Command::Shutdown).await?;
    tokio::time::timeout(Duration::from_secs(5), second.closed()).await?;
    assert!(account.load()?.is_none());
    // 第三次启动不应重新登录已退出的账号。
    let (third, events) = account_backend(config, &account, "987653");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        !events
            .try_iter()
            .any(|event| matches!(event, Event::Login(Ok(_))))
    );
    third.send(Command::Shutdown).await?;
    tokio::time::timeout(Duration::from_secs(5), third.closed()).await?;
    // 明确只报告实际执行的登录恢复流程。
    println!("通过：后台退出重开自动登录，明确退出后清除账号且不再恢复");
    Ok(())
}

// 只允许脚本准备的回环测试节点，禁止连接正常公网服务。
// 验证临时断网保留凭据，明确错误账号才删除。
#[tokio::test]
// 真认证拒绝仍然使用脚本提供的隔离节点。
#[ignore = "需要脚本启动的隔离实际节点"]
// 与恢复测试一起由Linux归档验收调用。
async fn live_stream_account_retains_on_network_error_but_clears_invalid_login() -> Result<()> {
    // 任何秘密都只属于测试节点和内存条目。
    let config = configuration()?;
    let account = AccountStore::in_memory();
    account.save(&SavedLogin {
        username: "admin".into(),
        password: "invalid-test-password".into(),
    })?;
    // 后台收到真实账号认证拒绝，不能反复提交错误密码。
    let (commands, events) = account_backend(config.clone(), &account, "987654");
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            // 等待生产代码确认保存的账号已失效。
            if events
                .try_iter()
                .any(|event| matches!(event, Event::Status(text) if text.contains("已失效")))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert!(account.load()?.is_none());
    commands.send(Command::Shutdown).await?;
    tokio::time::timeout(Duration::from_secs(5), commands.closed()).await?;
    // 端口零不能有监听服务，确定性模拟网络暂时不可用。
    let mut offline = config;
    offline.server.address = "127.0.0.1:0".into();
    account.save(&SavedLogin {
        username: "admin".into(),
        password: "acceptance-password".into(),
    })?;
    let (commands, events) = account_backend(offline, &account, "987654");
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            // 确保真正执行了连接尝试，不能仅检查初始值。
            if events
                .try_iter()
                .any(|event| matches!(event, Event::Status(text) if text.contains("暂时无法连接")))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    // 网络失败不得删除有效账号或密码。
    assert_eq!(account.load()?.context("断网误删账号")?.username, "admin");
    commands.send(Command::Shutdown).await?;
    tokio::time::timeout(Duration::from_secs(5), commands.closed()).await?;
    println!("通过：自动登录断网保留账号，认证明确失败才清除");
    Ok(())
}
// 只允许脚本准备的回环测试节点，禁止连接正常公网服务。
fn configuration() -> Result<ClientConfig> {
    // 实际节点地址由隔离验收脚本传入。
    let address =
        std::env::var("SIMPLE_REMOTE_STREAM_TEST_ADDRESS").context("需要隔离节点测试地址")?;
    // 不允许误将真实公网设备当作测试目标。
    ensure!(
        address.starts_with("127.0.0.1:"),
        "实际流测试只允许回环节点"
    );
    // 随机测试密钥不写到日志。
    let auth_key = std::env::var("SIMPLE_REMOTE_TEST_KEY")?;
    // 禁用P2P以固定本用例的断线时序；P2P另由节点验收覆盖。
    Ok(ClientConfig {
        server: simple_remote_core::config::ServerAddress { address, auth_key },
        network: simple_remote_core::config::Network { p2p: false },
    })
}
// 建立一个免登录登记的合成被控端。
async fn scripted_host(
    config: ClientConfig,
    device: &str,
    gate: Arc<Notify>,
    count: Arc<AtomicUsize>,
) -> Result<(tokio::task::JoinHandle<Result<()>>, Inputs)> {
    // 设备身份固定在测试码范围内，不修改正常设备。
    let device = device.to_owned();
    // 只执行实际产品的服务接入认证。
    let mut registration = secure::connect(&config.server.address, &config.server.auth_key).await?;
    // 每个独立用例使用不同设备码。
    registration
        .send(&Message::Register {
            version: VERSION,
            device: device.clone(),
            identity: uuid::Uuid::from_u128(device.parse()?).to_string(),
        })
        .await?;
    // 主控开始前确认登记已经成功。
    ensure!(
        matches!(
            registration.receive::<Message>().await?,
            Message::Registered
        ),
        "测试设备登记失败"
    );
    // 只保留本次合成端收到的小批次输入，绝不执行系统键鼠。
    let received: Inputs = Arc::new(Mutex::new(Vec::new()));
    let collected = received.clone();
    // 设备登记连接持续存在，意外断线只作用于会话流。
    let task = tokio::spawn(async move {
        // 网络通知是真实节点发出的消息。
        loop {
            // 不伪造客户端内部重试计数。
            let message: Message = registration.receive().await?;
            // 心跳与入站请求都遵守节点应答规则。
            registration.send(&Message::Pong).await?;
            // 每次控制申请必须实际经过节点匹配。
            if let Message::Incoming { id, ticket } = message {
                // 统计实际会话数量而不是函数循环次数。
                let index = count.fetch_add(1, Ordering::SeqCst);
                // 每条测试连接使用独立句柄。
                let (config, gate, collected) = (config.clone(), gate.clone(), collected.clone());
                // 只有第一条连接成功，后三条在握手前断开。
                tokio::spawn(async move {
                    // 节点中继票据仍然真实校验。
                    let stream = relay(&config, id, ticket).await?;
                    // 后续故障并非模拟内部错误，而是真正关闭字节流。
                    if index > 0 {
                        drop(stream);
                        return Ok::<(), anyhow::Error>(());
                    }
                    // 设备密码握手与生产被控端一致。
                    let channel = Secure::handshake(stream, "654321", false).await?;
                    // 同样走加密P2P/中继协商。
                    let (mut channel, _) =
                        simple_remote_core::session::negotiate(channel, &config, "654321", false)
                            .await?;
                    // 新版流能力必须由双方实际协商。
                    simple_remote_core::stream::negotiate_stream(&mut channel).await?;
                    // 合成图像只用于让主控确实完成首帧解码。
                    let image =
                        image::RgbaImage::from_pixel(128, 72, image::Rgba([36, 30, 20, 255]));
                    // 编码复用生产SIMD实现。
                    let (width, height, jpeg) =
                        codec::Encoder::new()?.encode(image, (1920, 1080))?;
                    // 真正经过端到端加密和节点中继传输。
                    channel
                        .send(&Desktop::VideoFrame {
                            sequence: 1,
                            width,
                            height,
                            encode_ms: 1,
                            jpeg,
                        })
                        .await?;
                    // 首帧持续可见时独立接收控制事件，验证真实输入发送而非只验证收帧。
                    tokio::select! {
                        _ = gate.notified() => {},
                        result = async {
                            loop {
                                match channel.receive::<Desktop>().await? {
                                    Desktop::Inputs(events) => {
                                        let mut received = collected.lock().map_err(|_| anyhow::anyhow!("合成输入状态异常"))?;
                                        ensure!(received.len() + events.len() <= 256, "合成输入超过测试上限");
                                        received.extend(events);
                                    }
                                    Desktop::StreamPing { stamp } => channel.send(&Desktop::StreamPong { stamp }).await?,
                                    Desktop::Close => return Ok::<(), anyhow::Error>(()),
                                    // 本用例不修改系统剪贴板，其他合法控制消息无需执行。
                                    Desktop::SetResolution { .. } | Desktop::FrameAck { .. } | Desktop::Clipboard(_) => {},
                                    _ => bail!("合成被控收到非预期控制消息"),
                                }
                            }
                        } => result?,
                    }
                    // 关闭后主控必须自行重新申请票据。
                    drop(channel);
                    // 合成被控不执行任何系统输入。
                    Ok(())
                });
            }
        }
    });
    Ok((task, received))
}
// 从真实服务端获取控制令牌。
async fn login(config: &ClientConfig) -> Result<String> {
    // 测试账号只存在于隔离节点配置。
    match rpc(
        config,
        Message::Login {
            username: "admin".into(),
            password: "acceptance-password".into(),
        },
    )
    .await?
    {
        // 控制端仍需真实登录。
        Message::LoggedIn { token } => Ok(token),
        // 节点拒绝时明确让测试失败。
        _ => bail!("测试控制账号登录失败"),
    }
}
// 等待首帧真正显示，避免把初次连接失败算作意外断开。
async fn wait_connected(receiver: &std::sync::mpsc::Receiver<Event>) -> Result<()> {
    // 合成图像应在有限时间内解码完成。
    tokio::time::timeout(Duration::from_secs(10), async {
        // 不阻塞异步执行器等待普通通道。
        loop {
            // 只接受生产代码发出的首帧成功事件。
            match receiver.try_recv() {
                // 此事件意味着真实JPEG已经解码到最新槽。
                Ok(Event::Connected { .. }) => return Ok(()),
                // 提前结束要保留诊断原因。
                Ok(Event::Disconnected(error)) => bail!(error),
                // 其他状态不影响首帧检查。
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    })
    .await
    .context("首帧连接超时")?
}
// 节点必须由外部脚本创建，因此默认测试不访问网络环境。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
// 不依赖真实屏幕、凭据库或输入权限。
#[ignore = "需要脚本启动的隔离实际节点"]
// 初次会话成功后连续失败，必须只申请三次恢复连接。
async fn live_stream_reconnects_three_times_after_real_disconnect() -> Result<()> {
    // 从隔离环境读取节点信息。
    let config = configuration()?;
    // 使用真实的控制登录令牌。
    let token = login(&config).await?;
    // 首帧后由测试制造断线。
    let gate = Arc::new(Notify::new());
    // 实际被控通知数是本用例的关键证据。
    let count = Arc::new(AtomicUsize::new(0));
    // 测试设备不与任何正常客户端共享身份。
    let (host, _) = scripted_host(config.clone(), "987651", gate.clone(), count.clone()).await?;
    // 使用与生产UI相同的有界事件通道和重绘上下文。
    let (sender, receiver) = std::sync::mpsc::sync_channel(64);
    // 不创建实际原生窗口。
    let events = Events::new(sender, eframe::egui::Context::default());
    // 真实控制流程使用自己的取消和画面状态。
    let control = tokio::spawn(async move {
        controller::run(
            &config,
            token,
            "987651".into(),
            "654321".into(),
            &events,
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(Vec::new())),
            CancellationToken::new(),
            Arc::new(AtomicU64::new(pack_resolution(1920, 1080))),
        )
        .await
    });
    // 确认确实建立连接后才断开。
    wait_connected(&receiver).await?;
    // 关闭真实首条加密字节流。
    gate.notify_one();
    // 1+2+3秒退避后应耗尽三次恢复预算。
    let result = tokio::time::timeout(Duration::from_secs(20), control).await??;
    // 不能无限重连，也不能把恢复耗尽误报成功。
    ensure!(
        result.is_err_and(|error| error.to_string().contains("自动重连3次失败")),
        "恢复耗尽结果不正确"
    );
    // 初次连接加上三次真实重试，恰好四条会话。
    ensure!(count.load(Ordering::SeqCst) == 4, "实际连接申请次数不正确");
    // 检查用户看到的恢复进度与网络申请一致。
    let attempts: Vec<_> = receiver
        .try_iter()
        .filter_map(|event| {
            if let Event::Reconnecting { attempt, .. } = event {
                Some(attempt)
            } else {
                None
            }
        })
        .collect();
    // 每次失败只通知一次，且不出现第四次恢复。
    ensure!(attempts == [1, 2, 3], "恢复进度不正确");
    // 只结束本用例创建的合成被控登记任务。
    host.abort();
    // 输出不包含任何真实或测试密码。
    println!("通过：真实断线后恰好三次重新连接，耗尽后停止");
    // 不操作用户运行中的客户端。
    Ok(())
}
// 手动断开必须优先于同时到达的网络失败。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
// 默认不创建外部网络依赖。
#[ignore = "需要脚本启动的隔离实际节点"]
// 手动取消后的新会话数必须保持零。
async fn live_stream_manual_disconnect_never_retries() -> Result<()> {
    // 仅连接本地隔离节点。
    let config = configuration()?;
    // 主控仍需正常登录。
    let token = login(&config).await?;
    // 网络流保持到手动取消之后才关闭。
    let gate = Arc::new(Notify::new());
    // 统计真实请求数量。
    let count = Arc::new(AtomicUsize::new(0));
    // 第二个测试使用独立设备码。
    let (host, _) = scripted_host(config.clone(), "987652", gate.clone(), count.clone()).await?;
    // UI只接收状态，不访问原生桌面。
    let (sender, receiver) = std::sync::mpsc::sync_channel(64);
    // Context默认对象只用于安全重绘通知。
    let events = Events::new(sender, eframe::egui::Context::default());
    // 这与用户点击断开触发的取消对象一致。
    let cancel = CancellationToken::new();
    // 给控制任务自己的取消句柄副本。
    let task_cancel = cancel.clone();
    // 使用完整生产网络和JPEG解码流程。
    let control = tokio::spawn(async move {
        controller::run(
            &config,
            token,
            "987652".into(),
            "654321".into(),
            &events,
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(Vec::new())),
            task_cancel,
            Arc::new(AtomicU64::new(pack_resolution(1920, 1080))),
        )
        .await
    });
    // 首先等待真实首帧。
    wait_connected(&receiver).await?;
    // 模拟用户手动断开。
    cancel.cancel();
    // 同时关闭对端，覆盖手动取消和网络失败的竞争情况。
    gate.notify_one();
    // 取消不应等待任何重试退避。
    tokio::time::timeout(Duration::from_secs(2), control).await???;
    // 超过第一轮恢复退避后仍不应产生新连接。
    tokio::time::sleep(Duration::from_millis(1100)).await;
    // 首条会话之后没有第二次入站申请。
    ensure!(
        count.load(Ordering::SeqCst) == 1,
        "手动断开错误地触发了重连"
    );
    // UI也不能短暂闪出恢复提示。
    ensure!(
        !receiver
            .try_iter()
            .any(|event| matches!(event, Event::Reconnecting { .. })),
        "手动取消出现了自动恢复提示"
    );
    // 仅清理本次合成任务。
    host.abort();
    // 不含凭据的结果说明。
    println!("通过：手动断开不触发重新连接");
    // 测试没有执行任何系统输入。
    Ok(())
}
// 实际节点验证画面可见之后的反向输入，不能把接收画面误当作控制可用。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "需要脚本启动的隔离实际节点"]
async fn live_stream_inputs_cross_real_node_without_system_injection() -> Result<()> {
    // 只使用回环节点、隔离设备码和合成输入，不访问真实Windows桌面。
    let config = configuration()?;
    let token = login(&config).await?;
    let gate = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let (host, received) = scripted_host(config.clone(), "987656", gate.clone(), count).await?;
    // 使用完整生产控制流程，首帧解码成功后才投递UI同型事件。
    let (sender, receiver) = std::sync::mpsc::sync_channel(64);
    let events = Events::new(sender, eframe::egui::Context::default());
    let inputs: Inputs = Arc::new(Mutex::new(Vec::new()));
    let outgoing = inputs.clone();
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let control = tokio::spawn(async move {
        controller::run(
            &config,
            token,
            "987656".into(),
            "654321".into(),
            &events,
            Arc::new(Mutex::new(None)),
            outgoing,
            stop,
            Arc::new(AtomicU64::new(pack_resolution(1280, 720))),
        )
        .await
    });
    wait_connected(&receiver).await?;
    // 移动、按下/释放、滚轮和文本必须全部按原顺序穿过加密中继。
    let expected = vec![
        Input::Move { x: 0.35, y: 0.6 },
        Input::Button {
            button: 0,
            down: true,
        },
        Input::Button {
            button: 0,
            down: false,
        },
        Input::Scroll { x: 0, y: 1 },
        Input::Key {
            key: "Enter".into(),
            down: true,
        },
        Input::Key {
            key: "Enter".into(),
            down: false,
        },
        Input::Text("合成反向输入".into()),
    ];
    *inputs
        .lock()
        .map_err(|_| anyhow::anyhow!("合成输入队列异常"))? = expected.clone();
    // 观察真实被控网络收到的内容，不读取内部发送计数来代替传输结果。
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let actual = received
                .lock()
                .map_err(|_| anyhow::anyhow!("合成输入记录异常"))?
                .clone();
            if actual.len() >= expected.len() {
                ensure!(
                    serde_json::to_value(&actual)? == serde_json::to_value(&expected)?,
                    "反向输入顺序或内容不一致"
                );
                return Ok::<(), anyhow::Error>(());
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .context("实际节点反向输入超时")??;
    // 只停止本测试任务，不调用任何原生输入或用户进程接口。
    cancel.cancel();
    gate.notify_one();
    tokio::time::timeout(Duration::from_secs(2), control).await???;
    host.abort();
    println!("通过：首帧后鼠标、按钮、滚轮、按键和文本按序穿过实际节点，未注入系统输入");
    Ok(())
}
