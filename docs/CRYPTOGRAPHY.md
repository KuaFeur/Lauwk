# Cryptography and protocol requirements

**Status:** requirements and evaluation candidates only. This file does not describe an implemented protocol.

## Non-negotiable requirements

- End-to-end encryption is the default for all private messages and private groups.
- Attachments, voice messages and call media must be encrypted end to end.
- The service must not possess client private keys or plaintext content keys.
- Use established, maintained and independently reviewed protocol implementations.
- Do not design custom cryptographic primitives or invent protocol constructions.
- Define forward secrecy, post-compromise security, device addition/removal and group membership semantics.
- Authenticate devices and bind keys to accounts and conversations.
- Specify version negotiation, downgrade resistance, replay handling and key rotation.
- Define safe recovery and backup behaviour without creating a server-side decryption backdoor.

## Candidates to evaluate (not selected)

- **1:1 messaging:** evaluate a mature asynchronous messaging protocol with forward secrecy and post-compromise security.
- **Groups:** evaluate Messaging Layer Security (MLS) and its available implementations, including multi-device and post-quantum migration status.
- **Post-quantum key establishment:** evaluate ML-KEM as standardised by NIST and hybrid classical/post-quantum handshakes where supported by the chosen protocol.
- **Transport:** TLS 1.3.
- **Password storage:** Argon2id with parameters benchmarked for supported server hardware.
- **Authentication:** WebAuthn/passkeys; TOTP may be offered as an additional factor.

Algorithm names alone do not make a system post-quantum secure. The complete protocol, authentication, key lifecycle, implementation, downgrade behaviour and recovery design must be evaluated together.

## Required protocol specification

Before production code, document:

1. Identity keys and device keys, including generation and storage.
2. Initial contact and authenticated key verification.
3. Session establishment and ratcheting.
4. Group creation, membership changes and removal.
5. Multi-device pairing using an authenticated QR flow.
6. Device revocation and stale-device handling.
7. Attachment encryption and key delivery.
8. Call signalling and media encryption.
9. Key backup, account recovery and loss scenarios.
10. Protocol versioning, migration and downgrade prevention.

## Verification gates

- Threat model reviewed by a cryptography/security specialist.
- Selected libraries and versions documented.
- Known-answer and interoperability tests.
- Property-based and fuzz testing of parsers and state machines.
- Tests for replay, duplicate delivery, out-of-order messages and device revocation.
- Independent protocol and implementation audit before production claims.

Until these gates are met, Lauwk must not claim that it is quantum-proof, post-quantum secure or safer than a named competitor.
