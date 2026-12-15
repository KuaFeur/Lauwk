# Cryptography and protocol requirements

**Status:** requirements and dependency evaluation only. No end-to-end encryption or post-quantum messaging protocol is integrated into the application.

## Non-negotiable requirements

- End-to-end encryption by default for all direct and private-group messages.
- End-to-end encryption for attachments, voice messages and call media.
- The server must not possess client private keys, ratchet state or plaintext content keys.
- Use established, maintained protocol implementations; do not invent cryptographic primitives or custom handshake/ratchet constructions.
- Provide forward secrecy and post-compromise recovery, not just a one-time post-quantum key exchange.
- Authenticate devices and bind keys to accounts and conversations.
- Specify downgrade resistance, replay handling, key rotation, device addition/removal and group membership changes.
- Define recovery and backup without a server-side decryption backdoor.

## Protocol target

The target is a post-quantum asynchronous messaging design based on established specifications:

- **Key establishment:** an authenticated post-quantum handshake using NIST ML-KEM (FIPS 203), with transcript binding and device authentication.
- **1:1 ratchet:** a reviewed hybrid construction with a classical ratchet and a sparse post-quantum ratchet, providing forward secrecy and post-compromise recovery.
- **Message encryption:** a reviewed AEAD construction with unique per-message key/nonce derivation and authenticated associated data.
- **Groups:** a separately reviewed group messaging protocol with authenticated membership changes and cryptographic rekeying.
- **Identity verification:** device fingerprints/QR verification, key-change warnings and downgrade-resistant version negotiation.
- **Transport:** TLS 1.3 as defence in depth, never as a substitute for E2EE.

Signal's PQXDH, ML-KEM Braid and Triple Ratchet specifications are primary design references. The ML-KEM Braid specification describes a sparse continuous key agreement based on standardized ML-KEM and explains how forward secrecy and post-compromise security can be provided to a higher-level ratchet. See the [ML-KEM Braid specification](https://signal.org/docs/specifications/mlkembraid/) and [PQXDH specification](https://signal.org/docs/specifications/pqxdh/).

## Candidate assessment: OpenMLS

OpenMLS is the leading MIT-compatible candidate for a unified direct and group protocol: MLS supports groups from two members upward, the implementation is Rust, and it has an independent SRLabs audit. The May 2026 audit reported eight findings, including one High; seven fixes were merged and one Low issue was still being addressed in the published summary. That audit covered earlier releases, not the current 0.10 release candidate.

The current OpenMLS main branch advertises version `0.10.0-rc.1` and an opt-in `draft-ietf-mls-pq-ciphersuites` feature. Its libcrux provider includes draft suites using standardized ML-KEM and ML-DSA, including:
- `MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87`: pure post-quantum ML-KEM-1024 + ML-DSA-87, AES-256-GCM and SHA-512 (the highest-strength candidate exposed by that provider).
- `MLS_128_MLKEM768X25519_CHACHA20POLY1305_SHA384_MLDSA44`: hybrid ML-KEM-768 + X25519 key establishment with ML-DSA-44 signatures.

This is materially closer to Lauwk's full post-quantum requirement than the earlier experimental X-Wing suite, which used Ed25519 signatures. However, the pure-PQ suites are still behind an IETF draft feature, OpenMLS 0.10 is a release candidate, and the libcrux dependencies are pre-1.0 releases. The independent audit of earlier OpenMLS releases does not certify these new suites or provider versions. The draft suite identifiers are not a guarantee of interoperability with other implementations.

OpenMLS can build for WebAssembly with its `js` feature, but the application still needs a durable browser storage provider, safe persistence of MLS state, crash-consistent commits, key backup/recovery and multi-device synchronization. Its asynchronous storage operations are explicitly not cancel-safe without transaction/rollback handling.

**Decision:** use OpenMLS as the primary candidate for a prototype and interoperability evaluation, not yet as a production dependency. Prefer the pure ML-KEM-1024 + ML-DSA-87 suite if it becomes standardized, audited and interoperable. Do not silently fall back to a classical suite. Before release, review the exact audit scope, resolve all findings, verify the draft's final wire format and test browser storage and crash recovery.

References:
- [OpenMLS repository and current feature list](https://github.com/openmls/openmls)
- [OpenMLS independent SRLabs audit summary, May 2026](https://blog.phoenixrd.com/openmls-independent-security-audit/)
- [IETF post-quantum MLS ciphersuite draft](https://datatracker.ietf.org/doc/html/draft-ietf-mls-pq-ciphersuites/)
- [OpenMLS user manual and supported platforms](https://book.openmls.tech/introduction.html)

## Dependency and licensing assessment

Lauwk is MIT-licensed. Signal's `libsignal` and standalone `spqr` implementation are AGPL-3.0-only. They must not be added as dependencies to this MIT project without an explicit licensing decision and legal review.

The RustCrypto `ml-kem` crate implements final FIPS 203 and is dual-licensed MIT/Apache-2.0, but its own documentation states that it has **not been independently audited**. It is a primitive implementation, not a complete asynchronous messaging protocol or ratchet. It is therefore not sufficient on its own for Lauwk's production security target.

Other permissively licensed ML-KEM crates also require source, test-vector, maintenance and audit review. A permissive license does not imply a secure implementation. No candidate has been approved for production integration at this time.

The project must make an explicit decision before integrating a complete protocol implementation:
1. Preserve MIT and select a genuinely compatible, maintained and independently reviewed complete protocol implementation; or
2. Approve a separate or changed licensing arrangement for a reviewed implementation such as Signal's AGPL-licensed stack, after legal review.

Do not silently relicense Lauwk, import AGPL code into the MIT codebase, or write a custom PQXDH/Double/Triple Ratchet to avoid this decision.

## Prototype result

The isolated `crypto-prototype/` crate now passes a CI round-trip test using the draft `MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87` suite and the libcrux provider: two independent in-memory clients create a group, add the second member, compare the epoch authenticator, and exchange an encrypted application message.

This verifies that the pinned release-candidate API can execute that two-member pure-PQ flow in the test environment. The prototype also tests password-encrypted snapshots of OpenMLS state using Argon2id and XChaCha20-Poly1305, with account/device context authentication, and compiles the crypto core for `wasm32-unknown-unknown`. A WASM wrapper for encrypted snapshot restore/export and an IndexedDB helper are now present, but are not wired into the app. It does **not** validate the integrated browser lifecycle, commit-before-send crash consistency, device pairing, group membership removal, attachment encryption, recovery, interoperability with another implementation, formal conformance or production security. The prototype is not linked into the application.

See [crypto-prototype/README.md](../crypto-prototype/README.md).

## Client/server separation

- Clients generate and retain identity keys, KEM secret keys, ratchet state, attachment keys and plaintext.
- The server stores public device bundles and opaque envelopes/chunks only.
- The server enforces account, device and conversation authorization but cannot create valid client ciphertext.
- Logs, analytics, crash reports, push notifications and backups must never contain plaintext or secret key material.
- Group membership changes require cryptographic rekeying on clients; changing a database row alone does not remove a member cryptographically.

The current server API stores opaque message/reaction/group-metadata envelopes and opaque attachment bytes, but it does not encrypt or validate them. No current client is connected to this API. This is transport groundwork, not E2EE.

## Required protocol specification

Before production cryptographic integration, document:

1. Identity keys and device keys, including generation, storage and rotation.
2. Initial contact and authenticated key verification.
3. Session establishment and continuous ratcheting.
4. Group creation, membership changes and removal.
5. Multi-device pairing using an authenticated QR flow.
6. Device revocation and stale-device handling.
7. Attachment chunk encryption, nonce derivation and key delivery.
8. Call signalling and media key management.
9. Key backup, account recovery and loss scenarios.
10. Protocol versioning, migration and downgrade prevention.

## Verification gates

- Protocol and dependency licenses reviewed.
- Threat model reviewed by a cryptography/security specialist.
- Selected libraries and versions documented and pinned.
- Known-answer and interoperability tests.
- Property-based and fuzz testing of parsers and state machines.
- Tests for replay, duplicate delivery, out-of-order messages and device revocation.
- Independent protocol and implementation audit before production claims.

Until these gates are met, Lauwk must not claim to be quantum-proof, post-quantum secure, end-to-end encrypted or safer than a named competitor.
