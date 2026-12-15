# Security-first development roadmap

This roadmap tracks the five foundation priorities and the staged Rust delivery plan. Items are not complete merely because documentation exists; each requires review and evidence.

## Platform strategy

- [x] Commit to Rust for the web application and future applications.
- [x] Make the web version the sole initial development target.
- [x] Define `/` as the public landing page and `/app` as the messaging application entry point.
- [x] Select the initial web server stack (Axum and Tokio).
- [x] Bundle PostgreSQL 19 and Redis 8.12.2 in the development/runtime image.
- [x] Define the initial account/session schema and SQLx migrations.
- [ ] Define messaging data ownership and retention.
- [ ] Specify Redis use, persistence and eviction policies.
- [ ] Define measurable web stability and security gates.
- [ ] Start additional applications only after the web version meets those gates.

## 1. Architecture and threat model

- [x] Publish an initial logical architecture.
- [x] Identify assets, trust boundaries and principal threats.
- [x] Record Rust-first and web-first delivery strategy.
- [x] Document the initial Axum/Tokio, PostgreSQL and Redis runtime.
- [ ] Review the threat model with an independent security specialist.
- [ ] Record architecture decision records (ADRs) for schema, Redis roles and production topology.

## 2. Cryptographic protocol

- [x] Publish protocol requirements and evaluation candidates.
- [ ] Select established protocols and maintained Rust-compatible implementations.
- [ ] Verify browser/WASM compatibility and secure key storage constraints.
- [ ] Specify identity, devices, 1:1 sessions, groups and key lifecycle.
- [ ] Specify attachments, voice/video calls and recovery.
- [ ] Assess hybrid post-quantum migration and downgrade resistance.
- [ ] Obtain independent cryptographic review.

## 3. Security policy and vulnerability handling

- [x] Add a repository security policy.
- [ ] Configure a private vulnerability reporting channel.
- [ ] Define severity triage and response targets.
- [ ] Establish coordinated disclosure and security advisory process.
- [ ] Publish incident response and key-compromise procedures.

## 4. CI and supply-chain controls

- [x] Add a pull-request dependency review workflow.
- [x] Add Dependabot updates for GitHub Actions.
- [ ] Add Rust formatting checks (`cargo fmt --check`).
- [ ] Add Rust linting (`cargo clippy`) with an agreed warning policy.
- [ ] Add tests and dependency auditing (`cargo audit` / `cargo deny`, after dependency policy is defined).
- [ ] Protect release workflows and signing keys.
- [ ] Require passing checks and human review before release.

## 5. Implementation gates

- [ ] Establish Rust workspace and web application skeleton.
- [x] Implement the public landing page at `/` and the account entry point at `/app`.
- [ ] Implement private messaging UI and APIs.
- [ ] Verify that route separation does not bypass API, session or resource authorization.
- [x] Build initial account registration, login, logout and session validation.
- [ ] Add email verification, recovery, MFA/passkeys and device foundations.
- [ ] Implement conversation-level authorization when messaging resources are introduced.
- [ ] Implement rate limits, payload limits and explicit HTTP 429 behaviour.
- [ ] Add automated security, fuzz, abuse and isolation tests, including database-backed authentication integration tests.
- [ ] Define web stability criteria and meet them.
- [ ] Run an external penetration test.
- [ ] Resolve critical/high findings before public launch.
- [ ] Begin additional Rust applications only after web stability is accepted.

## Release rule

No production release may claim end-to-end or post-quantum security until the relevant protocol is implemented, tested and independently reviewed. A documentation milestone is not proof of implementation.
