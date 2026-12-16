<p align="center">
  <img src="assets/lauwk-logo.svg" alt="Lauwk duck mascot logo" width="180">
</p>

# Lauwk

**Website:** [https://lauwk.voxy-bot.xyz](https://lauwk.voxy-bot.xyz)

- **/** — public landing page.
- **/app** — pseudonym-based account, private discussions, invitation-only groups, calls and profile/security settings.

Lauwk is an open-source, privacy-focused messaging project for private one-to-one conversations and invitation-only groups. It is not a public social network: there are no public feeds, channels or content discovery.

## Project status

The web application includes pseudonym/password authentication, profile editing and avatar management, TOTP two-factor authentication, passkeys, connected-device management, account deletion, blocking, private discussions, invitation-based groups, message operations, encrypted attachments and WebRTC audio-call flows. Group members join only after accepting an invitation delivered as an encrypted card in a private direct conversation. The server stores opaque message envelopes and enforces conversation membership; it does not receive plaintext message content or client private keys.

The browser client integrates an isolated OpenMLS post-quantum prototype using ML-KEM-1024 and ML-DSA-87. This cryptographic implementation is still undergoing integration and interoperability validation; do not treat the current build as independently audited or production-certified. The server cannot prove that arbitrary client-supplied opaque bytes are encrypted.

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
| `/app` | Private messaging application | Available; cryptographic integration remains under validation |
| `/mentions-legales` | Legal notice | Provisional; publisher details must be completed |
| `/confidentialite` | Privacy information | Provisional; must be finalized before service launch |
| `/conditions` | Terms | Provisional; must be finalized before service launch |
| `/healthz` | Container health check | Available |

The messaging API is authenticated and checks conversation membership independently of the web route. Group invitations are not memberships: the invitee is added only after accepting the encrypted invitation card.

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

Lauwk is not yet a production messaging service. The browser client includes an experimental MLS-based end-to-end encryption implementation using a draft post-quantum ciphersuite, but this exact integration has not received an independent cryptographic audit. Do not treat it as certified post-quantum security or deploy it for high-risk communications. Production claims require interoperability, recovery, key verification, crash/replay testing, abuse controls and independent security review.
