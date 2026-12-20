"""从实际 Linux 部署归档启动隔离 Ubuntu 节点并执行真实协议验收。"""
# 所有临时测试文件都保留在工作区构建目录。
from pathlib import Path
# 验证上传归档的外部摘要。
import hashlib
# 子进程环境只用于传递测试凭据。
import os
# 每次测试使用全新的随机认证秘密。
import secrets
# 只在本机回环地址选择测试端口。
import socket
# Docker 参数通过数组传递，不经过 shell 拼接。
import subprocess
# 解压时启用标准安全过滤器。
import tarfile
# 等待容器就绪使用有界重试。
import time
# 仅解析实际配置，不输出账号密码。
import tomllib
# 新容器名称避免影响其他运行中的服务。
import uuid

# 固定当前项目根目录。
root = Path(__file__).resolve().parents[1]
# 使用刚生成的最终归档，不直接测试开发二进制。
archive = root / "dist/simple-remote-server-linux-x86_64.tar.gz"
# 外部校验和必须与实际归档一致。
expected = archive.with_name(archive.name + ".sha256").read_text(encoding="utf-8").split()[0]
# 发现传输或打包损坏时立即停止。
assert hashlib.sha256(archive.read_bytes()).hexdigest() == expected
# 创建唯一测试目录，不覆盖现有部署或用户配置。
workspace = root / "target/linux-check" / str(uuid.uuid4())
# 临时目录仅属于本次验收。
workspace.mkdir(parents=True)
# 核验归档权限、编码和配置端口。
with tarfile.open(archive, "r:gz") as package:
    # 配置必须以仅属主可读方式打包。
    config_info = package.getmember("simple-remote-server-linux-x86_64/config/config.toml")
    # 包内秘密不通过宽权限暴露。
    assert config_info.mode == 0o600
    # 参数清单和客户端模板同样包含认证秘密。
    assert package.getmember("simple-remote-server-linux-x86_64/ACCESS.txt").mode == 0o600
    # 客户端模板的接入密钥不可向其他本地用户公开。
    assert package.getmember("simple-remote-server-linux-x86_64/client-config.toml").mode == 0o600
    # 二进制必须具备 Unix 执行权限。
    assert package.getmember("simple-remote-server-linux-x86_64/simple-remote-server").mode == 0o755
    # 安装脚本可直接执行。
    assert package.getmember("simple-remote-server-linux-x86_64/install.sh").mode == 0o755
    # 标准 data 过滤器拒绝归档路径穿越等不安全条目。
    package.extractall(workspace, filter="data")
# 定位解压后的准确部署目录。
base = workspace / "simple-remote-server-linux-x86_64"
# 部署配置仍须使用用户指定的公网监听端口。
config = tomllib.loads((base / "config/config.toml").read_text(encoding="utf-8"))
# 验证监听地址不被错误限制到回环接口。
assert config["server"]["listen"] == "0.0.0.0" and config["server"]["port"] == 18100
# 十个默认账号需要满足六字符上限且彼此独立。
assert len(config["users"]) == 10 and len({user["username"] for user in config["users"]}) == 10
# 密码统一六位；用户名至少一位且不超过六位。
assert all(1 <= len(user["username"]) <= 6 and len(user["password"]) == 6 for user in config["users"])
# 实际协议验收使用包内密钥和全部真实账号，但不在输出中显示。
key = config["server"]["auth_key"]
# 客户端模板必须与服务端使用同一个密钥。
client = tomllib.loads((base / "client-config.toml").read_text(encoding="utf-8"))
# 模板仍需要部署人员填写自己服务器的公网地址。
assert client["server"] == {"address": "YOUR_SERVER_IP:18100", "auth_key": key}
# 测试名称只对应本脚本创建的单一容器。
container = "simple-remote-linux-check-" + uuid.uuid4().hex[:12]
# 自动选择当前回环接口可用的端口。
with socket.socket() as port_socket:
    # 测试端口不对其他主机开放。
    port_socket.bind(("127.0.0.1", 0))
    # 读取系统分配的临时端口。
    port = port_socket.getsockname()[1]
# 使用已经存在的 Ubuntu 镜像，不拉取或安装其他系统。
image = "ubuntu:22.04"
# 在只属于本测试的容器内验证原生 Linux 产物。
try:
    # 同时映射 TCP/UDP，允许协议验收覆盖正常直连协调。
    command = ["docker", "run", "--platform", "linux/amd64", "--detach", "--name", container, "--publish", f"127.0.0.1:{port}:18100/tcp", "--publish", f"127.0.0.1:{port}:18100/udp", "--mount", f"type=bind,source={base},target=/app", "--workdir", "/app", "--entrypoint", "/app/simple-remote-server", image]
    # 只保留容器标识，不显示测试秘密。
    launched = subprocess.run(command, capture_output=True, encoding="utf-8")
    # 启动失败时保留实际Docker原因，命令中没有认证秘密。
    if launched.returncode:
        raise RuntimeError("隔离Linux节点启动失败：" + launched.stderr.strip())
    # 容器后台启动后等待节点确实可以接入。
    for attempt in range(60):
        # 每次连接尝试有明确截止时间。
        try:
            # 连接成功只表示端口就绪，后续仍需真实认证。
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                # 不发送伪造协议消息。
                break
        # 短暂等待启动期间的连接拒绝。
        except OSError:
            # 总等待限制为几秒，避免容器错误时无限挂起。
            time.sleep(0.1)
    # 就绪超时必须中止，不继续把静态依赖检查视作节点启动成功。
    else:
        # 错误消息不包含配置秘密。
        raise RuntimeError("隔离 Linux 节点启动超时")
    # 在 Linux 内检查真实动态库依赖。
    dependency = subprocess.run(["docker", "exec", container, "ldd", "/app/simple-remote-server"], check=True, capture_output=True, encoding="utf-8")
    # 不允许部署包依赖未随系统提供的缺失动态库。
    assert "not found" not in dependency.stdout
    # Bash 原生语法检查覆盖两个部署脚本。
    for script in ("start.sh", "install.sh"):
        # Bash 一次检查一个脚本，避免第二个路径被当成脚本参数。
        subprocess.run(["docker", "exec", container, "bash", "-n", "/app/" + script], check=True, capture_output=True, encoding="utf-8")
    # 后续协议测试复用项目独立的真实客户端探针。
    executable = root / "target/debug/examples" / ("acceptance.exe" if os.name == "nt" else "acceptance")
    # 测试密钥只传给本次探针进程。
    environment = dict(os.environ, SIMPLE_REMOTE_TEST_KEY=key, SIMPLE_REMOTE_TEST_CONFIG=str(base / "config/config.toml"))
    # 覆盖错误密钥、未登录、账号认证、中继、P2P 与设备密码拒绝。
    result = subprocess.run([str(executable), f"127.0.0.1:{port}"], env=environment, capture_output=True, encoding="utf-8", timeout=90)
    # 输出探针的中文验证结果，不输出秘密。
    print(result.stdout, end="")
    # 失败时仅报告实际错误上下文。
    if result.returncode:
        # 探针错误不包含原部署账号数据。
        print(result.stderr, end="")
        # 不把 Linux 运行失败误报为交叉编译成功。
        raise RuntimeError("Linux 实际节点协议验收失败")
    # 客户端恢复测试仍使用隔离账号，不向客户端凭据库写入交付账号。
    fixture_key = secrets.token_hex(32)
    # 只改验收目录的副本，最终部署归档和可查看目录保持不变。
    fixture = '\n'.join(['[server]', 'listen = "0.0.0.0"', 'port = 18100', f'auth_key = "{fixture_key}"', '[[users]]', 'username = "admin"', 'password = "acceptance-password"', ''])
    # 将同一容器的配置替换为既有恢复测试所需的固定账号。
    (base / "config/config.toml").write_text(fixture, encoding="utf-8", newline="\n")
    # 仅重启本次验收创建的节点，载入隔离配置。
    subprocess.run(["docker", "restart", container], check=True, capture_output=True, encoding="utf-8", timeout=30)
    # 新版主控直接连接同一实际Linux节点，验证真实断线恢复和手动取消。
    stream_environment = dict(os.environ, SIMPLE_REMOTE_TEST_KEY=fixture_key, SIMPLE_REMOTE_STREAM_TEST_ADDRESS=f"127.0.0.1:{port}")
    # 仅运行隔离流测试，避免触发真实屏幕/凭据库检查。
    stream = subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "simple-remote-client", "live_stream_", "--", "--ignored", "--nocapture"], cwd=root, env=stream_environment, capture_output=True, encoding="utf-8", timeout=180)
    # 测试不输出任何正常设备凭据。
    print(stream.stdout, end="")
    # 失败时明确中止，不将编译成功当作恢复行为通过。
    if stream.returncode:
        # Cargo错误只涉及测试代码与隔离运行结果。
        print(stream.stderr, end="")
        # 保留真实错误供进一步定位。
        raise RuntimeError("实际Linux节点上的低延迟恢复验收失败")
    # 确认包内配置权限和运行依赖均已核验。
    print("通过：Linux ELF、glibc 依赖、部署脚本、18100 配置、归档权限与 SHA-256")
    # 明确记录此次实际执行的 Linux 系统。
    print("Ubuntu 22.04 容器中的实际 Linux 节点验收完成。")
# 始终只清理本脚本生成的独立容器。
finally:
    # 出错时输出固定测试节点日志便于定位，不涉及用户原有服务。
    logs = subprocess.run(["docker", "logs", "--tail", "8", container], capture_output=True, encoding="utf-8")
    # 节点日志不记录认证秘密。
    if logs.returncode == 0:
        # 保留服务启动端口等实际证据。
        print(logs.stdout, end="")
    # 容器名称是本任务唯一生成的固定值，不扫描或删除其他容器。
    subprocess.run(["docker", "rm", "--force", container], capture_output=True, check=False)
