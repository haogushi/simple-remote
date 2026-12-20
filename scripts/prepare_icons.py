"""将生成的品牌图转换为应用所需尺寸与标准图标容器，不改变图案内容。"""
# 使用明确路径保存项目自己的品牌素材。
from pathlib import Path
# 标准文件复制保留原始生成图，便于后续重建。
import shutil
# 命令行参数只用于选择已经生成的本地素材。
import sys
# Pillow 仅执行缩放和图标格式转换，不重新绘制品牌图案。
from PIL import Image

# 所有产物写入当前项目的客户端资源目录。
destination = Path(__file__).resolve().parents[1] / "client/assets"
# 缺失目录在当前工作区内创建。
destination.mkdir(parents=True, exist_ok=True)
# 保留生成器的原始高分辨率素材。
source_path = Path(sys.argv[1]).resolve()
# 重建时允许直接使用项目内已经存在的原图。
if source_path != (destination / "logo-source.png").resolve():
    # 只有路径不同时才需要复制原图。
    shutil.copy2(source_path, destination / "logo-source.png")
# 标准图标需要明确的 RGBA 像素数据。
source = Image.open(destination / "logo-source.png").convert("RGBA")
# 窗口与界面品牌图采用二维正方形尺寸。
icon = source.resize((256, 256), Image.Resampling.LANCZOS)
# PNG 供 Rust 原生界面直接解码。
icon.save(destination / "app-icon.png")
# 托盘使用单独的小尺寸资源避免运行时重复缩放。
source.resize((32, 32), Image.Resampling.LANCZOS).save(destination / "tray-icon.png")
# Windows 图标容器提供常用的全部桌面缩放尺寸。
icon.save(destination / "app.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
# macOS 图标容器保留 Retina 所需的大尺寸。
source.resize((1024, 1024), Image.Resampling.LANCZOS).save(destination / "app.icns")
# 只报告资源位置，不输出图像二进制内容。
print(f"图标资源已生成：{destination}")
