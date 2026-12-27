# Private Chat 技术交接

## 1. 先确认拿到的版本

v0.1.13 以 806d8dd（v0.1.8）为基线。使用对应发行标签核实源码，先运行以下命令确认工作区状态。不要直接清理工作区。

~~~powershell
git log -1 --oneline
git status --short --untracked-files=all
git diff --stat
~~~

本地交付目录 target/preview-018 包含 Windows x64 免安装版和 NSIS 安装包、Android ARM64 预览 APK、主题样例与 SHA256SUMS.txt。可用 Get-FileHash 核对文件。旧的根目录交接笔记涉及运维信息，仅供内部查阅。其中的历史测试数字和发布记录只适用于对应版本。

| 构建 | 数据与升级注意事项 |
| --- | --- |
| Windows 预览 | 仍标为 0.1.8，两种 EXE 都未签名。免安装版与现有安装共用本机数据，建议用独立 Windows 测试账户 |
| Android 预览 | app.privatechat.client.preview，0.1.8-preview，versionCode 1008。可与正式版并存，需要重新配置服务器和身份 |
| Android 正式 | app.privatechat.client。v0.1.8 更换了签名，与 v0.1.7 及更早版本不能直接覆盖安装。卸载会丢失本机身份和记录 |

正式版以发布页的版本号、签名和 SHA-256 为准。target/preview-profiles、preview-018 和 preview-stars 是此前的本地预览，不能代替正式版。

### 换服务器或换手机

1. **换一台空白中继**。先在设置中选择“备份当前身份”，将 .pcbak 存到设备之外。选择“添加服务器”，填写新地址并创建独立身份。旧身份仍在本机，点“切换”可返回。每次只有当前身份收信，需在新中继重新添加联系人。切换会重载界面，请先处理未发送的草稿。
2. **原服务搬到新主机**。要保留原有信箱，请保留 HTTPS 域名，停写后将旧中继的数据目录、附件、配置和证书部署到新主机，核对权限与可用空间。切换 DNS 后验证 /healthz、原信箱和附件收发。避免同时向新旧两台写入。仅客户端备份不能重建中继。
3. **换手机或重装系统**。为每个身份分别备份，密码至少 10 个字符。关闭旧设备上的收信服务，使用新设备设置里的“从备份还原”。恢复到独立目录，成功后自动切换。密码错误或文件截断不会覆盖当前身份。确认联系人、历史和文件可读后再处理旧设备。不要同时运行同一身份的两份副本。

备份默认包含当前身份的 SQLite 快照、所有本机会话、本机收发附件与分块、图片预览、置顶、备注和外观。关闭“包含本机附件”会移除原文件与缩略图，保留聊天文字及文件信息。关闭“聊天记录”也会关闭附件备份，仅转移身份、联系人及偏好。筛选作用于临时快照，原库保持不变。云端尚未下载的原文件、内存草稿、其他身份、插件、AI 服务凭据、系统权限及服务器管理配置不在范围内。备份中有私钥和信箱令牌，仅导入自己创建的可信文件。密码不能找回。管理多个身份时，外观仍是设备全局偏好。

对应实现位于 crates/client-core/src/client/profiles.rs 和 backup.rs，原库保留在根目录，新资料放在 profiles/&lt;UUID&gt;，active-profile 原子更新当前选择。通过 VACUUM INTO 生成快照，预留额外磁盘空间。PCBACK01 使用 Argon2id 和 XChaCha20-Poly1305 STREAM，按块认证，结束帧也必须通过认证。格式尚未独立审计。Tauri 文件对话框在 portable.rs，设置入口为 ProfileManager.tsx。

## 2. 从零启动

准备 Git、Rustup（仓库固定 Rust 1.100.1）、Node.js 22 与 npm。Windows 需 MSVC C++ 构建工具、Windows SDK 和 WebView2。以下两个 PowerShell 窗口都从仓库根目录开始。

**窗口一，启动仅本机可用的测试中继**

~~~powershell
$env:RELAY_BIND = '127.0.0.1:8080'
$env:RELAY_DATA_DIR = './data'
cargo run -p private-chat-relay
~~~

**窗口二，检查服务并启动原生客户端**

~~~powershell
Invoke-RestMethod http://127.0.0.1:8080/healthz
Set-Location apps/client
npm.cmd ci
npm.cmd run tauri -- dev
~~~

只调样式可改用 npm.cmd run dev，打开 http://127.0.0.1:1420，浏览器使用演示数据。实际收发、文件选择和持久化必须用原生端复测。手机上的 127.0.0.1 指向手机自身，双端联调请配置两端均可达的 HTTPS 测试中继。首次注册使用两个独立身份，接受联系人请求后再发正文。

## 3. 按故障定位代码

| 层次 | 入口和职责 |
| --- | --- |
| React 界面 | apps/client/src/App.tsx 管理页面状态。InboxSidebar.tsx、Conversation.tsx、MessageComposer.tsx 分别处理会话列表、消息区和输入。api.ts 对接原生端，demo.ts 提供浏览器演示 |
| 外观 | apps/client/src/appearance/ 下的 themes.ts、themes.css 定义主题和动效，AppearancePanel.tsx、ThemePicker.tsx 提供编辑和选择，preferences.ts 读写 localStorage |
| 原生桥接 | apps/client/src-tauri/src/lib.rs 注册 Tauri 命令并定位应用数据。updates.rs 处理更新，android_inbox.rs 处理 Android 收件相关逻辑 |
| 共用核心 | crates/client-core/src/client/ 下的 mod.rs 管理身份、联系人和数据库，schema.sql 定义表，messages.rs 管理消息与重试，files.rs 管理附件，export.rs 导出历史。上一级 crypto.rs 和 relay.rs 分别负责加密与网络请求 |
| 中继 | server/src/main.rs、lib.rs 负责启动与路由。mailboxes.rs 管理信箱，members.rs 管理成员，files.rs 管理分块，admin.rs 和 admin_auth.rs 处理管理接口 |

**消息路径**　界面经 Tauri 调用 Rust 核心，消息进入本地发件队列并加密投递。中继保存密文，接收端轮询、验证并持久化后确认。确认失败可重试，重复消息应去重。中继确认不能当作对方已读。排查丢信时依次检查联系人状态、发件队列、中继可达性和接收端入库。

**联系人信任变化**　本次移除手动安全码界面和强制验证门槛，已接受且未删除的联系人可收发，包括旧库未验证联系人。公钥绑定与端到端加密仍在。用户失去了通过原安全码独立核实首次身份的方式。陌生人的普通消息可能在接受请求前被丢弃，需要发送方重发。回归时覆盖旧库升级、删除后保留历史、重新添加和公钥异常场景。

**文件与存储**　附件分块加密，接收端校验并落盘后确认。消息队列和文件会话有七天期限，中继不能作为聊天备份。客户端使用 Tauri app_local_data_dir 下的 private-chat.sqlite，本地数据库和历史 ZIP 均为明文。停客户端后备份整个数据目录，保护好身份和令牌。导出 ZIP 仅供阅读，不能恢复账号。项目尚未独立审计，暂不支持群密钥管理和前向保密。

**皮肤和气泡**　见 [装扮包开发说明](themes.md#装扮包)。设置按常用、通知、服务器、数据和关于分组。常用页提供独立的皮肤、气泡和聊天背景入口。

**主题扩展**　先导入 [月光样例](../examples/moonlight.theme.json)，在设置中修改并导出，再按 [主题格式](themes.md) 制作自己的 JSON。测试刷新后持久化、无效输入、窄屏可读性和系统减少动态效果选项。清除 WebView 存储前先导出自定义主题。

### 本轮新增行为与排查

首次启动默认使用“星河列车”，动效开启。已有主题、经典外观和关闭动效的偏好保留，系统减少动画选项仍优先。

通过图片模式发送时，pictures.rs 对可解码且不超过 32 MiB 的图片生成本地预览，再尝试按长边 320、192、96 像素压缩，取首个不超过 12 KiB 的 JPEG。可选 thumbnail 字段使用 Base64，随附件描述一起端到端加密，旧描述缺少字段也能读取。发送方仍需先上传原图，接收方收到描述后即可查看缩略图，点“下载原图”才开始传输。旧消息、旧发送端、文件模式、超限或解码失败时沿用原流程。缩略图不能代替原图校验。参考 [Telegram 的内嵌缩略图设计](https://core.telegram.org/api/files)。

| 平台 | 收信机制 | 验收与常见问题 |
| --- | --- | --- |
| Android | Android 工程的 BackgroundServices.kt 保持前台服务，InboxAlerts.kt 处理原生轮询和通知，android_inbox.rs 连接共用核心。划掉最近任务时重新安排轮询，系统定时任务兜底 | 允许通知和后台运行后划掉应用，另一端发送两条消息，检查常驻状态、新消息提示音、振动及点击返回。检查“聊天消息”渠道，已有渠道须手动调整。系统省电、勿扰或强行停止会影响送达 |
| Windows | windows_inbox.rs 管理托盘与最小化或隐藏后的轮询。默认关闭到托盘，偏好保存在应用本地目录的 close-to-tray 文件 | 安装版启动后分别测试最小化、关闭到托盘、左键恢复、右键退出。退出后应停止收信。检查 Windows 系统通知和勿扰设置。免安装版可能缺少系统通知需要的快捷方式注册 |

通知只显示未读数量。Android 的系统通知渠道建好后，用户对声音及振动的设置优先，见 [Android 官方说明](https://developer.android.com/develop/ui/compose/notifications/channels)。两端均依靠本机进程和网络，不保证进程被强停后即时送达。

Android 后台收信服务和兜底任务运行于 :inbox 进程。界面可见时使用文件锁协调轮询。部分系统的自动管理会在划掉任务时强停应用。进入“设置 → 后台运行权限”，按系统提供的选项允许自启动和后台活动，重新打开一次应用。用 adb shell dumpsys package app.privatechat.client.preview 检查 stopped=false，再核对活动服务和通知。4110 为常驻通知，4101 是新消息提醒。若升级后仍沿用旧静音渠道，可在设置中选择“启用铃声和振动并测试”。15 秒后收信进程会发出编号 4112 的本机提醒。它用于验证通知路径，不能证明中继投递成功。

看图操作支持指针定位滚轮缩放、放大后按住拖动、双击放大或复位。适应窗口时水平拖动或触控板左右滑动可切换当前已载入的图片，键盘支持左右方向键、加减和 0。

## 4. 验证、打包与发布

从仓库根目录执行。根工作区和 Tauri 客户端需分别检查。

~~~powershell
cargo fmt --all -- --check
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --manifest-path apps/client/src-tauri/Cargo.toml --lib
cargo fmt --manifest-path apps/client/src-tauri/Cargo.toml -- --check
Set-Location apps/client
npm.cmd ci
npm.cmd run build
npm.cmd run tauri -- build --bundles nsis --ci
~~~

Windows 默认输出在 apps/client/src-tauri/target/release/ 和其 bundle/nsis/。Android 按 [客户端说明](../apps/client/README.md) 配置 SDK、JAVA_HOME、ANDROID_HOME 和 NDK_HOME。[CI](../.github/workflows/ci.yml) 使用 JDK 17、Android 36、Build Tools 36.0.0、NDK 27.3.13750724。在 apps/client 下执行以下命令。

~~~powershell
rustup target add aarch64-linux-android
npm.cmd run tauri -- android build --apk --target aarch64 --ci
~~~

在 src-tauri/gen/android/app/build/outputs/apk/ 下查找 APK。仓库默认构建使用正式包名。本次预览另用了本机专用 Gradle 初始化脚本，为 release 添加 .preview 和 -preview 后缀。复现时使用独立 GRADLE_USER_HOME 并加载该脚本。正式构建必须使用干净的 Gradle 环境，核验包名、版本号和签名证书。

**签名交接**　本地副本的 signing-local/ 只供密钥保管人使用，禁止提交或随源码公开。release/ 内有正式 PKCS#12、公开证书和 SHA-256 指纹。privatechat-release.pass.dpapi 是 Windows CurrentUser 保护的原始密码文件字节，限原账户环境用 ProtectedData.Unprotect 解密，熵参数为 null。preview/ 中的 preview.dpapi 使用 PowerShell ConvertFrom-SecureString 格式，配套 preview.p12。两套密钥不可混用。跨机交接前由原保管人通过独立密码管理渠道移交口令，新保管人验证可打开密钥并核对证书后再切换。不要把密码打印到日志或写入命令行。

发布前先对齐 APK，再签名，最后用 Android Build Tools 检查。把下方路径换成实际的已签名 APK。

~~~powershell
$apk = 'app-signed.apk'
apksigner.bat verify --verbose --print-certs $apk
zipalign.exe -c -P 16 -v 4 $apk
Get-FileHash -Algorithm SHA256 $apk
~~~

发布前同步检查 npm、Cargo、Tauri 和 Android 版本字段，确认版本高于已发布版本。检查 [发行工作流](../.github/workflows/release.yml)，推送 v*.*.* 标签会触发工作流。仅发布已核对的产物和校验值。

## 5. 中继运维和回滚

- 参阅 [部署手册](../deploy/README.md)。默认配置文件为 /etc/private-chat-relay/relay.env，数据目录为 /var/lib/private-chat-relay。RELAY_BIND 配置监听地址，RELAY_MAX_STORAGE_GIB 控制容量。生产入口通过 Caddy 提供 HTTPS。
- 不设置 RELAY_ENROLLMENT_TOKEN 时开放注册，注册者可查看成员目录。如需邀请制，设置至少 32 字节的随机密钥。此项与客户端安全码功能独立。RELAY_ADMIN_PASSWORD_HASH 仅放 Argon2id 哈希。
- 故障时先查本机健康检查，再测公网 HTTPS。仅外部失败时查 DNS、证书与反向代理。健康检查正常但注册失败时核对邀请配置。附件中断时核对磁盘、限额和会话期限。

~~~bash
systemctl status private-chat-relay --no-pager
journalctl -u private-chat-relay -n 100 --no-pager
curl -fsS http://127.0.0.1:8080/healthz
df -h /var/lib/private-chat-relay
~~~

升级前安排停机或一致性快照，保存旧二进制、配置、SQLite 及附件目录。先在隔离环境验证恢复。升级后检查健康、注册和双向收发。回滚前确认旧程序能读取当前数据库，必要时恢复同一时间点的数据并评估快照后新增消息损失。不要用卸载客户端解决数据库兼容问题。

## 6. 接手验收清单

已完成浏览器多尺寸演示、主题导入导出、工作区 34 项测试、客户端 7 项测试（跳过需联网下载的更新测试）、前端构建、Windows 和 Android 打包、预览 APK 签名与对齐校验。尚未完成本轮原生双端实机验收。建议按以下顺序记录设备、构建哈希、实际结果和失败日志。

- [ ] 在副本重跑第 4 节检查，确认未跟踪的主题资源也已纳入后续提交。
- [ ] Windows 和 Android 预览版分别注册，互加联系人，无安全码步骤即可双向通信。离线后重新连接，核对消息无重复。
- [ ] 测试置顶、草稿、未读筛选、Ctrl+K 搜索、手机返回与软键盘遮挡。切换动态主题并重启。
- [ ] 中断附件传输后恢复，对比两端文件 SHA-256。验证删除联系人保留历史。
- [ ] 使用可丢弃的测试数据验证旧版本升级。正式 APK 必须与已发布 v0.1.8 的签名指纹一致。

进一步阅读 [架构与威胁模型](architecture.md)、[协议说明](protocol-v1-proposal.md) 和 [插件开发](plugins.md)。

## 客户端验收补充

- 使用同一中继下三台未互加好友的设备建群。确认受邀者可以检查名单、接受或忽略，加入后能看到发言人和未读数，私聊权限保持独立。建群时含 3 至 16 台设备，所有受邀设备都在投递范围内。停止接收仅在本机生效。群文字撤回尚未实现。
- 群邀请带完整名单，后续消息仅引用群标识。每台设备沿用原有加密通道，按收件人分别投递。核对本机已保存的联系人公钥和中继目录。注意未加好友的成员初次身份依赖中继目录。升级客户端即可使用，无需中继改动。
- 新通知默认显示最新消息摘要。安卓默认允许锁屏显示，系统限制优先。测试关闭两个开关后新通知的详情和未读计数，确认换身份后各自配置独立。
- 自动更新默认优先 GitHub，失败时尝试第三方镜像。安卓允许镜像提供版本信息，安装前由原生代码检查应用 ID、签名和递增版本号。Windows 只从 GitHub 获取版本及摘要。手动选择 GitHub 可禁用镜像。检查线路切换、断网和损坏包拒绝安装。
- 清空偏好的测试环境应显示薄荷海湾、星屑浮光和星河列车。已有外观设置保留。

### 群成员与附件

1. 使用四个独立身份，前三个建群。测试群主邀请、普通成员申请、同意与忽略申请、确认移除和重新邀请。第四个身份加入时不应收到之前的历史记录。
2. 群标识保留建群时的值。名单由群主设备更新，客户端检查发件人、设备身份和版本顺序。检查 room_updates 待投递数量、群主离线重试以及移除后的再邀请。各设备收到更新后才会停止向旧成员投递。旧版或错过中继保留期的设备可能保留旧名单，不能依赖此操作远程收回内容。
3. 群文件使用一份密文和独立的收件人投递信息。验证成员能查看图片缩略图、下载原图和普通文件。变更名单时旧队列停止投递。完整备份包含本地附件，排除历史时一并排除待同步的群内容。
4. 在设置的关于页面模拟下载、换源、校验和安装。进度由原生下载流通过 Tauri Channel 报告，网络中断时检查续传字节和线路是否一致。
