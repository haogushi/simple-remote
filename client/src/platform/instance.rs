//! 全进程单实例锁与唤醒通道，绑定当前用户而不是可执行文件路径。
use anyhow::{Context, Result};
// UI只在主线程处理激活，监听线程只投递事件。
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, SyncSender},
};
// 监听任务在应用退出时同步取消。
use tokio_util::sync::CancellationToken;

// 平台监听线程持有可克隆的轻量唤醒端。
#[derive(Clone)]
pub struct Wake {
    // 只需要保存少量重复启动通知。
    sender: SyncSender<()>,
    // 初始窗口尚未创建时暂存激活请求。
    context: Arc<Mutex<Option<eframe::egui::Context>>>,
    // 监听线程和原生锁生命周期一致。
    pub stop: CancellationToken,
}
// 本地激活只影响窗口可见性，不传递任何远控凭据。
impl Wake {
    // 已存在进程收到通知后唤醒UI事件循环。
    pub fn activate(&self) {
        // 重复点击只需唤醒一次，队列不会无限扩张。
        let _ = self.sender.try_send(());
        // 原生上下文尚未就绪时，后续首帧会处理队列。
        if let Ok(context) = self.context.lock()
            && let Some(context) = context.as_ref()
        {
            context.request_repaint();
        }
    }
}
// 主实例持有系统锁，直到所有窗口和后台任务退出。
pub struct Instance {
    // 锁名与安装目录无关，防止通过复制EXE启动多个客户端。
    _lock: single_instance::SingleInstance,
    // 激活操作由UI线程顺序处理。
    receiver: Receiver<()>,
    // 应用创建窗口后绑定线程安全唤醒上下文。
    wake: Wake,
}
// 首实例与重复启动共用同一入口。
impl Instance {
    // 重复启动只通知旧实例，返回None让新进程立即退出。
    pub fn acquire() -> Result<Option<Self>> {
        // 平台提供当前用户范围内的系统锁和本地IPC端点。
        let (lock_name, endpoint) = super::instance_paths()?;
        // 真正系统锁在任何图形初始化之前获取。
        let lock =
            single_instance::SingleInstance::new(&lock_name).context("无法创建客户端单实例锁")?;
        // 已运行时不再加载软件渲染器或打开网络连接。
        if !lock.is_single() {
            // 平台通过只接受本机的IPC唤起已有实例。
            super::notify_instance(&endpoint)?;
            // 主函数会直接正常返回。
            return Ok(None);
        }
        // 主窗口创建期间也保存重复启动请求。
        let (sender, receiver) = mpsc::sync_channel(8);
        // 唤醒上下文在第一次UI创建后补齐。
        let wake = Wake {
            sender,
            context: Arc::new(Mutex::new(None)),
            stop: CancellationToken::new(),
        };
        // 监听入口只有在确认拥有系统锁后才创建。
        super::listen_instance(endpoint, wake.clone())?;
        // 保留系统锁直至整个运行结束。
        Ok(Some(Self {
            _lock: lock,
            receiver,
            wake,
        }))
    }
    // 图形初始化完成后补齐唤醒上下文。
    pub fn bind(&self, context: &eframe::egui::Context) {
        // 锁只用于保存一个句柄，不执行异步操作。
        if let Ok(mut slot) = self.wake.context.lock() {
            *slot = Some(context.clone());
        }
    }
    // 一帧合并处理多个重复点击。
    pub fn take_activation(&self) -> bool {
        // 消息只表示打开窗口，不携带外部命令。
        let mut received = false;
        // 队列最多八个事件。
        while self.receiver.try_recv().is_ok() {
            received = true;
        }
        // 由UI统一恢复根窗口。
        received
    }
}
// 停止监听，避免退出后留下仅占用IPC的线程。
impl Drop for Instance {
    // 主实例关闭时取消当前监听任务。
    fn drop(&mut self) {
        self.wake.stop.cancel();
    }
}
// 用户身份只用于命名，不作为远控认证凭据。
pub fn user_scope() -> String {
    // 跨目录启动仍对应同一个用户范围。
    let identity = format!(
        "{}:{}:{}",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default(),
        std::env::var("USER").unwrap_or_default()
    );
    // 摘要避免系统名字中的路径或分隔符进入端点名。
    use sha2::{Digest, Sha256};
    // 生产实例名称稳定，不依赖工作目录。
    let name = format!("simple-remote-{:x}", Sha256::digest(identity.as_bytes()));
    // 仅开发构建允许隔离自动测试，不影响正式客户端单实例约束。
    #[cfg(debug_assertions)]
    // 自动测试不能唤起或关闭用户当前正在运行的实例。
    let name = if let Ok(scope) = std::env::var("SIMPLE_REMOTE_INSTANCE_TEST_SCOPE") {
        // 名称仅接受短ASCII测试标记。
        if !scope.is_empty()
            && scope.len() <= 32
            && scope
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            format!("{name}{scope}")
        } else {
            name
        }
    } else {
        name
    };
    // 输出只用于本地互斥和激活通道。
    name
}
