# Windows / Android client

A shared Tauri 2 + React + TypeScript interface backed by the same Rust client core on Windows and Android. Linux desktop packaging is out of scope; the Linux relay remains a separate server deployment target. This is an early release, not an audited messenger.

## Implemented in this phase

- [Plugin format and example](../../docs/plugins.md). Settings provides local appearance, a project link and an unencrypted HTML archive export for one selected chat. Extract the ZIP before opening index.html.
- Visible clients share their device name, ID, public key and approximate online state with registered server members. Contacts still require manual verification.

- Device-specific enrollment via an HTTPS relay. No phone/email account or device-history sync. A registration token is optional and used only on restricted relays; mailbox bearer tokens and device key are stored on the device.
- `PC2-...` (version 2) share cards contain a relay URL, public mailbox/device ID, public X25519 key and display name. They do not contain private keys or mailbox tokens. Both users independently compare the displayed 8-group safety code over a separate trusted channel before messaging is enabled.
- Adding a card queues an encrypted request for the recipient. The recipient may accept or ignore it. Accepting adds an unverified contact only; both parties must still compare the safety code before communication. Contact requests are locally stored and the sender retries delivery while the app is open. The public relay currently lacks per-mailbox request rate limiting.
- One-to-one text messages are encoded into an authenticated HPKE envelope (X25519 + HKDF-SHA256 + ChaCha20-Poly1305) before the HTTPS relay sees them. The sender's pinned identity key is authenticated. An encrypted-content identifier is used for replay de-duplication. The recipient first commits a message to SQLite and then acknowledges/removes the relay copy. Failed outbound text is kept in a bounded local queue and retried on later polling; unaccepted content expires after seven days.
- Local contact list, verification state, messages, inbox cursor, encrypted pending envelopes and file-task metadata live in a SQLite database in the OS application-private data folder. This database is intentionally **not encrypted at rest**, as requested. Outbound file staging holds encrypted bytes; downloaded files become plaintext in the app-private folder after authenticated recovery.
- Images and files are streamed from a native picker into an encrypted app-private spool; plaintext files are not uploaded. The sender may select multiple already-verified device recipients. One encrypted object is uploaded in 8 MiB chunks (max 10 GiB); each recipient gets its own authenticated encrypted file-key/metadata envelope. Upload/download progress and durable chunk boundaries allow resume after interruption. The local file key and per-chunk authentication tags are not sent in relay metadata.
- The receiving device verifies all chunk tags and the plaintext digest before publishing the file locally and acknowledging completion. The server copy is removed after all selected devices complete or the sender revokes it. Revocation cannot erase a file already saved on a recipient device. Transfers require the app to remain open; background/service transfer is not included.
- Visible clients poll over HTTPS with backoff. Android also checks in the background while the process is alive and registers a periodic system job. Enable message notifications in Android settings. Alerts show the unread count without message content. Background execution limits can delay alerts. There is no push service, WebSocket or delivery/read receipt. Browser preview uses disposable fake content and cannot connect to a relay or pick local files.

- The chat menu searches local text and file names across history pages. Preview selected images before sending. Completed incoming images and newly staged outgoing images support previews up to 32 MiB subject to decoder limits. For outgoing images, only a reduced local preview is kept after delivery. Revocation removes this preview. Previously sent originals cannot be recovered.
- The Settings page provides profile editing, registration, relay information and connectivity checks. Nickname changes propagate with the next directory heartbeat. Local contact aliases and public keys stay unchanged.

## Deliberate limits and security notes

- **This is not end-to-end forward secret.** The HPKE envelope uses pinned, long-lived device keys with one-shot encapsulation; there is no Double Ratchet/MLS, forward secrecy, automatic identity-key rotation, key recovery, or multi-device sync. A compromised/removed device key is not remotely rotated out of old conversations. Obtain an independent security review before relying on the app for sensitive communications.
- No group-chat conversation, group ownership/admin roles, membership change protocol, or group-key management is implemented yet. Multi-recipient file delivery is not group chat; the relay can see each selected mailbox ID.
- The relay and network can observe connection IPs, timing, ciphertext lengths, mailbox IDs and selected file recipients. HTTPS protects the connection to the relay, not metadata from the relay operator. Mainland China/VPN-free access, cross-border latency, and millisecond delivery have not been measured or guaranteed.
- SQLite, identity private key, local message history, and bearer tokens are stored without app-layer encryption. Protect the OS user account and disk. Losing/uninstalling this device can make its identity and history unrecoverable.
- Download the signed Android ARM64 APK from the [latest release](https://github.com/XQS154921/PrivateChat/releases/latest). The APK uses the same local test certificate as the previous test builds.
- This phase does not configure, contact, or deploy to any VPS. Do not place server SSH credentials in the app or repository. Rotate any credential previously shared in chat.

## Windows installation

Download and run the NSIS `.exe` or MSI `.msi` from the [latest GitHub release](https://github.com/XQS154921/PrivateChat/releases/latest). Packages are currently unsigned; Windows SmartScreen may warn. WebView2 is required.

## Browser preview and Windows development

```powershell
npm ci
npm run build
npm run dev
```

The browser preview is synthetic and non-persistent. Native picker, local SQLite and relay commands require the Tauri app.

For Windows development/build (MSVC toolchain, Microsoft C++ Build Tools, and WebView2 required):

```powershell
npx tauri dev
npx tauri build --no-bundle
```

For native-core checks:

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo clippy --manifest-path src-tauri/Cargo.toml --lib -- -D warnings
```

## Android

Android Studio, JDK 17, Android SDK Platform 36, Build-Tools 36, NDK 27.3, and Rust target `aarch64-linux-android` are required. The generated Android Studio project is checked in under `src-tauri/gen/android`; SDK-local files, build outputs, and signing keys must stay out of Git.

```powershell
npx tauri android dev --open
npx tauri android build --apk --target aarch64 --ci
```

An `--ci` release APK is unsigned unless a private signing configuration is explicitly provided. The release workflow prepares a draft with Windows installers. Sign the Android artifact locally with the existing certificate, verify it with apksigner, and attach the signed APK and SHA256SUMS.txt for all three installers before publishing. Keep signing keys and credentials local.
