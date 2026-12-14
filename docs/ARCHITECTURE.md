# Architecture

**Status:** proposal only. No programming language, framework, database or cryptographic protocol is approved by this document.

## Product boundaries

Lauwk provides private one-to-one conversations and private groups. Public channels, public posts, public feeds and public content discovery are explicitly excluded.

Target clients:

- Android
- Web
- Windows
- Linux

The official service is intended to be operated by the Lauwk organisation. Public source availability and the licence model remain undecided.

## Logical components

```mermaid
flowchart TB
  A[Android / Web / Desktop clients] -->|TLS 1.3| E[Edge proxy and abuse controls]
  E --> API[Authenticated API]
  API --> AUTH[Identity and device registry]
  API --> MSG[Message routing]
  API --> META[(Minimal metadata store)]
  API --> OBJ[(Encrypted attachment storage)]
  A <-->|E2EE payloads| MSG
  A <-->|End-to-end encrypted media| CALL[Call signalling]
  CALL --> RTC[WebRTC media transport]
```

This is a logical diagram, not a deployment topology. Message routing must handle ciphertext and routing metadata only; it must not require plaintext access.

## Proposed separation of responsibilities

- **Clients:** generate and protect device keys, encrypt/decrypt content, enforce local privacy controls and display verified device state.
- **Edge layer:** TLS termination, request-size limits, connection limits, coarse abuse mitigation and safe HTTP errors.
- **API:** authentication, authorization, validation, device management and rate limiting.
- **Message routing:** deliver opaque encrypted envelopes and manage delivery acknowledgements.
- **Metadata store:** retain only operational state that has a documented purpose and retention period.
- **Object storage:** store encrypted blobs; never receive plaintext attachment keys.
- **Call signalling:** exchange connection setup data. Media encryption and key management require a separately reviewed design.
- **Operations:** backups, monitoring and incident response with strict access controls and minimised logs.

## Core invariants

1. The server must never receive conversation plaintext or client private keys.
2. Every operation must be authenticated and authorised for the exact account, device and conversation.
3. Group membership changes must trigger a reviewed cryptographic membership update.
4. Device addition must require an authenticated, explicit pairing flow.
5. Revoked devices must not receive future messages or group secrets.
6. All untrusted input must be validated and bounded before expensive processing.
7. No feature may introduce public discovery or public content surfaces.

## Decisions still open

- Backend language and framework.
- Client framework and native-platform strategy.
- Database and object-storage implementation.
- Message queue / delivery architecture.
- Group protocol and multi-device key model.
- Call media key management and group-call design.
- Account recovery and key backup model.
- Hosting topology, disaster recovery and operational retention.

These decisions must be recorded with rationale, threat analysis and migration implications before implementation.
