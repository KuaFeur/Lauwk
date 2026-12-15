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

## Dependency and licensing assessment

Lauwk is MIT-licensed. Signal's `libsignal` and standalone `spqr` implementation are AGPL-3.0-only. They must not be added as dependencies to this MIT project without an explicit licensing decision and legal review.

The RustCrypto `ml-kem` crate implements final FIPS 203 and is dual-licensed MIT/Apache-2.0, but its own documentation states that it has **not been independently audited**. It is a primitive implementation, not a complete asynchronous messaging protocol or ratchet. It is therefore not sufficient on its own for Lauwk's production security target.

Other permissively licensed ML-KEM crates also require source, test-vector, maintenance and audit review. A permissive license does not imply a secure implementation. No candidate has been approved for production integration at this time.

The project must make an explicit decision before integrating a complete protocol implementation:
1. Preserve MIT and select a genuinely compatible, maintained and independently reviewed complete protocol implementation; or
2. Approve a separate or changed licensing arrangement for a reviewed implementation such as Signal's AGPL-licensed stack, after legal review.

Do not silently relicense Lauwk, import AGPL code into the MIT codebase, or write a custom PQXDH/Double/Triple Ratchet to avoid this decision.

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
