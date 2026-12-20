//! 主控收帧与JPEG解码分离，输入每4ms独立发送，意外断线最多重连三次。
use super::*;
// 流协议与画面资源边界跨端一致。
use simple_remote_core::{
    secure::{SecureReceiver, SecureSender},
    stream::{negotiate_stream, validate_dimensions},
};
// 最新压缩帧和短型控制消息分别使用适当的有界通道。
use tokio::sync::{mpsc as async_mpsc, watch};
// 往返时间由本地单调时钟计算。
use std::time::Instant;
// 性能数据只需要原子小整数。
use std::sync::atomic::AtomicU32;

// 一次手动连接管理后续有限重试。
#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    config: &ClientConfig,
    token: String,
    device: String,
    password: String,
    events: &Events,
    latest: LatestFrame,
    inputs: Inputs,
    cancel: CancellationToken,
    resolution: Arc<AtomicU64>,
) -> Result<()> {
    // 第一次连接失败不冒充已连接后的自动恢复。
    let mut ever_connected = false;
    // 每次连续故障最多重新连接三次。
    let mut retries = 0u8;
    // 成功重连后的下一次故障重新获得三次恢复预算。
    loop {
        // 每次尝试独立记录是否确实收到了可显示画面。
        let established = Arc::new(AtomicBool::new(false));
        // 清除旧会话输入，避免重连后发送过去的点击。
        if let Ok(mut pending) = inputs.lock() {
            pending.clear();
        }
        // 用户取消在建连、解码或重试阶段都能及时结束。
        let result = tokio::select! {
            // 手动取消不会进入重连循环。
            _ = cancel.cancelled() => return Ok(()),
            // 每次重连重新获取票据和端到端握手。
            result = attempt(config, &token, &device, &password, events, latest.clone(), inputs.clone(), resolution.clone(), established.clone(), cancel.child_token()) => result,
        };
        // 取消与网络错误同时到达时，用户意图优先，不能先显示一次自动重连。
        if cancel.is_cancelled() {
            return Ok(());
        }
        // 确实恢复过连接时重置连续失败次数。
        if established.load(Ordering::Relaxed) {
            retries = 0;
            ever_connected = true;
        }
        // 初始连接失败或重试耗尽时交还真实错误。
        if retries >= 3 {
            // 连续恢复失败时明确告知次数已经用完。
            bail!(
                "自动重连3次失败：{}",
                result
                    .err()
                    .map(|error| format!("{error:#}"))
                    .unwrap_or_else(|| "对端已断开".into())
            );
        }
        // 首次尚未成功建立的连接由用户决定是否重试。
        if !ever_connected {
            return result;
        }
        // 每个未恢复的故障只能消耗一次重试额度。
        retries += 1;
        // 界面保留当前远控窗口并显示恢复状态。
        emit(
            events,
            Event::Reconnecting {
                attempt: retries,
                reason: result
                    .err()
                    .map(|error| format!("{error:#}"))
                    .unwrap_or_else(|| "对端已断开".into()),
            },
        );
        // 递增短等待避免节点刚重连时立即失败。
        tokio::select! {
            // 取消重试立即终止。
            _ = cancel.cancelled() => return Ok(()),
            // 最多分别等待1、2、3秒。
            _ = tokio::time::sleep(Duration::from_secs(u64::from(retries))) => {},
        }
    }
}
// 一次连接有独立的加密状态、解码器和画面槽。
#[allow(clippy::too_many_arguments)]
async fn attempt(
    config: &ClientConfig,
    token: &str,
    device: &str,
    password: &str,
    events: &Events,
    latest: LatestFrame,
    inputs: Inputs,
    resolution: Arc<AtomicU64>,
    established: Arc<AtomicBool>,
    // 继承用户取消，避免旧解码任务在手动关闭后重新打开视口。
    stop: CancellationToken,
) -> Result<()> {
    // 连接阶段反馈不会阻塞输入或被控登记任务。
    emit(events, Event::Status("正在连接设备…".into()));
    // 控制账号和目标设备都必须由节点校验。
    let response = rpc(
        config,
        Message::Connect {
            token: token.to_owned(),
            device: device.to_owned(),
        },
    )
    .await?;
    // 仅接受当前申请获得的单次角色票据。
    let (id, ticket) = match response {
        Message::Session { id, ticket } => (id, ticket),
        Message::Error(error) => bail!(error),
        _ => bail!("会话分配失败"),
    };
    // 先取得透明中继，再验证目标设备密码。
    let stream = relay(config, id, ticket).await?;
    // 无论中继还是P2P都必须完成端到端设备认证。
    let channel = tokio::time::timeout(
        Duration::from_secs(10),
        Secure::handshake(stream, password, true),
    )
    .await
    .context("设备密码验证超时")??;
    // P2P切换同样使用设备密码加密，不把密码交给节点。
    let (mut channel, direct) =
        simple_remote_core::session::negotiate(channel, config, password, true).await?;
    // 双方能力明确后才启用独立输入和画面方向。
    tokio::time::timeout(Duration::from_secs(10), negotiate_stream(&mut channel)).await??;
    // 只有设备认证和流协商完成后才开启本会话的输入计数。
    let _input_trace = super::input_diagnostics::CONTROLLER.start();
    // 设备认证与能力协商通过后，默认启用文字、图片和文件双向同步。
    let (_clipboard_guard, clipboard_in, clipboard_out) =
        super::clipboard::start(true, events.clone());
    // 使用同一Noise会话的独立读写端。
    let (writer, reader) = channel.split();
    // 网络接收只保留一张最新JPEG，不等待解码。
    let (frames_tx, mut frames_rx) = watch::channel::<Option<Arc<Desktop>>>(None);
    // 确认等短控制消息走独立的有界方向。
    let (outgoing_tx, outgoing_rx) = async_mpsc::channel(32);
    // RTT由Ping/Pong在同一业务链路实测。
    let rtt = Arc::new(AtomicU32::new(0));
    // 取消令牌只属于当前一次尝试。
    // 同步解码工作可等待新压缩帧而不占用UI线程。
    let handle = tokio::runtime::Handle::current();
    // 工作线程持有必要的短生命周期元数据。
    let (decode_events, decode_stop, decode_rtt) = (events.clone(), stop.clone(), rtt.clone());
    // 成功回调只在第一帧真正解码后发出。
    let (device, password) = (device.to_owned(), password.to_owned());
    // 连续帧复用一个原生JPEG解码器。
    let mut decoder = tokio::task::spawn_blocking(move || -> Result<()> {
        // 初始化只发生一次，不再每帧生成阻塞任务。
        let mut decoder = super::codec::Decoder::new()?;
        // 只对成功解码和显示的帧统计帧率。
        let mut clock = Instant::now();
        // 每个统计周期重新累积。
        let mut decoded = 0u32;
        // 循环只取最新帧，避免慢CPU解码旧画面。
        while !decode_stop.is_cancelled() {
            // 网络结束会关闭watch通道并唤醒此等待。
            if handle.block_on(frames_rx.changed()).is_err() {
                break;
            }
            // 复制Arc不会复制大型JPEG载荷。
            let packet = frames_rx.borrow_and_update().clone();
            // 初始空槽不产生图像。
            let Some(packet) = packet else {
                continue;
            };
            // 只有经过网络边界校验的业务视频进入解码。
            if let Desktop::VideoFrame {
                width,
                height,
                encode_ms,
                jpeg,
                ..
            } = packet.as_ref()
            {
                // 解码耗时使用本地单调时钟。
                let started = Instant::now();
                // 图像头再次校验尺寸后分配RGBA。
                let rgba = decoder.decode(*width, *height, jpeg)?;
                // 手动结束期间完成的旧画面不能重新激活远控窗口。
                if decode_stop.is_cancelled() {
                    break;
                }
                // 仅保留最新的可显示像素。
                if let Ok(mut slot) = latest.lock() {
                    *slot = Some(Frame {
                        width: *width,
                        height: *height,
                        rgba,
                    });
                }
                // 立即唤醒UI，不额外等待固定30ms轮询。
                decode_events.wake();
                // 连接历史只在确实显示首帧后更新。
                if !established.swap(true, Ordering::Relaxed) {
                    emit(
                        &decode_events,
                        Event::Connected {
                            device: device.clone(),
                            password: password.clone(),
                            direct,
                        },
                    );
                }
                // 只统计真实解码完成的帧。
                decoded = decoded.saturating_add(1);
                // 性能状态最多每秒更新一次。
                if clock.elapsed() >= Duration::from_secs(1) {
                    // 这些指标帮助区分网络与采集/解码瓶颈。
                    emit(
                        &decode_events,
                        Event::Stats {
                            fps: (f64::from(decoded) / clock.elapsed().as_secs_f64()).round()
                                as u32,
                            rtt_ms: decode_rtt.load(Ordering::Relaxed),
                            encode_ms: *encode_ms,
                            decode_ms: started.elapsed().as_millis().min(u128::from(u32::MAX))
                                as u32,
                        },
                    );
                    // 开始新的测量周期。
                    clock = Instant::now();
                    decoded = 0;
                }
            }
        }
        // 释放解码状态，丢弃尚未显示的历史画面。
        Ok(())
    });
    // Ping时间戳仅与本次连接起点比较。
    let started = Instant::now();
    // 两个网络方向与解码同时运行。
    let result = tokio::select! {
        // 网络接收立刻确认，不等待解码完成。
        result = receive_frames(reader, frames_tx, outgoing_tx, rtt, started, clipboard_in) => result,
        // 输入按4ms调度，与画面下载互不等待。
        result = send_control(writer, outgoing_rx, inputs, resolution, started, clipboard_out) => result,
        // 解码异常同样释放整条会话。
        result = &mut decoder => result?,
    };
    // 接收方向关闭后，watch会唤醒解码器退出。
    stop.cancel();
    // 不重复轮询已消费的JoinHandle。
    if !decoder.is_finished() {
        let _ = tokio::time::timeout(Duration::from_secs(2), &mut decoder).await;
    }
    // 网络异常由上层决定是否进入三次重连。
    result
}
// 接收大图时反向输入保持可写。
async fn receive_frames(
    mut reader: SecureReceiver,
    frames: watch::Sender<Option<Arc<Desktop>>>,
    outgoing: async_mpsc::Sender<Desktop>,
    rtt: Arc<AtomicU32>,
    started: Instant,
    clipboard: super::clipboard::Incoming,
) -> Result<()> {
    // 同一读端不取消半消息后继续读取。
    loop {
        // 超时表示本次会话失效，交由外层重建。
        let message =
            tokio::time::timeout(Duration::from_secs(15), reader.receive::<Desktop>()).await??;
        // 所有载荷均已通过端到端认证。
        match message {
            // 只投递有界小块，文件写入与系统剪贴板都在独立线程。
            Desktop::Clipboard(message) => clipboard.receive(message)?,
            // 视频只是发布到最新槽，不同步执行解码。
            Desktop::VideoFrame {
                sequence,
                width,
                height,
                encode_ms,
                jpeg,
            } => {
                // 在分配解码缓冲前校验尺寸。
                validate_dimensions(width, height)?;
                // 新帧直接替换未解码的旧帧。
                frames.send_replace(Some(Arc::new(Desktop::VideoFrame {
                    sequence,
                    width,
                    height,
                    encode_ms,
                    jpeg,
                })));
                // 收到完整密文消息即可返还网络额度。
                outgoing.send(Desktop::FrameAck { sequence }).await?;
            }
            // 往返时间戳只使用本地起点，不依赖跨机时钟同步。
            Desktop::StreamPong { stamp } => rtt.store(
                (started
                    .elapsed()
                    .as_micros()
                    .saturating_sub(u128::from(stamp))
                    / 1000)
                    .min(u128::from(u32::MAX)) as u32,
                Ordering::Relaxed,
            ),
            // 对端明确结束也属于非手动的连接中断。
            Desktop::Close => bail!("对端已断开"),
            // 权限或平台错误保留真实原因。
            Desktop::Error(error) => bail!(error),
            // 不允许其他消息绕过当前状态。
            _ => bail!("低延迟流收到非预期画面消息"),
        }
    }
}
// 控制方向不等待JPEG下载或解码。
pub(super) async fn send_control(
    mut writer: SecureSender,
    mut outgoing: async_mpsc::Receiver<Desktop>,
    inputs: Inputs,
    resolution: Arc<AtomicU64>,
    started: Instant,
    mut clipboard: super::clipboard::Outgoing,
) -> Result<()> {
    // 高频调度只在确实有输入时发送，不形成空消息风暴。
    let mut tick = tokio::time::interval(Duration::from_millis(4));
    // 落后时丢弃旧调度时刻，不突发补发大量包。
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // 首轮立即下发用户选择的分辨率。
    let mut last_size = 0;
    // 心跳最多每秒发送一次。
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    // 最多保留八个粘贴请求，不让大文件期间的连按产生无界队列。
    let mut pastes = std::collections::VecDeque::<(u64, Instant)>::new();
    // 只由此任务写入，保持Noise顺序。
    loop {
        // 完整收帧确认优先发送。
        tokio::select! {
            // 文件最多两块未确认，反向键鼠仍由4ms分支独立调度。
            message = clipboard.next() => tokio::time::timeout(Duration::from_secs(10), writer.send(&Desktop::Clipboard(message?))).await??,
            // 控制小消息不必等待下一个画面。
            Some(message) = outgoing.recv() => tokio::time::timeout(Duration::from_secs(10), writer.send(&message)).await??,
            // 输入独立按照小间隔采集待发送批次。
            _ = tick.tick() => {
                // 只在尺寸有变化时发出控制消息。
                let size = resolution.load(Ordering::Relaxed);
                // 完整宽高由单次原子读取获得。
                if size != last_size { let (width, height) = unpack_resolution(size); writer.send(&Desktop::SetResolution { width, height }).await?; last_size = size; }
                // 短临界区取出输入后立即解锁。
                let batch = { let mut input = inputs.lock().map_err(|_| anyhow::anyhow!("输入队列异常"))?; std::mem::take(&mut *input) };
                // 粘贴动作等待剪贴板就绪，其他鼠标和键盘输入继续正常发送。
                let mut batch: Vec<_> = batch.into_iter().filter(|event| {
                    // 仅粘贴需要等待内容同步，复制和剪切立即交给远端应用。
                    if matches!(event, Input::ClipboardShortcut(simple_remote_core::protocol::ClipboardAction::Paste)) {
                        // 队列已有上限，连续重复粘贴不会积压。
                        if pastes.len() < 8 { pastes.push_back((clipboard.request_paste(), Instant::now())); }
                        // 不把尚未就绪的粘贴直接发送。
                        false
                    } else { true }
                }).collect();
                // 完成确认到达后再发送一次原生粘贴动作。
                while let Some((request, started)) = pastes.front().copied() {
                    // 大文件有明确十五分钟上限，不永远保存旧按键动作。
                    let status = if started.elapsed() > Duration::from_secs(900) { Some(false) } else { clipboard.paste_status(request) };
                    // 尚未就绪时不阻塞其他输入。
                    let Some(ready) = status else { break; };
                    // 完成或失败都释放当前请求。
                    pastes.pop_front();
                    // 失败时不粘贴旧内容。
                    if ready { batch.push(Input::ClipboardShortcut(simple_remote_core::protocol::ClipboardAction::Paste)); }
                }
                // 没有输入时不发送空批次。
                if !batch.is_empty() {
                    // 记录完整加密写入成功的数量，不把尚未发送的数据误报成功。
                    let count = batch.len();
                    writer.send(&Desktop::Inputs(batch)).await?;
                    super::input_diagnostics::CONTROLLER.sent(count);
                }
                // 心跳不绑定任何图像应答。
                if last_ping.elapsed() >= Duration::from_secs(1) {
                    // 时间戳只属于本次连接。
                    writer.send(&Desktop::StreamPing { stamp: started.elapsed().as_micros().min(u128::from(u64::MAX)) as u64 }).await?;
                    // 下一次心跳至少间隔一秒。
                    last_ping = Instant::now();
                }
            }
        }
    }
}
