//! Windows 优先使用 xcap；无效窗口句柄时使用屏幕 DC 后备，禁止手写 FFI。
use anyhow::{Context, Result, ensure};
// 引入Windows 屏幕采集所需的明确依赖。
use winsafe::co;
// 缓存属于当前采集线程，不与输入线程共享原生查询锁。
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
// 原生模式查询在虚拟显示器和远程会话上可能很慢，不能每帧重复四次。
#[derive(Clone, Copy)]
// 缓存只保存明确显示器的几何与失败重试时间。
struct Cached {
    // 显示器更换后立即作废缓存。
    monitor: u32,
    // 失败的xcap路径最多每十秒重试一次。
    retry_direct: Instant,
    // 缓存屏幕坐标和尺寸，外部显示模式变化每秒刷新。
    region: (i32, i32, u32, u32),
    // 几何缓存不超过一秒。
    region_at: Instant,
}
// 每条采集工作线程维护自己的小型状态。
thread_local! {
    // 不跨线程共享显示句柄，也不积累多设备历史。
    static CACHE: RefCell<Option<Cached>> = const { RefCell::new(None) };
}
// 每次重建采集器或桌面切换时丢弃旧 RDP 几何缓存。
pub(super) fn reset() {
    CACHE.with(|cache| *cache.borrow_mut() = None);
}

// 实现 capture，封装Windows 屏幕采集的当前操作。
pub fn capture(monitor: &xcap::Monitor) -> Result<image::RgbaImage> {
    // 只重用属于当前显示器的几何状态。
    let id = monitor.id()?;
    // 线程内快照不持有借用执行系统采集。
    let previous = CACHE
        .with(|cache| *cache.borrow())
        .filter(|cache| cache.monitor == id);
    // 使用单调时钟决定失败路径何时允许重试。
    let now = Instant::now();
    // 支持正常xcap时维持原生采集路径，不支持时避免每帧重复失败。
    let try_direct = previous.is_none_or(|cache| now >= cache.retry_direct);
    // 尝试路径不与缓存借用交织。
    if try_direct && let Ok(frame) = monitor.capture_image() {
        // 原生路径返回空控制台时仍尝试独立屏幕 DC 后备，不直接报告连接成功。
        if super::unattended::verify_surface(&frame).is_ok() {
            // 成功的原生捕获不经过GDI后备。
            return Ok(frame);
        }
    }
    // 每秒至多读取一次四项原生显示模式信息。
    let (region, region_at) = match previous
        .filter(|cache| now.duration_since(cache.region_at) < Duration::from_secs(1))
    {
        // 绝大多数帧直接使用几何快照。
        Some(cache) => (cache.region, cache.region_at),
        // 首帧和外部模式变化周期才查询原生模式。
        None => (
            (
                monitor.x()?,
                monitor.y()?,
                monitor.width()?,
                monitor.height()?,
            ),
            now,
        ),
    };
    // 失败路径下一次尝试不早于十秒后。
    let retry_direct = if try_direct {
        now + Duration::from_secs(10)
    } else {
        previous.map(|cache| cache.retry_direct).unwrap_or(now)
    };
    // 更新状态后立即结束线程内借用。
    CACHE.with(|cache| {
        *cache.borrow_mut() = Some(Cached {
            monitor: id,
            retry_direct,
            region,
            region_at,
        })
    });
    // 校验或使用画面宽度边界。
    let width = u32::try_from(winsafe::GetSystemMetrics(co::SM::CXVIRTUALSCREEN))?;
    // 校验或使用画面高度边界。
    let height = u32::try_from(winsafe::GetSystemMetrics(co::SM::CYVIRTUALSCREEN))?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 校验或使用画面宽度边界。
        width > 0 && height > 0 && u64::from(width) * u64::from(height) <= 40_000_000,
        // 执行当前Windows 屏幕采集步骤并保持调用顺序。
        "桌面尺寸超过采集限制" // 结束当前Windows 屏幕采集分支或调用。
                               // 结束当前Windows 屏幕采集分支或调用。
    );
    // 声明或赋值Windows 屏幕采集所需的明确状态。
    let x = region.0 - winsafe::GetSystemMetrics(co::SM::XVIRTUALSCREEN);
    // 声明或赋值Windows 屏幕采集所需的明确状态。
    let y = region.1 - winsafe::GetSystemMetrics(co::SM::YVIRTUALSCREEN);
    // 声明或赋值Windows 屏幕采集所需的明确状态。
    let x = u32::try_from(x)?;
    // 声明或赋值Windows 屏幕采集所需的明确状态。
    let y = u32::try_from(y)?;
    // 校验或使用画面宽度边界。
    let selected_width = region.2;
    // 校验或使用画面高度边界。
    let selected_height = region.3;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 校验或使用画面宽度边界。
        x.checked_add(selected_width)
            // 校验或使用画面宽度边界。
            .is_some_and(|right| right <= width)
            // 校验或使用画面高度边界。
            && y.checked_add(selected_height)
                // 校验或使用画面高度边界。
                .is_some_and(|bottom| bottom <= height),
        // 执行当前Windows 屏幕采集步骤并保持调用顺序。
        "显示器边界无效" // 结束当前Windows 屏幕采集分支或调用。
                         // 结束当前Windows 屏幕采集分支或调用。
    );
    // 声明或赋值Windows 屏幕采集所需的明确状态。
    let mut buffer = win_screenshot::capture::capture_display()
        // 声明或赋值Windows 屏幕采集所需的明确状态。
        .map_err(|error| anyhow::anyhow!("屏幕 DC 采集失败：{error:?}"))?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 校验或使用画面宽度边界。
        buffer.width == width && buffer.height == height,
        // 执行当前Windows 屏幕采集步骤并保持调用顺序。
        "采集时显示拓扑发生变化，请重连" // 结束当前Windows 屏幕采集分支或调用。
                                         // 结束当前Windows 屏幕采集分支或调用。
    );
    // 按有界流程遍历或等待Windows 屏幕采集事件。
    for pixel in buffer.pixels.as_chunks_mut::<4>().0 {
        // 执行当前Windows 屏幕采集步骤并保持调用顺序。
        pixel[3] = 255;
        // 结束当前Windows 屏幕采集分支或调用。
    }
    // 校验或使用画面宽度边界。
    let image = image::RgbaImage::from_raw(width, height, buffer.pixels)
        // 补充失败阶段或读取当前界面上下文。
        .context("屏幕 DC 缓冲尺寸不完整")?;
    // 向调用者返回当前Windows 屏幕采集处理结果。
    let frame = image::imageops::crop_imm(&image, x, y, selected_width, selected_height).to_image();
    // 接管阶段的纯色空帧走既有30秒恢复预算，不创建伪造的成功画面。
    super::unattended::verify_surface(&frame)?;
    Ok(frame)
    // 结束当前Windows 屏幕采集分支或调用。
}
