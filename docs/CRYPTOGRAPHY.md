# Cryptography and protocol requirements

**Status:** an experimental browser-facing MLS client is integrated. It uses a draft post-quantum ciphersuite and an OpenMLS release candidate. The integration has native/WASM tests, but it has not received an independent cryptographic audit and is not certified for production use.

## Security requirements

- End-to-end encryption by default for direct and private-group messages.
- Client-side encryption for attachments and authenticated WebRTC media.
- The server must not possess client private keys, MLS state or plaintext content keys.
- Use maintained protocol implementations; do not invent cryptographic primitives.
- Authenticate devices and bind keys to accounts and conversations.
- Specify downgrade resistance, replay handling, key rotation, device addition/removal and group membership changes.
- Define recovery and backup without a server-side decryption backdoor.
- Do not claim post-quantum security solely because a post-quantum algorithm appears in a ciphersuite.

## Integrated experimental protocol

The browser client currently uses OpenMLS with the libcrux provider and the draft ciphersuite:

`MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87`

The suite combines ML-KEM-1024 key establishment, ML-DSA-87 signatures, AES-256-GCM and SHA-512. OpenMLS MLS groups are used for both direct conversations and private groups. The browser runtime supports per-device identities and KeyPackages, group creation, adding devices, targeted Welcome messages, application encryption/decryption, account-deletion member-removal commits and local encrypted snapshots.

The client uses a separate local unlock passphrase that is not sent to the server. Encrypted MLS snapshots and an encrypted local message cache are stored in IndexedDB. The client persists updated MLS state before sending outbound messages or acknowledging inbound state-changing events. Attachments are encrypted in the browser before chunked upload. Group invitations are delivered as encrypted cards in direct conversations; membership is granted only after acceptance, after which the group owner adds the invitee's devices to the MLS group. Account deletion and device revocation record every device known to have joined each group. A remaining group device claims the removal, creates and persists an MLS removal Commit, sends it before merging the pending commit, and completes the server event. Ordinary group messages are blocked while a removal is pending. Commit messages are retained beyond the normal history page so devices that were offline can process the epoch changes in order.

The server stores public device KeyPackages and opaque envelopes/chunks. It cannot decrypt content or independently prove that arbitrary client-supplied bytes are valid MLS ciphertext.

## Why this is not production-ready

- The selected ciphersuite is an IETF draft, not a finalized interoperable standard.
- OpenMLS 0.10.0-rc.1 and libcrux dependencies are release-candidate/pre-1.0 components.
- The independent OpenMLS audit covered earlier releases, not this exact release candidate, ciphersuite or browser integration.
- The current test suite verifies a two-member native group join, matching epoch authenticators, an encrypted application-message round trip, removal of a member, rejection of post-removal messages, compilation to WebAssembly and selected API flows. It does not prove security across all browsers, devices, interruptions or malicious networks.
- There is no independent cryptographic audit, complete interoperability matrix, key transparency, safety-number/key verification UI, QR-based device pairing or secure account/key recovery.
- Concurrent joins, device revocation, interrupted commits, replay/rollback and crash-consistency require more adversarial testing.
- Account-deletion and device-revocation member removal now have a first integrated MLS Commit/rekey workflow with server-side send gating and local interrupted-commit recovery. Multi-device race, offline recovery, malicious delivery, group history and all other revocation edge cases still require adversarial validation.
- MLS does not automatically solve every 1:1 ratchet, recovery or identity-verification requirement. The protocol's exact forward-secrecy and post-compromise properties must be assessed for this deployment.

The May 2026 independent audit summary for earlier OpenMLS releases reported eight findings, including one High; seven fixes were merged and one Low issue was still being addressed in the published summary. That audit does not certify the current release candidate or this integration.

## Protocol design considerations

Signal's PQXDH, ML-KEM Braid and Triple Ratchet specifications remain useful design references for asynchronous 1:1 key establishment and post-compromise recovery. MLS provides a standardized group messaging architecture, but the selected pure-PQ ciphersuite is still draft-based. Do not silently downgrade to a classical suite.

The current implementation is a pure-PQ MLS prototype rather than a hybrid Signal-style PQXDH/Double/Triple Ratchet implementation. The project must not claim the same protocol properties as Signal's stack without a separate design and review.

## Dependency and licensing assessment

Lauwk is MIT-licensed. Signal's `libsignal` and standalone `spqr` implementation are AGPL-3.0-only. They must not be added as dependencies to this MIT project without an explicit licensing decision and legal review.

The RustCrypto `ml-kem` crate implements final FIPS 203 and is dual-licensed MIT/Apache-2.0, but its own documentation states that it has not been independently audited. It is a primitive implementation, not a complete asynchronous messaging protocol or ratchet.

A permissive license does not imply a secure implementation. No alternative complete protocol has been approved for production integration.

## Verification and release gates

Before any production-grade E2EE or post-quantum claim:

1. Independently review the exact OpenMLS release, provider, ciphersuite and browser integration.
2. Complete cross-browser and cross-device interoperability tests.
3. Test concurrent joins, out-of-order delivery, duplicate delivery, interrupted commits, replay and rollback.
4. Specify member removal, device revocation, key rotation and recovery.
5. Add key transparency and a user-verifiable device/key identity flow.
6. Fuzz parsers and state transitions and run abuse/security testing.
7. Perform an external penetration test and resolve critical/high findings.
8. Document a secure key lifecycle, backup and recovery model.

Until these gates are met, Lauwk must not claim to be quantum-proof, independently verified post-quantum secure, or safer than a named competitor.
