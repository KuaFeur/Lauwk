# Lauwk cryptographic feasibility prototype

This isolated crate evaluates OpenMLS's draft post-quantum MLS ciphersuites. It is not linked into the Lauwk server, Docker image or web client.

## Post-quantum protocol test

The CI test targets `MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87` using OpenMLS 0.10.0-rc.1 and the libcrux provider. It verifies a two-member group join, equal epoch authenticators and an encrypted application-message round trip.

## Local MLS-state snapshots

The crate exposes `export_encrypted_snapshot` and `restore_encrypted_snapshot` for the OpenMLS in-memory storage provider. A snapshot:

- Serializes the provider's private MLS state and key material.
- Derives a 256-bit local encryption key from a separate local unlock passphrase (minimum 16 bytes) with Argon2id v=19, 64 MiB memory, three iterations and one lane. Do not silently reuse the account login password.
- Encrypts the snapshot with XChaCha20-Poly1305.
- Authenticates a caller-supplied account/device context as associated data, preventing a snapshot from being silently moved to another device/account context.
- Rejects a wrong passphrase, wrong context, malformed header and tampering.
- Zeroizes the derived key and temporary serialized plaintext buffers.

The intended browser flow is to store only the encrypted snapshot in IndexedDB. The caller must persist a fresh snapshot before sending an outbound MLS message or acknowledging an inbound state-changing message. The browser-facing `LauwkCryptoState` WebAssembly wrapper can create/restore a state manager and export encrypted snapshots. A separate `web/crypto-storage.js` module provides atomic IndexedDB save/load/delete operations for those encrypted bytes. These pieces are not yet wired into the login flow or application UI, and commit-before-send orchestration is not implemented.

## Build status

- Native test suite: passed in CI.
- WebAssembly `wasm32-unknown-unknown` library compilation: passed in CI.
- WebAssembly bindings for encrypted local-state restore/export: implemented and compile-checked.
- IndexedDB save/load/delete helper: implemented and syntax-checked, but not wired into the app.
- MLS group creation, key-package exchange and message encryption exposed to the browser: not implemented.

**Experimental only:** this is an IETF draft ciphersuite on a release-candidate protocol implementation. The OpenMLS audit of earlier releases does not audit this release candidate or this ciphersuite. Passing tests is not a security audit and does not authorize production use.

The production client still needs durable, crash-consistent browser persistence, secure key lifecycle and deletion, authenticated device identity, key transparency, group membership handling, attachment encryption, recovery, interoperability tests and an independent review.
