# Architecture

**Status:** Rust is the committed implementation language. The first deliverable is the web application. Framework, runtime, database and cryptographic protocol selections remain open and must be recorded in architecture decision records (ADRs).

## Product boundaries

Lauwk provides private one-to-one conversations and private groups. Public channels, public posts, public feeds and public content discovery are explicitly excluded.

## Platform strategy

- **Phase 1 — Web:** develop, secure and stabilise the complete web experience first.
- **Phase 2 — Applications:** begin additional applications only after the web version meets agreed stability, security and operational criteria.
- **Language:** Rust for the web application and future applications. Shared Rust crates should hold domain logic and protocol code where practical.
- **Browser boundary:** browser-specific code may require WebAssembly and browser APIs. Native Rust code cannot simply be assumed to compile to WASM; dependencies must be checked for target compatibility.

The precise web framework, rendering model (server-side, client-side or hybrid), WASM boundary and future desktop/mobile shell remain undecided.

## Web route layout

The initial web deployment uses one origin with two distinct entry points:

- `/` serves the public landing page and project information.
- `/app` serves the private messaging web application.

The route split is a presentation and navigation boundary, not a security boundary. All application APIs, sessions, websocket connections and private resources must independently enforce authentication and conversation-level authorization. Unauthenticated requests to protected application resources must be rejected even if a user accesses `/app` directly.

## Logical components

```mermaid
flowchart TB
  B[Browser / Rust web client] -->|HTTPS / TLS 1.3| E[Edge proxy and abuse controls]
  E --> API[Rust application API]
  API --> AUTH[Identity and device registry]
  API --> MSG[Message routing]
  API --> META[(Minimal metadata store)]
  API --> OBJ[(Encrypted attachment storage)]
  B <-->|E2EE ciphertext| MSG
  B <-->|Encrypted media path| CALL[Call signalling]
  CALL --> RTC[WebRTC media transport]
  FUTURE[Future Rust applications] -. after web stability .-> API
```

This is a logical diagram, not a deployment topology. Message routing must handle ciphertext and routing metadata only; it must not require plaintext access. The browser client and server are distinct trust boundaries even if both are written in Rust.

## Proposed separation of responsibilities

- **Web client:** generate and protect device keys, encrypt/decrypt content, enforce local privacy controls and display verified device state. Browser storage limitations and XSS resistance require explicit design.
- **Edge layer:** TLS termination, request-size limits, connection limits, coarse abuse mitigation and safe HTTP errors.
- **Rust application/API:** authentication, authorization, validation, device management and rate limiting.
- **Message routing:** deliver opaque encrypted envelopes and manage delivery acknowledgements.
- **Metadata store:** retain only operational state that has a documented purpose and retention period.
- **Object storage:** store encrypted blobs; never receive plaintext attachment keys.
- **Call signalling:** exchange connection setup data. Media encryption and key management require a separately reviewed design.
- **Operations:** backups, monitoring and incident response with strict access controls and minimised logs.
- **Shared Rust crates:** consider reusable domain types, protocol adapters and validation logic, while keeping browser-only and server-only capabilities separated.

## Core invariants

1. The server must never receive conversation plaintext or client private keys.
2. Every operation must be authenticated and authorised for the exact account, device and conversation.
3. Group membership changes must trigger a reviewed cryptographic membership update.
4. Device addition must require an authenticated, explicit pairing flow.
5. Revoked devices must not receive future messages or group secrets.
6. All untrusted input must be validated and bounded before expensive processing.
7. No feature may introduce public discovery or public content surfaces.
8. Browser-specific code must not expose secrets through unsafe JavaScript interop, logs, URLs or persistent storage.
9. Future applications must interoperate with the web client through a versioned, documented protocol.

## Decisions still open

- Rust web framework and rendering model.
- Server runtime and API architecture.
- WASM boundary and browser cryptography strategy.
- Database and object-storage implementation.
- Message queue / delivery architecture.
- Group protocol and multi-device key model.
- Call media key management and group-call design.
- Account recovery and key backup model.
- Hosting topology, disaster recovery and operational retention.
- Stability criteria required before starting additional applications.

These decisions must be recorded with rationale, threat analysis, browser compatibility, dependency audit status and migration implications before implementation.
