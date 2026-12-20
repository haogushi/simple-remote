//! 远控采用自定义连接tab标题栏；全屏浮出菜单不改变画面尺寸。
use super::*;

// 标题栏和画面输入分开维护，避免隐藏菜单影响坐标。
impl App {
    // 每个活动连接对应独立原生视口。
    pub(super) fn remote(&mut self, context: &egui::Context) {
        // 没有活动连接时不保留空窗口。
        if !self.remote_open {
            return;
        }
        // 手动关闭与意外断线的重试行为明确区分。
        let mut close = false;
        // 自定义标题栏替代平台默认装饰。
        context.show_viewport_immediate(
            egui::ViewportId::from_hash_of("remote"),
            egui::ViewportBuilder::default()
                .with_title(format!("{} · Simple Remote", self.remote_device))
                .with_decorations(false)
                .with_inner_size([1100.0, 720.0])
                .with_min_inner_size([640.0, 400.0]),
            |root, _| {
                // 当前上下文属于远控视口。
                let context = root.ctx().clone();
                // 系统关闭请求同样属于手动断开。
                close |= context.input(|input| input.viewport().close_requested());
                // 原生状态决定本帧是否处于全屏。
                let fullscreen =
                    context.input(|input| input.viewport().fullscreen.unwrap_or(false));
                // 快捷键与右键菜单共用全屏切换，按键不会同时发送到远端。
                if context
                    .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F11))
                {
                    // 原生窗口异步切换状态，不改变远端分辨率。
                    context.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                    // 避免沿用上次全屏的悬停外框。
                    self.remote_bar.reset();
                }
                // 宽触发带唤出，真实顶栏内保持悬停，离开一秒后才隐藏。
                let show_bar = self
                    .remote_bar
                    .show(&context, fullscreen, self.remote_menu_open);
                // 没有视频刷新或鼠标事件时也能按时处理隐藏宽限期。
                if fullscreen && show_bar {
                    context.request_repaint_after(std::time::Duration::from_millis(50));
                }
                // 普通窗口栏占据自己的布局高度。
                if !fullscreen {
                    // 自定义连接tab、菜单和窗口操作位于同一栏。
                    egui::Panel::top("remote-titlebar")
                        .exact_size(chrome::HEIGHT)
                        .frame(chrome::frame())
                        .show(root, |ui| self.remote_toolbar(ui, &mut close));
                }
                // 全屏画面始终使用整块视口，浮动栏不会挤压画面。
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(root, |ui| {
                        // 没有新帧时保留等待反馈。
                        if let Some(texture) = self.texture.clone() {
                            // 显示比例独立于远端分辨率，双轴使用相同倍率。
                            let size = self
                                .remote_scale
                                .size(texture.size_vec2(), ui.available_size());
                            // 放大超过窗口时仅由本地滚动条平移，拖动与滚轮留给远端。
                            let (response, visible_rect) = egui::ScrollArea::both()
                                .id_salt("remote-picture-scroll")
                                .auto_shrink([false, false])
                                .scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR)
                                .show_viewport(ui, |ui, viewport| {
                                    // 内容至少填满可见区，小画面保持居中。
                                    let (content, _) = ui.allocate_exact_size(
                                        size.max(viewport.size()),
                                        egui::Sense::hover(),
                                    );
                                    // 滚动后仍保留完整图像外框，输入按整幅画面归一化。
                                    let rect = egui::Rect::from_min_size(
                                        content.min
                                            + (viewport.size() - size).max(egui::Vec2::ZERO) * 0.5,
                                        size,
                                    );
                                    // 线性采样适合非整数缩放，锐化已在独立解码线程完成。
                                    let response = ui.put(
                                        rect,
                                        egui::Image::new(&texture)
                                            .fit_to_exact_size(size)
                                            .sense(egui::Sense::click_and_drag()),
                                    );
                                    // 裁剪部分与滚动条不接收远端点击。
                                    let visible = rect.intersect(ui.clip_rect());
                                    // 返回完整图像响应及可见命中范围。
                                    (response, visible)
                                })
                                .inner;
                            // 点击画面取得键盘焦点。
                            if response.clicked() {
                                response.request_focus();
                            }
                            // 浮动标题栏覆盖部分画面时不能把菜单点击发送给远端。
                            let over_bar = fullscreen
                                && show_bar
                                && context.input(|input| {
                                    input
                                        .pointer
                                        .hover_pos()
                                        .is_some_and(|point| self.remote_bar.contains(point))
                                });
                            // 重连期间禁止积累输入。
                            self.remote_input(
                                &context,
                                &response,
                                visible_rect,
                                over_bar || self.remote_menu_open || self.reconnecting.is_some(),
                            );
                        } else {
                            // 首帧到达之前保持小型等待提示。
                            ui.spinner();
                        }
                    });
                // 全屏标题栏位于前景浮层，不参加画面布局。
                if fullscreen && show_bar {
                    // 明确使用前景层并固定在窗口最顶部。
                    let bar = egui::Area::new(egui::Id::unique("fullscreen-titlebar"))
                        .fixed_pos(context.content_rect().left_top())
                        // 固定浮层不允许拖动后脱离顶部触发位置。
                        .movable(false)
                        .order(egui::Order::Foreground)
                        .show(&context, |ui| {
                            // 浮层宽度始终与完整视口一致。
                            ui.set_width((context.content_rect().width() - 16.0).max(1.0));
                            // 黑金背景为画面提供清晰对比。
                            chrome::frame().show(ui, |ui| self.remote_toolbar(ui, &mut close));
                        });
                    // 下一帧按实际外框命中，包含缩放、字体和上下边距。
                    self.remote_bar.record_rect(bar.response.rect);
                }
                // 断线提示覆盖旧画面，取消操作会禁止后续重试。
                if let Some(message) = self.reconnecting.clone() {
                    // 居中提示不改变画面大小。
                    egui::Area::new(egui::Id::unique("remote-reconnecting"))
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .order(egui::Order::Foreground)
                        .show(&context, |ui| {
                            // 文本和取消入口使用主题一致的弹层。
                            egui::Frame::popup(ui.style())
                                .inner_margin(16)
                                .show(ui, |ui| {
                                    // 限制错误原因的显示宽度。
                                    ui.set_max_width(420.0);
                                    // 明确显示当前第几次恢复。
                                    ui.spinner();
                                    ui.label(message);
                                    // 取消属于用户手动断开。
                                    if ui.button("取消重连").clicked() {
                                        close = true;
                                    }
                                });
                        });
                }
            },
        );
        // 所有菜单和关闭按钮共用同一手动断开路径。
        if close {
            // 取消令牌立即打断连接中或正在重试的任务。
            self.command(Command::Disconnect);
            // 手动结束优先于任何已经排队的恢复通知。
            self.connection_requested = false;
            // 取消覆盖层同时关闭，不等待后台网络返回。
            self.reconnecting = None;
            // 隐藏当前视口，不自动重新打开。
            self.remote_open = false;
            // 下次连接重新初始化浮层状态。
            self.remote_menu_open = false;
            self.remote_bar.reset();
            // 关闭时清除可能尚未释放的粘贴快捷键状态。
            self.remote_clipboard_keys = super::clipboard_keys::ClipboardKeys::default();
        }
    }
    // 标题栏把连接tab、右键菜单和原生窗口控制整合到一行。
    fn remote_toolbar(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        // 限制整行高度和按钮边距，避免顶部占据过多画面。
        chrome::compact(ui);
        // 背景支持拖动和双击最大化，后绘制控件拥有点击优先级。
        super::chrome::drag_region(ui);
        // 标题栏横向排布，避免额外独立tab栏。
        ui.horizontal(|ui| {
            // 当前连接作为可右键的tab展示。
            let tab = ui.add(
                // 当前会话仅一项，暗底金字避免选中金底与文字混成方块。
                egui::Button::new(
                    egui::RichText::new(&self.remote_device)
                        .color(theme::GOLD)
                        .strong(),
                )
                .fill(egui::Color32::from_rgb(33, 29, 22))
                .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(86, 71, 43))),
            );
            // 右键连接tab即可调整画面尺寸或断开。
            let context_menu = tab.context_menu(|ui| self.remote_menu(ui, close));
            // 菜单展开时全屏栏不会因鼠标离开顶部而消失。
            self.remote_menu_open = context_menu.is_some();
            // 当前真实路径便于判断是否已通过P2P。
            ui.weak(if self.direct { "P2P" } else { "中继" });
            // 统计来自实际业务链路，不把采集或解码耗时混作网络延迟。
            if let Some((fps, rtt, encode, decode)) = self.remote_stats {
                // 顶部仅展示用户最常用的FPS和往返时间。
                ui.weak(format!("{fps} FPS · {rtt} ms"))
                    .on_hover_text(format!(
                        "业务往返：{rtt} ms\n采集和编码：{encode} ms\n解码和自动锐化：{decode} ms"
                    ));
            }
            // 关闭、最大化、最小化保持在最右侧。
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // 远控窗口的关闭操作表示手动断开而不是托盘隐藏。
                *close |= super::chrome::controls(ui);
            });
        });
    }
    // 会话操作统一放在连接tab右键菜单，不设置独立菜单按钮。
    fn remote_menu(&mut self, ui: &mut egui::Ui, close: &mut bool) {
        // 画质优先于显示缩放，分别控制网络载荷与本地显示大小。
        ui.menu_button("画质", |ui| {
            // 两档复用既有分辨率控制，编码器同步切换压缩质量与色度。
            for (label, size) in [
                ("流畅（720p）", (1280, 720)),
                ("高清（1080p）", (1920, 1080)),
            ] {
                // 重选同一档位不增加控制消息。
                if ui
                    .selectable_label(self.stream_size == size, label)
                    .clicked()
                {
                    // 重连沿用用户当前选择，程序启动默认流畅。
                    self.stream_size = size;
                    // 画质仅在已认证的独立控制方向协商。
                    self.command(Command::Resolution(size.0, size.1));
                    // 完成选择后恢复画面交互。
                    ui.close();
                }
            }
        });
        // 缩放与全屏统一放在连接 tab 右键菜单，顶部不增加独立操作按钮。
        ui.menu_button("画面缩放", |ui| {
            // 适应模式自动等比放大或缩小到当前窗口。
            for (label, scale) in [
                ("等比适应窗口", remote_scale::RemoteScale::Fit),
                ("100%", remote_scale::RemoteScale::Percent(100)),
                ("125%", remote_scale::RemoteScale::Percent(125)),
                ("150%", remote_scale::RemoteScale::Percent(150)),
                ("175%", remote_scale::RemoteScale::Percent(175)),
                ("200%", remote_scale::RemoteScale::Percent(200)),
            ] {
                // 本地缩放不发送网络分辨率调整请求。
                if ui
                    .selectable_label(self.remote_scale == scale, label)
                    .clicked()
                {
                    // 放大后通过滚动条查看超出窗口的区域。
                    self.remote_scale = scale;
                    // 关闭菜单并恢复画面交互。
                    ui.close();
                }
            }
        });
        // 进入和退出全屏都根据真实原生视口状态决定。
        let fullscreen = ui
            .ctx()
            .input(|input| input.viewport().fullscreen.unwrap_or(false));
        // 全屏菜单在顶部浮栏的同一连接 tab 中始终可用。
        if ui
            .button(if fullscreen {
                "退出全屏    F11"
            } else {
                "全屏    F11"
            })
            .clicked()
        {
            // 系统负责全屏切换，画面继续等比呈现。
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
            // 切换时清除旧的栏位置及悬停状态。
            self.remote_bar.reset();
            // 操作完成后关闭整个会话菜单。
            ui.close();
        }
        // 选择传输尺寸，降低负载时不改动远端系统显示设置。
        ui.menu_button("画面分辨率", |ui| {
            // 预设覆盖常用低延迟和高分辨率场景。
            for (label, size) in [
                ("1280 × 720", (1280, 720)),
                ("1600 × 900", (1600, 900)),
                ("1920 × 1080", (1920, 1080)),
                ("原始比例，最高4K", (3840, 2160)),
            ] {
                // 重选当前尺寸不会产生额外控制请求。
                if ui
                    .selectable_label(self.stream_size == size, label)
                    .clicked()
                {
                    // UI记录当前选择，后续重连继续使用。
                    self.stream_size = size;
                    // 网络控制方向独立发送，不等待下一帧图像。
                    self.command(Command::Resolution(size.0, size.1));
                    // 完成选择后关闭菜单。
                    ui.close();
                }
            }
        });
        // 将破坏性会话操作与画质选择清晰分隔。
        ui.separator();
        // 明确手动断开不能触发自动重连。
        if ui.button("断开连接").clicked() {
            *close = true;
            ui.close();
        }
    }
    // UI只收集输入；后台按4ms独立发送。
    fn remote_input(
        &mut self,
        context: &egui::Context,
        response: &egui::Response,
        visible_rect: egui::Rect,
        blocked: bool,
    ) {
        // 当前帧的小批次保持事件先后关系。
        let mut events = Vec::new();
        // 菜单和重连状态下不向远端传递键鼠。
        let (raw_focus, window_focus) =
            context.input(|input| (input.focused, super::input_focus::focused(input)));
        if window_focus && !blocked {
            // 修饰键转换用真实状态，支持跨系统快捷键。
            let modifiers = context.input(|input| input.modifiers);
            // 只有变化的修饰键才产生事件。
            for (name, old, new) in [
                ("Shift", self.modifiers.shift, modifiers.shift),
                ("Control", self.modifiers.ctrl, modifiers.ctrl),
                ("Alt", self.modifiers.alt, modifiers.alt),
                ("Super", self.modifiers.mac_cmd, modifiers.mac_cmd),
            ] {
                // 按下与释放必须成对传输。
                if old != new {
                    events.push(Input::Key {
                        key: name.into(),
                        down: new,
                    });
                }
            }
            // 保存当前状态以便焦点丢失时释放。
            self.modifiers = modifiers;
            // 读取本视口事件，不访问其他窗口输入。
            for event in context.input(|input| input.events.clone()) {
                // 框架已转换的复制/剪切/粘贴仍需发送到被控应用。
                let (handled, action) = self.remote_clipboard_keys.handle(&event);
                // 固定动作由被控系统选择原生组合键。
                if let Some(action) = action {
                    events.push(Input::ClipboardShortcut(action));
                }
                // 不重复发送已消费事件对应的普通键。
                if handled {
                    continue;
                }
                // 图像坐标只在实际图像区域内归一化。
                match event {
                    // 拖动离开图像时坐标仍限制在有效边界。
                    egui::Event::PointerMoved(point)
                        if visible_rect.contains(point) || response.dragged() =>
                    {
                        // 用完整图像坐标映射，包括放大后滚出窗口的区域。
                        let (x, y) = remote_scale::normalized_pointer(response.rect, point);
                        // 拖动坐标由统一函数限制到远端有效范围。
                        events.push(Input::Move { x, y })
                    }
                    // 三键输入保持已有语义。
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        ..
                    } if visible_rect.contains(pos) || !pressed => {
                        // 不把未知额外按钮误映射为主键。
                        let button = match button {
                            egui::PointerButton::Primary => 0,
                            egui::PointerButton::Secondary => 1,
                            egui::PointerButton::Middle => 2,
                            _ => continue,
                        };
                        // 滚动画面后即使鼠标没移动，按下也先同步新的远端位置。
                        if pressed {
                            // 映射基准仍为完整图像，不用可见区代替。
                            let (x, y) = remote_scale::normalized_pointer(response.rect, pos);
                            // 移动与按下在同一批次按顺序发送。
                            events.push(Input::Move { x, y });
                        }
                        // 被控端会在退出时释放尚未释放的按键。
                        events.push(Input::Button {
                            button,
                            down: pressed,
                        });
                    }
                    // 滚动只作用于鼠标所在画面。
                    egui::Event::MouseWheel { delta, .. } if response.hovered() => {
                        events.push(Input::Scroll {
                            x: (-delta.x / 15.0) as i32,
                            y: (-delta.y / 15.0) as i32,
                        })
                    }
                    // 普通文字与组合快捷键分开，避免重复输入。
                    egui::Event::Text(text)
                        if !modifiers.ctrl && !modifiers.mac_cmd && !modifiers.alt =>
                    {
                        events.push(Input::Text(text))
                    }
                    // 重复按键由实际输入系统决定，不重放UI重复事件。
                    egui::Event::Key {
                        key,
                        pressed,
                        repeat,
                        ..
                    } if !repeat => {
                        // 统一已有的协议按键命名。
                        let name = format!("{key:?}");
                        // 字符通常由文本事件发送，快捷键使用物理按键路径。
                        let printable = name.len() == 1 || matches!(key, egui::Key::Space);
                        // 非文本键和组合键保留按下/释放语义。
                        if !printable || modifiers.ctrl || modifiers.mac_cmd || modifiers.alt {
                            // ASCII快捷键使用小写规范化后由平台映射。
                            events.push(Input::Key {
                                key: if name.len() == 1 {
                                    name.to_lowercase()
                                } else {
                                    name
                                },
                                down: pressed,
                            });
                        }
                    }
                    // 其他原生UI事件不进入远端。
                    _ => {}
                }
            }
        } else {
            // 离开画面或切菜单时释放所有普通键和修饰键。
            for key in self.remote_keys.drain() {
                events.push(Input::Key { key, down: false });
            }
            // 菜单遮挡期间也不能遗留远端鼠标按住状态。
            for (button, down) in self.remote_buttons.iter_mut().enumerate() {
                if *down {
                    events.push(Input::Button {
                        button: button as u8,
                        down: false,
                    });
                    *down = false;
                }
            }
            // 下次取得焦点重新同步修饰状态。
            self.modifiers = egui::Modifiers::default();
        }
        // 诊断仅含焦点、屏蔽状态和事件数量，不能写入任何键值或文本。
        crate::backend::input_diagnostics::CONTROLLER.collect(
            events.len(),
            raw_focus,
            window_focus,
            blocked,
        );
        // 记录已提交的按下状态，焦点变化时可以完整释放。
        for event in &events {
            // 文本与移动不产生持续按住状态。
            match event {
                // 普通键和修饰键统一管理。
                Input::Key { key, down } => {
                    if *down {
                        self.remote_keys.insert(key.clone());
                    } else {
                        self.remote_keys.remove(key);
                    }
                }
                // 鼠标只维护三个明确按钮。
                Input::Button { button, down } if *button < 3 => {
                    self.remote_buttons[usize::from(*button)] = *down
                }
                // 其余输入无需释放。
                _ => {}
            }
        }
        // 过载时结束会话，不能静默丢掉释放键导致远端卡住。
        let mut overflow = false;
        // 网络线程每4ms取走批次，锁不跨任何异步操作。
        if let Ok(mut pending) = self.inputs.lock() {
            // 连续鼠标移动只保留最后位置，不跨越点击合并。
            for event in events {
                // 鼠标连续移动可以安全替换队尾同类事件。
                if matches!(event, Input::Move { .. })
                    && pending
                        .last()
                        .is_some_and(|last| matches!(last, Input::Move { .. }))
                {
                    pending.pop();
                }
                // 输入队列保持资源上限。
                if pending.len() < 256 {
                    pending.push(event);
                } else {
                    overflow = true;
                    break;
                }
            }
        }
        // 后台结束时输入对象Drop会释放所有仍按住的键。
        if overflow {
            self.command(Command::Disconnect);
            self.status = "输入处理过载，已结束连接以释放按键".into();
        }
    }
}
