//! 通过端到端中继协商 QUIC，任一路径失败回退到同一中继。
use crate::{config::ClientConfig, p2p::DirectEndpoint, protocol::Desktop, secure::Secure};
// 引入直连协商与中继回退所需的明确依赖。
use anyhow::{Result, bail, ensure};
// 引入直连协商与中继回退所需的明确依赖。
use std::{sync::Arc, time::Duration};
// 实现 negotiate，封装直连协商与中继回退的当前操作。
pub async fn negotiate(
    // 通过认证通道交换当前阶段的有类型消息。
    channel: Secure,
    // 声明或赋值直连协商与中继回退所需的明确状态。
    config: &ClientConfig,
    // 密码只在当前认证或系统凭据边界内使用。
    password: &str,
    // 声明或赋值直连协商与中继回退所需的明确状态。
    initiator: bool,
    // 执行当前直连协商与中继回退步骤并保持调用顺序。
) -> Result<(Secure, bool)> {
    // 限制等待时间并及时释放连接资源。
    tokio::time::timeout(
        // 声明或赋值直连协商与中继回退所需的明确状态。
        Duration::from_secs(20),
        // 密码只在当前认证或系统凭据边界内使用。
        negotiate_inner(channel, config, password, initiator),
        // 结束当前直连协商与中继回退分支或调用。
    )
    // 继续完成当前直连协商与中继回退调用并保留错误传播。
    .await
    // 声明或赋值直连协商与中继回退所需的明确状态。
    .map_err(|_| anyhow::anyhow!("会话协商超时"))?
    // 结束当前直连协商与中继回退分支或调用。
}
// 实现 negotiate_inner，封装直连协商与中继回退的当前操作。
async fn negotiate_inner(
    // 通过认证通道交换当前阶段的有类型消息。
    mut channel: Secure,
    // 声明或赋值直连协商与中继回退所需的明确状态。
    config: &ClientConfig,
    // 密码只在当前认证或系统凭据边界内使用。
    password: &str,
    // 声明或赋值直连协商与中继回退所需的明确状态。
    initiator: bool,
    // 执行当前直连协商与中继回退步骤并保持调用顺序。
) -> Result<(Secure, bool)> {
    // 通过认证通道交换当前阶段的有类型消息。
    channel
        // 按协议顺序发送消息，失败向上传递。
        .send(&Desktop::Hello {
            // 声明或赋值直连协商与中继回退所需的明确状态。
            p2p: config.network.p2p,
            // 结束当前直连协商与中继回退分支或调用。
        })
        // 继续完成当前直连协商与中继回退调用并保留错误传播。
        .await?;
    // 通过认证通道交换当前阶段的有类型消息。
    let Desktop::Hello { p2p } = channel.receive::<Desktop>().await? else {
        // 终止当前失败路径并向调用者返回原因。
        bail!("会话握手响应错误");
        // 结束当前直连协商与中继回退分支或调用。
    };
    // 按当前状态选择直连协商与中继回退处理路径。
    if !p2p || !config.network.p2p {
        // 向调用者返回当前直连协商与中继回退处理结果。
        return Ok((channel, false));
        // 结束当前直连协商与中继回退分支或调用。
    }
    // 声明或赋值直连协商与中继回退所需的明确状态。
    let endpoint = DirectEndpoint::prepare(&config.server.address).await.ok();
    // 通过认证通道交换当前阶段的有类型消息。
    channel
        // 按协议顺序发送消息，失败向上传递。
        .send(&Desktop::Offer(
            // 执行当前直连协商与中继回退步骤并保持调用顺序。
            endpoint.as_ref().map(|endpoint| endpoint.offer.clone()),
            // 执行当前直连协商与中继回退步骤并保持调用顺序。
        ))
        // 继续完成当前直连协商与中继回退调用并保留错误传播。
        .await?;
    // 通过认证通道交换当前阶段的有类型消息。
    let Desktop::Offer(remote) = channel.receive::<Desktop>().await? else {
        // 终止当前失败路径并向调用者返回原因。
        bail!("直连协商响应错误");
        // 结束当前直连协商与中继回退分支或调用。
    };
    // 执行当前直连协商与中继回退步骤并保持调用顺序。
    let (Some(endpoint), Some(remote)) = (endpoint, remote) else {
        // 向调用者返回当前直连协商与中继回退处理结果。
        return Ok((channel, false));
        // 结束当前直连协商与中继回退分支或调用。
    };
    // 按当前状态选择直连协商与中继回退处理路径。
    if initiator {
        // 限制等待时间并及时释放连接资源。
        let result = tokio::time::timeout(Duration::from_secs(5), async {
            // 维护当前连接的有序字节流边界。
            let stream = endpoint.dial(&remote).await?;
            // 密码只在当前认证或系统凭据边界内使用。
            let mut direct = Secure::handshake(stream, password, true).await?;
            // 按协议顺序发送消息，失败向上传递。
            direct.send(&Desktop::Hello { p2p: true }).await?;
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 读取完整消息后再进入后续处理。
                matches!(direct.receive::<Desktop>().await?, Desktop::Hello { .. }),
                // 执行当前直连协商与中继回退步骤并保持调用顺序。
                "直连验证失败" // 结束当前直连协商与中继回退分支或调用。
                               // 结束当前直连协商与中继回退分支或调用。
            );
            // 声明或赋值直连协商与中继回退所需的明确状态。
            Ok::<Secure, anyhow::Error>(direct)
            // 结束当前直连协商与中继回退分支或调用。
        })
        // 继续完成当前直连协商与中继回退调用并保留错误传播。
        .await;
        // 按当前状态选择直连协商与中继回退处理路径。
        if let Ok(Ok(direct)) = result {
            // 通过认证通道交换当前阶段的有类型消息。
            channel.send(&Desktop::Direct(true)).await?;
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 通过认证通道交换当前阶段的有类型消息。
                matches!(channel.receive::<Desktop>().await?, Desktop::Direct(true)),
                // 执行当前直连协商与中继回退步骤并保持调用顺序。
                "直连提交失败" // 结束当前直连协商与中继回退分支或调用。
                               // 结束当前直连协商与中继回退分支或调用。
            );
            // 向调用者返回当前直连协商与中继回退处理结果。
            return Ok((direct, true));
            // 结束当前直连协商与中继回退分支或调用。
        }
        // 通过认证通道交换当前阶段的有类型消息。
        channel.send(&Desktop::Direct(false)).await?;
        // 拒绝不满足当前阶段约束的数据。
        ensure!(
            // 通过认证通道交换当前阶段的有类型消息。
            matches!(channel.receive::<Desktop>().await?, Desktop::Direct(false)),
            // 执行当前直连协商与中继回退步骤并保持调用顺序。
            "中继回退确认失败" // 结束当前直连协商与中继回退分支或调用。
                               // 结束当前直连协商与中继回退分支或调用。
        );
    // 处理当前条件未满足时的替代路径。
    } else {
        // 双方同时向候选发送 QUIC 握手以创建 NAT 映射；主控连接负责最终数据。
        let endpoint = Arc::new(endpoint);
        // 执行当前直连协商与中继回退步骤并保持调用顺序。
        let punch_endpoint = endpoint.clone();
        // 为独立工作创建受生命周期约束的任务。
        let punch = tokio::spawn(async move {
            // 执行当前直连协商与中继回退步骤并保持调用顺序。
            let _ = punch_endpoint.dial(&remote).await;
            // 结束当前直连协商与中继回退分支或调用。
        });
        // 限制等待时间并及时释放连接资源。
        let result = tokio::time::timeout(Duration::from_secs(6), async {
            // 维护当前连接的有序字节流边界。
            let stream = endpoint.accept().await?;
            // 密码只在当前认证或系统凭据边界内使用。
            let mut direct = Secure::handshake(stream, password, false).await?;
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 读取完整消息后再进入后续处理。
                matches!(direct.receive::<Desktop>().await?, Desktop::Hello { .. }),
                // 执行当前直连协商与中继回退步骤并保持调用顺序。
                "直连验证失败" // 结束当前直连协商与中继回退分支或调用。
                               // 结束当前直连协商与中继回退分支或调用。
            );
            // 按协议顺序发送消息，失败向上传递。
            direct.send(&Desktop::Hello { p2p: true }).await?;
            // 声明或赋值直连协商与中继回退所需的明确状态。
            Ok::<Secure, anyhow::Error>(direct)
            // 结束当前直连协商与中继回退分支或调用。
        })
        // 继续完成当前直连协商与中继回退调用并保留错误传播。
        .await;
        // 执行当前直连协商与中继回退步骤并保持调用顺序。
        punch.abort();
        // 声明或赋值直连协商与中继回退所需的明确状态。
        let commit: Desktop =
            // 限制等待时间并及时释放连接资源。
            tokio::time::timeout(Duration::from_secs(8), channel.receive()).await??;
        // 按当前状态选择直连协商与中继回退处理路径。
        if let (Desktop::Direct(true), Ok(Ok(direct))) = (&commit, result) {
            // 通过认证通道交换当前阶段的有类型消息。
            channel.send(&Desktop::Direct(true)).await?;
            // 向调用者返回当前直连协商与中继回退处理结果。
            return Ok((direct, true));
            // 结束当前直连协商与中继回退分支或调用。
        }
        // 拒绝不满足当前阶段约束的数据。
        ensure!(matches!(commit, Desktop::Direct(false)), "直连状态不一致");
        // 通过认证通道交换当前阶段的有类型消息。
        channel.send(&Desktop::Direct(false)).await?;
        // 结束当前直连协商与中继回退分支或调用。
    }
    // 向调用者返回当前直连协商与中继回退处理结果。
    Ok((channel, false))
    // 结束当前直连协商与中继回退分支或调用。
}
