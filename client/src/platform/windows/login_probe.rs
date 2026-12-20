//! 每次登录探测使用独立原生线程，重新绑定输入桌面；取消不提前释放卡住线程的额度。
use anyhow::{Result, ensure};
// 上下文跨探测共享，但 COM、桌面和 UIA 元素只能在各自线程中创建和销毁。
use std::{sync::Arc, time::Instant};
// 许可必须随真实工作线程退出释放，不能仅随外层异步等待取消。
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot};
// 取消令牌供原生调用边界复查，析构自动撤销后续提交资格。
use tokio_util::sync::{CancellationToken, DropGuard};
// 一个认证流程串行执行探测，任何卡住的旧探测会占据全局唯一额度。
pub(super) struct Runner<T> {
    // 共享数据不得包含可跨线程使用的原生句柄。
    context: Arc<T>,
    // 线程额外持有同一许可，外层超时不能开启另一个卡住线程。
    permit: Arc<OwnedSemaphorePermit>,
    // 同一次认证不能在超时后继续输入凭据。
    cancel: CancellationToken,
    // 所有探测共用总截止时间，不能每次重试重新计时。
    deadline: Instant,
    // 外层 future 被丢弃时立即撤销认证后的操作。
    _guard: DropGuard,
}
impl<T: Send + Sync + 'static> Runner<T> {
    // 不等待并发额度，旧原生操作卡住时明确停止自动登录。
    pub(super) fn new(context: T, slot: Arc<Semaphore>, deadline: Instant) -> Result<Self> {
        ensure!(Instant::now() < deadline, "Windows 登录探测已超时");
        let permit = Arc::new(
            slot.try_acquire_owned()
                .map_err(|_| anyhow::anyhow!("上次 Windows 登录探测尚未退出"))?,
        );
        let cancel = CancellationToken::new();
        Ok(Self {
            context: Arc::new(context),
            permit,
            deadline,
            _guard: cancel.clone().drop_guard(),
            cancel,
        })
    }
    // 可变借用保证调用方不能在同一个流程中并发启动两个探测。
    pub(super) async fn probe<R: Send + 'static>(
        &mut self,
        work: impl FnOnce(&T, &CancellationToken, Instant) -> R + Send + 'static,
    ) -> Result<R> {
        ensure!(
            !self.cancel.is_cancelled() && Instant::now() < self.deadline,
            "Windows 登录探测已取消或超时"
        );
        let context = self.context.clone();
        let permit = self.permit.clone();
        let cancel = self.cancel.clone();
        let deadline = self.deadline;
        let (sender, receiver) = oneshot::channel();
        // 即使调用方只取消本次 probe 而仍保留 Runner，也必须撤销本流程，禁止继续创建线程。
        let cancel_on_drop = self.cancel.clone().drop_guard();
        // 新线程避免把已经创建 COM 窗口的旧线程再次 SetThreadDesktop。
        std::thread::Builder::new()
            .name("windows-login-probe".into())
            .spawn(move || {
                let _permit = permit;
                // 闭包返回时原生对象已经析构，之后才通知异步调用方进行下一次探测。
                let result = work(&context, &cancel, deadline);
                let _ = sender.send(result);
            })?;
        // 超时不 Join 卡住线程，许可留在线程内；调用方随即退出并触发取消守卫。
        let result = tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), receiver)
            .await
            .map_err(|_| anyhow::anyhow!("Windows 登录探测等待超时"))??;
        // 只有原生闭包完整结束才允许下一轮探测；错误或取消均由守卫使整个流程失效。
        cancel_on_drop.disarm();
        Ok(result)
    }
}
// 自动环境仅使用合成闭包测试线程、超时和取消，不调用 Windows 桌面。
#[cfg(test)]
mod tests {
    // 每个测试使用私有信号量，不与用户进程或真实被控实例共享。
    use super::*;
    use std::{cell::Cell, time::Duration};
    // TLS 模拟必须每次重新绑定的线程桌面状态。
    thread_local! { static BOUND: Cell<bool> = const { Cell::new(false) }; }
    // 第二次探测不能复用第一次线程的桌面或 COM 状态。
    #[tokio::test]
    async fn every_probe_starts_with_a_fresh_thread() -> Result<()> {
        let slot = Arc::new(Semaphore::new(1));
        let mut runner = Runner::new((), slot, Instant::now() + Duration::from_secs(2))?;
        for _ in 0..3 {
            assert!(
                !runner
                    .probe(|_, _, _| BOUND.with(|value| value.replace(true)))
                    .await?
            );
        }
        Ok(())
    }
    // 取消异步连接后，仍卡住的原生线程必须阻止其他连接增加线程数量。
    #[tokio::test]
    async fn cancelled_probe_holds_slot_until_native_work_exits() -> Result<()> {
        let slot = Arc::new(Semaphore::new(1));
        let (started, waiting) = oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let (observed, observed_cancel) = oneshot::channel();
        let mut runner = Runner::new((), slot.clone(), Instant::now() + Duration::from_secs(3))?;
        let task = tokio::spawn(async move {
            runner
                .probe(move |_, cancel, _| {
                    let _ = started.send(());
                    let _ = blocked.recv();
                    let _ = observed.send(cancel.is_cancelled());
                })
                .await
        });
        waiting.await?;
        task.abort();
        assert!(task.await.is_err_and(|error| error.is_cancelled()));
        assert!(Runner::new((), slot.clone(), Instant::now() + Duration::from_secs(1)).is_err());
        release.send(())?;
        assert!(observed_cancel.await?);
        tokio::time::timeout(Duration::from_secs(1), async {
            while slot.available_permits() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        assert_eq!(slot.available_permits(), 1);
        Ok(())
    }
    // 一个认证流程的总预算不能因再次探测而延长。
    #[tokio::test]
    async fn expired_deadline_starts_no_additional_work() {
        let slot = Arc::new(Semaphore::new(1));
        assert!(Runner::new((), slot.clone(), Instant::now() - Duration::from_millis(1)).is_err());
        assert_eq!(slot.available_permits(), 1);
    }
    // 仅取消探测 future 时，仍在作用域内的 Runner 也不能再启动原生工作。
    #[tokio::test]
    async fn cancelling_one_probe_invalidates_the_remaining_runner() -> Result<()> {
        let slot = Arc::new(Semaphore::new(1));
        let (started, waiting) = oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        let (observed, observed_cancel) = oneshot::channel();
        let mut runner = Runner::new((), slot.clone(), Instant::now() + Duration::from_secs(3))?;
        let mut pending = Box::pin(runner.probe(move |_, cancel, _| {
            let _ = started.send(());
            let _ = blocked.recv();
            let _ = observed.send(cancel.is_cancelled());
        }));
        tokio::select! {
            result = &mut pending => { result?; anyhow::bail!("合成探测不应提前结束"); }
            result = waiting => { result?; }
        }
        drop(pending);
        assert!(runner.probe(|_, _, _| ()).await.is_err());
        release.send(())?;
        assert!(observed_cancel.await?);
        drop(runner);
        tokio::time::timeout(Duration::from_secs(1), async {
            while slot.available_permits() == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        Ok(())
    }
}
