//! QUIC 直连候选通过已认证中继交换；证书精确固定，不跳过 TLS 验证。
use crate::{protocol::DirectOffer, secure::BoxStream};
// 引入QUIC 候选连接所需的明确依赖。
use anyhow::{Context, Result, ensure};
// 引入QUIC 候选连接所需的明确依赖。
use std::{
    // 声明或赋值QUIC 候选连接所需的明确状态。
    net::{SocketAddr, UdpSocket},
    // 声明或赋值QUIC 候选连接所需的明确状态。
    pin::Pin,
    // 声明或赋值QUIC 候选连接所需的明确状态。
    sync::Arc,
    // 声明或赋值QUIC 候选连接所需的明确状态。
    task::{Context as TaskContext, Poll},
    // 声明或赋值QUIC 候选连接所需的明确状态。
    time::Duration,
    // 结束当前QUIC 候选连接分支或调用。
};
// 引入QUIC 候选连接所需的明确依赖。
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

// 定义QUIC 候选连接的数据结构与状态边界。
pub struct DirectEndpoint {
    // 声明或赋值QUIC 候选连接所需的明确状态。
    endpoint: quinn::Endpoint,
    // 声明或赋值QUIC 候选连接所需的明确状态。
    pub offer: DirectOffer,
    // 结束当前QUIC 候选连接分支或调用。
}
// 定义QUIC 候选连接的数据结构与状态边界。
struct QuicStream {
    // 读取完整消息后再进入后续处理。
    receive: quinn::RecvStream,
    // 按协议顺序发送消息，失败向上传递。
    send: quinn::SendStream,
    // 声明或赋值QUIC 候选连接所需的明确状态。
    _connection: quinn::Connection,
    // 声明或赋值QUIC 候选连接所需的明确状态。
    _endpoint: quinn::Endpoint,
    // 结束当前QUIC 候选连接分支或调用。
}
// 集中实现QUIC 候选连接的生命周期和行为。
impl AsyncRead for QuicStream {
    // 实现 poll_read，封装QUIC 候选连接的当前操作。
    fn poll_read(
        // 声明或赋值QUIC 候选连接所需的明确状态。
        mut self: Pin<&mut Self>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
        cx: &mut TaskContext<'_>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
        buffer: &mut ReadBuf<'_>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
    ) -> Poll<std::io::Result<()>> {
        // 读取完整消息后再进入后续处理。
        Pin::new(&mut self.receive).poll_read(cx, buffer)
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 结束当前QUIC 候选连接分支或调用。
}
// 集中实现QUIC 候选连接的生命周期和行为。
impl AsyncWrite for QuicStream {
    // 实现 poll_write，封装QUIC 候选连接的当前操作。
    fn poll_write(
        // 声明或赋值QUIC 候选连接所需的明确状态。
        mut self: Pin<&mut Self>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
        cx: &mut TaskContext<'_>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
        data: &[u8],
        // 声明或赋值QUIC 候选连接所需的明确状态。
    ) -> Poll<std::io::Result<usize>> {
        // 按协议顺序发送消息，失败向上传递。
        AsyncWrite::poll_write(Pin::new(&mut self.send), cx, data)
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 实现 poll_flush，封装QUIC 候选连接的当前操作。
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        // 按协议顺序发送消息，失败向上传递。
        AsyncWrite::poll_flush(Pin::new(&mut self.send), cx)
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 实现 poll_shutdown，封装QUIC 候选连接的当前操作。
    fn poll_shutdown(
        // 声明或赋值QUIC 候选连接所需的明确状态。
        mut self: Pin<&mut Self>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
        cx: &mut TaskContext<'_>,
        // 声明或赋值QUIC 候选连接所需的明确状态。
    ) -> Poll<std::io::Result<()>> {
        // 按协议顺序发送消息，失败向上传递。
        AsyncWrite::poll_shutdown(Pin::new(&mut self.send), cx)
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 结束当前QUIC 候选连接分支或调用。
}
// 集中实现QUIC 候选连接的生命周期和行为。
impl DirectEndpoint {
    // 实现 prepare，封装QUIC 候选连接的当前操作。
    pub async fn prepare(server: &str) -> Result<Self> {
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let address = tokio::net::lookup_host(server)
            // 继续完成当前QUIC 候选连接调用并保留错误传播。
            .await?
            // 声明或赋值QUIC 候选连接所需的明确状态。
            .find(SocketAddr::is_ipv4)
            // 补充失败阶段或读取当前界面上下文。
            .context("暂未发现服务端 IPv4 地址")?;
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let socket = UdpSocket::bind("0.0.0.0:0")?;
        // 在短临界区内访问共享状态。
        socket.set_nonblocking(true)?;
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let discovery = tokio::net::UdpSocket::from_std(socket)?;
        // 限制可尝试的正常网络候选地址。
        let mut candidates = Vec::new();
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let mut request = [0u8; 64];
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        request[..8].copy_from_slice(b"SRDISC01");
        // 按协议顺序发送消息，失败向上传递。
        discovery.send_to(&request, address).await?;
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let mut response = [0; 128];
        // 限制等待时间并及时释放连接资源。
        if let Ok(Ok((count, source))) = tokio::time::timeout(
            // 声明或赋值QUIC 候选连接所需的明确状态。
            Duration::from_millis(700),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            discovery.recv_from(&mut response),
        // 结束当前QUIC 候选连接分支或调用。
        )
        // 继续完成当前QUIC 候选连接调用并保留错误传播。
        .await
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            && source == address
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            && response[..count].starts_with(b"SRADDR01")
            // 声明或赋值QUIC 候选连接所需的明确状态。
            && let Ok(value) = std::str::from_utf8(&response[8..count])?.parse::<SocketAddr>()
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        {
            // 限制可尝试的正常网络候选地址。
            candidates.push(value);
            // 结束当前QUIC 候选连接分支或调用。
        }
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let port = discovery.local_addr()?.port();
        // 按有界流程遍历或等待QUIC 候选连接事件。
        for interface in if_addrs::get_if_addrs()? {
            // 按当前状态选择QUIC 候选连接处理路径。
            if let std::net::IpAddr::V4(ip) = interface.ip()
                // 执行当前QUIC 候选连接步骤并保持调用顺序。
                && !ip.is_loopback()
                // 执行当前QUIC 候选连接步骤并保持调用顺序。
                && !ip.is_unspecified()
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            {
                // 限制可尝试的正常网络候选地址。
                candidates.push(SocketAddr::new(ip.into(), port));
                // 结束当前QUIC 候选连接分支或调用。
            }
            // 结束当前QUIC 候选连接分支或调用。
        }
        // 限制可尝试的正常网络候选地址。
        candidates.push(SocketAddr::from(([127, 0, 0, 1], port)));
        // 限制可尝试的正常网络候选地址。
        candidates.sort();
        // 限制可尝试的正常网络候选地址。
        candidates.dedup();
        // 限制可尝试的正常网络候选地址。
        candidates.truncate(16);
        // 直连证书通过已认证通道交换并固定验证。
        let certificate = rcgen::generate_simple_self_signed(vec!["simple-remote.local".into()])?;
        // 直连证书通过已认证通道交换并固定验证。
        let der = certificate.cert.der().clone();
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let key =
            // 直连证书通过已认证通道交换并固定验证。
            rustls::pki_types::PrivatePkcs8KeyDer::from(certificate.signing_key.serialize_der());
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let mut server_config =
            // 声明或赋值QUIC 候选连接所需的明确状态。
            quinn::ServerConfig::with_single_cert(vec![der.clone()], key.into())?;
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let mut transport = quinn::TransportConfig::default();
        // 声明或赋值QUIC 候选连接所需的明确状态。
        transport.keep_alive_interval(Some(Duration::from_secs(3)));
        // 限制等待时间并及时释放连接资源。
        transport.max_idle_timeout(Some(Duration::from_secs(15).try_into()?));
        // 声明或赋值QUIC 候选连接所需的明确状态。
        server_config.transport_config(Arc::new(transport));
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let endpoint = quinn::Endpoint::new(
            // 声明或赋值QUIC 候选连接所需的明确状态。
            quinn::EndpointConfig::default(),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            Some(server_config),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            discovery.into_std()?,
            // 声明或赋值QUIC 候选连接所需的明确状态。
            Arc::new(quinn::TokioRuntime),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
        )?;
        // 向调用者返回当前QUIC 候选连接处理结果。
        Ok(Self {
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            endpoint,
            // 声明或赋值QUIC 候选连接所需的明确状态。
            offer: DirectOffer {
                // 限制可尝试的正常网络候选地址。
                addresses: candidates,
                // 直连证书通过已认证通道交换并固定验证。
                certificate: der.to_vec(),
                // 结束当前QUIC 候选连接分支或调用。
            },
            // 结束当前QUIC 候选连接分支或调用。
        })
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 实现 dial，封装QUIC 候选连接的当前操作。
    pub async fn dial(&self, remote: &DirectOffer) -> Result<BoxStream> {
        // 拒绝不满足当前阶段约束的数据。
        ensure!(
            // 直连证书通过已认证通道交换并固定验证。
            remote.addresses.len() <= 16 && remote.certificate.len() <= 8192,
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            "P2P 候选无效" // 结束当前QUIC 候选连接分支或调用。
                           // 结束当前QUIC 候选连接分支或调用。
        );
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let mut roots = rustls::RootCertStore::empty();
        // 声明或赋值QUIC 候选连接所需的明确状态。
        roots.add(rustls::pki_types::CertificateDer::from(
            // 直连证书通过已认证通道交换并固定验证。
            remote.certificate.clone(),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
        ))?;
        // 直连证书通过已认证通道交换并固定验证。
        let client = quinn::ClientConfig::with_root_certificates(Arc::new(roots))?;
        // 声明或赋值QUIC 候选连接所需的明确状态。
        let mut attempts = tokio::task::JoinSet::new();
        // 按有界流程遍历或等待QUIC 候选连接事件。
        for address in &remote.addresses {
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            let endpoint = self.endpoint.clone();
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            let client = client.clone();
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
            let address = *address;
            // 为独立工作创建受生命周期约束的任务。
            attempts.spawn(async move {
                // 限制等待时间并及时释放连接资源。
                let connection = tokio::time::timeout(
                    // 声明或赋值QUIC 候选连接所需的明确状态。
                    Duration::from_secs(3),
                    // 执行当前QUIC 候选连接步骤并保持调用顺序。
                    endpoint.connect_with(client, address, "simple-remote.local")?,
                    // 结束当前QUIC 候选连接分支或调用。
                )
                // 继续完成当前QUIC 候选连接调用并保留错误传播。
                .await??;
                // 按协议顺序发送消息，失败向上传递。
                let (send, receive) = connection.open_bi().await?;
                // 声明或赋值QUIC 候选连接所需的明确状态。
                Ok::<BoxStream, anyhow::Error>(Box::new(QuicStream {
                    // 读取完整消息后再进入后续处理。
                    receive,
                    // 按协议顺序发送消息，失败向上传递。
                    send,
                    // 声明或赋值QUIC 候选连接所需的明确状态。
                    _connection: connection,
                    // 声明或赋值QUIC 候选连接所需的明确状态。
                    _endpoint: endpoint,
                    // 执行当前QUIC 候选连接步骤并保持调用顺序。
                }))
                // 结束当前QUIC 候选连接分支或调用。
            });
            // 结束当前QUIC 候选连接分支或调用。
        }
        // 按有界流程遍历或等待QUIC 候选连接事件。
        while let Some(result) = attempts.join_next().await {
            // 维护当前连接的有序字节流边界。
            if let Ok(Ok(stream)) = result {
                // 向调用者返回当前QUIC 候选连接处理结果。
                return Ok(stream);
                // 结束当前QUIC 候选连接分支或调用。
            }
            // 结束当前QUIC 候选连接分支或调用。
        }
        // 终止当前失败路径并向调用者返回原因。
        anyhow::bail!("P2P 候选不可达，使用中继")
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 实现 accept，封装QUIC 候选连接的当前操作。
    pub async fn accept(&self) -> Result<BoxStream> {
        // 补充失败阶段或读取当前界面上下文。
        let incoming = self.endpoint.accept().await.context("P2P 端点已关闭")?;
        // 执行当前QUIC 候选连接步骤并保持调用顺序。
        let connection = incoming.await?;
        // 按协议顺序发送消息，失败向上传递。
        let (send, receive) = connection.accept_bi().await?;
        // 向调用者返回当前QUIC 候选连接处理结果。
        Ok(Box::new(QuicStream {
            // 读取完整消息后再进入后续处理。
            receive,
            // 按协议顺序发送消息，失败向上传递。
            send,
            // 声明或赋值QUIC 候选连接所需的明确状态。
            _connection: connection,
            // 声明或赋值QUIC 候选连接所需的明确状态。
            _endpoint: self.endpoint.clone(),
            // 执行当前QUIC 候选连接步骤并保持调用顺序。
        }))
        // 结束当前QUIC 候选连接分支或调用。
    }
    // 结束当前QUIC 候选连接分支或调用。
}
