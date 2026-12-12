# Architecture and threat model

## Scope of this phase

This repository implements a self-hosted encrypted-blob relay. It does not yet implement Windows or Android user interfaces, contact QR codes, group membership, or client-side end-to-end encryption. The Rust client-core crate contains only neutral transfer primitives. Until audited client encryption is integrated and reviewed, sending actual private conversations through the relay is unsafe.

## Confirmed requirements

- Windows and Android clients, with a shared Rust core.
- Group membership caps selected at creation: 5, 10, 50, 100, 500, or 1,000 device identities; each device is counted separately, including the owner. QQ-like owner/admin/member management is planned for the client phase.
- Device-local identity; no email/phone signup and no history sync between devices.
- Text, image, and file messages; one-to-one and groups planned.
- Messages/files are intended to be encrypted on the sending device. Server stores only opaque ciphertext.
- Messages: acknowledge after durable client receipt, then delete; otherwise expire after seven days.
- Files: sender selects one or more recipient devices; each recipient acknowledges after complete verified receipt. A recipient loses access after its own acknowledgement. The shared server object is deleted after every selected recipient has acknowledged, or immediately when the sender deletes it. All sessions expire seven days after creation.
- File limit: 10 GiB; transfer uses 8 MiB chunks and missing-chunk status for resume.
- London single-node VPS; VPN-free use in mainland China is a goal to test, not a guarantee.

## Planned topology

    Windows app ─┐
                  ├─ shared Rust client core ─ HTTPS ─ Rust relay on user VPS
    Android app ─┘

The relay stores opaque envelopes in SQLite and opaque file chunks on disk. Contacts and local chat history belong in client storage. Per the user's preference, the planned local chat database will not be encrypted at rest; anyone with access to an unlocked device/profile may be able to read it. There is no message-body parser or decryption key in the relay.

## Identity and authorization

- An operator-held enrollment secret gates creation of device mailboxes; it is not an email/phone registration and is not shown to the relay as an account profile.
- A created device receives a random mailbox ID and independent 256-bit read and write bearer tokens. Only SHA-256 token hashes are stored. Secrets are returned once and must be saved by a client in the platform secure store.
- Read token: fetch mailbox/file status, download selected file chunks, and acknowledge receipt. Write token: send messages, create/upload files, and delete the sender's file.
- File create records an explicit allow-list of recipient mailbox IDs. Sender can inspect recipient completion, but a recipient cannot enumerate other recipients.
- Authorization is device-level. The relay does not verify a human-readable contact identity or device public-key binding yet.

## Data path and expiry

1. Client must encrypt message/file bytes before any relay request.
2. Message bytes are queued against a destination device mailbox and receive a fixed seven-day expiry.
3. Receiver polls, durably saves and verifies a message, then acknowledges it. Relay deletes the message immediately.
4. Sender creates a file session with declared ciphertext length and a selected recipient list. Session TTL begins at creation.
5. Sender uploads exact-size chunks. Each chunk is independently SHA-256 checked and safely written to disk; repeating an identical chunk is idempotent; a different body for an existing index conflicts.
6. Authorized recipients query upload status, download chunks, verify, decrypt, and durably save the reconstructed file locally before acknowledging completion. The server closes that device's access on acknowledgement.
7. Once all selected devices acknowledge, or the sender invokes delete, chunk bytes are removed. Cleanup also deletes expired data at process startup and at least once per minute.

## Threat model

Protected (once real clients encrypt correctly): relay disk/database readers and relay operators should not learn message/file plaintext. Bearer secrets are stored as hashes, not plaintext.

Not protected: IP addresses, timing, traffic sizes, sender/recipient mailbox IDs, file target list, availability, compromised endpoints, screen captures, or information a recipient copies elsewhere. Cloud provider and network operators may observe connections. The current relay does not hide group/file metadata. Logical deletion is not a promise of forensic erasure from SSD wear-leveling, filesystem snapshots or backups.

Not yet implemented: cryptographic client identity/key binding, audited one-to-one/group E2EE, group key rotation and removal, account/device recovery/revocation, local database encryption, rate limiting, abuse monitoring, backup/restore, WebSocket push, TLS termination, and production operational hardening. The relay does enforce a configurable 10 GiB–1 TiB active file reservation cap (12 GiB default), 1,000-message/64 MiB pending limit per mailbox, and eight concurrent requests; these are coarse resource safeguards, not rate limiting. Do not expose the current relay as a public service until rate and disk safeguards are added and deployment is reviewed.

## Performance notes

Rust is used for low-overhead server and shared logic, but language choice alone does not guarantee fast end-to-end delivery. Current server uses HTTPS polling (when deployed behind a TLS proxy), bounded message payloads and chunked streaming requests; large file use depends on client/server bandwidth, disk and routing. London-to-China latency and reachability must be measured on the target carriers. A single VPS has no failover.

## Deployment boundary

The server binds to loopback by default and has no built-in TLS. Use the provided systemd/Caddy examples with a DNS name, valid HTTPS certificate and a strong enrollment secret. No server login or deployment was performed while implementing this repository.