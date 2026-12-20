// 声明当前项的目标平台、派生能力或静态约束。
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! 原生桌面入口；平台实现从独立目录按目标系统选择。
mod app;
// 声明独立模块，保持职责与平台边界。
mod backend;
// 声明独立模块，保持职责与平台边界。
mod platform;
// 声明独立模块，保持职责与平台边界。
mod storage;

// 实现 main，封装客户端状态的当前操作。
fn main() {
    // 按当前状态选择客户端状态处理路径。
    if let Err(error) = run() {
        // 输出 UTF-8 状态且不包含认证秘密。
        eprintln!("客户端启动失败：{error:#}");
        // 按当前状态选择客户端状态处理路径。
        if let Ok(base) = simple_remote_core::config::executable_dir() {
            // 持久化当前数据并检查写入错误。
            let _ = std::fs::write(
                // 执行当前客户端状态步骤并保持调用顺序。
                base.join("startup-error.log"),
                // 声明或赋值客户端状态所需的明确状态。
                format!("客户端启动失败：{error:#}\n"),
                // 结束当前客户端状态分支或调用。
            );
            // 结束当前客户端状态分支或调用。
        }
        // 服务管理命令失败必须返回非零状态，脚本不能把日志错误当作成功。
        std::process::exit(1);
        // 结束当前客户端状态分支或调用。
    }
    // 结束当前客户端状态分支或调用。
}
// 服务和辅助进程不进入 GUI 单实例、渲染与账号恢复路径。
fn run() -> anyhow::Result<()> {
    if crate::platform::background_entry()? {
        return Ok(());
    }
    app::run()
}
