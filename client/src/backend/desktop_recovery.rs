//! 桌面切换期间有界重建资源；不会等待解码或阻塞网络和输入的其他方向。
use anyhow::{Context, Result};
// 单调时钟允许用模拟时间测试重试边界。
use std::time::{Duration, Instant};
// 原生句柄只存于所属工作线程，不跨线程共享。
pub(super) struct Recovery<T> {
    // 失败后立即销毁旧对象，不能对已失效的显示句柄无限重试。
    value: Option<T>,
    // 连续失败的总时长有明确上限。
    failed_at: Option<Instant>,
    // 失败重试保持低频，不以30fps反复枚举显示器。
    next: Instant,
    // Windows允许桌面切换恢复，其他平台保留原有权限失败语义。
    limit: Duration,
}
impl<T> Recovery<T> {
    // 资源只能由认证后的工作线程创建。
    pub fn new(now: Instant, limit: Duration) -> Self {
        Self {
            value: None,
            failed_at: None,
            next: now,
            limit,
        }
    }
    // None 表示暂时等待桌面恢复，现有网络心跳和输入读取仍继续。
    pub fn poll<R>(
        &mut self,
        now: Instant,
        open: impl FnOnce() -> Result<T>,
        use_value: impl FnOnce(&mut T) -> Result<R>,
    ) -> Result<Option<R>> {
        if now < self.next {
            return Ok(None);
        }
        let result = (|| {
            if self.value.is_none() {
                self.value = Some(open()?);
            }
            use_value(
                self.value
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("桌面资源未初始化"))?,
            )
        })();
        match result {
            Ok(value) => {
                self.failed_at = None;
                Ok(Some(value))
            }
            Err(error) => {
                // 先丢弃失效原生资源和按键状态，后续重新枚举。
                self.value = None;
                let failed = *self.failed_at.get_or_insert(now);
                if now.duration_since(failed) >= self.limit {
                    return Err(error).context("桌面暂不可用且恢复超时，请检查登录会话或显示输出");
                }
                self.next = now + Duration::from_millis(250);
                Ok(None)
            }
        }
    }
    // 只对初始化和桌面刷新执行恢复；注入失败必须立即返回，不能静默重放点击或文本。
    pub fn execute<R>(
        &mut self,
        now: Instant,
        open: impl FnOnce() -> Result<T>,
        refresh: impl FnOnce(&mut T) -> Result<()>,
        apply: impl FnOnce(&mut T) -> Result<R>,
    ) -> Result<Option<R>> {
        let result = self.poll(now, open, |value| {
            refresh(value)?;
            // 内层错误是已经开始执行的输入，不属于可重试的显示资源错误。
            Ok(apply(value))
        })?;
        match result {
            Some(Err(error)) => {
                // 销毁输入对象会立即释放已按下的键，不能等待下一次空闲检查。
                self.value = None;
                Err(error).context("远程输入执行失败，本批操作未重放")
            }
            Some(Ok(value)) => Ok(Some(value)),
            None => Ok(None),
        }
    }
}
// 只测试恢复状态与资源释放，不访问真实显示器或键盘。
#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    // 有显示画面时，原生注入拒绝也必须立即失败；空闲刷新不能抹掉失败并永久丢弃输入。
    #[test]
    fn input_injection_failure_is_terminal_and_releases_keys() -> Result<()> {
        struct Input(Rc<Cell<u32>>);
        impl Drop for Input {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let start = Instant::now();
        let mut recovery = Recovery::new(start, Duration::from_secs(30));
        let result: Result<Option<()>> = recovery.execute(
            start,
            || Ok(Input(drops.clone())),
            |_| Ok(()),
            |_| anyhow::bail!("合成系统输入拒绝"),
        );
        assert!(result.is_err());
        assert_eq!(drops.get(), 1);
        assert!(
            format!(
                "{:#}",
                result
                    .err()
                    .ok_or_else(|| anyhow::anyhow!("应返回输入错误"))?
            )
            .contains("合成系统输入拒绝")
        );
        Ok(())
    }
    // 失效资源必须先释放；有界退避后用新对象恢复，并重新计算下一次故障时限。
    #[test]
    fn rebuilds_resources_and_bounds_continuous_failure() -> Result<()> {
        struct Resource(Rc<Cell<u32>>);
        impl Drop for Resource {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let start = Instant::now();
        let mut recovery = Recovery::new(start, Duration::from_secs(2));
        assert_eq!(
            recovery.poll(
                start,
                || Ok(Resource(drops.clone())),
                |_| -> Result<u8> { anyhow::bail!("切换中") }
            )?,
            None
        );
        assert_eq!(drops.get(), 1);
        assert_eq!(
            recovery.poll(
                start + Duration::from_millis(100),
                || -> Result<Resource> { anyhow::bail!("不应提前尝试") },
                |_| Ok(7)
            )?,
            None
        );
        assert_eq!(
            recovery.poll(
                start + Duration::from_millis(250),
                || Ok(Resource(drops.clone())),
                |_| Ok(7)
            )?,
            Some(7)
        );
        assert_eq!(
            recovery.poll(
                start + Duration::from_secs(3),
                || Ok(Resource(drops.clone())),
                |_| -> Result<u8> { anyhow::bail!("第二次切换") }
            )?,
            None
        );
        assert!(
            recovery
                .poll(
                    start + Duration::from_secs(5),
                    || -> Result<Resource> { anyhow::bail!("无显示输出") },
                    |_| Ok(0)
                )
                .is_err()
        );
        assert_eq!(drops.get(), 2);
        Ok(())
    }
}
