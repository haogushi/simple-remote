//! 输入诊断只记录计数和固定状态，绝不记录坐标、按键、文本、剪贴板或凭据。
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
// 一个进程最多各有一条控制和被控会话，两个方向分别保留固定大小的计数。
pub(crate) static CONTROLLER: Trace = Trace::new();
pub(crate) static HOST: Trace = Trace::new();
// 计数没有队列，不会随运行时间分配内存。
pub(crate) struct Trace {
    // 开始认证后的会话才允许创建日志。
    started: AtomicBool,
    // 断开后保留最后计数，便于分辨未发送与未执行。
    active: AtomicBool,
    // 启动时间只用于辨别旧日志，不含设备或账号身份。
    since: AtomicU64,
    // UI采集、网络发送、网络收到、系统执行、失败次数各自独立。
    collected: AtomicU64,
    sent: AtomicU64,
    received: AtomicU64,
    applied: AtomicU64,
    failed: AtomicU64,
    // 位标记仅保存原始焦点、原生焦点、菜单屏蔽和桌面是否就绪。
    gate: AtomicU8,
}
// 会话提前返回也会明确标记诊断已结束，不改变网络取消语义。
pub(crate) struct Session(&'static Trace);
impl Drop for Session {
    fn drop(&mut self) {
        self.0.active.store(false, Ordering::Relaxed);
    }
}
impl Trace {
    // 所有字段都是固定大小原子量，不持有系统桌面或用户内容。
    const fn new() -> Self {
        Self {
            started: AtomicBool::new(false),
            active: AtomicBool::new(false),
            since: AtomicU64::new(0),
            collected: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            received: AtomicU64::new(0),
            applied: AtomicU64::new(0),
            failed: AtomicU64::new(0),
            gate: AtomicU8::new(0),
        }
    }
    // 仅在设备认证后调用；新会话不沿用旧会话的输入数量。
    pub fn start(&'static self) -> Session {
        for count in [
            &self.collected,
            &self.sent,
            &self.received,
            &self.applied,
            &self.failed,
        ] {
            count.store(0, Ordering::Relaxed);
        }
        self.gate.store(0, Ordering::Relaxed);
        self.since.store(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            Ordering::Relaxed,
        );
        self.started.store(true, Ordering::Relaxed);
        self.active.store(true, Ordering::Relaxed);
        // 自动测试不创建真实程序旁日志，也不启动跨用例的持久任务。
        #[cfg(not(test))]
        start_recorder();
        Session(self)
    }
    // UI逐帧更新焦点和屏蔽原因，值中没有事件正文。
    pub fn collect(&self, count: usize, raw_focus: bool, window_focus: bool, blocked: bool) {
        self.collected.fetch_add(count as u64, Ordering::Relaxed);
        self.gate.store(
            u8::from(raw_focus) | (u8::from(window_focus) << 1) | (u8::from(blocked) << 2),
            Ordering::Relaxed,
        );
    }
    // 只有完整写入加密连接后才增加发送计数。
    pub fn sent(&self, count: usize) {
        self.sent.fetch_add(count as u64, Ordering::Relaxed);
    }
    // 只有完整解密和校验后才增加入站计数。
    pub fn received(&self, count: usize) {
        self.received.fetch_add(count as u64, Ordering::Relaxed);
    }
    // 只有系统输入方法返回成功后才计入执行数量，不代表目标应用已响应。
    pub fn applied(&self) {
        self.applied.fetch_add(1, Ordering::Relaxed);
    }
    // 明确区分桌面恢复等待与原生调用拒绝。
    pub fn ready(&self, ready: bool) {
        self.gate.store(u8::from(ready), Ordering::Relaxed);
    }
    // 错误只增加次数，真实原因走已有脱敏会话失败摘要。
    pub fn failed(&self) {
        self.failed.fetch_add(1, Ordering::Relaxed);
    }
    // 固定格式方便比较Mac发送与Windows收到，不能写入输入正文。
    #[cfg(not(test))]
    fn snapshot(&self, controller: bool) -> Option<String> {
        self.started.load(Ordering::Relaxed).then(|| {
            let gate = self.gate.load(Ordering::Relaxed);
            let state = if controller {
                format!(
                    "原始焦点={}\n窗口焦点={}\n菜单或重连屏蔽={}\n",
                    gate & 1 != 0,
                    gate & 2 != 0,
                    gate & 4 != 0
                )
            } else {
                format!("输入桌面就绪={}\n", gate & 1 != 0)
            };
            format!(
                "会话开始时间戳={}\n会话活动={}\n采集={}\n发送={}\n收到={}\n系统调用成功={}\n失败={}\n{state}",
                self.since.load(Ordering::Relaxed),
                self.active.load(Ordering::Relaxed),
                self.collected.load(Ordering::Relaxed),
                self.sent.load(Ordering::Relaxed),
                self.received.load(Ordering::Relaxed),
                self.applied.load(Ordering::Relaxed),
                self.failed.load(Ordering::Relaxed)
            )
        })
    }
}
// 整个进程只有一个日志任务，网络和原生输入线程都不执行文件IO。
#[cfg(not(test))]
fn start_recorder() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    tokio::spawn(async {
        // 不变的快照不重复写盘，两个文件始终最多各保留一份最新状态。
        let mut previous = [None, None];
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            let current = [CONTROLLER.snapshot(true), HOST.snapshot(false)];
            if current == previous {
                continue;
            }
            previous = current.clone();
            // 每轮等待唯一阻塞写入退出，不因快速重连增加日志工作线程。
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(base) = simple_remote_core::config::executable_dir() {
                    for (name, state) in ["controller-input-state.log", "host-input-state.log"]
                        .into_iter()
                        .zip(current)
                    {
                        if let Some(state) = state {
                            let _ = std::fs::write(base.join(name), state);
                        }
                    }
                }
            })
            .await;
        }
    });
}
