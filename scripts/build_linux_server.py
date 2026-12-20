"""交叉构建 Linux 节点，首次打包生成随机密钥及十个六位账号。"""
# 只在当前项目目录创建构建与打包产物。
from pathlib import Path
# 归档校验使用标准 SHA-256。
import hashlib
# JSON 引号兼容当前配置中的 TOML 基本字符串。
import json
# 单独设置 Zig 缓存位置，不更改机器全局环境。
import os
# 用于读取 ELF 中的版本符号。
import re
# 默认凭据使用系统密码学随机源，不使用可预测的伪随机数。
import secrets
# 保留原始二进制，不通过 shell 拼接路径。
import shutil
# 运行现有 Cargo 交叉构建工具。
import subprocess
# Linux 归档显式设置 Unix 文件权限。
import tarfile
# 配置读取使用标准 TOML 解析。
import tomllib
# 每次构建使用独立暂存目录，避免覆盖用户部署配置。
import uuid

# 项目根目录与脚本位置绑定。
root = Path(__file__).resolve().parents[1]
# Linux 部署目录名固定，重复构建沿用其中的配置。
name = "simple-remote-server-linux-x86_64"
# 实际配置只存放在已被 Git 忽略的发行目录。
deployment = root / "dist" / name
# 创建私有目录后再生成秘密，避免先写入再收紧权限。
(deployment / "config").mkdir(parents=True, exist_ok=True, mode=0o700)
# 当前包的配置是后续重建时唯一的凭据来源。
source_config = deployment / "config/config.toml"
# 首次构建生成独立密钥，不依赖其他平台的本地运行配置。
if not source_config.exists():
    # 排除容易混淆的字符，密码固定六位且随机生成。
    alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789"
    # 每个默认账号使用独立密码。
    passwords = set()
    # 默认监听所有网络接口的 TCP 和 UDP 18100。
    defaults = ["# 自动生成的私有节点配置，请妥善保管。", "[server]", '# 监听所有接口；公网访问仍需开放防火墙。', 'listen = "0.0.0.0"', '# TCP 和 UDP 使用同一端口。', "port = 18100", '# 客户端必须使用同一个接入密钥。', 'auth_key = "' + secrets.token_hex(32) + '"']
    # 用户名 user01 至 user10 都是六个 ASCII 字符。
    for index in range(1, 11):
        # 最多尝试一百次，异常时中止而不是无限循环。
        for attempt in range(100):
            # 使用密码学随机源逐位选择字符。
            password = "".join(secrets.choice(alphabet) for _ in range(6))
            # 每个密码包含大小写及数字，并避免账号间重复。
            if password not in passwords and any(c.isupper() for c in password) and any(c.islower() for c in password) and any(c.isdigit() for c in password):
                # 记录已使用密码，只在内存中比较。
                passwords.add(password)
                # 当前账号已获得满足要求的密码。
                break
        # 极端随机失败时不发布不符合要求的密码。
        else:
            # 错误中不包含已生成的秘密。
            raise RuntimeError("生成默认随机密码失败")
        # 所有字符串使用 TOML 兼容的 JSON 转义。
        defaults.extend(["", "# 主动控制账号；被控设备无需登录。", "[[users]]", '# 用户名固定六位。', f'username = "user{index:02d}"', '# 随机六位密码。', "password = " + json.dumps(password)])
    # 独占创建且从一开始只允许属主读写，不覆盖已有配置。
    with os.fdopen(os.open(source_config, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8", newline="\n") as handle:
        # 使用 UTF-8 和 LF 写入服务端实际配置。
        handle.write("\n".join(defaults) + "\n")
# 不输出配置原文或其中的账号密码。
config = tomllib.loads(source_config.read_text(encoding="utf-8-sig"))
# 只接受已经替换过的有效服务密钥。
key = config["server"]["auth_key"]
# 防止生成一个不能与现有客户端连接的示例密钥包。
if len(key.encode("utf-8")) < 32 or "CHANGE_ME" in key:
    # 交付前必须先使用有效配置。
    raise RuntimeError("本地服务端尚未配置有效 auth_key")
# 构建前验证十个默认账号满足此次交付的长度和唯一性约束。
users = config.get("users", [])
# 重建不会悄悄替换用户自行修改的认证数据。
if len(users) != 10 or len({user["username"] for user in users}) != 10 or any(not 1 <= len(user["username"]) <= 6 or len(user["password"]) != 6 for user in users):
    # 只报告约束，不输出实际凭据。
    raise RuntimeError("部署配置需要十个独立账号，用户名一至六位，密码六位")
# 当前部署脚本和说明固定使用18100，拒绝生成参数不一致的归档。
if config["server"]["listen"] != "0.0.0.0" or config["server"]["port"] != 18100:
    # 保留用户配置供其检查，避免覆盖。
    raise RuntimeError("部署配置需要监听 0.0.0.0:18100")
# 进程内环境继承现有工具链配置。
environment = dict(os.environ)
# Homebrew 的 Rust 未必带有 rustup 已安装的 Linux 标准库。
if shutil.which("rustup") and "RUSTC" not in environment:
    # 只为本次构建使用当前 rustup 工具链，不修改用户的全局默认值。
    environment["RUSTC"] = subprocess.run(["rustup", "which", "rustc"], check=True, capture_output=True, encoding="utf-8").stdout.strip()
# Zig 全局缓存限制在可写工作区内。
environment["ZIG_GLOBAL_CACHE_DIR"] = str(root / "target/zig-global-cache")
# Zig 本地缓存同样只写入构建目录。
environment["ZIG_LOCAL_CACHE_DIR"] = str(root / "target/zig-local-cache")
# 兼容 glibc 2.17 及以上的 Linux x86_64。
target = "x86_64-unknown-linux-gnu.2.17"
# 仅编译独立节点，不编译 Windows/macOS 客户端。
subprocess.run(["cargo", "zigbuild", "--release", "-p", "simple-remote-server", "--target", target, "--locked"], cwd=root, env=environment, check=True)
# Cargo 目标目录不包含额外的 glibc 版本后缀。
binary = root / "target/x86_64-unknown-linux-gnu/release/simple-remote-server"
# ELF 架构和 glibc 版本需要在交付前核验。
data = binary.read_bytes()
# ELF 头中的机器编号62表示AMD64。
if data[:5] != b"\x7fELF\x02" or int.from_bytes(data[18:20], "little") != 62:
    # 不把错误平台的程序混入部署包。
    raise RuntimeError("产物不是 Linux x86_64 ELF")
# 动态版本字符串给出产物实际使用的 glibc 版本。
versions = {(int(major), int(minor)) for major, minor in re.findall(rb"GLIBC_(\d+)\.(\d+)", data)}
# 版本验证与构建目标必须一致。
if versions and max(versions) > (2, 17):
    # 不在文档中宣称产物达不到的旧系统兼容性。
    raise RuntimeError(f"产物需要高于 glibc 2.17 的符号：{max(versions)}")
# 独立暂存目录不会覆盖既有配置。
stage = root / "target/linux-package" / str(uuid.uuid4()) / name
# 创建配置目录作为部署包的一部分。
(stage / "config").mkdir(parents=True, mode=0o700)
# 复制刚构建并验证过的 Linux 节点。
shutil.copy2(binary, stage / "simple-remote-server")
# 复制已验证配置并保留私有读取权限。
shutil.copy2(source_config, stage / "config/config.toml")
# 单独提供用户可查看的账号清单，不向构建日志输出密码。
access = ["Simple Remote 部署参数（请妥善保管）", "监听：0.0.0.0:18100（TCP/UDP）", "客户端地址：将 YOUR_SERVER_IP 替换为服务器公网 IP 或域名，端口 18100。", "auth_key = " + key, "", "用户名\t密码"]
# 清单严格复用配置中的凭据，避免生成两套不匹配的数据。
access.extend(user["username"] + "\t" + user["password"] for user in users)
# 私有文件在创建时便限制权限。
with os.fdopen(os.open(stage / "ACCESS.txt", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8", newline="\n") as handle:
    # 写入供部署人员查看的实际参数。
    handle.write("\n".join(access) + "\n")
# 客户端模板只需替换节点地址，不必手工重新抄写接入密钥。
client = ['# 将 YOUR_SERVER_IP 替换为服务器公网 IP 或域名。', "[server]", '# 端口与服务端保持一致。', 'address = "YOUR_SERVER_IP:18100"', '# 与本包服务端匹配的接入密钥。', 'auth_key = ' + json.dumps(key), '', '# 任一端关闭 P2P 时使用中继。', '[network]', '# 启用 P2P 需要开放 UDP 18100。', 'p2p = true', '']
# 包含接入密钥的模板也只允许属主读取。
with os.fdopen(os.open(stage / "client-config.toml", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w", encoding="utf-8", newline="\n") as handle:
    # 不写入用户账号或设备密码。
    handle.write("\n".join(client))
# 同时提供不含实际秘密的配置示例。
example = (root / "server/config/config.example.toml").read_text(encoding="utf-8").replace("port = 8100", "port = 18100")
# 示例端口同样使用公网节点的18100，避免重建配置时意外改回8100。
(stage / "config/config.example.toml").write_text(example, encoding="utf-8", newline="\n")
# 平台部署脚本与 systemd 单元均来自固定源文件。
for filename in ("start.sh", "install.sh", "simple-remote.service"):
    # 写出时规范为 LF，不携带 Windows CRLF。
    text = (root / "scripts/linux" / filename).read_text(encoding="utf-8")
    # 部署文件保持 UTF-8 编码。
    (stage / filename).write_text(text, encoding="utf-8", newline="\n")
# 部署文档与当前包放在一起。
shutil.copy2(root / "scripts/linux/README.md", stage / "README.md")
# Linux节点发行包也附带与源码一致的授权和免责说明。
for notice in ("LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "DISCLAIMER.md", "THIRD_PARTY_NOTICES.md"):
    # 文档随最终归档分发，不携带本机凭据或计划记录。
    shutil.copy2(root / notice, stage / notice)
# 发布目录只保存用户需要上传的产物。
dist = root / "dist"
# 首次构建时创建发布目录。
dist.mkdir(exist_ok=True)
# 解压目录同时作为本地可查看的交付文件，保留既有配置不变。
shutil.copytree(stage, deployment, dirs_exist_ok=True)
# 整个部署目录和暂存目录只允许当前用户访问。
deployment.chmod(0o700)
# 暂存副本同样含有认证秘密。
stage.chmod(0o700)
# tar.gz 包名清晰标注目标平台。
archive = dist / (name + ".tar.gz")
# 归档显式写入 Unix 权限，不继承 Windows 文件模式。
with tarfile.open(archive, "w:gz") as package:
    # 路径逐个加入，不打包其他工作区文件。
    for path in sorted(stage.rglob("*")):
        # 归档内部使用单一顶层目录。
        arcname = str(Path(name) / path.relative_to(stage)).replace("\\", "/")
        # 只读取已知暂存目录的当前文件信息。
        info = package.gettarinfo(str(path), arcname=arcname)
        # 文件不携带开发机用户身份。
        info.uid = info.gid = 0
        # 统一以 root 作为安装前归档属主。
        info.uname = info.gname = "root"
        # 配置包含认证秘密，只允许解压用户读取。
        info.mode = 0o700 if path.is_dir() and path.name == "config" else 0o755 if path.is_dir() or path.name == "simple-remote-server" or path.suffix == ".sh" else 0o600 if path.name in ("config.toml", "ACCESS.txt", "client-config.toml") else 0o644
        # 固定时间避免泄露本地文件时间并便于复核。
        info.mtime = 0
        # 目录条目不读取文件内容。
        if path.is_dir():
            # 仅加入目录本身，后续文件由循环逐个添加。
            package.addfile(info)
        else:
            # 文件按明确的归档模式写入。
            with path.open("rb") as handle:
                # 不使用自动递归打包未知数据。
                package.addfile(info, handle)
# 包含认证秘密的压缩包同样仅允许属主读取。
archive.chmod(0o600)
# 外部摘要便于上传后校验完整性。
digest = hashlib.sha256(archive.read_bytes()).hexdigest()
# 摘要文件不包含账号或密钥。
(dist / (archive.name + ".sha256")).write_text(f"{digest}  {archive.name}\n", encoding="utf-8", newline="\n")
# 只报告交付路径、端口和已核验架构。
print(f"Linux 部署包已生成：{archive}；x86_64，glibc 2.17+，TCP/UDP 18100")
