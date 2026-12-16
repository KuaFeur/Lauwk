# Lauwk post-quantum MLS runtime

This crate builds the browser-facing WebAssembly cryptographic runtime used by the Lauwk web application. The Rust/Axum server does not hold MLS private keys or decrypt message content.

## Protocol and test coverage

The current implementation uses OpenMLS 0.10.0-rc.1 with the libcrux provider and the draft ciphersuite:

`MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87`

The suite combines ML-KEM-1024 key establishment, ML-DSA-87 signatures, AES-256-GCM and SHA-512. The native CI test verifies a two-member group join, matching epoch authenticators and an encrypted application-message round trip.

This is a draft ciphersuite on a release-candidate protocol implementation. It must not be described as a finalized or independently audited post-quantum standard.

## Browser integration

The Docker build compiles this crate to WebAssembly and packages it under `web/crypto-pkg`. `web/crypto-client.js` loads the runtime and exposes the client operations used by `web/app.js`:

- Generate a per-device MLS identity and publish a public KeyPackage.
- Create MLS groups and add validated devices.
- Exchange commits and targeted Welcome messages.
- Encrypt and authenticate application messages.
- Persist an encrypted MLS snapshot before sending outbound messages or acknowledging inbound state changes.
- Track processed message versions to avoid replaying already-applied events.

New devices are provisioned automatically without asking the user for a technical passphrase. A random per-device secret is generated locally and wrapped with a non-extractable WebCrypto AES-GCM key stored in IndexedDB; neither secret is sent to the server. `web/crypto-storage.js` stores encrypted MLS snapshots and an encrypted local message cache in IndexedDB. Snapshot encryption uses Argon2id and XChaCha20-Poly1305 with account/device context as associated data. The local message cache uses PBKDF2-SHA-256 and AES-256-GCM. Existing installations with snapshots created by the former manual-passphrase flow are prompted once to migrate that legacy local secret; new installations never see this prompt. Clearing browser site data or losing the browser profile can still make local MLS state unavailable because no server-side recovery key exists.

Attachments are encrypted in the browser before chunked upload. Group membership is invitation-based: the invitation is sent as an encrypted card in a direct conversation, and the recipient is added to the MLS group only after explicit acceptance.

## Build and verification

CI currently performs:

- Native Rust formatting, compilation, tests and strict Clippy.
- The two-member post-quantum MLS group/message round-trip test.
- WebAssembly compilation and `wasm-pack` packaging.
- JavaScript syntax checks for the application and crypto modules.
- Docker image build and runtime/API smoke tests.

A passing CI run verifies compilation and the tested flows; it does not prove security under every browser, device, crash or network condition.

## Production security gates

Lauwk must not claim independently verified end-to-end or post-quantum security until the following are complete:

- Independent cryptographic and implementation review of this exact release candidate and ciphersuite.
- Cross-browser and cross-device interoperability tests, including concurrent multi-device joins and recovery from interrupted commits.
- Key verification/transparency, device compromise and account recovery design.
- Crash-consistency and state rollback/replay testing for IndexedDB snapshots.
- Fuzzing, protocol downgrade testing, abuse testing and an external penetration test.
- A production key lifecycle and secure recovery model.

The server stores opaque envelopes and public device bundles. It cannot independently verify that arbitrary client-supplied bytes are valid MLS ciphertext. Treat the current implementation as an integrated experimental client, not an audited production cryptographic product.
