//! 仅验证指定测试窗口的真实 Win32 可见标志，不读取其他窗口内容。
#[cfg(target_os = "windows")]
// Windows 实现位于独立平台目录。
#[path = "../src/platform/windows/window_probe.rs"]
// 诊断入口不与产品 UI 编排混写。
mod probe;
// Windows 测试入口使用平台安全封装。
#[cfg(target_os = "windows")]
// 原生检查失败明确返回非零退出状态。
fn main() -> anyhow::Result<()> {
    // 只检查命令行指定的测试窗口。
    probe::run()
}
// 其他平台不运行 Windows 原生诊断。
#[cfg(not(target_os = "windows"))]
// 保持跨平台构建检查可以编译此示例。
fn main() {
    // 明确说明当前示例的目标平台。
    println!("此窗口可见性检查仅用于 Windows");
}
