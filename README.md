<p align="center">
  <img src="assets/lauwk-logo.svg" alt="Lauwk duck mascot logo" width="180">
</p>

# Lauwk

**Website:** [https://lauwk.voxy-bot.xyz](https://lauwk.voxy-bot.xyz)

- **/** — public landing page presenting Lauwk.
- **/app** — private messaging web application.

Lauwk is an independent, privacy-focused messaging project built around private one-to-one conversations and private groups. Its goals are end-to-end encryption by default, strong account and device security, minimal data collection, and no advertising or tracking.

**Project status:** early design and security-foundation stage. The project is committed to a Rust codebase for both the web client and future applications. Initial development will focus exclusively on the web version; native/desktop applications will follow once the web version is stable. The Rust web framework and cryptographic protocol have not yet been selected. Security properties described here are requirements, not claims of implemented functionality.

## Project principles

- Private conversations and private groups only — no public channels, feeds or public content discovery.
- End-to-end encryption as a baseline requirement for messages, attachments and calls.
- Security-first engineering: threat modelling, strict authorization, abuse controls and independent review.
- Data minimisation, transparent retention and no advertising or tracking.
- **Rust throughout:** web first; additional applications after web stability.

## Web routes

The public website and the authenticated product are separate surfaces on the same origin. The root path (/) is the public landing page; /app is the entry point to the messaging application. Authentication, session handling and access control must be enforced by the application/API and must never rely on the route being hidden.

## Development strategy

1. Build and secure the Rust web application first, mounted at /app.
2. Build the public landing page at / without exposing private application data.
3. Stabilise the web experience, API, security controls and user experience.
4. Reuse the Rust core and shared protocol implementation when developing additional applications.

The exact Rust web framework and client architecture will be selected through a documented architecture decision, considering browser support, WebAssembly constraints, cryptographic library compatibility and maintainability.

## Documentation

- [Architecture](docs/ARCHITECTURE.md)
- [Threat model](docs/THREAT_MODEL.md)
- [Cryptography requirements](docs/CRYPTOGRAPHY.md)
- [Privacy design](docs/PRIVACY.md)
- [Brand assets and app icon guidelines](docs/BRAND.md)
- [Security policy](SECURITY.md)
- [Development roadmap](docs/ROADMAP.md)
- [Contributing](CONTRIBUTING.md)

## Important

Lauwk is not yet a production messaging service. It must not be described as audited, post-quantum secure or end-to-end encrypted until those properties are implemented, tested and independently reviewed.
