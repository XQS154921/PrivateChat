# Architecture and threat model

## Scope and status

The Windows and Android client shares one Rust core for identity, SQLite state, cryptographic envelopes, file staging and relay HTTP. The interface is React/TypeScript in a Tauri 2 WebView. Linux desktop client, group chat, deployment, push notifications and production hardening are out of scope for this phase.

### Implemented

- Standalone device mailbox enrollment and public PC2 address cards.
- Manual safety-code verification and pinned one-to-one public keys.
- One-shot authenticated HPKE text envelopes; local durable receive/de-duplication before relay ACK; seven-day queued-message expiry.
- SQLite-only device-local contacts, cursor, messages and file-task state. Retryable local text outbox.
- Authenticated chunked file/image encryption, multi-device explicit recipients, resumable transfers, durable receive, per-device completion and sender revocation.
- Responsive Windows/Android client interface and desktop browser mock preview.

### Not implemented

Group conversations or group membership/key updates; Double Ratchet/MLS or forward secrecy; key rotation, account recovery and cross-device sync; read/delivery receipts; notifications/background transfers; an independent security audit; physical Android phone/emulator testing; production signing/deployment. The app has not been tested from mainland China and does not promise reachability or a millisecond delivery SLA.

## Product constraints

- Each installation is an independent device identity; no phone/email signup and no history synchronization.
- Messages and file metadata/content are encrypted by the client. The relay stores member names, public keys, device IDs and last heartbeat alongside opaque envelopes and encrypted file chunks. It observes IDs, recipient selection, timing, sizes and network metadata.
- Message queues and file sessions expire seven days after relay acceptance/creation. A message is acknowledged after durable local handling. Each file recipient acknowledges after authenticated local storage; the shared object is deleted when all selected recipients complete or the sender revokes it.
- Files use 8 MiB chunks, resume from durable chunk boundaries, and are limited to 10 GiB each. Group-size choices 5/10/50/100/500/1000 are a future group-chat requirement; they are not a functioning group feature.
- A user's London VPS is the configured deployment target, not contacted or changed by this implementation. Mainland China VPN-free reachability and latency must be tested on real carriers.

## Data flow

    Windows Tauri ─┐
                    ├─ shared Rust client core ─ HTTPS polling ─ self-hosted relay
    Android Tauri ──┘

The relay uses SQLite for mailbox metadata/ciphertext queues and disk for encrypted file chunks. On each client, SQLite is under the OS application-private directory and is intentionally plaintext at rest. Account row includes the identity secret and bearer tokens. Contacts, verification status, local plaintext message history and file descriptors are local-only. The client also keeps reduced previews of newly sent images locally. Chat exports contain one selected conversation and optionally its downloaded attachments. No private signing key or file key is included in the address card or relay request metadata.

## Device identity and verification

1. Enrollment returns a random mailbox UUID and distinct random 256-bit read/write bearer tokens. The client generates an X25519 identity key locally. An optional enrollment token is used transiently and is not persisted.
2. A PC2 card is URL-safe Base64 JSON with versioned relay origin, public mailbox UUID, device public key and display name. It contains no bearer credentials or secret key. A relay-origin mismatch and a public-key change for an existing mailbox are rejected.
3. Both users compare the same 128-bit-derived, eight-group safety code through another trusted channel. Only an explicit local confirmation pins the key and unlocks sending. This manual check is essential; a copied card by itself is not trust verification.
4. HPKE auth-mode uses X25519/HKDF-SHA256/ChaCha20-Poly1305. Associated context binds protocol version, both device IDs and keys, and relay origin. Sender identity is authenticated against the pinned contact key.
5. This is a static-key, one-shot message design, **not** Double Ratchet: it does not provide forward secrecy or post-compromise recovery. Device key replacement requires a manual, out-of-band rebuild/reverification and is not yet supported. No independent cryptographic audit has been done.

## Message receive and expiry

1. A visible app polls the mailbox frequently after receiving messages and gradually backs off to a 12-second interval while idle. Returning to the app or regaining connectivity triggers an immediate poll. A local sequence cursor and each returned opaque packet are committed transactionally before the cursor advances.
2. Envelopes from a known, manually verified public key are authenticated/decrypted. Message UUIDs are unique per sender to discard relay redelivery. Unknown contacts remain as encrypted local pending packets until verification or the relay's seven-day expiry.
3. The plaintext conversation row (or encrypted pending packet) is durably committed in SQLite before the local client calls relay ACK. A failed ACK is retried; an already accepted duplicate is idempotently ignored. No ACK means the relay retains the packet until seven days.
4. Outgoing text has a bounded local queue. A timeout may be retried using the same message UUID; the receiver de-duplicates it. The client never tries to relay an outgoing item after its seven-day deadline. Local history is not automatically synchronized or deleted.

## File flow

1. The client accepts a native file handle, streams the source through XChaCha20-Poly1305 with a fresh random per-file key and independent per-chunk nonces, and writes an encrypted app-private spool. Each 8 MiB chunk is authenticated; a plaintext SHA-256 digest is included in the encrypted descriptor. Only the descriptor name, file key, digest and per-chunk tags are transmitted inside the recipient-authenticated envelope.
2. The relay session separately receives declared encrypted size and selected mailbox IDs. It sees size, recipients and traffic metadata, not the filename, file key or plaintext. Only one ciphertext object is uploaded for multiple selected recipients.
3. Upload status and idempotent chunk hashes enable resuming interrupted uploads. The sender dispatches each verified recipient a separate HPKE envelope only after upload completes. A failed send is retried without re-uploading stored chunks.
4. A recipient downloads into a local partial file, verifies each AEAD tag before writing plaintext and checks the complete plaintext digest. The file is atomically renamed/published only after all checks pass. The client then marks the per-device download complete; a stable local saved copy allows an idempotent completion retry.
5. The shared server object is removed after all selected recipients finish or the sender revokes it; uncompleted server sessions expire seven days after creation. Revocation cannot erase already saved plaintext. Transfer currently runs only while the app is open. Local download files are intentionally unencrypted at rest.

## Threat model

**Intended protection:** from a passive relay operator/disk reader, message body and file contents/name/key are protected by client-side cryptography, assuming keys and endpoints are honest. HTTPS also protects bearer credentials in transit to the relay.

**Visible to relay/network:** source IP, timing, message and encrypted-file sizes, mailbox IDs, recipient selection, connection metadata, traffic pattern and relay availability. The relay can drop/delay/reorder/duplicate traffic; AEAD and replay IDs protect content authenticity/de-duplication, not availability.

**Not protected:** a compromised/unlocked client, malware, screenshots, recipient copying/exporting, OS-profile access to plaintext SQLite or saved files, a leaked bearer token/key, bad/out-of-band identity verification, social engineering, cloud/network metadata, storage wear-leveling/backups, or traffic analysis. Logical deletion is not forensic erasure.

The relay still lacks production rate limiting, monitoring/backup design and security review. Its disk/request quotas are coarse resource safeguards only. TLS must terminate at a correctly configured HTTPS proxy. Do not expose this prototype as a public production service.

## Performance and deployment boundary

Rust can reduce runtime overhead but does not determine end-to-end latency by itself. Current message delivery uses HTTPS polling, not an instant push socket; latency includes polling interval, network RTT and app scheduling. A single London VPS can have cross-border delay or carrier-dependent blocking and has no failover. Benchmark with the target device/network. No VPS access or deployment was performed for this client phase.
