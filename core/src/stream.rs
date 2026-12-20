//! 桌面流版本、画面边界和两帧窗口，不依赖平台采集实现。
use anyhow::{Result, ensure};
// 短临界区只修改有限的序号队列。
use std::{collections::VecDeque, sync::Mutex};
// 视频额度不会阻塞反向输入。
use tokio::sync::Semaphore;
// 协商只在设备密码认证后执行。
use crate::{protocol::Desktop, secure::Secure};
// 节点外层协议不变，流版本3要求双方具备默认双向剪贴板能力。
pub const STREAM_VERSION: u16 = 3;
// 最多两帧网络在途，避免慢链路无限堆积。
pub const FRAME_WINDOW: usize = 2;
// 总像素不超过4K，限制解码分配。
pub const MAX_PIXELS: u64 = 3840 * 2160;
// 拆分读写之前明确协商桌面流能力。
pub async fn negotiate_stream(channel: &mut Secure) -> Result<()> {
    // 版本信息也位于端到端密文内。
    channel
        .send(&Desktop::StreamHello {
            version: STREAM_VERSION,
        })
        .await?;
    // 旧客户端明确提示需要更新双方。
    let message: Desktop = channel
        .receive()
        .await
        .map_err(|error| anyhow::anyhow!("两端客户端需要更新至新版低延迟协议：{error}"))?;
    // 不兼容消息不进入采集或输入流程。
    ensure!(
        matches!(
            message,
            Desktop::StreamHello {
                version: STREAM_VERSION
            }
        ),
        "两端客户端需更新到相同版本"
    );
    // 协商通过后启用双向独立任务。
    Ok(())
}
// 校验发生在图像缓冲分配之前。
pub fn validate_dimensions(width: u32, height: u32) -> Result<()> {
    // 支持竖屏但不放宽总像素预算。
    ensure!(
        width > 0
            && height > 0
            && width <= 3840
            && height <= 3840
            && u64::from(width) * u64::from(height) <= MAX_PIXELS,
        "画面尺寸超过4K限制"
    );
    // 有界图像可以交给解码器。
    Ok(())
}
// 重复、乱序或伪造确认不能增加额度。
pub struct FrameWindow {
    // 两个许可对应最多两帧在途。
    permits: Semaphore,
    // 待确认序号按实际发送顺序保存。
    pending: Mutex<VecDeque<u64>>,
}
// 每次连接都使用独立窗口。
impl Default for FrameWindow {
    // 初始允许两帧，不缓存全部历史画面。
    fn default() -> Self {
        // 队列容量与许可上限一致。
        Self {
            permits: Semaphore::new(FRAME_WINDOW),
            pending: Mutex::new(VecDeque::with_capacity(FRAME_WINDOW)),
        }
    }
}
// 发送与确认由不同异步任务处理。
impl FrameWindow {
    // 发送前占用额度并登记真实序号。
    pub async fn reserve(&self, sequence: u64) -> Result<()> {
        // 此等待只影响视频方向。
        self.ready().await?;
        // 许可到手后再登记确切帧号。
        self.track(sequence)?;
        // 确认后归还许可。
        Ok(())
    }
    // 先等待额度，再让调用者读取最新画面，避免等待期间保存旧帧。
    pub async fn ready(&self) -> Result<()> {
        // 视频额度等待不影响输入方向。
        self.permits.acquire().await?.forget();
        // 调用者随后必须登记发送帧或结束会话。
        Ok(())
    }
    // 在已经获取的额度中登记真正要发送的帧号。
    pub fn track(&self, sequence: u64) -> Result<()> {
        // 队列只记录当前会话内的在途帧。
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| anyhow::anyhow!("帧窗口状态异常"))?;
        // 内部调用顺序错误不能突破窗口上限。
        ensure!(pending.len() < FRAME_WINDOW, "帧窗口已满");
        // 单个方向有序发送，因此确认也有序。
        pending.push_back(sequence);
        // 释放短临界区后才操作网络。
        Ok(())
    }
    // 只有当前最早一帧能释放额度。
    pub fn confirm(&self, sequence: u64) -> Result<()> {
        // 队列最多两个元素，临界区很短。
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| anyhow::anyhow!("帧窗口状态异常"))?;
        // 无效确认不能造成视频无限堆积。
        ensure!(pending.front() == Some(&sequence), "收到无效帧确认");
        // 序号只能消费一次。
        pending.pop_front();
        // 先释放状态锁再唤醒发送方。
        drop(pending);
        // 每条有效确认仅返还一个许可。
        self.permits.add_permits(1);
        // 下一帧取最新捕获结果。
        Ok(())
    }
}
