//! 安装向导迁移同一节点的地址和设备身份，不读取任何系统凭据。
use crate::storage::State;
// 正式构建使用 Windows 的完整本地配置类型。
#[cfg(target_os = "windows")]
use super::super::host_config;
// 其他平台只在测试中引入同一份配置解析器。
#[cfg(not(target_os = "windows"))]
use crate::platform::host_config_tests as host_config;
// 所有错误均用固定说明，绝不输出配置和身份原文。
use anyhow::{Result, ensure};

// 升级只更换节点地址，保留本机自选的网络策略和登录设置。
fn merge(package: host_config::File, previous: Option<host_config::File>) -> Result<String> {
    // 禁止把示例或损坏的节点密钥写成工作配置。
    simple_remote_core::config::validate_key(&package.server.auth_key)?;
    // 新装直接采用已在打包阶段校验的空登录模板。
    let file = if let Some(mut previous) = previous {
        // 不把另一节点的本机设置自动带到不同信任域。
        ensure!(
            previous.server.auth_key == package.server.auth_key,
            "原节点密钥不同，已保留原配置，请先核对安装包"
        );
        // 地址只来自安装包内的固定配置。
        previous.server.address = package.server.address;
        // 其余字段原样保留。
        previous
    } else {
        // 首次安装使用本包的默认网络策略。
        package
    };
    // 与客户端共用 64 KiB 限制，序列化后可能因转义略有增长。
    let text = toml::to_string(&file).map_err(|_| anyhow::anyhow!("生成客户端设置失败"))?;
    // 超长配置不能覆盖之前的可用版本。
    ensure!(text.len() <= 64 * 1024, "生成的配置过大");
    // 仅由调用方原子写入受保护目录。
    Ok(text)
}

// 旧便携版已经登记时，新目录必须沿用同一台设备，不复制任何密码。
fn seed(
    // 已安装客户端的历史和身份始终优先保留。
    existing: Option<&State>,
    // 后台记录只用于核对归属和恢复原设备标识。
    device: &str,
    identity: &str,
    owner: &str,
    // 安装进程的实际用户由 Windows 提供。
    user: &str,
) -> Result<Option<State>> {
    // 不能把其他用户绑定的设备交给本次安装账号。
    ensure!(owner == user, "请使用原登记用户更新客户端");
    // 拒绝损坏的节点身份，不让客户端随后自动生成另一个设备。
    ensure!(
        device.len() == 6
            && device.bytes().all(|b| b.is_ascii_digit())
            && uuid::Uuid::parse_str(identity).is_ok(),
        "原设备信息无效，未替换"
    );
    // 已有本地数据时只核对，绝不覆盖连接历史。
    if let Some(old) = existing {
        // 后台仍会独立检查真实会话所有者和设备身份。
        ensure!(
            old.device == device && old.identity == identity,
            "本机设备身份冲突，未替换"
        );
        // 无须写文件。
        return Ok(None);
    }
    // 新安装目录只继承服务已经掌握的两个非密码字段。
    Ok(Some(State {
        // 沿用六位码，避免后台拒绝新设备登记。
        device: device.into(),
        // 原身份继续用于节点归属校验。
        identity: identity.into(),
        // 不扫描便携版目录或其他用户的历史。
        history: Vec::new(),
    }))
}

// 此入口不接受路径参数，不启动服务，不接触真实用户桌面。
#[cfg(target_os = "windows")]
pub(super) fn prepare() -> Result<()> {
    // 复用后台安装的重解析点检查和原子替换。
    use super::{Profile, install};
    // 只访问系统定义的程序目录。
    use std::fs;
    // 开发构建绝不能操作用户的发行版数据。
    ensure!(
        !cfg!(debug_assertions) && win_custody::is_elevated()?,
        "仅允许管理员运行发行版安装程序"
    );
    // 后台和客户端分开存放，避免卸载界面时删除服务数据。
    let service = super::root()?;
    // 只允许安装到固定的受保护客户端目录。
    let base = service.with_file_name("Simple Remote");
    // 启动目录无法改变安装目标，便携版不能执行此迁移。
    ensure!(
        fs::canonicalize(simple_remote_core::config::executable_dir()?)?
            == fs::canonicalize(&base)?,
        "安装目录不匹配"
    );
    // 旧 GUI 在运行时不写设置，不激活也不结束已有进程。
    let guard = single_instance::SingleInstance::new(&crate::platform::instance_paths()?.0)?;
    // 防止旧 GUI 再次把旧节点同步给服务。
    ensure!(guard.is_single(), "请先从系统托盘退出旧客户端");
    // 不透过目录联接或符号链接复制设置。
    install::reject_tree(&base, 0)?;
    // 原服务可能尚未安装。
    if service.try_exists()? {
        // 原服务目录也必须通过同样的路径检查。
        install::reject_tree(&service, 0)?;
    }
    // 后续配置可能含本机登录字段，只允许管理员和 SYSTEM 访问。
    let acl = win_custody::SecurityDescriptor::from_sddl("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)")?;
    // 先限制目录权限再写入任何用户设置。
    for folder in ["config", "data"] {
        // 目录均在受保护的安装位置。
        let path = base.join(folder);
        // 首装时建立数据目录，升级沿用已有文件。
        fs::create_dir_all(&path)?;
        // ACL 失败必须停止，不能降低保护要求。
        acl.apply_to_tree(&path, true)?;
    }
    // 安装模板独立存放，不直接覆盖用户文件。
    let package = host_config::load(&base.join("config/node.toml"))?;
    // 当前客户端仍然从固定名称读取正式配置。
    let config = base.join("config/config.toml");
    // 旧便携版可能只在服务目录留下已同步的设置。
    let profile = service.join("data/service.json");
    // 未登记过的机器由客户端首次启动生成身份。
    let client = base.join("data/client.json");
    // 只从已经登记的受保护副本恢复原身份。
    let migrated = if profile.try_exists()? {
        // 限制本地 JSON 解析开销。
        ensure!(fs::metadata(&profile)?.len() <= 4096, "原服务信息过大");
        // 不把解析器错误链或原文带到启动日志。
        let old: Profile = serde_json::from_slice(&fs::read(&profile)?)
            .map_err(|_| anyhow::anyhow!("原服务信息无效"))?;
        // 已安装用户数据仅用于一致性检查。
        let existing = if client.try_exists()? {
            // 正常历史仅占很小空间。
            ensure!(
                fs::metadata(&client)?.len() <= 1024 * 1024,
                "客户端信息过大"
            );
            // 错误文件不作为新装处理。
            Some(
                serde_json::from_slice(&fs::read(&client)?)
                    .map_err(|_| anyhow::anyhow!("原设备信息无效"))?,
            )
        } else {
            // 无现有用户历史时才允许创建身份记录。
            None
        };
        // 跨账号、身份不一致时在写入之前停止。
        seed(
            existing.as_ref(),
            &old.device,
            &old.identity,
            &old.owner,
            &win_custody::current_user_sid_string()?,
        )?
    } else {
        // 无服务时不接触任何已有设备数据。
        None
    };
    // 同一安装目录的本地设置优先于后台副本。
    let previous = if config.try_exists()? {
        // 解析错误必须保留原文件。
        Some(host_config::load(&config)?)
    } else if migrated.is_some() {
        // 只继承上面已经核验过所有者的本机服务设置。
        Some(host_config::load(&service.join("config/config.toml"))?)
    } else {
        // 未登记用户不继承其他配置。
        None
    };
    // 配置核验完成后再允许写入文件。
    let text = merge(package, previous)?;
    // 先写配置，失败时重试仍能识别旧服务。
    install::write_atomic(&config, text.as_bytes())?;
    // 只为首次迁移写入不含秘密的身份。
    if let Some(state) = migrated {
        // 保留注册时分配的 UUID 和设备码。
        install::write_atomic(&client, &serde_json::to_vec_pretty(&state)?)?;
    }
    // 由用户在安装完成页选择是否立即启动。
    Ok(())
}

// 合成配置与身份不连接节点，也不访问操作系统凭据库。
#[cfg(test)]
mod tests {
    // 同时验证原生 Windows 和本机测试构建的迁移规则。
    use super::*;
    // 所有样例都使用保留的测试地址和合成密钥。
    fn package() -> Result<host_config::File> {
        // 默认使用 P2P，用户自定义值必须在更新后保留。
        Ok(toml::from_str(
            "[server]\naddress='192.0.2.1:18100'\nauth_key='test-only-package-key-0123456789abcdef'\n[network]\np2p=true",
        )?)
    }
    // 新装、同密钥换址和不同密钥拒绝共用同一入口。
    #[test]
    fn install_updates_only_the_address() -> Result<()> {
        // 新装与模板值一致。
        let mut old: host_config::File = toml::from_str(&merge(package()?, None)?)?;
        // 模拟旧节点用户的自定义设置。
        old.server.address = "192.0.2.2:18100".into();
        // 不清除原有中继偏好。
        old.network.p2p = false;
        // 仅测试合成的本地登录字段。
        old.windows_login = Some(toml::from_str(
            "username='synthetic'\npassword='test-only'",
        )?);
        // 合并后按发行客户端的类型重新解析。
        let mut new: host_config::File = toml::from_str(&merge(package()?, Some(old))?)?;
        // 只有地址变化。
        assert_eq!(new.server.address, "192.0.2.1:18100");
        // 保留用户策略和登录字段。
        assert!(
            !new.network.p2p
                && new
                    .windows_login
                    .as_ref()
                    .is_some_and(|v| v.password == "test-only")
        );
        // 不同密钥不能继承此配置。
        new.server.auth_key.push('x');
        // 错误值不能进入新配置。
        assert!(merge(package()?, Some(new)).is_err());
        // 测试结束不产生文件。
        Ok(())
    }
    // 同一设备重复安装不重建历史，拒绝跨用户或跨设备迁移。
    #[test]
    fn install_reuses_only_matching_device() -> Result<()> {
        // 随机测试身份永远不用于真实登记。
        let id = uuid::Uuid::new_v4().to_string();
        // 首次迁移创建原设备的身份。
        let state = seed(None, "123456", &id, "owner", "owner")?;
        // 身份与设备码完整保留。
        assert!(
            state
                .as_ref()
                .is_some_and(|s| s.identity == id && s.device == "123456")
        );
        // 再次安装不会覆盖已有数据。
        assert!(seed(state.as_ref(), "123456", &id, "owner", "owner")?.is_none());
        // 不同用户被拒绝。
        assert!(seed(None, "123456", &id, "owner", "other").is_err());
        // 不同设备被拒绝。
        assert!(seed(state.as_ref(), "654321", &id, "owner", "owner").is_err());
        // 不接收损坏的旧记录。
        assert!(seed(None, "123456", "bad-id", "owner", "owner").is_err());
        // 不读取真实注册信息。
        Ok(())
    }
}
