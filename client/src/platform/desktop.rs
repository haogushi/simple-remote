//! Windows/macOS 共用的安全库适配，不包含平台专有调用；原生差异由 xcap/enigo 处理。
use anyhow::{Context, Result, ensure};
// 引入共享桌面能力所需的明确依赖。
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
// 引入共享桌面能力所需的明确依赖。
use simple_remote_core::protocol::Input;
// 引入共享桌面能力所需的明确依赖。
use std::collections::HashSet;
// 采集对象不持有输入设备，允许在独立线程连续捕获画面。
pub struct Capture {
    // 原生桌面句柄归当前采集线程持有。
    binding: super::DesktopBinding,
    // 显示模式变化时至多每秒重枚举一次，避免长期持有 RDP 旧显示句柄。
    refreshed: std::time::Instant,
    // 显示器归属于采集线程。
    monitor: xcap::Monitor,
}
// 图像编码由后台独立模块负责。
impl Capture {
    // 认证完成后才允许创建采集器。
    pub fn open() -> Result<Self> {
        // 先绑定实际输入桌面，再枚举该会话内的显示输出。
        let binding = super::DesktopBinding::open()?;
        // 独立枚举避免跨线程共享原生显示句柄。
        let monitor = xcap::Monitor::all()?
            .into_iter()
            .find(|monitor| monitor.is_primary().unwrap_or(false))
            .context("没有可用的主显示器")?;
        // 对象只在当前采集线程使用。
        Ok(Self {
            binding,
            monitor,
            refreshed: std::time::Instant::now(),
        })
    }
    // 返回原生RGBA，不进行无意义放大或同步输入操作。
    pub fn frame(&mut self) -> Result<image::RgbaImage> {
        // 服务锁屏/解锁代数变化后丢弃旧显示器对象。
        if self.binding.refresh()? || self.refreshed.elapsed() >= std::time::Duration::from_secs(1)
        {
            self.monitor = primary_monitor()?;
            self.refreshed = std::time::Instant::now();
        }
        // 每个平台的采集仍通过各自独立实现。
        super::capture(&self.monitor)
    }
}

// 定义共享桌面能力的数据结构与状态边界。
pub struct Desktop {
    // 输入线程独立绑定当前桌面，不能借用采集线程的句柄。
    binding: super::DesktopBinding,
    // 频繁鼠标移动不重复查询四次原生显示模式。
    geometry: (i32, i32, u32, u32),
    // 每秒刷新一次，兼顾外部显示模式变化。
    geometry_at: std::time::Instant,
    // 声明或赋值共享桌面能力所需的明确状态。
    monitor: xcap::Monitor,
    // 处理已授权的键鼠输入或界面输入状态。
    input: Enigo,
    // 声明或赋值共享桌面能力所需的明确状态。
    keys: HashSet<String>,
    // 声明或赋值共享桌面能力所需的明确状态。
    buttons: HashSet<u8>,
    // 结束当前共享桌面能力分支或调用。
}
// 集中实现共享桌面能力的生命周期和行为。
impl Desktop {
    // 实现 open，封装共享桌面能力的当前操作。
    pub fn open() -> Result<Self> {
        // 输入专用桌面绑定必须保留注入权限，不能复用采集句柄的受限访问掩码。
        let binding = super::DesktopBinding::open_input()?;
        // 补充失败阶段或读取当前界面上下文。
        let monitors = xcap::Monitor::all().context("枚举显示器失败")?;
        // 执行当前共享桌面能力步骤并保持调用顺序。
        let monitor = monitors
            // 继续完成当前共享桌面能力调用并保留错误传播。
            .into_iter()
            // 继续完成当前共享桌面能力调用并保留错误传播。
            .find(|monitor| monitor.is_primary().unwrap_or(false))
            // 补充失败阶段或读取当前界面上下文。
            .context("没有可用的主显示器")?;
        // 处理已授权的键鼠输入或界面输入状态。
        let input =
            // 补充失败阶段或读取当前界面上下文。
            Enigo::new(&Settings::default()).context("输入权限不可用，请检查辅助功能授权")?;
        // 显示器位置和尺寸在输入线程初始化时获取一次。
        let geometry = (
            monitor.x()?,
            monitor.y()?,
            monitor.width()?,
            monitor.height()?,
        );
        // 向调用者返回当前共享桌面能力处理结果。
        Ok(Self {
            // 句柄直到输入对象销毁后才恢复原桌面。
            binding,
            // 后续移动只读取本地缓存。
            geometry,
            // 下一次刷新在一秒后。
            geometry_at: std::time::Instant::now(),
            // 执行当前共享桌面能力步骤并保持调用顺序。
            monitor,
            // 处理已授权的键鼠输入或界面输入状态。
            input,
            // 声明或赋值共享桌面能力所需的明确状态。
            keys: HashSet::new(),
            // 声明或赋值共享桌面能力所需的明确状态。
            buttons: HashSet::new(),
            // 结束当前共享桌面能力分支或调用。
        })
        // 结束当前共享桌面能力分支或调用。
    }
    // 实现 capture，封装共享桌面能力的当前操作。
    #[cfg(test)]
    // 旧JPEG参考编码只供既有交互检查，不进入生产低延迟流程。
    pub fn capture(&self) -> Result<(u32, u32, Vec<u8>)> {
        // 声明或赋值共享桌面能力所需的明确状态。
        let frame = super::capture(&self.monitor)?;
        // 拒绝不满足当前阶段约束的数据。
        ensure!(
            // 校验或使用画面宽度边界。
            frame.width() > 0
                // 校验或使用画面高度边界。
                && frame.height() > 0
                // 校验或使用画面宽度边界。
                && u64::from(frame.width()) * u64::from(frame.height()) <= 40_000_000,
            // 执行当前共享桌面能力步骤并保持调用顺序。
            "显示器尺寸超过限制" // 结束当前共享桌面能力分支或调用。
                                 // 结束当前共享桌面能力分支或调用。
        );
        // 声明或赋值共享桌面能力所需的明确状态。
        let image = image::DynamicImage::ImageRgba8(frame);
        // 执行当前共享桌面能力步骤并保持调用顺序。
        let scaled = image
            // 声明或赋值共享桌面能力所需的明确状态。
            .resize(1920, 1080, image::imageops::FilterType::Triangle)
            // 继续完成当前共享桌面能力调用并保留错误传播。
            .to_rgb8();
        // 传输或校验有界 JPEG 图像载荷。
        let mut jpeg = Vec::new();
        // 传输或校验有界 JPEG 图像载荷。
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 75).encode_image(&scaled)?;
        // 向调用者返回当前共享桌面能力处理结果。
        Ok((scaled.width(), scaled.height(), jpeg))
        // 结束当前共享桌面能力分支或调用。
    }
    // 实现 input，封装共享桌面能力的当前操作。
    pub fn input(&mut self, event: Input) -> Result<()> {
        // 输入工作线程已经在整批事件前刷新桌面，避免每次移动重复原生绑定。
        // 按当前状态选择共享桌面能力处理路径。
        match event {
            // 复制快捷键使用被控系统的修饰键，支持两端系统不同。
            Input::ClipboardShortcut(action) => self.clipboard_shortcut(action)?,
            // 声明或赋值共享桌面能力所需的明确状态。
            Input::Move { x, y } => {
                // 避免每个移动事件阻塞在EnumDisplaySettings上。
                if self.geometry_at.elapsed() >= std::time::Duration::from_secs(1) {
                    // 重新枚举可以替换 RDP 或显示模式变化后失效的对象。
                    self.monitor = primary_monitor()?;
                    // 外部切换显示模式时更新一次归一化映射。
                    self.geometry = (
                        self.monitor.x()?,
                        self.monitor.y()?,
                        self.monitor.width()?,
                        self.monitor.height()?,
                    );
                    // 原生查询不参与其余高频输入。
                    self.geometry_at = std::time::Instant::now();
                }
                // 拒绝不满足当前阶段约束的数据。
                ensure!(x.is_finite() && y.is_finite(), "鼠标坐标无效");
                // 执行当前共享桌面能力步骤并保持调用顺序。
                let px = self.geometry.0
                    + (x.clamp(0.0, 1.0) * self.geometry.2.saturating_sub(1) as f32) as i32;
                // 执行当前共享桌面能力步骤并保持调用顺序。
                let py = self.geometry.1
                    + (y.clamp(0.0, 1.0) * self.geometry.3.saturating_sub(1) as f32) as i32;
                // 处理已授权的键鼠输入或界面输入状态。
                self.input.move_mouse(px, py, Coordinate::Abs)?;
                // 结束当前共享桌面能力分支或调用。
            }
            // 声明或赋值共享桌面能力所需的明确状态。
            Input::Button { button, down } => {
                // 执行当前共享桌面能力步骤并保持调用顺序。
                let value = button_value(button)?;
                // 处理已授权的键鼠输入或界面输入状态。
                self.input.button(
                    // 执行当前共享桌面能力步骤并保持调用顺序。
                    value,
                    // 按当前状态选择共享桌面能力处理路径。
                    if down {
                        // 声明或赋值共享桌面能力所需的明确状态。
                        Direction::Press
                    // 处理当前条件未满足时的替代路径。
                    } else {
                        // 声明或赋值共享桌面能力所需的明确状态。
                        Direction::Release
                        // 结束当前共享桌面能力分支或调用。
                    },
                    // 执行当前共享桌面能力步骤并保持调用顺序。
                )?;
                // 按当前状态选择共享桌面能力处理路径。
                if down {
                    // 执行当前共享桌面能力步骤并保持调用顺序。
                    self.buttons.insert(button);
                // 处理当前条件未满足时的替代路径。
                } else {
                    // 执行当前共享桌面能力步骤并保持调用顺序。
                    self.buttons.remove(&button);
                    // 结束当前共享桌面能力分支或调用。
                }
                // 结束当前共享桌面能力分支或调用。
            }
            // 声明或赋值共享桌面能力所需的明确状态。
            Input::Scroll { x, y } => {
                // 处理已授权的键鼠输入或界面输入状态。
                self.input.scroll(x.clamp(-20, 20), Axis::Horizontal)?;
                // 处理已授权的键鼠输入或界面输入状态。
                self.input.scroll(y.clamp(-20, 20), Axis::Vertical)?;
                // 结束当前共享桌面能力分支或调用。
            }
            // 声明或赋值共享桌面能力所需的明确状态。
            Input::Key { key, down } => {
                // 按当前状态选择共享桌面能力处理路径。
                if let Some(value) = key_value(&key) {
                    // 处理已授权的键鼠输入或界面输入状态。
                    self.input.key(
                        // 执行当前共享桌面能力步骤并保持调用顺序。
                        value,
                        // 按当前状态选择共享桌面能力处理路径。
                        if down {
                            // 声明或赋值共享桌面能力所需的明确状态。
                            Direction::Press
                        // 处理当前条件未满足时的替代路径。
                        } else {
                            // 声明或赋值共享桌面能力所需的明确状态。
                            Direction::Release
                            // 结束当前共享桌面能力分支或调用。
                        },
                        // 执行当前共享桌面能力步骤并保持调用顺序。
                    )?;
                    // 按当前状态选择共享桌面能力处理路径。
                    if down {
                        // 执行当前共享桌面能力步骤并保持调用顺序。
                        self.keys.insert(key);
                    // 处理当前条件未满足时的替代路径。
                    } else {
                        // 执行当前共享桌面能力步骤并保持调用顺序。
                        self.keys.remove(&key);
                        // 结束当前共享桌面能力分支或调用。
                    }
                    // 结束当前共享桌面能力分支或调用。
                }
                // 结束当前共享桌面能力分支或调用。
            }
            // 声明或赋值共享桌面能力所需的明确状态。
            Input::Text(text) => {
                // 拒绝不满足当前阶段约束的数据。
                ensure!(text.len() <= 4096, "输入文本过长");
                // 处理已授权的键鼠输入或界面输入状态。
                self.input.text(&text)?;
                // 结束当前共享桌面能力分支或调用。
            } // 结束当前共享桌面能力分支或调用。
              // 结束当前共享桌面能力分支或调用。
        }
        // 向调用者返回当前共享桌面能力处理结果。
        Ok(())
        // 结束当前共享桌面能力分支或调用。
    }
    // 会话代数变化时释放按键，避免按下发生在切换前而抬起丢失。
    pub fn refresh(&mut self) -> Result<()> {
        if self.binding.refresh()? {
            self.release();
            self.monitor = primary_monitor()?;
            // 桌面切换后立即同步坐标，不依靠时间回退触发下一次刷新。
            self.geometry = (
                self.monitor.x()?,
                self.monitor.y()?,
                self.monitor.width()?,
                self.monitor.height()?,
            );
            self.geometry_at = std::time::Instant::now();
        }
        Ok(())
    }
    // 临时释放已按住修饰键，防止跨系统 Cmd 被当成 Windows 徽标键。
    fn clipboard_shortcut(
        &mut self,
        action: simple_remote_core::protocol::ClipboardAction,
    ) -> Result<()> {
        // 按键名称与现有输入状态一致，恢复时不丢失原按住状态。
        let held: Vec<_> = ["Control", "Super", "Shift", "Alt"]
            .into_iter()
            .filter(|name| self.keys.contains(*name))
            .filter_map(key_value)
            .collect();
        // 三个动作只映射到固定字符，不允许任意命令。
        let letter = match action {
            simple_remote_core::protocol::ClipboardAction::Copy => 'c',
            simple_remote_core::protocol::ClipboardAction::Cut => 'x',
            simple_remote_core::protocol::ClipboardAction::Paste => 'v',
        };
        // 先按被控平台的修饰键，再释放另一平台的键，避免释放 Windows 徽标键时弹出开始菜单。
        let native = super::clipboard_modifier();
        // 原本已经按住的 Ctrl/Cmd 在快捷键结束后仍应保持。
        let native_held = held.contains(&native);
        // 操作失败时也会走后面的修饰键释放与恢复。
        let result = (|| -> Result<()> {
            // 临时修饰键同时用于屏蔽单独释放 Super 的系统动作。
            self.input.key(native, Direction::Press)?;
            for key in &held {
                // 不释放即将用于组合键的当前原生修饰键。
                if *key != native {
                    self.input.key(*key, Direction::Release)?;
                }
            }
            self.input
                .key(super::shortcut_key(letter), Direction::Click)?;
            Ok(())
        })();
        // 原本持续按住的修饰键恢复到调用前状态。
        let restored = held
            .iter()
            .copied()
            .filter(|key| *key != native)
            .try_for_each(|key| self.input.key(key, Direction::Press))
            .map_err(anyhow::Error::from);
        // 跨系统恢复 Super 后标记它已经参与组合键，随后释放时不触发独立系统菜单。
        let mask = if native == Key::Control && !native_held && held.contains(&Key::Meta) {
            self.input
                .key(native, Direction::Release)
                .and_then(|()| self.input.key(native, Direction::Press))
                .map_err(anyhow::Error::from)
        } else {
            Ok(())
        };
        // 即使上一步失败也执行释放；原本按住的原生修饰键则恢复按住状态。
        let released = self
            .input
            .key(
                native,
                if native_held {
                    Direction::Press
                } else {
                    Direction::Release
                },
            )
            .map_err(anyhow::Error::from);
        // 任一步失败都让已有会话清理路径释放全部按键。
        result.and(restored).and(mask).and(released)
    }
    // 结束当前共享桌面能力分支或调用。
}
// 集中实现共享桌面能力的生命周期和行为。
impl Drop for Desktop {
    // 实现 drop，封装共享桌面能力的当前操作。
    fn drop(&mut self) {
        // 断开与资源重建复用同一释放路径。
        self.release();
    }
}
// 显式释放便于锁屏切换时立即清理，而不等待下一次远端事件。
impl Desktop {
    fn release(&mut self) {
        // 按有界流程遍历或等待共享桌面能力事件。
        for name in self.keys.drain() {
            // 按当前状态选择共享桌面能力处理路径。
            if let Some(key) = key_value(&name) {
                // 处理已授权的键鼠输入或界面输入状态。
                let _ = self.input.key(key, Direction::Release);
                // 结束当前共享桌面能力分支或调用。
            }
            // 结束当前共享桌面能力分支或调用。
        }
        // 按有界流程遍历或等待共享桌面能力事件。
        for button in self.buttons.drain() {
            // 按当前状态选择共享桌面能力处理路径。
            if let Ok(value) = button_value(button) {
                // 处理已授权的键鼠输入或界面输入状态。
                let _ = self.input.button(value, Direction::Release);
                // 结束当前共享桌面能力分支或调用。
            }
            // 结束当前共享桌面能力分支或调用。
        }
        // 结束当前共享桌面能力分支或调用。
    }
    // 结束当前共享桌面能力分支或调用。
}
// 显示拓扑可能在锁屏、RDP 连接或分辨率切换时改变。
fn primary_monitor() -> Result<xcap::Monitor> {
    xcap::Monitor::all()?
        .into_iter()
        .find(|monitor| monitor.is_primary().unwrap_or(false))
        .context("没有可用的主显示器")
}
// 实现 button_value，封装共享桌面能力的当前操作。
fn button_value(button: u8) -> Result<Button> {
    // 按当前状态选择共享桌面能力处理路径。
    match button {
        // 声明或赋值共享桌面能力所需的明确状态。
        0 => Ok(Button::Left),
        // 声明或赋值共享桌面能力所需的明确状态。
        1 => Ok(Button::Right),
        // 声明或赋值共享桌面能力所需的明确状态。
        2 => Ok(Button::Middle),
        // 终止当前失败路径并向调用者返回原因。
        _ => anyhow::bail!("未知鼠标按键"),
        // 结束当前共享桌面能力分支或调用。
    }
    // 结束当前共享桌面能力分支或调用。
}
// 实现 key_value，封装共享桌面能力的当前操作。
fn key_value(key: &str) -> Option<Key> {
    // 执行当前共享桌面能力步骤并保持调用顺序。
    Some(match key {
        // 声明或赋值共享桌面能力所需的明确状态。
        "ArrowUp" => Key::UpArrow,
        // 声明或赋值共享桌面能力所需的明确状态。
        "ArrowDown" => Key::DownArrow,
        // 声明或赋值共享桌面能力所需的明确状态。
        "ArrowLeft" => Key::LeftArrow,
        // 声明或赋值共享桌面能力所需的明确状态。
        "ArrowRight" => Key::RightArrow,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Enter" => Key::Return,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Escape" => Key::Escape,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Tab" => Key::Tab,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Backspace" => Key::Backspace,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Delete" => Key::Delete,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Home" => Key::Home,
        // 声明或赋值共享桌面能力所需的明确状态。
        "End" => Key::End,
        // 声明或赋值共享桌面能力所需的明确状态。
        "PageUp" => Key::PageUp,
        // 声明或赋值共享桌面能力所需的明确状态。
        "PageDown" => Key::PageDown,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Shift" => Key::Shift,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Control" => Key::Control,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Alt" => Key::Alt,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Super" => Key::Meta,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F1" => Key::F1,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F2" => Key::F2,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F3" => Key::F3,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F4" => Key::F4,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F5" => Key::F5,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F6" => Key::F6,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F7" => Key::F7,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F8" => Key::F8,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F9" => Key::F9,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F10" => Key::F10,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F11" => Key::F11,
        // 声明或赋值共享桌面能力所需的明确状态。
        "F12" => Key::F12,
        // 声明或赋值共享桌面能力所需的明确状态。
        "Space" => Key::Space,
        // 声明或赋值共享桌面能力所需的明确状态。
        value if value.chars().count() == 1 => super::shortcut_key(value.chars().next()?),
        // 执行当前共享桌面能力步骤并保持调用顺序。
        _ => return None,
        // 结束当前共享桌面能力分支或调用。
    })
    // 结束当前共享桌面能力分支或调用。
}

// 声明当前项的目标平台、派生能力或静态约束。
#[cfg(test)]
// 声明独立模块，保持职责与平台边界。
mod tests {
    // 引入共享桌面能力所需的明确依赖。
    use super::Desktop;
    // 引入共享桌面能力所需的明确依赖。
    use anyhow::Result;

    // 声明当前项的目标平台、派生能力或静态约束。
    #[test]
    // 声明当前项的目标平台、派生能力或静态约束。
    #[ignore = "需要已登录的真实桌面与系统采集/输入权限"]
    // 实现 real_desktop_capture_without_injecting_input，封装共享桌面能力的当前操作。
    fn real_desktop_capture_without_injecting_input() -> Result<()> {
        // 声明或赋值共享桌面能力所需的明确状态。
        let desktop = Desktop::open()?;
        // 校验或使用画面宽度边界。
        let (width, height, jpeg) = desktop.capture()?;
        // 校验或使用画面宽度边界。
        assert!(width > 0 && width <= 1920 && height > 0 && height <= 1080);
        // 传输或校验有界 JPEG 图像载荷。
        let image = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg)?;
        // 校验或使用画面宽度边界。
        assert_eq!((image.width(), image.height()), (width, height));
        // 输出 UTF-8 状态且不包含认证秘密。
        println!(
            // 校验或使用画面宽度边界。
            "真实桌面采集验证通过：{width}×{height}，JPEG {} 字节；未注入键鼠",
            // 传输或校验有界 JPEG 图像载荷。
            jpeg.len() // 结束当前共享桌面能力分支或调用。
                       // 结束当前共享桌面能力分支或调用。
        );
        // 向调用者返回当前共享桌面能力处理结果。
        Ok(())
        // 结束当前共享桌面能力分支或调用。
    }
    // 结束当前共享桌面能力分支或调用。
}
