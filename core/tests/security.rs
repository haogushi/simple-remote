//! 用双工字节流验证密码拒绝、消息分片边界与 P2P 关闭约束。
use anyhow::Result;
// 引入协议安全验证所需的明确依赖。
use simple_remote_core::{
    // 声明或赋值协议安全验证所需的明确状态。
    config::{ClientConfig, Network, ServerAddress},
    // 声明或赋值协议安全验证所需的明确状态。
    protocol::Desktop,
    // 声明或赋值协议安全验证所需的明确状态。
    secure::Secure,
    // 声明或赋值协议安全验证所需的明确状态。
    session::negotiate,
    // 结束当前协议安全验证分支或调用。
};
// 引入协议安全验证所需的明确依赖。
use std::time::Duration;

// 声明当前项的目标平台、派生能力或静态约束。
#[tokio::test]
// 实现 wrong_secret_is_rejected，封装协议安全验证的当前操作。
async fn wrong_secret_is_rejected() -> Result<()> {
    // 声明或赋值协议安全验证所需的明确状态。
    let (left, right) = tokio::io::duplex(1024);
    // 执行当前协议安全验证步骤并保持调用顺序。
    let host =
        // 为独立工作创建受生命周期约束的任务。
        tokio::spawn(async move { Secure::handshake(Box::new(right), "correct", false).await });
    // 声明或赋值协议安全验证所需的明确状态。
    let controller = Secure::handshake(Box::new(left), "wrong", true).await;
    // 验证实际行为符合当前用例预期。
    assert!(controller.is_err());
    // 验证实际行为符合当前用例预期。
    assert!(host.await?.is_err());
    // 向调用者返回当前协议安全验证处理结果。
    Ok(())
    // 结束当前协议安全验证分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[tokio::test]
// 实现 either_peer_disabling_p2p_forces_relay_and_large_payload_survives，封装协议安全验证的当前操作。
async fn either_peer_disabling_p2p_forces_relay_and_large_payload_survives() -> Result<()> {
    // 声明或赋值协议安全验证所需的明确状态。
    let (left, right) = tokio::io::duplex(256 * 1024);
    // 执行当前协议安全验证步骤并保持调用顺序。
    let config = ClientConfig {
        // 声明或赋值协议安全验证所需的明确状态。
        server: ServerAddress {
            // 声明或赋值协议安全验证所需的明确状态。
            address: "127.0.0.1:1".into(),
            // 服务接入密钥必须与节点配置一致。
            auth_key: "unused".into(),
            // 结束当前协议安全验证分支或调用。
        },
        // 声明或赋值协议安全验证所需的明确状态。
        network: Network { p2p: false },
        // 结束当前协议安全验证分支或调用。
    };
    // 执行当前协议安全验证步骤并保持调用顺序。
    let mut controller_config = config.clone();
    // 执行当前协议安全验证步骤并保持调用顺序。
    controller_config.network.p2p = true;
    // 为独立工作创建受生命周期约束的任务。
    let host = tokio::spawn(async move {
        // 通过认证通道交换当前阶段的有类型消息。
        let channel = Secure::handshake(Box::new(right), "correct", false).await?;
        // 通过认证通道交换当前阶段的有类型消息。
        let (mut channel, direct) = negotiate(channel, &config, "correct", false).await?;
        // 验证实际行为符合当前用例预期。
        assert!(!direct);
        // 通过认证通道交换当前阶段的有类型消息。
        channel
            // 按协议顺序发送消息，失败向上传递。
            .send(&Desktop::Frame {
                // 校验或使用画面宽度边界。
                width: 1,
                // 校验或使用画面高度边界。
                height: 1,
                // 传输或校验有界 JPEG 图像载荷。
                jpeg: vec![42; 1_000_000],
                // 结束当前协议安全验证分支或调用。
            })
            // 继续完成当前协议安全验证调用并保留错误传播。
            .await?;
        // 声明或赋值协议安全验证所需的明确状态。
        Ok::<(), anyhow::Error>(())
        // 结束当前协议安全验证分支或调用。
    });
    // 通过认证通道交换当前阶段的有类型消息。
    let channel = Secure::handshake(Box::new(left), "correct", true).await?;
    // 通过认证通道交换当前阶段的有类型消息。
    let (mut channel, direct) = negotiate(channel, &controller_config, "correct", true).await?;
    // 验证实际行为符合当前用例预期。
    assert!(!direct);
    // 传输或校验有界 JPEG 图像载荷。
    let Desktop::Frame { jpeg, .. } = channel.receive().await? else {
        // 终止当前失败路径并向调用者返回原因。
        anyhow::bail!("消息类型错误");
        // 结束当前协议安全验证分支或调用。
    };
    // 传输或校验有界 JPEG 图像载荷。
    assert_eq!(jpeg, vec![42; 1_000_000]);
    // 执行当前协议安全验证步骤并保持调用顺序。
    host.await??;
    // 向调用者返回当前协议安全验证处理结果。
    Ok(())
    // 结束当前协议安全验证分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[tokio::test]
// 实现 unreachable_direct_candidate_falls_back_to_existing_relay，封装协议安全验证的当前操作。
async fn unreachable_direct_candidate_falls_back_to_existing_relay() -> Result<()> {
    // 声明或赋值协议安全验证所需的明确状态。
    let (left, right) = tokio::io::duplex(256 * 1024);
    // 执行当前协议安全验证步骤并保持调用顺序。
    let config = ClientConfig {
        // 声明或赋值协议安全验证所需的明确状态。
        server: ServerAddress {
            // 声明或赋值协议安全验证所需的明确状态。
            address: "127.0.0.1:1".into(),
            // 服务接入密钥必须与节点配置一致。
            auth_key: "unused".into(),
            // 结束当前协议安全验证分支或调用。
        },
        // 声明或赋值协议安全验证所需的明确状态。
        network: Network { p2p: true },
        // 结束当前协议安全验证分支或调用。
    };
    // 为独立工作创建受生命周期约束的任务。
    let host = tokio::spawn(async move {
        // 通过认证通道交换当前阶段的有类型消息。
        let mut channel = Secure::handshake(Box::new(right), "correct", false).await?;
        // 验证实际行为符合当前用例预期。
        assert!(matches!(
            // 通过认证通道交换当前阶段的有类型消息。
            channel.receive::<Desktop>().await?,
            // 声明或赋值协议安全验证所需的明确状态。
            Desktop::Hello { p2p: true } // 执行当前协议安全验证步骤并保持调用顺序。
                                         // 执行当前协议安全验证步骤并保持调用顺序。
        ));
        // 通过认证通道交换当前阶段的有类型消息。
        channel.send(&Desktop::Hello { p2p: true }).await?;
        // 验证实际行为符合当前用例预期。
        assert!(matches!(
            // 通过认证通道交换当前阶段的有类型消息。
            channel.receive::<Desktop>().await?,
            // 声明或赋值协议安全验证所需的明确状态。
            Desktop::Offer(_) // 执行当前协议安全验证步骤并保持调用顺序。
                              // 执行当前协议安全验证步骤并保持调用顺序。
        ));
        // 声明或赋值协议安全验证所需的明确状态。
        let mut endpoint = simple_remote_core::p2p::DirectEndpoint::prepare("127.0.0.1:1").await?;
        // 声明或赋值协议安全验证所需的明确状态。
        endpoint.offer.addresses = vec!["127.0.0.1:1".parse()?];
        // 通过认证通道交换当前阶段的有类型消息。
        channel
            // 按协议顺序发送消息，失败向上传递。
            .send(&Desktop::Offer(Some(endpoint.offer.clone())))
            // 继续完成当前协议安全验证调用并保留错误传播。
            .await?;
        // 验证实际行为符合当前用例预期。
        assert!(matches!(
            // 通过认证通道交换当前阶段的有类型消息。
            channel.receive::<Desktop>().await?,
            // 声明或赋值协议安全验证所需的明确状态。
            Desktop::Direct(false) // 执行当前协议安全验证步骤并保持调用顺序。
                                   // 执行当前协议安全验证步骤并保持调用顺序。
        ));
        // 通过认证通道交换当前阶段的有类型消息。
        channel.send(&Desktop::Direct(false)).await?;
        // 通过认证通道交换当前阶段的有类型消息。
        channel.send(&Desktop::Close).await?;
        // 声明或赋值协议安全验证所需的明确状态。
        Ok::<(), anyhow::Error>(())
        // 结束当前协议安全验证分支或调用。
    });
    // 通过认证通道交换当前阶段的有类型消息。
    let channel = Secure::handshake(Box::new(left), "correct", true).await?;
    // 限制等待时间并及时释放连接资源。
    let (mut channel, direct) = tokio::time::timeout(
        // 声明或赋值协议安全验证所需的明确状态。
        Duration::from_secs(12),
        // 通过认证通道交换当前阶段的有类型消息。
        negotiate(channel, &config, "correct", true),
        // 结束当前协议安全验证分支或调用。
    )
    // 继续完成当前协议安全验证调用并保留错误传播。
    .await??;
    // 验证实际行为符合当前用例预期。
    assert!(!direct);
    // 验证实际行为符合当前用例预期。
    assert!(matches!(
        // 通过认证通道交换当前阶段的有类型消息。
        channel.receive::<Desktop>().await?,
        // 声明或赋值协议安全验证所需的明确状态。
        Desktop::Close // 执行当前协议安全验证步骤并保持调用顺序。
                       // 执行当前协议安全验证步骤并保持调用顺序。
    ));
    // 执行当前协议安全验证步骤并保持调用顺序。
    host.await??;
    // 向调用者返回当前协议安全验证处理结果。
    Ok(())
    // 结束当前协议安全验证分支或调用。
}
