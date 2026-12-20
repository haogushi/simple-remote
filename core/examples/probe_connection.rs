//! 默认只验证接入认证；显式指定 --login 时验证账号并立即撤销令牌，不登记设备。
use anyhow::{Context, Result, bail, ensure};
// 可选登录验证直接复用节点的既有消息和配置类型。
use simple_remote_core::{config, protocol::Message};
// 诊断复用产品真实的 Noise 实现，不单独模拟认证。
use simple_remote_core::secure::Secure;
// 每个阶段独立超时，明确区分端口不可达和认证失败。
use std::time::Duration;

// 使用异步运行时执行有界的单节点连接验证。
#[tokio::main]
// 配置只从本地文件读取，秘密不经过命令行或日志。
async fn main() -> Result<()> {
    // 参数只包含配置文件路径和可选目标地址。
    let mut arguments = std::env::args().skip(1);
    // 必须明确指定被检查的本地配置。
    let path = arguments.next().context("请指定本地配置文件路径")?;
    // 允许使用客户端或服务端 TOML，只读取服务接入字段。
    let value: toml::Value = config::load(std::path::Path::new(&path))?;
    // 不输出任何密钥内容或可恢复的认证信息。
    let key = value
        .get("server")
        .and_then(|v| v.get("auth_key"))
        .and_then(toml::Value::as_str)
        .context("配置缺少 server.auth_key")?;
    // 指定地址可验证回环端口，不改写正常客户端配置。
    let address = arguments
        .next()
        .or_else(|| {
            value
                .get("server")
                .and_then(|v| v.get("address"))
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
        })
        .context("请指定目标地址")?;
    // 登录仅在调用者显式提供 --login、服务端配置路径和用户名时执行。
    let login = match arguments.next().as_deref() {
        // 默认探测不读取账号配置或执行任何业务请求。
        None => None,
        // 账号密码只从本地私有配置读取，命令行不接收密码。
        Some("--login") => {
            // 缺少文件路径时在发出网络请求前中止。
            let path = arguments.next().context("--login 后需要服务端配置路径")?;
            // 必须指定待验证账号，不能误测配置中其他用户。
            let username = arguments.next().context("请指定待验证的用户名")?;
            // 加载错误只包含文件和解析阶段，不输出配置原文。
            let config: config::ServerConfig = config::load(std::path::Path::new(&path))?;
            // 只允许本地配置明确存在的账号。
            let user = config
                .users
                .into_iter()
                .find(|user| user.username == username)
                // 错误信息不包含密码。
                .context("本地服务端配置没有指定账号")?;
            // 暂存选中的单个账号，其他账号不发往网络。
            Some(user)
        }
        // 未知参数不应悄悄触发额外行为。
        Some(_) => bail!("未知参数，仅支持 --login 配置路径 用户名"),
    };
    // 不忽略多余参数，以免调用者误判执行范围。
    ensure!(arguments.next().is_none(), "参数过多");
    // 首阶段只进行单次 TCP 连接。
    let stream = match tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::TcpStream::connect(&address),
    )
    .await
    {
        // 建立连接后才继续执行协议认证。
        Ok(Ok(stream)) => stream,
        // 操作系统错误保留明确的失败阶段。
        Ok(Err(error)) => {
            println!("{address}：TCP 连接失败：{error}");
            return Ok(());
        }
        // 超时表示还没进入认证阶段。
        Err(_) => {
            println!("{address}：TCP 连接超时，尚未进入 auth_key 认证");
            return Ok(());
        }
    };
    // 输出网络阶段结果，不把 TCP 建立误报为远控可用。
    println!("{address}：TCP 已连接");
    // 认证使用实际客户端协议，并在结束后立即释放连接。
    match tokio::time::timeout(
        Duration::from_secs(5),
        Secure::handshake(Box::new(stream), key, true),
    )
    .await
    {
        // 通过此项代表服务密钥和接入协议兼容。
        Ok(Ok(channel)) => {
            // 接入密钥通过后才可能继续账号验证。
            println!("{address}：服务接入认证通过；未登录或登记任何设备");
            // 缺少显式登录参数时立即释放探测连接。
            if let Some(user) = login {
                // 整个账号验证和令牌撤销最多占用十五秒。
                tokio::time::timeout(
                    Duration::from_secs(15),
                    check_login(channel, &address, key, user),
                )
                // 超时保留真实失败阶段，不输出临时令牌。
                .await
                .context("账号验证或测试令牌撤销超时")??;
            }
        }
        // 将认证拒绝与端口不可达分开显示。
        Ok(Err(error)) => println!("{address}：服务接入认证失败：{error:#}"),
        // 端口存在但协议不响应时明确标注。
        Err(_) => println!("{address}：TCP 可达，但服务接入认证超时"),
    }
    // 默认模式无业务请求；登录模式不保留认证状态。
    Ok(())
}

// 临时账号验证不访问系统凭据库、不登记设备、不分配远控会话。
async fn check_login(
    // 复用已经通过服务接入认证的连接。
    mut channel: Secure,
    // 地址与接入密钥只用于撤销本次生成的临时令牌。
    address: &str,
    // 密钥不进入日志或持久化诊断记录。
    key: &str,
    // 只携带调用者显式指定的单个账号。
    user: config::User,
) -> Result<()> {
    // 密码只发送到已通过接入认证的加密通道。
    channel
        .send(&Message::Login {
            username: user.username.clone(),
            password: user.password,
        })
        // 网络发送失败保留阶段上下文。
        .await
        .context("发送账号登录请求失败")?;
    // 等待节点明确的登录结果，不将 TCP 连接当作登录成功。
    let reply: Message = channel.receive().await.context("读取账号登录响应失败")?;
    // 只有节点签发令牌才认定密码正确。
    let token = match reply {
        // 临时令牌只在当前函数内存中保存。
        Message::LoggedIn { token } => token,
        // 节点错误只作为固定诊断上下文返回。
        Message::Error(error) => bail!("节点拒绝账号登录：{error}"),
        // 其他协议消息均不能替代登录结果。
        _ => bail!("节点账号登录响应无效"),
    };
    // 节点每条连接只处理一个短期请求，撤销使用新的认证连接。
    let mut logout = simple_remote_core::secure::connect(address, key)
        // 登录成功后仍明确检查清理操作。
        .await
        .context("账号登录成功，但测试令牌撤销连接失败")?;
    // 只撤销本次测试生成的令牌，不影响用户已有登录。
    logout
        .send(&Message::Logout { token })
        .await
        .context("发送测试令牌撤销请求失败")?;
    // 必须收到节点确认，才报告清理成功。
    ensure!(
        matches!(logout.receive::<Message>().await?, Message::Ready),
        "测试令牌撤销未确认"
    );
    // 日志仅输出用户已指定的用户名，不输出密码或令牌。
    println!(
        "{address}：账号 {} 登录通过，测试令牌已撤销；未登记设备或发起远控",
        user.username
    );
    // 测试结束不保留账号密码或令牌。
    Ok(())
}
