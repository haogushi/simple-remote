#!/usr/bin/env bash
# 前台启动便于首次部署时直接查看监听结果。
set -euo pipefail
# 路径始终相对当前脚本，不依赖 SSH 登录后的工作目录。
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
# 替换当前 shell，保留 Ctrl+C 和退出状态。
exec ./simple-remote-server ./config/config.toml
