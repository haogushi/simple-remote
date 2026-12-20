//! 端到端剪贴板分块协议；所有大小、路径和并发窗口均有明确上限。
use anyhow::{Result, ensure};
// 剪贴板元数据与数据仅通过设备认证后的加密通道发送。
use serde::{Deserialize, Serialize};

// 单块足够小，文件不会以大消息阻塞同方向键鼠。
pub const CHUNK_BYTES: usize = 8 * 1024;
// 最多两块未确认，限制 TCP 发送队列中的剪贴板数据。
pub const CHUNK_WINDOW: u64 = 2;
// 文本按 UTF-8 字节限制，不截断多字节字符。
pub const MAX_TEXT: u64 = 1024 * 1024;
// 图片保持无损 PNG，压缩后大小也受限。
pub const MAX_IMAGE: u64 = 4 * 1024 * 1024;
// 文件批次和单文件分别限制磁盘占用。
pub const MAX_FILES: u64 = 128 * 1024 * 1024;
// 单文件限制便于取消和缓存管理。
pub const MAX_FILE: u64 = 64 * 1024 * 1024;
// 空目录也计入条目上限，避免海量目录攻击。
pub const MAX_ENTRIES: usize = 512;

// 逻辑时钟避免两端同时复制后反复覆盖，同序号时控制端优先。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stamp {
    // 每次本地变化递增，也吸收对端已观察到的逻辑时间。
    pub counter: u64,
    // 仅用于当前连接内的冲突排序，不记录设备身份或内容。
    pub controller: bool,
}
// 相对路径只描述复制的根文件或目录下的内容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    // 统一使用斜杠分隔，跨平台处理前严格校验。
    pub path: String,
    // 目录长度必须为零，空目录同样可以复制。
    pub directory: bool,
    // 文件实际传输字节数，不能超过声明范围。
    pub size: u64,
}
// 文件名属于私有元数据，不直接输出到日志。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    // 普通文本不转换换行，保持复制内容原样。
    Text,
    // 图片声明尺寸，解码前再次核对 PNG 头。
    Image { width: u32, height: u32 },
    // 文件按清单中的非目录项顺序连续传输，不使用不受控的归档解压。
    Files(Vec<FileEntry>),
}
// 调试输出只说明格式，避免泄露文件名。
impl std::fmt::Debug for Format {
    // 即使外层 Desktop 派生 Debug，也不会打印用户内容。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 文件和图片仅显示固定的格式名。
        f.write_str(match self {
            Self::Text => "Text",
            Self::Image { .. } => "Image",
            Self::Files(_) => "Files",
        })
    }
}
// 每个数据包都属于唯一逻辑版本，旧传输可被新复制立即替换。
#[derive(Clone, Serialize, Deserialize)]
pub enum ClipboardWire {
    // 元数据先校验再创建缓存文件。
    Begin {
        stamp: Stamp,
        format: Format,
        total: u64,
    },
    // 内容块只在明确的偏移上顺序写入。
    Chunk {
        stamp: Stamp,
        offset: u64,
        bytes: Vec<u8>,
    },
    // 完整内容的 SHA-256 核验成功后才写入系统剪贴板。
    End {
        stamp: Stamp,
        digest: [u8; 32],
    },
    // 累计确认归还发送额度，输入无需等待此确认。
    Ack {
        stamp: Stamp,
        offset: u64,
    },
    // 系统剪贴板已发布，发送方才可转发对应粘贴快捷键。
    Applied {
        stamp: Stamp,
    },
    // 对端磁盘或剪贴板不可用时只取消该次复制。
    Abort {
        stamp: Stamp,
    },
}
// 禁止默认 Debug 将剪贴板正文或文件字节写入日志。
impl std::fmt::Debug for ClipboardWire {
    // 数据包调试仅保留消息种类。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 不包含正文、文件名或摘要。
        f.write_str(match self {
            Self::Begin { .. } => "ClipboardBegin",
            Self::Chunk { .. } => "ClipboardChunk",
            Self::End { .. } => "ClipboardEnd",
            Self::Ack { .. } => "ClipboardAck",
            Self::Applied { .. } => "ClipboardApplied",
            Self::Abort { .. } => "ClipboardAbort",
        })
    }
}
// 网络接收端先做轻量校验，不在收帧或输入线程访问磁盘。
impl ClipboardWire {
    // 所有种类都携带所属版本，便于取消、丢弃和冲突处理。
    pub fn stamp(&self) -> Stamp {
        // 不复制数据块。
        match self {
            Self::Begin { stamp, .. }
            | Self::Chunk { stamp, .. }
            | Self::End { stamp, .. }
            | Self::Ack { stamp, .. }
            | Self::Applied { stamp }
            | Self::Abort { stamp } => *stamp,
        }
    }
    // 元数据和单块长度在进入工作线程前验证。
    pub fn validate(&self, local_controller: bool) -> Result<()> {
        // 响应的版本归属于本端，内容的版本必须属于对端。
        let response = matches!(self, Self::Ack { .. } | Self::Applied { .. });
        // 上限远大于实际会话次数，同时防止对端时钟溢出。
        ensure!(
            self.stamp().counter > 0
                && self.stamp().counter <= u32::MAX as u64
                && (matches!(self, Self::Abort { .. })
                    || self.stamp().controller
                        == if response {
                            local_controller
                        } else {
                            !local_controller
                        }),
            "剪贴板版本无效"
        );
        // 不信任对端的偏移、大小或清单。
        match self {
            // 文件清单验证包含重名、路径和资源限制。
            Self::Begin { format, total, .. } => format.validate(*total)?,
            // 空块不传输，空文件由清单和结束消息表示。
            Self::Chunk { offset, bytes, .. } => ensure!(
                !bytes.is_empty()
                    && bytes.len() <= CHUNK_BYTES
                    && *offset <= MAX_FILES
                    && bytes.len() as u64 <= MAX_FILES - *offset,
                "剪贴板分块超过限制"
            ),
            // 确认不能声明超出所有格式的最大范围。
            Self::Ack { offset, .. } => ensure!(*offset <= MAX_FILES, "剪贴板确认越界"),
            // 结束与取消没有动态载荷。
            Self::End { .. } | Self::Abort { .. } | Self::Applied { .. } => {}
        }
        // 格式与角色都通过后才允许投递。
        Ok(())
    }
}
// 路径校验同时考虑 Windows 与 macOS，避免跨平台写入不同位置。
pub fn valid_path(path: &str) -> bool {
    // 禁止绝对路径、反斜杠、空组件、盘符、控制字符和 NTFS 备用流。
    if path.is_empty() || path.len() > 2048 || path.split('/').count() > 16 {
        // 不尝试自动修复恶意路径。
        return false;
    }
    // 每个目录和文件名都必须能安全映射到两端。
    path.split('/').all(|part| {
        // Windows 忽略尾部空格或点，必须拒绝以免产生别名。
        let basic = !part.is_empty()
            && part != "."
            && part != ".."
            && part.len() <= 240
            && !part.ends_with([' ', '.'])
            && !part.chars().any(|c| {
                c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            });
        // 保留设备名包括带扩展名的形式。
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        // 拒绝 Windows 设备名及数字设备别名。
        basic
            && !matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            && !(stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.as_bytes()[3].is_ascii_digit())
    })
}
// 载荷的磁盘/内存预算由元数据显式限制。
impl Format {
    // 文本和图片不使用磁盘预算，文件清单需完整、唯一且父目录先出现。
    pub fn validate(&self, total: u64) -> Result<()> {
        // 不同格式各自保持较小预算。
        match self {
            // 空文本允许通过，表示明确复制的空字符串。
            Self::Text => ensure!(total <= MAX_TEXT, "剪贴板文字超过1MiB"),
            // 防止 PNG 解压炸弹和尺寸整数溢出。
            Self::Image { width, height } => ensure!(
                total > 0
                    && total <= MAX_IMAGE
                    && *width > 0
                    && *height > 0
                    && *width <= 4096
                    && *height <= 4096
                    && u64::from(*width) * u64::from(*height) <= 3840 * 2160,
                "剪贴板图片超过限制"
            ),
            // 文件清单不仅限制大小，也限制目录数和路径长度。
            Self::Files(entries) => {
                // 超大清单不能先创建大量空文件。
                ensure!(
                    !entries.is_empty() && entries.len() <= MAX_ENTRIES && total <= MAX_FILES,
                    "剪贴板文件数量或体积超过限制"
                );
                // 小写键拒绝 Windows 与常见 macOS 文件系统上的大小写碰撞。
                let mut paths = std::collections::HashMap::new();
                // 文件总长度必须与接收声明完全一致。
                let mut sum = 0u64;
                // 顺序清单使创建父目录无需递归猜测。
                for entry in entries {
                    // 不允许上级目录逃逸、保留名、重名或超长文件。
                    ensure!(
                        valid_path(&entry.path)
                            && entry.size <= MAX_FILE
                            && (!entry.directory || entry.size == 0),
                        "剪贴板文件路径或大小无效"
                    );
                    // 对比键只在校验中使用，不改变实际 Unicode 文件名。
                    let key = entry.path.to_lowercase();
                    // 子目录的父项必须已声明为目录。
                    if let Some((parent, _)) = key.rsplit_once('/') {
                        // 文件不能作为另一个路径的父项。
                        ensure!(paths.get(parent) == Some(&true), "剪贴板父目录无效");
                    }
                    // 覆盖同名文件或目录都会破坏清单边界。
                    ensure!(
                        paths.insert(key, entry.directory).is_none(),
                        "剪贴板文件重名"
                    );
                    // 已知单文件与条目上限保证求和不溢出。
                    sum += entry.size;
                }
                // 接收端不接受少报或多报的传输字节数。
                ensure!(sum == total, "剪贴板文件总长度不一致");
            }
        }
        // 已经限定到可处理的资源范围。
        Ok(())
    }
}
