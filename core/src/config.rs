//! 所有配置均相对可执行文件定位，避免工作目录影响部署。
use anyhow::{Context, Result, ensure};
// 引入配置加载与校验所需的明确依赖。
use serde::{Deserialize, Serialize};
// 引入配置加载与校验所需的明确依赖。
use std::path::{Path, PathBuf};

// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize, Serialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct ServerAddress {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub address: String,
    // 服务接入密钥必须与节点配置一致。
    pub auth_key: String,
    // 结束当前配置加载与校验分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize, Serialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct Network {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub p2p: bool,
    // 结束当前配置加载与校验分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize, Serialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct ClientConfig {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub server: ServerAddress,
    // 声明或赋值配置加载与校验所需的明确状态。
    pub network: Network,
    // 结束当前配置加载与校验分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct Listener {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub listen: String,
    // 声明或赋值配置加载与校验所需的明确状态。
    pub port: u16,
    // 服务接入密钥必须与节点配置一致。
    pub auth_key: String,
    // 结束当前配置加载与校验分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct User {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub username: String,
    // 密码只在当前认证或系统凭据边界内使用。
    pub password: String,
    // 结束当前配置加载与校验分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[derive(Clone, Deserialize)]
// 声明当前项的目标平台、派生能力或静态约束。
#[serde(deny_unknown_fields)]
// 定义配置加载与校验的数据结构与状态边界。
pub struct ServerConfig {
    // 声明或赋值配置加载与校验所需的明确状态。
    pub server: Listener,
    // 声明或赋值配置加载与校验所需的明确状态。
    pub users: Vec<User>,
    // 结束当前配置加载与校验分支或调用。
}
// 实现 executable_dir，封装配置加载与校验的当前操作。
pub fn executable_dir() -> Result<PathBuf> {
    // 向调用者返回当前配置加载与校验处理结果。
    Ok(std::env::current_exe()?
        // 继续完成当前配置加载与校验调用并保留错误传播。
        .parent()
        // 补充失败阶段或读取当前界面上下文。
        .context("无法定位程序目录")?
        // 继续完成当前配置加载与校验调用并保留错误传播。
        .to_owned())
    // 结束当前配置加载与校验分支或调用。
}
// 实现 load，封装配置加载与校验的当前操作。
pub fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    // 原始配置可能含节点密钥或账号密码，不得被解析错误的 Display 带入日志。
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败：{}", path.display()))?;
    // 只返回无正文的错误，底层 TOML 错误也不能留在 anyhow 的 source 链里。
    parse(&content)
}
// 解析失败保留行列定位，完全丢弃可能含有原文和值的底层错误描述。
fn parse<T: serde::de::DeserializeOwned>(content: &str) -> Result<T> {
    toml::from_str(content).map_err(|error| {
        // 使用解析器给出的字节位置，不在输出里引用任何配置片段。
        let prefix = error.span().and_then(|span| content.get(..span.start));
        let location = prefix.map(|prefix| {
            // 行列按 UTF-8 字符定位，中文配置也能对应编辑器中的位置。
            let line = prefix.bytes().filter(|value| *value == b'\n').count() + 1;
            let column = prefix.rsplit('\n').next().map_or(1, |value| value.chars().count() + 1);
            format!("（第{line}行，第{column}列）")
        }).unwrap_or_default();
        // 不使用 context(error)，否则详细日志仍会展开原始密码或密钥所在行。
        anyhow::anyhow!("TOML 配置格式、字段或类型错误{location}，请对照示例配置检查；为保护凭据，不回显配置内容")
    })
}
// 实现 validate_key，封装配置加载与校验的当前操作。
pub fn validate_key(key: &str) -> Result<()> {
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 执行当前配置加载与校验步骤并保持调用顺序。
        key.len() >= 32 && key.len() <= 1024,
        // 服务接入密钥必须与节点配置一致。
        "auth_key 长度必须为 32～1024 字节" // 结束当前配置加载与校验分支或调用。
                                            // 结束当前配置加载与校验分支或调用。
    );
    // 服务接入密钥必须与节点配置一致。
    ensure!(!key.contains("CHANGE_ME"), "请先替换示例 auth_key");
    // 向调用者返回当前配置加载与校验处理结果。
    Ok(())
    // 结束当前配置加载与校验分支或调用。
}

// 使用合成秘密验证 Display、Debug 和错误链均不回显敏感内容。
#[cfg(test)]
mod tests {
    // 错字段值和语法错误都曾可能由 TOML 错误携带原文。
    #[test]
    fn configuration_errors_never_echo_password_or_key() -> anyhow::Result<()> {
        let secret = "test-only-config-secret-do-not-log";
        for body in [
            format!(
                "[server]\naddress='127.0.0.1:18100'\nauth_key='{secret}'\n[network]\np2p='{secret}'\n"
            ),
            format!("[server]\naddress='127.0.0.1:18100'\nauth_key='{secret}\n"),
        ] {
            let error = super::parse::<super::ClientConfig>(&body)
                .err()
                .ok_or_else(|| anyhow::anyhow!("无效配置应被拒绝"))?;
            assert!(!format!("{error:#}").contains(secret));
            assert!(!format!("{error:#?}").contains(secret));
            assert!(error.to_string().contains("不回显配置内容"));
        }
        Ok(())
    }
}
