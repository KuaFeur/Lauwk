<p align="center">
  <img src="assets/lauwk-logo.svg" alt="Lauwk duck mascot logo" width="180">
</p>

# Lauwk

**Website:** [https://lauwk.voxy-bot.xyz](https://lauwk.voxy-bot.xyz)

- **/** — public landing page.
- **/app** — pseudonym-based account registration and login; messaging interface is under development.

Lauwk is an open-source, privacy-focused messaging project for private one-to-one conversations and invitation-only groups. It is not a public social network: there are no public feeds, channels or content discovery.

## Project status

The public landing page, legal-information pages and pseudonym-only account/session API are implemented. The server-side private-messaging transport API now supports direct/group conversation creation, device registration/revocation, opaque message envelopes, edits, deletion tombstones, replies, opaque reactions and resumable attachment transfers up to 500 MB. These are server APIs only; the web messaging UI and client-side cryptographic protocol are not integrated yet.

Lauwk aims for end-to-end encryption by default, post-quantum key establishment and post-compromise recovery. These are requirements, not current security claims. The server API cannot verify that client-supplied opaque bytes are actually encrypted.

The project is developed web-first; native and desktop clients are planned only after the web application is stable.

## Runtime stack

The published Docker image bundles the following processes:

- Lauwk web server (Rust/Axum), listening on `PORT` (default `6410`).
- PostgreSQL **19**, listening only on `127.0.0.1:5432`.
- Redis **8.12.2**, listening only on `127.0.0.1:6379`.

PostgreSQL and Redis are private to the container and are not exposed as Docker ports. The entrypoint initializes both stores on first start, waits for readiness, and supervises all three processes. The application receives `DATABASE_URL` and `REDIS_URL`; Redis is not yet used by messaging APIs.

Persistent data defaults to `/home/container/.lauwk`. Keep that directory on a persistent volume when running the image outside Pelican. It contains PostgreSQL data, Redis data and attachment chunk files under `attachments/`. Back up the database and attachment directory consistently. The application database role and separate PostgreSQL administrator credential are generated on first start. Their secrets are stored in mode-0600 files in the persistent data directory.

## Principles

- Private conversations and private groups only.
- No public channels, feeds or public content discovery.
- Security-first engineering: threat modelling, authorization, abuse controls and independent review.
- Data minimisation and transparent retention.
- No advertising or behavioural tracking.
- Rust for the server and future application components.

## Routes

| Route | Purpose | Status |
| --- | --- | --- |
| `/` | Public landing page | Available |
| `/app` | Account registration and login | Available (messaging UI pending) |
| `/mentions-legales` | Legal notice | Provisional; publisher details must be completed |
| `/confidentialite` | Privacy information | Provisional; must be finalized before service launch |
| `/conditions` | Terms | Provisional; must be finalized before service launch |
| `/healthz` | Container health check | Available |

The messaging API is authenticated and checks conversation membership independently of the web route. Its current server implementation is not proof of end-to-end encryption.

## Documentation

- [Pelican deployment and database persistence](docs/DEPLOY_PELICAN.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Authentication and account security](docs/AUTHENTICATION.md)
- [Private messaging transport and API](docs/PRIVATE_MESSAGING.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Cryptography requirements](docs/CRYPTOGRAPHY.md)
- [Isolated OpenMLS post-quantum prototype](crypto-prototype/README.md)
- [Privacy design](docs/PRIVACY.md)
- [Brand assets](docs/BRAND.md)
- [Security policy](SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

## License

Lauwk is distributed under the MIT License. See [LICENSE](LICENSE).

## Security status

Lauwk is not a production messaging service. The current API is transport groundwork only. No end-to-end encryption, post-quantum security or independent security audit is claimed until the complete client protocol and implementation have been implemented, tested and reviewed.
