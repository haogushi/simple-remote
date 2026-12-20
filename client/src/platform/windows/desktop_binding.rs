//! 每条采集或输入线程持有自己的桌面句柄；从不切换整个用户屏幕。
use anyhow::Result;
// RAII 句柄只通过 winsafe 安全方法操作。
use winsafe::{HDESK, co, guard::CloseDesktopGuard};
// 初始桌面是线程借用的句柄，不能在恢复前关闭。
use std::mem::ManuallyDrop;
// 句柄不跨线程共享，构造和销毁都发生在原生工作线程。
pub struct DesktopBinding {
    // 恢复原桌面后再释放我们打开的句柄。
    original: ManuallyDrop<CloseDesktopGuard>,
    // 当前已绑定的输入桌面属于本线程。
    current: Option<CloseDesktopGuard>,
    // 输入句柄必须持续保留播放权限，刷新桌面时不能降回采集权限。
    rights: co::DESKTOP_RIGHTS,
    // 服务会话事件决定输入状态何时失效。
    epoch: u64,
}
impl DesktopBinding {
    // 只能在设备密码认证成功后的工作线程调用。
    pub fn open() -> Result<Self> {
        Self::open_with(false)
    }
    // 输入使用独立权限边界；SYSTEM 令牌不能替代桌面句柄所授予的权限。
    pub fn open_input() -> Result<Self> {
        Self::open_with(true)
    }
    // 只向已认证的输入线程申请播放权限，不扩大采集或登录UI探测的权限。
    fn open_with(input: bool) -> Result<Self> {
        // 工作线程可能由运行时复用，不能继承前次 RDP 的显示几何。
        super::capture::reset();
        let original = HDESK::GetThreadDesktop(winsafe::GetCurrentThreadId())?;
        let mut value = Self {
            original,
            current: None,
            rights: access(input),
            epoch: super::unattended::epoch(),
        };
        value.refresh()?;
        Ok(value)
    }
    // 锁屏、UAC 和解锁均重新打开当前输入桌面，不能复用 Default 的旧句柄。
    pub fn refresh(&mut self) -> Result<bool> {
        let desktop = HDESK::OpenInputDesktop(None, false, self.rights)?;
        // 本线程不创建窗口或安装 hook，因此允许 SetThreadDesktop。
        desktop.SetThreadDesktop()?;
        // 新绑定成功后旧句柄才可释放；不调用 SwitchDesktop 解除锁屏。
        self.current = Some(desktop);
        let epoch = super::unattended::epoch();
        let changed = self.epoch != epoch;
        if changed {
            super::capture::reset();
        }
        self.epoch = epoch;
        Ok(changed)
    }
}
// 显式列出最小能力，不请求更改桌面ACL、所有者或记录用户输入的权限。
fn access(input: bool) -> co::DESKTOP_RIGHTS {
    let capture = co::DESKTOP_RIGHTS::READOBJECTS
        | co::DESKTOP_RIGHTS::WRITEOBJECTS
        | co::DESKTOP_RIGHTS::SWITCHDESKTOP
        | co::DESKTOP_RIGHTS::CREATEWINDOW;
    if input {
        // SendInput 所属线程的桌面句柄需要输入播放访问，单独 WRITEOBJECTS 不等价。
        capture | co::DESKTOP_RIGHTS::JOURNALPLAYBACK
    } else {
        capture
    }
}
impl Drop for DesktopBinding {
    // 线程结束前恢复借用桌面，关闭自有句柄不会留下原生资源。
    fn drop(&mut self) {
        let _ = self.original.SetThreadDesktop();
    }
}
// 纯权限回归只校验能力边界，不打开真实桌面或发送系统输入。
#[cfg(test)]
mod tests {
    use super::*;
    // 防止输入桌面再次误用只供采集的权限，同时禁止扩大到录制和修改ACL。
    #[test]
    fn input_desktop_requires_playback_without_capture_or_acl_expansion() {
        assert!(access(true).has(co::DESKTOP_RIGHTS::JOURNALPLAYBACK));
        assert!(!access(false).has(co::DESKTOP_RIGHTS::JOURNALPLAYBACK));
        for rights in [access(false), access(true)] {
            assert!(!rights.has(co::DESKTOP_RIGHTS::JOURNALRECORD));
            assert!(!rights.has(co::DESKTOP_RIGHTS::WRITE_DAC));
            assert!(!rights.has(co::DESKTOP_RIGHTS::WRITE_OWNER));
        }
    }
}
