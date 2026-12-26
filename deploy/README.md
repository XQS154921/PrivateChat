# Private Chat 中继服务器

## 新服务器一键部署

适用于带 systemd 的 Debian / Ubuntu 专用服务器，支持 x86_64 与 ARM64。以 root 身份运行。需要独立公网 IPv4、可用的 80/443 端口和足够的编译及附件存储空间。请先在云安全组放行 TCP 80 和 443 入站。脚本不会修改云平台安全组。

```bash
apt-get update && apt-get install -y ca-certificates curl && f=$(mktemp) && curl -fsSL --retry 3 https://raw.githubusercontent.com/XQS154921/PrivateChat/main/deploy/install.sh -o "$f" && bash "$f"
```

- 安装依赖，从 main 分支编译中继，建立专用系统用户和 systemd 服务。中继只监听本机 127.0.0.1:8080。
- 通过 ipify 或 icanhazip 自动获取公网 IPv4。若出口地址与入口不同，请在命令末尾将 `bash "$f"` 换成 `RELAY_IP=你的公网IPv4 bash "$f"`，把占位文字替换为实际 IP。
- 使用 Caddy 申请和续期 HTTPS 证书。已启用 UFW 时放行 80 和 443。已有其他 Caddy 站点时停止安装，避免覆盖原站点。
- 等到输出 `Deployment complete. Relay URL: https://...` 后，将这个地址填入客户端。首次安装默认开放注册。脚本启动后请保留终端连接，编译时间随服务器性能而变化。

## 已安装服务器一键升级

适用于使用本项目安装脚本、默认目录和本机 8080 端口的服务器。使用旧脚本部署的服务器也选此命令。

```bash
apt-get update && apt-get install -y ca-certificates curl && f=$(mktemp) && curl -fsSL --retry 3 https://raw.githubusercontent.com/XQS154921/PrivateChat/main/deploy/install.sh -o "$f" && bash "$f" --upgrade
```

升级时先编译，再将旧程序、配置和 SQLite 一致性备份存到 `/opt/private-chat-relay/backup-*`，然后替换程序并重启。原有注册方式和 Caddy 配置保持不变。若新服务未通过本机健康检查，脚本会尝试恢复旧程序。备份不含附件目录，数据库不会自动回滚。需要完整备份时请另行备份数据目录。

## 在手机或电脑上管理成员

任何已连接这台中继的设备都可以在「设置 → 服务器管理」输入管理密码登录。无需指定设备 ID。普通注册不需要管理密码。未设置密码时管理接口关闭，旧版指定的管理员设备不再自动拥有权限。

在已部署的服务器上用 root 执行下面一行，升级中继并设置或重置管理密码。按提示输入两次密码（12 至 128 个字符，输入不回显）。不要把密码直接写进命令或聊天消息。

```bash
f=$(mktemp) && curl -fsSL --retry 3 https://raw.githubusercontent.com/XQS154921/PrivateChat/main/deploy/install.sh -o "$f" && bash "$f" --upgrade --admin-password
```

- 全新安装时，在一键部署命令最后追加 `--admin-password` 可同时设置密码。普通 `--upgrade` 保留现有密码。关闭管理功能时把上面的 `--upgrade --admin-password` 改为 `--upgrade off`。
- 中继配置文件只保存带随机盐的 Argon2id 哈希（`RELAY_ADMIN_PASSWORD_HASH`）。手动部署可以用程序的 `--hash-admin-password` 从标准输入管道读取密码，生成哈希后写入配置并重启。不要与注册密钥共用密码。
- 登录前请核对中继 HTTPS 地址。管理员密码只在登录时传给中继。客户端只在内存中保存临时凭据。退出管理、离开管理页或登录满 15 分钟后需要重新登录。修改密码并重启服务会使所有管理登录失效。多台设备可同时登录。登录接口限制每台设备每分钟 5 次、全服每分钟 30 次验证。

- 打开「设置 → 服务器管理」，可搜索昵称或 ID，查看注册时间和最后在线时间。没有发布资料的设备也会列出。每条记录对应一个设备，昵称可以重复。
- 移除会删除该设备的成员资料、收件箱和它上传的中继文件。只发给它的文件会清理，其他发送者的共享文件在还有收件人等待时保留。删除无法撤销，已有备份、本机聊天和其他设备已收到或排队的消息不会被远程清除。
- 不能移除当前管理设备。开放注册时，移除的用户仍可用新身份注册。需要限制新注册时使用单独的注册密钥。

## 验证与排查

查看本机中继状态，预期输出 `ok`。

```bash
curl -fsS http://127.0.0.1:8080/healthz
```

若本机正常但 HTTPS 未就绪，请核对公网 IP、云安全组及防火墙，再查看日志。

```bash
journalctl -u caddy -u private-chat-relay -n 60 --no-pager
```

## Manual deployment

The following steps are for manual installation on a server with a hostname. The relay requires HTTPS termination and has no per-identity request rate limit. It does enforce a configurable active-file quota, bounded message queues, and concurrency limit, but keep it private/testing-only until rate limits and further operational safeguards are implemented.

### Prerequisites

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
## 注册方式与客户端兼容性

先升级中继程序，再更新客户端。中继启动时自动创建成员表，保留原有数据库和信箱。新版客户端首次连接后会向服务器登记昵称、设备 ID 和公钥。旧版客户端不发送心跳，在升级前不会出现在目录中。

新部署默认开放注册。任何能访问中继的人都能注册、查看服务器成员、提交好友申请并使用存储空间。公网部署时请根据需要配置访问限制和速率限制。

- 要在原有部署上开放注册，请在 `/etc/private-chat-relay/relay.env` 中移除或注释 `RELAY_ENROLLMENT_TOKEN`，然后运行 `sudo systemctl restart private-chat-relay`。安装脚本会保留现有配置。
- 如要限制注册，请将该变量设为至少 32 字节的随机密钥并重启服务。新用户在连接页面展开「旧版或限制注册的服务器」后填写。此项不会吊销已经注册的设备。
- 开放注册不会取消信箱的读写凭证或好友申请。每台设备仍有独立身份。升级和切换注册方式时无需删除数据目录。
