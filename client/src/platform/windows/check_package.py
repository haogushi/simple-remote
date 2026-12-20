"""静态检查最终 Windows ZIP、权限清单和渲染组件，不冒充真机桌面验收。"""
# 只从显式本地参数定位交付物和匹配的服务端配置。
import argparse
# 压缩包及第三方组件使用 SHA-256 校验。
import hashlib
# 来源说明中的摘要通过标准 JSON 读取。
import json
# ICO 容器头按小端读取，核对实际嵌入的是当前品牌资源。
import struct
# 检查路径相对调用者提供的位置。
from pathlib import Path
# TOML 解析只在内存中比较认证秘密。
import tomllib
# Windows 权限清单按 XML 解析，避免只匹配无效字符串。
import xml.etree.ElementTree as ET
# 直接读取最终压缩包，防止只检查展开目录。
import zipfile
# PE 解析工具由项目内构建工具环境提供。
import pefile

# 参数缺失时清楚提示所需文件。
parser = argparse.ArgumentParser(description="校验 Windows x64 客户端发行包")
# 最终压缩包必须显式指定，避免检查旧制品。
parser.add_argument("archive", type=Path)
# 服务器地址与密钥均要与此次交付一致。
parser.add_argument("--address", required=True)
# 只读取服务端配置，不登录或修改远程节点。
parser.add_argument("--server-config", required=True, type=Path)
# 解析工具参数。
args = parser.parse_args()
# 源图标用于比对资源内容，防止旧 EXE 的图标资源仅存在却未更新。
icon_data = (Path(__file__).resolve().parents[3] / "assets/app.ico").read_bytes()
# ICO 目录由固定六字节头和每项十六字节组成。
reserved, icon_type, icon_count = struct.unpack_from("<HHH", icon_data)
# 应用图标必须是非空 ICON 容器，不能误传光标或其他图片。
assert reserved == 0 and icon_type == 1 and icon_count > 0, "源 ICO 格式无效"
# 提取全部尺寸的原始图像，不对图像内容重新编码。
expected_icons = set()
# 目录中的尺寸和偏移均来自当前项目的 ICO 资源。
for index in range(icon_count):
    # 单张图像长度及偏移位于目录项最后八字节。
    size, offset = struct.unpack_from("<II", icon_data, 6 + index * 16 + 8)
    # 不允许损坏的目录悄悄产生空图像或截断数据。
    assert size > 0 and offset + size <= len(icon_data), "源 ICO 图像越界"
    # 集合同时覆盖所有图标尺寸，不依赖 PE 的资源编号顺序。
    expected_icons.add(icon_data[offset:offset + size])
# 校验和文件与归档放在同一目录。
checksum = args.archive.with_name(args.archive.name + ".sha256")
# 归档完整性必须在解析前确认。
assert hashlib.sha256(args.archive.read_bytes()).hexdigest() == checksum.read_text(encoding="utf-8").split()[0], "归档 SHA-256 不匹配"
# 读取已交付服务端的真实密钥，不打印配置值。
server = tomllib.loads(args.server_config.read_text(encoding="utf-8-sig"))
# 标准 ZIP 兼容 Windows 文件资源管理器。
with zipfile.ZipFile(args.archive) as package:
    # 校验全部文件的 CRC。
    assert package.testzip() is None, "ZIP CRC 校验失败"
    # 只读取发行包内真正的运行配置。
    config = tomllib.loads(package.read("config/config.toml").decode("utf-8"))
    # 默认启用 P2P，地址和密钥必须与本次节点一致。
    assert config == {"server": {"address": args.address, "auth_key": server["server"]["auth_key"]}, "network": {"p2p": True}, "windows_login": {"enabled": False, "username": "", "domain": ".", "password": ""}}, "Windows 配置不符合交付参数，或意外包含真实 Windows 凭据"
    # Windows 示例同样保留默认 P2P 策略。
    example = tomllib.loads(package.read("config/config.example.toml").decode("utf-8"))
    # 重新初始化时不意外变成 macOS 的中继默认值。
    assert example["network"]["p2p"] is True, "Windows 示例未启用 P2P"
    # 示例和实际发行模板必须同样为空且禁用，避免发布本机 Windows 密码。
    assert example["windows_login"] == config["windows_login"], "Windows 登录示例不安全或缺失"
    # 客户端不携带服务端账号清单、设备身份或日志。
    assert not any(name.startswith("data/") or name.endswith(".log") or name == "ACCESS.txt" for name in package.namelist()), "归档混入本地数据或账号清单"
    # 从最终归档中的 EXE 读取 PE 结构。
    executable = pefile.PE(data=package.read("simple-remote-client.exe"))
    # AMD64 架构和 PE32+ 格式都必须符合 x64 发行目标。
    assert executable.FILE_HEADER.Machine == 0x8664 and executable.OPTIONAL_HEADER.Magic == 0x20B, "程序不是 Windows x64"
    # 客户端应使用图形子系统，不弹出控制台窗口。
    assert executable.OPTIONAL_HEADER.Subsystem == 2, "客户端没有使用 Windows GUI 子系统"
    # 资源表同时需要图标、图标组和权限清单。
    resources = {entry.id: entry for entry in executable.DIRECTORY_ENTRY_RESOURCE.entries}
    # Windows 资源类型3、14和24分别对应图标、图标组和清单。
    assert {3, 14, 24}.issubset(resources), "缺少品牌图标或管理员权限清单"
    # 按资源表读取 EXE 内所有尺寸的实际图像。
    embedded_icons = set()
    # 图标图像和图标组分开保存，不能只校验组名称。
    for item in resources[3].directory.entries:
        # 多语言资源也必须对应当前品牌素材。
        for language in item.directory.entries:
            # PE 记录的偏移与大小决定实际图像数据。
            entry = language.data.struct
            # 保持字节级比较，确保替换后的双箭头图标已经链接进 EXE。
            embedded_icons.add(executable.get_data(entry.OffsetToData, entry.Size))
    # 旧图标或缺少某个尺寸都不能作为成功发行包交付。
    assert embedded_icons == expected_icons, "EXE 图标与当前品牌素材不一致"
    # 清单是二级编号、三级语言条目。
    manifests = []
    # 遍历清单资源，不把其他资源误认作权限声明。
    for item in resources[24].directory.entries:
        # 各语言版本都必须要求发行版管理员权限。
        for language in item.directory.entries:
            # 按 PE 指明的偏移读取原始 XML。
            entry = language.data.struct
            # UTF-8 失败必须报告，不能用替换字符掩盖错误。
            manifest = executable.get_data(entry.OffsetToData, entry.Size).decode("utf-8-sig")
            # 解析真实层级而不是只搜索文本。
            xml = ET.fromstring(manifest)
            # requestedExecutionLevel 位于 asm.v3 命名空间。
            level = xml.find(".//{urn:schemas-microsoft-com:asm.v3}requestedExecutionLevel")
            # release 默认要求管理员权限，不接受 asInvoker 误混入。
            assert level is not None and level.attrib.get("level") == "requireAdministrator", "发行版没有请求管理员权限"
            # 记录已解析资源，防止空资源跳过校验。
            manifests.append(manifest)
    # 不能将空清单表作为验收成功。
    assert manifests, "EXE 权限清单为空"
    # 静态 CRT 不能依赖另行安装的 VC 运行库。
    imports = [entry.dll.decode("ascii").lower() for entry in executable.DIRECTORY_ENTRY_IMPORT]
    # 系统 DLL 允许保留，单独安装的 VC 组件必须排除。
    assert not any(name.startswith(("vcruntime", "msvcp")) for name in imports), "客户端仍依赖额外 VC 运行库"
    # 渲染器来源与摘要说明必须一起存在。
    provenance = json.loads(package.read("renderer/provenance.json").decode("utf-8"))
    # 在原始来源列表中定位固定的 SwiftShader DLL。
    component = next(entry for entry in provenance["entries"] if entry["entry"].endswith("vk_swiftshader.dll"))
    # 检查归档内实际 DLL 字节。
    renderer_data = package.read("renderer/vulkan-1.dll")
    # 大小和摘要共同验证，不能用其他同名 DLL 替代。
    assert len(renderer_data) == component["bytes"] and hashlib.sha256(renderer_data).hexdigest() == component["sha256"], "SwiftShader DLL 校验失败"
    # DLL 的位数必须与主程序匹配。
    renderer = pefile.PE(data=renderer_data)
    # AMD64 DLL 才能由本次程序加载。
    assert renderer.FILE_HEADER.Machine == 0x8664, "SwiftShader DLL 架构错误"
    # 验证程序实际需要的 Vulkan 入口。
    assert any(symbol.name == b"vkGetInstanceProcAddr" for symbol in renderer.DIRECTORY_ENTRY_EXPORT.symbols), "SwiftShader 缺少 Vulkan 入口"
    # 全部第三方许可证必须原样保留。
    for filename, digest in provenance["licenses"].items():
        # 校验归档内原始许可文件，不只检查文件名。
        assert hashlib.sha256(package.read("renderer/" + filename)).hexdigest() == digest, "SwiftShader 许可校验失败"
    # 项目许可、免责声明及用户说明也必须一并分发。
    assert all(name in package.namelist() for name in ("README.md", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "DISCLAIMER.md", "THIRD_PARTY_NOTICES.md", "DEPLOYMENT.txt")), "缺少发行说明或许可"
    # 后台服务交付必须包含操作入口和明确的真机验收边界。
    assert {"WINDOWS-ACCEPTANCE.md", "启用后台被控.cmd", "停用后台被控.cmd"}.issubset(package.namelist()), "缺少后台服务操作说明或管理脚本"
    # 脚本必须仅调用此目录内的原生客户端，不能混入密码或外部工具。
    for command, filename in (("--install-service", "启用后台被控.cmd"), ("--uninstall-service", "停用后台被控.cmd")):
        # UTF-8 必须能严格解码，路径需要支持空格目录。
        script = package.read(filename).decode("utf-8")
        assert '"%~dp0simple-remote-client.exe" ' + command in script and "chcp 65001" in script, "后台服务脚本不符合要求"
    # 新增服务封装的许可证原文必须全部保留。
    license_root = Path(__file__).resolve().parents[3] / "assets/windows-licenses"
    for license_file in license_root.iterdir():
        assert package.read("licenses/" + license_file.name) == license_file.read_bytes(), "后台服务依赖许可不匹配"
    # 检查实际导入的服务、跨会话启动和桌面接口；优化器可能消除短命令行字符串。
    functions = {symbol.name for entry in executable.DIRECTORY_ENTRY_IMPORT for symbol in entry.imports}
    assert {b"StartServiceCtrlDispatcherW", b"RegisterServiceCtrlHandlerExW", b"CreateProcessAsUserW", b"WTSQueryUserToken", b"OpenInputDesktop", b"SetThreadDesktop", b"GetNamedPipeClientProcessId", b"GetNamedPipeServerProcessId"}.issubset(functions), "归档未包含后台服务和会话接管接口"
    # 原会话接管后必须具有真实重新锁屏接口，避免交付旧版空控制台逻辑。
    assert b"LockWorkStation" in functions, "归档缺少 RDP 接管后的锁屏保护"
# 输出只包含公开技术结论，不含认证秘密。
print("通过：Windows x64 GUI、管理员权限清单、品牌图标、静态 CRT、配置与密钥、P2P 默认启用、后台服务入口与脚本、SwiftShader 及全部许可、ZIP CRC 和 SHA-256")
# 交叉编译环境不能代替正常交互环境的真实桌面测试。
print("此结果为制品静态校验，Windows 真机窗口、屏幕采集和凭据库仍需手动验证。")
