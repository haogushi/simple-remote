//! 远控显示比例仅改变本地画面尺寸，始终保持源画面宽高比。
use super::egui;

// 默认适应窗口，固定倍率用于放大查看；选项由右键菜单提供。
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum RemoteScale {
    // 自动填满可用区内的最大等比矩形，允许放大小画面。
    #[default]
    Fit,
    // 固定倍率以源像素对应的逻辑尺寸为基准。
    Percent(u16),
}
// 窗口缩放和全屏复用相同尺寸计算。
impl RemoteScale {
    // 输入源尺寸来自已校验的纹理，输出绝不拉伸其中一轴。
    pub(super) fn size(self, source: egui::Vec2, available: egui::Vec2) -> egui::Vec2 {
        // 两个方向始终共享唯一的倍率。
        let factor = match self {
            // 极小窗口保持正尺寸，避免输入归一化除零。
            Self::Fit => (available.x / source.x)
                .min(available.y / source.y)
                .max(0.001),
            // 内部约束同样限制到菜单支持的最大两倍。
            Self::Percent(percent) => f32::from(percent.clamp(25, 200)) / 100.0,
        };
        // 画面黑边由调用者居中分配，不计入远端鼠标坐标。
        source * factor
    }
}

// 滚动画面后仍以完整图像外框映射坐标，不能以可见裁剪区重新计算。
pub(super) fn normalized_pointer(rect: egui::Rect, point: egui::Pos2) -> (f32, f32) {
    // 拖动离开画面时限制到远端边缘，不产生负值或大于一的输入。
    (
        ((point.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
        ((point.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
    )
}

// 合成尺寸覆盖横屏、竖屏、放大及超过窗口的显示范围。
#[cfg(test)]
mod tests {
    // 尺寸校验不依赖真实窗口、屏幕或用户实例。
    use super::{RemoteScale, egui};

    // 拉伸窗口和切换倍率都必须保持宽高比，适应模式还必须完整可见。
    #[test]
    fn aspect_ratio_survives_fit_enlargement_and_fixed_zoom() {
        // 包含窄窗口及竖屏源，防止只按横屏处理。
        for source in [egui::vec2(1920.0, 1080.0), egui::vec2(600.0, 900.0)] {
            // 可用区域分别小于和大于源图像。
            for available in [egui::vec2(640.0, 480.0), egui::vec2(3840.0, 2160.0)] {
                // 固定倍率允许超出窗口，由本地滚动条查看。
                for mode in [
                    RemoteScale::Fit,
                    RemoteScale::Percent(100),
                    RemoteScale::Percent(200),
                ] {
                    // 实际显示尺寸与生产代码保持一致。
                    let size = mode.size(source, available);
                    // 双轴倍率必须完全一致，避免压扁或拉长画面。
                    assert!((size.x / source.x - size.y / source.y).abs() < 0.0001);
                    // 适应窗口必须让完整画面位于可用区内。
                    if mode == RemoteScale::Fit {
                        // 两个方向都不允许溢出窗口。
                        assert!(size.x <= available.x + 0.01 && size.y <= available.y + 0.01);
                    }
                }
            }
        }
        // 小画面自动放大到窗口，不限制为只能缩小。
        assert_eq!(
            RemoteScale::Fit.size(egui::vec2(640.0, 360.0), egui::vec2(1280.0, 800.0)),
            egui::vec2(1280.0, 720.0)
        );
    }

    // 放大、平移和黑边均不能造成点击位置偏移。
    #[test]
    fn scrolled_zoom_maps_against_full_image() {
        // 两倍放大后，图像左上角已滚出视口。
        let rect =
            egui::Rect::from_min_size(egui::pos2(-960.0, -540.0), egui::vec2(3840.0, 2160.0));
        // 可见区左上角实际对应远端四分之一位置。
        assert_eq!(
            super::normalized_pointer(rect, egui::Pos2::ZERO),
            (0.25, 0.25)
        );
        // 可见区中的画面中心保持远端中心。
        assert_eq!(super::normalized_pointer(rect, rect.center()), (0.5, 0.5));
        // 拖动超出完整画面时限制到右下角。
        assert_eq!(
            super::normalized_pointer(rect, rect.max + egui::vec2(20.0, 20.0)),
            (1.0, 1.0)
        );
    }
}
