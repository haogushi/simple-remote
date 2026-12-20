//! 验证反向输入不被大画面背压阻塞，以及加密认证和有限帧窗口。
use anyhow::Result;
// 测试复用生产加密与有类型消息。
use simple_remote_core::{
    protocol::{Desktop, Input},
    secure::Secure,
    stream::FrameWindow,
};
// 只使用本地内存流，不采集屏幕或执行输入。
use std::time::Duration;

// 模拟控制端尚未读取一张大图时，鼠标仍应立即到达被控端。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
// 此用例直接覆盖旧串行帧往返导致的输入阻塞。
async fn input_crosses_while_video_direction_is_fully_blocked() -> Result<()> {
    // 小缓冲保证大图一定遭遇真实背压。
    let (left, right) = tokio::io::duplex(1024);
    // 两端仍须先通过设备秘密认证。
    let (controller, host) = tokio::join!(
        Secure::handshake(Box::new(left), "test-device-secret", true),
        Secure::handshake(Box::new(right), "test-device-secret", false)
    );
    // 同一认证会话分别拆分双向状态。
    let (mut controller_send, mut controller_receive) = controller?.split();
    // 大图写端与输入读端在同一被控端并行运行。
    let (mut host_send, mut host_receive) = host?.split();
    // 大图远超当前内存流容量，接收前无法写完。
    let video = tokio::spawn(async move {
        host_send
            .send(&Desktop::VideoFrame {
                sequence: 1,
                width: 1920,
                height: 1080,
                encode_ms: 1,
                jpeg: vec![93; 4 * 1024 * 1024],
            })
            .await
    });
    // 让写端开始进入背压等待。
    tokio::task::yield_now().await;
    // 不读取视频，直接提交真实的反向输入消息。
    controller_send
        .send(&Desktop::Inputs(vec![Input::Move { x: 0.25, y: 0.75 }]))
        .await?;
    // 输入不能等待4MiB视频被下载或解码。
    let input = tokio::time::timeout(
        Duration::from_millis(250),
        host_receive.receive::<Desktop>(),
    )
    .await??;
    // 确认收到的确实是控制消息。
    assert!(
        matches!(input, Desktop::Inputs(events) if matches!(events.as_slice(), [Input::Move { x, y }] if *x == 0.25 && *y == 0.75))
    );
    // 视频此时仍受背压，证明不是先写完大图才处理输入。
    assert!(!video.is_finished());
    // 然后释放接收背压，验证画面没有被反向输入破坏。
    let message: Desktop = controller_receive.receive().await?;
    // 所有图像分片必须完整认证和重组。
    assert!(
        matches!(message, Desktop::VideoFrame { sequence: 1, jpeg, .. } if jpeg == vec![93; 4 * 1024 * 1024])
    );
    // 写任务完整结束，无遗留工作。
    video.await??;
    // 不使用网络性能假设伪造延迟结论。
    Ok(())
}
// 乱序或重复确认都不能突破两帧额度。
#[tokio::test]
// 模拟慢对端不返还确认时的真实发送背压。
async fn frame_window_is_bounded_and_rejects_duplicate_or_unknown_ack() -> Result<()> {
    // 每条会话从两个许可开始。
    let window = FrameWindow::default();
    // 序号可以跳过被替换的捕获帧。
    window.reserve(1).await?;
    // 第二帧可在第一次确认前发送。
    window.reserve(4).await?;
    // 超过窗口上限必须等待。
    assert!(
        tokio::time::timeout(Duration::from_millis(20), window.reserve(7))
            .await
            .is_err()
    );
    // 未知确认不能释放任何许可。
    assert!(window.confirm(3).is_err());
    // 有序网络也不接受乱序业务确认。
    assert!(window.confirm(4).is_err());
    // 正确确认释放一帧额度。
    window.confirm(1)?;
    // 下一张最新帧现在可以发送。
    window.reserve(7).await?;
    // 重复确认旧序号必须拒绝。
    assert!(window.confirm(1).is_err());
    // 队列仍按实际发送顺序归还。
    window.confirm(4)?;
    window.confirm(7)?;
    // 两个额度没有被重复放大。
    Ok(())
}
