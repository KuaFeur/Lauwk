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

## 3. Adversaries and trust boundaries

The threat model considers:

- External attackers on the public internet.
- Malicious or compromised users and group members.
- Credential-stuffing and automated abuse operators.
- Compromised client devices or server infrastructure.
- Malicious dependencies, build systems or maintainers.
- Network observers able to observe traffic metadata.
- A curious or compromised service operator.

The server is not trusted with conversation plaintext or private encryption keys. Clients, devices, server APIs, databases, object storage, notification delivery and build infrastructure are separate trust boundaries.

## 4. Threats and required controls

| Threat | Required controls |
|---|---|
| Network interception | TLS 1.3, certificate validation, E2EE |
| Server/database compromise | Client-side encryption, least privilege, encrypted backups |
| Account takeover | Argon2id password hashing, passkeys/2FA, session revocation, rate limits |
| Device theft | Local secure storage, device lock integration, remote revocation |
| Replay or message tampering | Protocol-level nonces, sequence/state validation and authenticated encryption |
| Cross-user data access | Server-side authorization on every operation; tenant/conversation isolation tests |
| Injection and parser abuse | Strict schemas, parameterized queries, output encoding, bounded parsers |
| Abuse and resource exhaustion | Per-action quotas, 429 responses, concurrency and payload limits |
| Malicious uploads | Size/type limits, isolated processing, opaque encrypted storage |
| Supply-chain compromise | Lockfiles, dependency review, provenance and protected releases |
| Metadata exposure | Minimise collection, access, retention and disclosure |

## 5. Abuse controls and HTTP behaviour

Rate limits must be applied at multiple levels where appropriate: account, device, IP/network, endpoint and resource. IP-based controls must account for shared networks and VPNs and must not be the only identity signal.

When a quota is exceeded, return HTTP 429 with a meaningful `Retry-After` value where possible. Limits must be documented, observable and tested. Do not silently drop valid operations or expose internal risk signals.

Other expected responses include 401 for missing/invalid authentication, 403 for authenticated but forbidden actions, 413 for oversized payloads and 415 for unsupported media types. Error bodies must not leak secrets or internal stack traces.

## 6. Out of scope and limitations

- A compromised endpoint can expose plaintext while it is displayed or composed.
- E2EE does not hide all traffic metadata, timing, IP addresses or service usage.
- A VPN can reduce direct IP exposure to peers or network observers in some situations; it does not replace E2EE or guarantee anonymity.
- No claim of post-quantum security is permitted until the complete protocol and implementation are selected, reviewed and tested.
- This document is not a certification or a completed penetration test.

## 7. Review requirements

Review this model whenever a new data flow, client platform, cryptographic protocol, account recovery method or privileged service is introduced. Before public launch, commission an independent security assessment and publish a remediation process.
