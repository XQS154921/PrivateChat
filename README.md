# Private Chat

[![简体中文](docs/lang-zh-on.svg)](README.md) [![English](docs/lang-en-off.svg)](README.en.md)

Private Chat 是一款支持自建中继的 Windows 和 Android 聊天应用。每台设备都有独立身份，无需手机号或邮箱。文字、图片和文件使用端到端加密。

**[下载最新正式版](https://github.com/XQS154921/PrivateChat/releases/latest)** · [部署中继](deploy/README.md) · [制作皮肤和气泡](docs/themes.md) · [插件开发](docs/plugins.md)

> 项目尚未经过独立安全审计，不适合高风险通信。请保护好设备和备份密码。

## 安装和连接

1. Windows x64 请选择 EXE 或 MSI 安装包，需要 WebView2。安装包未使用数字签名，系统可能提示风险。Android ARM64 请选择带正式签名的 APK。安装前可用发行页的 `SHA256SUMS.txt` 核对文件。
2. 填写自己的中继地址。每个身份使用独立的本地数据库，切换服务器不会自动迁移聊天记录。
3. 从可信渠道获取对方的 PC2 地址卡，发送联系人请求，等待对方接受后再发消息。首次添加或接受时直接信任地址卡中的公钥，此后固定该公钥。升级后已有联系人会启用，包括先前未确认的联系人。

## 聊天与个性化

- 支持一对一聊天、搜索本地记录、查看会话文件和图片预览。图片发给当前联系人，普通文件可以多选收件人。暂不支持多设备历史同步。
- 文字群聊支持 3 至 16 台设备。点击「建群」，从同一中继选择至少两位成员，无需互加好友。成员在「申请与邀请」中查看名单并加入，需使用支持群聊的客户端。
- 群名单在创建时固定。客户端向名单上的每台设备分别加密投递，包括尚未接受邀请的设备。忽略邀请或停止接收仅在本机生效。需要移除成员时，请按新名单另建群聊。
- 默认使用「薄荷海湾」动态皮肤和「星屑浮光」气泡。可导入、分享外观包。对方的样式会在本机缓存，自选背景照片需要主动分享。
- 设置中可以修改昵称、头像和通知。后台收信使用定期查询，系统限制后台运行时可能延迟通知。
- 「设置 → 数据」可创建当前身份的加密备份，可选聊天记录和本机附件。单个会话导出的 ZIP **未经加密**，解压后可打开 `index.html` 查看，可选已接收完成的文件，不含凭据，无法恢复身份。
- 「设置 → 服务器管理」可查看设备注册时间、最后在线时间，按昵称或 ID 搜索并移除设备。需要先升级中继并[设置管理密码](deploy/README.md#在手机或电脑上管理成员)。任何已连接的设备均可用该密码登录，无需指定设备。
- 长按文字消息（电脑可右键）可复制、引用、多选或仅在本机删除。自己的已发送文字还可撤回。撤回通过加密消息同步，要求对方升级并在中继保留期内收取。旧版客户端、已引用或复制的内容、导出文件和截图不受影响。
- 「设置 → 检查更新」由用户主动检查 GitHub 正式版。确认下载后核对文件大小和 SHA-256 值，再调用系统安装程序。Android 还会核对应用 ID、版本和签名，首次更新可能需授权安装。Windows 安装包当前没有 Authenticode 签名。首次使用这个功能需要先手动安装包含它的版本。
- 「设置 → AI 对话」默认关闭。填入兼容 OpenAI Chat Completions 的 HTTPS 接口地址及 API Key 后自动查询模型，支持手动填写模型。填写前请确认地址可信，Key 会发往这个地址。只有独立窗口内当前输入与最近 10 轮对话发送给该服务，不附带普通聊天、联系人、文件或设备身份，不经过聊天中继。服务商可能记录内容。Key 和 AI 对话只保留在运行内存中，关闭 AI 可清空，退出应用进程后需重新设置。

## 一键部署聊天服务器

使用带 systemd 的 Debian 或 Ubuntu 专用服务器，支持 x86_64 和 ARM64。以 **root** 登录，确保有独立公网 IPv4，云安全组允许 TCP 80、443 入站。服务器需要能访问 GitHub、Rust 软件源和 Caddy 软件源。没有预装 curl、Git、Rust 或 Caddy 也可以使用。

全新服务器复制下面这一行执行。脚本会自动识别公网 IPv4，编译中继，配置 HTTPS 证书和开机启动。首次编译可能需要十几分钟。成功后，将末尾的 `Relay URL` 填入客户端。

```bash
apt-get update && apt-get install -y ca-certificates curl && f=$(mktemp) && curl -fsSL --retry 3 https://raw.githubusercontent.com/XQS154921/PrivateChat/main/deploy/install.sh -o "$f" && bash "$f"
```

默认开放注册，能访问中继的人都能注册并查看服务器成员。请按需限制访问。[部署说明、升级命令与注册设置](deploy/README.md) · [查看安装脚本](deploy/install.sh)

## 插件开发

[中文插件格式与导入指南](docs/plugins.md) · [下载可导入的 JSON 示例](examples/daily-note.json)

在「插件 → 导入插件」里选择 JSON 文件，或直接粘贴内容。支持快捷回复、时间戳和选中文字处理。

## 数据和安全边界

- 注册设备可查看成员昵称、公开设备标识及大致在线状态。中继还保存公钥和最近活动信息。邮箱使用独立的 256 位随机读写令牌，中继仅保存令牌摘要。
- 消息使用经过身份验证的 HPKE，文件分块加密并验证。暂不支持前向保密和密钥轮换。设备上的密钥、令牌、联系人、聊天记录和接收文件没有额外的应用层静态加密。
- 中继收到持久化确认后删除消息。未投递消息和文件会话七天后过期。每个文件最大 10 GiB，按 8 MiB 分块，支持断点续传。收件设备完成确认后失去下载权限，全部确认后中继清理文件，发送者也可提前撤销。
- 中继默认允许预留 12 GiB 文件空间，可通过 `RELAY_MAX_STORAGE_GIB` 调整，最低 10 GiB。并发请求上限为 8。中继自身不提供 TLS，生产环境需通过 HTTPS 反向代理访问。请自行配置监控、限流和备份。

## 本地开发

安装稳定版 Rust，在项目根目录用 PowerShell 启动本地中继。

    $env:RELAY_BIND = "127.0.0.1:8080"
    $env:RELAY_DATA_DIR = "./data"
    cargo run -p private-chat-relay

默认允许注册。可将 `RELAY_ENROLLMENT_TOKEN` 设置为至少 32 字节的随机密钥来限制注册。运行以下命令检查代码。

    cargo fmt --all -- --check
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings

客户端位于 `apps/client`，使用 Tauri 2 和 React。进入该目录，依次运行 `npm ci`、`npm run build`、`npx tauri dev`。两端共用 `crates/client-core`，中继代码位于 `server`。

[客户端构建](apps/client/README.md) · [系统架构](docs/architecture.md) · [中继接口协议](docs/protocol-v1-proposal.md)

## 许可证

项目代码采用 MIT 许可证。第三方插画不在此许可范围内。
