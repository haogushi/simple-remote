//! Windows 登录凭据仅从被控端本地 TOML 读取，不进入共享协议或控制端历史。
use anyhow::{Result, ensure};
// 共享节点设置保持原有字段和兼容性。
use simple_remote_core::config::{ClientConfig, Network, ServerAddress};
// 配置不派生 Debug，防止错误日志意外展开 Windows 密码。
use serde::{Deserialize, Serialize};
// 路径始终由调用者按程序目录定位。
use std::path::Path;

// 平台扩展明确列举字段，拼写错误不能被悄悄忽略。
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    // 节点地址及接入密钥沿用共享配置。
    pub server: ServerAddress,
    // P2P 策略不因 Windows 登录改变。
    pub network: Network,
    // 没有此分组时保持手动 Windows 登录。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows_login: Option<Login>,
}
// 用户明确选择在被控端 TOML 保存 Windows 密码，设备及控制账号密码仍走凭据库。
#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Login {
    // 只有明确启用才会在已认证的远控中使用凭据。
    #[serde(default)]
    pub enabled: bool,
    // Windows 账户名，不是远控服务端登录账号。
    #[serde(default)]
    pub username: String,
    // 点号表示本机账户，域账户填写实际域名。
    #[serde(default = "local_domain")]
    pub domain: String,
    // 仅在本地登录调用中使用，禁止放进命令行、环境变量和网络消息。
    #[serde(default)]
    pub password: String,
}
// 域名缺省值不依赖当前用户的环境变量。
fn local_domain() -> String {
    ".".into()
}
impl Login {
    // 配置错误只输出固定字段名，绝不引用原始值或底层解析错误。
    pub(super) fn validate(&self) -> Result<()> {
        // 禁用分组允许留空，供发行包提供可编辑模板。
        if !self.enabled {
            return Ok(());
        }
        // 账号和域分别填写，避免同一账号被不同分隔写法误解。
        ensure!(
            !self.username.is_empty()
                && self.username.encode_utf16().count() <= 256
                && !self
                    .username
                    .chars()
                    .any(|v| v.is_control() || v == '\\' || v == '/'),
            "windows_login.username 必须为有效 Windows 账户名；域名请填写到 domain"
        );
        // UPN 账号使用空域；普通账户默认明确指向本机。
        ensure!(
            self.domain.encode_utf16().count() <= 256
                && !self
                    .domain
                    .chars()
                    .any(|v| v.is_control() || v == '\\' || v == '/')
                && (!self.username.contains('@') || self.domain.is_empty()),
            "windows_login.domain 格式错误；使用 UPN 账户名时 domain 必须为空"
        );
        // 密码保留全部空格和 Unicode，不做 trim，也不能截断或含 NUL。
        ensure!(
            !self.password.is_empty()
                && self.password.encode_utf16().count() <= 256
                && !self.password.contains('\0'),
            "windows_login.password 必须为 1～256 个 UTF-16 单元，且不能包含 NUL"
        );
        Ok(())
    }
}
// 控制读取大小，避免服务被异常庞大的本地设置拖住。
pub(super) fn load(path: &Path) -> Result<File> {
    // 节点与 Windows 登录设置使用同一个程序旁配置文件。
    ensure!(
        std::fs::metadata(path)?.len() <= 64 * 1024,
        "客户端配置超过 64KiB 上限"
    );
    // 核心解析器已经移除可能携带密码原文的 TOML 错误链。
    let file: File = simple_remote_core::config::load(path)?;
    // 登录字段的语义校验由认证后的自动登录执行，漏填不能让正常被控登记离线。
    Ok(file)
}
// 只有 Windows 登录设置本身变化才重置提交闸门；网络策略变化不能重复试错密码。
pub(super) fn login_changed(previous: Option<&[u8]>, next: &[u8]) -> bool {
    // 此函数只返回布尔值，解析错误及秘密正文不得被传给日志。
    let decode = |bytes: &[u8]| -> Option<File> {
        // 损坏或过大的旧档不能作为重新提交密码的依据。
        (bytes.len() <= 64 * 1024)
            .then_some(bytes)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(|value| toml::from_str(value).ok())
    };
    // 不存在或无法读取旧配置时保持提交标记，管理员仍可显式重置。
    let Some(previous) = previous.and_then(decode) else {
        return false;
    };
    // 新文件也必须完整解析，不能用错误设置打开提交闸门。
    let Some(next) = decode(next) else {
        return false;
    };
    previous.windows_login != next.windows_login
}
// UI 和服务取得的共享配置不携带 Windows 登录凭据。
pub fn load_client_config(path: &Path) -> Result<ClientConfig> {
    // 平台字段停留在本地解析边界，绝不塞入共享 ClientConfig。
    let file = load(path)?;
    Ok(ClientConfig {
        server: file.server,
        network: file.network,
    })
}
// 安装时把用户明确配置的 Windows 登录设置同步到受保护的后台程序目录。
#[cfg(target_os = "windows")]
pub(super) fn installed_bytes(config: &ClientConfig) -> Result<Vec<u8>> {
    // 正常发行约定始终使用程序旁 config/config.toml。
    let path = simple_remote_core::config::executable_dir()?.join("config/config.toml");
    // 不重新生成设置，避免服务安装把 Windows 登录分组丢弃。
    let source = load(&path)?;
    // 节点参数继续以已经交给网络层的配置为准。
    let file = File {
        server: config.server.clone(),
        network: config.network.clone(),
        windows_login: source.windows_login,
    };
    // 序列化错误不保留可能带有值的底层错误链。
    toml::to_string(&file)
        .map(String::into_bytes)
        .map_err(|_| anyhow::anyhow!("无法生成后台客户端配置"))
}

// 这些回归只使用临时合成配置，不接触用户凭据库、服务或真实桌面。
#[cfg(test)]
mod tests {
    // 在 macOS 也执行同一份 Windows 配置解析规则。
    use super::*;
    // 固定测试节点不包含任何实际接入密钥。
    const BASE: &str = "[server]\naddress='127.0.0.1:18100'\nauth_key='test-only-config-key'\n[network]\np2p=false\n";
    // 私有临时目录隔离每条配置，错误只由生产脱敏加载器生成。
    fn read(extra: &str) -> Result<File> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.toml");
        std::fs::write(&path, format!("{BASE}{extra}"))?;
        load(&path)
    }
    // 旧配置继续工作，禁用模板允许空凭据。
    #[test]
    fn optional_login_preserves_existing_configuration() -> Result<()> {
        assert!(read("")?.windows_login.is_none());
        let file = read("[windows_login]\nenabled=false\n")?;
        assert!(file.windows_login.is_some_and(|v| !v.enabled));
        Ok(())
    }
    // 密码中的 Unicode、反斜线和两端空格必须原样保存。
    #[test]
    fn host_login_roundtrip_preserves_password() -> Result<()> {
        let secret = "  测试\\密码😃  ";
        let extra = format!(
            "[windows_login]\nenabled=true\nusername='Administrator'\npassword='{secret}'\n"
        );
        let file = read(&extra)?;
        let encoded = toml::to_string(&file)?;
        let login = read(
            encoded
                .split("[windows_login]")
                .nth(1)
                .map(|v| format!("[windows_login]{v}"))
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("缺少登录分组"))?,
        )?
        .windows_login
        .ok_or_else(|| anyhow::anyhow!("登录设置丢失"))?;
        assert_eq!(login.password, secret);
        assert_eq!(login.domain, ".");
        Ok(())
    }
    // 类型错误、未知字段、缺失密码和非法账号不能把合成秘密带进日志。
    #[test]
    fn invalid_login_is_rejected_without_secret_in_error_chain() -> Result<()> {
        let secret = "synthetic-login-secret";
        for extra in [
            format!("[windows_login]\nenabled='{secret}'\n"),
            format!("[windows_login]\nunknown='{secret}'\n"),
            format!(
                "[windows_login]\nenabled=true\nusername='{secret}\\bad'\npassword='{secret}'\n"
            ),
            format!("[windows_login]\nenabled=true\nusername='{secret}'\n"),
        ] {
            let error = read(&extra)
                .and_then(|file| {
                    if let Some(login) = file.windows_login {
                        login.validate()?;
                    }
                    Ok(())
                })
                .err()
                .ok_or_else(|| anyhow::anyhow!("无效配置没有被拒绝"))?;
            assert!(!format!("{error:#?}").contains(secret));
            assert!(!format!("{error:#}").contains(secret));
        }
        Ok(())
    }
    // 测试共享网络设置不能观察到 Windows 登录密码。
    #[test]
    fn network_configuration_excludes_host_login_secret() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.toml");
        std::fs::write(
            &path,
            format!(
                "{BASE}[windows_login]\nenabled=true\nusername='Administrator'\npassword='host-only-secret'\n"
            ),
        )?;
        let config = load_client_config(&path)?;
        assert!(!toml::to_string(&config)?.contains("host-only-secret"));
        Ok(())
    }
    // 登录漏填或语义错误不能阻止正常节点连接；自动登录仍必须拒绝。
    #[test]
    fn invalid_login_does_not_disable_host_network() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.toml");
        std::fs::write(
            &path,
            format!("{BASE}[windows_login]\nenabled=true\nusername=''\npassword=''\n"),
        )?;
        assert_eq!(load_client_config(&path)?.server.address, "127.0.0.1:18100");
        assert!(
            load(&path)?
                .windows_login
                .is_some_and(|login| login.validate().is_err())
        );
        Ok(())
    }
    // 调整节点地址或 P2P 不允许重试旧 Windows 密码；修正登录设置才允许。
    #[test]
    fn only_login_changes_allow_another_password_attempt() {
        let old = format!(
            "{BASE}[windows_login]\nenabled=true\nusername='Administrator'\npassword='synthetic-old'\n"
        );
        let network = old.replace("p2p=false", "p2p=true");
        assert!(!login_changed(Some(old.as_bytes()), network.as_bytes()));
        let password = old.replace("synthetic-old", "synthetic-new");
        assert!(login_changed(Some(old.as_bytes()), password.as_bytes()));
        assert!(!login_changed(Some(b"bad-config"), password.as_bytes()));
        assert!(!login_changed(None, password.as_bytes()));
    }
}
