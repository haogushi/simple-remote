"""启动隔离节点并执行实际 TCP/QUIC 与认证流程，测试秘密只存在临时目录。"""
# 可选追加生产客户端后台回归，不启动图形或访问真实桌面。
import argparse
# 引入真实节点验收所需的明确依赖。
from pathlib import Path
# 引入真实节点验收所需的明确依赖。
import os
# 引入真实节点验收所需的明确依赖。
import secrets
# 引入真实节点验收所需的明确依赖。
import shutil
# 引入真实节点验收所需的明确依赖。
import socket
# 引入真实节点验收所需的明确依赖。
import subprocess
# 引入真实节点验收所需的明确依赖。
import tempfile
# 引入真实节点验收所需的明确依赖。
import time

# 执行当前真实节点验收步骤并保持调用顺序。
root = Path(__file__).resolve().parents[1]
# 默认行为保持兼容，显式参数才执行客户端实际流测试。
parser = argparse.ArgumentParser(description="隔离节点协议与客户端后台验收")
# 四项测试仅使用合成画面和单条内存凭据替身。
parser.add_argument("--client-tests", action="store_true")
# 参数错误明确终止，不意外访问其他节点。
args = parser.parse_args()
# 执行当前真实节点验收步骤并保持调用顺序。
suffix = ".exe" if os.name == "nt" else ""
# 执行当前真实节点验收步骤并保持调用顺序。
server = root / "target/debug" / ("simple-remote-server" + suffix)
# 执行当前真实节点验收步骤并保持调用顺序。
probe = root / "target/debug/examples" / ("acceptance" + suffix)
# 声明或赋值真实节点验收所需的明确状态。
with tempfile.TemporaryDirectory(prefix="simple-remote-test-") as directory:
    # 执行当前真实节点验收步骤并保持调用顺序。
    base = Path(directory)
    # 执行当前真实节点验收步骤并保持调用顺序。
    # 将节点放在工作区内的隔离目录，避免临时目录执行策略影响网络权限。
    node_base = root / "target/acceptance-node"
    # 工作区内的测试目录仅用于当前节点验收。
    node_base.mkdir(parents=True, exist_ok=True)
    # 使用测试专属副本，避免与开发中的节点争用运行文件。
    shutil.copy2(server, node_base / server.name)
    # 执行当前真实节点验收步骤并保持调用顺序。
    (base / "config").mkdir()
    # 服务接入密钥必须与节点配置一致。
    auth_key = secrets.token_hex(32)
    # 声明或赋值真实节点验收所需的明确状态。
    with socket.socket() as port_socket:
        # 执行当前真实节点验收步骤并保持调用顺序。
        port_socket.bind(("127.0.0.1", 0))
        # 执行当前真实节点验收步骤并保持调用顺序。
        port = port_socket.getsockname()[1]
    # 执行当前真实节点验收步骤并保持调用顺序。
    config = "\n".join([
        # 执行当前真实节点验收步骤并保持调用顺序。
        '[server]',
        # 执行当前真实节点验收步骤并保持调用顺序。
        'listen = "127.0.0.1"',
        # 执行当前真实节点验收步骤并保持调用顺序。
        f'port = {port}',
        # 服务接入密钥必须与节点配置一致。
        f'auth_key = "{auth_key}"',
        # 执行当前真实节点验收步骤并保持调用顺序。
        '[[users]]',
        # 执行当前真实节点验收步骤并保持调用顺序。
        'username = "admin"',
        # 密码只在当前认证或系统凭据边界内使用。
        'password = "acceptance-password"',
        # 执行当前真实节点验收步骤并保持调用顺序。
        '',
    # 结束当前真实节点验收分支或调用。
    ])
    # 持久化当前数据并检查写入错误。
    (base / "config/config.toml").write_text(config, encoding="utf-8")
    # 声明或赋值真实节点验收所需的明确状态。
    with (base / "node.log").open("w", encoding="utf-8") as log:
        # 执行当前真实节点验收步骤并保持调用顺序。
        process = subprocess.Popen([str(node_base / server.name), str(base / "config/config.toml")], stdout=log, stderr=log)
        # 声明或赋值真实节点验收所需的明确状态。
        try:
            # 按有界流程遍历或等待真实节点验收事件。
            for attempt in range(50):
                # 声明或赋值真实节点验收所需的明确状态。
                try:
                    # 限制等待时间并及时释放连接资源。
                    with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                        # 执行当前真实节点验收步骤并保持调用顺序。
                        break
                # 声明或赋值真实节点验收所需的明确状态。
                except OSError:
                    # 按当前状态选择真实节点验收处理路径。
                    if process.poll() is not None:
                        # 启动失败时保留节点错误上下文，配置密钥不写入日志。
                        print((base / "node.log").read_text(encoding="utf-8"), end="")
                        # 执行当前真实节点验收步骤并保持调用顺序。
                        raise RuntimeError("测试节点提前退出")
                    # 执行当前真实节点验收步骤并保持调用顺序。
                    time.sleep(0.1)
            # 服务接入密钥必须与节点配置一致。
            environment = dict(os.environ, SIMPLE_REMOTE_TEST_KEY=auth_key)
            # 限制等待时间并及时释放连接资源。
            result = subprocess.run([str(probe), f"127.0.0.1:{port}"], env=environment, timeout=90, capture_output=True, encoding="utf-8", errors="strict")
            # 输出 UTF-8 验证或打包结果。
            print(result.stdout, end="")
            # 按当前状态选择真实节点验收处理路径。
            if result.returncode:
                # 输出 UTF-8 验证或打包结果。
                print(result.stderr, end="")
                # 执行当前真实节点验收步骤并保持调用顺序。
                raise RuntimeError("节点验收失败")
            # 在同一个隔离节点上验证六位设备的恢复登录与有限重连。
            if args.client_tests:
                # 测试入口拒绝非回环地址，不读取生产客户端配置。
                environment["SIMPLE_REMOTE_STREAM_TEST_ADDRESS"] = f"127.0.0.1:{port}"
                # 串行执行避免同一用例设备码或登录速率互相影响。
                subprocess.run(["cargo", "test", "-p", "simple-remote-client", "--locked", "live_stream_", "--", "--ignored", "--nocapture", "--test-threads=1"], cwd=root, env=environment, timeout=120, check=True)
        # 声明或赋值真实节点验收所需的明确状态。
        finally:
            # 执行当前真实节点验收步骤并保持调用顺序。
            process.terminate()
            # 限制等待时间并及时释放连接资源。
            process.wait(timeout=10)
