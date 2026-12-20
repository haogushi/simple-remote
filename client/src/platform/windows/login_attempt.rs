//! 自动登录提交采用持久原子闸门，网络重连或进程重启不能再次提交失败密码。
use anyhow::Result;
// 闸门只接收受保护后台目录内的固定路径，不存储密码或哈希。
use std::path::Path;
// 在密码进入系统字段前占用机会，创建失败必须保持关闭。
pub(super) fn claim(path: &Path) -> Result<()> {
    // create_new 是跨进程的原子操作，不能用 exists 后普通创建替代。
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    // 崩溃后也需要保留提交记录，不能只在进程内存里防重。
    file.sync_all()?;
    Ok(())
}
// 调用者只在实际解锁或管理员修改配置后重置。
pub(super) fn reset(path: &Path) -> Result<()> {
    // 不存在属于正常初始状态，其余失败不能被当作重置成功。
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
// 只在私有临时目录模拟跨线程、跨实例重连，不触碰实际服务标记。
#[cfg(test)]
mod tests {
    // 闸门的文件本身不携带秘密。
    use super::*;
    // 即使多个实例同时开始，整个失败周期也只授予一次提交。
    #[test]
    fn reconnect_and_restart_cannot_repeat_until_explicit_reset() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("attempt.lock");
        let granted = std::thread::scope(|scope| -> Result<usize> {
            // 模拟四个连接实例同时经过密码提交边界。
            let tasks: Vec<_> = (0..4)
                .map(|_| scope.spawn(|| claim(&path).is_ok()))
                .collect();
            let mut granted = 0;
            // 每个线程结果都检查，不丢弃 panic 或未完成实例。
            for task in tasks {
                if task
                    .join()
                    .map_err(|_| anyhow::anyhow!("合成登录任务异常退出"))?
                {
                    granted += 1;
                }
            }
            Ok(granted)
        })?;
        assert_eq!(granted, 1);
        ensure_restart_blocked(&path)?;
        reset(&path)?;
        claim(&path)?;
        assert!(claim(&path).is_err());
        Ok(())
    }
    // 模拟没有进程内状态的新实例，现有标记仍须阻止提交。
    fn ensure_restart_blocked(path: &Path) -> Result<()> {
        assert!(claim(path).is_err());
        assert!(std::fs::read(path)?.is_empty());
        Ok(())
    }
}
