//! 非敏感历史保存在 UTF-8 JSON，设备及历史密码保存在操作系统凭据库。
use anyhow::{Context, Result};
// 引入系统凭据与历史持久化所需的明确依赖。
use serde::{Deserialize, Serialize};
// 引入系统凭据与历史持久化所需的明确依赖。
use std::path::PathBuf;
// 引入系统凭据与历史持久化所需的明确依赖。
use uuid::Uuid;
// 账号自动登录凭据与设备历史分开维护。
mod account;
// 后台只使用受限凭据句柄，不持有历史文件状态。
pub use account::{AccountStore, SavedLogin};

// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Serialize, Deserialize)]
// 定义系统凭据与历史持久化的数据结构与状态边界。
pub struct History {
    // 声明或赋值系统凭据与历史持久化所需的明确状态。
    pub device: String,
    // 结束当前系统凭据与历史持久化分支或调用。
}

// 声明当前项的目标平台、派生能力或静态约束。
#[cfg(test)]
// 声明独立模块，保持职责与平台边界。
mod tests {
    // 引入系统凭据与历史持久化所需的明确依赖。
    use super::Storage;
    // 引入系统凭据与历史持久化所需的明确依赖。
    use anyhow::Result;

    // 仅写测试自己的临时目录，模拟旧版升级以及多次重启。
    #[test]
    fn device_migrates_once_and_preserves_identity_and_history() -> Result<()> {
        // 隔离目录不读取或修改用户的程序数据。
        let base =
            std::env::temp_dir().join(format!("simple-remote-storage-{}", uuid::Uuid::new_v4()));
        // 首次安装必须生成六位数字码。
        let mut storage = Storage::open(&base, "test-only-node")?;
        // 校验展示格式并保存原设备身份。
        assert!(super::six_digits(&storage.state.device));
        // 使用已存在的旧版数据模拟升级。
        let identity = storage.state.identity.clone();
        // 历史连接可能仍指向旧客户端，不得被迁移截断。
        storage.state.history.push(super::History {
            device: "987654321".into(),
        });
        // 只替换自己的设备码为旧格式。
        storage.state.device = "123456789".into();
        // 写入旧版测试状态。
        storage.save()?;
        // 升级后生成六位码但保留稳定身份和连接历史。
        let migrated = Storage::open(&base, "test-only-node")?;
        // 长度符合新需求。
        assert!(super::six_digits(&migrated.state.device));
        // 身份不变，节点仍可校验归属。
        assert_eq!(migrated.state.identity, identity);
        // 历史远端码保持原样。
        assert_eq!(migrated.state.history[0].device, "987654321");
        // 多次重新打开不能再改变已经保存的六位设备码。
        for _ in 0..3 {
            // 使用实际 JSON 保存与读取路径。
            let reloaded = Storage::open(&base, "test-only-node")?;
            // 稳定性是此回归的核心，不检查随机具体值。
            assert_eq!(reloaded.state.device, migrated.state.device);
        }
        // 仅清理当前测试创建的唯一目录。
        std::fs::remove_dir_all(base)?;
        // 不需要操作系统凭据即可覆盖设备码持久化。
        Ok(())
    }

    // 单条内存凭据替身覆盖生成、迁移与重复读取，不修改全局后端。
    #[test]
    fn six_digit_password_persists_and_legacy_password_migrates_once() -> Result<()> {
        // 官方内存凭据与系统凭据共享同一接口。
        let entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        // 首次读取必须写入六位密码。
        let first = super::load_host_password(&entry)?;
        // 生成后重复读取不能轮换。
        assert!(super::six_digits(&first));
        // 持久读取覆盖三次独立调用。
        for _ in 0..3 {
            // 只比较结果，不在日志中输出密码。
            assert!(super::load_host_password(&entry)? == first);
        }
        // 原有十六位凭据只在升级时变更一次。
        entry.set_password("abcdef0123456789")?;
        // 迁移走实际生产函数。
        let migrated = super::load_host_password(&entry)?;
        // 新格式写入成功才能返回。
        assert!(super::six_digits(&migrated));
        // 之后保持固定。
        assert!(super::load_host_password(&entry)? == migrated);
        // 手动更换也必须六位且保证不同。
        let changed = super::new_password(&migrated);
        // 检查格式和排除原密码的约束，不暴露具体值。
        assert!(super::six_digits(&changed) && changed != migrated);
        // 用例结束后不留下系统凭据。
        Ok(())
    }

    // 声明当前项的目标平台、派生能力或静态约束。
    #[test]
    // 声明当前项的目标平台、派生能力或静态约束。
    #[ignore = "需要当前用户操作系统凭据库"]
    // 实现 system_credentials_and_history_persist_without_plaintext_passwords，封装系统凭据与历史持久化的当前操作。
    fn system_credentials_and_history_persist_without_plaintext_passwords() -> Result<()> {
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        let base = std::env::current_dir()?
            // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
            .join("target/storage-check")
            // 声明或赋值系统凭据与历史持久化所需的明确状态。
            .join(uuid::Uuid::new_v4().to_string());
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        let namespace = uuid::Uuid::new_v4().to_string();
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        let mut storage = Storage::open(&base, &namespace)?;
        // 密码只在当前认证或系统凭据边界内使用。
        let original = storage.host_password()?;
        // 密码只在当前认证或系统凭据边界内使用。
        assert_eq!(storage.host_password()?, original);
        // 密码只在当前认证或系统凭据边界内使用。
        let changed = storage.change_host_password()?;
        // 验证实际行为符合当前用例预期。
        assert_ne!(original, changed);
        // 密码只在当前认证或系统凭据边界内使用。
        storage.remember("123456789", "history-test-password")?;
        // 密码只在当前认证或系统凭据边界内使用。
        storage.remember("987654321", "second-test-password")?;
        // 密码只在当前认证或系统凭据边界内使用。
        storage.remember("123456789", "updated-test-password")?;
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        let mut reloaded = Storage::open(&base, &namespace)?;
        // 维护连接记录的筛选、去重和最近使用顺序。
        assert_eq!(reloaded.state.history.len(), 2);
        // 维护连接记录的筛选、去重和最近使用顺序。
        assert_eq!(reloaded.state.history[0].device, "123456789");
        // 密码只在当前认证或系统凭据边界内使用。
        assert_eq!(reloaded.password("123456789")?, "updated-test-password");
        // 密码只在当前认证或系统凭据边界内使用。
        assert_eq!(reloaded.host_password()?, changed);
        // 读取当前数据并保持错误可追溯。
        let text = std::fs::read_to_string(base.join("data/client.json"))?;
        // 自动登录使用同一系统后端，但与设备和历史条目分别保存。
        let account = storage.account_store("test-only-account-scope");
        // 仅使用测试账号，不读取任何真实账号。
        account.save(&super::SavedLogin {
            username: "account-test".into(),
            password: "test-only-account-password".into(),
        })?;
        // 重新构造句柄模拟程序重启，系统凭据必须可重载。
        let restored = reloaded
            .account_store("test-only-account-scope")
            .load()?
            .ok_or_else(|| anyhow::anyhow!("账号未持久化"))?;
        // 核对账号和密码，均为测试专用数据。
        assert_eq!(restored.username, "account-test");
        assert_eq!(restored.password, "test-only-account-password");
        // 接入密钥变化后不能发送旧节点账号。
        assert!(
            reloaded
                .account_store("different-test-account-scope")
                .load()?
                .is_none()
        );
        // 账号不得进入普通历史文件。
        assert!(!text.contains("account-test") && !text.contains("test-only-account-password"));
        // 明确退出等同清理账号项，并允许重复清理。
        account.clear()?;
        account.clear()?;
        assert!(account.load()?.is_none());
        // 密码只在当前认证或系统凭据边界内使用。
        assert!(!text.contains("test-password") && !text.contains(&changed));
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        reloaded.forget("123456789")?;
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        reloaded.forget("987654321")?;
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        reloaded
            // 稳定设备身份用于防止设备码被其他客户端占用。
            .credential(&format!("host-{}", reloaded.state.identity))?
            // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
            .delete_credential()?;
        // 输出 UTF-8 状态且不包含认证秘密。
        println!("系统凭据与历史验证通过：密码稳定、历史去重/排序/重载/删除、JSON 无明文密码");
        // 向调用者返回当前系统凭据与历史持久化处理结果。
        Ok(())
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 结束当前系统凭据与历史持久化分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Serialize, Deserialize)]
// 定义系统凭据与历史持久化的数据结构与状态边界。
pub struct State {
    // 声明或赋值系统凭据与历史持久化所需的明确状态。
    pub device: String,
    // 稳定设备身份用于防止设备码被其他客户端占用。
    pub identity: String,
    // 维护连接记录的筛选、去重和最近使用顺序。
    pub history: Vec<History>,
    // 结束当前系统凭据与历史持久化分支或调用。
}
// 定义系统凭据与历史持久化的数据结构与状态边界。
pub struct Storage {
    // 声明或赋值系统凭据与历史持久化所需的明确状态。
    pub state: State,
    // 声明或赋值系统凭据与历史持久化所需的明确状态。
    path: PathBuf,
    // 声明或赋值系统凭据与历史持久化所需的明确状态。
    namespace: String,
    // 结束当前系统凭据与历史持久化分支或调用。
}
// 集中实现系统凭据与历史持久化的生命周期和行为。
impl Storage {
    // 账号存储绑定当前节点和接入密钥，后台独立访问系统凭据库。
    pub fn account_store(&self, auth_key: &str) -> AccountStore {
        AccountStore::new(&self.namespace, auth_key)
    }
    // 实现 open，封装系统凭据与历史持久化的当前操作。
    pub fn open(base: &std::path::Path, server: &str) -> Result<Self> {
        // 引入系统凭据与历史持久化所需的明确依赖。
        use sha2::{Digest, Sha256};
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        let path = base.join("data/client.json");
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        std::fs::create_dir_all(base.join("data"))?;
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        let mut state: State = if path.exists() {
            // 读取当前数据并保持错误可追溯。
            serde_json::from_slice(&std::fs::read(&path)?)?
        // 处理当前条件未满足时的替代路径。
        } else {
            // 引入系统凭据与历史持久化所需的明确依赖。
            use rand::Rng;
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            State {
                // 声明或赋值系统凭据与历史持久化所需的明确状态。
                device: rand::rng()
                    // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
                    .random_range(100_000u32..1_000_000)
                    // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
                    .to_string(),
                // 稳定设备身份用于防止设备码被其他客户端占用。
                identity: Uuid::new_v4().to_string(),
                // 维护连接记录的筛选、去重和最近使用顺序。
                history: Vec::new(),
                // 结束当前系统凭据与历史持久化分支或调用。
            }
            // 结束当前系统凭据与历史持久化分支或调用。
        };
        // 旧版九位码只迁移一次；保留设备身份和历史，之后每次启动均复用六位码。
        if !six_digits(&state.device) {
            // 随机性来自系统种子的安全生成器，失败的文件保存仍向上传播。
            use rand::Rng;
            // 不通过截断九位码引入明显的前缀碰撞。
            state.device = rand::rng().random_range(100_000u32..1_000_000).to_string();
        }
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        let namespace = format!("simple-remote-{:x}", Sha256::digest(server.as_bytes()));
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        let store = Self {
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            state,
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            path,
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            namespace,
            // 结束当前系统凭据与历史持久化分支或调用。
        };
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        store.save()?;
        // 向调用者返回当前系统凭据与历史持久化处理结果。
        Ok(store)
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 save，封装系统凭据与历史持久化的当前操作。
    pub fn save(&self) -> Result<()> {
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        let temporary = self.path.with_extension("tmp");
        // 持久化当前数据并检查写入错误。
        std::fs::write(&temporary, serde_json::to_vec_pretty(&self.state)?)?;
        // 声明或赋值系统凭据与历史持久化所需的明确状态。
        std::fs::rename(temporary, &self.path)?;
        // 向调用者返回当前系统凭据与历史持久化处理结果。
        Ok(())
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 credential，封装系统凭据与历史持久化的当前操作。
    fn credential(&self, name: &str) -> Result<keyring::Entry> {
        // 补充失败阶段或读取当前界面上下文。
        keyring::Entry::new(&self.namespace, name).context("无法访问系统凭据库")
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 host_password，封装系统凭据与历史持久化的当前操作。
    pub fn host_password(&self) -> Result<String> {
        // 稳定设备身份用于防止设备码被其他客户端占用。
        let name = format!("host-{}", self.state.identity);
        // 只有首次生成或旧格式升级才写凭据库，不按启动、时间或连接轮换。
        load_host_password(&self.credential(&name)?)
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 change_host_password，封装系统凭据与历史持久化的当前操作。
    pub fn change_host_password(&self) -> Result<String> {
        // 手动更换保证与当前密码不同，读取失败不得覆盖原有凭据。
        let password = new_password(&self.host_password()?);
        // 稳定设备身份用于防止设备码被其他客户端占用。
        self.credential(&format!("host-{}", self.state.identity))?
            // 密码只在当前认证或系统凭据边界内使用。
            .set_password(&password)?;
        // 向调用者返回当前系统凭据与历史持久化处理结果。
        Ok(password)
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 password，封装系统凭据与历史持久化的当前操作。
    pub fn password(&self, device: &str) -> Result<String> {
        // 向调用者返回当前系统凭据与历史持久化处理结果。
        Ok(self
            // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
            .credential(&format!("remote-{device}"))?
            // 密码只在当前认证或系统凭据边界内使用。
            .get_password()?)
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 remember，封装系统凭据与历史持久化的当前操作。
    pub fn remember(&mut self, device: &str, password: &str) -> Result<()> {
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        self.credential(&format!("remote-{device}"))?
            // 密码只在当前认证或系统凭据边界内使用。
            .set_password(password)?;
        // 维护连接记录的筛选、去重和最近使用顺序。
        self.state.history.retain(|item| item.device != device);
        // 维护连接记录的筛选、去重和最近使用顺序。
        self.state.history.insert(
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            0,
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            History {
                // 声明或赋值系统凭据与历史持久化所需的明确状态。
                device: device.into(),
                // 结束当前系统凭据与历史持久化分支或调用。
            },
            // 结束当前系统凭据与历史持久化分支或调用。
        );
        // 维护连接记录的筛选、去重和最近使用顺序。
        self.state.history.truncate(100);
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        self.save()
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 实现 forget，封装系统凭据与历史持久化的当前操作。
    pub fn forget(&mut self, device: &str) -> Result<()> {
        // 按当前状态选择系统凭据与历史持久化处理路径。
        match self
            // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
            .credential(&format!("remote-{device}"))?
            // 继续完成当前系统凭据与历史持久化调用并保留错误传播。
            .delete_credential()
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        {
            // 向调用者返回当前系统凭据与历史持久化处理结果。
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
            Err(error) => return Err(error.into()),
        // 结束当前系统凭据与历史持久化分支或调用。
        }
        // 维护连接记录的筛选、去重和最近使用顺序。
        self.state.history.retain(|item| item.device != device);
        // 执行当前系统凭据与历史持久化步骤并保持调用顺序。
        self.save()
        // 结束当前系统凭据与历史持久化分支或调用。
    }
    // 结束当前系统凭据与历史持久化分支或调用。
}

// 六位 ASCII 数字是新设备码和本机密码唯一的默认格式。
fn six_digits(value: &str) -> bool {
    // 不接受多字节数字，保证展示长度与协议字节长度一致。
    value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_digit())
}
// 有界采样排除当前值，手动更换不会偶然生成原密码。
fn new_password(previous: &str) -> String {
    // 随机源由 rand 使用系统熵初始化。
    use rand::Rng;
    // 旧格式只参与一次迁移，不截取原密码导致可预测的新密码。
    let previous = previous
        .parse::<u32>()
        .ok()
        .filter(|value| (100_000..1_000_000).contains(value))
        .unwrap_or(100_000);
    // 非零偏移均匀覆盖其余六位数字，无无限重试循环。
    (100_000 + (previous - 100_000 + rand::rng().random_range(1u32..900_000)) % 900_000).to_string()
}
// 仅操作传入的单条凭据，便于隔离测试且不替换 keyring 全局后端。
fn load_host_password(entry: &keyring::Entry) -> Result<String> {
    // 凭据库故障直接返回，不把暂时读取失败当成首次启动。
    let password = match entry.get_password() {
        // 已有六位密码直接复用，直到用户明确手动更换。
        Ok(password) if six_digits(&password) => return Ok(password),
        // 旧版十六位密码只在升级时转换一次。
        Ok(password) => new_password(&password),
        // 首次安装才生成新的六位本机密码。
        Err(keyring::Error::NoEntry) => new_password(""),
        // 不降级为文件保存，也不在失败时轮换凭据。
        Err(error) => return Err(error.into()),
    };
    // 系统持久化成功后才能向 UI 和认证后台返回新密码。
    entry.set_password(&password)?;
    // 后续启动将读回相同值，密码不写入普通文件或日志。
    Ok(password)
}
