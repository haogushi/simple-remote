"""在 macOS/Linux 交叉构建 Windows x64 客户端并携带完整运行组件。"""
# 参数只指定公开节点地址及本地服务端配置路径。
import argparse
# 交付文件使用标准 SHA-256 校验。
import hashlib
# TOML 字符串通过兼容的 JSON 转义写入。
import json
# 环境变量只影响当前构建进程。
import os
# 路径始终相对项目，不依赖调用目录。
from pathlib import Path
# 只复制明确列出的发行组件。
import shutil
# 工具参数使用数组传递，不进行 shell 拼接。
import subprocess
# 读取密钥时不输出配置原文。
import tomllib
# 暂存目录与其他发行包隔离。
import uuid
# 压缩包只写入已检查的部署文件。
import zipfile

# 脚本位于 client/src/platform/windows/，平台逻辑保留在对应目录。
root = Path(__file__).resolve().parents[4]
# 公网地址由调用者明确指定，避免硬编码用户节点。
parser = argparse.ArgumentParser(description="交叉构建 Windows x64 客户端，默认启用 P2P")
# 不接受遗漏地址而意外生成指向示例节点的客户端。
parser.add_argument("--address", required=True)
# 只从已有服务端配置读取接入密钥，不复制账号密码。
parser.add_argument("--server-config", required=True, type=Path)
# 解析失败时由标准参数处理器报告可读错误。
args = parser.parse_args()
# 密钥只在内存与私有发行配置内流转。
server = tomllib.loads(args.server_config.read_text(encoding="utf-8-sig"))
# 配置与客户端实际校验使用相同密钥长度边界。
key = server["server"]["auth_key"]
# 示例密钥不能用于实际发行包。
if not 32 <= len(key.encode("utf-8")) <= 1024 or "CHANGE_ME" in key:
    # 错误信息不暴露配置值。
    raise RuntimeError("服务端接入密钥无效")
# Windows 发行目录与先前的 macOS、Linux 包相互独立。
destination = root / "dist/simple-remote-client-windows-amd64"
# 只打包禁用的空 Windows 登录模板，绝不能把用户本地 Windows 密码带进发行包。
previous = {"server": {"address": args.address, "auth_key": key}, "network": {"p2p": True}}
# Windows 登录由用户在被控机器本地显式启用。
login_defaults = {"enabled": False, "username": "", "domain": ".", "password": ""}
# 节点地址和密钥继续按原交付参数生成。
expected = {**previous, "windows_login": login_defaults}
# 已有用户配置不能因重新构建而被静默覆盖。
existing = destination / "config/config.toml"
# 参数不同则中止，交由部署者选择另一个发行目录。
if existing.exists() and tomllib.loads(existing.read_text(encoding="utf-8-sig")) not in (previous, expected):
    # 不在错误中回显旧密钥。
    raise RuntimeError("Windows 发行目录已有不同配置，未覆盖")
# 当前进程继承调用者环境，但不改变机器全局工具设置。
environment = dict(os.environ)
# 优先使用项目内安装的交叉编译工具。
tool_paths = [str(root / "target/windows-tools/bin")]
# Homebrew 的版本化 LLVM 不一定位于全局 PATH。
for directory in ("/opt/homebrew/opt/llvm@22/bin", "/opt/homebrew/opt/llvm@21/bin", "/opt/homebrew/opt/lld@21/bin"):
    # 仅增加实际存在的工具目录。
    if Path(directory).is_dir():
        # 不复制工具或修改全局链接。
        tool_paths.append(directory)
# 在当前子进程内将已找到的工具排到系统 PATH 前。
environment["PATH"] = os.pathsep.join(tool_paths + [environment.get("PATH", "")])
# rustup 的目标标准库必须与其编译器配套。
if shutil.which("rustup") and "RUSTC" not in environment:
    # 读取当前工具链，不更改用户的默认版本。
    environment["RUSTC"] = subprocess.run(["rustup", "which", "rustc"], check=True, capture_output=True, encoding="utf-8").stdout.strip()
# Microsoft SDK 和 CRT 缓存只放在当前工作区。
environment["XWIN_CACHE_DIR"] = str(root / "target/xwin")
# 此包只需 x64 SDK，避免下载无关架构。
environment["XWIN_ARCH"] = "x86_64"
# 静态链接客户端 CRT，避免要求用户额外安装 VC 运行库。
environment["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS"] = "-C target-feature=+crt-static"
# 使用项目规定的 MSVC 目标，保留管理员权限和品牌资源构建逻辑。
subprocess.run(["cargo", "xwin", "build", "--release", "--target", "x86_64-pc-windows-msvc", "-p", "simple-remote-client", "--locked"], cwd=root, env=environment, check=True)
# Cargo 输出只作为输入，后续归档使用独立暂存副本。
binary = root / "target/x86_64-pc-windows-msvc/release/simple-remote-client.exe"
# 首先检查 DOS 与 PE 头，避免误把本机程序混入 Windows 包。
data = binary.read_bytes()
# PE 头偏移位于固定 DOS 头字段中。
offset = int.from_bytes(data[60:64], "little")
# AMD64 机器编号及 PE32+ 魔数同时限定为 Windows x64。
if data[:2] != b"MZ" or data[offset:offset + 6] != b"PE\0\0\x64\x86" or data[offset + 24:offset + 26] != b"\x0b\x02":
    # 失败时不创建最终归档。
    raise RuntimeError("构建产物不是 Windows x64 PE 程序")
# 每次创建新的私有暂存目录，不覆盖其他包。
stage = root / "target/windows-package" / uuid.uuid4().hex
# 在写入密钥之前限制整个暂存目录的访问权限。
stage.mkdir(parents=True, mode=0o700)
# 配置相对 EXE 存放，符合客户端配置加载规则。
(stage / "config").mkdir(mode=0o700)
# 复制实际 Windows release 产物。
shutil.copy2(binary, stage / binary.name)
# 实际配置与示例明确默认启用 P2P，失败使用既有中继回退。
content = '\n'.join(['# 公网节点接入配置。', '[server]', '# 与服务端使用同一端口。', 'address = ' + json.dumps(args.address), '# 与服务端一致的接入密钥。', 'auth_key = ' + json.dumps(key), '', '# Windows 默认启用 P2P，失败自动回退中继。', '[network]', '# 直连需要节点开放 UDP 端口。', 'p2p = true', ''])
# 密码只在被控端配置，必须使用 Windows 账户密码而非 PIN 或远控六位密码。
login_template = '\n'.join(['', '# 被控端本地 Windows 登录设置，默认关闭；不发送给控制端。', '[windows_login]', '# 配好 Windows 账户和密码后改为 true。', 'enabled = false', 'username = ""', '# 本机账户用点号，域账户填写域名；UPN 账户使用空域。', 'domain = "."', '# 建议 TOML 单引号字面量保留密码内的反斜线；不要把真实密码发给他人。', "password = ''", ''])
# 节点和自动登录设置仍使用同一个程序旁 TOML。
content += login_template
# 配置文件从创建时便仅对属主可读写。
with os.fdopen(os.open(stage / "config/config.toml", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8", newline="\n") as handle:
    # 不向打包日志输出接入密钥。
    handle.write(content)
# 包内示例不包含实际认证秘密。
shutil.copy2(root / "client/config/config.example.toml", stage / "config/config.example.toml")
# Windows 专有示例只加入 Windows 包，不让其他平台解析该分组。
with (stage / "config/config.example.toml").open("a", encoding="utf-8", newline="\n") as handle:
    handle.write(login_template)
# SwiftShader 组件必须连同全部许可和来源声明分发。
(stage / "renderer").mkdir()
# 仅复制当前客户端明确依赖的运行组件。
for component in ("vulkan-1.dll", "LICENSE.txt", "chromium-credits.txt", "provenance.json"):
    # 组件来源受项目中的摘要校验约束。
    shutil.copy2(root / "client/assets/software-renderer" / component, stage / "renderer" / component)
# 交付前检查随包 DLL 与已验证的 SwiftShader 来源一致。
provenance = json.loads((stage / "renderer/provenance.json").read_text(encoding="utf-8"))
# DLL 在包内重命名，但摘要必须与原始组件一致。
renderer = next(entry for entry in provenance["entries"] if entry["entry"].endswith("vk_swiftshader.dll"))
# 损坏或缺失的渲染器不能作为成功部署包交付。
if hashlib.sha256((stage / "renderer/vulkan-1.dll").read_bytes()).hexdigest() != renderer["sha256"]:
    # 不修改源码中的校验值来掩盖组件错误。
    raise RuntimeError("SwiftShader 运行库摘要不匹配")
# 每份软件渲染许可均必须完整保留。
for filename, digest in provenance["licenses"].items():
    # 许可摘要使用相同的标准算法。
    if hashlib.sha256((stage / "renderer" / filename).read_bytes()).hexdigest() != digest:
        # 失败时只报告文件名，不涉及认证数据。
        raise RuntimeError("SwiftShader 许可文件摘要不匹配：" + filename)
# 与其他发行包一致附带项目许可和使用说明。
for notice in ("README.md", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "DISCLAIMER.md", "THIRD_PARTY_NOTICES.md"):
    # 不复制设备数据、本机日志或账号清单。
    shutil.copy2(root / notice, stage / notice)
# Windows 交互验收说明随包交付，不把交叉编译当成真机验收。
shutil.copy2(root / "client/src/platform/windows/WINDOWS-ACCEPTANCE.md", stage / "WINDOWS-ACCEPTANCE.md")
# 新增原生安全封装的原始许可证必须保留。
shutil.copytree(root / "client/assets/windows-licenses", stage / "licenses")
# 管理脚本只调用原生 EXE，不传递密码或修改全局登录策略。
for command, filename in (("--install-service", "启用后台被控.cmd"), ("--uninstall-service", "停用后台被控.cmd")):
    # UTF-8 与固定代码页让中文错误日志在 CMD 中正确显示。
    script = '@echo off\r\nchcp 65001 >nul\r\n"%~dp0simple-remote-client.exe" ' + command + '\r\nif errorlevel 1 type "%~dp0startup-error.log"\r\npause\r\n'
    # 参数固定且路径加引号，支持空格目录。
    (stage / filename).write_bytes(script.encode("utf-8"))
# 用户只需完整解压后启动 EXE，无需单独安装图形驱动。
(stage / "DEPLOYMENT.txt").write_text("Windows x64 客户端\n节点：" + args.address + "\n默认启用 P2P，失败自动回退 TCP 中继。\n请完整解压整个 ZIP 后打开 simple-remote-client.exe，并按系统提示允许管理员权限。\n首次运行自动启用后台被控服务，沿用设备码和固定密码；退出界面后服务仍保持在线。\n停用或重新启用请使用随包 CMD，详细边界和真机验收见 WINDOWS-ACCEPTANCE.md。\n登录账号使用服务端部署包 ACCESS.txt 中的账号，不在客户端明文保存密码。\n节点无需为本次后台服务功能重新部署。\n此包由 macOS 交叉编译，Windows Server 2016/2019/2022/2025 与 Windows 10/11 均尚待真实桌面验证。\n", encoding="utf-8", newline="\n")
# 此修正版的更新顺序必须明确，重复启动旧 GUI 只会唤起原实例而不会更新服务。
with (stage / "DEPLOYMENT.txt").open("a", encoding="utf-8", newline="\n") as handle:
    # 自动登录配置说明只描述字段，不写入用户的 Windows 登录秘密。
    handle.write("Windows 自动登录：只在被控端 config/config.toml 的 windows_login 分组填写 Windows 用户名和账户密码并启用；然后管理员运行启用后台被控.cmd 同步后台配置。密码仅在本地验证后的系统登录控件使用，失败提交不随自动重连重复尝试。只有 Windows 登录分组本身修改才允许再试，修改 P2P 或节点配置不重复试错。\n登录漏填不影响被控登记；独立诊断在后台安装目录 windows-login-state.log，仅有固定阶段和数字会话号。\n当前未实现 SendSAS；强制 Ctrl+Alt+Del、PIN/第三方 MFA 或无法识别的登录界面仍需人工处理，详见 WINDOWS-ACCEPTANCE.md。\nmacOS 控制端和节点无需因这个被控端配置更新。\n")
    # 不要求删除 data 或系统凭据，防止设备码与固定密码改变。
    handle.write("RDP 纯蓝画面修正：保留原用户会话，认证后恢复到空控制台并重新确认锁屏，不再改选无用户的 console。\n更新时先从 Windows 托盘退出旧客户端，再覆盖原目录，保留 data 和 config；在 RDP 内右键以管理员身份运行“启用后台被控.cmd”，成功后再关闭 RDP，用主控重新连接。\n若仍异常，可查看后台安装目录的 desktop-state.log；其中仅有阶段和数字会话号，无密码或画面。\n")
    # 日志路径必须对应实际受保护副本，不能误导用户到 ProgramData。
    handle.write("后台故障修正：服务等客户端读完响应并确认后再断开管理管道，避免提前断开造成错误233。会话故障按认证、桌面准备、采集、输入和网络阶段显示；最近失败摘要在 %ProgramFiles%\\SimpleRemote\\host-session-state.log，自动重连取消不会清除。必要时一起提供同目录 desktop-state.log、windows-login-state.log 和 service-error.log；不要发送配置文件或密码。\n")
    # 正常画面不能替代输入验收，数量日志帮助定位未发送、未收到或系统拒绝。
    handle.write("输入修正：Windows 原生鼠标或键盘执行失败会立即释放按键并报告，不再静默丢弃。画面正常但无操作反应时，查看 %ProgramFiles%\\SimpleRemote\\host-input-state.log 的收到、系统调用成功和失败数量，同时提供Mac应用包 Contents/MacOS/controller-input-state.log；日志不含输入正文。\n")
    # 本次改动只需要替换Windows服务副本，继续兼容既有主控和节点。
    handle.write("输入桌面权限修正：已为输入线程补充并保留 DESKTOP_JOURNALPLAYBACK；仅更新Windows被控端，Mac和节点无需再更新。保持RDP连接，从托盘退出旧界面，覆盖程序并保留data/config，管理员运行启用后台被控.cmd更新系统服务后再测试。原生效果须现场复测。\n")
# 保留可直接查看的发行目录，已有匹配配置不发生内容变化。
shutil.copytree(stage, destination, dirs_exist_ok=True)
# 发行目录包含接入密钥，默认不向其他本机用户开放。
destination.chmod(0o700)
# 最终 ZIP 文件路径与架构保持一致。
archive = destination.with_suffix(".zip")
# 在压缩前以私有权限创建归档文件，避免密钥短暂暴露。
with os.fdopen(os.open(archive, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "wb") as output:
    # ZIP 使用标准 Deflate，Windows 解压器可直接识别。
    with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as package:
        # 只加入已明确准备的组件，不带入旧目录的额外文件。
        for path in sorted(stage.rglob("*")):
            # ZIP 隐式创建目录，文件权限由来源副本提供。
            if path.is_file():
                # 包内路径相对根目录，EXE 与 config、renderer 同级。
                package.write(path, path.relative_to(stage).as_posix())
# 摘要文件可用于下载后复核归档完整性。
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
# 摘要中只包含归档名，不包含配置值。
archive.with_name(archive.name + ".sha256").write_text(f"{digest}  {archive.name}\n", encoding="utf-8", newline="\n")
# 构建日志仅报告公开地址、网络策略及交付位置。
print(f"Windows x64 客户端已打包：{archive}；节点 {args.address}；P2P 默认启用")
