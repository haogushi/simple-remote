//! 发行版嵌入管理员权限清单；开发测试保留普通权限以便自动执行测试。
use std::{env, path::PathBuf};

// 将 Windows 权限与 DPI 设置链接到客户端可执行文件。
pub fn configure() -> Result<(), Box<dyn std::error::Error>> {
    // 当前项目明确使用 MSVC 链接器生成 Windows 制品。
    if env::var("CARGO_CFG_TARGET_ENV")? != "msvc" {
        // 未验证的链接器不得静默产出缺失管理员声明的制品。
        return Err("Windows 客户端当前要求 MSVC 工具链".into());
    }
    // 清单源位于独立的 Windows 平台目录。
    let source = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?)
        .join("src/platform/windows/application.manifest");
    // 清单变化时自动重新链接可执行文件。
    println!("cargo:rerun-if-changed={}", source.display());
    // 从 UTF-8 清单模板读取默认管理员要求。
    let mut manifest = std::fs::read_to_string(&source)?;
    // 测试程序由 Cargo 直接启动，开发构建使用当前调用者权限。
    if env::var("PROFILE")? != "release" {
        // 默认发行版仍使用模板内的 requireAdministrator。
        manifest = manifest.replace("requireAdministrator", "asInvoker");
    }
    // 生成文件只写入 Cargo 当前构建产物目录。
    let output = PathBuf::from(env::var("OUT_DIR")?).join("application.manifest");
    // 明确按 UTF-8 字节写入清单。
    std::fs::write(&output, manifest.as_bytes())?;
    // 只为客户端二进制嵌入清单，不影响服务端。
    println!("cargo:rustc-link-arg-bin=simple-remote-client=/MANIFEST:EMBED");
    // 禁用链接器默认 UAC 片段，采用模板中明确的权限级别。
    println!("cargo:rustc-link-arg-bin=simple-remote-client=/MANIFESTUAC:NO");
    // 将带 DPI 和 UAC 声明的完整清单加入客户端资源。
    println!(
        "cargo:rustc-link-arg-bin=simple-remote-client=/MANIFESTINPUT:{}",
        output.display()
    );
    // 图标源位于平台无关品牌资源目录。
    let icon = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("assets/app.ico");
    // 替换图标后自动重新链接 Windows 文件图标资源。
    println!("cargo:rerun-if-changed={}", icon.display());
    // 使用绝对路径生成 RC 资源，兼容包含空格的工作区目录。
    let resource = PathBuf::from(env::var("OUT_DIR")?).join("app-icon.rc");
    // RC 接受正斜杠，避免路径分隔符被解释成转义。
    let icon_path = icon.to_string_lossy().replace('\\', "/");
    // 图标资源编号与清单资源类型不同，不发生权限声明冲突。
    std::fs::write(&resource, format!("1 ICON \"{icon_path}\"\n"))?;
    // 只向客户端二进制链接资源；资源编译失败会终止构建。
    embed_resource::compile_for(&resource, ["simple-remote-client"], embed_resource::NONE)
        .manifest_required()?;
    // 链接参数已完整提供给 Cargo。
    Ok(())
}
