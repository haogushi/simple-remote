//! Windows 单实例使用系统互斥锁与拒绝远程客户端的命名管道。
use anyhow::{Context, Result};
// 本地管道读写不需要监听任何网络端口。
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, ServerOptions},
};
// 通知协议只有一个固定字节，不能执行任意命令。
use super::super::instance::{Wake, user_scope};

// 互斥锁与管道都绑定当前会话用户。
pub fn instance_paths() -> Result<(String, String)> {
    // 稳定命名不会因EXE重命名或移动目录改变。
    let name = user_scope();
    // Local命名空间隔离其他Windows登录会话。
    Ok((format!("Local\\{name}"), format!("\\\\.\\pipe\\{name}")))
}
// 重复启动等待首实例就绪并提交打开窗口请求。
pub fn notify_instance(endpoint: &str) -> Result<()> {
    // 原生激活在图形初始化前执行，耗时有界。
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // 不创建第二个原生窗口。
    runtime.block_on(async {
        // 首次启动时监听线程可能仍在初始化。
        for _ in 0..100 {
            // 只连接确定的本地管道。
            if let Ok(mut pipe) = ClientOptions::new().open(endpoint) {
                // 主实例先返回自己的PID，由用户此次启动授予前台激活权限。
                let process =
                    tokio::time::timeout(std::time::Duration::from_secs(2), pipe.read_u32_le())
                        .await??;
                // 只授权确定的已有主实例，不放开其他进程前台权限。
                let _ = winsafe::AllowSetForegroundWindow(Some(process));
                // 固定激活字节不包含任何秘密。
                pipe.write_all(&[1]).await?;
                // 通知后立即退出新进程。
                return Ok(());
            }
            // 最多等待三秒，不无限增加实例。
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        // 明确显示已有进程没有就绪，不绕过锁另开实例。
        anyhow::bail!("客户端已运行，但尚未能唤起主界面，请稍后再试")
    })
}
// 只在持有互斥锁的主实例中建立监听。
pub fn listen_instance(endpoint: String, wake: Wake) -> Result<()> {
    // 创建结果同步返回，避免静默运行无法唤起的主实例。
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    // 管道监听不占用UI事件循环。
    std::thread::spawn(move || {
        // 专属运行时只处理小型本地激活请求。
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = ready_tx.send(Err(error.to_string()));
                return;
            }
        };
        // 监听取消时由作用域释放原生管道句柄。
        runtime.block_on(async move {
            // 首实例标志防止同名管道被其他进程抢占。
            let mut server = match ServerOptions::new().first_pipe_instance(true).reject_remote_clients(true).max_instances(2).create(&endpoint) { Ok(server) => server, Err(error) => { let _ = ready_tx.send(Err(error.to_string())); return; } };
            // 主实例只有确认管道可用后才继续创建窗口。
            let _ = ready_tx.send(Ok(()));
            // 保持一个等待实例，同时处理当前短请求。
            loop {
                // 退出立即取消等待。
                tokio::select! { _ = wake.stop.cancelled() => break, connected = server.connect() => if connected.is_err() { break; } }
                // 预创建下一实例，避免连续双击时出现监听空隙。
                let next = match ServerOptions::new().reject_remote_clients(true).max_instances(2).create(&endpoint) { Ok(server) => server, Err(_) => break };
                // 新进程拿到PID后可按Windows规则授权已有窗口置前。
                if server.write_u32_le(std::process::id()).await.is_err() { server = next; continue; }
                // 不让未提交字节的客户端无限占用管道。
                let mut command = [0u8; 1];
                // 激活协议只接受固定字节。
                if let Ok(Ok(_)) = tokio::time::timeout(std::time::Duration::from_secs(2), server.read_exact(&mut command)).await && command == [1] { wake.activate(); }
                // 当前句柄释放后等待下一个本地客户端。
                server = next;
            }
        });
    });
    // 等待时间明确，失败时不遗留一个不可激活的UI。
    ready_rx
        .recv_timeout(std::time::Duration::from_secs(3))
        .context("单实例管道创建超时")?
        .map_err(anyhow::Error::msg)
}
