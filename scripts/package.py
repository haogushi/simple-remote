"""把本平台 release 程序与 TOML 示例打包，不覆盖现有用户配置。"""
# 支持仅重建客户端，默认行为仍兼容已有 CI 的完整打包流程。
import argparse
# 每次重建都同步生成归档摘要，避免保留上一版校验文件。
import hashlib
# 引入本机发布打包所需的明确依赖。
from pathlib import Path
# 引入本机发布打包所需的明确依赖。
import os
# 引入本机发布打包所需的明确依赖。
import platform
# 引入本机发布打包所需的明确依赖。
import shutil
# 引入本机发布打包所需的明确依赖。
import subprocess
# 引入本机发布打包所需的明确依赖。
import plistlib
# 正在使用的发行目录不可覆盖时，使用独立时间戳目录。
from datetime import datetime, timezone

# 执行当前本机发布打包步骤并保持调用顺序。
root = Path(__file__).resolve().parents[1]
# 执行当前本机发布打包步骤并保持调用顺序。
system = platform.system().lower()
# 执行当前本机发布打包步骤并保持调用顺序。
arch = platform.machine().lower()
# 执行当前本机发布打包步骤并保持调用顺序。
suffix = ".exe" if os.name == "nt" else ""
# 调用者可明确选择客户端或服务端，避免重建无关的发行包。
parser = argparse.ArgumentParser(description="打包当前平台的客户端或服务端")
# 未指定参数时保持原先同时打包两个程序的行为。
parser.add_argument("--package", choices=("client", "server", "all"), default="all")
# 参数错误由标准解析器明确报告。
args = parser.parse_args()
# 原来的 CI 与手动打包命令无需修改。
packages = ("client", "server") if args.package == "all" else (args.package,)
# 构建始终锁定依赖版本。
build = ["cargo", "build", "--release", "--locked"]
# 仅在完整打包时编译整个工作区。
build.extend(["--workspace"] if args.package == "all" else ["-p", "simple-remote-" + args.package])
# 在短临界区内访问共享状态。
subprocess.run(build, cwd=root, check=True)
# 按有界流程遍历或等待本机发布打包事件。
for package in packages:
    # 执行当前本机发布打包步骤并保持调用顺序。
    name = f"simple-remote-{package}-{system}-{arch}"
    # 执行当前本机发布打包步骤并保持调用顺序。
    destination = root / "dist" / name
    # 执行当前本机发布打包步骤并保持调用顺序。
    destination.mkdir(parents=True, exist_ok=True)
    # 执行当前本机发布打包步骤并保持调用顺序。
    executable = "simple-remote-" + package + suffix
    # 执行当前本机发布打包步骤并保持调用顺序。
    binary_dir = destination
    # 占用时切换目录也沿用既有配置，避免把用户地址和密钥替换成示例。
    previous_config = binary_dir / "config/config.toml"
    # 按当前状态选择本机发布打包处理路径。
    if system == "darwin" and package == "client":
        # 执行当前本机发布打包步骤并保持调用顺序。
        bundle = destination / "Simple Remote.app" / "Contents"
        # 执行当前本机发布打包步骤并保持调用顺序。
        binary_dir = bundle / "MacOS"
        # 执行当前本机发布打包步骤并保持调用顺序。
        binary_dir.mkdir(parents=True, exist_ok=True)
        # 执行当前本机发布打包步骤并保持调用顺序。
        info = dict(CFBundleName="Simple Remote", CFBundleDisplayName="Simple Remote", CFBundleIdentifier="dev.simple-remote.client", CFBundleVersion="1", CFBundleShortVersionString="0.1.0", CFBundleExecutable=executable, CFBundleIconFile="app.icns", CFBundlePackageType="APPL", NSHighResolutionCapable=True, NSAccessibilityUsageDescription="远程会话通过辅助功能控制键盘和鼠标。", NSScreenCaptureUsageDescription="远程会话需要采集本机显示器画面。")
        # 原生应用包在 Finder 与 Dock 中使用同一黑金品牌图标。
        resources = bundle / "Resources"
        # 资源目录与程序目录分开，遵循 macOS 应用包规范。
        resources.mkdir(parents=True, exist_ok=True)
        # 图标作为应用包资源参与后面的签名。
        shutil.copy2(root / "client/assets/app.icns", resources / "app.icns")
        # 声明或赋值本机发布打包所需的明确状态。
        with (bundle / "Info.plist").open("wb") as handle:
            # 执行当前本机发布打包步骤并保持调用顺序。
            plistlib.dump(info, handle)
    # 执行当前本机发布打包步骤并保持调用顺序。
    try:
        # 普通打包沿用原有输出路径。
        shutil.copy2(root / "target/release" / executable, binary_dir / executable)
    except PermissionError:
        # Windows 正在运行的程序会锁定 EXE，不结束用户已有进程。
        if os.name != "nt":
            # 其他系统权限错误应明确失败，不掩盖异常。
            raise
        # 创建独立新发行目录，让当前会话继续运行。
        destination = root / "dist" / (name + "-" + datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S"))
        # 新目录不复用或覆盖现有用户配置。
        destination.mkdir(parents=True, exist_ok=False)
        # Windows 便携包的程序与配置位于同一根目录。
        binary_dir = destination
        # 只把当前构建产物复制到新目录。
        shutil.copy2(root / "target/release" / executable, binary_dir / executable)
        # 明确报告实际交付目录。
        print(f"现有程序仍在运行，新包写入独立目录：{destination}")
    # 执行当前本机发布打包步骤并保持调用顺序。
    # Windows 包完整分发固定 CPU 渲染器和第三方许可。
    if system == "windows" and package == "client":
        # 程序按此固定目录校验摘要并加载运行库。
        renderer_dir = binary_dir / "renderer"
        # 只在当前发行包目录内创建组件目录。
        renderer_dir.mkdir(exist_ok=True)
        # 保留运行库来源和完整许可声明。
        for component in ("vulkan-1.dll", "LICENSE.txt", "chromium-credits.txt", "provenance.json"):
            # 不复制开发机其他未声明的 DLL。
            shutil.copy2(root / "client/assets/software-renderer" / component, renderer_dir / component)
    # 配置位置继续相对可执行文件。
    config_dir = binary_dir / "config"
    # 执行当前本机发布打包步骤并保持调用顺序。
    config_dir.mkdir(exist_ok=True)
    # 执行当前本机发布打包步骤并保持调用顺序。
    shutil.copy2(root / package / "config/config.example.toml", config_dir / "config.example.toml")
    # macOS 发行包的初始配置默认禁用 P2P，统一使用 TCP 中继。
    if system == "darwin" and package == "client":
        # 只调整 macOS 包内示例，不改变其他平台或用户已有配置。
        example_path = config_dir / "config.example.toml"
        # 默认配置直接从示例初始化，因此两处网络策略保持一致。
        example = example_path.read_text(encoding="utf-8").replace("p2p = true", "p2p = false")
        # 配置仍使用 UTF-8 和 LF，便于后续手动编辑。
        example_path.write_text(example, encoding="utf-8", newline="\n")
    # 按当前状态选择本机发布打包处理路径。
    if not (config_dir / "config.toml").exists():
        # 只读取已存在的配置；不打印其中的认证秘密。
        source_config = previous_config if previous_config.exists() else config_dir / "config.example.toml"
        # 运行中的旧目录保持原样，新包使用相同配置。
        shutil.copy2(source_config, config_dir / "config.toml")
    # 执行当前本机发布打包步骤并保持调用顺序。
    shutil.copy2(root / "README.md", destination / "README.md")
    # 二进制发行包保留开源许可证、中文免责和第三方声明。
    for notice in ("LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "DISCLAIMER.md", "THIRD_PARTY_NOTICES.md"):
        # 不依赖发布者手动补齐法律文档。
        shutil.copy2(root / notice, destination / notice)
    # 按当前状态选择本机发布打包处理路径。
    if system == "darwin" and package == "client":
        # 执行当前本机发布打包步骤并保持调用顺序。
        subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(destination / "Simple Remote.app")], check=True)
    # 执行当前本机发布打包步骤并保持调用顺序。
    archive = shutil.make_archive(str(destination), "zip", destination)
    # 实际节点配置可能包含接入密钥，归档默认仅允许当前用户读取。
    Path(archive).chmod(0o600)
    # 摘要只包含归档名，不含任何账号或接入密钥。
    Path(archive + ".sha256").write_text(hashlib.sha256(Path(archive).read_bytes()).hexdigest() + "  " + Path(archive).name + "\n", encoding="utf-8", newline="\n")
    # 输出 UTF-8 验证或打包结果。
    print(f"已打包：{archive}")
