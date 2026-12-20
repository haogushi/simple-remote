# Simple Remote

Rust 原生精简远程桌面。一个节点服务端，同一个客户端负责控制与被控。Windows/macOS 为首版客户端平台；Android、Linux、iOS 客户端尚未交付。服务端支持 Windows 和 Linux x86_64，Linux 部署包已在 Ubuntu 22.04 容器执行实际节点验收。

界面采用统一黑金主题：近黑底色、香槟金主操作和标题、暗金边框、暖白正文；主窗口和独立远控窗口共享主题。视觉定义集中在 `client/src/app/theme.rs`，不包含会员或计费业务。

## 开源授权与免责

项目自行编写的代码和文档采用 **MIT OR Apache-2.0** 双许可证，可选择其中一种遵守，完整正文见 [LICENSE](LICENSE)、[MIT](LICENSE-MIT) 和 [Apache-2.0](LICENSE-APACHE)。软件按现状提供，担保及责任限制以许可证和适用法律为准；请阅读[中文免责说明](DISCLAIMER.md)。第三方组件保留原有许可证，详见[第三方声明](THIRD_PARTY_NOTICES.md)。

界面使用 wgpu 原生渲染：Windows 默认使用随包提供的 SwiftShader CPU Vulkan，不依赖硬件 OpenGL 或 DirectX 适配器；macOS 使用系统 Metal。Windows 新客户端 ZIP 需要完整解压，程序旁的 `renderer` 目录包含必要的 CPU 运行库及许可，启动时会校验固定摘要并按绝对路径加载。缺少该目录时会显示重新解压提示。

## 使用

分别解压客户端和服务端压缩包。修改各自程序同目录的 `config/config.toml`，把示例 `auth_key` 替换为相同的至少 32 字节随机密钥。客户端填写节点地址，服务端配置监听地址、端口与控制账号。示例密钥不可直接运行。

服务端放行配置端口的 TCP 和 UDP，运行 `simple-remote-server`。TCP 承载控制信令和中继，UDP 用于地址发现及 P2P。仅使用中继时可不放行 UDP。

客户端运行 `simple-remote-client`：自动登记上线，显示本机六位数字设备码及六位数字密码，被控无需登录。主动控制时，点击主界面“登录”，在弹窗中输入账号和密码（支持回车提交）；登录成功自动关闭弹窗，失败在弹窗内提示并允许重试。登录后再输入对方设备码与密码。设备码与设备密码默认永久固定，不因重启、重连或经过时间而轮换；“更换”只在用户点击时生成不同的六位密码，下次连接生效。旧版九位本机码和十六位密码首次升级时各迁移一次，设备身份和历史记录保留。删除程序数据或系统凭据后无法保留原值。启动失败详情保存在程序旁的 UTF-8 `startup-error.log`。

成功连接后自动保存历史。有记录时，远程设备码输入框旁显示历史下拉选择器；选择记录会同时填入设备码和对应密码，也可在下拉菜单中删除单条记录。没有记录时只显示手动输入框。登录入口固定在主窗口右上角，点击后弹窗登录；登录后在同一位置显示账号与退出入口。登录成功后将账号密码保存到系统凭据库，完全退出程序再打开会自动向节点重新认证；网络暂时不可用时每10秒重试，账号密码明确失效才清除并要求重新登录。登录令牌不持久化，有效期12小时，每次恢复登录获取新令牌。点击“退出”账号会删除本机保存的登录信息、撤销当前令牌并断开本客户端控制会话；托盘“退出程序”保留自动登录信息。首次更新至此版本需登录一次。

`p2p = true` 时双方先通过端到端加密中继交换地址与证书，再尝试 QUIC 直连；失败自动保持中继。任意一端关闭则直接走中继。当前实现 IPv4 公网地址发现及局域网候选；复杂 NAT、UDP 阻断可能需要中继。连接成功后的意外断开自动重试最多三次，每次重新协商路径；手动断开、关闭远控窗口或取消重连不会重试。

窗口使用32逻辑像素高的黑金自定义标题栏，远控连接 tab 和窗口控制放在同一行，全屏等会话操作放在 tab 右键菜单。会话操作只通过连接 tab 的右键菜单打开，提供画质、画面缩放、全屏/退出全屏（F11）、画面分辨率选择和断开；默认流畅画质：最高1280×720、JPEG 65、4:2:0；可切换高清：最高1920×1080、JPEG 90、4:4:4。分辨率控制传输画面大小，不修改被控系统显示设置。画面默认等比适应窗口，支持100%、125%、150%、175%、200%本地缩放；放大后用本地滚动条查看超出窗口的区域，画面中的拖动和滚轮仍操作远端。点击坐标按完整图像映射，黑边与滚动条不发送远端点击。缩放和全屏仅放在连接tab的右键菜单，全屏还可使用F11切换。tab采用暗底金字，避免选中背景与文字同色。全屏时标题栏隐藏，鼠标移到顶部24逻辑像素区域即可浮出；鼠标留在实际顶栏范围（额外6像素容差）、按住按钮或展开右键菜单时持续显示，离开一秒后才隐藏。浮层固定在顶部，不改变画面尺寸。本机设备码旁只有一个复制按钮，会一起复制完整设备码和本机密码。重复启动客户端会恢复当前用户已有实例的主界面，包括隐藏到托盘的窗口。

本次剪贴板更新使用桌面流协议 v3，控制端与被控端都需要更新客户端；内层协议位于设备端到端密文内，已支持六位设备码的节点无需为剪贴板重新部署。六位设备码仍需此前已更新的节点，新节点兼容旧版九位设备登记与连接，外层协议格式不变。协议不兼容时会提示更新双方客户端。

远控认证成功后，双方默认自动同步剪贴板文字、图片、文件和文件夹，无需手动开启。初始内容冲突时控制端优先，之后以最新复制为准；每次会话独立去重与处理并发变化，避免反复回传。文件先通过加密小块传到接收端私有暂存目录，完整性校验与系统剪贴板设置成功后才可粘贴；远控画面中的粘贴快捷键会等待此完成确认，避免粘贴旧内容。复制、剪切和粘贴会转换为被控系统自己的 Ctrl/Cmd 操作；跨设备文件传输按复制处理，不自动删除源文件。

剪贴板上限：文字1MiB，PNG图片4MiB且总像素不超过4K；单文件64MiB，单批文件/目录合计128MiB、最多512项、目录深度16层。拒绝符号链接、特殊文件和有冲突或不兼容的路径；不上传本机绝对路径。每块最多8KiB，最多两块等待确认，系统剪贴板和磁盘读写在独立线程中进行。整个客户端最多保留512MiB、128批已完成或接收中的文件缓存；未完成传输在取消、超时或断开时清理，完成文件在断开后仍可粘贴，后台程序退出时清理暂存目录。缓存达到上限时可退出并重开客户端，不会自动删除原文件。

服务端 `config/config.toml`：

```toml
[server]
listen = "0.0.0.0"
port = 8100
auth_key = "请替换为至少32字节的随机密钥且两端一致"

[[users]]
username = "admin"
password = "请替换为至少6个字符的账号密码"

[[users]]
username = "user1"
password = "另一个独立账号密码"
```

客户端 `config/config.toml`：

```toml
[server]
address = "example.com:8100"
auth_key = "请替换为至少32字节的随机密钥且两端一致"

[network]
p2p = true
```

默认配置位置始终相对程序目录，命令行第一个参数可指定其他 TOML 文件。数据仍存于程序同目录 `data`。请将解压目录放在当前用户可写的位置。

macOS 包含 `Simple Remote.app`，配置位于 `Simple Remote.app/Contents/MacOS/config/config.toml`（右键应用 → 显示包内容）。macOS 新发行包的实际配置和示例默认 `p2p = false`，使用 TCP 中继；重新打包保留已有用户配置。被控需在“系统设置 → 隐私与安全性”授权屏幕录制、辅助功能，授权后重启。打包脚本采用本机临时签名，未经 Developer ID 签名和公证；首次运行需按系统界面允许打开。

## 能力与边界

- 首版显示主屏幕，默认流畅720p，可切换高清1080p或在菜单调整到最高4K；高于720p的自选尺寸使用高清压缩参数。采集不放大小屏，控制端显示支持等比放大和全屏，目标30 FPS。收到的画面在独立解码线程默认执行轻度亮度锐化，抑制低幅噪点，增强最多12级且保持alpha，不改动传输尺寸或输入坐标。采集、编码、解码和输入独立处理，最多两帧等待确认，仅保留最新待发/待解码画面，防止队列积压。实际帧率取决于采集、CPU呈现和网络。标题栏显示真实FPS与业务往返时间，悬停查看采集编码及解码耗时。支持鼠标移动、三键、滚动、常用按键、快捷键与文本输入。
- 每个客户端同时接受一个被控会话、发起一个控制会话。Windows/macOS 关闭主窗口后隐藏到托盘或菜单栏；Windows 左键图标恢复，右键菜单提供“打开主界面”和“退出程序”，macOS 使用菜单栏菜单恢复或退出。Windows 无人值守服务独立于界面，退出界面后仍可被控；macOS 退出程序后停止被控。托盘初始化失败时不隐藏不可恢复的主窗口。
- Windows 发行版客户端默认请求管理员权限，首次正常启动自动安装并登记 `SimpleRemoteHost` 系统服务，沿用原六位设备码、身份和固定密码。服务从系统 Program Files 下受保护副本开机自启，`config/config.toml` 位于该副本同目录；密码由本机受限管道移交到 SYSTEM 的 Windows Credential Manager，不进入命令行、普通 JSON 或日志。界面不重复登记同一设备，控制账号仍由当前用户凭据库管理。开发构建和自动测试不自动安装或操作用户已有系统服务。
- Windows 服务通过 WTS 事件管理 RDP 连接/断开、锁屏、解锁与注销；在交互会话运行 SYSTEM 辅助进程，认证成功后才采集画面和执行输入。采集与输入线程绑定当前输入桌面，显示器重新枚举，临时故障最多30秒有界恢复。RDP 断开保留原用户会话及其中程序，重新认证后通过系统 `tscon.exe` 把原会话接到空控制台，再请求工作站锁定，并等新的 SCM 锁屏事件确认后才允许采集与输入。已有登录用户的控制台不自动抢占；服务重启后未知的 RDP 状态也不推断为断开。接管首批纯色空帧走恢复预算，不作为正常首帧发送。显示连接改变触发现有最多三次自动重连，手动断开不重试。锁屏仍须输入合法 Windows 登录凭据。
- Windows 剪贴板仅在已确认解锁且登录用户与登记用户一致时启用；完整文件缓存仅授权该用户读取，正常远控断开后由持续运行的助手保留，助手退出或切换登录会话时清理。开机未登录或其他用户会话不共享原用户的剪贴板。虚拟显示驱动、多屏选择、音频和独立文件管理器尚未实现；没有可用控制台显示输出的云主机仍可能无法采集。Windows 安装与真机验证说明见 [WINDOWS-ACCEPTANCE.md](client/src/platform/windows/WINDOWS-ACCEPTANCE.md)。
- 非敏感历史和设备身份保存在本机 JSON；设备密码、历史密码使用 Windows Credential Manager/macOS Keychain。服务端账号密码按需求配置在 TOML，请限制配置文件读取权限。服务端设备身份登记持久化，在线状态与会话令牌保存在内存，节点重启会使原令牌失效；客户端重新启动时可用保存的账号自动获取新令牌。
- 控制端节点账号的自动登录使用 Windows Credential Manager/macOS Keychain，绑定节点地址与auth_key摘要；更改地址或auth_key不会自动发送旧账号。不会把这个节点账号密码写入TOML、普通JSON或日志。系统凭据读取/保存失败时明确提示并允许手动登录，不降级明文保存；后台启动免登录被控功能不依赖控制账号。被控端 Windows 账户登录是下文独立的本地配置功能。
- 服务连接与设备会话均采用标准 Noise NNpsk0、X25519、ChaChaPoly、SHA256。设备密码随机生成六位数字并保存在系统凭据库，不自动轮换；节点只转发内层密文。QUIC 证书通过已认证的内层通道交换并精确固定。
- 设置了连接并发、认证速率、排队、票据时效、消息大小和图像解码分配限制。服务端默认监听最多 1024 连接；当前版本面向小规模自建使用。

2026-11-15 默认双向剪贴板更新已通过格式检查、严格 Clippy、24项默认测试（7项依赖实际节点或交互桌面的测试默认跳过）。其中8项剪贴板专项回归验证双向文字、无损图片、中文文件/目录、空项、无回传循环、原生写入完成后才放行粘贴、取消清理以及文件确认停止且视频方向堵塞时输入仍可发送。复用既有 Linux 部署归档在 Ubuntu 22.04 容器实际运行，五项后台验收包含新增的双向文件剪贴板传输，全部通过。自动测试使用独立内存剪贴板替身，未读取或修改真实系统剪贴板；Windows 资源管理器、macOS Finder 的原生双机复制/粘贴与跨系统组合键仍需正常交互环境人工验收。macOS 新包沿用现有节点地址及接入密钥，保留默认中继策略。

2026-11-15 Windows 后台服务与桌面恢复更新：新增会话选择和有界资源重建回归，默认测试27项通过、7项显式跳过；本机及 Windows release 目标的严格 Clippy、格式检查通过。既有 Linux 归档的 Ubuntu 22.04 实际节点五项后台验收通过。Windows 已完成 MSVC x64 交叉构建和制品静态检查；调试目标首次因 SDK 缺少 libcmtd.lib 失败，发行版目标构建通过，仍有工具链缺 LLVM/PDB 的非致命构建警告。未执行 Windows 各版本 SCM、SYSTEM 凭据、锁屏、UAC、RDP 断开及重启未登录的真实交互验收；软件 Ctrl+Alt+Del（SAS）仍未实现，强制该步骤的登录流程尚未完成。

2026-11-15 RDP 断开纯蓝画面修正：用户现场的 console1 没有登录用户，Administrator 在 RDP2；新策略保留原会话，认证后接管到空控制台并确认新的锁屏事件，首批纯色空帧不作为正常画面发送。同一会话显示断开只取消旧远控，保留助手与文件缓存。新增旧锁屏不能授权接管、未知会话不误推断断开、微小登录文字不被误判空帧的回归；默认29项测试通过、7项跳过。Windows 原生系统组件调用、重新锁屏和实际画面仍需现场复测，不能用模拟回归代替真机验收。

同次补充配置日志保护：TOML 解析失败只保留行列位置，底层可能含原文和值的错误不再进入日志链；合成密钥回归同时验证 Display 与 Debug 不泄漏，默认测试30项通过、7项跳过。

Windows 本地自动登录配置：按用户要求在被控端 `config/config.toml` 添加 `[windows_login]`，设置 `enabled`、`username`、`domain`、`password`，再管理员运行“启用后台被控.cmd”同步到受保护后台副本。密码仅在被控端认证后的系统 LogonUI 密码控件使用，不进入控制端、网络消息或日志；失败提交持久标记，防止自动重连反复试错。设备密码、历史密码和控制账号的凭据库存储不变。该功能只处理可识别的中英文普通密码表单；强制 Ctrl+Alt+Del、锁屏封面、PIN/第三方 MFA 等流程尚未补全，不能宣称各 Windows 版本已完成无人值守自动登录。完整配置示例、边界和人工验收见 [WINDOWS-ACCEPTANCE.md](client/src/platform/windows/WINDOWS-ACCEPTANCE.md)。现有 macOS 控制端和服务端无需为此升级。

本次配置及登录保护使用合成凭据和控件验证配置兼容、密码原样往返、错误日志脱敏、网络配置不携带 Windows 密码、PIN/验证码/密码更改拒绝、歧义表单拒绝和持久提交闸门。当前仍仅在 macOS 自动环境及 Windows MSVC 交叉目标检查，Windows 原生登录、控件 Value/Invoke 支持与取消行为尚未实测；保留此前缺 LLVM/PDB 的构建警告记录，不能将静态检查或模拟回归当作实际自动解锁成功。

后续检查修正：登录 UI 延迟切换时每次在新线程重新绑定输入桌面，COM 和 UIA 对象不跨轮复用；取消或超时的卡住调用仍占据唯一额度。桌面准备和自动登录严格共用12秒预算，提交后立即恢复真实画面及心跳，Windows 解锁由实际状态确认。漏填 Windows 登录凭据只影响自动登录，不阻止被控登记；重复本机登记保留已知锁屏/断开状态，只有 Windows 登录分组变化才允许重试旧密码。无用户名输入框时还需核对可见账户名称与原会话所有者。独立 `windows-login-state.log` 保留固定失败阶段，后续采集状态不会覆盖它；节点诊断示例也统一使用脱敏 TOML 加载器。SAS、锁屏封面自动处理及各 Windows 版本真实桌面验收仍未完成。

该轮检查已通过格式检查、本机与 Windows release 目标严格 Clippy，工作区46项默认测试通过、7项按环境要求跳过；Ubuntu 22.04 容器内既有节点归档的五项实际后台验收通过。新增回归只操作私有临时配置、合成登录控件和独立线程额度，没有访问真实用户桌面、凭据库或现有进程。

2026-11-24 Windows 后台故障修正：管理管道原先在写完响应后立即断开，可能丢弃客户端尚未读取的数据并产生错误233；现在完整读取响应后发送确认，服务有界等待后再断开。设备会话失败改用固定阶段与数字错误码回执，保留独立 `host-session-state.log`，取消不再误报故障；采集或输入退出时取回原生任务失败，避免被通道关闭错误掩盖。日志实际位于 `%ProgramFiles%\SimpleRemote`，与 `desktop-state.log`、`windows-login-state.log` 同目录。本轮自动回归使用内存管道和合成故障，未执行 Windows 真实服务或桌面验收；原生屏幕采集、凭据库及锁屏登录仍需正常交互环境人工复测，不能将静态或合成测试记为现场连接成功。

2026-11-24 Mac 控制 Windows 的输入排查修正：画面采集与输入执行相互独立，画面持续刷新不能证明系统输入已执行。旧输入恢复逻辑会把已经执行的鼠标/键盘失败也当成可恢复资源故障，丢掉本批事件；随后一次空闲刷新成功又清空失败计时，可能长期只看画面却没有操作反应。现在只对桌面初始化和刷新做有界恢复，实际注入失败立即释放按键并结束会话，不重放点击或文本。控制端优先读取当前原生视口焦点，避免陈旧焦点事件屏蔽整个远控输入。独立诊断每秒至多写一次，仅记录采集、发送、收到、系统调用成功数量和焦点/屏蔽状态，不记录坐标、按键、文本、剪贴板或密码：Mac 在应用程序包 `Contents/MacOS/controller-input-state.log`，Windows 后台在 `%ProgramFiles%\SimpleRemote\host-input-state.log`。系统方法返回成功仍不等于目标应用处理成功，现场实际控制需要正常交互环境复测；此次没有自动操作真实屏幕、键鼠或凭据库。

本轮格式检查、本机严格 Clippy 和工作区测试通过：53项默认通过、8项按环境忽略。隔离 Ubuntu 22.04 实际节点的六项后台验收包含新增的反向输入完整顺序验证，合成事件没有注入系统；Mac 焦点回归使用无GPU的 egui 输入帧，Windows 输入拒绝回归使用合成设备。未执行 Windows/macOS 真桌面键鼠控制及系统凭据库验收。

2026-11-24 输入接口拒绝的后续修正：用户现场确认被控端返回“系统输入接口拒绝执行”。发现输入线程与采集线程复用相同的桌面访问权限，缺少 `DESKTOP_JOURNALPLAYBACK`；现在输入专用绑定申请并在每次刷新时保留该权限，采集和登录UI探测沿用原权限。Windows 后续桌面操作使用绑定句柄获准的权限，SYSTEM 身份不能替代缺失的句柄权限，参见 [SetThreadDesktop](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setthreaddesktop) 和 [桌面访问权限](https://learn.microsoft.com/en-us/windows/win32/winstation/desktop-security-and-access-rights)。错误摘要同时区分显示尺寸不可用、鼠标位置读取失败、键盘映射和注入调用失败，避免把底层库所有 `Simulate` 故障都归为权限拒绝。此处已修正明确的权限申请遗漏，现场控制效果仍需正常 Windows 交互环境复测；没有将自动环境的采集、凭据库或输入限制改记为成功。Mac 控制端和节点协议保持兼容，只需更新 Windows 被控服务。

该权限修正已通过格式检查、本机严格 Clippy、54项默认测试（8项按环境忽略），以及既有 Linux 归档的六项实际节点后台验收。Windows 目标严格 Clippy 包含输入/采集权限边界回归的编译检查；这些 Windows 专有回归没有在本机执行，实际输入效果尚待现场确认。

## 源码组织

```text
core/src/                     跨平台配置、协议、Noise、QUIC、会话协商
server/src/                   单节点登录、登记、会话匹配和中继
client/src/app/               原生 egui 界面，主窗口和远控窗口分文件
client/src/backend.rs         桌面业务编排和生命周期
client/src/backend/           独立采集发送、控制接收、SIMD编解码及重连
client/src/storage.rs         凭据和连接历史
client/src/platform/desktop.rs 共享 xcap/enigo 安全库适配
client/src/platform/windows/  Windows 专有代码
client/src/platform/macos/    macOS 专有代码
client/src/platform/android/  下一阶段入口，尚未实现
client/src/platform/linux/    实验适配，尚未验收
client/src/platform/ios/      后续阶段入口，尚未实现
```

平台专有逻辑必须放入对应目录。共享桌面适配只调用跨平台库；移动端不引用桌面采集或输入模块。项目禁止 unsafe，生产代码禁止 unwrap/expect。源码、配置和输出均为 UTF-8。

黑金 Logo、PNG、Windows ICO 和 macOS ICNS 位于 `client/assets/`；窗口、托盘和程序文件图标使用同一设计。品牌生成方式和提示词记录在 `client/assets/DESIGN.md`。

## 构建与验证

Linux 服务端部署包为 `dist/simple-remote-server-linux-x86_64.tar.gz`，默认 TCP/UDP `18100`，附 systemd 服务、安装脚本和部署说明。首次打包生成随机接入密钥和 `user01` 至 `user10` 十个账号，用户名和独立随机密码都是六位。实际参数保存在包内 `ACCESS.txt` 和 `config/config.toml`，匹配密钥的客户端模板为 `client-config.toml`。上传后解压，进入包目录执行 `sudo bash install.sh`；云安全组和系统防火墙需要放行对应端口。详细说明见 `scripts/linux/README.md`。

在 Windows、macOS 或 Linux 构建 Linux 节点：`python -X utf8 scripts/build_linux_server.py`（需要 Python 3.11+、Linux x86_64 Rust target、Zig 和 cargo-zigbuild；macOS 可使用 `python3.14`）。重建沿用 `dist/simple-remote-server-linux-x86_64/config/config.toml` 中的凭据，不再依赖 Windows 本地节点配置。部署包包含实际账号与密钥，不应公开发布。先构建下方的 `acceptance` 探针，再运行 `python -X utf8 scripts/check_linux_package.py`，可从最终归档启动独立 Ubuntu x86_64 容器，验证全部十个账号实际登录及接入协议；需要 Docker 已启动，不更改当前运行节点或客户端配置。

2026-11-12 在 macOS ARM64 交叉构建当前 Linux 包，并从最终归档启动 Ubuntu 22.04 x86_64 容器：十个六位账号登录、错误凭据拒绝、4 MiB 中继、P2P、错误设备密码拒绝、退出令牌撤销均通过；四项后台账号恢复及断线恢复测试通过。工作区格式、严格 Clippy 和默认测试均通过。验收探针会保留 QUIC 连接，直到被控端收到结束消息，避免测试提前释放连接丢弃在途消息。此验收不包含公网跨 NAT 或真实桌面采集与输入。

2026-11-13 客户端六位固定凭据、轻度自动锐化、等比缩放与画质选择更新：格式检查、严格 Clippy、默认测试（16通过，6项依赖实际节点或桌面的测试默认跳过）通过。隔离 macOS 节点实测六位设备码和六位密码的完整中继/P2P、错误设备密码拒绝、旧九位设备登记兼容、退出令牌撤销通过；追加四项生产后台测试验证自动登录恢复、网络错误保留凭据、手动断开不重试和意外断开三次重连。本机 release 合成1080p源、8帧平均：流畅720p编码3.28ms、解码含锐化1.58ms、JPEG约114KB；高清1080p编码4.85ms、解码含锐化5.18ms、JPEG约618KB，仅代表合成像素的本机处理与载荷，不代表真实桌面、公网延迟或视觉验收。系统凭据跨进程持久化、Windows/macOS 真实画面锐化观感、缩放点击与全屏操作仍需正常交互桌面手动验收；本次未启动或激活用户客户端。

2026-11-15 已重新构建支持六位设备码的 Linux x86_64 部署包，并从最终 tar.gz 在 Ubuntu 22.04 x86_64 隔离容器启动实际节点。十个现有控制账号登录、六位设备完整认证与传输、旧九位设备登记兼容、中继、P2P、错误密码拒绝、令牌撤销及四项后台账号恢复/重连测试均通过。原配置在构建前后和归档中的字节摘要完全一致，接入密钥仍与之前的 Windows 客户端包匹配。格式、严格 Clippy、默认测试通过；本次仅生成和验收部署文件，未更新公网节点。

Windows x64 客户端可在 macOS/Linux 交叉构建，入口位于 `client/src/platform/windows/package.py`，需要 Windows MSVC Rust target、cargo-xwin、LLVM/LLD、CMake、Ninja 和 NASM。可将 cargo-xwin、pefile 安装在项目的 `target/windows-tools` Python 虚拟环境中，避免修改全局 Python。调用示例：`python3.14 client/src/platform/windows/package.py --address 服务器IP:18100 --server-config dist/simple-remote-server-linux-x86_64/config/config.toml`。脚本只从服务端配置读取接入密钥，不把控制账号密码放入客户端，默认 `p2p = true`，输出 `dist/simple-remote-client-windows-amd64.zip` 及 SHA-256；已有不同配置时拒绝覆盖。Microsoft SDK 缓存位于 `target/xwin`，CRT 静态链接，软件渲染库及其完整许可随包分发。

使用 `target/windows-tools/bin/python client/src/platform/windows/check_package.py dist/simple-remote-client-windows-amd64.zip --address 服务器IP:18100 --server-config dist/simple-remote-server-linux-x86_64/config/config.toml`，可核验最终 ZIP 中的 PE 架构、GUI 子系统、管理员权限清单、品牌图标、动态依赖、P2P 配置、接入密钥、SwiftShader 与全部许可、CRC 和 SHA-256。该检查是制品静态校验，不能代替 Windows 真机上的窗口、屏幕采集、凭据库和桌面互控验收。

需要 Rust 1.96+ 和本平台系统构建工具。Windows 安装 Visual Studio C++ Build Tools、CMake、NASM并加入PATH；macOS 安装 Xcode Command Line Tools、CMake，Intel Mac另需NASM。SIMD JPEG从源码静态构建，无需用户额外安装JPEG运行库。

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build -p simple-remote-server --locked
cargo build -p simple-remote-core --example acceptance --locked
python -X utf8 scripts/acceptance.py --client-tests
python -X utf8 scripts/package.py
```

`dist` 生成当前平台客户端和服务端 ZIP。GitHub Actions 提供 Windows、macOS ARM64/Intel 构建流程；该流程需仓库推送或手动触发后才会执行，不能视为已通过。

连接诊断可运行 `cargo run -p simple-remote-core --example probe_connection -- 客户端配置路径`，分别检查 TCP 和服务接入认证，默认不登录或登记设备。需要核对指定控制账号时，显式使用 `客户端配置路径 节点IP:端口 --login 服务端配置路径 用户名` 作为探针参数；账号密码只从本地配置读取，并在登录成功后立即撤销本次测试令牌，不访问客户端系统凭据库、不登记设备或发起远控。握手阶段出现 EOF 时，应核对实际节点的 `auth_key`、服务进程和端口转发；账号尚未发送，不能将其认定为密码错误。macOS 修改配置后应从菜单栏选择“退出程序”再重新打开客户端，使新配置生效。

以下 Windows 原生窗口、托盘及失败信息是前序版本的验证记录，不能视为本次系统服务、锁屏、UAC 或 RDP 断开功能的真机验收。本次开发环境为 macOS；新增功能的 Windows 各版本交互验收仍待执行。

本机 Windows 已完成 workspace 构建、严格 Clippy、协议测试及真实节点进程认证/4 MiB 中继/本机 P2P 验证。公网跨 NAT、Windows 与 macOS 双机桌面互控和 macOS 权限流程需真机验收；未将源码支持表述为实机验证。

Windows release 客户端的原生窗口创建检查通过（实际创建 `Simple Remote` 窗口），客户端与服务端 ZIP 的 CRC 检查通过。此检查不代表真实远控画面与键鼠输入已验收。

最新 CPU 渲染版本已在当前 Windows 环境实际启动原生窗口，并通过关闭隐藏到托盘检查：进程保持存活，记录的根窗口 Win32 可见标志为 false。发行版 PE 中的 `requireAdministrator`、ICON 与 GROUP_ICON 资源已实际读取核验。

低延迟更新已通过密文篡改拒绝、视频方向堵塞时反向输入仍可传输及帧确认上限测试。生产控制端在独立 Linux 节点上的实际连接测试覆盖意外断开恰好三次重试和手动断开不重试。本机合成1080p的8次平均编码对比：旧JPEG约28.6ms，新SIMD约4.6ms，解码约3.8ms；仅代表该机器的编解码阶段，不代表公网端到端延迟。

账号恢复测试使用生产后台连接实际Linux节点，凭据库注入单条独立内存替身，验证登录后保存、结束再启动自动认证、主动退出清除、断网保留及明确账号错误清除。该测试不代替操作系统凭据跨进程持久化实测；当前自动环境的真实凭据测试仍返回下述Windows登录会话错误，正常桌面与Mac Keychain流程待验证。

当前自动执行环境的两项真实平台检查未通过：屏幕采集返回 xcap 无效句柄，Windows 屏幕 DC 后备返回 `StretchBltIsZero`；系统凭据库返回 `Windows ERROR_NO_SUCH_LOGON_SESSION`。客户端遇到凭据库错误会明确显示初始化失败，不把密码降级保存为明文。请在正常交互登录环境运行制品，再验证实际桌面互控。

这两项检查保留为需要真实桌面的显式测试，默认 CI 跳过：

```sh
cargo test -p simple-remote-client real_desktop_capture_without_injecting_input -- --ignored --nocapture
cargo test -p simple-remote-client system_credentials_and_history_persist_without_plaintext_passwords -- --ignored --nocapture
```
# simple-remote
# simple-remote
