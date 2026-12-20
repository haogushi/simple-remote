//! 有界的SIMD JPEG编解码，编码器和解码器各自在线程内复用。
use anyhow::{Result, ensure};
// 画面大小检查与端到端协议共享同一限制。
use simple_remote_core::stream::validate_dimensions;
// 共享解码器和性能示例均使用同一自动锐化实现。
#[path = "sharpen.rs"]
mod sharpen;

// 复用原生压缩器与缩放工作缓冲，避免每帧初始化。
pub struct Encoder {
    // libjpeg-turbo 通过安全库管理内部资源。
    jpeg: turbojpeg::Compressor,
    // 缩放库自行选择受支持的SIMD实现。
    resize: fast_image_resize::Resizer,
    // 当前编码档位缓存，切换画质时才重新设置 JPEG 参数。
    high_quality: bool,
}
// 编码对象仅在采集线程内调用。
impl Encoder {
    // 明确设置速度和画质，禁用额外优化扫描。
    pub fn new() -> Result<Self> {
        // 不在项目代码中使用原始指针或unsafe。
        let mut jpeg = turbojpeg::Compressor::new()?;
        // 流畅档默认质量65，配合720p降低网络等待。
        jpeg.set_quality(65)?;
        // 4:2:0缩小载荷，缩短全帧网络传输时间。
        jpeg.set_subsamp(turbojpeg::Subsamp::Sub2x2)?;
        // 保持低延迟，不为少量压缩率增加CPU成本。
        jpeg.set_optimize(false)?;
        // 每个会话持有自己的工作状态。
        Ok(Self {
            jpeg,
            resize: fast_image_resize::Resizer::new(),
            // 默认与客户端及被控端的流畅档一致。
            high_quality: false,
        })
    }
    // 小画面保持原尺寸，大画面按用户选择的上限等比缩小。
    pub fn encode(
        &mut self,
        frame: image::RgbaImage,
        maximum: (u32, u32),
    ) -> Result<(u32, u32, Vec<u8>)> {
        // 先校验系统返回尺寸，避免缩放器分配异常图像。
        ensure!(
            frame.width() > 0
                && frame.height() > 0
                && u64::from(frame.width()) * u64::from(frame.height()) <= 40_000_000,
            "采集图像尺寸无效"
        );
        // 用户选择本身也需要满足资源上限。
        validate_dimensions(maximum.0, maximum.1)?;
        // 画质档位使用现有加密分辨率协商，不新增节点或桌面协议消息。
        let high_quality = u64::from(maximum.0) * u64::from(maximum.1) > 1280 * 720;
        // 高清档使用90质量与完整色度，提高文字和彩色界面清晰度。
        if self.high_quality != high_quality {
            // 所有原生编码设置失败都向上传播，不能误报画质已生效。
            self.jpeg.set_quality(if high_quality { 90 } else { 65 })?;
            // 流畅档使用4:2:0，高清档使用4:4:4保留文字边缘颜色。
            self.jpeg.set_subsamp(if high_quality {
                turbojpeg::Subsamp::None
            } else {
                turbojpeg::Subsamp::Sub2x2
            })?;
            // 参数均成功后才记录新档位。
            self.high_quality = high_quality;
        }
        // 使用整数比例决定输出尺寸，不把较小显示器放大。
        let factor = (f64::from(maximum.0) / f64::from(frame.width()))
            .min(f64::from(maximum.1) / f64::from(frame.height()))
            .min(1.0);
        // 两边至少保留一个像素。
        let width = (f64::from(frame.width()) * factor).floor().max(1.0) as u32;
        // 总像素仍由输出上限限制。
        let height = (f64::from(frame.height()) * factor).floor().max(1.0) as u32;
        // 不需要缩放时直接复用采集缓冲。
        let pixels = if (width, height) == frame.dimensions() {
            // 避免RGBA到RGB的额外整帧转换。
            frame.into_raw()
        } else {
            // 图像尺寸和像素类型明确交给安全缩放库。
            let source = fast_image_resize::images::Image::from_vec_u8(
                frame.width(),
                frame.height(),
                frame.into_raw(),
                fast_image_resize::PixelType::U8x4,
            )?;
            // 输出大小已经校验并保持等比。
            let mut target = fast_image_resize::images::Image::new(
                width,
                height,
                fast_image_resize::PixelType::U8x4,
            );
            // 截图为不透明像素，不做额外alpha预乘运算。
            let options = fast_image_resize::ResizeOptions::new()
                .resize_alg(fast_image_resize::ResizeAlg::Convolution(
                    fast_image_resize::FilterType::Bilinear,
                ))
                .use_alpha(false);
            // SIMD缩放缓冲在编码器内复用。
            self.resize.resize(&source, &mut target, &options)?;
            // JPEG直接接受RGBA字节。
            target.into_vec()
        };
        // 库执行压缩并返回独立JPEG帧，便于丢弃积压旧画面。
        let jpeg = self.jpeg.compress_to_vec(turbojpeg::Image {
            pixels: pixels.as_slice(),
            width: width as usize,
            pitch: width as usize * 4,
            height: height as usize,
            format: turbojpeg::PixelFormat::RGBA,
        })?;
        // 桌面流中的每一帧都能独立解码。
        Ok((width, height, jpeg))
    }
}
// 解码器由独立工作线程持有，网络接收不等待解码。
pub struct Decoder {
    // JPEG 状态只在独立解码线程复用。
    jpeg: turbojpeg::Decompressor,
    // 亮度工作缓冲与当前解码器同生命周期。
    sharpen: sharpen::Sharpen,
}
// 对远端图像执行严格尺寸校验后再分配输出。
impl Decoder {
    // 初始化一次原生解码状态。
    pub fn new() -> Result<Self> {
        // 解码器不与视频网络读端共享可变状态。
        let mut decoder = turbojpeg::Decompressor::new()?;
        // 使用快速色度上采样降低桌面帧解码耗时。
        decoder.set_fast_upsample(true)?;
        // 限制恶意多扫描JPEG的CPU消耗。
        decoder.set_scan_limit(32)?;
        // 内部资源由安全封装管理。
        Ok(Self {
            jpeg: decoder,
            sharpen: sharpen::Sharpen::default(),
        })
    }
    // 返回明确尺寸的RGBA缓冲供UI纹理更新。
    pub fn decode(&mut self, width: u32, height: u32, jpeg: &[u8]) -> Result<Vec<u8>> {
        // 业务声明尺寸先做内存上限校验。
        validate_dimensions(width, height)?;
        // 读取JPEG头不会预先分配完整图像。
        let header = self.jpeg.read_header(jpeg)?;
        // JPEG内部尺寸必须与业务声明完全相同。
        ensure!(
            header.width == width as usize && header.height == height as usize,
            "图像尺寸与声明不一致"
        );
        // 只有通过边界检查后才分配输出缓冲。
        let mut pixels = vec![0; width as usize * height as usize * 4];
        // 解码直接输出RGBA，避免额外整帧格式转换。
        self.jpeg.decompress(
            jpeg,
            turbojpeg::Image {
                pixels: pixels.as_mut_slice(),
                width: width as usize,
                pitch: width as usize * 4,
                height: height as usize,
                format: turbojpeg::PixelFormat::RGBA,
            },
        )?;
        // 只增强收到的画面，不改变传输尺寸、远端桌面或鼠标映射。
        self.sharpen
            .apply(&mut pixels, width as usize, height as usize);
        // 返回当前最新帧的像素。
        Ok(pixels)
    }
}

// 合成像素验证画质切换与实际 JPEG 输出，不依赖桌面权限。
#[cfg(test)]
mod tests {
    // 测试覆盖实际生产编解码器。
    use super::{Decoder, Encoder};

    // 高清必须保留更多彩色细节，切回流畅必须恢复小载荷。
    #[test]
    fn quality_switch_changes_real_jpeg_detail_and_payload() -> anyhow::Result<()> {
        // 彩色细线暴露色度抽样差异，源尺寸小于两档上限以隔离压缩参数。
        let source = image::RgbaImage::from_fn(128, 128, |x, y| {
            image::Rgba([
                ((x * 13 + y * 3) % 256) as u8,
                ((x * 3 + y * 17) % 256) as u8,
                ((x * 19 + y * 7) % 256) as u8,
                255,
            ])
        });
        // 同一编码器模拟会话内实时切换。
        let mut encoder = Encoder::new()?;
        // 默认流畅档使用较小 JPEG。
        let (_, _, smooth) = encoder.encode(source.clone(), (1280, 720))?;
        // 切换高清后无需重建会话。
        let (_, _, hd) = encoder.encode(source.clone(), (1920, 1080))?;
        // 再切回流畅核验参数没有停留在高清。
        let (_, _, restored) = encoder.encode(source.clone(), (1280, 720))?;
        // 高清载荷增大是细节保留的预期代价。
        assert!(hd.len() > smooth.len());
        // 相同输入切回流畅产生相同编码结果。
        assert_eq!(smooth, restored);
        // 生产解码包含自动锐化。
        let mut decoder = Decoder::new()?;
        // 误差按全部 RGB 通道计算，alpha 不参与。
        let error = |decoded: &[u8]| -> u64 {
            decoded
                .as_chunks::<4>()
                .0
                .iter()
                .zip(source.pixels())
                .flat_map(|(actual, expected)| {
                    (0..3).map(move |channel| {
                        i32::from(actual[channel]) - i32::from(expected[channel])
                    })
                })
                .map(|delta| (delta * delta) as u64)
                .sum()
        };
        // 高清的色彩细节误差必须更小，而不只是增大文件。
        assert!(
            error(&decoder.decode(128, 128, &hd)?) < error(&decoder.decode(128, 128, &smooth)?)
        );
        // 图像头与声明不符时仍须拒绝，不能让滤镜掩盖校验失败。
        assert!(decoder.decode(127, 128, &hd).is_err());
        // 超过资源上限时不得分配锐化缓冲。
        assert!(decoder.decode(3840, 3840, &hd).is_err());
        // 所有结果均只使用合成图案。
        Ok(())
    }
}
