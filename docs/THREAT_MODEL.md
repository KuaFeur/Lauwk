# Threat model

**Status:** initial draft — assumptions and controls require review before implementation.

## 1. Security objectives

Lauwk is a private messaging service for one-to-one conversations and private groups. It is not a public social network.

The design must aim to provide:

- End-to-end confidentiality for message content, attachments and call media.
- Message authenticity and integrity.
- Forward secrecy and post-compromise recovery where supported by the selected protocols.
- Strong account, session and device security.
- Isolation between users, conversations, groups and devices.
- Data minimisation and short, documented retention periods.
- Resilience against abuse, automated attacks and service disruption.

No security property is considered implemented until it is specified, tested and independently reviewed.

## 2. Assets to protect

- Plaintext messages, files, voice messages and call media.
- Identity keys, device keys, session secrets and recovery material.
- Password verifiers, passkey credentials and active session tokens.
- Group membership, invitations and access-control state.
- Account identifiers and the minimum metadata required to operate the service.
- Backups, object storage, databases, logs and deployment credentials.
- Build, release and update infrastructure.
- PostgreSQL cluster files, Redis persistence files and both application/admin database credentials.

## 3. Adversaries and trust boundaries

The threat model considers:

- External attackers on the public internet.
- Malicious or compromised users and group members.
- Credential-stuffing and automated abuse operators.
- Compromised client devices or server infrastructure.
- Malicious dependencies, build systems or maintainers.
- Network observers able to observe traffic metadata.
- A curious or compromised service operator.

The server is designed not to require conversation plaintext or private encryption keys. However, the current client cryptographic layer is not implemented, so this is an architectural requirement rather than a delivered E2EE guarantee. Clients, devices, server APIs, databases, attachment storage, notification delivery and build infrastructure are separate trust boundaries.

## 4. Current bundled runtime

The initial Docker image runs Lauwk, PostgreSQL 19 and Redis 8.12.2 in one container. PostgreSQL and Redis bind only to `127.0.0.1`; only the HTTP service port is exposed. All bundled processes run under the unprivileged Pelican container user; PostgreSQL and Redis bind only to loopback. The data directory and generated PostgreSQL password are persistent and must be included in access-control, backup and incident-response procedures.

This packaging choice does not make the database contents encrypted at rest. Host access, volume permissions, backup encryption and restore testing remain operational requirements. A larger deployment should consider separating database services from the web process.

## 5. Threats and required controls

| Threat | Required controls |
|---|---|
| Network interception | TLS 1.3, certificate validation, E2EE |
| Server/database compromise | Client-side encryption, least privilege, encrypted backups |
| Account takeover | Argon2id password hashing, opaque hashed session tokens, origin checks, rate limits and session revocation; passkeys/2FA remain future work |
| Device theft | Local secure storage, device lock integration, remote revocation |
| Replay or message tampering | Protocol-level nonces, sequence/state validation and authenticated encryption |
| Cross-user data access | Server-side authorization on every conversation/message/reaction/attachment operation; cross-account integration tests |
| Injection and parser abuse | Strict request schemas, SQLx bound parameters, output encoding with DOM text APIs, 16 KiB JSON body limit and bounded password inputs |
| Abuse and resource exhaustion | Per-action quotas, 429 responses, concurrency and payload limits |
| Malicious uploads | 500 MB cap, 4 MiB chunks, SHA-256 integrity checks, membership-gated downloads; client-side encryption and content handling still required |
| Database credential or volume theft | Loopback-only listeners, restricted filesystem permissions, encrypted backups, credential rotation procedure |
| Supply-chain compromise | Lockfiles, dependency review, provenance and protected releases |
| Metadata exposure | Minimise collection, access, retention and disclosure |

## 6. Abuse controls and HTTP behaviour

Rate limits must be applied at multiple levels where appropriate: account, device, IP/network, endpoint and resource. IP-based controls must account for shared networks and VPNs and must not be the only identity signal.

When a quota is exceeded, return HTTP 429 with a meaningful `Retry-After` value where possible. Limits must be documented, observable and tested. Do not silently drop valid operations or expose internal risk signals.

Other expected responses include 401 for missing/invalid authentication, 403 for authenticated but forbidden actions, 413 for oversized payloads and 415 for unsupported media types. Error bodies must not leak secrets or internal stack traces.

## 7. Out of scope and limitations

- A compromised endpoint can expose plaintext while it is displayed or composed.
- E2EE does not hide all traffic metadata, timing, IP addresses or service usage.
- A VPN can reduce direct IP exposure to peers or network observers in some situations; it does not replace E2EE or guarantee anonymity.
- No claim of post-quantum security is permitted until the complete protocol and implementation are selected, reviewed and tested.
- This document is not a certification or a completed penetration test.

## 8. Review requirements

Review this model whenever a new data flow, client platform, cryptographic protocol, account recovery method or privileged service is introduced. Before public launch, commission an independent security assessment and publish a remediation process.


## 9. Implemented account controls and remaining gaps

The initial account implementation uses PostgreSQL-backed users and sessions. Passwords are never stored directly: Argon2id verifiers use a per-password random salt and the OWASP baseline parameters of 19 MiB memory, two iterations and one lane. Session cookies contain a random 256-bit bearer token; PostgreSQL stores only its SHA-256 digest. Cookies are HttpOnly, SameSite=Lax and Secure by default, with a 30-day absolute lifetime. Logout revokes the current session.

Registration and login require an exact configured Origin on state-changing requests. Authentication attempts are rate-limited per normalized pseudonym and action in PostgreSQL, and concurrent password-hash operations are bounded to protect memory and CPU. Login errors do not disclose whether an account exists. Request bodies and password lengths are bounded. Messaging envelopes are capped at 1 MiB, reactions at 4 KiB, group metadata at 4 KiB, and attachment chunks at 4 MiB with a 500 MB total cap. SQL statements use positional PostgreSQL bind parameters for all user-controlled values.

These controls do not yet provide password reset, MFA/passkeys, per-network/IP throttling, message/reaction quotas, account deletion, authenticated device pairing, client-side cryptography or an independent security audit. The pseudonym-based account limiter and five-active-upload cap are not substitutes for edge-level abuse protection. The messaging smoke tests validate API/storage mechanics only; their fixture bytes are not proof of encryption. SQL parameterization prevents injection through bound values, but dynamic SQL identifiers must never be sourced from user input.
