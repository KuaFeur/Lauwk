<p align="center">
  <img src="assets/lauwk-logo.svg" alt="Lauwk duck mascot logo" width="180">
</p>

# Lauwk

**Website:** [https://lauwk.voxy-bot.xyz](https://lauwk.voxy-bot.xyz)

- **/** — public landing page.
- **/app** — application entry point; currently an explicit development placeholder.

Lauwk is an open-source, privacy-focused messaging project for private one-to-one conversations and invitation-only groups. It is not a public social network: there are no public feeds, channels or content discovery.

## Project status

The public landing page and legal-information pages are served by a Rust/Axum application. The messaging product is not yet available. The project is developed web-first; native and desktop clients are planned after the web application is stable.

The project aims for end-to-end encryption by default, strong account and device security, data minimisation, and no advertising or behavioural tracking. These are engineering goals, not claims that those protections are already implemented.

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
| `/app` | Messaging application entry point | Placeholder |
| `/mentions-legales` | Legal notice | Provisional; publisher details must be completed |
| `/confidentialite` | Privacy information | Provisional; must be finalized before accounts or messaging |
| `/conditions` | Terms | Provisional; must be finalized before service launch |
| `/healthz` | Container health check | Available |

The `/app` route is not an authentication boundary. When the application is implemented, every API, session, WebSocket and private resource must enforce authentication and conversation-level authorization independently.

## Development

Requirements: Rust stable with edition 2024 support.

```sh
cargo run
```

The server listens on `0.0.0.0:6410` by default. Override the port with `PORT`.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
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

Lauwk is not a production messaging service. No end-to-end encryption, post-quantum security or independent security audit is claimed until the relevant functionality has been implemented, tested and reviewed.
