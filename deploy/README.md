# Linux VPS deployment (manual)

These are hardened starting examples, not a complete unattended installer. The relay requires HTTPS termination and has no per-identity request rate limit. It does enforce a configurable active-file quota, bounded message queues, and concurrency limit, but keep it private/testing-only until rate limits and further operational safeguards are implemented.

## Prerequisites

- A supported Linux VPS, enough free disk for a 10 GiB file plus operating-system overhead, and a DNS hostname pointed at the VPS.
- A Rust Linux x86_64 release binary. After CI runs on main, download the private-chat-relay-linux-x86_64 artifact from that GitHub Actions run, or build on Linux with cargo build --release -p private-chat-relay.
- Caddy (or another HTTPS reverse proxy) configured to obtain/renew a public certificate for your domain.
- Rotate any server password that was previously pasted into a chat, issue, or log before deploying. Prefer SSH keys and disable password login when practical. Never commit credentials or put them in shell command history.

## Manual setup outline (Ubuntu/Debian)

1. Create a dedicated service account and directories:

       sudo useradd --system --home /var/lib/private-chat-relay --shell /usr/sbin/nologin private-chat-relay
       sudo install -d -o private-chat-relay -g private-chat-relay /var/lib/private-chat-relay
       sudo install -d -o root -g private-chat-relay -m 0750 /etc/private-chat-relay /opt/private-chat-relay

2. Install the downloaded binary as /opt/private-chat-relay/private-chat-relay and restrict it to root ownership.
3. Copy relay.env.example to /etc/private-chat-relay/relay.env; optionally set a random registration secret to restrict access, then chmod 0640 and chown root:private-chat-relay.
4. Install private-chat-relay.service to /etc/systemd/system/, then run systemctl daemon-reload and systemctl enable --now private-chat-relay. Check systemctl status and journalctl -u private-chat-relay without printing secrets.
5. Set RELAY_DOMAIN in Caddy's environment, adapt Caddyfile.example to your actual DNS hostname, validate the Caddy configuration, and reload Caddy. The relay remains bound to loopback; expose only HTTPS ports 443 (and 80 if needed for ACME).
6. From a separate network, test HTTPS /healthz and the mailbox enrollment flow. Confirm inbound firewall rules, disk capacity, backup/restore and expiry cleanup before inviting anyone.

This repository does not store or use VPS addresses, passwords, SSH keys, domain names or certificates. Do not deploy with credentials previously disclosed in chat; rotate them first.
## 升级与注册方式

先升级中继程序，再更新客户端。中继启动时自动创建成员表，保留原有数据库和信箱。新版客户端首次连接后会向服务器登记昵称、设备 ID 和公钥。旧版客户端不发送心跳，在升级前不会出现在目录中。

新部署默认开放注册。任何能访问中继的人都能注册、查看服务器成员、提交好友申请并使用存储空间。公网部署时请根据需要配置访问限制和速率限制。

- 要在原有部署上开放注册，请在 `/etc/private-chat-relay/relay.env` 中移除或注释 `RELAY_ENROLLMENT_TOKEN`，然后运行 `sudo systemctl restart private-chat-relay`。安装脚本会保留现有配置。
- 如要限制注册，请将该变量设为至少 32 字节的随机密钥并重启服务。新用户在连接页面展开「旧版或限制注册的服务器」后填写。此项不会吊销已经注册的设备。
- 开放注册不会取消信箱的读写凭证或好友核验。每台设备仍有独立身份。升级和切换注册方式时无需删除数据目录。
