//! 有界会话选择状态机；测试仅传入模拟事件，不触碰用户 Windows 会话。
use std::collections::BTreeMap;
// 状态机使用平台无关事件，原生 WTS 类型仅留在服务模块。
#[derive(Clone, Copy)]
pub enum Change {
    // 连接后可优先选择原用户的会话。
    Connect,
    // RDP 断开后保留原会话，认证后再恢复其控制台输出。
    Disconnect,
    // 锁屏阻止剪贴板继续访问普通用户内容。
    Lock,
    // 登录或解锁后允许同一用户的剪贴板。
    Unlock,
    // 注销和销毁不能复用旧会话状态。
    Logoff,
}
// 每台设备只保存最多64个会话的状态。
#[derive(Default)]
pub struct Policy {
    // 最近由本机界面确认的用户会话。
    preferred: Option<u32>,
    // 状态只来自实际 WTS 事件，断开本身不等于已确认锁屏。
    sessions: BTreeMap<u32, Session>,
    // 即使会话编号重用，也不能复用旧桌面状态。
    epoch: u64,
}
// 锁屏证据和连接状态分开，防止接管时误用之前的旧锁屏事件。
#[derive(Default)]
struct Session {
    // 表示当前有 RDP 或控制台输出连接。
    connected: bool,
    // 只有实际登录/解锁事件允许剪贴板。
    unlocked: bool,
    // 最新事件用于选择最近使用的同一用户会话。
    epoch: u64,
    // 只记录真实 SessionLock，不由 Disconnect 推断。
    locked_at: u64,
}
// 选择结果同时作为辅助进程桌面更新消息。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Selection {
    // Session 0 永远不作为交互目标。
    pub session: u32,
    // 只允许已确认解锁且用户匹配的剪贴板。
    pub clipboard: bool,
    // 锁屏切换需要释放按键并重建桌面资源。
    pub epoch: u64,
    // 空控制台不能代替原 RDP，会话需要认证后接管才允许采集。
    pub resume: bool,
}
impl Policy {
    // 用户界面完成本机注册后提供当前会话，重启服务仍默认禁止剪贴板。
    pub fn enroll(&mut self, session: u32) {
        // 会话0不可能来自正常交互界面。
        if session > 0 {
            self.preferred = Some(session);
            // GUI 重复登记不能覆盖已经观察到的锁屏或 RDP 断开状态。
            if !self.sessions.contains_key(&session) {
                self.change(session, Change::Unlock);
            }
        }
    }
    // WTS 回调只更新短小状态，不在系统回调里创建进程或进行网络操作。
    pub fn change(&mut self, session: u32, change: Change) {
        // 输入始终有界，超额会话可以在下次真实事件时重新加入。
        if session == 0 || (!self.sessions.contains_key(&session) && self.sessions.len() >= 64) {
            return;
        }
        // 代数饱和时仍保持单调，不回绕到可复用的旧值。
        self.epoch = self.epoch.saturating_add(1);
        // 未知会话默认没有解锁证据。
        let value = self.sessions.entry(session).or_default();
        // 远程断开与锁屏分别处理，不能假设断开后仍有显示输出。
        match change {
            Change::Connect => {
                value.connected = true;
                self.preferred = Some(session);
            }
            Change::Disconnect => {
                value.connected = false;
                value.unlocked = false;
            }
            Change::Lock => {
                value.unlocked = false;
                value.locked_at = self.epoch;
            }
            Change::Unlock => {
                value.connected = true;
                value.unlocked = true;
                self.preferred = Some(session);
            }
            Change::Logoff => {
                self.sessions.remove(&session);
                return;
            }
        }
        // 每次桌面变化都有明确资源重建标记。
        value.epoch = self.epoch;
    }
    // 控制台可以显示登录画面，剪贴板必须额外匹配已登记用户。
    pub fn choose(&self, console: Option<u32>, owner_sessions: &[u32]) -> Option<Selection> {
        // 优先选择仍连接的本人会话，之后保留已断开的原会话而非空控制台。
        let session = self
            .preferred
            .filter(|id| {
                owner_sessions.contains(id) && self.sessions.get(id).is_some_and(|v| v.connected)
            })
            // 其他用户的最近事件不能遮蔽仍在线的登记所有者会话。
            .or_else(|| {
                self.sessions
                    .iter()
                    .filter(|(id, value)| owner_sessions.contains(id) && value.connected)
                    .max_by_key(|(_, value)| value.epoch)
                    .map(|(id, _)| *id)
            })
            // 用户的程序仍在断开的 RDP 会话内，不能改选无用户的 console。
            .or(self.preferred.filter(|id| owner_sessions.contains(id)))
            // 服务重启后只有一个本人会话时，也能恢复原来的 RDP。
            .or_else(|| console.filter(|id| owner_sessions.contains(id)))
            .or_else(|| {
                (owner_sessions.len() == 1)
                    .then(|| owner_sessions[0])
                    .filter(|id| *id > 0)
            })
            .or(console.filter(|id| *id > 0))?;
        // 连接中的 RDP 维持原路径；只有断开或未知的本人会话需要输出接管。
        let resume =
            console != Some(session) && self.sessions.get(&session).is_some_and(|v| !v.connected);
        // 未收到解锁事件时保持关闭，不能从进程存在推断屏幕已解锁。
        let clipboard = owner_sessions.contains(&session)
            && !resume
            && self
                .sessions
                .get(&session)
                .is_some_and(|v| v.connected && v.unlocked);
        // 全局代数覆盖注销、快速切换和会话号重用。
        Some(Selection {
            session,
            clipboard,
            epoch: self.epoch,
            resume,
        })
    }
    // 接管前记录代数，旧的锁屏事件不能授权新的采集。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    // 服务重启后的未知状态不能推断成断开，以免踢掉仍在使用的 RDP。
    pub fn known(&self, session: u32) -> bool {
        self.sessions.contains_key(&session)
    }
    // 只有接管开始之后的真实锁屏、且没有随后解锁，才满足屏幕保护条件。
    pub fn locked_after(&self, session: u32, barrier: u64) -> bool {
        self.sessions
            .get(&session)
            .is_some_and(|v| v.locked_at > barrier && !v.unlocked)
    }
}
// 回归覆盖造成实际问题的事件序列，不运行系统服务。
#[cfg(test)]
mod tests {
    use super::{Change, Policy};
    // 同一客户端重新启动或重发登记，不能冒充新的 Windows 解锁事件。
    #[test]
    fn re_enrollment_preserves_known_lock_and_disconnect() -> anyhow::Result<()> {
        let mut policy = Policy::default();
        policy.enroll(2);
        policy.change(2, Change::Lock);
        let epoch = policy.epoch();
        policy.enroll(2);
        assert_eq!(policy.epoch(), epoch);
        assert!(
            !policy
                .choose(Some(2), &[2])
                .ok_or_else(|| anyhow::anyhow!("缺少会话"))?
                .clipboard
        );
        policy.change(2, Change::Disconnect);
        policy.enroll(2);
        let selected = policy
            .choose(Some(1), &[2])
            .ok_or_else(|| anyhow::anyhow!("原 RDP 会话丢失"))?;
        assert_eq!(selected.session, 2);
        assert!(selected.resume);
        assert!(!selected.clipboard);
        Ok(())
    }
    // 用户实际案例：console1 无用户，Administrator 的 RDP2 断开后必须恢复2。
    #[test]
    fn rdp_disconnect_preserves_original_session_and_requests_resume() -> anyhow::Result<()> {
        let mut policy = Policy::default();
        policy.enroll(3);
        assert_eq!(
            policy
                .choose(Some(1), &[3])
                .map(|v| (v.session, v.clipboard)),
            Some((3, true))
        );
        policy.change(3, Change::Lock);
        assert!(
            !policy
                .choose(Some(1), &[3])
                .ok_or_else(|| anyhow::anyhow!("缺少会话"))?
                .clipboard
        );
        policy.change(3, Change::Disconnect);
        assert_eq!(
            policy
                .choose(Some(1), &[3])
                .map(|v| (v.session, v.clipboard)),
            Some((3, false))
        );
        assert!(policy.choose(Some(1), &[3]).is_some_and(|v| v.resume));
        policy.change(3, Change::Connect);
        policy.change(3, Change::Unlock);
        assert_eq!(
            policy
                .choose(Some(1), &[3])
                .map(|v| (v.session, v.clipboard)),
            Some((3, true))
        );
        Ok(())
    }
    // 服务重启不应把仍有本人进程的原 RDP 丢掉，接管必须等待新锁屏证明。
    #[test]
    fn restart_retains_rdp_and_stale_lock_cannot_authorize_capture() {
        let mut policy = Policy::default();
        assert_eq!(
            policy
                .choose(Some(1), &[2])
                .map(|v| (v.session, v.resume, v.clipboard)),
            Some((2, false, false))
        );
        assert!(!policy.known(2));
        policy.enroll(2);
        policy.change(2, Change::Lock);
        policy.change(2, Change::Disconnect);
        let barrier = policy.epoch();
        assert!(!policy.locked_after(2, barrier));
        policy.change(2, Change::Connect);
        assert!(!policy.locked_after(2, barrier));
        policy.change(2, Change::Lock);
        assert!(policy.locked_after(2, barrier));
        assert!(
            !policy
                .choose(Some(2), &[2])
                .is_some_and(|v| v.resume || v.clipboard)
        );
        policy.change(2, Change::Unlock);
        assert!(!policy.locked_after(2, barrier));
        assert!(policy.choose(Some(2), &[2]).is_some_and(|v| v.clipboard));
    }
    // 开机未登录、其他用户以及注销后复用会话均不能继承剪贴板权限。
    #[test]
    fn boot_logoff_and_other_user_fail_closed() {
        let mut policy = Policy::default();
        assert_eq!(policy.choose(None, &[]), None);
        assert_eq!(policy.choose(Some(0), &[]), None);
        assert!(!policy.choose(Some(1), &[]).is_some_and(|v| v.clipboard));
        policy.enroll(2);
        assert_eq!(policy.choose(Some(1), &[9]).map(|v| v.session), Some(9));
        policy.change(2, Change::Logoff);
        assert!(!policy.choose(Some(2), &[2]).is_some_and(|v| v.clipboard));
        for id in 1..1000 {
            policy.change(id, Change::Connect);
        }
        assert!(policy.sessions.len() <= 64);
    }
}
