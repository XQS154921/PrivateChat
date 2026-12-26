# Private Chat — Windows / Android

[中文技术交接与验收手册](docs/handover.md)

「白龙娘·圣诞来信」[圣诞白龙娘插画](apps/client/src/appearance/christmas.png)作者为 **ZipZipPipe**。感谢她的创作。

A self-hosted Rust relay and shared Rust client core for a Tauri 2 Windows/Android messenger. The client includes encrypted one-to-one messaging, incoming contact requests, local SQLite state, and targeted resumable encrypted file delivery. It is an early release, not independently audited or suitable for high-risk communications.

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

## Product constraints

- A device is its own identity; no phone/email registration and no history synchronization.
- Windows and Android clients share the same Rust client core.
- One-to-one text and targeted file/image delivery are implemented. Group chat/administration and group key management remain planned, not implemented.
- Adding one PC2 address card sends an encrypted contact request; the recipient can accept or ignore it. Wait for acceptance before sending messages or files. Earlier messages may be discarded. Adding a card or accepting a request trusts its initial public key without independent identity confirmation. Existing contacts, including previously unconfirmed ones, become active on upgrade.
- Messages and files remain encrypted. The relay records member display names, public device IDs, public keys and recent activity. Registered devices can list members and see approximate online status.
- Undelivered messages and file sessions expire seven days after creation. A message is deleted after its recipient acknowledges durable local receipt.
- Files go to explicitly selected device mailboxes. Each selected recipient can download only until that device acknowledges completion. The object is removed after all selected devices complete, or sooner if the sender deletes it.
- Files are chunked at 8 MiB, resumable by querying uploaded chunk status, with a hard 10 GiB object limit.
- Planned group limits at creation: 5 / 10 / 50 / 100 / 500 / 1,000 device identities. The relay does not implement group creation, QQ-like owner/admin/member management, membership, or MLS/key updates.

## Repository layout

- server/ — Axum HTTP relay, SQLite metadata, file chunk store and expiry cleanup.
- crates/client-core/ — shared Windows/Android Rust core for authenticated message envelopes, local SQLite/outbox, encrypted attachments, and resumable transfers.
- apps/client/ — Tauri 2 + React chat UI, contact management and native file workflow. See [apps/client/README.md](apps/client/README.md) for security limits and build steps.
- docs/architecture.md — architecture and threat model.
- docs/protocol-v1-proposal.md — implemented HTTP v1 contract and remaining client-side security work.
- deploy/ — systemd and Caddy examples for a Linux VPS.

## Run locally

Install stable Rust, then from this directory in PowerShell:

    $env:RELAY_BIND = "127.0.0.1:8080"
    $env:RELAY_DATA_DIR = "./data"
    cargo run -p private-chat-relay

Registration is open by default. Anyone able to register can view the member directory and use relay storage. Set `RELAY_ENROLLMENT_TOKEN` to a random secret of at least 32 bytes to restrict registration. Existing configured secrets still apply. Use HTTPS in production. [Deployment and upgrades](deploy/README.md).

Run checks:

    cargo fmt --all -- --check
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings

## Client development (Windows / Android)

The shared native client core handles contact key pinning, encrypted direct text, local persistence, and encrypted selected-recipient files. It does not yet implement group chat/key management, forward secrecy, notifications, or background transfers. Read the client security limitations before handling sensitive content.

Windows browser preview/development: from `apps/client`, run `npm ci`, `npm run build`, then `npx tauri dev`. Android project/build instructions are in the client README. Linux desktop client packaging is out of scope; the existing Linux relay deployment examples are separate.

## Windows installation

Download the `.exe` (NSIS) installer or `.msi` (MSI) from the [latest GitHub release](https://github.com/XQS154921/PrivateChat/releases/latest) and run it. The Windows packages are unsigned, so Windows may show a SmartScreen warning; verify the published SHA-256 checksums before installing. WebView2 is required (normally present on current Windows installations).

## Relay API overview

- POST /v1/mailboxes — enroll with X-Enrollment-Token only on restricted servers; returns mailbox ID plus separate read/write bearer tokens once.
- POST /v1/mailboxes/{id}/messages — send an opaque base64url envelope up to 256 KiB (write token); each mailbox queue is capped at 1,000 messages / 64 MiB.
- GET /v1/mailboxes/{id}/messages?after={sequence} — poll mailbox (read token).
- POST /v1/messages/{id}/ack — delete after durable receipt (read token).
- POST /v1/files — create a 1–10 GiB session with explicit recipient mailbox IDs (sender write token).
- GET /v1/files/{id}/status — report uploaded chunks and sender-only recipient completion states.
- PUT/GET /v1/files/{id}/chunks/{index} — upload idempotent 8 MiB chunks / download chunks for an authorized recipient.
- POST /v1/files/{id}/complete — recipient confirms complete local receipt; that recipient loses access. The object is removed after the last selected recipient completes.
- DELETE /v1/files/{id} — sender revokes outstanding access and deletes the stored object.
- GET /healthz — liveness check.

See the protocol document for payloads and authorization. WebSockets/push notifications are not implemented; this phase uses HTTPS polling.

## 手机和 Windows 新功能（main 分支）

- 「设置 → 服务器管理」可查看设备注册时间、最后在线时间，按昵称或 ID 搜索并移除设备。需要先升级中继并[设置管理密码](deploy/README.md#在手机或电脑上管理成员)。任何已连接的设备均可用该密码登录，无需指定设备。
- 长按文字消息（电脑可右键）可复制、引用、多选或仅在本机删除。自己的已发送文字还可撤回。撤回通过加密消息同步，要求对方升级并在中继保留期内收取。旧版客户端、已引用或复制的内容、导出文件和截图不受影响。
- 「设置 → 检查更新」由用户主动检查 GitHub 正式版。确认下载后核对文件大小和 SHA-256 值，再调用系统安装程序。Android 还会核对应用 ID、版本和签名，首次更新可能需授权安装。Windows 安装包当前没有 Authenticode 签名。首次使用这个功能需要先手动安装包含它的版本。
- 「设置 → AI 对话」默认关闭。填入兼容 OpenAI Chat Completions 的 HTTPS 接口地址及 API Key 后自动查询模型，支持手动填写模型。填写前请确认地址可信，Key 会发往这个地址。只有独立窗口内当前输入与最近 10 轮对话发送给该服务，不附带普通聊天、联系人、文件或设备身份，不经过聊天中继。服务商可能记录内容。Key 和 AI 对话只保留在运行内存中，关闭 AI 可清空，退出应用进程后需重新设置。

## Client features on main

- Use the chat menu to search all locally stored messages in the conversation, browse its files or export just that chat.
- Edit your display name and local avatar in Settings. Android notification controls are also available there. Notification delivery depends on the device allowing background work.

- Open Contacts to browse the server directory. Devices appear after their first successful heartbeat. Only add devices from trusted sources.
- Settings includes appearance, plugins, device details and the project link. Export saves an **unencrypted ZIP**. Extract it and open `index.html` locally. Choose a single conversation in Settings or from the chat menu. Only that conversation and its optional completed incoming files are included. It omits credentials and cannot restore an identity.

## Security and deployment status

Mailboxes use random 256-bit bearer tokens; only SHA-256 token hashes are stored. Clients use one-shot authenticated HPKE with manually pinned device keys and per-file authenticated chunk encryption. This protocol has not received an independent security audit and does not provide forward secrecy, key recovery/rotation, or group messaging. The client stores its private key, bearer tokens, contacts, messages and received files locally without app-layer encryption, per the stated preference. Protect the Windows/Android user profile and device; relay operators can still observe recipient IDs, sizes, timing, IP/network metadata and traffic patterns. Rate limiting, production backups/monitoring and deployment hardening are not implemented.

The relay limits active file reservation to 12 GiB by default (configurable with RELAY_MAX_STORAGE_GIB, minimum 10 GiB), and caps concurrent HTTP requests at eight. The relay has no TLS server; deploy behind an HTTPS reverse proxy. A London VPS cannot guarantee VPN-free reachability or millisecond delivery from mainland China. The public relay has no per-identity rate limiting, independent monitoring, or production backup plan; keep enrollment keys private and do not expose high-risk data.

## License

The project code is licensed under MIT.

「白龙娘·圣诞来信」中的插画由 **ZipZipPipe** 创作，相关权利归原权利人所有。项目的 MIT 许可证不涵盖该插画。如需使用、修改或分发插画，请向权利人确认授权。

The Christmas white dragon illustration by **ZipZipPipe** (`apps/client/src/appearance/christmas.png`) is excluded from the MIT license. Please check with the rights holder before reusing it.
