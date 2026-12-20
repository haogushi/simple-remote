//! 文字、图片、文件、冲突和取消的完整后台回归，只使用单条内存剪贴板替身。
use super::*;
// 测试结果可以在异步轮询中观察，不触碰真实剪贴板。
use std::sync::atomic::{AtomicBool, AtomicUsize};

// 小型测试快照可克隆，与生产大文件流式源分开。
#[derive(Clone, PartialEq, Eq)]
enum Value {
    // UTF-8 正文。
    Text(String),
    // 合成图片像素。
    Image(u32, u32, Vec<u8>),
    // 测试临时目录中的本机根路径。
    Files(Vec<PathBuf>),
}
// 每端持有独立值和写入次数，验证没有回传循环。
struct Memory {
    // 仅测试代码能够修改该快照。
    value: Mutex<Option<Value>>,
    // 记录后台实际调用系统写入的次数。
    writes: AtomicUsize,
    // 模拟系统剪贴板暂时被锁定。
    writable: AtomicBool,
}
// 测试初始状态不调用系统 API。
impl Memory {
    // 每个端点都是独立实例，不替换全局后端。
    fn new(value: Option<Value>) -> Arc<Self> {
        Arc::new(Self {
            value: Mutex::new(value),
            writes: AtomicUsize::new(0),
            writable: AtomicBool::new(true),
        })
    }
    // 模拟用户复制，不计入后台系统写入次数。
    fn set(&self, value: Value) {
        if let Ok(mut slot) = self.value.lock() {
            *slot = Some(value);
        }
    }
    // 测试读取不包含生产节点或账号信息。
    fn get(&self) -> Option<Value> {
        self.value.lock().ok().and_then(|value| value.clone())
    }
}
// 系统句柄替身只引用当前测试的端点。
struct Store(Arc<Memory>);
// 文件仍真实写入测试自己的私有暂存目录，验证可粘贴路径。
impl ClipboardStore for Store {
    // 每次读取按生产格式构造快照。
    fn read(&mut self) -> Result<Option<Snapshot>> {
        // 内容只来自测试创建的值。
        Ok(match self.0.get() {
            Some(Value::Text(value)) => Some(Snapshot::Text(value)),
            Some(Value::Image(width, height, rgba)) => Some(Snapshot::Image {
                width,
                height,
                rgba,
            }),
            Some(Value::Files(roots)) => Some(Snapshot::Files(FileBatch::inspect(roots)?)),
            None => None,
        })
    }
    // 可模拟写入失败，不能在系统未完成时放行粘贴。
    fn write(&mut self, value: &Snapshot) -> Result<()> {
        // 锁定状态只影响本次剪贴板操作。
        ensure!(
            self.0.writable.load(Ordering::Acquire),
            "测试剪贴板暂时锁定"
        );
        // 只克隆受控的小型测试数据。
        self.0.set(match value {
            Snapshot::Text(value) => Value::Text(value.clone()),
            Snapshot::Image {
                width,
                height,
                rgba,
            } => Value::Image(*width, *height, rgba.clone()),
            Snapshot::Files(batch) => Value::Files(batch.roots.clone()),
        });
        // 写入次数用于验证无回传循环。
        self.0.writes.fetch_add(1, Ordering::AcqRel);
        // 等同于本机系统接口设置成功。
        Ok(())
    }
}
// 两端通过真正 Noise 会话互传生产剪贴板消息。
struct Pair {
    // 控制端独立剪贴板。
    a: Arc<Memory>,
    // 被控端独立剪贴板。
    b: Arc<Memory>,
    // 粘贴状态由生产系统线程更新。
    paste: Arc<PasteSignals>,
    // 保留缓存至本测试结束，模拟客户端进程。
    events: Vec<Events>,
    // Guard 清理未完成工作。
    guards: Vec<Guard>,
    // 测试只取消自己创建的内存连接。
    stop: CancellationToken,
    // 连接任务可以完整等待退出。
    bridges: Vec<tokio::task::JoinHandle<Result<()>>>,
}
// 桥接复用实际加密序列与协议类型。
async fn bridge(
    mut writer: simple_remote_core::secure::SecureSender,
    mut reader: simple_remote_core::secure::SecureReceiver,
    mut outgoing: Outgoing,
    incoming: Incoming,
    stop: CancellationToken,
) -> Result<()> {
    // 两个方向独立等待，避免单向大文件阻止反向确认。
    tokio::select! {
        biased;
        // 测试结束先响应显式取消。
        _ = stop.cancelled() => Ok(()),
        // 唯一发送任务保持 Noise 消息顺序。
        result = async { loop { writer.send(&simple_remote_core::protocol::Desktop::Clipboard(outgoing.next().await?)).await?; } } => result,
        // 消息进入与产品一致的有界接收入口。
        result = async { loop { match reader.receive::<simple_remote_core::protocol::Desktop>().await? { simple_remote_core::protocol::Desktop::Clipboard(value) => incoming.receive(value)?, _ => anyhow::bail!("测试连接收到非剪贴板消息") } } } => result,
    }
}
// 不初始化原生窗口、账号或真实系统剪贴板。
impl Pair {
    // 两个内存剪贴板默认同时启动同步。
    async fn new(a: Arc<Memory>, b: Arc<Memory>) -> Result<Self> {
        // 先认证，测试也不在成功握手之前创建剪贴板会话。
        let (x, y) = tokio::io::duplex(32 * 1024);
        // 小型内存流提供真实背压。
        let (x, y) = tokio::join!(
            simple_remote_core::secure::Secure::handshake(Box::new(x), "123456", true),
            simple_remote_core::secure::Secure::handshake(Box::new(y), "123456", false)
        );
        // 连接建立后使用与真实节点相同的会话构造路径。
        Self::with_streams(a, b, x?, y?)
    }
    // 已认证的中继/直连都可以使用同样的生产剪贴板线程。
    fn with_streams(
        a: Arc<Memory>,
        b: Arc<Memory>,
        x: simple_remote_core::secure::Secure,
        y: simple_remote_core::secure::Secure,
    ) -> Result<Self> {
        // 每个测试有独立上下文及事件通道。
        let make_events = || {
            let (sender, _) = mpsc::sync_channel(32);
            Events::new(sender, eframe::egui::Context::default())
        };
        // 缓存与端点进程同生命周期。
        let events = vec![make_events(), make_events()];
        // 替身构造器只传递本次测试的条目。
        let a_store = a.clone();
        let b_store = b.clone();
        // 直接调用生产会话，禁止使用真实系统接口。
        let (ga, ia, oa) = start_with(
            true,
            events[0].clone(),
            Box::new(move || Ok(Box::new(Store(a_store.clone())))),
        );
        // 被控端默认具备同样能力。
        let (gb, ib, ob) = start_with(
            false,
            events[1].clone(),
            Box::new(move || Ok(Box::new(Store(b_store.clone())))),
        );
        // 测试粘贴状态也使用真正的原子标记。
        let paste = oa.paste.clone();
        // 每个端点独立读写。
        let ((aw, ar), (bw, br)) = (x.split(), y.split());
        // 生命周期只属于本测试。
        let stop = CancellationToken::new();
        // 原生线程与网络两侧都持续并行处理。
        let bridges = vec![
            tokio::spawn(bridge(aw, ar, oa, ia, stop.clone())),
            tokio::spawn(bridge(bw, br, ob, ib, stop.clone())),
        ];
        // 所有资源都由 Pair 持有，测试退出不会遗留进程。
        Ok(Self {
            a,
            b,
            paste,
            events,
            guards: vec![ga, gb],
            stop,
            bridges,
        })
    }
    // 正常结束时先取消原生工作，再等待内存网络连接退出。
    async fn close(mut self) -> Result<()> {
        // 只结束本测试的两个会话。
        self.guards.clear();
        // 网络收发同时停止。
        self.stop.cancel();
        // 完整收集连接任务的结果。
        for bridge in self.bridges.drain(..) {
            bridge.await??;
        }
        // 给 IO 线程一个有限清理窗口。
        tokio::time::sleep(Duration::from_millis(150)).await;
        // 不影响任何真实剪贴板或用户文件。
        Ok(())
    }
}

// 最终部署包的隔离节点上验证真实登录、登记、中继与文件剪贴板传输。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "需要脚本启动的隔离实际节点，只使用内存剪贴板替身"]
async fn live_stream_clipboard_files_cross_real_node_both_directions() -> Result<()> {
    // 必须由验收脚本显式提供回环地址。
    let address = std::env::var("SIMPLE_REMOTE_STREAM_TEST_ADDRESS")?;
    // 禁止把生产节点当作测试目标。
    ensure!(
        address.starts_with("127.0.0.1:"),
        "剪贴板节点验收只允许回环地址"
    );
    // 测试密钥只存在本次环境变量中。
    let config = simple_remote_core::config::ClientConfig {
        server: simple_remote_core::config::ServerAddress {
            address,
            auth_key: std::env::var("SIMPLE_REMOTE_TEST_KEY")?,
        },
        network: simple_remote_core::config::Network { p2p: false },
    };
    // 测试设备码不与既有四项后台用例冲突。
    let mut registration =
        simple_remote_core::secure::connect(&config.server.address, &config.server.auth_key)
            .await?;
    // 免登录登记仍需要服务接入认证。
    registration
        .send(&simple_remote_core::protocol::Message::Register {
            version: simple_remote_core::protocol::VERSION,
            device: "987655".into(),
            identity: uuid::Uuid::from_u128(987655).to_string(),
        })
        .await?;
    // 节点必须明确确认登记。
    ensure!(
        matches!(
            registration
                .receive::<simple_remote_core::protocol::Message>()
                .await?,
            simple_remote_core::protocol::Message::Registered
        ),
        "剪贴板测试设备登记失败"
    );
    // 登录使用验收脚本专属账号，不读取真实账号凭据。
    let response = super::super::rpc(
        &config,
        simple_remote_core::protocol::Message::Login {
            username: "admin".into(),
            password: "acceptance-password".into(),
        },
    )
    .await?;
    // 不把账号错误当作中继可用。
    let token = match response {
        simple_remote_core::protocol::Message::LoggedIn { token } => token,
        _ => anyhow::bail!("剪贴板测试账号登录失败"),
    };
    // 生产节点签发实际控制票据。
    let response = super::super::rpc(
        &config,
        simple_remote_core::protocol::Message::Connect {
            token: token.clone(),
            device: "987655".into(),
        },
    )
    .await?;
    // 控制侧票据只在当前测试使用。
    let (id, controller_ticket) = match response {
        simple_remote_core::protocol::Message::Session { id, ticket } => (id, ticket),
        _ => anyhow::bail!("剪贴板测试控制票据失败"),
    };
    // 正常心跳不影响被控入站通知。
    let host_ticket = loop {
        match registration
            .receive::<simple_remote_core::protocol::Message>()
            .await?
        {
            simple_remote_core::protocol::Message::Incoming { ticket, .. } => break ticket,
            simple_remote_core::protocol::Message::Ping => {
                registration
                    .send(&simple_remote_core::protocol::Message::Pong)
                    .await?
            }
            _ => anyhow::bail!("剪贴板测试入站通知无效"),
        }
    };
    // 入站通知按生产登记协议回应，不触发节点心跳超时。
    registration
        .send(&simple_remote_core::protocol::Message::Pong)
        .await?;
    // 两个角色都必须用真实中继一次性票据。
    let (a, b) = tokio::join!(
        super::super::relay(&config, id.clone(), controller_ticket),
        super::super::relay(&config, id, host_ticket)
    );
    // 接入认证和设备密码认证相互独立。
    let (a, b) = tokio::join!(
        simple_remote_core::secure::Secure::handshake(a?, "123456", true),
        simple_remote_core::secure::Secure::handshake(b?, "123456", false)
    );
    // 明确协商新的内层流能力，节点仍保持外层兼容。
    let (mut a, mut b) = (a?, b?);
    // 节点不解析内层剪贴板消息。
    let (x, y) = tokio::join!(
        simple_remote_core::stream::negotiate_stream(&mut a),
        simple_remote_core::stream::negotiate_stream(&mut b)
    );
    // 版本不匹配时不能启动同步。
    x?;
    y?;
    // 全部文件只存在当前测试临时目录。
    let files = tempfile::tempdir()?;
    // 文件超过两块，必须走真实累计确认才能完成。
    let bytes: Vec<u8> = (0..98_317).map(|n| (n % 239) as u8).collect();
    // 中文文件名覆盖 UTF-8 清单。
    let source = files.path().join("实际节点文件.bin");
    // 不接触任何正常用户文件。
    std::fs::write(&source, &bytes)?;
    // 使用真实认证流和单条内存剪贴板替身。
    let pair = Pair::with_streams(
        Memory::new(Some(Value::Files(vec![source.clone()]))),
        Memory::new(None),
        a,
        b,
    )?;
    // 只有本地缓存写完并发布后才能看到文件列表。
    until(|| matches!(pair.b.get(), Some(Value::Files(_)))).await?;
    // 核验最终缓存正文。
    let Some(Value::Files(paths)) = pair.b.get() else {
        anyhow::bail!("实际节点文件未发布");
    };
    // 对端必须获得自己的本机路径而非发送者绝对路径。
    assert_ne!(paths[0], source);
    // 逐字节对比真实跨节点传输内容。
    assert_eq!(std::fs::read(&paths[0])?, bytes);
    // 被控方向发送独立文件，覆盖反向同步。
    let reverse = files.path().join("实际节点反向.txt");
    // 反向内容同样不进入测试日志。
    std::fs::write(&reverse, "反向文件核验")?;
    // 模拟另一端主动复制。
    pair.b.set(Value::Files(vec![reverse.clone()]));
    // 反向中继解密和系统发布都必须完成。
    until(|| match pair.a.get() {
        Some(Value::Files(paths)) => paths.first().is_some_and(|path| {
            path != &reverse
                && std::fs::read_to_string(path).is_ok_and(|text| text == "反向文件核验")
        }),
        _ => false,
    })
    .await?;
    // 关闭测试自己的文件和网络工作线程。
    pair.close().await?;
    // 撤销本次登录令牌，不影响其他测试登录。
    let logout = super::super::rpc(
        &config,
        simple_remote_core::protocol::Message::Logout { token },
    )
    .await?;
    // 撤销必须收到明确确认，不能把未知响应误当成功。
    ensure!(
        matches!(logout, simple_remote_core::protocol::Message::Ready),
        "剪贴板测试令牌撤销未确认"
    );
    // 日志只报告行为结论，不含正文、密钥、路径或令牌。
    println!("通过：实际节点双向文件剪贴板、中文名称、多块确认和完成后发布");
    // 登记连接释放后节点正常清理在线状态。
    Ok(())
}
// 断言失败时同样触发会话取消，避免遗留测试工作。
impl Drop for Pair {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
// 等待明确结果，不能用固定长睡眠冒充传输完成。
async fn until(mut predicate: impl FnMut() -> bool) -> Result<()> {
    // 本机合成测试不依赖公网速度。
    let deadline = Instant::now() + Duration::from_secs(8);
    // 异步等待给双方后台线程执行机会。
    while !predicate() {
        ensure!(Instant::now() < deadline, "剪贴板回归等待超时");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // 条件已真实满足。
    Ok(())
}

// Unicode、反向变化和无回传循环覆盖完整默认同步路径。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clipboard_default_bidirectional_text_and_image_do_not_echo() -> Result<()> {
    // 两端初始内容冲突时，控制端优先。
    let pair = Pair::new(
        Memory::new(Some(Value::Text("控制端初始".into()))),
        Memory::new(Some(Value::Text("被控端初始".into()))),
    )
    .await?;
    // 等待初始化真正收敛。
    until(|| pair.b.get() == Some(Value::Text("控制端初始".into()))).await?;
    // 再从被控端复制中文、换行和 emoji。
    let text = Value::Text("双向文字\r\n🙂".into());
    // 模拟用户本地复制。
    pair.b.set(text.clone());
    // 反向同步同样默认开启。
    until(|| pair.a.get() == Some(text.clone())).await?;
    // 合成图片覆盖 PNG 编码、传输、解码和原生格式写入。
    let image = Value::Image(
        32,
        24,
        (0..32 * 24)
            .flat_map(|n| [(n % 255) as u8, 100, 180, 255])
            .collect(),
    );
    // 图片由控制端复制。
    pair.a.set(image.clone());
    // 图片像素应保持无损。
    until(|| pair.b.get() == Some(image.clone())).await?;
    // 内容稳定后写入次数不应继续增长。
    let writes = pair.a.writes.load(Ordering::Acquire) + pair.b.writes.load(Ordering::Acquire);
    // 覆盖至少两次正常轮询周期。
    tokio::time::sleep(Duration::from_millis(650)).await;
    // 防止两端不断回传自己刚写入的内容。
    assert_eq!(
        writes,
        pair.a.writes.load(Ordering::Acquire) + pair.b.writes.load(Ordering::Acquire)
    );
    // 完整退出测试自己的连接。
    pair.close().await
}

// 真正写出文件缓存，覆盖多块、中文目录、空文件和反向复制。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clipboard_files_and_folders_are_pasteable_both_ways() -> Result<()> {
    // 所有源文件都由当前测试独立创建。
    let source = tempfile::tempdir()?;
    // 中文根目录和空子目录都必须保留。
    let root = source.path().join("中文资料");
    // 文件夹复制不应丢失空目录。
    std::fs::create_dir_all(root.join("空目录"))?;
    // 大于两个块，必须依靠累计确认才能继续。
    let bytes: Vec<u8> = (0..70_013).map(|n| (n % 251) as u8).collect();
    // 创建有正文和无正文的文件。
    std::fs::write(root.join("数据.bin"), &bytes)?;
    // 空文件也应出现在接收端。
    std::fs::write(root.join("空文件.txt"), [])?;
    // 连接前已经复制的文件也自动同步。
    let pair = Pair::new(
        Memory::new(Some(Value::Files(vec![root.clone()]))),
        Memory::new(None),
    )
    .await?;
    // 接收方只有完成全部内容后才获得文件路径。
    until(|| matches!(pair.b.get(), Some(Value::Files(_)))).await?;
    // 从接收端系统剪贴板取出可粘贴的本地路径。
    let Some(Value::Files(paths)) = pair.b.get() else {
        anyhow::bail!("文件剪贴板未发布");
    };
    // 不允许把发送端绝对路径误当成已经接收。
    assert_ne!(paths[0], root);
    // 文件名、正文、空目录及空文件都保持一致。
    assert_eq!(std::fs::read(paths[0].join("数据.bin"))?, bytes);
    // 空目录不是普通文件。
    assert!(paths[0].join("空目录").is_dir());
    // 空文件仍具备正确长度。
    assert_eq!(std::fs::metadata(paths[0].join("空文件.txt"))?.len(), 0);
    // 被控端再次复制一个独立文件，验证反向文件传输。
    let reverse = source.path().join("反向.txt");
    // 不复用已经接收的相同路径作为新复制。
    std::fs::write(&reverse, "反向文件内容")?;
    // 系统剪贴板出现变化后自动发送。
    pair.b.set(Value::Files(vec![reverse.clone()]));
    // 等待控制端剪贴板切换到收到的文件。
    until(|| match pair.a.get() {
        Some(Value::Files(paths)) => paths.first().is_some_and(|path| {
            path.file_name() == reverse.file_name()
                && path != &reverse
                && std::fs::read_to_string(path).is_ok_and(|value| value == "反向文件内容")
        }),
        _ => false,
    })
    .await?;
    // 完成目录必须跨会话断开保持，直到客户端后台退出。
    assert!(
        pair.events[1]
            .clipboard_files
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存锁异常"))?
            .batches
            > 0
    );
    // 关闭只影响测试自己的缓存和连接。
    pair.close().await
}

// 系统剪贴板仍锁定时，复制完成不能被当成可以粘贴。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn clipboard_paste_waits_for_native_publish_and_cancel_cleans_partial_files() -> Result<()> {
    // 对端可以收包但暂时无法写系统剪贴板。
    let b = Memory::new(None);
    // 模拟 Windows 剪贴板被另一个进程占用。
    b.writable.store(false, Ordering::Release);
    // 启动真实后台和加密传输。
    let pair = Pair::new(
        Memory::new(Some(Value::Text("必须等写入后再粘贴".into()))),
        b.clone(),
    )
    .await?;
    // 请求粘贴后系统线程立即采样。
    pair.paste.request.store(1, Ordering::Release);
    // 即使数据包早已接收，原生失败时仍不能放行。
    tokio::time::sleep(Duration::from_millis(400)).await;
    // 旧剪贴板不能作为新内容的替代。
    assert_eq!(pair.paste.ready.load(Ordering::Acquire), 0);
    // 系统恢复后默认自动完成发布。
    b.writable.store(true, Ordering::Release);
    // 只有对端完成确认后才能执行粘贴。
    until(|| pair.paste.ready.load(Ordering::Acquire) >= 1).await?;
    // 关闭测试会话。
    pair.close().await?;
    // 单独验证未完成文件取消会清理目录并返还预算。
    let cache = Arc::new(FileCache::default());
    // 清单只有当前测试自己的相对文件名。
    let mut target = Target::new(
        Format::Files(vec![simple_remote_core::clipboard::FileEntry {
            path: "未完成.bin".into(),
            directory: false,
            size: 16,
        }]),
        16,
        &cache,
    )?;
    // 保存唯一目录用于核验取消清理。
    let path = match &target {
        Target::Files { lease, .. } => lease.root()?.to_owned(),
        _ => anyhow::bail!("错误的测试接收类型"),
    };
    // 写入部分正文，尚未获得任何发布资格。
    target.write(&[1; 8])?;
    // 网络取消等同释放未完成接收目标。
    drop(target);
    // 不能留下半份文件或继续占用缓存预算。
    assert!(!path.exists());
    // 预留额度也必须归还。
    assert_eq!(
        cache
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("缓存锁异常"))?
            .bytes,
        0
    );
    // 无真实剪贴板副作用。
    Ok(())
}

// 文件确认停止和大画面背压同时发生时，生产控制循环仍要发送键鼠。
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clipboard_file_window_does_not_block_input_when_video_is_blocked() -> Result<()> {
    // 内存剪贴板内容超过两块，发送线程随后必然等待确认。
    let memory = Memory::new(Some(Value::Text("x".repeat(CHUNK_BYTES * 4))));
    // 测试专用事件对象不连接原生窗口或账号。
    let (sender, _) = mpsc::sync_channel(32);
    // 原生剪贴板始终使用单条替身。
    let events = Events::new(sender, eframe::egui::Context::default());
    // 只创建当前测试的工作线程。
    let (guard, _incoming, outgoing) = start_with(
        true,
        events,
        Box::new(move || Ok(Box::new(Store(memory.clone())))),
    );
    // 小缓冲产生真实加密写背压。
    let (a, b) = tokio::io::duplex(1024);
    // 主控与合成被控通过实际设备认证。
    let (a, b) = tokio::join!(
        simple_remote_core::secure::Secure::handshake(Box::new(a), "123456", true),
        simple_remote_core::secure::Secure::handshake(Box::new(b), "123456", false)
    );
    // 视频方向刻意不读取。
    let ((aw, _ar), (mut bw, mut br)) = (a?.split(), b?.split());
    // 输入队列与生产 UI 使用同样的类型和上限。
    let inputs = Arc::new(Mutex::new(Vec::new()));
    // 控制端唯一写任务仍执行生产代码。
    let (_urgent, urgent) = async_mpsc::channel(4);
    // 当前画面设置不影响此剪贴板用例。
    let resolution = Arc::new(AtomicU64::new(super::super::pack_resolution(1280, 720)));
    // 输入以独立4ms周期调度。
    let control = tokio::spawn(super::super::controller::send_control(
        aw,
        urgent,
        inputs.clone(),
        resolution,
        Instant::now(),
        outgoing,
    ));
    // 大图发送必须遇到背压。
    let video = tokio::spawn(async move {
        bw.send(&simple_remote_core::protocol::Desktop::VideoFrame {
            sequence: 1,
            width: 1920,
            height: 1080,
            encode_ms: 1,
            jpeg: vec![5; 4 * 1024 * 1024],
        })
        .await
    });
    // 确认恰好收到两个文件块，此后不返还剪贴板确认。
    let mut blocks = 0;
    // 握手后每条业务消息都经过认证。
    while blocks < CHUNK_WINDOW {
        // 测试不能因错误调度无限等待。
        let message = tokio::time::timeout(
            Duration::from_secs(3),
            br.receive::<simple_remote_core::protocol::Desktop>(),
        )
        .await??;
        // 只有实际文件内容块计入窗口。
        if matches!(
            message,
            simple_remote_core::protocol::Desktop::Clipboard(ClipboardWire::Chunk { .. })
        ) {
            blocks += 1;
        }
    }
    // 直接向与 UI 相同的队列加入移动动作。
    inputs
        .lock()
        .map_err(|_| anyhow::anyhow!("输入锁异常"))?
        .push(simple_remote_core::protocol::Input::Move { x: 0.25, y: 0.75 });
    // 剪贴板确认暂停也不能挡住这个输入。
    let input = tokio::time::timeout(Duration::from_millis(250), async {
        // 忽略同方向已经排队的心跳与分辨率设置。
        loop {
            let message = br
                .receive::<simple_remote_core::protocol::Desktop>()
                .await?;
            if let simple_remote_core::protocol::Desktop::Inputs(batch) = message {
                return Ok::<_, anyhow::Error>(batch);
            }
        }
    })
    .await??;
    // 验证收到的确实是当前鼠标输入。
    assert!(
        matches!(input.as_slice(), [simple_remote_core::protocol::Input::Move { x, y }] if *x == 0.25 && *y == 0.75)
    );
    // 大画面仍然被阻塞，证明没有先发送完画面。
    assert!(!video.is_finished());
    // 确认缺失时不能多发送第三个文件块。
    assert_eq!(guard.0.lock()?.sent, CHUNK_BYTES as u64 * CHUNK_WINDOW);
    // 只取消当前测试的网络任务。
    control.abort();
    video.abort();
    // 剪贴板工作通过自身取消令牌退出。
    drop(guard);
    // 不采集屏幕，也不注入任何真实鼠标动作。
    Ok(())
}
