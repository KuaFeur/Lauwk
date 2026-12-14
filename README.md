# Lauwk

Lauwk is an independent, privacy-focused messaging project built around private one-to-one conversations and private groups. Its goals are end-to-end encryption by default, strong account and device security, minimal data collection, and no advertising or tracking.

**Project status:** early design and security-foundation stage. The technology stack and cryptographic protocol have not yet been selected. Security properties described here are requirements, not claims of implemented functionality.

## Project principles

- Private conversations and private groups only — no public channels, feeds or public content discovery.
- End-to-end encryption as a baseline requirement for messages, attachments and calls.
- Security-first engineering: threat modelling, strict authorization, abuse controls and independent review.
- Data minimisation, transparent retention and no advertising or tracking.
- Android, web, Windows and Linux are intended client platforms.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Cryptography requirements](docs/CRYPTOGRAPHY.md)
- [Privacy design](docs/PRIVACY.md)
- [Security policy](SECURITY.md)
- [Development roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

## Important

Lauwk is not yet a production messaging service. It must not be described as audited, post-quantum secure or end-to-end encrypted until those properties are implemented, tested and independently reviewed.
