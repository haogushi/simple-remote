//! 共享安全库适配：读取本地复制内容，完成接收后写系统剪贴板，不调用平台专有 API。
use anyhow::{Context, Result, ensure};
// 图片以无损 PNG 传输，原始像素用于判断内容是否发生变化。
use image::ImageEncoder;
// 清单与资源限制由两端共享。
use simple_remote_core::clipboard::{FileEntry, Format, MAX_ENTRIES, MAX_IMAGE, MAX_TEXT};
// 摘要只在内存中去重，禁止将用户剪贴板内容写日志。
use sha2::{Digest, Sha256};
// 文件路径和时间戳只用于当前受认证会话。
use std::{
    borrow::Cow,
    io::Cursor,
    path::{Path, PathBuf},
    time::SystemTime,
};

// 文件源的大小和修改时间在打开前后都检查，避免传输变化中的文件。
pub(crate) struct FileSource {
    // 仅从本机系统剪贴板得到，绝不由对端提供绝对路径。
    pub path: PathBuf,
    // 文件修改会取消当前复制，用户可以重新复制。
    pub modified: SystemTime,
    // 与清单中的文件长度保持一致。
    pub size: u64,
}
// 文件列表包含根路径、递归清单和有限的本地源文件。
pub(crate) struct FileBatch {
    // 接收完成后写入系统剪贴板的根路径。
    pub roots: Vec<PathBuf>,
    // 父目录先于子文件，保留空目录。
    pub entries: Vec<FileEntry>,
    // 仅非目录项有内容，顺序与清单一致。
    pub sources: Vec<FileSource>,
}
// 系统快照不派生 Debug，避免意外输出正文、图片或本地路径。
pub(crate) enum Snapshot {
    // 文本保持 UTF-8 原样。
    Text(String),
    // 系统图片以 RGBA 保存，编码只在内容发生变化时进行。
    Image {
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    },
    // 文件不整体读入内存，而是由独立发送线程按块读取。
    Files(FileBatch),
}
// 系统接口可在测试中用单条内存替身替换，不修改真实剪贴板。
pub(crate) trait ClipboardStore {
    // 没有受支持内容属于正常状态，不自动擦除对端剪贴板。
    fn read(&mut self) -> Result<Option<Snapshot>>;
    // 文件只能写已接收完成的本地暂存路径。
    fn write(&mut self, value: &Snapshot) -> Result<()>;
}
// 句柄只在所属工作线程创建和使用。
pub(crate) struct SystemClipboard(arboard::Clipboard);
// 跨平台库负责各系统原生剪贴板格式。
impl SystemClipboard {
    // 必须在设备认证完成后调用。
    pub fn open() -> Result<Self> {
        // 不在错误文本中拼接任何剪贴板内容。
        Ok(Self(
            arboard::Clipboard::new().context("系统剪贴板暂不可用")?,
        ))
    }
}
// 文件列表优先于图片和文字，避免把文件路径误当成普通文本。
impl ClipboardStore for SystemClipboard {
    // 读取失败会由会话工作线程低频重试。
    fn read(&mut self) -> Result<Option<Snapshot>> {
        // 锁屏或其他用户会话不读取原登录用户的剪贴板。
        if !super::clipboard_allowed() {
            return Ok(None);
        }
        // 系统文件格式由 arboard 安全封装，不依赖手写 FFI。
        match self.0.get().file_list() {
            // 复制文件时只读取清单和元数据。
            Ok(paths) if !paths.is_empty() => {
                return Ok(Some(Snapshot::Files(FileBatch::inspect(paths)?)));
            }
            // 无文件列表继续尝试其他格式。
            Ok(_) | Err(arboard::Error::ContentNotAvailable) => {}
            // 系统繁忙不能当成空剪贴板。
            Err(error) => return Err(error.into()),
        }
        // 图片优先于可能附带的文本说明。
        match self.0.get_image() {
            // 先检查尺寸、总像素和缓冲长度，再创建快照。
            Ok(value) => {
                // 超大图片不进入编码或网络队列。
                let (width, height) = (u32::try_from(value.width)?, u32::try_from(value.height)?);
                // 压缩长度尚未知，使用最小非空值验证尺寸预算。
                Format::Image { width, height }.validate(1)?;
                // 格式长度必须与系统返回像素一致。
                ensure!(
                    value.bytes.len() == width as usize * height as usize * 4,
                    "系统剪贴板图片尺寸无效"
                );
                // 使用库已经分配的像素，不再复制整幅图像。
                return Ok(Some(Snapshot::Image {
                    width,
                    height,
                    rgba: value.bytes.into_owned(),
                }));
            }
            // 无图片继续尝试普通文本。
            Err(arboard::Error::ContentNotAvailable) => {}
            // 读取错误不触发内容替换。
            Err(error) => return Err(error.into()),
        }
        // 最后读取纯文本，富文本保留可用的文字内容。
        match self.0.get_text() {
            // 按字节限制，禁止截断后传输错误的 Unicode。
            Ok(text) => {
                ensure!(text.len() as u64 <= MAX_TEXT, "剪贴板文字超过1MiB");
                Ok(Some(Snapshot::Text(text)))
            }
            // 不支持的其他格式不改变本机或对端内容。
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            // 系统忙时交由后台重试。
            Err(error) => Err(error.into()),
        }
    }
    // 不自动粘贴、不执行文件、不删除源文件。
    fn write(&mut self, value: &Snapshot) -> Result<()> {
        // 锁屏期间不发布对端数据；工作线程会按既有策略有限重试。
        ensure!(super::clipboard_allowed(), "当前登录会话暂不允许剪贴板同步");
        // 原生库自动使用各系统能被粘贴操作识别的格式。
        match value {
            // 空文本也是用户明确复制的内容。
            Snapshot::Text(text) => self.0.set_text(text.as_str())?,
            // 系统复制图片会持有独立数据。
            Snapshot::Image {
                width,
                height,
                rgba,
            } => self.0.set_image(arboard::ImageData {
                width: *width as usize,
                height: *height as usize,
                bytes: Cow::Borrowed(rgba),
            })?,
            // 路径只指向已完成的本地缓存，资源管理器/Finder 可直接粘贴。
            Snapshot::Files(batch) => self.0.set().file_list(&batch.roots)?,
        }
        // 设置失败向上返回，不能提前报告同步完成。
        Ok(())
    }
}
// 所有本地递归都受清单数量、路径深度和体积上限约束。
impl FileBatch {
    // 不跟随符号链接，不把设备节点、管道或套接字作为普通文件发送。
    pub fn inspect(roots: Vec<PathBuf>) -> Result<Self> {
        // 根路径数量也必须受限。
        ensure!(
            !roots.is_empty() && roots.len() <= MAX_ENTRIES,
            "剪贴板文件数量超过限制"
        );
        // 输出只包含实际复制的根项。
        let mut batch = Self {
            roots,
            entries: Vec::new(),
            sources: Vec::new(),
        };
        // 先克隆少量路径以便递归构造内部清单。
        for root in batch.roots.clone() {
            // 不把无名称的文件系统根目录当作可复制的单项。
            let name = root
                .file_name()
                .and_then(|name| name.to_str())
                .context("剪贴板文件名需要UTF-8")?;
            // 递归只使用已经验证过的相对路径。
            batch.visit(&root, name.to_owned())?;
        }
        // 校验重复根名称、大小写碰撞及总长度。
        Format::Files(batch.entries.clone()).validate(batch.total())?;
        // 本机绝对路径永远不会进入线协议。
        Ok(batch)
    }
    // 总大小在每次添加时已检查，不会发生整数溢出。
    pub fn total(&self) -> u64 {
        self.sources.iter().map(|source| source.size).sum()
    }
    // 深度限制先于读取子目录，防止递归无界增长。
    fn visit(&mut self, absolute: &Path, relative: String) -> Result<()> {
        // 禁止目录穿越、Windows 设备名、重复路径和过多条目。
        ensure!(
            simple_remote_core::clipboard::valid_path(&relative)
                && self.entries.len() < MAX_ENTRIES,
            "剪贴板文件路径或数量超过限制"
        );
        // symlink_metadata 不跟随任何当前项的符号链接。
        let metadata = std::fs::symlink_metadata(absolute).context("无法读取待复制文件")?;
        // 仅接受普通文件及目录，避免读取系统设备或无限流。
        ensure!(
            !metadata.is_symlink() && (metadata.is_file() || metadata.is_dir()),
            "剪贴板不接受链接或特殊文件"
        );
        // 父目录在枚举子项之前登记。
        self.entries.push(FileEntry {
            path: relative.clone(),
            directory: metadata.is_dir(),
            size: if metadata.is_file() {
                metadata.len()
            } else {
                0
            },
        });
        // 每个文件在开始读取前确定声明长度和修改时间。
        if metadata.is_file() {
            // 超大文件立即停止，不继续扫描后续目录。
            ensure!(
                metadata.len() <= simple_remote_core::clipboard::MAX_FILE
                    && self.total().saturating_add(metadata.len())
                        <= simple_remote_core::clipboard::MAX_FILES,
                "剪贴板文件超过体积限制"
            );
            // 修改时间只用于本机去重及传输一致性。
            self.sources.push(FileSource {
                path: absolute.to_owned(),
                modified: metadata.modified()?,
                size: metadata.len(),
            });
        } else {
            // 在收集目录条目时同样设限，不能先分配无限列表。
            let mut children = Vec::new();
            // 逐项检查，不使用无界 collect。
            for child in std::fs::read_dir(absolute)? {
                // 目录内尚未访问的条目也计入资源限制。
                ensure!(
                    children.len() + self.entries.len() < MAX_ENTRIES,
                    "剪贴板文件数量超过限制"
                );
                // 文件系统错误明确终止当前复制。
                children.push(child?);
            }
            // 稳定排序避免同一目录被误判为变化。
            children.sort_by_key(|child| child.file_name());
            // 每一层都会重新检查路径长度和深度。
            for child in children {
                // Unicode 无法表示时拒绝，而不是替换成冲突名称。
                let name = child
                    .file_name()
                    .to_str()
                    .context("剪贴板文件名需要UTF-8")?
                    .to_owned();
                // 不允许子项改变已经声明的根路径。
                self.visit(&child.path(), format!("{relative}/{name}"))?;
            }
        }
        // 当前节点的检查和清单写入均已完成。
        Ok(())
    }
}
// 快照变化检测不包含实际文件正文，文件正文按需逐块读取。
impl Snapshot {
    // 图片按原始像素去重，避免不同 PNG 编码造成回传循环。
    pub fn fingerprint(&self) -> [u8; 32] {
        // 所有摘要只在进程内保存。
        let mut hash = Sha256::new();
        // 类型标签避免文字字节与图片字节发生语义碰撞。
        match self {
            // 包括 UTF-8 和换行的全部内容。
            Self::Text(text) => {
                hash.update([0]);
                hash.update(text.as_bytes());
            }
            // 尺寸也参与判断，防止相同字节被错误复用。
            Self::Image {
                width,
                height,
                rgba,
            } => {
                hash.update([1]);
                hash.update(width.to_le_bytes());
                hash.update(height.to_le_bytes());
                hash.update(rgba);
            }
            // 文件名、长度和修改时间共同判断重新复制或编辑。
            Self::Files(batch) => {
                // 文件与其他类型明确分开。
                hash.update([2]);
                // 路径只留在本机摘要中，传输只使用相对清单。
                for root in &batch.roots {
                    hash.update(root.as_os_str().to_string_lossy().as_bytes());
                    hash.update([0]);
                }
                // 清单中包含空目录，也必须参与去重。
                for entry in &batch.entries {
                    hash.update(entry.path.as_bytes());
                    hash.update([u8::from(entry.directory)]);
                    hash.update(entry.size.to_le_bytes());
                }
                // 同一路径文件发生编辑后允许再次同步。
                for source in &batch.sources {
                    hash.update(
                        source
                            .modified
                            .duration_since(SystemTime::UNIX_EPOCH)
                            .map(|value| value.as_nanos())
                            .unwrap_or_default()
                            .to_le_bytes(),
                    );
                }
            }
        }
        // 返回固定大小标识，不保留额外正文副本。
        hash.finalize().into()
    }
    // 文字和 PNG 作为内存源；文件仅返回清单和文件句柄来源。
    pub fn into_source(self) -> Result<Source> {
        // 大图片的压缩结果仍不得超过传输上限。
        match self {
            // 不再复制文本字节。
            Self::Text(text) => Ok(Source::Blob {
                format: Format::Text,
                bytes: text.into_bytes(),
            }),
            // 有界写入器防止编码先分配超出预算的 PNG。
            Self::Image {
                width,
                height,
                rgba,
            } => {
                // 最大压缩载荷严格限制在4MiB。
                let mut output = LimitedBytes(Vec::new());
                // 编码在系统工作线程中运行，不阻塞输入或网络接收。
                image::codecs::png::PngEncoder::new(&mut output).write_image(
                    &rgba,
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )?;
                // 尺寸与载荷均符合上限才能发布。
                Format::Image { width, height }.validate(output.0.len() as u64)?;
                // 传输只保留压缩数据。
                Ok(Source::Blob {
                    format: Format::Image { width, height },
                    bytes: output.0,
                })
            }
            // 保持文件按清单顺序逐块传输。
            Self::Files(batch) => Ok(Source::Files(batch)),
        }
    }
}
// 文件源与小型内存源共用分块协议。
pub(crate) enum Source {
    // 只有文字和已压缩 PNG 会完整驻留内存。
    Blob { format: Format, bytes: Vec<u8> },
    // 文件不整体打包或读入 Vec。
    Files(FileBatch),
}
// 接收的文本/图片完成摘要核验后才在后台解码。
pub(crate) fn decode_blob(format: &Format, bytes: Vec<u8>) -> Result<Snapshot> {
    // 先检查声明，不让恶意 PNG 触发超额分配。
    format.validate(bytes.len() as u64)?;
    // 文件必须走独立暂存路径，不能作为内存包解压。
    match format {
        // 不接受非法 UTF-8，也不以替换字符改变内容。
        Format::Text => Ok(Snapshot::Text(
            String::from_utf8(bytes).context("剪贴板文字编码无效")?,
        )),
        // 图片头必须与线协议声明完全相同。
        Format::Image { width, height } => {
            // 先读取尺寸，尚未解压完整像素。
            ensure!(
                image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png)
                    .into_dimensions()?
                    == (*width, *height),
                "剪贴板PNG尺寸不一致"
            );
            // 解码器自身也设置内存和尺寸边界。
            let mut reader =
                image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
            // 使用库的标准分配限制，再收紧到本协议范围。
            let mut limits = image::Limits::default();
            // 不能通过 PNG 头绕过声明尺寸上限。
            limits.max_image_width = Some(4096);
            // 高度也必须显式受限。
            limits.max_image_height = Some(4096);
            // 预留解码行缓冲但不允许无界分配。
            limits.max_alloc = Some(96 * 1024 * 1024);
            // 只有受限的解码器参与处理。
            reader.limits(limits);
            // 最终统一为本机剪贴板接受的 RGBA。
            Ok(Snapshot::Image {
                width: *width,
                height: *height,
                rgba: reader.decode()?.into_rgba8().into_raw(),
            })
        }
        // 文件不能走图片/文字分支。
        Format::Files(_) => anyhow::bail!("文件需要暂存接收"),
    }
}
// PNG 编码最多保留4MiB输出，失败时不继续增长缓冲。
struct LimitedBytes(Vec<u8>);
// 标准 Write 接口让图片库遵守同一上限。
impl std::io::Write for LimitedBytes {
    // 无空间时返回固定错误，不泄露图像数据。
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        // 加法前使用剩余容量，避免整数溢出。
        if bytes.len() > MAX_IMAGE as usize - self.0.len() {
            return Err(std::io::Error::other("剪贴板图片超过4MiB"));
        }
        // 预算内才扩容。
        self.0.extend_from_slice(bytes);
        // 当前块已经完整写入。
        Ok(bytes.len())
    }
    // 内存写入无需外部刷新。
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
