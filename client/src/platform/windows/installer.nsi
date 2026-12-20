; 使用 NSIS 3 将已校验的 Windows x64 发行目录封装为中文安装程序。
Unicode true
; 复用系统目录、开始菜单和卸载项需要管理员权限。
RequestExecutionLevel admin
; 避免高分屏下整体位图缩放。
ManifestDPIAware true
; 安装程序和卸载程序使用同一套向导。
!include "MUI2.nsh"
; 仅允许安装到可运行 x64 客户端的 Windows。
!include "x64.nsh"
; 源文件清单固定，不递归打入运行日志和本地设备信息。
!define SOURCE "../../../../dist/simple-remote-client-windows-amd64"
; 统一系统应用列表中的卸载项。
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\SimpleRemoteClient"
; 使用实际客户端的品牌图标。
!define MUI_ICON "../../../assets/app.ico"
; 卸载入口沿用品牌图标。
!define MUI_UNICON "../../../assets/app.ico"
; 使用单文件压缩，无须联网获取运行库。
SetCompressor /SOLID lzma
; 读取失败时禁止略过主程序或渲染器。
AllowSkipFiles off
; 强制校验嵌入的安装数据。
CRCCheck force
; 发布脚本指定私有输出路径。
OutFile "${OUTPUT}"
; 明确显示应用名和目标架构。
Name "Simple Remote (x64)"
; 隐藏第三方默认页脚，显示实际产品名称。
BrandingText "Simple Remote   |   Windows x64"
; GUI 目录与后台受保护副本 SimpleRemote 分开。
InstallDir "$PROGRAMFILES64\Simple Remote"
; 文件属性与工作区版本对应。
VIProductVersion "0.1.0.0"
; 资源使用简体中文语言编号。
VIAddVersionKey /LANG=2052 "ProductName" "Simple Remote"
; 明确区分安装包与客户端。
VIAddVersionKey /LANG=2052 "FileDescription" "Simple Remote 安装程序 (x64)"
; 许可随程序安装。
VIAddVersionKey /LANG=2052 "LegalCopyright" "Simple Remote contributors"
; 供资源管理器显示。
VIAddVersionKey /LANG=2052 "FileVersion" "0.1.0.0"
; 不使用默认英文欢迎文案。
!define MUI_WELCOMEPAGE_TITLE "安装 Simple Remote"
; 安装前说明节点、升级方式与服务行为，不包含任何接入秘密。
!define MUI_WELCOMEPAGE_TEXT "远程桌面客户端  ·  Windows x64$\r$\n服务器  ${NODE}$\r$\n$\r$\n升级前，请从系统托盘退出旧客户端，并使用原登记用户安装。$\r$\n$\r$\n首次运行默认启用后台被控服务。退出窗口后设备仍可在线，远程连接需要验证设备密码。可在安装目录运行“停用后台被控.cmd”关闭服务。"
; 首次操作由用户明确确认。
!insertmacro MUI_PAGE_WELCOME
; 安装过程显示实际进度和失败阶段。
!insertmacro MUI_PAGE_INSTFILES
; 完成页仅说明本地安装结果，不声称服务器在线。
!define MUI_FINISHPAGE_TEXT "服务器  ${NODE}$\r$\n$\r$\n更换服务器地址后，请重新登录控制账号。设备密码请以客户端当前显示为准。"
; 用户可取消立即启动。
!define MUI_FINISHPAGE_RUN "$INSTDIR\simple-remote-client.exe"
; 说明实际执行的程序。
!define MUI_FINISHPAGE_RUN_TEXT "运行 Simple Remote"
; 完成页保留用户选择。
!insertmacro MUI_PAGE_FINISH
; 卸载前说明服务和设置的处理范围。
!define MUI_UNCONFIRMPAGE_TEXT_TOP "将移除客户端、快捷方式和本机 Simple Remote 后台服务，保留设备数据及配置以便重装。请先从托盘退出客户端。"
; 只有用户确认后才执行卸载。
!insertmacro MUI_UNPAGE_CONFIRM
; 卸载失败不能展示为成功。
!insertmacro MUI_UNPAGE_INSTFILES
; 统一使用简体中文。
!insertmacro MUI_LANGUAGE "SimpChinese"

; 始终使用系统程序目录，避免命令行重定向管理员写入。
!macro InitPaths
    ; NSIS 启动器使用系统的 64 位注册表视图。
    SetRegView 64
    ; 将快捷方式放到系统管理的公共目录。
    SetShellVarContext all
    ; 固定应用目录与原生安装校验保持一致。
    StrCpy $INSTDIR "$PROGRAMFILES64\Simple Remote"
    ; 提示用户正常退出旧 GUI，绝不代替用户结束进程。
    FindWindow $0 "" "Simple Remote"
    ; 找不到主窗口时仍由原生单实例锁负责最终判断。
    StrCmp $0 0 +3
    ; 关闭主窗口只是隐藏，需明确使用托盘退出。
    MessageBox MB_OK|MB_ICONEXCLAMATION "请从系统托盘退出正在运行的 Simple Remote 后重试。" /SD IDOK
    ; 不覆盖正在运行的文件。
    Abort
!macroend

; 在写入磁盘前检查系统架构。
Function .onInit
    ; 32 位系统无法加载客户端和渲染器。
    ${IfNot} ${RunningX64}
        ; 给出明确的版本要求。
        MessageBox MB_OK|MB_ICONSTOP "此安装包需要 64 位 Windows。" /SD IDOK
        ; 不留下半成品。
        Abort
    ${EndIf}
    ; 安装、升级和卸载共用路径规则。
    !insertmacro InitPaths
FunctionEnd

; 卸载程序同样只处理固定的安装目录。
Function un.onInit
    ; 不采用用户提供的任意目录。
    !insertmacro InitPaths
FunctionEnd

; 安装和卸载严格共享清单，不删除未知文件。
!macro Item ACTION DIR FILE
    ; 安装只包含白名单中的文件。
    !if "${ACTION}" == "install"
        ; 保留发行包内目录和文件名。
        File "${SOURCE}/${DIR}${FILE}"
    !else
        ; 只删除当前清单项。
        Delete "$INSTDIR\${DIR}${FILE}"
    !endif
!macroend

; 只有安装阶段需要创建子目录。
!macro Folder ACTION DIR
    ; 卸载不创建已被移除的目录。
    !if "${ACTION}" == "install"
        ; 切换到固定的安装子目录。
        SetOutPath "$INSTDIR\${DIR}"
    !endif
!macroend

; 逐项列出第三方组件、许可、服务入口和说明。
!macro Payload ACTION
    ; 客户端与脚本放在同一目录。
    !insertmacro Folder ${ACTION} ""
    ; 原生 Rust 客户端同时提供服务管理命令。
    !insertmacro Item ${ACTION} "" "simple-remote-client.exe"
    ; 保留用户可以主动控制的服务入口。
    !insertmacro Item ${ACTION} "" "启用后台被控.cmd"
    ; 明确提供停用入口。
    !insertmacro Item ${ACTION} "" "停用后台被控.cmd"
    ; 保留全部项目许可与说明。
    !insertmacro Item ${ACTION} "" "LICENSE"
    ; 附带 MIT 许可原文。
    !insertmacro Item ${ACTION} "" "LICENSE-MIT"
    ; 附带 Apache 许可原文。
    !insertmacro Item ${ACTION} "" "LICENSE-APACHE"
    ; 列出第三方依赖许可。
    !insertmacro Item ${ACTION} "" "THIRD_PARTY_NOTICES.md"
    ; 明确授权使用限制。
    !insertmacro Item ${ACTION} "" "DISCLAIMER.md"
    ; 附带使用说明。
    !insertmacro Item ${ACTION} "" "README.md"
    ; 附带服务运维说明。
    !insertmacro Item ${ACTION} "" "DEPLOYMENT.txt"
    ; 附带 Windows 真机验证说明。
    !insertmacro Item ${ACTION} "" "WINDOWS-ACCEPTANCE.md"
    ; 软件渲染器必须保留相对路径。
    !insertmacro Folder ${ACTION} "renderer"
    ; 应用启动前还会独立校验 DLL。
    !insertmacro Item ${ACTION} "renderer/" "vulkan-1.dll"
    ; 随附渲染器原始许可。
    !insertmacro Item ${ACTION} "renderer/" "LICENSE.txt"
    ; 保留所有第三方鸣谢。
    !insertmacro Item ${ACTION} "renderer/" "chromium-credits.txt"
    ; 携带组件来源与摘要。
    !insertmacro Item ${ACTION} "renderer/" "provenance.json"
    ; 确保后台服务依赖的全部许可可查。
    !insertmacro Folder ${ACTION} "licenses"
    ; Windows 自动化接口依赖许可。
    !insertmacro Item ${ACTION} "licenses/" "uiautomation-LICENSE-APACHE"
    ; 系统服务权限封装许可。
    !insertmacro Item ${ACTION} "licenses/" "win-custody-0.1.3-LICENSE-APACHE.txt"
    ; 权限封装的第二项许可。
    !insertmacro Item ${ACTION} "licenses/" "win-custody-0.1.3-LICENSE-MIT.txt"
    ; 服务控制器封装许可。
    !insertmacro Item ${ACTION} "licenses/" "windows-service-0.8.1-LICENSE-APACHE.txt"
    ; 服务控制器封装的第二项许可。
    !insertmacro Item ${ACTION} "licenses/" "windows-service-0.8.1-LICENSE-MIT.txt"
    ; 空白示例可以随应用升级。
    !insertmacro Folder ${ACTION} "config"
    ; 正式配置由原生迁移函数处理。
    !insertmacro Item ${ACTION} "config/" "config.example.toml"
!macroend

; 只有此段写入应用文件。
Section "Simple Remote"
    ; 只展开上述清单中的文件。
    !insertmacro Payload install
    ; 先落地新节点模板，不覆盖现有配置。
    File /oname=node.toml "${SOURCE}/config/config.toml"
    ; 使快捷方式和安装命令以应用目录为工作目录。
    SetOutPath "$INSTDIR"
    ; 将后续错误限定在安装命令本身。
    ClearErrors
    ; 原生客户端检查用户和密钥后才切换新节点。
    ExecWait '"$INSTDIR\simple-remote-client.exe" --prepare-install' $0
    ; 无法启动时拒绝继续。
    IfErrors setup_failed
    ; 非零退出代表升级检查未通过。
    StrCmp $0 0 setup_ok
    ; 失败也不在磁盘长期遗留额外的密钥模板。
    setup_failed:
    ; 仅清理本包刚释放的模板。
    Delete "$INSTDIR\config\node.toml"
    ; 提示读取已脱敏的本机日志。
    MessageBox MB_OK|MB_ICONSTOP "无法更新节点设置。请确认已退出旧客户端并使用原用户安装。详情见 $INSTDIR\startup-error.log。" /SD IDOK
    ; 禁止带着不一致的配置继续运行。
    Abort
    ; 正式配置已原子写入。
    setup_ok:
    ; 删除一次性模板。
    Delete "$INSTDIR\config\node.toml"
    ; 先生成卸载入口，再写入系统列表。
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    ; 桌面和开始菜单均指向 GUI。
    CreateShortcut "$DESKTOP\Simple Remote.lnk" "$INSTDIR\simple-remote-client.exe"
    ; 使用公共开始菜单目录。
    CreateShortcut "$SMPROGRAMS\Simple Remote.lnk" "$INSTDIR\simple-remote-client.exe"
    ; 注册到系统应用列表。
    WriteRegStr HKLM "${ARP}" "DisplayName" "Simple Remote (x64)"
    ; 展示与客户端一致的品牌图标。
    WriteRegStr HKLM "${ARP}" "DisplayIcon" "$INSTDIR\simple-remote-client.exe"
    ; 提供安装位置。
    WriteRegStr HKLM "${ARP}" "InstallLocation" "$INSTDIR"
    ; 提供发行版版本。
    WriteRegStr HKLM "${ARP}" "DisplayVersion" "0.1.0"
    ; 用完整路径和引号保护包含空格的目录。
    WriteRegStr HKLM "${ARP}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    ; 不提供未实现的控制面板修改功能。
    WriteRegDWORD HKLM "${ARP}" "NoModify" 1
    ; 更新时重新运行安装程序。
    WriteRegDWORD HKLM "${ARP}" "NoRepair" 1
    ; 任何必要步骤失败均禁止显示成功页。
    IfErrors 0 +2
    ; 保留已有配置，允许修复权限后重试。
    Abort "创建快捷方式或卸载入口失败，请检查系统权限。"
SectionEnd

; 系统卸载时先通过客户端原有接口撤销后台服务。
Section "Uninstall"
    ; 首次运行前可能还没有系统服务。
    ReadRegStr $0 HKLM "SYSTEM\CurrentControlSet\Services\SimpleRemoteHost" "ImagePath"
    ; 服务不存在时只清理程序文件。
    StrCmp $0 "" remove_files
    ; 只处理当前服务命令的退出状态。
    ClearErrors
    ; 命令失败时保留维护入口。
    ExecWait '"$INSTDIR\simple-remote-client.exe" --uninstall-service' $0
    ; 无法启动时提示先检查服务。
    IfErrors stop_failed
    ; 确认卸载成功后才移除 GUI 文件。
    StrCmp $0 0 remove_files
    ; 不掩盖残留的后台服务。
    stop_failed:
    ; 阻止误报卸载完成。
    Abort "停用后台服务失败，请检查安装目录下的 startup-error.log。"
    ; 仅删除明确随本安装程序发布的文件。
    remove_files:
    ; 保留用户数据、配置和诊断记录。
    !insertmacro Payload uninstall
    ; 用户自行添加的文件不会被递归删除。
    RMDir "$INSTDIR\renderer"
    ; 目录非空时保留。
    RMDir "$INSTDIR\licenses"
    ; 删除本程序的公共快捷方式。
    Delete "$DESKTOP\Simple Remote.lnk"
    ; 清理开始菜单项。
    Delete "$SMPROGRAMS\Simple Remote.lnk"
    ; 删除唯一的卸载注册项。
    DeleteRegKey HKLM "${ARP}"
    ; 卸载程序由系统从临时副本运行。
    Delete "$INSTDIR\Uninstall.exe"
    ; 只清理空目录，绝不移除用户配置。
    RMDir "$INSTDIR"
SectionEnd
