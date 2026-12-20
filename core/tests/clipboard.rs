//! 剪贴板协议边界和加密互通回归，不访问操作系统剪贴板。
use anyhow::Result;
// 测试复用生产分块与路径规则。
use simple_remote_core::{
    clipboard::{
        CHUNK_BYTES, ClipboardWire, FileEntry, Format, MAX_FILE, MAX_TEXT, Stamp, valid_path,
    },
    protocol::Desktop,
    secure::Secure,
    stream::negotiate_stream,
};

// 拒绝路径穿越、Windows 路径别名和目录清单冲突。
#[test]
fn clipboard_paths_and_manifests_reject_unsafe_or_ambiguous_entries() {
    // 正常中文、空格、扩展名和目录都可保留。
    for path in ["资料/测试文件.txt", "folder/empty", "photo 1.png"] {
        assert!(valid_path(path));
    }
    // 对端不能选择本机任意写入位置或保留设备。
    for path in [
        "",
        "/root/file",
        "../file",
        "a/../file",
        "a//b",
        "C:/file",
        "a\\b",
        "a:b",
        "a/NUL.txt",
        "COM1",
        "x/LPT9.txt",
        "tail.",
        "tail ",
        "a\0b",
    ] {
        assert!(!valid_path(path));
    }
    // 文件条目便于构造真实跨平台清单边界。
    let file = |path: &str, size| FileEntry {
        path: path.into(),
        directory: false,
        size,
    };
    // 父目录不存在、大小写碰撞及长度声明不符都拒绝。
    assert!(Format::Files(vec![file("a/b.txt", 1)]).validate(1).is_err());
    // 不能在大小写不敏感系统覆盖另一文件。
    assert!(
        Format::Files(vec![file("a.txt", 1), file("A.txt", 1)])
            .validate(2)
            .is_err()
    );
    // 普通文件不能作为后续文件的父目录。
    assert!(
        Format::Files(vec![file("a", 1), file("a/b", 1)])
            .validate(2)
            .is_err()
    );
    // 文件体积在创建目标前检查。
    assert!(
        Format::Files(vec![file("a", MAX_FILE + 1)])
            .validate(MAX_FILE + 1)
            .is_err()
    );
    // 总长度不能少报或多报。
    assert!(Format::Files(vec![file("a", 2)]).validate(1).is_err());
    // 空目录及空文件的零字节批次合法。
    assert!(
        Format::Files(vec![
            FileEntry {
                path: "空目录".into(),
                directory: true,
                size: 0
            },
            file("空目录/空文件.txt", 0)
        ])
        .validate(0)
        .is_ok()
    );
}

// 格式、版本、角色和单块资源边界不能绕过。
#[test]
fn clipboard_limits_roles_and_debug_redaction_are_enforced() {
    // 测试主控发出的版本，在被控端按相反角色校验。
    let stamp = Stamp {
        counter: 1,
        controller: true,
    };
    // 文本与图片预算互相独立。
    assert!(Format::Text.validate(MAX_TEXT + 1).is_err());
    // 巨大 PNG 声明必须在解码前拒绝。
    assert!(
        Format::Image {
            width: 4096,
            height: 4096
        }
        .validate(1)
        .is_err()
    );
    // 小型中文文本可以进入受认证通道。
    let begin = ClipboardWire::Begin {
        stamp,
        format: Format::Text,
        total: 8,
    };
    // 不能把本端角色的内容冒充对端新版本。
    assert!(begin.validate(false).is_ok() && begin.validate(true).is_err());
    // 数据块不能超过调度所使用的小块预算。
    assert!(
        ClipboardWire::Chunk {
            stamp,
            offset: 0,
            bytes: vec![0; CHUNK_BYTES + 1]
        }
        .validate(false)
        .is_err()
    );
    // 真实返回的确认版本属于本机发起的传输。
    assert!(
        ClipboardWire::Ack { stamp, offset: 0 }
            .validate(true)
            .is_ok()
    );
    // 完成确认同样需要正确角色。
    assert!(ClipboardWire::Applied { stamp }.validate(false).is_err());
    // 外层消息的 Debug 不能泄露剪贴板文字。
    let secret = "测试专用正文不可进入日志";
    // 直接覆盖 Desktop 的派生调试路径。
    assert!(
        !format!(
            "{:?}",
            Desktop::Clipboard(ClipboardWire::Chunk {
                stamp,
                offset: 0,
                bytes: secret.as_bytes().to_vec()
            })
        )
        .contains(secret)
    );
}

// 验证新的内层消息确实经过生产 Noise 加密通道双向传输。
#[tokio::test]
async fn clipboard_chunks_cross_authenticated_stream_and_reject_old_stream_version() -> Result<()> {
    // 不使用网络或真实系统剪贴板。
    let (a, b) = tokio::io::duplex(64 * 1024);
    // 双方设备认证成功后才允许协商剪贴板。
    let (a, b) = tokio::join!(
        Secure::handshake(Box::new(a), "123456", true),
        Secure::handshake(Box::new(b), "123456", false)
    );
    // 实际生产内层流版本检查。
    let (mut a, mut b) = (a?, b?);
    // 两端都需要具备新消息能力。
    let (x, y) = tokio::join!(negotiate_stream(&mut a), negotiate_stream(&mut b));
    // 协商失败不能继续接触剪贴板。
    x?;
    y?;
    // 两个方向都使用相同的分块消息编码。
    let bytes = "双向剪贴板🙂".as_bytes().to_vec();
    // 主控向被控发送内容。
    a.send(&Desktop::Clipboard(ClipboardWire::Chunk {
        stamp: Stamp {
            counter: 1,
            controller: true,
        },
        offset: 0,
        bytes: bytes.clone(),
    }))
    .await?;
    // 认证接收后正文必须原样保留。
    assert!(
        matches!(b.receive::<Desktop>().await?, Desktop::Clipboard(ClipboardWire::Chunk { bytes: actual, .. }) if actual == bytes)
    );
    // 被控返回系统发布完成的确认。
    b.send(&Desktop::Clipboard(ClipboardWire::Applied {
        stamp: Stamp {
            counter: 1,
            controller: true,
        },
    }))
    .await?;
    // 确认也在同一加密通道中。
    assert!(matches!(
        a.receive::<Desktop>().await?,
        Desktop::Clipboard(ClipboardWire::Applied { .. })
    ));
    // 新协商必须在旧客户端出现时明确失败。
    let (x, y) = tokio::io::duplex(1024);
    // 设备秘密正确也不代表内层能力兼容。
    let (x, y) = tokio::join!(
        Secure::handshake(Box::new(x), "123456", true),
        Secure::handshake(Box::new(y), "123456", false)
    );
    // 模拟已部署的流版本2客户端。
    let (mut x, mut y) = (x?, y?);
    // 旧端只声明版本2，不进入任何剪贴板处理。
    let (new_result, old_result) = tokio::join!(
        negotiate_stream(&mut x),
        y.send(&Desktop::StreamHello { version: 2 })
    );
    // 旧端能发出消息，新端必须提示双方升级。
    old_result?;
    // 不把不兼容会话显示为成功连接。
    assert!(new_result.is_err());
    // 全部测试只使用内存传输。
    Ok(())
}
