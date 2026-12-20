//! macOS 单实例文件锁与用户私有Unix域套接字。
use anyhow::{Context, Result};
// 使用系统本地套接字，不引入网络端口。
use std::{
    io::{Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    time::Duration,
};
// 与其他平台共享单实例激活意图。
use super::super::instance::{Wake, user_scope};
// 端点只放在当前用户私有缓存目录。
pub fn instance_paths() -> Result<(String, String)> {
    // 不依赖用户从哪个目录启动应用。
    let home = std::env::var_os("HOME").context("缺少当前用户HOME目录")?;
    // 私有目录限制其他用户访问激活套接字。
    let directory = PathBuf::from(home).join("Library/Caches/SimpleRemote");
    // 只创建应用自己的目录。
    std::fs::create_dir_all(&directory)?;
    // 套接字与锁文件仅对当前用户开放。
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
    // 测试范围与正式实例名称明确隔离。
    let name = user_scope();
    // 对包含测试后缀的完整名称取摘要，避免截断丢失隔离范围。
    use sha2::{Digest, Sha256};
    // 控制Unix套接字长度，同时保留完整名称的隔离性。
    let scope = format!("{:x}", Sha256::digest(name.as_bytes()));
    // 96位前缀足以区分本机范围，并为用户目录预留路径空间。
    let scope = &scope[..24];
    // 文件锁路径与套接字都固定在私有目录。
    Ok((
        directory
            .join(format!("{scope}.lock"))
            .to_string_lossy()
            .into_owned(),
        directory
            .join(format!("{scope}.sock"))
            .to_string_lossy()
            .into_owned(),
    ))
}
// 重复启动发送打开窗口请求后立即退出。
pub fn notify_instance(endpoint: &str) -> Result<()> {
    // 首次监听就绪等待最多三秒。
    for _ in 0..100 {
        // 连接只可能到当前用户的私有本地路径。
        if let Ok(mut stream) = UnixStream::connect(endpoint) {
            // 固定激活协议不传送其他命令。
            stream.write_all(&[1])?;
            // 不再创建第二个应用窗口。
            return Ok(());
        }
        // 短暂等待主实例完成初始化。
        std::thread::sleep(Duration::from_millis(30));
    }
    // 不因激活暂时失败绕过单实例锁。
    anyhow::bail!("客户端已运行，但暂时无法唤起主界面")
}
// 只有拿到文件锁后才清理上一次退出留下的套接字。
pub fn listen_instance(endpoint: String, wake: Wake) -> Result<()> {
    // 删除的仅是当前应用已持锁的确切套接字路径。
    if std::path::Path::new(&endpoint).exists() {
        std::fs::remove_file(&endpoint)?;
    }
    // 原生监听建立失败时不创建不可激活的UI。
    let listener = UnixListener::bind(&endpoint)?;
    // 套接字本身也只开放给当前用户。
    std::fs::set_permissions(&endpoint, std::fs::Permissions::from_mode(0o600))?;
    // 非阻塞轮询让退出时可以及时回收端点。
    listener.set_nonblocking(true)?;
    // 原生本地监听由独立线程维护。
    std::thread::spawn(move || {
        // 只处理当前主实例的生命周期。
        while !wake.stop.is_cancelled() {
            // 每个激活请求最多读取一个字节。
            match listener.accept() {
                // 当前用户发来的连接有明确读取超时。
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut byte = [0];
                    if stream.read_exact(&mut byte).is_ok() && byte == [1] {
                        wake.activate();
                    }
                }
                // 没有请求时低频检查退出信号。
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                // 未知监听错误直接释放当前端点。
                Err(_) => break,
            }
        }
        // 退出时仅删除自己创建的确切套接字文件。
        let _ = std::fs::remove_file(endpoint);
    });
    // 监听已创建，主界面可以继续初始化。
    Ok(())
}
