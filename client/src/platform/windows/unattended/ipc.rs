//! 本地管道采用有界帧、固定超时和双向内核 PID 核验。
use super::*;
// 字节管道无需项目手写原生 FFI。
use win_custody::{PipeAccess, PipeClient, PipeServer, PipeWait};
// 长度前缀避免 JSON 流的无界扫描和额外缓冲。
use serde::de::DeserializeOwned;
// 所有等待使用单调时钟。
use std::time::{Duration, Instant};
// 分帧和响应确认可用内存传输回归，Windows 适配只负责原生等待。
use super::super::pipe_protocol::{self, Wire};
// 两种拥有句柄的管道统一通过安全读写接口访问。
pub(super) trait Pipe {
    fn receive(&self, buffer: &mut [u8], wait: &PipeWait<'_>) -> Result<usize>;
    fn send(&self, buffer: &[u8], wait: &PipeWait<'_>) -> Result<()>;
}
impl Pipe for PipeClient {
    // 取消等待由库完成，返回前不会留下借用缓冲区的异步操作。
    fn receive(&self, buffer: &mut [u8], wait: &PipeWait<'_>) -> Result<usize> {
        Ok(self.read(buffer, wait)?)
    }
    fn send(&self, buffer: &[u8], wait: &PipeWait<'_>) -> Result<()> {
        Ok(self.write_all(buffer, wait)?)
    }
}
impl Pipe for PipeServer {
    fn receive(&self, buffer: &mut [u8], wait: &PipeWait<'_>) -> Result<usize> {
        Ok(self.read(buffer, wait)?)
    }
    fn send(&self, buffer: &[u8], wait: &PipeWait<'_>) -> Result<()> {
        Ok(self.write_all(buffer, wait)?)
    }
}
// 同一操作的原生截止时间随适配器复用，不因分片读取延长。
struct Transfer<'a, 'b, P> {
    pipe: &'a P,
    wait: &'a PipeWait<'b>,
}
impl<P: Pipe> Wire for Transfer<'_, '_, P> {
    fn receive(&self, buffer: &mut [u8]) -> Result<usize> {
        self.pipe.receive(buffer, self.wait)
    }
    fn send(&self, buffer: &[u8]) -> Result<()> {
        self.pipe.send(buffer, self.wait)
    }
}
// 助手长连接只使用分帧，不能混入管理请求的已读确认字节。
pub(super) fn read<T: DeserializeOwned>(pipe: &impl Pipe, wait: &PipeWait<'_>) -> Result<T> {
    pipe_protocol::read(&Transfer { pipe, wait })
}
// 调用者串行写入，持续复用同一有界协议。
pub(super) fn write(pipe: &impl Pipe, value: &impl Serialize, wait: &PipeWait<'_>) -> Result<()> {
    pipe_protocol::write(&Transfer { pipe, wait }, value)
}
// 管理响应必须等到确认或截止时间后才允许服务断开。
pub(super) fn respond(pipe: &impl Pipe, value: &impl Serialize, wait: &PipeWait<'_>) -> Result<()> {
    pipe_protocol::respond(&Transfer { pipe, wait }, value)
}
// 管理客户端在发送密码之前确认另一端确实是 SCM 中正在运行的服务。
pub(super) fn request(value: &Request) -> Result<Response> {
    let expected = install::service_pid()?;
    let pipe = PipeClient::open(
        PIPE,
        PipeAccess::ReadWrite,
        Instant::now() + Duration::from_secs(5),
        Duration::from_millis(50),
    )?;
    ensure!(
        pipe.server_process_id()? == expected,
        "拒绝未经验证的后台服务管道"
    );
    let wait = PipeWait::within(Duration::from_secs(5));
    pipe_protocol::exchange(
        &Transfer {
            pipe: &pipe,
            wait: &wait,
        },
        value,
    )
}
