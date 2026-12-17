# Relay HTTP v1 — implemented contract

All examples assume HTTPS in production. The server itself is plain HTTP and defaults to 127.0.0.1:8080. Never expose bearer-token requests over public plaintext HTTP. The relay treats message/file payload bytes as opaque; clients must encrypt before sending.

## Authentication

Unset or empty RELAY_ENROLLMENT_TOKEN allows open registration. A configured value must be at least 32 bytes.

POST /v1/mailboxes

Restricted registration only: X-Enrollment-Token: <operator-secret>

Response 201 (shown once):

    { "mailbox_id": "uuid", "read_token": "...", "write_token": "..." }

The relay stores token hashes. Read and write tokens are separate 256-bit random bearer secrets. Do not log, share, or commit them.

## Client-side envelope (implemented; not part of relay parsing)

- Address cards use `PC2-` plus URL-safe Base64 JSON with `version: 2`, canonical relay origin, public mailbox UUID, X25519 public key and display name. They contain no secrets. A 128-bit hash-derived safety code is shown as eight four-hex-character groups. Both endpoints independently pin the peer only after separately comparing the complete code.
- Message envelopes use the `PC3` wire header, which adds the sender public key to the routing hint so a recipient without a pinned contact can decrypt an encrypted contact request. This public key is only a claim: the recipient must accept the request and both sides must compare the safety code before trusting it. Existing `PC2` encrypted envelopes remain readable for already-pinned contacts.
- A newly added address card queues an encrypted `ContactRequest` to the recipient mailbox. Incoming requests are committed locally before the relay message is acknowledged. Accepting creates an unverified contact; rejecting removes the local request. Contact request delivery retries on subsequent client polling. The relay currently has no per-mailbox rate limiting, so this prototype should not be exposed as a public multi-user service without additional abuse controls.
- A message packet starts with the `PC2` marker and claimed sender mailbox UUID, followed by the HPKE encapsulation and authenticated ciphertext. The authenticated context binds protocol, both device IDs/public keys and relay origin. Content JSON has a per-sender UUID for duplicate suppression and either text or an attachment descriptor.
- The HPKE suite is X25519/HKDF-SHA256/ChaCha20-Poly1305 in authenticated mode. This static-device-key design has **no forward secrecy, ratchet, recovery, or group key management**. It has not been independently audited.
- Attachment content is streamed into 8 MiB XChaCha20-Poly1305 chunks under a fresh random per-file key. Filename, key, per-chunk tags and plaintext digest are only in separately authenticated recipient envelopes; encrypted bytes are shared across selected recipients. The relay sees encrypted object size, recipient mailbox IDs and timing.
- The client stores identity secrets and local data in plaintext-at-rest SQLite, as requested. The browser preview does not use this protocol or connect to a relay.

## Messages

POST /v1/mailboxes/{mailbox_id}/messages (write token)

    { "ciphertext_b64": "<base64url-no-padding ciphertext>" }

- Non-empty decoded ciphertext, maximum 256 KiB. Each mailbox is capped at 1,000 pending messages and 64 MiB of pending message ciphertext; further sends return 429 until messages are acknowledged or expire.
- Response 201: message_id, monotonic mailbox sequence, and expires_at (Unix seconds).
- Expires seven days after acceptance.

GET /v1/mailboxes/{mailbox_id}/messages?after={sequence}&limit={n} (matching mailbox read token)

- limit defaults to 50 and is clamped to 1–100. Response has messages and next_cursor.
- Store messages durably and advance/persist the cursor only after the client has safely handled returned messages. Acknowledgement deletes server ciphertext.

POST /v1/messages/{message_id}/ack (recipient read token)

- Deletes only when the token belongs to the mailbox that owns the message. Returns 204; missing/expired/already-deleted message returns 404.

## Targeted file delivery

POST /v1/files (sender write token)

    { "total_size": 1, "recipients": ["recipient-mailbox-uuid"] }

- total_size describes the encrypted byte stream, must be between 1 and 10 GiB.
- recipients must be 1–1000 existing, unique mailbox IDs and cannot include the sender.
- Response 201: file_id, chunk_size (8 MiB), chunk_count, expires_at. TTL starts now and is not extended by uploads.
- Server necessarily sees selected mailbox IDs, ciphertext size and timing. Do not put filenames, plaintext descriptions or content keys in relay metadata. Send content keys only inside recipient-encrypted messages.

GET /v1/files/{file_id}/status (sender or selected recipient read token)

- uploaded_chunks contains each received chunk index, byte size and SHA-256. Sender additionally receives recipient IDs and their completion booleans; recipients cannot inspect the other recipients.
- Missing indices are retried by the sender for resume.

PUT /v1/files/{file_id}/chunks/{index} (sender write token)

- Raw application/octet-stream body. All chunks except the final chunk must be exactly 8 MiB; final chunk must match declared total size.
- Response includes chunk index, bytes and SHA-256. Identical retries succeed idempotently; different content for an existing index returns 409.

GET /v1/files/{file_id}/chunks/{index} (sender or selected recipient read token)

- Only explicitly selected recipients can download. A recipient cannot download again after acknowledging completion. Response body is raw ciphertext and X-Content-SHA256 is the stored chunk digest.

POST /v1/files/{file_id}/complete (selected recipient read token)

- Call only after all chunks are downloaded, verified, decrypted as appropriate, and saved durably on the device. Server requires all declared chunks to exist.
- Each recipient completion revokes that recipient's access immediately. Shared object is deleted when every selected recipient completes. Response: completed and file_deleted.
- A malicious client can lie about its local receipt; the server cannot prove decryption or durable storage.

DELETE /v1/files/{file_id} (sender write token)

- Immediately revokes all outstanding recipient access and removes stored chunk bytes. Returns 204. Data already downloaded cannot be remotely recalled.
- Any uncompleted session is deleted after at most seven days.

## Operational notes

GET /healthz returns plain text ok. The process caps active file reservation at 12 GiB by default (configurable 10–1,024 GiB), pending message ciphertext at 64 MiB / 1,000 messages per mailbox, and concurrent requests at eight. These are coarse limits, not abuse-rate controls. Unknown or unauthorized file IDs deliberately return 404 in recipient paths to avoid confirming the existence of other people's files. The current version does not include rate limits or configurable disk quotas; keep the relay private/testing-only until safeguards are added.

## Member directory

Both endpoints require a mailbox read bearer token. A write token does not grant directory access.

- `POST /v1/presence` accepts a JSON object with `name` (1–48 visible characters) and `public_key` (32 bytes as a JSON array). The authenticated mailbox determines the ID. The first key is pinned. A different key returns 409. Success returns 204.
- `GET /v1/members?after=<id>` returns up to 100 entries sorted by ID, strictly after the optional cursor. Each entry has `id`, `name`, `public_key` and `online`. No bearer credentials or exact timestamps are returned. Clients refresh every 30 seconds while visible. A heartbeat within 90 seconds counts as online. Profiles remain listed while offline.
