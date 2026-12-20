//! 本机管道的有界帧与响应确认；服务确认客户端完整读完后才可断开。
use anyhow::{Result, ensure};
// 只序列化受限本地消息，不把解析失败的正文写入错误链。
use serde::{Serialize, de::DeserializeOwned};
// 控制消息不得夹带视频或文件，不随请求扩大内存上限。
const MAX: usize = 64 * 1024;
// 确认不带身份或凭据，只表示当前连接的完整响应已经读取。
const RECEIVED: u8 = 0x06;
// 实际适配器持有整次操作的截止时间，部分读不会重置超时。
pub(super) trait Wire {
    // EOF 与超时必须终止当前连接，不能继续解析下一帧。
    fn receive(&self, buffer: &mut [u8]) -> Result<usize>;
    // 写入由调用者串行，不允许帧头和正文交错。
    fn send(&self, buffer: &[u8]) -> Result<()>;
}
// 按长度读取完整帧，拒绝空帧、越界长度和无效 JSON。
pub(super) fn read<T: DeserializeOwned>(wire: &impl Wire) -> Result<T> {
    let mut header = [0; 4];
    exact(wire, &mut header)?;
    let size = u32::from_le_bytes(header) as usize;
    ensure!(size > 0 && size <= MAX, "本地控制消息长度无效");
    let mut body = vec![0; size];
    exact(wire, &mut body)?;
    // 底层 JSON 错误可能包含秘密值，不能保留为 source。
    serde_json::from_slice(&body).map_err(|_| anyhow::anyhow!("本地控制消息格式无效"))
}
// 长度和正文合并后只执行一次有界写入。
pub(super) fn write(wire: &impl Wire, value: &impl Serialize) -> Result<()> {
    let body = serde_json::to_vec(value)?;
    ensure!(!body.is_empty() && body.len() <= MAX, "本地控制消息过大");
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    wire.send(&frame)
}
// 客户端只有完整读取且解析成功后才能发送回执。
pub(super) fn exchange<T: DeserializeOwned>(wire: &impl Wire, value: &impl Serialize) -> Result<T> {
    write(wire, value)?;
    receive_response(wire)
}
// 独立读取便于在模拟传输中验证服务不会提前丢弃响应。
fn receive_response<T: DeserializeOwned>(wire: &impl Wire) -> Result<T> {
    let response = read(wire)?;
    wire.send(&[RECEIVED])?;
    Ok(response)
}
// 不用可能无限等待的 FlushFileBuffers；缺少确认时由适配器截止时间退出。
pub(super) fn respond(wire: &impl Wire, value: &impl Serialize) -> Result<()> {
    write(wire, value)?;
    let mut receipt = [0];
    exact(wire, &mut receipt)?;
    ensure!(receipt == [RECEIVED], "本地控制响应回执无效");
    Ok(())
}
// 短读只能继续同一帧，关闭或非法长度必须立即失败。
fn exact(wire: &impl Wire, mut buffer: &mut [u8]) -> Result<()> {
    while !buffer.is_empty() {
        let count = wire.receive(buffer)?;
        ensure!(count > 0 && count <= buffer.len(), "本地控制管道已关闭");
        buffer = &mut buffer[count..];
    }
    Ok(())
}
// 使用合成管道，不连接真实 Windows 服务、用户进程或凭据库。
#[cfg(test)]
mod tests {
    use super::*;
    // 单字节通道故意产生短读，使回执必须晚于完整正文。
    use std::sync::{Mutex, mpsc};
    // 测试超时只保护断言，不改变生产适配器的等待预算。
    use std::time::Duration;
    // 每端只保留固定容量的字节队列和一个写入通知。
    struct Memory {
        incoming: Mutex<mpsc::Receiver<u8>>,
        outgoing: mpsc::SyncSender<u8>,
        written: Option<mpsc::Sender<()>>,
    }
    impl Wire for Memory {
        fn receive(&self, buffer: &mut [u8]) -> Result<usize> {
            let receiver = self
                .incoming
                .lock()
                .map_err(|_| anyhow::anyhow!("测试锁异常"))?;
            buffer[0] = receiver.recv_timeout(Duration::from_secs(2))?;
            Ok(1)
        }
        fn send(&self, buffer: &[u8]) -> Result<()> {
            for byte in buffer {
                self.outgoing.send(*byte)?;
            }
            if let Some(written) = &self.written {
                let _ = written.send(());
            }
            Ok(())
        }
    }
    // 服务写入完成不能等同于客户端已读；收到最后一个字节前必须保持连接。
    #[test]
    fn response_stays_connected_until_complete_client_receipt() -> Result<()> {
        let (to_client, client_in) = mpsc::sync_channel(1024);
        let (to_server, server_in) = mpsc::sync_channel(1024);
        let (written, did_write) = mpsc::channel();
        let server = Memory {
            incoming: Mutex::new(server_in),
            outgoing: to_client,
            written: Some(written),
        };
        let client = Memory {
            incoming: Mutex::new(client_in),
            outgoing: to_server,
            written: None,
        };
        let (finished, did_finish) = mpsc::channel();
        let server_thread = std::thread::spawn(move || {
            let result = respond(&server, &"在线，可接受连接");
            let _ = finished.send(result);
        });
        did_write.recv_timeout(Duration::from_secs(2))?;
        assert!(matches!(
            did_finish.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        let value: String = receive_response(&client)?;
        assert_eq!(value, "在线，可接受连接");
        did_finish.recv_timeout(Duration::from_secs(2))??;
        server_thread
            .join()
            .map_err(|_| anyhow::anyhow!("测试服务线程异常"))?;
        Ok(())
    }
    // 缺失确认必须按传输超时失败；损坏响应不能误发回执或泄漏正文。
    #[test]
    fn missing_receipt_and_invalid_secret_response_fail_closed() -> Result<()> {
        struct Invalid {
            bytes: Mutex<std::collections::VecDeque<u8>>,
            sent: Mutex<Vec<u8>>,
        }
        impl Wire for Invalid {
            fn receive(&self, buffer: &mut [u8]) -> Result<usize> {
                let mut bytes = self
                    .bytes
                    .lock()
                    .map_err(|_| anyhow::anyhow!("测试锁异常"))?;
                let byte = bytes
                    .pop_front()
                    .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
                buffer[0] = byte;
                Ok(1)
            }
            fn send(&self, buffer: &[u8]) -> Result<()> {
                self.sent
                    .lock()
                    .map_err(|_| anyhow::anyhow!("测试锁异常"))?
                    .extend_from_slice(buffer);
                Ok(())
            }
        }
        let wire = Invalid {
            bytes: Default::default(),
            sent: Default::default(),
        };
        let error = respond(&wire, &true)
            .err()
            .ok_or_else(|| anyhow::anyhow!("应缺少确认"))?;
        assert!(error.is::<std::io::Error>());
        let body = br#"{"password":"synthetic-secret-233"}"#;
        let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(body);
        let wire = Invalid {
            bytes: Mutex::new(bytes.into()),
            sent: Default::default(),
        };
        let error = exchange::<bool>(&wire, &"状态")
            .err()
            .ok_or_else(|| anyhow::anyhow!("应拒绝无效响应"))?;
        assert!(!format!("{error:#} {error:?}").contains("synthetic-secret-233"));
        let sent = wire
            .sent
            .lock()
            .map_err(|_| anyhow::anyhow!("测试锁异常"))?;
        assert!(!sent.contains(&RECEIVED));
        Ok(())
    }
}
