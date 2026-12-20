//! 标准 Noise 双向认证与端到端加密；拆分读写方向降低视频对输入的阻塞。
use anyhow::{Context, Result, ensure};
// 序列化规则与原协议保持一致。
use serde::{Serialize, de::DeserializeOwned};
// 服务接入秘密和设备秘密分别派生各自握手密钥。
use sha2::{Digest, Sha256};
// 同步锁只保护短暂加解密运算，不跨网络等待。
use std::sync::{Arc, Mutex};
// 网络分片依靠完整读写边界。
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
// 所有消息都有明确大小上限。
use crate::protocol::MAX_PACKET;

// Noise 每个加密分片必须小于65535字节。
const CHUNK: usize = 60_000;
// TCP 中继与 QUIC 直连实现同一安全字节流接口。
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
// 符合约束的标准异步流自动实现接口。
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
// 运行时选路不会改变加密协议。
pub type BoxStream = Box<dyn Stream>;
// 握手和协商阶段使用单一所有者。
pub struct Secure {
    // 认证后的有序网络连接。
    stream: BoxStream,
    // Noise 自行维护发送和接收的独立计数。
    state: snow::TransportState,
}
// 发送方向只由一个任务写入，保持密文顺序。
pub struct SecureSender {
    // 网络写端可与读端同时等待。
    writer: tokio::io::WriteHalf<BoxStream>,
    // 双向加解密只共享短临界区。
    state: Arc<Mutex<snow::TransportState>>,
}
// 接收大画面不阻塞反向输入的发送。
pub struct SecureReceiver {
    // 当前方向的读取任务独占读端。
    reader: tokio::io::ReadHalf<BoxStream>,
    // 两个方向仍属于同一次认证生成的会话。
    state: Arc<Mutex<snow::TransportState>>,
}
// 完整读取一个具有显式边界的网络片段。
async fn read_frame<R: AsyncRead + Unpin>(stream: &mut R, limit: usize) -> Result<Vec<u8>> {
    // 长度头始终按大端传输。
    let length = stream.read_u32().await? as usize;
    // 在分配之前拒绝异常片段。
    ensure!(length > 0 && length <= limit, "网络帧长度无效");
    // 每次分配不超过明确的片段上限。
    let mut data = vec![0; length];
    // 半片断开直接终止会话，不重用错误边界。
    stream.read_exact(&mut data).await?;
    // 只有完整片段交给 Noise 认证。
    Ok(data)
}
// 合并头和密文，避免每个片段单独发送一个四字节 TCP 小包。
async fn write_frame<W: AsyncWrite + Unpin>(stream: &mut W, data: &[u8]) -> Result<()> {
    // 一次网络写入包含完整片段。
    let mut packet = Vec::with_capacity(data.len() + 4);
    // 网络帧头与既有服务端中继格式兼容。
    packet.extend_from_slice(&(data.len() as u32).to_be_bytes());
    // 不在节点协议中暴露内层业务明文。
    packet.extend_from_slice(data);
    // 小型输入只需要一次完整写入。
    stream.write_all(&packet).await?;
    // 实际流负责自己的刷新语义。
    stream.flush().await?;
    // 当前片段写入完成。
    Ok(())
}
// 对每个片段只执行同步加密，不在状态锁内等待网络。
fn encrypt(state: &mut snow::TransportState, plain: &[u8]) -> Result<Vec<u8>> {
    // AEAD 标签需要额外十六字节。
    let mut output = vec![0; plain.len() + 16];
    // Noise 发送计数由库维护。
    let size = state.write_message(plain, &mut output)?;
    // 返回经过认证加密的确切字节。
    output.truncate(size);
    // 后续网络操作不持有状态借用。
    Ok(output)
}
// 接收认证失败时绝不把载荷交给业务层。
fn decrypt(state: &mut snow::TransportState, frame: &[u8]) -> Result<Vec<u8>> {
    // 明文最大长度不超过当前密文长度。
    let mut output = vec![0; frame.len()];
    // 篡改和重复序列会被库直接拒绝。
    let size = state.read_message(frame, &mut output)?;
    // 只保留认证成功的明文部分。
    output.truncate(size);
    // 节点不拥有此方向的解密状态。
    Ok(output)
}
// 同一发送实现用于协商阶段和拆分后的写端。
async fn send_message<W: AsyncWrite + Unpin, T: Serialize>(
    stream: &mut W,
    value: &T,
    mut encode: impl FnMut(&[u8]) -> Result<Vec<u8>>,
) -> Result<()> {
    // postcard 只承载有类型消息。
    let data = postcard::to_stdvec(value)?;
    // 对完整业务消息保留明确上限。
    ensure!(data.len() <= MAX_PACKET, "消息超过大小限制");
    // 总消息长度也位于加密数据中。
    let mut plain = Vec::with_capacity(data.len() + 4);
    // 接收端使用总长度重组 Noise 分片。
    plain.extend_from_slice(&(data.len() as u32).to_be_bytes());
    // 当前业务消息不会与下一条混合。
    plain.extend_from_slice(&data);
    // 分片始终小于 Noise 的消息限制。
    for chunk in plain.chunks(CHUNK) {
        // 同步加密结束后再执行异步写入。
        let encrypted = encode(chunk)?;
        // 不取消半片后继续使用同一方向。
        write_frame(stream, &encrypted).await?;
    }
    // 所有分片发送成功才返回。
    Ok(())
}
// 重组实现共用于握手后的两种读端。
async fn receive_message<R: AsyncRead + Unpin, T: DeserializeOwned>(
    stream: &mut R,
    mut decode: impl FnMut(&[u8]) -> Result<Vec<u8>>,
) -> Result<T> {
    // 只保存当前完整消息，不积累历史消息。
    let mut plain = Vec::new();
    // 第一片认证后才信任总长度。
    let mut expected = None;
    // 等待属于当前消息的完整分片。
    loop {
        // 密文大小有固定片段上限。
        let frame = read_frame(stream, CHUNK + 16).await?;
        // 同步解密完成后不再持有共享状态锁。
        plain.extend_from_slice(&decode(&frame)?);
        // 第一片必须能提供完整总长度头。
        if expected.is_none() && plain.len() >= 4 {
            // 解密后的长度也必须接受资源校验。
            let length = u32::from_be_bytes(plain[..4].try_into()?) as usize;
            // 在继续扩容前拒绝异常长度。
            ensure!(length <= MAX_PACKET, "消息超过大小限制");
            // 总边界包含内部长度头。
            expected = Some(length + 4);
        }
        // 到达明确边界后才能解码业务类型。
        if let Some(length) = expected {
            // 多余字节不允许溢入下一条消息。
            ensure!(plain.len() <= length, "消息分片长度错误");
            // 只有完整消息才会返回给业务层。
            if plain.len() == length {
                // 类型校验失败会直接终止当前会话。
                return Ok(postcard::from_bytes(&plain[4..])?);
            }
        }
    }
}
// 认证握手只在当前连接中进行，不复用历史会话密钥。
impl Secure {
    // 外层使用服务密钥，内层独立使用设备密码。
    pub async fn handshake(mut stream: BoxStream, secret: &str, initiator: bool) -> Result<Self> {
        // 固定长度 PSK 由当前秘密派生。
        let key: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
        // 使用标准 Noise NNpsk0，而非自行实现密码学算法。
        let builder =
            snow::Builder::new("Noise_NNpsk0_25519_ChaChaPoly_SHA256".parse()?).psk(0, &key)?;
        // 端点角色在握手开始时固定。
        let mut state = if initiator {
            builder.build_initiator()?
        } else {
            builder.build_responder()?
        };
        // 握手消息不会超过 Noise 固定上限。
        let mut buffer = vec![0; 65535];
        // 发起端发送首条握手消息。
        if initiator {
            // 每次握手都会生成新的临时密钥。
            let count = state.write_message(&[], &mut buffer)?;
            // 服务端与中继都只看到当前握手密文。
            write_frame(&mut stream, &buffer[..count]).await?;
            // 对端响应必须符合当前握手状态。
            let reply = read_frame(&mut stream, 65535).await?;
            // 错误秘密或篡改响应会在此拒绝。
            state
                .read_message(&reply, &mut buffer)
                .context("认证失败，请检查密钥或设备密码")?;
        } else {
            // 接收端先完整读取握手请求。
            let request = read_frame(&mut stream, 65535).await?;
            // 密码错误不会进入采集或输入流程。
            state
                .read_message(&request, &mut buffer)
                .context("认证失败")?;
            // 回送经过当前 PSK 认证的响应。
            let count = state.write_message(&[], &mut buffer)?;
            // 写入完整响应后才进入传输阶段。
            write_frame(&mut stream, &buffer[..count]).await?;
        }
        // 业务阶段只保留已经认证的传输状态。
        Ok(Self {
            stream,
            state: state.into_transport_mode()?,
        })
    }
    // 协商阶段仍可顺序发送旧有控制消息。
    pub async fn send<T: Serialize>(&mut self, value: &T) -> Result<()> {
        // 对字段进行分离借用，不持有无关网络方向。
        let state = &mut self.state;
        // 在同步加密回调结束后执行网络等待。
        send_message(&mut self.stream, value, |plain| encrypt(state, plain)).await
    }
    // 协商阶段收到完整消息后才继续下一步。
    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        // 库维护接收方向的独立序号。
        let state = &mut self.state;
        // 同步解密回调不跨网络等待。
        receive_message(&mut self.stream, |frame| decrypt(state, frame)).await
    }
    // 节点将已认证外层切换成只转发内层密文的原始流。
    pub fn into_stream(self) -> BoxStream {
        // 此时不把任何外层状态传给另一端。
        self.stream
    }
    // 桌面流协商成功后独立读写，解除视频与输入的往返串行等待。
    pub fn split(self) -> (SecureSender, SecureReceiver) {
        // 标准异步流拆分保持各方向唯一所有者。
        let (reader, writer) = tokio::io::split(self.stream);
        // 双向状态只在加解密期间短暂锁定。
        let state = Arc::new(Mutex::new(self.state));
        // 写端和读端仍属于同一个端到端会话。
        (
            SecureSender {
                writer,
                state: state.clone(),
            },
            SecureReceiver { reader, state },
        )
    }
}
// 视频写端不会占用输入读端的网络等待。
impl SecureSender {
    // 仅此对象能够向当前方向写入密文。
    pub async fn send<T: Serialize>(&mut self, value: &T) -> Result<()> {
        // 状态与网络字段分别借用。
        let state = &self.state;
        // 锁只出现在同步回调中，绝不跨 await。
        send_message(&mut self.writer, value, |plain| {
            // 显式结束临界区后才执行异步网络写入。
            let mut guard = state.lock().map_err(|_| anyhow::anyhow!("加密状态异常"))?;
            // 解引用仅借用库的传输状态，不访问原始指针。
            encrypt(&mut guard, plain)
        })
        .await
    }
}
// 接收端认证完一条消息后再处理下一条。
impl SecureReceiver {
    // 图像解码由上层独立任务负责，不阻塞此处读帧和反向输入。
    pub async fn receive<T: DeserializeOwned>(&mut self) -> Result<T> {
        // 与写端共享同一次握手结果。
        let state = &self.state;
        // 短临界区只执行解密和计数更新。
        receive_message(&mut self.reader, |frame| {
            // 网络读取已经结束，锁内只处理认证解密。
            let mut guard = state.lock().map_err(|_| anyhow::anyhow!("解密状态异常"))?;
            // 读写方向的独立计数仍由 Noise 管理。
            decrypt(&mut guard, frame)
        })
        .await
    }
}
// 服务接入连接保留明确网络截止时间。
pub async fn connect(address: &str, key: &str) -> Result<Secure> {
    // 接入层失败不会无限占用后台任务。
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        // 服务地址只来自已加载配置。
        let stream = tokio::net::TcpStream::connect(address).await?;
        // 关闭 Nagle，保证输入和认证小消息及时发送。
        stream.set_nodelay(true)?;
        // 服务密钥只用于这一层认证。
        Secure::handshake(Box::new(stream), key, true).await
    })
    .await
    .context("连接服务端超时")?
}
