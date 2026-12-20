//! 客户端与节点共享的协议、配置、加密与连接实现。
pub mod config;
// 剪贴板与文件分块在设备端到端通道内传输。
pub mod clipboard;
// 设备码格式保持节点与客户端一致，并允许旧客户端继续工作。
pub mod device;
// 声明独立模块，保持职责与平台边界。
pub mod p2p;
// 声明独立模块，保持职责与平台边界。
pub mod protocol;
// 声明独立模块，保持职责与平台边界。
pub mod secure;
// 声明独立模块，保持职责与平台边界。
pub mod session;
// 复用低延迟流的能力和资源边界。
pub mod stream;
