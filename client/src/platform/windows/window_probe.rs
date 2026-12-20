//! 托盘检查使用真实 IsWindowVisible，避免 Process 主窗口缓存和 UIA 缓存误判。
use anyhow::{Context, Result, ensure};

// 只验证调用者指定的 HWND，不读取其他应用数据。
pub fn run() -> Result<()> {
    // 参数必须是测试进程先前记录的主窗口句柄。
    let expected: usize = std::env::args()
        .nth(1)
        .context("缺少测试窗口句柄")?
        .parse()?;
    // 保存对应句柄的可见状态，未找到表示主窗口已不存在。
    let mut visible = None;
    // 系统枚举提供安全句柄，无需自行构造 HWND。
    winsafe::EnumWindows(|window| {
        // 只在完全匹配的测试句柄上读取可见性。
        if window.ptr() as usize == expected {
            // Win32 可见位不依赖 UI Automation 的缓存。
            visible = Some(window.IsWindowVisible());
        }
        // 继续枚举，确保系统调用正常结束。
        true
    })?;
    // 报告真实的检查结果，而非辅助托盘窗口状态。
    println!("根窗口 Win32 可见状态：{visible:?}");
    // 唤起检查要求原始窗口可见，关闭检查要求窗口已隐藏。
    if std::env::args().nth(2).as_deref() == Some("--visible") {
        ensure!(visible == Some(true), "重复启动后原始主窗口未恢复");
    } else {
        ensure!(visible != Some(true), "关闭后根窗口仍可见");
    }
    // 进程存活状态由启动该窗口的脚本单独验证。
    Ok(())
}
