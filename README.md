<p align="center">
  <img src="assets/lauwk-logo.svg" alt="Lauwk duck mascot logo" width="180">
</p>

# Lauwk

**Website:** [https://lauwk.voxy-bot.xyz](https://lauwk.voxy-bot.xyz)

- **/** — public landing page.
- **/app** — pseudonym-based account registration and login; private messaging is under development.

Lauwk is an open-source, privacy-focused messaging project for private one-to-one conversations and invitation-only groups. It is not a public social network: there are no public feeds, channels or content discovery.

## Project status

The public landing page and legal-information pages are served by Rust/Axum. The initial account foundation (pseudonym-only registration, login, logout and sessions) is implemented. The first private-messaging database migration now defines devices, public key-bundle storage, private conversations, membership and opaque encrypted-message envelopes; messaging APIs and client-side cryptography are not yet implemented. The project is developed web-first; native and desktop clients are planned after the web application is stable.

The project aims for end-to-end encryption by default, strong account and device security, data minimisation, and no advertising or behavioural tracking. These are engineering goals, not claims that those protections are already implemented.

## Runtime stack

The published Docker image bundles the following processes:

- Lauwk web server (Rust/Axum), listening on `PORT` (default `6410`).
- PostgreSQL **19**, listening only on `127.0.0.1:5432`.
- Redis **8.12.2**, listening only on `127.0.0.1:6379`.

PostgreSQL and Redis are private to the container and are not exposed as Docker ports. The entrypoint initializes both stores on first start, waits for readiness, and supervises all three processes. The application receives `DATABASE_URL` and `REDIS_URL` for future development. The current landing page does not yet use either database.

Persistent data defaults to `/home/container/.lauwk`. Keep that directory on a persistent volume when running the image outside Pelican. The application database role and separate PostgreSQL administrator credential are generated on first start. Their secrets are stored in mode-0600 files in the persistent data directory and reused on later starts. The application receives only the restricted role's `DATABASE_URL`, never the administrator credential.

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
| `/app` | Account registration and login | Available (messaging pending) |
| `/mentions-legales` | Legal notice | Provisional; publisher details must be completed |
| `/confidentialite` | Privacy information | Provisional; must be finalized before accounts or messaging |
| `/conditions` | Terms | Provisional; must be finalized before service launch |
| `/healthz` | Container health check | Available |

The `/app` route is a sign-in surface, not an authorization boundary. Every future API, WebSocket and private conversation resource must enforce authentication and conversation-level authorization independently.

## Development

Requirements: Rust stable with edition 2024 support and a PostgreSQL 19 database.

Set DATABASE_URL to a restricted application database role, PUBLIC_ORIGIN to the exact browser origin, and COOKIE_SECURE=true when using HTTPS. The application applies embedded SQLx migrations at startup.

```sh
DATABASE_URL='postgresql://lauwk:password@127.0.0.1:5432/lauwk' PUBLIC_ORIGIN='http://localhost:6410' COOKIE_SECURE=false cargo run
```

The standalone Rust development command runs only the web process and requires PostgreSQL to be started separately. For the complete bundled runtime, build and run the Docker image.

## Documentation

- [Pelican deployment and database persistence](docs/DEPLOY_PELICAN.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Authentication and account security](docs/AUTHENTICATION.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Cryptography requirements](docs/CRYPTOGRAPHY.md)
- [Privacy design](docs/PRIVACY.md)
- [Brand assets](docs/BRAND.md)
- [Security policy](SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

## License

Lauwk is distributed under the MIT License. See [LICENSE](LICENSE).

## Security status

Lauwk is not a production messaging service. The messaging migration is transport groundwork only. No end-to-end encryption, post-quantum security or independent security audit is claimed until the complete protocol and client implementation have been implemented, tested and reviewed.
