#!/usr/bin/env bash
# 安装单节点服务，所有目标路径固定在本应用目录。
set -euo pipefail
# systemd 与系统用户创建需要管理员权限。
if [[ "$(id -u)" -ne 0 ]]; then
    # 说明当前命令需要的运行方式。
    printf '请使用 sudo bash install.sh 安装服务。\n' >&2
    # 未获权限时不执行任何安装动作。
    exit 1
# 结束权限校验。
fi
# 当前构建明确为 Linux x86_64。
if [[ "$(uname -m)" != "x86_64" ]]; then
    # 防止在其他架构误安装无法启动的二进制。
    printf '当前部署包要求 x86_64 架构。\n' >&2
    # 保持现有服务不变。
    exit 1
# 结束架构校验。
fi
# 安装过程要求系统提供 systemd。
command -v systemctl >/dev/null
# 来源位置由脚本路径确定。
SOURCE_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
# 仅使用固定应用目录，避免写入其他服务位置。
INSTALL_DIR='/opt/simple-remote'
# 服务以独立低权限用户运行。
SERVICE_USER='simple-remote'
# 不跟随被替换为符号链接的安装目录。
if [[ -L "$INSTALL_DIR" || -L "$INSTALL_DIR/config" || -L "$INSTALL_DIR/data" ]]; then
    # 明确拒绝不符合预期的安装路径。
    printf '安装目录或数据目录为符号链接，请先检查 /opt/simple-remote。\n' >&2
    # 不改动指向的未知目录。
    exit 1
# 结束路径校验。
fi
# 已存在的服务账号保持不变。
if ! id -u "$SERVICE_USER" >/dev/null 2>&1; then
    # 新账号不提供交互登录能力。
    useradd --system --user-group --home-dir "$INSTALL_DIR" --shell /usr/sbin/nologin "$SERVICE_USER"
# 结束账号准备。
fi
# 程序目录由 root 管理，服务账号只负责读程序和配置。
install -d -m 0755 -o root -g root "$INSTALL_DIR"
# 配置目录仅允许 root 和服务组访问。
install -d -m 0750 -o root -g "$SERVICE_USER" "$INSTALL_DIR/config"
# 数据目录允许服务账号持久化设备登记。
install -d -m 0700 -o "$SERVICE_USER" -g "$SERVICE_USER" "$INSTALL_DIR/data"
# 先写入旁路文件，不覆盖正在执行的 inode。
install -m 0755 -o root -g root "$SOURCE_DIR/simple-remote-server" "$INSTALL_DIR/simple-remote-server.new"
# 原子替换程序，已有进程在服务重启前仍使用旧 inode。
mv -f -- "$INSTALL_DIR/simple-remote-server.new" "$INSTALL_DIR/simple-remote-server"
# 首次安装复制当前部署包配置，升级保留既有账号和密钥。
if [[ ! -e "$INSTALL_DIR/config/config.toml" ]]; then
    # 配置包含认证秘密，仅服务组可读取。
    install -m 0640 -o root -g "$SERVICE_USER" "$SOURCE_DIR/config/config.toml" "$INSTALL_DIR/config/config.toml"
# 结束首次配置初始化。
fi
# 配置示例不包含实际账号秘密，可用于后续对照。
install -m 0644 -o root -g root "$SOURCE_DIR/config/config.example.toml" "$INSTALL_DIR/config/config.example.toml"
# 从前台运行迁移时，仅调整本应用已知的数据文件权限。
if [[ -f "$INSTALL_DIR/data/devices.toml" && ! -L "$INSTALL_DIR/data/devices.toml" ]]; then
    # 已有设备登记继续由服务账号维护。
    chown "$SERVICE_USER:$SERVICE_USER" "$INSTALL_DIR/data/devices.toml"
    # 设备身份不向其他本地用户开放。
    chmod 0600 "$INSTALL_DIR/data/devices.toml"
# 结束数据文件迁移。
fi
# 安装本应用明确命名的 systemd 单元。
install -m 0644 -o root -g root "$SOURCE_DIR/simple-remote.service" /etc/systemd/system/simple-remote.service
# 重新读取该服务单元定义。
systemctl daemon-reload
# 设置当前服务随系统启动。
systemctl enable simple-remote.service
# 启动或重启本应用服务，使新二进制和配置生效。
systemctl restart simple-remote.service
# 输出实际启动结果，失败时脚本返回非零退出码。
systemctl --no-pager --full status simple-remote.service
# 提醒核对云安全组和系统防火墙。
printf '\n请放行公网 TCP 18100；启用 P2P 时同时放行 UDP 18100。\n'
