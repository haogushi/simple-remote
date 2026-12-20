//! 只在 RDP 接管首帧阶段识别完全空白的桌面，不把普通蓝色背景一概认定为故障。
// 全像素检查不会漏掉较小的登录文字；正常画面找到首个差异就立即返回。
pub fn uniform(frame: &image::RgbaImage) -> bool {
    // 空尺寸属于无效输出，由调用端的尺寸上限共同处理。
    let Some(first) = frame.pixels().next() else {
        return true;
    };
    // 忽略原生 API 不稳定的 alpha，仅比较实际颜色，不输出或记录像素内容。
    frame.pixels().all(|pixel| pixel.0[..3] == first.0[..3])
}
// 测试仅使用人工构造像素，绝不读取真实桌面。
#[cfg(test)]
mod tests {
    // 纯色空桌面与带有少量登录文字的有效画面必须区分。
    #[test]
    fn rejects_uniform_surface_but_preserves_small_login_details() {
        let mut frame = image::RgbaImage::from_pixel(640, 480, image::Rgba([0, 120, 215, 255]));
        assert!(super::uniform(&frame));
        frame.put_pixel(317, 239, image::Rgba([255, 255, 255, 255]));
        assert!(!super::uniform(&frame));
        frame.put_pixel(317, 239, image::Rgba([0, 120, 215, 0]));
        assert!(super::uniform(&frame));
    }
}
