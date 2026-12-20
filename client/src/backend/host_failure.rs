//! 被控失败只向系统服务传递固定阶段、错误类别和数字代码，不传原始错误正文。
use serde::{Deserialize, Serialize};
// 阶段作为 anyhow 上下文保留，底层错误仍由原调用者处理。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Stage {
    // 节点票据及中继接入失败还未进行设备密码认证。
    Relay,
    // Noise 握手失败不能一概断言为密码错误。
    Authentication,
    // 直连协商仍可能安全回退到中继。
    Transport,
    // 两端客户端流版本必须相容。
    StreamVersion,
    // 上次卡住的采集或输入线程仍占用有限额度。
    NativeThreads,
    // Windows 会话接管和桌面门控均发生在认证之后。
    DesktopPreparation,
    // 原生显示采集与编码共用该失败边界。
    Capture,
    // 输入失败独立于视频，不能误报为显示故障。
    Input,
    // 远端关闭或业务心跳失效属于网络方向。
    ControlReceive,
    // 视频、剪贴板及心跳由唯一写端发送。
    StreamSend,
    // 未标记错误保留明确的兜底，不猜测密码或权限。
    #[cfg(any(target_os = "windows", test))]
    Unknown,
}
impl std::fmt::Display for Stage {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::Relay => "节点中继接入失败",
            Self::Authentication => "设备认证未完成，请核对六位设备密码和连接状态",
            Self::Transport => "设备传输协商失败",
            Self::StreamVersion => "桌面流协商失败，请确认两端客户端版本一致",
            Self::NativeThreads => "上次桌面采集或输入尚未退出",
            Self::DesktopPreparation => {
                "Windows 桌面准备失败，请查看 desktop-state.log 和 windows-login-state.log"
            }
            Self::Capture => "桌面采集或编码失败，请检查当前登录会话和显示输出",
            Self::Input => "桌面输入初始化或执行失败，请检查当前输入桌面权限",
            Self::ControlReceive => "控制消息接收中断",
            Self::StreamSend => "桌面流发送中断",
            #[cfg(any(target_os = "windows", test))]
            Self::Unknown => "被控会话发生未分类故障",
        })
    }
}
// 仅枚举固定错误类别，不能把配置、文件名或协议正文装进回执。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg(any(target_os = "windows", test))]
pub(crate) enum Kind {
    Timeout,
    ConnectionClosed,
    // 仅保留错误类型，不复制可能含输入详情的原文。
    InputRejected,
    // 原生库也会把显示尺寸读取失败归入Simulate，不能误报为系统拒绝注入。
    InputDisplayUnavailable,
    InputPositionUnavailable,
    InputMapping,
    InputInvalid,
    Other,
}
// 可跨本机系统权限边界传输的完整失败摘要。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg(any(target_os = "windows", test))]
pub(crate) struct Failure {
    pub stage: Stage,
    pub kind: Kind,
    pub os_error: Option<i32>,
}
#[cfg(any(target_os = "windows", test))]
impl Failure {
    // 从类型和上下文提取，绝不扫描或复制任意错误文本。
    pub fn from_error(error: &anyhow::Error) -> Self {
        let io = error
            .chain()
            .find_map(|source| source.downcast_ref::<std::io::Error>());
        let kind = if error.is::<tokio::time::error::Elapsed>()
            || io.is_some_and(|error| error.kind() == std::io::ErrorKind::TimedOut)
        {
            Kind::Timeout
        } else if io.is_some_and(|error| {
            matches!(
                error.kind(),
                std::io::ErrorKind::UnexpectedEof
                    | std::io::ErrorKind::BrokenPipe
                    | std::io::ErrorKind::ConnectionReset
                    | std::io::ErrorKind::ConnectionAborted
            )
        }) {
            Kind::ConnectionClosed
        } else if let Some(input) = error.downcast_ref::<enigo::InputError>() {
            match input {
                // 仅匹配库的固定错误标签，未知正文与任何用户输入均不进入回执。
                enigo::InputError::Simulate("could not get the dimensions of the screen") => {
                    Kind::InputDisplayUnavailable
                }
                enigo::InputError::Simulate("could not get the current mouse location") => {
                    Kind::InputPositionUnavailable
                }
                enigo::InputError::Mapping(_)
                | enigo::InputError::Unmapping(_)
                | enigo::InputError::NoEmptyKeycodes => Kind::InputMapping,
                enigo::InputError::InvalidInput(_) => Kind::InputInvalid,
                enigo::InputError::Simulate(_) => Kind::InputRejected,
            }
        } else {
            Kind::Other
        };
        Self {
            stage: error
                .downcast_ref::<Stage>()
                .copied()
                .unwrap_or(Stage::Unknown),
            kind,
            os_error: io.and_then(std::io::Error::raw_os_error),
        }
    }
}
#[cfg(any(target_os = "windows", test))]
impl std::fmt::Display for Failure {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(output, "{}", self.stage)?;
        match self.kind {
            Kind::Timeout => output.write_str("；等待超时")?,
            Kind::ConnectionClosed => output.write_str("；连接已关闭")?,
            Kind::InputRejected => output.write_str("；系统输入接口拒绝执行")?,
            Kind::InputDisplayUnavailable => {
                output.write_str("；输入线程无法读取显示尺寸，请检查当前会话显示输出")?
            }
            Kind::InputPositionUnavailable => output.write_str("；输入线程无法读取当前鼠标位置")?,
            Kind::InputMapping => output.write_str("；当前键盘布局无法完成按键映射")?,
            Kind::InputInvalid => output.write_str("；输入适配参数无效")?,
            Kind::Other => {}
        }
        if let Some(code) = self.os_error {
            write!(output, "；系统错误码={code}")?;
        }
        Ok(())
    }
}
// 服务返回摘要本身，不附带可能含敏感内容的原始 source。
#[cfg(any(target_os = "windows", test))]
impl std::error::Error for Failure {}
// 回归只使用合成秘密和错误，不操作真实桌面或凭据。
#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    // 阶段与错误码必须保留，Display、Debug、序列化和 source 均不能携带秘密。
    #[test]
    fn preserves_stage_and_numeric_code_without_error_text() -> anyhow::Result<()> {
        let error = Err::<(), _>(std::io::Error::from_raw_os_error(233))
            .context("synthetic-device-password-and-auth-key")
            .context(Stage::ControlReceive)
            .err()
            .ok_or_else(|| anyhow::anyhow!("应包含合成错误"))?;
        let report = Failure::from_error(&error);
        assert_eq!(report.stage, Stage::ControlReceive);
        assert_eq!(report.os_error, Some(233));
        let json = serde_json::to_string(&report)?;
        assert!(!format!("{report} {report:?} {json}").contains("synthetic-device"));
        assert_eq!(serde_json::from_str::<Failure>(&json)?, report);
        assert!(std::error::Error::source(&report).is_none());
        Ok(())
    }
    // EOF 与超时应区分，且两者都不能误称为设备密码错误。
    #[test]
    fn separates_timeout_from_peer_close() {
        let timeout = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::TimedOut))
            .context(Stage::Capture);
        let closed = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
            .context(Stage::ControlReceive);
        assert_eq!(Failure::from_error(&timeout).kind, Kind::Timeout);
        assert_eq!(Failure::from_error(&closed).kind, Kind::ConnectionClosed);
        // 原生输入错误即使附带合成秘密，也只保留固定类别。
        let rejected = anyhow::Error::new(enigo::InputError::Simulate("synthetic-input-secret"))
            .context(Stage::Input);
        let report = Failure::from_error(&rejected);
        assert_eq!(report.kind, Kind::InputRejected);
        assert!(!format!("{report} {report:?}").contains("synthetic-input-secret"));
    }
    // 相同库错误类型中的显示故障与注入拒绝必须分开，映射/参数错误不泄露用户内容。
    #[test]
    fn distinguishes_unavailable_display_from_rejected_input_without_payloads() -> anyhow::Result<()>
    {
        for (source, kind) in [
            (
                enigo::InputError::Simulate("could not get the dimensions of the screen"),
                Kind::InputDisplayUnavailable,
            ),
            (
                enigo::InputError::Simulate("could not get the current mouse location"),
                Kind::InputPositionUnavailable,
            ),
            (
                enigo::InputError::Mapping("synthetic-private-key-text".into()),
                Kind::InputMapping,
            ),
            (
                enigo::InputError::InvalidInput("synthetic-private-key-text"),
                Kind::InputInvalid,
            ),
        ] {
            let error = anyhow::Error::new(source).context(Stage::Input);
            let report = Failure::from_error(&error);
            assert_eq!(report.kind, kind);
            assert!(
                !format!("{report} {report:?} {}", serde_json::to_string(&report)?)
                    .contains("synthetic-private-key-text")
            );
        }
        Ok(())
    }
}
