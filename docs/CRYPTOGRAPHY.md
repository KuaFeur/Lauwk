# Cryptography and protocol requirements

**Status:** protocol target and review gates. No end-to-end encryption or post-quantum messaging protocol is implemented yet.

## Non-negotiable requirements

- End-to-end encryption is the default for all private messages and private groups.
- Attachments, voice messages and call media must be encrypted end to end.
- The service must not possess client private keys, ratchet state or plaintext content keys.
- Use established, maintained and independently reviewed protocol implementations.
- Do not design custom cryptographic primitives or invent protocol constructions.
- Define forward secrecy, post-compromise security, device addition/removal and group membership semantics.
- Authenticate devices and bind keys to accounts and conversations.
- Specify version negotiation, downgrade resistance, replay handling and key rotation.
- Define safe recovery and backup behaviour without creating a server-side decryption backdoor.

## Protocol target

The target is a hybrid asynchronous messaging design based on established public specifications:

- **Initial session:** a reviewed post-quantum authenticated key-establishment protocol using NIST ML-KEM (FIPS 203), with explicit transcript binding and device authentication.
- **1:1 ratchet:** a reviewed construction combining a classical ratchet and a sparse post-quantum ratchet, with forward secrecy and post-compromise recovery.
- **Message encryption:** an established AEAD construction with unique per-message key/nonce derivation and authenticated associated data.
- **Groups:** a separately reviewed group messaging protocol with authenticated membership changes and cryptographic rekeying.
- **Identity verification:** device identity fingerprints/QR verification, key-change warnings and downgrade-resistant protocol negotiation.
- **Transport:** TLS 1.3. TLS is defence in depth, not a substitute for E2EE.

Signal's PQXDH, ML-KEM Braid and Triple Ratchet specifications are primary design references. They are not a license grant to copy implementation code.

## Licensing constraint

Lauwk's repository is MIT-licensed. Signal's `libsignal` and standalone `spqr` implementation are AGPL-3.0-only. They must not be introduced as dependencies into the MIT project without an explicit licensing decision and legal review.

A candidate implementation under a permissive license is not automatically approved. It must be checked for:
- Exact license and transitive dependency licenses.
- Protocol/specification version and downgrade behaviour.
- Source maintenance, release provenance and vulnerability history.
- Test vectors, property tests, fuzzing and interoperability coverage.
- Independent protocol and implementation review.

Do not write a custom PQXDH handshake, Double/Triple Ratchet or group protocol to avoid a dependency license.

## Client/server separation

- Clients generate and retain all private identity keys, KEM secret keys, ratchet state and plaintext.
- The server stores only public device bundles and opaque encrypted envelopes.
- The server enforces account, device and conversation authorization but cannot create valid client ciphertext.
- Logs, analytics, crash reports, push notifications and backups must never contain plaintext or secret key material.
- Group membership changes require client-side cryptographic rekeying; a server-side membership row update alone does not remove a member cryptographically.

## Required protocol specification

Before production cryptographic integration, document:

1. Identity keys and device keys, including generation and storage.
2. Initial contact and authenticated key verification.
3. Session establishment and ratcheting.
4. Group creation, membership changes and removal.
5. Multi-device pairing using an authenticated QR flow.
6. Device revocation and stale-device handling.
7. Attachment encryption and key delivery.
8. Call signalling and media key management.
9. Key backup, account recovery and loss scenarios.
10. Protocol versioning, migration and downgrade prevention.

## Verification gates

- Threat model reviewed by a cryptography/security specialist.
- Selected libraries and versions documented and pinned.
- Known-answer and interoperability tests.
- Property-based and fuzz testing of parsers and state machines.
- Tests for replay, duplicate delivery, out-of-order messages and device revocation.
- Independent protocol and implementation audit before production claims.

Until these gates are met, Lauwk must not claim that it is quantum-proof, post-quantum secure or safer than a named competitor.
