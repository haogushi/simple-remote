//! 控制端自动执行轻度亮度锐化，保留色彩并限制压缩噪点和边缘光晕。

// 每个解码器复用一份亮度缓冲，不额外排队或复制完整 RGBA 画面。
#[derive(Default)]
pub(super) struct Sharpen {
    // 分配大小由解码前的像素边界限制到最高 4K。
    luminance: Vec<u8>,
}
// 滤镜只在独立解码线程使用，不阻塞网络确认或反向输入。
impl Sharpen {
    // 调用者已验证尺寸及 RGBA 长度，单行、单列画面原样返回。
    pub(super) fn apply(&mut self, rgba: &mut [u8], width: usize, height: usize) {
        // 边缘像素保持原样，避免访问画面外部或引入黑边。
        if width < 3 || height < 3 {
            // 极小图像不具备完整的四邻域。
            return;
        }
        // 最大工作内存为每像素一字节，分辨率不变时不重新分配。
        self.luminance.resize(width * height, 0);
        // 整数亮度权重接近人眼感知，不分别增强色彩通道。
        for (luma, pixel) in self.luminance.iter_mut().zip(rgba.as_chunks::<4>().0) {
            // 使用 u16 覆盖加权和上限，完全保留原 alpha。
            *luma =
                ((u16::from(pixel[0]) * 77 + u16::from(pixel[1]) * 150 + u16::from(pixel[2]) * 29)
                    >> 8) as u8;
        }
        // 固定半径一像素，运行成本随图像大小线性增长。
        for y in 1..height - 1 {
            // 行切片只包含内部像素，首尾一列不参与锐化。
            let row_start = y * width;
            // 直接写回当前帧，邻域读取始终来自未修改的亮度缓冲。
            for (x, pixel) in rgba[(row_start + 1) * 4..(row_start + width - 1) * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .enumerate()
            {
                // 像素偏移包含跳过的左边缘。
                let index = row_start + x + 1;
                // 四邻域在已校验的内部范围中访问。
                let center = i16::from(self.luminance[index]);
                // 周围四点用于识别纹理边缘及局部对比度。
                let neighbors = [
                    self.luminance[index - 1],
                    self.luminance[index + 1],
                    self.luminance[index - width],
                    self.luminance[index + width],
                ];
                // 低幅变化保留原样，避免把 JPEG 噪声放大。
                let detail =
                    center * 4 - neighbors.iter().map(|value| i16::from(*value)).sum::<i16>();
                // 阈值以下不锐化，阈值以上只恢复一半高频细节。
                let strength = (detail.abs() - 8).max(0) / 8;
                // 强边缘最多调整十二级亮度，减少文字白边和黑边。
                let adjustment = detail.signum() * strength.min(12);
                // 对 RGB 加上相同亮度增量，避免生成彩色边缘。
                for channel in &mut pixel[..3] {
                    // 饱和裁剪防止亮度溢出，alpha 不参与处理。
                    *channel = (i16::from(*channel) + adjustment).clamp(0, 255) as u8;
                }
            }
        }
    }
}

// 使用合成画面校验视觉边界，不采集用户屏幕。
#[cfg(test)]
mod tests {
    // 测试直接覆盖实际滤镜，防止参数变化破坏噪点与色彩约束。
    use super::Sharpen;

    // 平坦底色、微弱压缩噪声和透明度都不应被放大或污染。
    #[test]
    fn flat_noise_and_small_frames_are_preserved() {
        // 首尾像素及 alpha 使用非默认值，确保边界不被改写。
        for (width, height) in [(1, 1), (1, 5), (5, 1), (4, 4)] {
            // 相邻像素仅一档差异，应落在噪声阈值内。
            let mut pixels: Vec<u8> = (0..width * height)
                .flat_map(|index| [100 + (index % 2) as u8, 110, 120, 87])
                .collect();
            // 保存原始值以核验全部通道。
            let original = pixels.clone();
            // 实际滤镜不应改变单行、平面或微弱噪声。
            Sharpen::default().apply(&mut pixels, width, height);
            // 包括 alpha 在内均保持一致。
            assert_eq!(pixels, original);
        }
    }

    // 柔和文字式边缘增强时限制增量，并保持亮度调整的一致性。
    #[test]
    fn edges_gain_contrast_without_color_shift_or_alpha_changes() {
        // 五列由暗到亮，模拟经过缩放的文字笔画边缘。
        let mut pixels: Vec<u8> = (0..5)
            .flat_map(|_| {
                [60, 80, 160, 180, 180]
                    .into_iter()
                    .flat_map(|value| [value, value + 5, value + 10, 123])
            })
            .collect();
        // 原始像素留作对比，滤镜也必须支持后续变更分辨率。
        let original = pixels.clone();
        // 每次解码使用同一对象复用缓冲。
        let mut sharpen = Sharpen::default();
        // 内部边缘应变清晰，外圈不动。
        sharpen.apply(&mut pixels, 5, 5);
        // 暗边更暗、亮边更亮，但增强不超过十二级。
        assert!(pixels[(2 * 5 + 1) * 4] < 80 && pixels[(2 * 5 + 2) * 4] > 160);
        // 核验每个像素的色差、alpha 和强度上限。
        for (pixel, before) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(original.as_chunks::<4>().0)
        {
            // 未发生饱和时 RGB 色差完全保持。
            assert_eq!(pixel[1] - pixel[0], 5);
            // 不引入额外颜色。
            assert_eq!(pixel[2] - pixel[1], 5);
            // alpha 永远原样保留。
            assert_eq!(pixel[3], before[3]);
            // 任何点都不会出现强烈光晕。
            assert!(pixel[0].abs_diff(before[0]) <= 12);
        }
        // 下一帧变小，旧亮度不得影响新画面。
        let mut black = vec![0; 3 * 3 * 4];
        // 黑色保持为黑色，也不能整数溢出。
        sharpen.apply(&mut black, 3, 3);
        // 清除的整帧保持全零。
        assert!(black.iter().all(|value| *value == 0));
    }
}
