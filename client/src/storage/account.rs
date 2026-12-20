//! 自动登录信息仅写入系统凭据库，与节点地址和接入密钥绑定。
use anyhow::{Context, Result};
// 序列化内容作为凭据库存储值，不写入本机JSON或日志。
use serde::{Deserialize, Serialize};

// 账号密码不派生Debug，避免意外调试输出凭据。
#[derive(Clone, Serialize, Deserialize)]
pub struct SavedLogin {
    // 用户名随密码一起保存在当前节点凭据项内。
    pub username: String,
    // 密码仅用于下一次向已认证节点自动登录。
    pub password: String,
}
// 轻量句柄可交给后台线程，系统操作不占用UI线程。
#[derive(Clone)]
pub struct AccountStore {
    // 测试只注入独立内存条目，不替换全局凭据后端或访问真实账号。
    #[cfg(test)]
    // 多次后台启动共享该测试条目，模拟凭据库跨程序重启保存。
    test_entry: Option<std::sync::Arc<keyring::Entry>>,
    // 节点地址的摘要命名空间，与设备历史保持一致。
    namespace: String,
    // 接入密钥变更后不能自动发送旧节点的账号密码。
    name: String,
}
// 所有平台均通过对应平台keyring后端访问，无明文回退。
impl AccountStore {
    // 不同地址或接入密钥的账号信息彼此隔离。
    pub(super) fn new(namespace: &str, auth_key: &str) -> Self {
        // 只把摘要用于命名，不持久化接入密钥本身。
        use sha2::{Digest, Sha256};
        // 固定凭据项用于覆盖旧登录，不无限积累账号记录。
        Self {
            // 生产构造仍使用对应平台的系统凭据库。
            #[cfg(test)]
            // 仅测试构造器可替换单个条目。
            test_entry: None,
            namespace: namespace.to_owned(),
            name: format!("account-{:x}", Sha256::digest(auth_key.as_bytes())),
        }
    }
    // 凭据条目由系统安全库管理生命周期。
    fn entry(&self) -> Result<std::sync::Arc<keyring::Entry>> {
        // 内存替身只在测试二进制存在。
        #[cfg(test)]
        // 不修改keyring全局状态，避免并行测试互相污染。
        if let Some(entry) = &self.test_entry {
            return Ok(entry.clone());
        }
        // 安全句柄由系统后端持有，不缓存明文密码。
        keyring::Entry::new(&self.namespace, &self.name)
            .map(std::sync::Arc::new)
            .context("无法访问登录凭据库")
    }
    // 只为后台重启回归提供不依赖交互桌面的单条凭据。
    #[cfg(test)]
    // 不访问任何生产节点的系统凭据。
    pub(crate) fn in_memory() -> Self {
        // keyring官方内存后端与生产条目共享同一API。
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        // 唯一替身由此测试持有，不通过文件或全局注册表传播。
        Self {
            namespace: "test-only".into(),
            name: "test-only".into(),
            test_entry: Some(std::sync::Arc::new(entry)),
        }
    }
    // 不存在已保存账号是正常首次启动状态。
    pub fn load(&self) -> Result<Option<SavedLogin>> {
        match self.entry()?.get_password() {
            // 反序列化错误只返回固定文本，避免底层错误包含凭据内容。
            Ok(value) => serde_json::from_str(&value)
                .map(Some)
                .map_err(|_| anyhow::anyhow!("保存的登录信息无效，请重新登录")),
            // 主动退出后也走这一分支。
            Err(keyring::Error::NoEntry) => Ok(None),
            // 系统失败明确报告，不把账号写入普通文件。
            Err(error) => Err(error.into()),
        }
    }
    // 只有服务器确认登录成功后才覆盖原账号。
    pub fn save(&self, login: &SavedLogin) -> Result<()> {
        self.entry()?.set_password(&serde_json::to_string(login)?)?;
        Ok(())
    }
    // 明确退出登录必须清除自动登录凭据。
    pub fn clear(&self) -> Result<()> {
        match self.entry()?.delete_credential() {
            // 已不存在表示无需再删除，保持幂等。
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            // 不能将删除失败误报为成功。
            Err(error) => Err(error.into()),
        }
    }
}
