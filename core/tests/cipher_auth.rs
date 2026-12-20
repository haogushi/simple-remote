//! 验证双向拆分后仍拒绝被修改的密文，不能把并行优化变成明文传输。
use anyhow::Result;
// 只使用内存字节流和标准异步接口。
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf};
// 篡改开关仅在握手完成后启用。
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};
// 测试使用产品真实认证协议。
use simple_remote_core::{protocol::Desktop, secure::Secure};

// 测试代理只能改字节，没有设备密码和Noise解密状态。
struct Tamper {
    // 原始本地传输连接。
    stream: DuplexStream,
    // 首轮握手正常，后续业务密文被修改。
    active: Arc<AtomicBool>,
}
// 读端不修改来自另一方向的内容。
impl AsyncRead for Tamper {
    // 安全转发，不使用手写FFI或原始指针。
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(context, buffer)
    }
}
// 在完整密文片段末尾翻转认证标签的一个字节。
impl AsyncWrite for Tamper {
    // 该代理不改变长度头和报文边界。
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        // 握手阶段不注入错误。
        if !self.active.load(Ordering::Relaxed) {
            return Pin::new(&mut self.stream).poll_write(context, bytes);
        }
        // 复制当前片段后修改，不访问调用者不可变缓冲。
        let mut corrupt = bytes.to_vec();
        // 只影响AEAD密文，不伪造业务类型。
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0x80;
        }
        // 底层仍遵循标准部分写入语义。
        Pin::new(&mut self.stream).poll_write(context, &corrupt)
    }
    // 刷新语义保持不变。
    fn poll_flush(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(context)
    }
    // 结束语义保持不变。
    fn poll_shutdown(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(context)
    }
}
// 视频和输入拆分读写之后仍必须执行Noise认证。
#[tokio::test]
// 节点或链路篡改任何业务密文都应失败。
async fn modified_ciphertext_is_rejected_after_split() -> Result<()> {
    // 测试不用任何公网服务或真实凭据。
    let (left, right) = tokio::io::duplex(2048);
    // 代理初始不干预设备认证。
    let active = Arc::new(AtomicBool::new(false));
    // 正常完成双端设备密码握手。
    let (controller, host) = tokio::join!(
        Secure::handshake(
            Box::new(Tamper {
                stream: left,
                active: active.clone()
            }),
            "fixture-device-password",
            true
        ),
        Secure::handshake(Box::new(right), "fixture-device-password", false)
    );
    // 获取生产中使用的并行加密方向。
    let (mut sender, _) = controller?.split();
    // 对端只持有正确的接收密钥。
    let (_, mut receiver) = host?.split();
    // 切换为链路篡改，无法伪造新的合法认证标签。
    active.store(true, Ordering::Relaxed);
    // 合法业务在进入链路前仍由真实Noise加密。
    sender
        .send(&Desktop::SetResolution {
            width: 1280,
            height: 720,
        })
        .await?;
    // 明文不能以任何形式成功交给业务层。
    assert!(receiver.receive::<Desktop>().await.is_err());
    // 不回退明文，不接受未经认证的控制消息。
    Ok(())
}
