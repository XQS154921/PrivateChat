# Private Chat

[![简体中文](docs/lang-zh-off.svg)](README.md) [![English](docs/lang-en-on.svg)](README.en.md)

A self-hosted Rust relay and shared Rust client core for a Tauri 2 Windows/Android messenger. The client includes encrypted direct messaging, text groups, incoming contact requests, local SQLite state, and targeted resumable encrypted file delivery. It is an early release, not independently audited or suitable for high-risk communications.

**[Download the latest release](https://github.com/XQS154921/PrivateChat/releases/latest)** · [Deployment](deploy/README.md) · [Themes](docs/themes.md) · [Plugins](docs/plugins.md)

## Installation and setup

Download the `.exe` (NSIS) installer or `.msi` (MSI) from the [latest GitHub release](https://github.com/XQS154921/PrivateChat/releases/latest) and run it. The Windows packages are unsigned, so Windows may show a SmartScreen warning; verify the published SHA-256 checksums before installing. WebView2 is required (normally present on current Windows installations).

For Android ARM64, install the signed APK. Verify the SHA-256 digest before installation. Set the relay URL on each device. Switching relay profiles does not migrate conversations.

## Chat and customization

- Search local messages, browse shared files, quote or copy messages and delete local copies. Recalling a sent text requires the other device to receive the request within the retention window. Copies, exports, quotes and screenshots remain.
- Photos go to the current contact. Other files support multiple recipients. The default Mint Bay skin and stardust bubbles are animated. Import or share custom packs. Peer styles are cached locally. Sharing a background photo requires an explicit action.
- Settings include profile, appearance, plugins, updates and notifications. Background delivery depends on OS permissions and HTTPS polling.
- Encrypted backups cover the current identity and optionally include messages and local attachments. Single-chat export creates an **unencrypted ZIP** with an HTML viewer and optional received files. It excludes credentials and cannot restore your identity.
- Server administrators can search and remove devices after configuring an admin password. Client updates verify size and SHA-256. Android also checks package ID, version and signature.
- Optional AI chat is disabled by default. Use a trusted HTTPS endpoint. It receives the API key, current input and up to ten previous exchanges from the AI window. Regular chats, contacts and attachments are excluded. The provider may log requests. The app keeps the key and AI history in process memory.
- Import a [sample plugin](examples/daily-note.json) from a JSON file or paste it into the plugin importer.

## Deploy a relay

Use a dedicated Debian or Ubuntu server with systemd, x86_64 or ARM64, a public IPv4 address and inbound TCP ports 80 and 443. Allow outbound access to GitHub, Rust and Caddy repositories. Review the [installer](deploy/install.sh) and run it as root on a fresh server. It builds the relay, sets up HTTPS and enables automatic startup. Enter the resulting relay URL in the client.

```bash
apt-get update && apt-get install -y ca-certificates curl && f=$(mktemp) && curl -fsSL --retry 3 https://raw.githubusercontent.com/XQS154921/PrivateChat/main/deploy/install.sh -o "$f" && bash "$f"
```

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

The native client core handles contact key pinning, local persistence, encrypted messages and resumable attachments. Review the security limits before using it.

Windows browser preview/development: from `apps/client`, run `npm ci`, `npm run build`, then `npx tauri dev`. Android project/build instructions are in the client README. Linux desktop client packaging is out of scope; the existing Linux relay deployment examples are separate.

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

## Security and deployment

Text groups support 3–16 devices on the same relay without requiring mutual contacts. Select at least two other devices when creating a group. Recipients can review the roster before accepting. All participants need a group-capable client. Each message is encrypted separately for every device on the fixed invitation list, including devices that have not accepted yet. Declining or disabling a group only affects the local device. Create a new group to exclude a device.

Mailboxes use random 256-bit bearer tokens; only SHA-256 token hashes are stored. Clients use one-shot authenticated HPKE with pinned device keys and per-file authenticated chunk encryption. This protocol has not received an independent security audit and does not provide forward secrecy, or key recovery/rotation. The client stores its private key, bearer tokens, contacts, messages and received files locally without app-layer encryption, per the stated preference. Protect the Windows/Android user profile and device; relay operators can still observe recipient IDs, sizes, timing, IP/network metadata and traffic patterns. Rate limiting, production backups/monitoring and deployment hardening are not implemented.

The relay reserves up to 12 GiB of active file storage by default. Set `RELAY_MAX_STORAGE_GIB` to adjust this limit (minimum 10 GiB). It handles up to eight concurrent HTTP requests. Deploy behind an HTTPS reverse proxy and configure monitoring, rate limits and backups.

## License

The MIT license covers the project code. Third-party illustrations are excluded.
