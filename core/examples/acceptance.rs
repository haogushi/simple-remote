//! 对实际节点执行独立控制端与被控端流程，不采集真实屏幕或发送系统输入。
use anyhow::{Result, bail, ensure};
// 引入真实节点验收所需的明确依赖。
use simple_remote_core::{
    // 声明或赋值真实节点验收所需的明确状态。
    config::{ClientConfig, Network, ServerAddress},
    // 声明或赋值真实节点验收所需的明确状态。
    protocol::{Desktop, Message, VERSION},
    // 声明或赋值真实节点验收所需的明确状态。
    secure::{self, Secure},
    // 声明或赋值真实节点验收所需的明确状态。
    session::negotiate,
    // 结束当前真实节点验收分支或调用。
};
// 引入真实节点验收所需的明确依赖。
use std::time::Duration;

// 实现 rpc，封装真实节点验收的当前操作。
async fn rpc(config: &ClientConfig, request: Message) -> Result<Message> {
    // 服务接入密钥必须与节点配置一致。
    let mut channel = secure::connect(&config.server.address, &config.server.auth_key).await?;
    // 通过认证通道交换当前阶段的有类型消息。
    channel.send(&request).await?;
    // 通过认证通道交换当前阶段的有类型消息。
    channel.receive().await
    // 结束当前真实节点验收分支或调用。
}
// 实现 join，封装真实节点验收的当前操作。
async fn join(
    // 声明或赋值真实节点验收所需的明确状态。
    config: &ClientConfig,
    // 声明或赋值真实节点验收所需的明确状态。
    id: String,
    // 一次性票据绑定会话角色和有效期。
    ticket: String,
    // 声明或赋值真实节点验收所需的明确状态。
    initiator: bool,
    // 密码只在当前认证或系统凭据边界内使用。
    password: &str,
    // 执行当前真实节点验收步骤并保持调用顺序。
) -> Result<Secure> {
    // 服务接入密钥必须与节点配置一致。
    let mut channel = secure::connect(&config.server.address, &config.server.auth_key).await?;
    // 一次性票据绑定会话角色和有效期。
    channel.send(&Message::Join { id, ticket }).await?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 通过认证通道交换当前阶段的有类型消息。
        matches!(channel.receive::<Message>().await?, Message::Ready),
        // 执行当前真实节点验收步骤并保持调用顺序。
        "中继配对失败" // 结束当前真实节点验收分支或调用。
                       // 结束当前真实节点验收分支或调用。
    );
    // 密码只在当前认证或系统凭据边界内使用。
    Secure::handshake(channel.into_stream(), password, initiator).await
    // 结束当前真实节点验收分支或调用。
}
// 声明当前项的目标平台、派生能力或静态约束。
#[tokio::main]
// 实现 main，封装真实节点验收的当前操作。
async fn main() -> Result<()> {
    // 声明或赋值真实节点验收所需的明确状态。
    let args: Vec<String> = std::env::args().collect();
    // 声明或赋值真实节点验收所需的明确状态。
    let address = args.get(1).cloned().unwrap_or("127.0.0.1:18100".into());
    // 服务接入密钥必须与节点配置一致。
    let auth_key = std::env::var("SIMPLE_REMOTE_TEST_KEY")?;
    // 执行当前真实节点验收步骤并保持调用顺序。
    let config = ClientConfig {
        // 服务接入密钥必须与节点配置一致。
        server: ServerAddress { address, auth_key },
        // 声明或赋值真实节点验收所需的明确状态。
        network: Network { p2p: false },
        // 结束当前真实节点验收分支或调用。
    };
    // 部署包验收可读取私有配置，验证真实交付账号而不在命令行暴露密码。
    let deployment: Option<simple_remote_core::config::ServerConfig> =
        // 未指定部署配置时保持原有隔离测试账号。
        std::env::var_os("SIMPLE_REMOTE_TEST_CONFIG")
            // 配置格式或读取失败时立即终止验收。
            .map(|path| simple_remote_core::config::load(std::path::Path::new(&path)))
            // 将可选加载错误传播给调用者。
            .transpose()?;
    // 配置中的每个账号都必须能向实际节点登录并撤销令牌。
    if let Some(deployment) = &deployment {
        // 禁止空配置使账号验收被静默跳过。
        ensure!(!deployment.users.is_empty(), "部署包没有控制账号");
        // 按配置顺序测试，失败信息不包含任何账号秘密。
        for user in &deployment.users {
            // 通过真实加密通道发送当前账号。
            let reply = rpc(
                &config,
                Message::Login {
                    // 用户名只在本次认证中使用。
                    username: user.username.clone(),
                    // 密码只在内存及加密通道中传递。
                    password: user.password.clone(),
                },
            )
            .await?;
            // 登录失败时不输出服务器响应中的潜在敏感内容。
            let Message::LoggedIn { token } = reply else {
                // 中止验收而不把剩余账号算作通过。
                bail!("部署包控制账号登录失败");
            };
            // 每个验收令牌立即撤销，避免占用实际节点的会话容量。
            rpc(&config, Message::Logout { token }).await?;
        }
        // 只输出已通过的账号数量。
        println!(
            "通过：部署包全部 {} 个控制账号实际登录",
            deployment.users.len()
        );
    }
    // 后续完整协议验收使用包内首个账号，兼容既有默认测试配置。
    let user = deployment.as_ref().and_then(|value| value.users.first());
    // 配置已经在上方验证非空；未提供配置时使用隔离账号。
    let username = user.map_or("admin", |value| value.username.as_str());
    // 长密码的既有测试继续覆盖与旧节点配置的兼容性。
    let password = user.map_or("acceptance-password", |value| value.password.as_str());
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 执行当前真实节点验收步骤并保持调用顺序。
        matches!(
            // 执行当前真实节点验收步骤并保持调用顺序。
            rpc(
                // 执行当前真实节点验收步骤并保持调用顺序。
                &config,
                // 声明或赋值真实节点验收所需的明确状态。
                Message::Login {
                    // 声明或赋值真实节点验收所需的明确状态。
                    username: username.into(),
                    // 密码只在当前认证或系统凭据边界内使用。
                    password: "wrong".into() // 结束当前真实节点验收分支或调用。
                                             // 执行当前真实节点验收步骤并保持调用顺序。
                } // 结束当前真实节点验收分支或调用。
                  // 结束当前真实节点验收分支或调用。
            )
            // 继续完成当前真实节点验收调用并保留错误传播。
            .await?,
            // 声明或赋值真实节点验收所需的明确状态。
            Message::Error(_) // 结束当前真实节点验收分支或调用。
                              // 结束当前真实节点验收分支或调用。
        ),
        // 执行当前真实节点验收步骤并保持调用顺序。
        "错误账号密码未拒绝" // 结束当前真实节点验收分支或调用。
                             // 结束当前真实节点验收分支或调用。
    );
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 执行当前真实节点验收步骤并保持调用顺序。
        matches!(
            // 执行当前真实节点验收步骤并保持调用顺序。
            rpc(
                // 执行当前真实节点验收步骤并保持调用顺序。
                &config,
                // 声明或赋值真实节点验收所需的明确状态。
                Message::Connect {
                    // 登录令牌决定主动控制权限。
                    token: "invalid".into(),
                    // 声明或赋值真实节点验收所需的明确状态。
                    device: "123456".into() // 结束当前真实节点验收分支或调用。
                                            // 执行当前真实节点验收步骤并保持调用顺序。
                } // 结束当前真实节点验收分支或调用。
                  // 结束当前真实节点验收分支或调用。
            )
            // 继续完成当前真实节点验收调用并保留错误传播。
            .await?,
            // 声明或赋值真实节点验收所需的明确状态。
            Message::Error(_) // 结束当前真实节点验收分支或调用。
                              // 结束当前真实节点验收分支或调用。
        ),
        // 执行当前真实节点验收步骤并保持调用顺序。
        "未登录控制未拒绝" // 结束当前真实节点验收分支或调用。
                           // 结束当前真实节点验收分支或调用。
    );
    // 登录令牌决定主动控制权限。
    let token = match rpc(
        // 执行当前真实节点验收步骤并保持调用顺序。
        &config,
        // 声明或赋值真实节点验收所需的明确状态。
        Message::Login {
            // 声明或赋值真实节点验收所需的明确状态。
            username: username.into(),
            // 密码只在当前认证或系统凭据边界内使用。
            password: password.into(),
        // 结束当前真实节点验收分支或调用。
        },
    // 结束当前真实节点验收分支或调用。
    )
    // 继续完成当前真实节点验收调用并保留错误传播。
    .await?
    // 执行当前真实节点验收步骤并保持调用顺序。
    {
        // 登录令牌决定主动控制权限。
        Message::LoggedIn { token } => token,
        // 终止当前失败路径并向调用者返回原因。
        _ => bail!("登录失败"),
    // 结束当前真实节点验收分支或调用。
    };
    // 执行当前真实节点验收步骤并保持调用顺序。
    let mut wrong_config = config.clone();
    // 服务接入密钥必须与节点配置一致。
    wrong_config.server.auth_key.push_str("wrong");
    // 限制等待时间并及时释放连接资源。
    let wrong = tokio::time::timeout(
        // 声明或赋值真实节点验收所需的明确状态。
        Duration::from_secs(3),
        // 服务接入密钥必须与节点配置一致。
        secure::connect(&wrong_config.server.address, &wrong_config.server.auth_key),
        // 结束当前真实节点验收分支或调用。
    )
    // 继续完成当前真实节点验收调用并保留错误传播。
    .await;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(!matches!(wrong, Ok(Ok(_))), "错误服务密钥未拒绝");
    // 服务接入密钥必须与节点配置一致。
    println!("通过：错误账号密码、未登录控制、错误 auth_key 均拒绝");
    // 旧版九位设备仍可在升级后的节点上线，不破坏已有部署。
    let mut legacy_host = secure::connect(&config.server.address, &config.server.auth_key).await?;
    // 用独立身份验证旧设备的外层登记兼容性。
    legacy_host
        .send(&Message::Register {
            version: VERSION,
            device: "123456789".into(),
            identity: "22222222-2222-4222-8222-222222222222".into(),
        })
        .await?;
    // 兼容校验必须通过真实节点返回而不是本地格式函数。
    ensure!(
        matches!(legacy_host.receive::<Message>().await?, Message::Registered),
        "旧九位设备登记兼容失败"
    );
    // 释放测试专用旧设备连接，不干预其他设备。
    drop(legacy_host);
    // 余下完整中继和 P2P 流程使用新六位设备码与六位密码。
    println!("通过：旧九位设备兼容登记，新六位设备进入完整认证与传输验收");
    // 服务接入密钥必须与节点配置一致。
    let mut host = secure::connect(&config.server.address, &config.server.auth_key).await?;
    // 按协议顺序发送消息，失败向上传递。
    host.send(&Message::Register {
        // 声明或赋值真实节点验收所需的明确状态。
        version: VERSION,
        // 声明或赋值真实节点验收所需的明确状态。
        device: "123456".into(),
        // 稳定设备身份用于防止设备码被其他客户端占用。
        identity: "11111111-1111-4111-8111-111111111111".into(),
        // 结束当前真实节点验收分支或调用。
    })
    // 继续完成当前真实节点验收调用并保留错误传播。
    .await?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 读取完整消息后再进入后续处理。
        matches!(host.receive::<Message>().await?, Message::Registered),
        // 执行当前真实节点验收步骤并保持调用顺序。
        "被控免登录登记失败" // 结束当前真实节点验收分支或调用。
                             // 结束当前真实节点验收分支或调用。
    );
    // 密码只在当前认证或系统凭据边界内使用。
    for (label, p2p, wrong_password) in [
        // 执行当前真实节点验收步骤并保持调用顺序。
        ("纯中继", false, false),
        // 执行当前真实节点验收步骤并保持调用顺序。
        ("P2P", true, false),
        // 执行当前真实节点验收步骤并保持调用顺序。
        ("错误设备密码", false, true),
        // 执行当前真实节点验收步骤并保持调用顺序。
    ] {
        // 执行当前真实节点验收步骤并保持调用顺序。
        let mut config = config.clone();
        // 执行当前真实节点验收步骤并保持调用顺序。
        config.network.p2p = p2p;
        // 执行当前真实节点验收步骤并保持调用顺序。
        let response = rpc(
            // 执行当前真实节点验收步骤并保持调用顺序。
            &config,
            // 声明或赋值真实节点验收所需的明确状态。
            Message::Connect {
                // 登录令牌决定主动控制权限。
                token: token.clone(),
                // 声明或赋值真实节点验收所需的明确状态。
                device: "123456".into(),
                // 结束当前真实节点验收分支或调用。
            },
            // 结束当前真实节点验收分支或调用。
        )
        // 继续完成当前真实节点验收调用并保留错误传播。
        .await?;
        // 一次性票据绑定会话角色和有效期。
        let Message::Session { id, ticket } = response else {
            // 终止当前失败路径并向调用者返回原因。
            bail!("会话分配失败");
            // 结束当前真实节点验收分支或调用。
        };
        // 声明或赋值真实节点验收所需的明确状态。
        let Message::Incoming {
            // 声明或赋值真实节点验收所需的明确状态。
            id: host_id,
            // 一次性票据绑定会话角色和有效期。
            ticket: host_ticket,
            // 读取完整消息后再进入后续处理。
        } = host.receive::<Message>().await?
        // 处理当前条件未满足时的替代路径。
        else {
            // 终止当前失败路径并向调用者返回原因。
            bail!("未收到被控通知");
            // 结束当前真实节点验收分支或调用。
        };
        // 按协议顺序发送消息，失败向上传递。
        host.send(&Message::Pong).await?;
        // 执行当前真实节点验收步骤并保持调用顺序。
        let host_config = config.clone();
        // 为独立工作创建受生命周期约束的任务。
        let host_task = tokio::spawn(async move {
            // 通过认证通道交换当前阶段的有类型消息。
            let channel = join(
                // 执行当前真实节点验收步骤并保持调用顺序。
                &host_config,
                // 执行当前真实节点验收步骤并保持调用顺序。
                host_id,
                // 一次性票据绑定会话角色和有效期。
                host_ticket,
                // 执行当前真实节点验收步骤并保持调用顺序。
                false,
                // 密码只在当前认证或系统凭据边界内使用。
                "654321",
                // 结束当前真实节点验收分支或调用。
            )
            // 继续完成当前真实节点验收调用并保留错误传播。
            .await?;
            // 通过认证通道交换当前阶段的有类型消息。
            let (mut channel, direct) =
                // 密码只在当前认证或系统凭据边界内使用。
                negotiate(channel, &host_config, "654321", false).await?;
            // 通过认证通道交换当前阶段的有类型消息。
            channel
                // 按协议顺序发送消息，失败向上传递。
                .send(&Desktop::Frame {
                    // 校验或使用画面宽度边界。
                    width: 1920,
                    // 校验或使用画面高度边界。
                    height: 1080,
                    // 传输或校验有界 JPEG 图像载荷。
                    jpeg: vec![77; 4 * 1024 * 1024],
                    // 结束当前真实节点验收分支或调用。
                })
                // 继续完成当前真实节点验收调用并保留错误传播。
                .await?;
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 通过认证通道交换当前阶段的有类型消息。
                matches!(channel.receive::<Desktop>().await?, Desktop::Close),
                // 执行当前真实节点验收步骤并保持调用顺序。
                "会话结束响应错误" // 结束当前真实节点验收分支或调用。
                                   // 结束当前真实节点验收分支或调用。
            );
            // 声明或赋值真实节点验收所需的明确状态。
            Ok::<bool, anyhow::Error>(direct)
            // 结束当前真实节点验收分支或调用。
        });
        // 执行当前真实节点验收步骤并保持调用顺序。
        let control_task = async {
            // 密码只在当前认证或系统凭据边界内使用。
            let password = if wrong_password {
                // 执行当前真实节点验收步骤并保持调用顺序。
                "invalid"
            // 处理当前条件未满足时的替代路径。
            } else {
                // 密码只在当前认证或系统凭据边界内使用。
                "654321"
                // 结束当前真实节点验收分支或调用。
            };
            // 密码只在当前认证或系统凭据边界内使用。
            let channel = join(&config, id, ticket, true, password).await?;
            // 密码只在当前认证或系统凭据边界内使用。
            let (mut channel, direct) = negotiate(channel, &config, password, true).await?;
            // 传输或校验有界 JPEG 图像载荷。
            let Desktop::Frame { jpeg, .. } = channel.receive::<Desktop>().await? else {
                // 终止当前失败路径并向调用者返回原因。
                bail!("测试载荷响应错误");
                // 结束当前真实节点验收分支或调用。
            };
            // 拒绝不满足当前阶段约束的数据。
            ensure!(
                // 传输或校验有界 JPEG 图像载荷。
                jpeg.len() == 4 * 1024 * 1024 && jpeg.iter().all(|byte| *byte == 77),
                // 执行当前真实节点验收步骤并保持调用顺序。
                "载荷内容损坏" // 结束当前真实节点验收分支或调用。
                               // 结束当前真实节点验收分支或调用。
            );
            // 通过认证通道交换当前阶段的有类型消息。
            channel.send(&Desktop::Close).await?;
            // 等被控端收到结束消息后才释放连接，避免 QUIC 提前关闭丢弃在途消息。
            Ok::<(Secure, bool), anyhow::Error>((channel, direct))
            // 结束当前真实节点验收分支或调用。
        };
        // 限制等待时间并及时释放连接资源。
        let result = tokio::time::timeout(Duration::from_secs(25), control_task).await;
        // 限制等待时间并及时释放连接资源。
        let host_result = tokio::time::timeout(Duration::from_secs(5), host_task).await;
        // 密码只在当前认证或系统凭据边界内使用。
        if wrong_password {
            // 拒绝不满足当前阶段约束的数据。
            ensure!(!matches!(result, Ok(Ok(_))), "错误设备密码未拒绝");
            // 拒绝不满足当前阶段约束的数据。
            ensure!(!matches!(host_result, Ok(Ok(Ok(_)))), "被控错误接受密码");
        // 处理当前条件未满足时的替代路径。
        } else {
            // 执行当前真实节点验收步骤并保持调用顺序。
            let (_channel, direct) = result??;
            // 执行当前真实节点验收步骤并保持调用顺序。
            let host_direct = host_result???;
            // 拒绝不满足当前阶段约束的数据。
            ensure!(direct == p2p && host_direct == p2p, "传输路径与预期不一致");
            // 结束当前真实节点验收分支或调用。
        }
        // 输出 UTF-8 状态且不包含认证秘密。
        println!("通过：{label}");
        // 结束当前真实节点验收分支或调用。
    }
    // 执行当前真实节点验收步骤并保持调用顺序。
    rpc(
        // 执行当前真实节点验收步骤并保持调用顺序。
        &config,
        // 声明或赋值真实节点验收所需的明确状态。
        Message::Logout {
            // 登录令牌决定主动控制权限。
            token: token.clone(),
            // 结束当前真实节点验收分支或调用。
        },
        // 结束当前真实节点验收分支或调用。
    )
    // 继续完成当前真实节点验收调用并保留错误传播。
    .await?;
    // 拒绝不满足当前阶段约束的数据。
    ensure!(
        // 执行当前真实节点验收步骤并保持调用顺序。
        matches!(
            // 执行当前真实节点验收步骤并保持调用顺序。
            rpc(
                // 执行当前真实节点验收步骤并保持调用顺序。
                &config,
                // 声明或赋值真实节点验收所需的明确状态。
                Message::Connect {
                    // 登录令牌决定主动控制权限。
                    token,
                    // 声明或赋值真实节点验收所需的明确状态。
                    device: "123456".into() // 结束当前真实节点验收分支或调用。
                                            // 执行当前真实节点验收步骤并保持调用顺序。
                } // 结束当前真实节点验收分支或调用。
                  // 结束当前真实节点验收分支或调用。
            )
            // 继续完成当前真实节点验收调用并保留错误传播。
            .await?,
            // 声明或赋值真实节点验收所需的明确状态。
            Message::Error(_) // 结束当前真实节点验收分支或调用。
                              // 结束当前真实节点验收分支或调用。
        ),
        // 执行当前真实节点验收步骤并保持调用顺序。
        "退出登录后的令牌未失效" // 结束当前真实节点验收分支或调用。
                                 // 结束当前真实节点验收分支或调用。
    );
    // 输出 UTF-8 状态且不包含认证秘密。
    println!("通过：退出登录后无法继续发起控制");
    // 向调用者返回当前真实节点验收处理结果。
    Ok(())
    // 结束当前真实节点验收分支或调用。
}
