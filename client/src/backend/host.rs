//! 被控端将采集编码、视频发送、网络接收和输入执行拆为独立任务。
use super::{Arc, ClientConfig, Desktop, Duration, Result, Secure, relay};
// 类型化阶段供后台服务安全区分认证、桌面和网络失败。
use super::host_failure::Stage;
// 保留底层错误链，仅在服务 IPC 边界转换为脱敏摘要。
use anyhow::Context;
// 真实消息验证与有限帧窗口跨端共享。
use simple_remote_core::{
    secure::{SecureReceiver, SecureSender},
    stream::{FrameWindow, negotiate_stream, validate_dimensions},
};
// 网络等待与同步输入队列分别使用适当原语。
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc,
};
// 任一任务失败都会取消整条会话。
use tokio_util::sync::CancellationToken;
// 只保留一个最新压缩帧，避免后台积压。
use tokio::sync::{mpsc as async_mpsc, watch};
// 图像处理仍复用独立的平台适配。
use crate::platform::desktop::{Capture, Desktop as DesktopInput};
// 即使原生调用卡住，后续重连也不能无限增加采集与输入线程。
static NATIVE_SLOTS: std::sync::LazyLock<Arc<tokio::sync::Semaphore>> =
    std::sync::LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(2)));

// 所有桌面能力都在设备密码认证完成后创建。
pub(super) async fn run(
    config: &ClientConfig,
    id: String,
    ticket: String,
    password: String,
    events: super::Events,
) -> Result<()> {
    // 外层节点匹配连接仅建立中继。
    let stream = relay(config, id, ticket).await.context(Stage::Relay)?;
    // 设备密码建立独立端到端Noise会话。
    let channel = tokio::time::timeout(
        Duration::from_secs(10),
        Secure::handshake(stream, &password, false),
    )
    .await
    .context(Stage::Authentication)?
    .context(Stage::Authentication)?;
    // 直连和中继都继续使用设备认证保护。
    let (mut channel, _) =
        simple_remote_core::session::negotiate(channel, config, &password, false)
            .await
            .context(Stage::Transport)?;
    // 新流协议要求两端兼容，但不要求升级节点。
    tokio::time::timeout(Duration::from_secs(10), negotiate_stream(&mut channel))
        .await
        .context(Stage::StreamVersion)?
        .context(Stage::StreamVersion)?;
    // 两个许可均获取成功后才启动任何原生线程；卡住的旧线程继续占据其许可。
    let capture_permit = NATIVE_SLOTS
        .clone()
        .try_acquire_owned()
        .map_err(|_| anyhow::anyhow!("上一次桌面采集尚未退出，请稍后再试"))
        .context(Stage::NativeThreads)?;
    let input_permit = NATIVE_SLOTS
        .clone()
        .try_acquire_owned()
        .map_err(|_| anyhow::anyhow!("上一次桌面输入尚未退出，请稍后再试"))
        .context(Stage::NativeThreads)?;
    // 原生工作额度就绪且设备认证成功后才接管 RDP，重新锁屏确认前不采集或执行输入。
    crate::platform::prepare_host_desktop()
        .await
        .context(Stage::DesktopPreparation)?;
    // 入站与系统执行计数分开记录，设备认证前不启动诊断或访问桌面。
    let _input_trace = super::input_diagnostics::HOST.start();
    // 被控侧同样默认启用，不能在设备密码认证前读取剪贴板。
    let (_clipboard_guard, clipboard_in, clipboard_out) = super::clipboard::start(false, events);
    // 拆分后大画面写入不阻塞反向输入读取。
    let (writer, reader) = channel.split();
    // 只有两帧允许同时在网络中传输。
    let window = Arc::new(FrameWindow::default());
    // 首帧同样使用流畅档，避免控制设置抵达前先发送大画面。
    let resolution = Arc::new(AtomicU64::new(super::pack_resolution(1280, 720)));
    // 所有工作共享明确取消信号。
    let stop = CancellationToken::new();
    // 外层任务被取消也必须释放原生采集、输入和按住的按键。
    let _cancel_on_drop = stop.clone().drop_guard();
    // 最新压缩帧被后续采集替换，不排队缓存。
    let (frames_tx, frames_rx) = watch::channel::<Option<Arc<Desktop>>>(None);
    // 输入为小型有界批次，过载时明确断开而不是丢失释放按键。
    let (inputs_tx, inputs_rx) = mpsc::sync_channel(64);
    // Pong等短消息由视频写端按顺序发送。
    let (urgent_tx, urgent_rx) = async_mpsc::channel(16);
    // 采集编码完全不等待网络发送或控制端解码。
    let capture_stop = stop.clone();
    // 编码分辨率可独立更新。
    let capture_size = resolution.clone();
    // 原生采集对象在所属工作线程创建和销毁。
    let mut capture = tokio::task::spawn_blocking(move || -> Result<()> {
        // 许可只随实际线程退出释放，不随网络会话提前取消释放。
        let _permit = capture_permit;
        // 认证后才访问显示器内容。
        let mut capture = super::desktop_recovery::Recovery::new(
            std::time::Instant::now(),
            crate::platform::desktop_recovery_limit(),
        );
        // 每条会话复用一个编码器。
        let mut encoder = super::codec::Encoder::new()?;
        // 序号可跳过被替换帧，但必须单调增加。
        let mut sequence = 0u64;
        // 30fps是目标上限，不再额外固定等待80ms往返。
        while !capture_stop.is_cancelled() && !frames_tx.is_closed() {
            // 统计采集与编码的真实耗时。
            let started = std::time::Instant::now();
            // 获取原生图像后按用户选择缩小。
            let Some(frame) = capture.poll(started, Capture::open, Capture::frame)? else {
                // 仍保留网络心跳与独立输入通道，等待下一次有限重试。
                std::thread::sleep(Duration::from_millis(33));
                continue;
            };
            // 原子读取完整宽高对。
            let maximum = super::unpack_resolution(capture_size.load(Ordering::Relaxed));
            // SIMD编码独立于输入线程。
            let (width, height, jpeg) = encoder.encode(frame, maximum)?;
            // 每次捕获都有唯一序号。
            sequence = sequence.wrapping_add(1);
            // 耗时只作真实性能反馈，不参与跨机器时钟比较。
            let encode_ms = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
            // 只发布当前最新JPEG，慢网络不会累积历史帧。
            frames_tx.send_replace(Some(Arc::new(Desktop::VideoFrame {
                sequence,
                width,
                height,
                encode_ms,
                jpeg,
            })));
            // 空闲时间才睡眠，编码耗时不会再叠加80ms节流。
            std::thread::sleep(Duration::from_millis(33).saturating_sub(started.elapsed()));
        }
        // 取消后释放原生采集资源。
        Ok(())
    });
    // 输入设备在另一个专属线程创建。
    let input_stop = stop.clone();
    // 网络视频堵塞不会停止本线程执行键鼠。
    let mut input = tokio::task::spawn_blocking(move || -> Result<()> {
        // 原生输入卡住时，重连不能绕过并发上限。
        let _permit = input_permit;
        // 创建输入对象后Drop仍会释放所有按住的键。
        let mut desktop = super::desktop_recovery::Recovery::new(
            std::time::Instant::now(),
            crate::platform::desktop_recovery_limit(),
        );
        // 通过短超时接收保证取消及时响应。
        while !input_stop.is_cancelled() {
            // 小批次输入不等待画面循环。
            let events = match inputs_rx.recv_timeout(Duration::from_millis(20)) {
                // 批次顺序保持鼠标位置与按键语义。
                Ok(events) => events,
                // 无输入时只检查取消，不做忙等待。
                Err(mpsc::RecvTimeoutError::Timeout) => Vec::new(),
                // 网络会话结束后立即退出。
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            // 没有新输入时也及时处理桌面切换和释放旧按键。
            let result = desktop.execute(
                std::time::Instant::now(),
                DesktopInput::open,
                DesktopInput::refresh,
                |desktop| {
                    for event in events {
                        desktop.input(event)?;
                        // 系统方法成功后才计数，不能把已收到当成已执行。
                        super::input_diagnostics::HOST.applied();
                    }
                    Ok(())
                },
            );
            match result {
                Ok(value) => super::input_diagnostics::HOST.ready(value.is_some()),
                Err(error) => {
                    super::input_diagnostics::HOST.ready(false);
                    super::input_diagnostics::HOST.failed();
                    return Err(error);
                }
            }
        }
        // 释放按键和输入句柄。
        Ok(())
    });
    // 任意方向或原生工作失败都结束当前会话。
    let result = tokio::select! {
        // 独立接收和执行输入，同时处理帧确认与分辨率。
        result = receive_control(reader, window.clone(), resolution, inputs_tx, urgent_tx, clipboard_in) => {
            // 输入线程退出也可能先表现为队列关闭，同样保留真实原生失败。
            if result.as_ref().is_err_and(|error| matches!(error.downcast_ref::<NativeClosed>(), Some(NativeClosed::Input))) {
                native_result(&mut input, Stage::Input).await
            } else {
                result.context(Stage::ControlReceive)
            }
        },
        // 视频只受有界窗口和网络带宽控制。
        result = send_frames(writer, frames_rx, window, urgent_rx, clipboard_out) => {
            // 画面槽关闭由采集线程退出造成，应取回真实采集错误而非 watch 通道已关闭。
            if result.as_ref().is_err_and(|error| matches!(error.downcast_ref::<NativeClosed>(), Some(NativeClosed::Capture))) {
                native_result(&mut capture, Stage::Capture).await
            } else {
                result.context(Stage::StreamSend)
            }
        },
        // 采集异常不能留下空转网络连接。
        result = &mut capture => result.context(Stage::Capture)?.context(Stage::Capture),
        // 权限或系统输入异常同步终止会话。
        result = &mut input => result.context(Stage::Input)?.context(Stage::Input),
    };
    // 结束独立线程，避免断线后继续采集。
    stop.cancel();
    // 不重复轮询已经完成的JoinHandle。
    if !capture.is_finished() {
        let _ = tokio::time::timeout(Duration::from_secs(2), &mut capture).await;
    }
    // 输入线程会在20ms接收超时内检查取消。
    if !input.is_finished() {
        let _ = tokio::time::timeout(Duration::from_secs(2), &mut input).await;
    }
    // 真实错误交给被控状态提示。
    result
}
// 画面生产者退出标记不作为最终故障提示，真实错误由其 JoinHandle 提供。
#[derive(Debug)]
enum NativeClosed {
    Capture,
    Input,
}
impl std::fmt::Display for NativeClosed {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::Capture => "采集线程已经关闭画面通道",
            Self::Input => "输入线程已经关闭输入队列",
        })
    }
}
impl std::error::Error for NativeClosed {}
// 通道已关闭意味着原生采集已返回；仍限制任务完成等待，避免运行时异常无限挂起。
async fn native_result(task: &mut tokio::task::JoinHandle<Result<()>>, stage: Stage) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .context(stage)?
        .context(stage)?
        .context(stage)
}
// 接收方向不等待画面编码或写入。
async fn receive_control(
    mut reader: SecureReceiver,
    window: Arc<FrameWindow>,
    resolution: Arc<AtomicU64>,
    input: mpsc::SyncSender<Vec<simple_remote_core::protocol::Input>>,
    urgent: async_mpsc::Sender<Desktop>,
    clipboard: super::clipboard::Incoming,
) -> Result<()> {
    // 会话保持真实的业务心跳，不无限等待失效对端。
    loop {
        // 超时只会终止整个方向，不重用半帧读取。
        let message =
            tokio::time::timeout(Duration::from_secs(15), reader.receive::<Desktop>()).await??;
        // 所有消息已经通过端到端AEAD验证。
        match message {
            // 小块入站不访问磁盘、不等待系统剪贴板，继续接收键鼠。
            Desktop::Clipboard(message) => clipboard.receive(message)?,
            // 图像接收确认只释放相应额度。
            Desktop::FrameAck { sequence } => window.confirm(sequence)?,
            // 输入直接投递，不等下一帧图像。
            Desktop::Inputs(events) => {
                // 限制单批事件数并保持队列有界。
                anyhow::ensure!(events.len() <= 256, "输入事件超过限制");
                // 明确区分反向输入根本没到达与已经到达但系统执行失败。
                super::input_diagnostics::HOST.received(events.len());
                // 过载不能静默丢弃释放按键。
                match input.try_send(events) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        return Err(NativeClosed::Input.into());
                    }
                    Err(mpsc::TrySendError::Full(_)) => anyhow::bail!("输入处理队列已满"),
                }
            }
            // 每个分辨率选择都执行资源边界检查。
            Desktop::SetResolution { width, height } => {
                // 对端不能要求无界图像分配。
                validate_dimensions(width, height)?;
                // 后续采集帧自动采用新尺寸。
                resolution.store(super::pack_resolution(width, height), Ordering::Relaxed);
            }
            // 心跳回送也交由唯一写端保持顺序。
            Desktop::StreamPing { stamp } => urgent.send(Desktop::StreamPong { stamp }).await?,
            // 手动断开立即释放按住的输入与采集任务。
            Desktop::Close => return Ok(()),
            // 不接受任何绕过当前流状态的消息。
            _ => anyhow::bail!("低延迟流收到非预期控制消息"),
        }
    }
}
// 单一写端避免多任务写入导致Noise发送顺序混乱。
async fn send_frames(
    mut writer: SecureSender,
    mut frames: watch::Receiver<Option<Arc<Desktop>>>,
    window: Arc<FrameWindow>,
    mut urgent: async_mpsc::Receiver<Desktop>,
    mut clipboard: super::clipboard::Outgoing,
) -> Result<()> {
    // 等待画面额度时仍处理剪贴板确认和心跳，避免双向发送相互等待。
    let mut pending_frame = false;
    // 不缓存已被新的采集结果替换的旧画面。
    loop {
        // 短回复优先于新的画面发送。
        tokio::select! {
            // 保持业务往返测量可用。
            Some(message) = urgent.recv() => tokio::time::timeout(Duration::from_secs(15), writer.send(&message)).await??,
            // 剪贴板确认不受画面两帧窗口限制。
            message = clipboard.next() => tokio::time::timeout(Duration::from_secs(15), writer.send(&Desktop::Clipboard(message?))).await??,
            // 只有新画面到达才发送。
            changed = frames.changed(), if !pending_frame => {
                // 采集方关闭时结束视频方向。
                changed.map_err(|_| NativeClosed::Capture)?;
                // 下一轮把等待额度与其他小消息并行处理。
                pending_frame = true;
            }
            // 获取额度前不读取旧帧，期间产生的新帧会覆盖旧画面。
            available = window.ready(), if pending_frame => {
                // 额度失败明确结束会话，不突破两帧上限。
                available?;
                // 单次额度只允许消费一次最新槽。
                pending_frame = false;
                // 获取额度后才取最新捕获结果，网络等待期间的旧画面会被跳过。
                let initial = frames.borrow_and_update().clone();
                // 通道初始空值不进入网络。
                if let Some(frame) = initial {
                    // 以实际发送序号登记在途帧。
                    if let Desktop::VideoFrame { sequence, .. } = frame.as_ref() {
                        // 网络最多两帧在途，输入方向仍独立运行。
                        window.track(*sequence)?;
                    }
                    // 库内状态锁不跨这段网络等待。
                    tokio::time::timeout(Duration::from_secs(15), writer.send(frame.as_ref())).await??;
                }
            }
        }
    }
}
// 合成生产者验证关闭通知不会掩盖原生失败，不创建采集器或网络连接。
#[cfg(test)]
mod tests {
    use super::*;
    // 先关闭画面槽、再返回错误，复现发送任务早于 JoinHandle 完成的竞争。
    #[tokio::test]
    async fn closed_frame_slot_preserves_capture_failure() -> Result<()> {
        let (sender, mut receiver) = watch::channel::<Option<u8>>(None);
        let mut capture = tokio::spawn(async move {
            drop(sender);
            tokio::task::yield_now().await;
            anyhow::bail!("合成显示输出丢失");
        });
        assert!(receiver.changed().await.is_err());
        let error = native_result(&mut capture, Stage::Capture)
            .await
            .err()
            .ok_or_else(|| anyhow::anyhow!("应保留采集错误"))?;
        assert_eq!(error.downcast_ref::<Stage>(), Some(&Stage::Capture));
        assert!(format!("{error:#}").contains("合成显示输出丢失"));
        Ok(())
    }
}
