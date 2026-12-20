//! 已认证会话的默认双向剪贴板；系统操作、文件读写与网络输入互相独立。
use super::{Event, Events, emit};
// 平台共享适配仅调用安全库。
use crate::platform::clipboard::{
    ClipboardStore, FileBatch, Snapshot, Source, SystemClipboard, decode_blob,
};
// 所有传输上限与版本排序由核心协议定义。
use simple_remote_core::clipboard::{CHUNK_BYTES, CHUNK_WINDOW, ClipboardWire, Format, Stamp};
// 文件错误只作为本机固定状态提示，不记录文件名或正文。
use anyhow::{Context, Result, ensure};
// 增量摘要避免将文件整体载入内存。
use sha2::{Digest, Sha256};
// 短锁只负责会话状态，磁盘和系统操作都在专门线程中。
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
// 有界数据通道与最新控制消息分开，确认不会被文件数据堵住。
use tokio::sync::{mpsc as async_mpsc, watch};
// 任意网络任务退出都会取消本会话的三个工作线程。
use tokio_util::sync::CancellationToken;
// 回归仅使用内存剪贴板替身和测试自己的临时文件。
#[cfg(test)]
mod tests;

// 已完成的文件需在断开后仍能粘贴，缓存与后台事件对象同生命周期。
pub(super) struct FileCache(Mutex<CacheState>, Arc<tokio::sync::Semaphore>);
// 后台最多两个设备会话，每个会话最多三个剪贴板工作线程。
impl Default for FileCache {
    // 卡住的原生操作仍占用名额，不能因重连无限创建线程。
    fn default() -> Self {
        Self(
            Mutex::new(CacheState::default()),
            Arc::new(tokio::sync::Semaphore::new(2)),
        )
    }
}
// 粘贴请求序号不携带剪贴板内容，异步输入路径只读取原子状态。
#[derive(Default)]
struct PasteSignals {
    // 当前已请求的粘贴动作数量。
    request: AtomicU64,
    // 这些请求所需内容已在接收端系统剪贴板发布。
    ready: AtomicU64,
    // 这些请求对应传输失败，禁止退回粘贴旧内容。
    failed: AtomicU64,
}
// 控制槽按逻辑版本和完成优先级合并，不丢失完成确认。
fn publish_control(sender: &watch::Sender<Option<ClipboardWire>>, message: ClipboardWire) {
    // 完成和取消优先于同一版本的普通累计确认。
    let priority = |value: &ClipboardWire| match value {
        ClipboardWire::Abort { .. } => 3,
        ClipboardWire::Applied { .. } => 2,
        _ => 1,
    };
    // 较旧传输的迟到确认不能覆盖较新的同步结果。
    sender.send_if_modified(|slot| {
        // 单槽保持最新有意义控制消息，不积累历史。
        if slot.as_ref().is_some_and(|old| {
            old.stamp() > message.stamp()
                || (old.stamp() == message.stamp() && priority(old) > priority(&message))
        }) {
            return false;
        }
        // 消息都很小，仅包含版本、偏移或固定摘要。
        *slot = Some(message);
        // 唤醒唯一网络写端。
        true
    });
}
// 缓存总量包括尚未接收完的预留空间。
#[derive(Default)]
struct CacheState {
    // 全部复制批次累计最多512MiB。
    bytes: u64,
    // 同时最多128个完成或接收中的批次。
    batches: usize,
    // TempDir 在客户端退出时自动清理。
    completed: Vec<tempfile::TempDir>,
}
// 接收失败或被新复制替换时，临时文件与预算一同释放。
struct Lease {
    // 共享缓存只持有本客户端自己的私有目录。
    cache: Arc<FileCache>,
    // 目录由 tempfile 随机创建并设置私有权限。
    directory: Option<tempfile::TempDir>,
    // 已预留的最大字节数。
    bytes: u64,
}
// 文件只在本机系统剪贴板写入成功后变成完成缓存。
impl FileCache {
    // 先预留额度再创建文件，不能通过并发会话绕过上限。
    fn reserve(self: &Arc<Self>, bytes: u64) -> Result<Lease> {
        // 仅本机工作线程取得此锁，网络线程不参与。
        let mut state = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("剪贴板缓存状态异常"))?;
        // 不删除用户尚未粘贴的已完成文件。
        ensure!(
            state.batches < 128 && state.bytes.saturating_add(bytes) <= 512 * 1024 * 1024,
            "剪贴板暂存空间已满，请重启客户端后重试"
        );
        // 创建失败时尚未计入预算。
        let directory = tempfile::Builder::new()
            .prefix("simple-remote-clipboard-")
            .tempdir()?;
        // 正式登记当前接收批次。
        state.bytes += bytes;
        // 包含零字节目录批次，防止无限创建空目录。
        state.batches += 1;
        // 失败时 Drop 自动回滚。
        Ok(Lease {
            cache: self.clone(),
            directory: Some(directory),
            bytes,
        })
    }
}
// 目录引用只在自身租约有效时使用。
impl Lease {
    // 调用者不能在租约提交或释放后继续访问目录。
    fn root(&self) -> Result<&std::path::Path> {
        self.directory
            .as_ref()
            .map(|directory| directory.path())
            .context("剪贴板暂存目录已释放")
    }
    // 写系统剪贴板成功后，接管目录直到客户端退出。
    fn commit(mut self) -> Result<()> {
        // 预算保持不变，不让完成批次退出资源上限。
        let mut state = self
            .cache
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("剪贴板缓存状态异常"))?;
        // 只转移一次，提交后 Drop 不再撤销预算。
        if let Some(directory) = self.directory.take() {
            state.completed.push(directory);
        }
        // 缓存现在拥有文件的生存期。
        Ok(())
    }
}
// 未完成批次既不残留路径，也不占用后续预算。
impl Drop for Lease {
    // TempDir 字段随后自行删除本批文件。
    fn drop(&mut self) {
        // 已提交的目录已经由共享缓存持有。
        if self.directory.is_some()
            && let Ok(mut state) = self.cache.0.lock()
        {
            // 失败清理不会突破预算或下溢。
            state.bytes = state.bytes.saturating_sub(self.bytes);
            // 零字节批次同样返还一个名额。
            state.batches = state.batches.saturating_sub(1);
        }
    }
}
// 所有线程共享逻辑时间和至多两块的确认状态。
#[derive(Default)]
struct State {
    // 该本机版本已在对端系统剪贴板中发布。
    peer_applied: Option<Stamp>,
    // 该远端版本已在本机系统剪贴板中发布。
    local_applied: Option<Stamp>,
    // 每次收到新的版本先更新时钟，即使文件还在接收中。
    clock: u64,
    // 当前有效版本，旧文件传输不得覆盖新复制。
    latest: Stamp,
    // 当前发送版本，收到更新版本时立即取消旧发送。
    sending: Option<Stamp>,
    // 已入队的内容字节数。
    sent: u64,
    // 对端已经持久化接收的累计字节数。
    acked: u64,
    // 接收或系统写入失败后不发布不完整内容。
    aborted: Option<Stamp>,
}
// 锁只在工作线程使用，异步网络路径保持无锁投递。
struct Shared {
    // 所有原生线程结束后才释放并发额度。
    _permit: Option<tokio::sync::OwnedSemaphorePermit>,
    // 粘贴只通过原子标记协调，网络输入任务不等待原生锁。
    paste: Arc<PasteSignals>,
    // 本连接中固定的角色决定冲突优先级。
    controller: bool,
    // 元数据不包含用户正文。
    state: Mutex<State>,
    // 确认、新复制和断开都可以唤醒发送线程。
    changed: Condvar,
    // 析构保证工作线程不会继续读取新的剪贴板内容。
    stop: CancellationToken,
}
// 后台操作错误不泄露底层剪贴板内容。
impl Shared {
    // 原生工作线程不会占用异步输入发送任务。
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>> {
        self.state
            .lock()
            .map_err(|_| anyhow::anyhow!("剪贴板同步状态异常"))
    }
    // 初始两端都发送快照，同序号时控制端内容优先。
    fn local(&self, initial: bool) -> Result<Option<Stamp>> {
        // 当前时钟与版本一起更新，避免两个线程产生过期版本。
        let mut state = self.lock()?;
        // 首次快照用相同序号，后续复制严格晚于已观察的版本。
        let counter = if initial {
            1
        } else {
            state.clock.checked_add(1).context("剪贴板版本已达上限")?
        };
        // 角色排序使初始快照不会互相覆盖。
        let stamp = Stamp {
            counter,
            controller: self.controller,
        };
        // 不允许版本溢出，也不让较旧初始内容覆盖正在接收的新内容。
        if counter > u32::MAX as u64 || stamp <= state.latest {
            return Ok(None);
        }
        // 新复制立即作废上一个发送和接收。
        state.clock = state.clock.max(counter);
        // 文件完成后也必须核对这个版本。
        state.latest = stamp;
        // 所有确认都从零重新计算。
        state.sending = Some(stamp);
        // 避免复用上一批的发送额度。
        state.sent = 0;
        // 对端还没有持久化任何字节。
        state.acked = 0;
        // 新复制获得新的尝试机会。
        state.aborted = None;
        // 旧发送若正在等待确认，立即醒来退出。
        self.changed.notify_all();
        // 返回不包含任何正文的版本标记。
        Ok(Some(stamp))
    }
    // 新远端复制会取消本端较旧的在途内容。
    fn begin(&self, stamp: Stamp) -> Result<bool> {
        // 一次更新完整的版本状态。
        let mut state = self.lock()?;
        // 逻辑时间始终吸收已经认证的对端版本。
        state.clock = state.clock.max(stamp.counter);
        // 旧内容和重复开始都不能重置当前接收。
        if stamp <= state.latest {
            return Ok(false);
        }
        // 较新复制接管当前系统剪贴板的最终发布权。
        state.latest = stamp;
        // 旧本机发送立即取消。
        state.sending = None;
        // 清除上一批错误状态。
        state.aborted = None;
        // 唤醒旧发送线程，不再继续读取文件。
        self.changed.notify_all();
        // 接收线程现在可以创建暂存目标。
        Ok(true)
    }
    // 文件读取前和系统写入前都检查当前版本。
    fn current(&self, stamp: Stamp) -> bool {
        !self.stop.is_cancelled()
            && self
                .lock()
                .is_ok_and(|state| state.latest == stamp && state.aborted != Some(stamp))
    }
    // 取消只影响对应复制，不结束远控会话。
    fn abort(&self, stamp: Stamp) {
        // 锁异常时取消信号仍会在会话析构触发。
        if let Ok(mut state) = self.lock() {
            // 旧版本取消不能让新复制失效。
            if state.latest == stamp {
                state.aborted = Some(stamp);
            }
            // 对端拒绝当前发送后不再等待确认。
            if state.sending == Some(stamp) {
                state.sending = None;
            }
            // 发送线程及时停止磁盘读取。
            self.changed.notify_all();
        }
    }
    // 控制累计确认只能归还确实发送过的字节。
    fn ack(&self, stamp: Stamp, offset: u64) -> Result<()> {
        // 网络线程只投递，实际锁在接收工作线程中取得。
        let mut state = self.lock()?;
        // 旧版本确认可以丢弃，不影响新复制。
        if state.sending != Some(stamp) {
            return Ok(());
        }
        // 不接受伪造的超前确认或倒退确认。
        ensure!(
            offset >= state.acked && offset <= state.sent,
            "剪贴板确认顺序无效"
        );
        // 确认是累计偏移，允许合并小型确认。
        state.acked = offset;
        // 返还最多两块的发送额度。
        self.changed.notify_all();
        // 不与画面确认额度混用。
        Ok(())
    }
    // 发送线程等待额度，异步键鼠循环仍照常运行。
    fn reserve(&self, stamp: Stamp, size: usize) -> Result<bool> {
        // 等待过程只有此专门线程参与。
        let mut state = self.lock()?;
        // 对端停止接收时最多等待三十秒，避免永远挂住文件句柄。
        let deadline = Instant::now() + Duration::from_secs(30);
        // 在预算内才允许读取下一块或提交内容。
        loop {
            // 新复制、取消或会话断开优先于任何发送。
            if self.stop.is_cancelled()
                || state.sending != Some(stamp)
                || state.latest != stamp
                || state.aborted == Some(stamp)
            {
                return Ok(false);
            }
            // 待确认最多两块，限制 TCP 文件排队。
            if state.sent - state.acked + size as u64 <= CHUNK_BYTES as u64 * CHUNK_WINDOW {
                // 入队前登记，防止极快的确认先于状态更新。
                state.sent += size as u64;
                // 此额度只属于当前复制。
                return Ok(true);
            }
            // 不信任对端会永远发送确认。
            ensure!(Instant::now() < deadline, "剪贴板文件接收确认超时");
            // 每百毫秒检查取消；正常确认会更早唤醒。
            state = self
                .changed
                .wait_timeout(state, Duration::from_millis(100))
                .map_err(|_| anyhow::anyhow!("剪贴板确认状态异常"))?
                .0;
        }
    }
}
// 最新复制只保存一份源数据，不积累用户连续复制的历史。
struct Offer {
    stamp: Stamp,
    source: Mutex<Option<Source>>,
}
// 完整接收后才通知系统剪贴板线程。
struct Ready {
    // 原生剪贴板持续不可写时，三十秒后释放未发布的缓存。
    created: Instant,
    stamp: Stamp,
    snapshot: Snapshot,
    lease: Mutex<Option<Lease>>,
}
// 析构时停止全部会话工作，不依赖主窗口是否可见。
pub(super) struct Guard(Arc<Shared>);
// 手动断开、认证链路断开、重连取消都走同一生命周期。
impl Drop for Guard {
    // 尚未完成的接收目标会在工作线程退出时清理。
    fn drop(&mut self) {
        self.0.stop.cancel();
        self.0.changed.notify_all();
    }
}
// 网络读端只做有限长度校验和非阻塞投递。
#[derive(Clone)]
pub(super) struct Incoming {
    // 有界队列避免慢磁盘拖住输入接收。
    sender: mpsc::SyncSender<ClipboardWire>,
    // 确认和取消只保留最新的小型控制消息。
    controls: watch::Sender<Option<ClipboardWire>>,
    // 队列满时由接收线程释放不完整文件。
    overflow: watch::Sender<Option<Stamp>>,
    // 角色用于拒绝伪造版本。
    controller: bool,
}
// 剪贴板忙不会卡住画面和输入网络方向。
impl Incoming {
    // 无文件读写、无系统剪贴板调用、无阻塞锁。
    pub fn receive(&self, message: ClipboardWire) -> Result<()> {
        // 边界错误属于非法协议，不进入工作线程。
        message.validate(self.controller)?;
        // 每个消息都能对应到明确的复制版本。
        let stamp = message.stamp();
        // 正常磁盘接收仅排队很少的小块。
        if self.sender.try_send(message).is_err() {
            // 过载时取消当前复制，避免丢失中间块后发布损坏文件。
            self.overflow.send_replace(Some(stamp));
            // 对端同时停止继续读取当前文件。
            publish_control(&self.controls, ClipboardWire::Abort { stamp });
        }
        // 剪贴板过载不等于整个远控会话失效。
        Ok(())
    }
}
// 唯一网络写端消费剪贴板数据，输入调度无需等待整份文件。
pub(super) struct Outgoing {
    // 并发额度耗尽时保持远控可用，只等待小型取消控制消息。
    data_closed: bool,
    // 系统线程确认内容就绪后再放行粘贴。
    paste: Arc<PasteSignals>,
    // 数据队列最多四个小包，不含整份文件。
    data: async_mpsc::Receiver<ClipboardWire>,
    // 确认优先于待发送内容，避免双向大文件互相等待。
    controls: watch::Receiver<Option<ClipboardWire>>,
}
// 暂时空闲不会产生空消息或忙等待。
impl Outgoing {
    // 刚复制即粘贴时强制系统线程立即采样。
    pub fn request_paste(&self) -> u64 {
        self.paste.request.fetch_add(1, Ordering::AcqRel) + 1
    }
    // 查询状态不取得任何可能被原生操作持有的锁。
    pub fn paste_status(&self, request: u64) -> Option<bool> {
        // 已发布到对端即可执行对应粘贴。
        if self.paste.ready.load(Ordering::Acquire) >= request {
            Some(true)
        }
        // 失败时不让陈旧内容被粘贴。
        else if self.paste.failed.load(Ordering::Acquire) >= request {
            Some(false)
        }
        // 大文件仍在传输时继续处理其他输入。
        else {
            None
        }
    }
    // 所有消息都交给原有唯一 Noise 写端保持顺序。
    pub async fn next(&mut self) -> Result<ClipboardWire> {
        // 控制槽变化时允许跳过合并前的旧累计确认。
        loop {
            // 短型确认优先保证有限发送窗口能继续推进。
            tokio::select! {
                // 取消与累计确认在一个有界最新槽中传递。
                changed = self.controls.changed() => { changed?; if let Some(value) = self.controls.borrow_and_update().clone() { return Ok(value); } },
                // 文件内容始终以8KiB以内的小包交给网络写端。
                value = self.data.recv(), if !self.data_closed => { if let Some(value) = value { return Ok(value); } self.data_closed = true; },
            }
        }
    }
}
// 构造动作必须放在设备认证与内层能力协商之后。
pub(super) fn start(controller: bool, events: Events) -> (Guard, Incoming, Outgoing) {
    // 自动回归只使用本次会话的替身，不读取或改写用户真实剪贴板。
    if cfg!(test) {
        return start_with(
            controller,
            events,
            Box::new(|| Ok(Box::new(IsolatedClipboard))),
        );
    }
    // 生产只打开当前用户的系统剪贴板。
    start_with(
        controller,
        events,
        Box::new(|| Ok(Box::new(SystemClipboard::open()?) as Box<dyn ClipboardStore>)),
    )
}
// 节点后台回归无需剪贴板，空替身保证自动测试没有真实系统副作用。
struct IsolatedClipboard;
// 剪贴板专用回归通过 start_with 注入可观察的独立内存内容。
impl ClipboardStore for IsolatedClipboard {
    // 默认测试没有用户复制内容。
    fn read(&mut self) -> Result<Option<Snapshot>> {
        Ok(None)
    }
    // 不调用任何真实系统写接口。
    fn write(&mut self, _: &Snapshot) -> Result<()> {
        Ok(())
    }
}
// 测试可以替换单次会话的系统接口，不影响全局后端。
fn start_with(
    controller: bool,
    events: Events,
    factory: Box<dyn FnMut() -> Result<Box<dyn ClipboardStore>> + Send>,
) -> (Guard, Incoming, Outgoing) {
    // 当前版本独立于其他会话。
    let shared = Arc::new(Shared {
        // 额度随整个原生会话释放，无法被反复重连绕过。
        _permit: events.clipboard_files.1.clone().try_acquire_owned().ok(),
        // 每次认证连接都使用新的请求序号。
        paste: Arc::new(PasteSignals::default()),
        controller,
        state: Mutex::new(State::default()),
        changed: Condvar::new(),
        stop: CancellationToken::new(),
    });
    // 最新本地复制替换尚未读完的旧文件源。
    let (offer_tx, offer_rx) = watch::channel(None);
    // 最新完成内容也只保留一份，尚未发布的旧内容自动清理。
    let (ready_tx, ready_rx) = watch::channel(None);
    // 八个入站包只占少量内存，磁盘不可用也不阻塞输入。
    let (incoming_tx, incoming_rx) = mpsc::sync_channel(8);
    // 发送侧最多四个小包，确认窗口进一步限制在途内容。
    let (data_tx, data_rx) = async_mpsc::channel(4);
    // 确认和取消不与大块文件源混在同一队列。
    let (control_tx, control_rx) = watch::channel(None);
    // 队列过载必须显式释放当前接收目标。
    let (overflow_tx, overflow_rx) = watch::channel(None);
    // 原生操作仍未退出时不再额外创建线程，异步桌面会话继续正常工作。
    if shared._permit.is_none() {
        // 错误固定描述，不泄露剪贴板数据。
        notice(&events);
        // 关闭数据接收端后只保留取消响应，不让网络任务忙等待。
        return (
            Guard(shared.clone()),
            Incoming {
                sender: incoming_tx,
                controls: control_tx,
                overflow: overflow_tx,
                controller,
            },
            Outgoing {
                data: data_rx,
                controls: control_rx,
                paste: shared.paste.clone(),
                data_closed: false,
            },
        );
    }
    // 系统线程只在已认证会话生存期间访问剪贴板。
    let (system_shared, system_events, system_controls) =
        (shared.clone(), events.clone(), control_tx.clone());
    // 三种工作使用独立原生线程，不占用网络执行器。
    std::thread::spawn(move || {
        system_worker(
            system_shared,
            system_events,
            factory,
            offer_tx,
            ready_rx,
            system_controls,
        )
    });
    // 发送线程的磁盘读取不能拖住系统剪贴板写入。
    let (send_shared, send_events, send_controls) =
        (shared.clone(), events.clone(), control_tx.clone());
    // 只有此线程读取本地用户复制的文件正文。
    std::thread::spawn(move || {
        send_worker(send_shared, send_events, offer_rx, data_tx, send_controls)
    });
    // 接收线程持有私有缓存，断开时未完成文件自动删除。
    let (receive_shared, receive_events, receive_controls) =
        (shared.clone(), events, control_tx.clone());
    // 所有远端路径在创建缓存前已经验证。
    std::thread::spawn(move || {
        receive_worker(
            receive_shared,
            receive_events,
            incoming_rx,
            ready_tx,
            receive_controls,
            overflow_rx,
        )
    });
    // Guard 独立持有取消状态，网络任务退出必然触发清理。
    (
        Guard(shared.clone()),
        Incoming {
            sender: incoming_tx,
            controls: control_tx,
            overflow: overflow_tx,
            controller,
        },
        Outgoing {
            // 正常会话有一个存活的有界发送队列。
            data_closed: false,
            // 请求和完成标记只包含计数，不含正文。
            paste: shared.paste.clone(),
            data: data_rx,
            controls: control_rx,
        },
    )
}
// 固定文本提示不包含任何用户剪贴板数据。
fn notice(events: &Events) {
    emit(
        events,
        Event::Status("剪贴板暂时不可用或内容超过同步上限，请检查后重新复制".into()),
    );
}
// 系统读取与设置在同一线程，避免原生句柄跨线程使用。
fn system_worker(
    shared: Arc<Shared>,
    events: Events,
    mut factory: Box<dyn FnMut() -> Result<Box<dyn ClipboardStore>> + Send>,
    offers: watch::Sender<Option<Arc<Offer>>>,
    mut ready: watch::Receiver<Option<Arc<Ready>>>,
    controls: watch::Sender<Option<ClipboardWire>>,
) {
    // 第一次可用快照参与控制端优先的初始同步。
    let mut initial = true;
    // 只保存摘要，不额外缓存用户复制历史。
    let mut observed = None;
    // 系统不可用时低频重新打开，不能静默关闭默认同步。
    let mut store = None;
    // 每250ms观察一次，避免轮询占用大量 CPU。
    let mut poll = Instant::now() - Duration::from_secs(1);
    // 错误状态最多每十秒更新一次。
    let mut last_notice = Instant::now() - Duration::from_secs(10);
    // 已完成内容等系统剪贴板可写后再发布。
    let mut pending: Option<Arc<Ready>> = None;
    // 新粘贴请求会提前下一次本机剪贴板采样。
    let mut checked_paste = 0u64;
    // 原生读取失败时不能放行旧内容粘贴。
    let mut readable = false;
    // 失败的同一份复制最多低频重试三次，避免系统短暂忙时必须重新改变内容。
    let mut retries = 0u8;
    // 重试间隔不小于三秒。
    let mut last_offer = Instant::now() - Duration::from_secs(3);
    // 系统写入失败时同样限制到四次每秒。
    let mut last_publish = Instant::now() - Duration::from_secs(1);
    // 取消后不再读取新的系统剪贴板内容。
    while !shared.stop.is_cancelled() {
        // 请求标记来自异步输入循环，不含本机剪贴板正文。
        let requested_paste = shared.paste.request.load(Ordering::Acquire);
        // 同一请求只强制采样一次，避免等待文件时忙轮询。
        if requested_paste > checked_paste {
            poll = Instant::now() - Duration::from_secs(1);
            checked_paste = requested_paste;
        }
        // 新完成版本覆盖尚未发布的旧版本。
        if ready.has_changed().unwrap_or(false) {
            pending = ready.borrow_and_update().clone();
            // 新完成内容允许立即尝试发布。
            last_publish = Instant::now() - Duration::from_secs(1);
        }
        // 重新打开也使用相同轮询预算。
        if poll.elapsed() >= Duration::from_millis(250) {
            // 系统失败不能产生忙等待。
            poll = Instant::now();
            // 原生对象只在本线程构造。
            if store.is_none() {
                store = factory().ok();
            }
            // 读取当前用户主动复制的受支持内容。
            let read = store.as_mut().map(|store| store.read());
            // 系统必须读成功才能确认当前内容与待同步内容一致。
            readable = matches!(read, Some(Ok(_)));
            // 剪贴板暂时无内容不擦除另一端。
            match read {
                // 指纹变化才编码或扫描正文。
                Some(Ok(Some(value))) => {
                    // 不把原始内容用于日志或状态消息。
                    let fingerprint = value.fingerprint();
                    // 只对当前本机版本的短暂失败进行有限重试。
                    let retry = retries < 3
                        && last_offer.elapsed() >= Duration::from_secs(3)
                        && shared.lock().is_ok_and(|state| {
                            state.latest.controller == shared.controller
                                && state.aborted == Some(state.latest)
                        });
                    // 远端刚写入的相同内容不会回传。
                    if observed != Some(fingerprint) || retry {
                        // 新内容不继承上一份复制的失败预算。
                        if observed != Some(fingerprint) {
                            retries = 0;
                        } else {
                            retries += 1;
                        }
                        // 下一次重试至少等待三秒。
                        last_offer = Instant::now();
                        // 初始快照使用相同序号，后续改变才递增。
                        let version = shared.local(initial);
                        // 初次读取完成，即使本端初始内容输了冲突排序。
                        initial = false;
                        // 成功观察的本机内容无需反复编码。
                        observed = Some(fingerprint);
                        // 不在锁内进行图片编码或文件清单处理。
                        if let Ok(Some(stamp)) = version {
                            // 编码错误仅取消剪贴板，不影响远控。
                            match value.into_source() {
                                // 最新源在网络消费前可被下一次复制替换。
                                Ok(source) => {
                                    offers.send_replace(Some(Arc::new(Offer {
                                        stamp,
                                        source: Mutex::new(Some(source)),
                                    })));
                                }
                                // 不能发送半幅图片或不完整目录。
                                Err(_) => {
                                    shared.abort(stamp);
                                    if last_notice.elapsed() >= Duration::from_secs(10) {
                                        notice(&events);
                                        last_notice = Instant::now();
                                    }
                                }
                            }
                        }
                    }
                }
                // 暂无可用类型后，下次相同文字重新复制仍可同步。
                Some(Ok(None)) => {
                    observed = None;
                }
                // 原生接口错误保留到后续重试，不在日志中泄露内容。
                _ => {
                    if last_notice.elapsed() >= Duration::from_secs(10) {
                        notice(&events);
                        last_notice = Instant::now();
                    }
                }
            }
        }
        // 只发布已经完全接收且仍是最新的内容。
        if let Some(value) = &pending {
            // 版本锁在系统线程使用，网络输入仍只做有界投递。
            if let Ok(mut state) = shared.lock() {
                // 新本地复制优先于正在接收的旧文件。
                if state.latest != value.stamp
                    || state.aborted == Some(value.stamp)
                    || value.created.elapsed() > Duration::from_secs(30)
                {
                    // 当前版本超时必须告知对端，不让粘贴无限等待。
                    if state.latest == value.stamp
                        && value.created.elapsed() > Duration::from_secs(30)
                    {
                        state.aborted = Some(value.stamp);
                        publish_control(&controls, ClipboardWire::Abort { stamp: value.stamp });
                        notice(&events);
                    }
                    pending = None;
                }
                // 原生系统忙时保留完成内容继续重试。
                else if last_publish.elapsed() >= Duration::from_millis(250)
                    && let Some(store) = store.as_mut()
                    && !shared.stop.is_cancelled()
                {
                    // 操作失败后仍需等待下次预算，不高频抢占系统剪贴板。
                    last_publish = Instant::now();
                    // 失败时保留完成数据，稍后重新尝试发布。
                    if store.write(&value.snapshot).is_err() {
                        if last_notice.elapsed() >= Duration::from_secs(10) {
                            notice(&events);
                            last_notice = Instant::now();
                        }
                        continue;
                    }
                    // 按系统实际回读结果去重，处理原生图片格式归一化。
                    observed = store
                        .read()
                        .ok()
                        .flatten()
                        .map(|snapshot| snapshot.fingerprint())
                        .or_else(|| Some(value.snapshot.fingerprint()));
                    // 远端初始同步完成后，不再把当前内容当作本机初始值。
                    initial = false;
                    // 完整数据确实进入本机系统剪贴板后才发出完成确认。
                    state.local_applied = Some(value.stamp);
                    // 旧版本分块确认不能覆盖这个完成状态。
                    publish_control(&controls, ClipboardWire::Applied { stamp: value.stamp });
                    // 文件完成后明确提示可以在资源管理器/Finder中粘贴。
                    if matches!(value.snapshot, Snapshot::Files(_)) {
                        emit(&events, Event::Status("剪贴板文件已同步，可以粘贴".into()));
                    }
                    // 文件暂存目录需要跨断线保持有效，直到后台退出。
                    if let Ok(mut lease) = value.lease.lock()
                        && let Some(lease) = lease.take()
                    {
                        let _ = lease.commit();
                    }
                    // 释放元数据和图片快照。
                    pending = None;
                }
            }
        }
        // 文件接收完成并发布后才允许对应粘贴动作继续。
        if requested_paste > 0
            && readable
            && let Ok(state) = shared.lock()
        {
            // 当前复制失败时禁止粘贴此前的陈旧内容。
            if state.aborted == Some(state.latest) {
                shared
                    .paste
                    .failed
                    .store(requested_paste, Ordering::Release);
            }
            // 对端产生的内容已在对端可用，但也要等本机发布后保持一致。
            else if state.latest.counter == 0
                || if state.latest.controller == shared.controller {
                    state.peer_applied == Some(state.latest)
                } else {
                    state.local_applied == Some(state.latest)
                }
            {
                shared.paste.ready.store(requested_paste, Ordering::Release);
            }
        }
        // 及时响应断开，空闲 CPU 使用保持有界。
        std::thread::sleep(Duration::from_millis(25));
    }
}
// 文件内容从磁盘逐块读取，每次发送都检查取消和有限确认额度。
fn send_worker(
    shared: Arc<Shared>,
    events: Events,
    mut offers: watch::Receiver<Option<Arc<Offer>>>,
    output: async_mpsc::Sender<ClipboardWire>,
    controls: watch::Sender<Option<ClipboardWire>>,
) {
    // 新快照即使尚未完成传输也能替换旧源。
    while !shared.stop.is_cancelled() && !output.is_closed() {
        // 空闲轮询间隔小且不会占用异步网络线程。
        if !offers.has_changed().unwrap_or(false) {
            std::thread::sleep(Duration::from_millis(25));
            continue;
        }
        // Arc 不复制大型 PNG 或文件路径清单。
        let offer = offers.borrow_and_update().clone();
        // 初始空槽不产生网络消息。
        let Some(offer) = offer else {
            continue;
        };
        // 一个源只被发送线程领取一次。
        let source = offer
            .source
            .lock()
            .ok()
            .and_then(|mut source| source.take());
        // 已被替换或已经领取的内容无需再次读取。
        let Some(source) = source else {
            continue;
        };
        // 所有文件读取错误都只取消对应复制。
        if send_source(&shared, offer.stamp, source, &output).is_err() {
            // 发出小型取消，让对端释放未完成文件。
            shared.abort(offer.stamp);
            // 控制槽不会被尚未发送的文件数据堵住。
            publish_control(&controls, ClipboardWire::Abort { stamp: offer.stamp });
            // 固定状态不包含文件名或内容。
            notice(&events);
        }
    }
}
// 源文件和内存快照共用完整性校验及顺序偏移。
fn send_source(
    shared: &Shared,
    stamp: Stamp,
    source: Source,
    output: &async_mpsc::Sender<ClipboardWire>,
) -> Result<()> {
    // 已经被更新版本替换的源不再打开。
    if !shared.current(stamp) {
        return Ok(());
    }
    // 元数据不包含本机绝对路径。
    let (format, total) = match &source {
        Source::Blob { format, bytes } => (format.clone(), bytes.len() as u64),
        Source::Files(batch) => (Format::Files(batch.entries.clone()), batch.total()),
    };
    // 本机输入也执行与对端相同的限制。
    format.validate(total)?;
    // 数据先声明，接收端核对后创建私有目标。
    output.blocking_send(ClipboardWire::Begin {
        stamp,
        format,
        total,
    })?;
    // 流式摘要只保留固定状态。
    let mut hash = Sha256::new();
    // 所有文件字节组成同一顺序传输。
    let mut offset = 0u64;
    // 每块都限制在8KiB，并在排队前登记确认额度。
    let mut send = |bytes: &[u8]| -> Result<bool> {
        // 只等待剪贴板自己的确认，键鼠仍由原任务发送。
        if !shared.reserve(stamp, bytes.len())? {
            return Ok(false);
        }
        // 每个数据块的偏移必须连续。
        output.blocking_send(ClipboardWire::Chunk {
            stamp,
            offset,
            bytes: bytes.to_vec(),
        })?;
        // 已经入队的正文参与最终摘要。
        hash.update(bytes);
        // 加法受总大小上限约束。
        offset += bytes.len() as u64;
        // 下次读取前仍会检查取消。
        Ok(true)
    };
    // 内存载荷也不形成单个大网络包。
    match source {
        // 图片和文字都从有限内存视图逐块读取。
        Source::Blob { bytes, .. } => {
            for chunk in bytes.chunks(CHUNK_BYTES) {
                if !send(chunk)? {
                    return Ok(());
                }
            }
        }
        // 文件依清单顺序流式读取，绝不自动执行或删除源文件。
        Source::Files(batch) => {
            // 保留单个文件句柄，不同时打开整个目录。
            let mut buffer = vec![0; CHUNK_BYTES];
            // 本机绝对路径只在这个线程中使用。
            for source in batch.sources {
                // 用户复制了新内容后不再打开后续文件。
                if !shared.current(stamp) {
                    return Ok(());
                }
                // 重新检查链接与特殊文件，不能在扫描后被替换成设备。
                let metadata = std::fs::symlink_metadata(&source.path)?;
                // 文件已变化就取消，防止声明长度和实际正文不一致。
                ensure!(
                    metadata.is_file()
                        && !metadata.is_symlink()
                        && metadata.len() == source.size
                        && metadata.modified()? == source.modified,
                    "待复制文件已变化"
                );
                // 只读打开，不修改源文件。
                let mut file = File::open(&source.path)?;
                // 打开后再次检查实际句柄对应的文件。
                ensure!(
                    file.metadata()?.len() == source.size
                        && file.metadata()?.modified()? == source.modified,
                    "待复制文件已变化"
                );
                // 严格读取已声明字节数，空文件没有数据块。
                let mut remaining = source.size;
                // 每块之后都允许取消或更新版本。
                while remaining > 0 {
                    // 缓冲不大于单个协议块。
                    let count = remaining.min(CHUNK_BYTES as u64) as usize;
                    // 文件被截断会明确取消当前复制。
                    file.read_exact(&mut buffer[..count])?;
                    // 等待确认只影响此发送线程。
                    if !send(&buffer[..count])? {
                        return Ok(());
                    }
                    // 已读取的范围不再重复发送。
                    remaining -= count as u64;
                }
                // 传输期间编辑文件不能被当成稳定复制发布。
                ensure!(
                    file.metadata()?.len() == source.size
                        && file.metadata()?.modified()? == source.modified,
                    "传输期间文件已变化"
                );
            }
        }
    }
    // 只有全部正文完成才发送结束标记。
    if shared.current(stamp) {
        // 包含空文件和空文本的零字节摘要。
        output.blocking_send(ClipboardWire::End {
            stamp,
            digest: hash.finalize().into(),
        })?;
    }
    // 未收到结束标记的接收目录永远不会写系统剪贴板。
    Ok(())
}
// 接收目标只存在于一个专门 IO 线程中。
enum Target {
    // 文本和 PNG 载荷不超过各自明确上限。
    Blob {
        format: Format,
        bytes: Vec<u8>,
    },
    // 文件最多持有一个当前写句柄。
    Files {
        lease: Lease,
        paths: Vec<(PathBuf, u64)>,
        roots: Vec<PathBuf>,
        index: usize,
        written: u64,
        current: Option<File>,
    },
}
// 清单已验证，但仍只在私有随机目录内创建新项。
impl Target {
    // 元数据处理不在网络线程中运行。
    fn new(format: Format, total: u64, cache: &Arc<FileCache>) -> Result<Self> {
        // 与网络端共同验证全部相对路径和预算。
        format.validate(total)?;
        // 文件和内存内容走各自的有限存储。
        match format {
            // 内存分配在完整大小校验后进行。
            Format::Text | Format::Image { .. } => Ok(Self::Blob {
                format,
                bytes: Vec::with_capacity(total as usize),
            }),
            // 私有目录内不跟随对端提供的绝对路径。
            Format::Files(entries) => {
                // 预算不足时不创建部分文件。
                let lease = cache.reserve(total)?;
                // 系统文件剪贴板只引用复制的根项。
                let mut roots = Vec::new();
                // 正文顺序只包含普通文件。
                let mut paths = Vec::new();
                // 父目录在清单中已先于子项声明。
                for entry in entries {
                    // path 校验禁止所有目录逃逸形式。
                    let path = lease.root()?.join(&entry.path);
                    // 根项用于最终资源管理器/Finder 粘贴。
                    if !entry.path.contains('/') {
                        roots.push(path.clone());
                    }
                    // 目录和文件均不能覆盖已有路径。
                    if entry.directory {
                        std::fs::create_dir(&path)?;
                    }
                    // 空文件也需要真实创建。
                    else {
                        OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&path)?;
                        paths.push((path, entry.size));
                    }
                }
                // 租约失败或取消时自动清理所有已创建文件。
                Ok(Self::Files {
                    lease,
                    paths,
                    roots,
                    index: 0,
                    written: 0,
                    current: None,
                })
            }
        }
    }
    // 内容只写入声明的文件范围。
    fn write(&mut self, mut bytes: &[u8]) -> Result<()> {
        // 每块最多8KiB，不能触发无界同步磁盘操作。
        match self {
            // 内存容量已按总长度预留。
            Self::Blob { bytes: output, .. } => output.extend_from_slice(bytes),
            // 单块可能跨过一个小文件边界，必须按清单拆开。
            Self::Files {
                paths,
                index,
                written,
                current,
                ..
            } => {
                // 不为零字节文件分配正文。
                while !bytes.is_empty() {
                    // 跳过已创建的空文件。
                    while paths.get(*index).is_some_and(|(_, size)| *size == 0) {
                        *index += 1;
                    }
                    // 正文不能超出清单包含的普通文件。
                    let (path, size) = paths.get(*index).context("剪贴板文件正文越界")?;
                    // 一次只打开当前文件，避免耗尽句柄。
                    if current.is_none() {
                        *current = Some(OpenOptions::new().write(true).open(path)?);
                    }
                    // 每次写入只使用当前文件的剩余长度。
                    let count = (size - *written).min(bytes.len() as u64) as usize;
                    // 写入失败会让整个未完成批次清理。
                    current
                        .as_mut()
                        .context("剪贴板文件句柄不可用")?
                        .write_all(&bytes[..count])?;
                    // 将余下字节留给下一文件。
                    bytes = &bytes[count..];
                    // 已写入范围只单调增长。
                    *written += count as u64;
                    // 完整文件刷新后释放句柄。
                    if *written == *size {
                        if let Some(file) = current.take() {
                            file.sync_all()?;
                        }
                        *index += 1;
                        *written = 0;
                    }
                }
            }
        }
        // 摘要核验仍由完整接收对象负责。
        Ok(())
    }
    // 此处仅在总字节数和摘要都一致后调用。
    fn finish(self, stamp: Stamp) -> Result<Ready> {
        // 文件不经过解压或外部程序。
        match self {
            // PNG 解码在接收工作线程中执行。
            Self::Blob { format, bytes } => Ok(Ready {
                // 系统发布有独立短超时。
                created: Instant::now(),
                stamp,
                snapshot: decode_blob(&format, bytes)?,
                lease: Mutex::new(None),
            }),
            // 重新检查实际缓存清单，再交给系统线程。
            Self::Files {
                lease,
                roots,
                current,
                ..
            } => {
                ensure!(current.is_none(), "剪贴板文件尚未完成");
                // SYSTEM 助手接收的文件只授予当前已登记 Windows 用户读取。
                crate::platform::share_clipboard_files(lease.root()?)?;
                Ok(Ready {
                    // 完整文件不会在系统不可写时无限占用预留空间。
                    created: Instant::now(),
                    stamp,
                    snapshot: Snapshot::Files(FileBatch::inspect(roots)?),
                    lease: Mutex::new(Some(lease)),
                })
            }
        }
    }
}
// 一次接收只持有一个有界目标。
struct Receiving {
    stamp: Stamp,
    total: u64,
    offset: u64,
    hash: Sha256,
    target: Target,
    started: Instant,
}
// 接收线程快速处理小块，不依赖系统剪贴板是否被其他应用锁定。
fn receive_worker(
    shared: Arc<Shared>,
    events: Events,
    input: mpsc::Receiver<ClipboardWire>,
    ready: watch::Sender<Option<Arc<Ready>>>,
    controls: watch::Sender<Option<ClipboardWire>>,
    mut overflow: watch::Receiver<Option<Stamp>>,
) {
    // 新开始可直接替换旧批，Drop 清理未完成的旧文件。
    let mut receiving: Option<Receiving> = None;
    // 任何会话取消都要退出，不创建后台无人管理的文件任务。
    while !shared.stop.is_cancelled() {
        // 网络队列过载时显式作废不完整目标。
        if overflow.has_changed().unwrap_or(false)
            && let Some(stamp) = *overflow.borrow_and_update()
        {
            shared.abort(stamp);
            if receiving.as_ref().is_some_and(|value| value.stamp == stamp) {
                receiving = None;
            }
        }
        // 新本机复制或超过十五分钟都停止旧的文件接收。
        if receiving.as_ref().is_some_and(|value| {
            !shared.current(value.stamp) || value.started.elapsed() > Duration::from_secs(900)
        }) {
            // 对端及时停止发送旧文件。
            if let Some(value) = receiving.take() {
                publish_control(&controls, ClipboardWire::Abort { stamp: value.stamp });
            }
        }
        // 有界等待允许断开后一百毫秒内开始清理。
        let message = match input.recv_timeout(Duration::from_millis(100)) {
            Ok(value) => value,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        // 每个错误只影响当前复制，不传播到桌面输入。
        let stamp = message.stamp();
        // 在闭包中统一返回检查失败。
        let result = (|| -> Result<()> {
            // 数据已通过网络角色和大小校验。
            match message {
                // 只有接收端系统设置成功才报告此确认。
                ClipboardWire::Applied { stamp } => {
                    let mut state = shared.lock()?;
                    if state.latest == stamp {
                        state.peer_applied = Some(stamp);
                        state.acked = state.sent;
                        shared.changed.notify_all();
                    }
                }
                // 累计确认不访问系统剪贴板。
                ClipboardWire::Ack { stamp, offset } => shared.ack(stamp, offset)?,
                // 对端拒绝或取消可能对应两个方向中的任意一个。
                ClipboardWire::Abort { stamp } => {
                    shared.abort(stamp);
                    if receiving.as_ref().is_some_and(|value| value.stamp == stamp) {
                        receiving = None;
                    }
                }
                // 新复制先更新逻辑时钟，再分配缓存。
                ClipboardWire::Begin {
                    stamp,
                    format,
                    total,
                } => {
                    // 较旧初始快照不能覆盖控制端的较新内容。
                    if !shared.begin(stamp)? {
                        publish_control(&controls, ClipboardWire::Abort { stamp });
                        return Ok(());
                    }
                    // 先删除旧接收目标再预留新预算。
                    receiving = None;
                    // 不显示文件名或内容，只说明传输状态。
                    if matches!(format, Format::Files(_)) {
                        emit(
                            &events,
                            Event::Status("正在接收剪贴板文件，完成后即可粘贴…".into()),
                        );
                    }
                    // 新目标的全部路径和资源都受限。
                    receiving = Some(Receiving {
                        stamp,
                        total,
                        offset: 0,
                        hash: Sha256::new(),
                        target: Target::new(format, total, &events.clipboard_files)?,
                        started: Instant::now(),
                    });
                }
                // 普通内容只做有限的顺序写入。
                ClipboardWire::Chunk {
                    stamp,
                    offset,
                    bytes,
                } => {
                    // 新复制已经接管时安静丢弃旧块，不把正常冲突误报为错误。
                    if !shared.current(stamp) {
                        publish_control(&controls, ClipboardWire::Abort { stamp });
                        return Ok(());
                    }
                    // 已被替换的旧块不再写入任何文件。
                    let value = receiving
                        .as_mut()
                        .filter(|value| value.stamp == stamp && shared.current(stamp))
                        .context("剪贴板分块没有有效接收目标")?;
                    // 不允许覆盖、乱序、重复或超额正文。
                    ensure!(
                        offset == value.offset && bytes.len() as u64 <= value.total - value.offset,
                        "剪贴板分块偏移无效"
                    );
                    // 文件写入由此线程完成，不占用收帧或输入任务。
                    value.target.write(&bytes)?;
                    // 只确认确实已经接收的字节。
                    value.offset += bytes.len() as u64;
                    // 增量摘要不保存第二份文件正文。
                    value.hash.update(&bytes);
                    // 最新确认可合并，以免堆积控制消息。
                    publish_control(
                        &controls,
                        ClipboardWire::Ack {
                            stamp,
                            offset: value.offset,
                        },
                    );
                }
                // 缺失结束标记的文件永远不会发布到系统剪贴板。
                ClipboardWire::End { stamp, digest } => {
                    // 旧结束标记不能清空新复制的有效接收目标。
                    if !shared.current(stamp) {
                        publish_control(&controls, ClipboardWire::Abort { stamp });
                        return Ok(());
                    }
                    // 只能结束当前有效版本。
                    let value = receiving
                        .take()
                        .filter(|value| value.stamp == stamp && shared.current(stamp))
                        .context("剪贴板结束消息没有有效目标")?;
                    // 核对全部声明字节和完整摘要。
                    ensure!(
                        value.offset == value.total
                            && <[u8; 32]>::from(value.hash.finalize()) == digest,
                        "剪贴板内容不完整或摘要不一致"
                    );
                    // 完成后才把图片解码或文件本地路径交给系统线程。
                    ready.send_replace(Some(Arc::new(value.target.finish(stamp)?)));
                }
            }
            // 对应消息已完整处理。
            Ok(())
        })();
        // 错误只取消相关版本，继续维护桌面和后续剪贴板变化。
        if result.is_err() {
            // 中断当前发送或接收的对应版本。
            shared.abort(stamp);
            // 清理不完整目录。
            if receiving.as_ref().is_some_and(|value| value.stamp == stamp) {
                receiving = None;
            }
            // 告知对端停止继续传输。
            publish_control(&controls, ClipboardWire::Abort { stamp });
            // 固定文本不泄露用户数据。
            notice(&events);
        }
    }
}
