# Private Chat — relay phase 1

A self-hosted Rust relay and shared-client-core scaffold for a planned Windows/Android private messenger. The relay is runnable; the end-to-end encrypted client and GUI are not implemented yet. Do not use it for real confidential conversations until clients encrypt content with an audited protocol.

## Confirmed product constraints

- A device is its own identity; no phone/email registration and no history synchronization.
- Windows and Android clients will share platform-neutral Rust primitives.
- One-to-one and group messages, text, images, and files are planned.
- Relay stores opaque encrypted message envelopes and file bytes only; it does not have decryption keys.
- Undelivered messages and file sessions expire seven days after creation. A message is deleted after its recipient acknowledges durable local receipt.
- Files go to explicitly selected device mailboxes. Each selected recipient can download only until that device acknowledges completion. The object is removed after all selected devices complete, or sooner if the sender deletes it.
- Files are chunked at 8 MiB, resumable by querying uploaded chunk status, with a hard 10 GiB object limit.
- Planned group limits at creation: 5 / 10 / 50 / 100 / 500 / 1,000 device identities. This relay does not yet implement group creation, QQ-like owner/admin/member management, membership, or MLS/key updates.

## Repository layout

- server/ — Axum HTTP relay, SQLite metadata, file chunk store and expiry cleanup.
- crates/client-core/ — platform-neutral file chunk and mailbox types, ready to grow into the Windows/Android shared core.
- docs/architecture.md — architecture and threat model.
- docs/protocol-v1-proposal.md — implemented HTTP v1 contract and remaining client-side security work.
- deploy/ — systemd and Caddy examples for a Linux VPS.

## Run locally

Install stable Rust, then from this directory in PowerShell:

    $bytes = New-Object byte[] 32
    [System.Security.Cryptography.RandomNumberGenerator]::Fill($bytes)
    $env:RELAY_ENROLLMENT_TOKEN = [Convert]::ToHexString($bytes)
    $env:RELAY_BIND = "127.0.0.1:8080"
    $env:RELAY_DATA_DIR = "./data"
    cargo run -p private-chat-relay

On Linux, generate a secret with openssl rand -hex 32. Enrollment tokens must be at least 32 bytes. Do not use a non-cryptographic random generator for deployment secrets. The listener defaults to loopback; keep it behind HTTPS in production.

Run checks:

    cargo fmt --all -- --check
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings

## Relay API overview

- POST /v1/mailboxes — enroll with X-Enrollment-Token; returns mailbox ID plus separate read/write bearer tokens once.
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

## Security and deployment status

Mailboxes use random 256-bit bearer tokens; only SHA-256 token hashes are stored. The relay stores ciphertext bytes but can observe mailbox IDs, selected recipient IDs, timing, sizes, IP/network metadata and traffic patterns. Chunk hashes protect transfer integrity, not confidentiality. Client-side end-to-end encryption is mandatory future work. Local client database encryption (not planned per your stated preference; protect the Windows/Android account instead), key recovery/revocation, contact QR codes, group administration, rate limiting, storage quotas, backups and production monitoring are not implemented.

The relay limits active file reservation to 12 GiB by default (configurable with RELAY_MAX_STORAGE_GIB, minimum 10 GiB), and caps concurrent HTTP requests at eight. The relay has no TLS server; deploy behind an HTTPS reverse proxy with a domain and certificate. A London VPS cannot guarantee VPN-free reachability or millisecond delivery from mainland China. No VPS has been contacted or modified as part of this code change.

## License

MIT
