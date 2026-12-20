// 声明独立模块，保持职责与平台边界。
mod main_view;
// 历史设备下拉与手动输入共享一行。
mod device_input;
// 账户入口固定在主窗口右上角。
mod account_header;
// 品牌图标集中加载，避免平台资源引用散落在各个视图。
mod brand;
// 关闭隐藏与托盘恢复在统一生命周期模块处理。
mod desktop_lifecycle;
// 自定义标题栏的拖拽和窗口控制统一维护。
mod chrome;
// 全屏顶栏独立管理真实悬停区域与延迟隐藏。
mod fullscreen_bar;
// 登录弹窗独立维护表单、提交状态和错误反馈。
mod login_dialog;
// 声明独立模块，保持职责与平台边界。
mod remote_view;
// 本地等比缩放独立于传输分辨率和全屏窗口状态。
mod remote_scale;
// 剪贴板快捷键不能被本机界面框架吞掉。
mod clipboard_keys;
// 按当前原生视口焦点收集远控输入，不依赖可能迟到的窗口焦点事件。
mod input_focus;
// 集中维护黑金主题，避免颜色散落在各个视图。
mod theme;
// 极简原生界面入口：初始化、后台事件和帧纹理生命周期。
use crate::{
    // 声明或赋值客户端状态所需的明确状态。
    backend::{self, Command, Event, Inputs, LatestFrame},
    // 声明或赋值客户端状态所需的明确状态。
    storage::Storage,
    // 结束当前客户端状态分支或调用。
};
// 引入客户端状态所需的明确依赖。
use anyhow::{Context, Result};
// 引入客户端状态所需的明确依赖。
use eframe::egui;
// 引入客户端状态所需的明确依赖。
use simple_remote_core::{
    // 声明或赋值客户端状态所需的明确状态。
    config::{self, ClientConfig},
    // 声明或赋值客户端状态所需的明确状态。
    protocol::Input,
    // 结束当前客户端状态分支或调用。
};
// 引入客户端状态所需的明确依赖。
use std::sync::{Arc, Mutex, mpsc};

// 定义客户端状态的数据结构与状态边界。
struct App {
    // 进程级锁必须随UI持续持有，重复启动仅投递激活事件。
    instance: Option<crate::platform::instance::Instance>,
    // 原生托盘必须保持存活，才能在隐藏主窗口后恢复应用。
    tray: Option<crate::platform::Tray>,
    // 托盘退出操作区别于关闭按钮的隐藏请求。
    quitting: bool,
    // 主界面品牌图与程序图标使用相同资源。
    brand: Option<egui::TextureHandle>,
    // 声明或赋值客户端状态所需的明确状态。
    config: Option<ClientConfig>,
    // 声明或赋值客户端状态所需的明确状态。
    storage: Option<Storage>,
    // 把操作投递给有界后台通道。
    sender: Option<tokio::sync::mpsc::Sender<Command>>,
    // 按顺序读取后台状态或会话通知。
    receiver: mpsc::Receiver<Event>,
    // 声明或赋值客户端状态所需的明确状态。
    latest: LatestFrame,
    // 处理已授权的键鼠输入或界面输入状态。
    inputs: Inputs,
    // 密码只在当前认证或系统凭据边界内使用。
    host_password: String,
    // 密码只在当前认证或系统凭据边界内使用。
    show_password: bool,
    // 声明或赋值客户端状态所需的明确状态。
    username: String,
    // 密码只在当前认证或系统凭据边界内使用。
    login_password: String,
    // 声明或赋值客户端状态所需的明确状态。
    logged_in: bool,
    // 声明或赋值客户端状态所需的明确状态。
    logging_in: bool,
    // 只有点击主界面登录按钮后才显示账号密码表单。
    login_open: bool,
    // 认证失败原因留在弹窗中，便于用户修改后重试。
    login_error: String,
    // 每次打开弹窗时只自动设置一次输入焦点。
    login_focus: bool,
    // 声明或赋值客户端状态所需的明确状态。
    device: String,
    // 密码只在当前认证或系统凭据边界内使用。
    password: String,
    // 声明或赋值客户端状态所需的明确状态。
    status: String,
    // 声明或赋值客户端状态所需的明确状态。
    host_status: String,
    // 声明或赋值客户端状态所需的明确状态。
    connecting: bool,
    // 声明或赋值客户端状态所需的明确状态。
    remote_open: bool,
    // 复用远端画面纹理以避免积压。
    texture: Option<egui::TextureHandle>,
    // 声明或赋值客户端状态所需的明确状态。
    remote_device: String,
    // 声明或赋值客户端状态所需的明确状态。
    direct: bool,
    // 声明或赋值客户端状态所需的明确状态。
    modifiers: egui::Modifiers,
    // 意外断线时保持远控窗口并显示有限重连状态。
    reconnecting: Option<String>,
    // 传输画面尺寸不影响远端系统显示模式。
    stream_size: (u32, u32),
    // 显示倍率只通过连接 tab 的右键菜单调整。
    remote_scale: remote_scale::RemoteScale,
    // 全屏浮动标题栏的悬停状态。
    remote_bar: fullscreen_bar::FullscreenBar,
    // 右键菜单展开时保持全屏标题栏可见。
    remote_menu_open: bool,
    // 真实FPS、业务RTT、采集编码和解码耗时。
    remote_stats: Option<(u32, u32, u32, u32)>,
    // 焦点离开画面时及时释放远端仍按住的普通键。
    remote_keys: std::collections::HashSet<String>,
    // 文件粘贴在没有文本 Paste 事件时通过 V 释放补发。
    remote_clipboard_keys: clipboard_keys::ClipboardKeys,
    // 右键菜单和标题栏不应让远端鼠标按钮卡住。
    remote_buttons: [bool; 3],
    // 用户明确结束后不接受旧工作线程迟到的成功或重连通知。
    connection_requested: bool,
    // 结束当前客户端状态分支或调用。
}
// 实现 run，封装客户端状态的当前操作。
pub fn run() -> Result<()> {
    // 重复启动在加载图形和网络之前就正常退出。
    let Some(instance) = crate::platform::instance::Instance::acquire()? else {
        return Ok(());
    };
    // 图形运行库在 wgpu 实例创建前加载，保持至事件循环完整退出。
    let _renderer_runtime = crate::platform::prepare_renderer()?;
    // 图标在创建原生窗口前完成解码。
    let icon = brand::window_icon()?;
    // 声明或赋值客户端状态所需的明确状态。
    let mut options = eframe::NativeOptions {
        // 声明或赋值客户端状态所需的明确状态。
        viewport: egui::ViewportBuilder::default()
            // 主窗口使用与远控窗口一致的黑金自定义窗口栏。
            .with_decorations(false)
            // 根窗口与任务栏使用新的黑金品牌图标。
            .with_icon(Arc::new(icon.clone()))
            // 继续完成当前客户端状态调用并保留错误传播。
            .with_inner_size([470.0, 570.0])
            // 继续完成当前客户端状态调用并保留错误传播。
            .with_min_inner_size([430.0, 520.0]),
        // 声明或赋值客户端状态所需的明确状态。
        ..Default::default() // 结束当前客户端状态分支或调用。
                             // 结束当前客户端状态分支或调用。
    };
    // 声明或赋值客户端状态所需的明确状态。
    // 在创建窗口前应用目标平台原生图形后端，避免 OpenGL 版本限制。
    crate::platform::configure_renderer(&mut options);
    // 将完整窗口和渲染配置交给原生事件循环。
    eframe::run_native(
        // 执行当前客户端状态步骤并保持调用顺序。
        "Simple Remote",
        // 执行当前客户端状态步骤并保持调用顺序。
        options,
        // 补充失败阶段或读取当前界面上下文。
        Box::new(move |context| {
            // 声明或赋值客户端状态所需的明确状态。
            let mut fonts = egui::FontDefinitions::default();
            // 按有界流程遍历或等待客户端状态事件。
            for path in crate::platform::font_paths() {
                // 读取当前数据并保持错误可追溯。
                if let Ok(bytes) = std::fs::read(path) {
                    // 执行当前客户端状态步骤并保持调用顺序。
                    fonts
                        // 继续完成当前客户端状态调用并保留错误传播。
                        .font_data
                        // 声明或赋值客户端状态所需的明确状态。
                        .insert("中文".into(), egui::FontData::from_owned(bytes).into());
                    // 执行当前客户端状态步骤并保持调用顺序。
                    fonts
                        // 继续完成当前客户端状态调用并保留错误传播。
                        .families
                        // 声明或赋值客户端状态所需的明确状态。
                        .entry(egui::FontFamily::Proportional)
                        // 继续完成当前客户端状态调用并保留错误传播。
                        .or_default()
                        // 继续完成当前客户端状态调用并保留错误传播。
                        .insert(0, "中文".into());
                    // 执行当前客户端状态步骤并保持调用顺序。
                    break;
                    // 结束当前客户端状态分支或调用。
                }
                // 结束当前客户端状态分支或调用。
            }
            // 补充失败阶段或读取当前界面上下文。
            context.egui_ctx.set_fonts(fonts);
            // 补充失败阶段或读取当前界面上下文。
            theme::apply(&context.egui_ctx);
            // 向调用者返回当前客户端状态处理结果。
            let mut app = App::new(&context.egui_ctx);
            // 窗口创建后绑定激活唤醒，初始化期间的请求会保留。
            instance.bind(&context.egui_ctx);
            // 锁对象跟随整个应用生命周期。
            app.instance = Some(instance);
            // 托盘原生资源在窗口主线程初始化。
            app.setup_desktop(&context.egui_ctx, icon.clone());
            // 完成桌面资源接入后启动 UI 生命周期。
            Ok(Box::new(app))
            // 执行当前客户端状态步骤并保持调用顺序。
        }),
        // 结束当前客户端状态分支或调用。
    )
    // 声明或赋值客户端状态所需的明确状态。
    .map_err(|error| anyhow::anyhow!("原生窗口启动失败：{error}"))
    // 结束当前客户端状态分支或调用。
}
// 集中实现客户端状态的生命周期和行为。
impl App {
    // 实现 new，封装客户端状态的当前操作。
    fn new(context: &egui::Context) -> Self {
        // 通过认证通道交换当前阶段的有类型消息。
        let (events, receiver) = mpsc::sync_channel(32);
        // 声明或赋值客户端状态所需的明确状态。
        let latest = Arc::new(Mutex::new(None));
        // 处理已授权的键鼠输入或界面输入状态。
        let inputs = Arc::new(Mutex::new(Vec::new()));
        // 执行当前客户端状态步骤并保持调用顺序。
        let mut app = Self {
            // 单实例在原生创建上下文中补齐。
            instance: None,
            // 初始化后再在 UI 主线程接入原生托盘。
            tray: None,
            // 默认关闭动作表示隐藏到托盘。
            quitting: false,
            // 品牌纹理由原生创建上下文负责分配。
            brand: None,
            // 声明或赋值客户端状态所需的明确状态。
            config: None,
            // 声明或赋值客户端状态所需的明确状态。
            storage: None,
            // 把操作投递给有界后台通道。
            sender: None,
            // 按顺序读取后台状态或会话通知。
            receiver,
            // 执行当前客户端状态步骤并保持调用顺序。
            latest,
            // 处理已授权的键鼠输入或界面输入状态。
            inputs,
            // 密码只在当前认证或系统凭据边界内使用。
            host_password: String::new(),
            // 密码只在当前认证或系统凭据边界内使用。
            show_password: false,
            // 声明或赋值客户端状态所需的明确状态。
            username: String::new(),
            // 密码只在当前认证或系统凭据边界内使用。
            login_password: String::new(),
            // 声明或赋值客户端状态所需的明确状态。
            logged_in: false,
            // 声明或赋值客户端状态所需的明确状态。
            logging_in: false,
            // 启动时保持主界面简洁，不自动弹出登录表单。
            login_open: false,
            // 首次打开弹窗没有残留认证错误。
            login_error: String::new(),
            // 等用户主动打开弹窗后再申请输入焦点。
            login_focus: false,
            // 声明或赋值客户端状态所需的明确状态。
            device: String::new(),
            // 密码只在当前认证或系统凭据边界内使用。
            password: String::new(),
            // 声明或赋值客户端状态所需的明确状态。
            status: String::new(),
            // 声明或赋值客户端状态所需的明确状态。
            host_status: "正在连接服务端…".into(),
            // 声明或赋值客户端状态所需的明确状态。
            connecting: false,
            // 声明或赋值客户端状态所需的明确状态。
            remote_open: false,
            // 复用远端画面纹理以避免积压。
            texture: None,
            // 声明或赋值客户端状态所需的明确状态。
            remote_device: String::new(),
            // 声明或赋值客户端状态所需的明确状态。
            direct: false,
            // 声明或赋值客户端状态所需的明确状态。
            modifiers: egui::Modifiers::default(),
            // 初始不显示任何重连提示。
            reconnecting: None,
            // 默认流畅720p，右键可切换高清1080p或自选分辨率。
            stream_size: (1280, 720),
            // 默认等比适应窗口，放大后可通过本地滚动条查看。
            remote_scale: remote_scale::RemoteScale::default(),
            // 全屏默认隐藏，非全屏始终显示。
            remote_bar: fullscreen_bar::FullscreenBar::default(),
            // 初始没有展开的远控菜单。
            remote_menu_open: false,
            // 收到实际统计前不伪造FPS或延迟。
            remote_stats: None,
            // 每条新会话从无按键状态开始。
            remote_keys: std::collections::HashSet::new(),
            // 每次窗口从没有转发过快捷键的状态开始。
            remote_clipboard_keys: clipboard_keys::ClipboardKeys::default(),
            // 三个鼠标按钮初始均释放。
            remote_buttons: [false; 3],
            // 启动时不自动发起控制连接。
            connection_requested: false,
            // 结束当前客户端状态分支或调用。
        };
        // 声明或赋值客户端状态所需的明确状态。
        let result: Result<()> = (|| {
            // 声明或赋值客户端状态所需的明确状态。
            let base = config::executable_dir()?;
            // 声明或赋值客户端状态所需的明确状态。
            let path = std::env::args()
                // 继续完成当前客户端状态调用并保留错误传播。
                .nth(1)
                // 声明或赋值客户端状态所需的明确状态。
                .map(std::path::PathBuf::from)
                // 继续完成当前客户端状态调用并保留错误传播。
                .unwrap_or(base.join("config/config.toml"));
            // 声明或赋值客户端状态所需的明确状态。
            let config: ClientConfig = crate::platform::load_client_config(&path)?;
            // 服务接入密钥必须与节点配置一致。
            config::validate_key(&config.server.auth_key)?;
            // 声明或赋值客户端状态所需的明确状态。
            let storage = Storage::open(&base, &config.server.address)?;
            // 密码只在当前认证或系统凭据边界内使用。
            let password = storage.host_password().context("无法读取或保存本机密码")?;
            // 把操作投递给有界后台通道。
            app.sender = Some(backend::start(
                // 执行当前客户端状态步骤并保持调用顺序。
                config.clone(),
                // 执行当前客户端状态步骤并保持调用顺序。
                backend::LocalIdentity {
                    // 被控登记不依赖控制账号登录。
                    device: storage.state.device.clone(),
                    // 身份保持本机稳定设备码。
                    identity: storage.state.identity.clone(),
                    // 本机设备密码单独管理。
                    password: password.clone(),
                    // 自动登录账号不加入历史JSON。
                    account: storage.account_store(&config.server.auth_key),
                },
                // 执行当前客户端状态步骤并保持调用顺序。
                backend::Events::new(events, context.clone()),
                // 执行当前客户端状态步骤并保持调用顺序。
                app.latest.clone(),
                // 处理已授权的键鼠输入或界面输入状态。
                app.inputs.clone(),
                // 执行当前客户端状态步骤并保持调用顺序。
            ));
            // 密码只在当前认证或系统凭据边界内使用。
            app.host_password = password;
            // 执行当前客户端状态步骤并保持调用顺序。
            app.storage = Some(storage);
            // 执行当前客户端状态步骤并保持调用顺序。
            app.config = Some(config);
            // 向调用者返回当前客户端状态处理结果。
            Ok(())
            // 执行当前客户端状态步骤并保持调用顺序。
        })();
        // 按当前状态选择客户端状态处理路径。
        if let Err(error) = result {
            // 声明或赋值客户端状态所需的明确状态。
            app.status = format!("{error:#}");
            // 执行当前客户端状态步骤并保持调用顺序。
            app.host_status = "未就绪，请检查配置".into();
            // 结束当前客户端状态分支或调用。
        }
        // 执行当前客户端状态步骤并保持调用顺序。
        app
        // 结束当前客户端状态分支或调用。
    }
    // 实现 command，封装客户端状态的当前操作。
    fn command(&mut self, command: Command) {
        // 把操作投递给有界后台通道。
        if let Some(sender) = &self.sender
            // 把操作投递给有界后台通道。
            && sender.try_send(command).is_err()
        // 执行当前客户端状态步骤并保持调用顺序。
        {
            // 执行当前客户端状态步骤并保持调用顺序。
            self.status = "操作队列繁忙，请稍后重试".into();
            // 结束当前客户端状态分支或调用。
        }
        // 结束当前客户端状态分支或调用。
    }
    // 实现 poll，封装客户端状态的当前操作。
    fn poll(&mut self, context: &egui::Context) {
        // 按顺序读取后台状态或会话通知。
        while let Ok(event) = self.receiver.try_recv() {
            // 按当前状态选择客户端状态处理路径。
            match event {
                // 声明或赋值客户端状态所需的明确状态。
                Event::Status(value) => self.status = value,
                // 声明或赋值客户端状态所需的明确状态。
                Event::Host(value) => self.host_status = value,
                // 意外中断保留远控视口并提示当前重试次数。
                Event::Reconnecting { attempt, reason } => {
                    // 手动关闭后不闪出迟到的恢复覆盖层。
                    if !self.connection_requested {
                        continue;
                    }
                    // 按键状态属于旧连接，重连后不能继续沿用。
                    self.modifiers = egui::Modifiers::default();
                    // 重连期间关闭输入，防止旧点击在恢复后执行。
                    if let Ok(mut inputs) = self.inputs.lock() {
                        inputs.clear();
                    }
                    // 最多显示三次恢复尝试。
                    self.reconnecting =
                        Some(format!("连接中断，正在第 {attempt}/3 次重新连接\n{reason}"));
                }
                // 统计只展示从真实会话采样得到的值。
                Event::Stats {
                    fps,
                    rtt_ms,
                    encode_ms,
                    decode_ms,
                } => self.remote_stats = Some((fps, rtt_ms, encode_ms, decode_ms)),
                // 声明或赋值客户端状态所需的明确状态。
                Event::Login(result) => {
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.logging_in = false;
                    // 密码只在当前认证或系统凭据边界内使用。
                    self.login_password.clear();
                    // 按当前状态选择客户端状态处理路径。
                    match result {
                        // 向调用者返回当前客户端状态处理结果。
                        Ok(value) => {
                            // 自动恢复登录同样以服务端认证成功的账号更新右上角。
                            self.username = value;
                            // 登录成功自动关闭弹窗并清理错误信息。
                            self.login_open = false;
                            // 不把上一次失败信息带到后续登录操作。
                            self.login_error.clear();
                            // 执行当前客户端状态步骤并保持调用顺序。
                            self.logged_in = true;
                            // 执行当前客户端状态步骤并保持调用顺序。
                            self.status = "已登录".into();
                            // 结束当前客户端状态分支或调用。
                        }
                        // 执行当前客户端状态步骤并保持调用顺序。
                        Err(error) => {
                            // 保留弹窗并显示具体原因，让用户修正密码后重试。
                            self.login_error = error;
                            // 失败后将焦点返回密码输入区域。
                            self.login_focus = true;
                        } // 结束当前客户端状态分支或调用。
                    }
                    // 结束当前客户端状态分支或调用。
                }
                // 声明或赋值客户端状态所需的明确状态。
                Event::Connected {
                    // 执行当前客户端状态步骤并保持调用顺序。
                    device,
                    // 密码只在当前认证或系统凭据边界内使用。
                    password,
                    // 执行当前客户端状态步骤并保持调用顺序。
                    direct,
                    // 执行当前客户端状态步骤并保持调用顺序。
                } => {
                    // 已取消的旧会话不能重新打开远控窗口。
                    if !self.connection_requested {
                        continue;
                    }
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.remote_device = device.clone();
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.direct = direct;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.remote_open = true;
                    // 首帧恢复后立即撤销重连覆盖层。
                    self.reconnecting = None;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.connecting = false;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.status = if direct {
                        // 执行当前客户端状态步骤并保持调用顺序。
                        "已通过 P2P 连接".into()
                    // 处理当前条件未满足时的替代路径。
                    } else {
                        // 执行当前客户端状态步骤并保持调用顺序。
                        "已通过中继连接".into()
                        // 结束当前客户端状态分支或调用。
                    };
                    // 按当前状态选择客户端状态处理路径。
                    if let Some(storage) = &mut self.storage
                        // 密码只在当前认证或系统凭据边界内使用。
                        && let Err(error) = storage.remember(&device, &password)
                    // 执行当前客户端状态步骤并保持调用顺序。
                    {
                        // 声明或赋值客户端状态所需的明确状态。
                        self.status = format!("已连接，但历史保存失败：{error:#}");
                        // 结束当前客户端状态分支或调用。
                    }
                    // 结束当前客户端状态分支或调用。
                }
                // 声明或赋值客户端状态所需的明确状态。
                Event::Disconnected(value) => {
                    // 直到下一次点击连接前不再接受恢复通知。
                    self.connection_requested = false;
                    // 手动结束或重试耗尽后清理覆盖层。
                    self.reconnecting = None;
                    // 下一次连接重新采样真实状态。
                    self.remote_stats = None;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.status = value;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.remote_open = false;
                    // 执行当前客户端状态步骤并保持调用顺序。
                    self.connecting = false;
                    // 复用远端画面纹理以避免积压。
                    self.texture = None;
                    // 处理已授权的键鼠输入或界面输入状态。
                    if let Ok(mut input) = self.inputs.lock() {
                        // 处理已授权的键鼠输入或界面输入状态。
                        input.clear();
                        // 结束当前客户端状态分支或调用。
                    }
                    // 结束当前客户端状态分支或调用。
                } // 结束当前客户端状态分支或调用。
                  // 结束当前客户端状态分支或调用。
            }
            // 结束当前客户端状态分支或调用。
        }
        // 在短临界区内访问共享状态。
        let frame = self.latest.lock().ok().and_then(|mut slot| slot.take());
        // 按当前状态选择客户端状态处理路径。
        if let Some(frame) = frame {
            // 处理明确尺寸的 RGBA 图像缓冲。
            let image = egui::ColorImage::from_rgba_unmultiplied(
                // 校验或使用画面宽度边界。
                [frame.width as usize, frame.height as usize],
                // 处理明确尺寸的 RGBA 图像缓冲。
                &frame.rgba,
                // 结束当前客户端状态分支或调用。
            );
            // 复用远端画面纹理以避免积压。
            if let Some(texture) = &mut self.texture {
                // 复用远端画面纹理以避免积压。
                texture.set(image, egui::TextureOptions::LINEAR);
            // 处理当前条件未满足时的替代路径。
            } else {
                // 复用远端画面纹理以避免积压。
                self.texture =
                    // 复用远端画面纹理以避免积压。
                    Some(context.load_texture("远程桌面", image, egui::TextureOptions::LINEAR));
                // 结束当前客户端状态分支或调用。
            }
            // 结束当前客户端状态分支或调用。
        }
        // 结束当前客户端状态分支或调用。
    }
    // 结束当前客户端状态分支或调用。
}
// 集中实现客户端状态的生命周期和行为。
impl eframe::App for App {
    // 实现 ui，封装客户端状态的当前操作。
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // 补充失败阶段或读取当前界面上下文。
        let context = ui.ctx().clone();
        // 优先处理关闭、托盘恢复和明确退出请求。
        self.desktop_lifecycle(&context);
        // 补充失败阶段或读取当前界面上下文。
        self.poll(&context);
        // 固定顶部面板，使登录入口保持在右上角而不随内容滚动。
        egui::Panel::top("account-header")
            .exact_size(chrome::HEIGHT)
            .frame(chrome::frame())
            .show(ui, |ui| self.account_header(ui));
        // 声明或赋值客户端状态所需的明确状态。
        egui::CentralPanel::default().show(ui, |ui| {
            // 声明或赋值客户端状态所需的明确状态。
            egui::ScrollArea::vertical().show(ui, |ui| self.main_ui(ui));
            // 结束当前客户端状态分支或调用。
        });
        // 补充失败阶段或读取当前界面上下文。
        self.remote(&context);
        // 在主界面上方显示模态表单，遮罩阻止误操作背景控件。
        self.login_dialog(&context);
        // 补充失败阶段或读取当前界面上下文。
        context.request_repaint_after(std::time::Duration::from_millis(30));
        // 结束当前客户端状态分支或调用。
    }
    // 结束当前客户端状态分支或调用。
}
// 集中实现客户端状态的生命周期和行为。
impl Drop for App {
    // 实现 drop，封装客户端状态的当前操作。
    fn drop(&mut self) {
        // 声明或赋值客户端状态所需的明确状态。
        self.command(Command::Shutdown);
        // 结束当前客户端状态分支或调用。
    }
    // 结束当前客户端状态分支或调用。
}
