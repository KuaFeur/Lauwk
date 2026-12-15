# Architecture

**Status:** Rust is the committed implementation language. The initial web server is implemented with Axum and Tokio. The container runtime now bundles PostgreSQL 19 and Redis 8.12.2 for upcoming application development. The account/session lifecycle and initial private-messaging transport schema/API are implemented with SQLx migrations. Client cryptography, messaging UI, retention/backup operations, Redis usage and the final protocol remain open.

## Product boundaries

Lauwk provides private one-to-one conversations and private groups. Public channels, public posts, public feeds and public content discovery are explicitly excluded.

## Platform strategy

- **Phase 1 — Web:** develop, secure and stabilise the complete web experience first.
- **Phase 2 — Applications:** begin additional applications only after the web version meets agreed stability, security and operational criteria.
- **Language:** Rust for the web application and future applications. Shared Rust crates should hold domain logic and protocol code where practical.
- **Web server:** Axum on Tokio for the current Rust service.
- **Relational storage:** PostgreSQL 19 is bundled in the development/runtime image. SQLx migrations define accounts, sessions, rate limits, devices, conversations, message envelopes, reactions and chunked attachments. All untrusted SQL values are bound as query parameters. Attachment chunks are stored under the persistent data directory; backup/restore consistency and long-term retention still require operational design.
- **Ephemeral/cache services:** Redis 8.12.2 is bundled. Its use for cache, rate limits, ephemeral coordination or queues must be explicitly specified; it must not become an undocumented source of truth.
- **Browser boundary:** browser-specific code may require WebAssembly and browser APIs. Native Rust code cannot simply be assumed to compile to WASM; dependencies must be checked for target compatibility.

The precise web rendering model (server-side, client-side or hybrid), WASM boundary and future desktop/mobile shell remain undecided.

## Web route layout

The initial web deployment uses one origin with two distinct entry points:

- `/` serves the public landing page and project information.
- `/app` serves the private messaging web application entry point.

The route split is a presentation and navigation boundary, not a security boundary. All application APIs, sessions, websocket connections and private resources must independently enforce authentication and conversation-level authorization. Unauthenticated requests to protected application resources must be rejected even if a user accesses `/app` directly.

## Runtime topology

The current single-container Pelican image runs three separate processes:

- Lauwk's Rust/Axum web server on the configured HTTP port (6410 by default).
- PostgreSQL 19 bound to `127.0.0.1:5432`.
- Redis 8.12.2 bound to `127.0.0.1:6379`.

Only the web port is exposed. The bundled processes run as the unprivileged Pelican container user; PostgreSQL and Redis bind only to loopback. PostgreSQL and Redis data are stored under `DATA_DIR` (default `/home/container/.lauwk`), which must reside on persistent storage. The entrypoint initializes the stores and supervises process lifecycles.

This bundled topology is a convenience for the initial single-container deployment, not a requirement for the logical architecture. A larger production deployment may split PostgreSQL and Redis into separately managed services with independent resource limits, backup policies, upgrades and network controls. The account and messaging APIs use PostgreSQL for accounts, sessions, rate limits, device bundles, memberships, envelopes and attachment metadata. Redis remains unused by the application.

## Logical components

```mermaid
flowchart TB
  B[Browser / Rust web client] -->|HTTPS / TLS 1.3| E[Edge proxy and abuse controls]
  E --> API[Rust application API]
  API --> AUTH[Identity and device registry]
  API --> MSG[Message routing]
  API --> META[(PostgreSQL 19 metadata store)]
  API --> CACHE[(Redis 8 ephemeral services)]
  API --> OBJ[(Encrypted attachment storage)]
  B <-->|E2EE ciphertext| MSG
  B <-->|Encrypted media path| CALL[Call signalling]
  CALL --> RTC[WebRTC media transport]
  FUTURE[Future Rust applications] -. after web stability .-> API
```

This is a logical target diagram, not a statement that every component is implemented. The current server API stores opaque envelopes and attachment chunks but cannot verify that clients encrypted them. Client cryptography and the user-facing messaging UI are still absent. The browser client and server are distinct trust boundaries even if both are written in Rust.

## Proposed separation of responsibilities

- **Web client:** generate and protect device keys, encrypt/decrypt content, enforce local privacy controls and display verified device state. Browser storage limitations and XSS resistance require explicit design.
- **Edge layer:** TLS termination, request-size limits, connection limits, coarse abuse mitigation and safe HTTP errors.
- **Rust application/API:** authentication, authorization, validation, device registry, conversation routing, message mutations, reactions and chunked attachment transfer.
- **PostgreSQL:** intended relational store for minimal account, device, membership and delivery metadata, subject to schema and retention review. It must not store plaintext message content or client private keys.
- **Redis:** intended for short-lived cache, quotas, ephemeral coordination or delivery acceleration only after each use is specified. Durable message state must not depend solely on Redis.
- **Message routing:** the initial API stores and returns opaque envelopes and enforces conversation/device authorization. Real-time delivery and acknowledgements remain future work.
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
10. Database credentials, database files and backups must remain private; PostgreSQL and Redis must not be exposed on public interfaces.

## Decisions still open

- Long-term message/attachment retention, deletion and backup/restore policy.
- Exact Redis responsibilities and eviction/persistence policy.
- Whether production deployments should split database services from the app container.
- Rust web rendering model and WASM boundary.
- Group protocol and multi-device key model.
- Message queue / delivery architecture.
- Call media key management and group-call design.
- Account recovery and key backup model.
- Disaster recovery, backup encryption and operational retention.

These decisions must be recorded with rationale, threat analysis, browser compatibility, dependency audit status and migration implications before implementation.


## Account and session foundation

The first authentication milestone provides:
- Pseudonym-only account registration and login; no email address is requested or stored.
- Argon2id password verifiers (19 MiB memory, two iterations, one lane).
- Random 256-bit session tokens; only SHA-256 token digests are stored in PostgreSQL.
- HttpOnly, SameSite=Lax cookies, Secure by default, with a 30-day absolute expiry.
- Same-origin validation for state-changing authentication requests.
- Parameterized SQL through SQLx bind parameters; no user input is interpolated into SQL.
- Database-backed per-pseudonym/action attempt windows and a bounded pool of concurrent Argon2 operations.
- Generic login failures and a dummy password hash for unknown accounts.

This is an account foundation, not a complete messaging launch.

## Private messaging transport foundation

Migration 0003 adds account-owned devices, opaque public key-bundle storage, direct/group conversation metadata, membership records and ciphertext-only message envelopes. This is database groundwork only: no messaging API, client cryptography, handshake, ratchet, group rekeying or message delivery is implemented yet. See [Private messaging transport foundation](PRIVATE_MESSAGING.md). Password reset/recovery, MFA/passkeys, account deletion, device management and independent security review remain outstanding. /app is the public sign-in surface; private conversation APIs must still enforce authorization independently.
