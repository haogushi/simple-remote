//! 有类型的控制协议与端到端会话协议，枚举顺序由协议版本固定。
use serde::{Deserialize, Serialize};
// 引入有类型协议所需的明确依赖。
use std::net::SocketAddr;

// 声明或赋值有类型协议所需的明确状态。
pub const VERSION: u16 = 1;
// 声明或赋值有类型协议所需的明确状态。
pub const MAX_PACKET: usize = 8 * 1024 * 1024;
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Serialize, Deserialize, Debug)]
// 定义有类型协议的数据结构与状态边界。
pub enum Message {
    // 执行当前有类型协议步骤并保持调用顺序。
    Register {
        // 声明或赋值有类型协议所需的明确状态。
        version: u16,
        // 声明或赋值有类型协议所需的明确状态。
        device: String,
        // 稳定设备身份用于防止设备码被其他客户端占用。
        identity: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Registered,
    // 执行当前有类型协议步骤并保持调用顺序。
    Login {
        // 声明或赋值有类型协议所需的明确状态。
        username: String,
        // 密码只在当前认证或系统凭据边界内使用。
        password: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    LoggedIn {
        // 登录令牌决定主动控制权限。
        token: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Logout {
        // 登录令牌决定主动控制权限。
        token: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Connect {
        // 登录令牌决定主动控制权限。
        token: String,
        // 声明或赋值有类型协议所需的明确状态。
        device: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Session {
        // 声明或赋值有类型协议所需的明确状态。
        id: String,
        // 一次性票据绑定会话角色和有效期。
        ticket: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Incoming {
        // 声明或赋值有类型协议所需的明确状态。
        id: String,
        // 一次性票据绑定会话角色和有效期。
        ticket: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Join {
        // 声明或赋值有类型协议所需的明确状态。
        id: String,
        // 一次性票据绑定会话角色和有效期。
        ticket: String,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Ready,
    // 执行当前有类型协议步骤并保持调用顺序。
    Ping,
    // 执行当前有类型协议步骤并保持调用顺序。
    Pong,
    // 执行当前有类型协议步骤并保持调用顺序。
    Error(String),
    // 结束当前有类型协议分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Serialize, Deserialize, Debug)]
// 定义有类型协议的数据结构与状态边界。
pub enum Input {
    // 声明或赋值有类型协议所需的明确状态。
    Move { x: f32, y: f32 },
    // 声明或赋值有类型协议所需的明确状态。
    Button { button: u8, down: bool },
    // 声明或赋值有类型协议所需的明确状态。
    Scroll { x: i32, y: i32 },
    // 声明或赋值有类型协议所需的明确状态。
    Key { key: String, down: bool },
    // 执行当前有类型协议步骤并保持调用顺序。
    Text(String),
    // 由被控平台执行对应的原生复制/剪切/粘贴组合键。
    ClipboardShortcut(ClipboardAction),
    // 结束当前有类型协议分支或调用。
}
// 固定剪贴板动作不接受任意命令或脚本。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ClipboardAction {
    // 复制被控应用当前选择。
    Copy,
    // 剪切由被控应用处理，跨设备文件同步不删除源文件。
    Cut,
    // 原生剪贴板就绪后再执行粘贴。
    Paste,
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Serialize, Deserialize, Debug)]
// 定义有类型协议的数据结构与状态边界。
pub struct DirectOffer {
    // 声明或赋值有类型协议所需的明确状态。
    pub addresses: Vec<SocketAddr>,
    // 直连证书通过已认证通道交换并固定验证。
    pub certificate: Vec<u8>,
    // 结束当前有类型协议分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Serialize, Deserialize, Debug)]
// 定义有类型协议的数据结构与状态边界。
pub enum Desktop {
    // 执行当前有类型协议步骤并保持调用顺序。
    Hello {
        // 声明或赋值有类型协议所需的明确状态。
        p2p: bool,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Offer(Option<DirectOffer>),
    // 执行当前有类型协议步骤并保持调用顺序。
    Direct(bool),
    // 执行当前有类型协议步骤并保持调用顺序。
    Frame {
        // 校验或使用画面宽度边界。
        width: u32,
        // 校验或使用画面高度边界。
        height: u32,
        // 传输或校验有界 JPEG 图像载荷。
        jpeg: Vec<u8>,
        // 结束当前有类型协议分支或调用。
    },
    // 执行当前有类型协议步骤并保持调用顺序。
    Input(Input),
    // 执行当前有类型协议步骤并保持调用顺序。
    Inputs(Vec<Input>),
    // 执行当前有类型协议步骤并保持调用顺序。
    Close,
    // 执行当前有类型协议步骤并保持调用顺序。
    Error(String),
    // 桌面流版本在端到端密文中协商，节点无需解析。
    StreamHello {
        version: u16,
    },
    // 独立 JPEG 帧携带序号，确认机制限制网络在途数量。
    VideoFrame {
        sequence: u64,
        width: u32,
        height: u32,
        encode_ms: u32,
        jpeg: Vec<u8>,
    },
    // 收包确认与输入独立，不等待 JPEG 解码。
    FrameAck {
        sequence: u64,
    },
    // 调整传输画面尺寸，不更改远端系统桌面模式。
    SetResolution {
        width: u32,
        height: u32,
    },
    // 往返计时只使用控制端自己的时钟。
    StreamPing {
        stamp: u64,
    },
    // 被控端原样回送计时标记。
    StreamPong {
        stamp: u64,
    },
    // 文字、图片、文件和小型确认均不经过节点明文解析。
    Clipboard(crate::clipboard::ClipboardWire),
    // 结束当前有类型协议分支或调用。
}
