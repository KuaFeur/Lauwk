# Privacy and data minimisation

**Status:** initial policy design. Final retention periods and legal documents require review before public launch.

## Principles

- Collect only data necessary to provide and secure the service.
- Do not serve advertisements or sell personal data.
- Do not profile users for advertising.
- Do not collect conversation plaintext for analytics, moderation or product telemetry.
- Make optional security features and data practices understandable.
- Restrict staff and service access by role and record privileged access safely.
- Set a purpose and retention period for every stored data category.

## Current database deployment

The Docker image includes PostgreSQL 19 and Redis 8.12.2 to prepare for application development. Both services listen only on the container loopback interface and are not exposed as public ports. The current landing-page service does not yet create accounts, store messages or use either database for user data.

PostgreSQL and Redis files persist under `DATA_DIR` (default `/home/container/.lauwk`). The entrypoint generates separate credentials for the restricted application role and PostgreSQL administrator, storing them in `.postgres_password` and `.postgres_superuser_password`. Treat this directory and every backup of it as sensitive operational data. Restrict host access and use encrypted storage/backups where appropriate. This initial setup does not itself provide encryption at rest.

## Data categories to assess

| Category | Purpose | Design constraint |
|---|---|---|
| Account pseudonym and internal ID | Account addressing | No mandatory phone number or email |
| Password verifier / passkey public credential | Authentication | Never store plaintext passwords or passkey private keys |
| Device public keys and device state | Secure multi-device operation | Private keys remain on user devices |
| Encrypted message envelopes | Message delivery | Server cannot decrypt content |
| Encrypted attachment blobs | File delivery | Encrypt before upload |
| Minimal delivery/group metadata | Routing and synchronisation | Document exact fields and retention |
| Security events | Detect attacks and investigate abuse | Minimise fields, access and retention |
| IP/network data | Connection and abuse prevention | No indefinite raw IP logging; define short retention and access |

This table is a design inventory, not a statement that these data are currently collected.

## Account model

The intended registration model uses a pseudonym and password, without mandatory phone number or email. Optional stronger authentication may include passkeys or TOTP. Recovery codes and device-based recovery must be designed to avoid weakening E2EE.

## Logging

Logs must never contain message bodies, attachment contents, passwords, access tokens, private keys, recovery codes or decrypted payloads. Prefer event identifiers and coarse outcomes over raw user data. Define redaction tests and retention limits.

## Network privacy

A VPN such as Mullvad may be recommended as an optional measure to reduce exposure of a user's direct IP address in some network contexts. It is not mandatory, does not hide all metadata and does not replace end-to-end encryption.

## Legal readiness

Privacy-by-design does not mean exemption from applicable law. Before launch, assess GDPR obligations, data-subject rights, security incident handling, controller/processor roles, retention, lawful requests and any applicable platform-specific obligations. Publish a clear privacy notice and contact route.
