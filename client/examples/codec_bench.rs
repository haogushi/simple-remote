//! 使用合成1080p像素测量流畅、高清及自动锐化，不读取用户屏幕。
#[path = "../src/backend/codec.rs"]
// 性能检查直接复用生产编解码实现。
mod codec;
// 真实计时使用本地单调时钟。
use std::time::Instant;

// 该示例只输出可复现的编码耗时，不宣称公网端到端延迟。
fn main() -> anyhow::Result<()> {
    // 合成包含渐变和小块变化的桌面式图案。
    let rgba = image::RgbaImage::from_fn(1920, 1080, |x, y| {
        image::Rgba([
            ((x / 8 + y / 8) % 256) as u8,
            ((x * 3 + y) % 256) as u8,
            ((y * 2) % 256) as u8,
            255,
        ])
    });
    // 复用实际生产编码器，跳过初始化成本。
    let mut encoder = codec::Encoder::new()?;
    // 复用实际生产解码器。
    let mut decoder = codec::Decoder::new()?;
    // 多次计时，避免单次启动误差。
    let iterations = 8u32;
    // 两档使用相同源图，计时包含真实缩放和压缩成本。
    for (label, maximum) in [("流畅720p", (1280, 720)), ("高清1080p", (1920, 1080))] {
        // 预热对应档位并保留正确输出尺寸。
        let (width, height, mut last) = encoder.encode(rgba.clone(), maximum)?;
        // 编码阶段不包含网络、文件或桌面采集。
        let started = Instant::now();
        // 保留输入克隆成本，不刻意偏向新路径。
        for _ in 0..iterations {
            // 最后一个载荷用于同档解码和锐化测量。
            last = encoder.encode(rgba.clone(), maximum)?.2;
        }
        // 记录该档平均每帧编码时间。
        let encode_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);
        // 第一轮分配锐化缓冲不计入稳定帧耗时。
        let _ = decoder.decode(width, height, &last)?;
        // 生产解码路径已经默认执行轻度自动锐化。
        let started = Instant::now();
        // 输出大小必须与编码图像一致。
        for _ in 0..iterations {
            // 使用和产品相同的解码器与滤镜。
            let decoded = decoder.decode(width, height, &last)?;
            // 分辨率切换不得改变输出边界。
            anyhow::ensure!(
                decoded.len() == width as usize * height as usize * 4,
                "解码输出尺寸错误"
            );
        }
        // 独立列出解码加锐化耗时，不冒充业务往返延迟。
        let decode_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(iterations);
        // 结果仅代表本机合成画面，不能视为公网性能验收。
        println!(
            "合成1080p源/{label}：编码 {encode_ms:.2} ms；解码含自动锐化 {decode_ms:.2} ms；JPEG {} 字节",
            last.len()
        );
    }
    // 用途是诊断性能，图案不写入任何用户文件。
    Ok(())
}
