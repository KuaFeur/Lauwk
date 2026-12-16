# Security-first development roadmap

This roadmap tracks the staged Rust delivery plan. Items are not complete merely because documentation exists; each requires review and evidence.

## Platform strategy

- [x] Commit to Rust for the web application and future applications.
- [x] Make the web version the sole initial development target.
- [x] Define `/` as the public landing page and `/app` as the messaging application entry point.
- [x] Select the initial web server stack (Axum and Tokio).
- [x] Bundle PostgreSQL 19 and Redis 8.12.2 in the development/runtime image.
- [x] Define the initial account/session schema and SQLx migrations.
- [x] Define initial private messaging tables and bounded attachment storage.
- [ ] Define long-term messaging retention and backup/restore operations.
- [ ] Specify Redis use, persistence and eviction policies.
- [ ] Define measurable web stability and security gates.

## 1. Architecture and threat model

- [x] Publish an initial logical architecture.
- [x] Identify assets, trust boundaries and principal threats.
- [x] Record Rust-first and web-first delivery strategy.
- [x] Document the initial Axum/Tokio, PostgreSQL and Redis runtime.
- [x] Document messaging API authorization and storage boundaries.
- [ ] Review the threat model with an independent security specialist.
- [ ] Record architecture decision records for cryptographic protocol, schema retention and production topology.

## 2. Cryptographic protocol

- [x] Publish protocol requirements and evaluation candidates.
- [x] Assess the MIT/AGPL compatibility issue for Signal's SPQR/libsignal implementation.
- [ ] Decide whether to preserve MIT or approve a separate/changed licensing arrangement.
- [ ] Select an established, maintained and independently reviewed complete protocol implementation.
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
- [x] Run Rust formatting, compilation and strict Clippy checks in CI.
- [x] Add Docker build and runtime smoke tests.
- [x] Add messaging API smoke tests for conversations, messages, reactions and attachments.
- [ ] Add dependency auditing (`cargo audit` / `cargo deny`) after dependency policy is defined.
- [ ] Protect release workflows and signing keys.
- [ ] Require passing checks and human review before release.

## 5. Implementation gates

- [x] Implement the public landing page at `/` and account entry point at `/app`.
- [x] Implement pseudonym-only registration, login, logout and session validation.
- [x] Implement profile editing, avatar upload, TOTP 2FA, passkeys, device management, blocking and account deletion.
- [x] Implement authenticated device registry and revocation API.
- [x] Implement direct conversations and private groups with encrypted DM invitations and explicit acceptance.
- [x] Implement message send, bounded history, edit, deletion tombstones and replies.
- [x] Implement opaque reaction envelopes.
- [x] Implement resumable 500 MB chunked attachment transfer with integrity checks.
- [x] Integrate the experimental browser MLS/WASM client, encrypted IndexedDB snapshots and local encrypted message cache.
- [x] Implement the first-version web UI for discussions, calls, profile, devices and blocked accounts.
- [x] Implement WebRTC audio-call signalling and recent-call history.
- [ ] Complete independent review and production hardening of the experimental MLS client and encrypted local storage.
- [ ] Complete real-time delivery and notifications (the current inbox/history uses polling).
- [ ] Implement authenticated QR-based device pairing, key verification/transparency and secure recovery.
- [x] Integrate the first MLS member-removal/rekey workflow for account deletion and device revocation, with server-side send gating and recoverable pending commits.
- [ ] Complete adversarial testing of multi-device races, offline commit delivery, revocation and every rekey/recovery edge case.
- [ ] Add message abuse quotas and per-network/IP controls.
- [ ] Expand automated security, fuzz, abuse, offline MLS commit recovery and cross-account isolation tests beyond the current CI smoke suite.
- [ ] Define web stability criteria and meet them.
- [ ] Run an external penetration test.
- [ ] Resolve critical/high findings before public launch.
- [ ] Begin additional Rust applications only after web stability is accepted.

## Release rule

No production release may claim end-to-end or post-quantum security until the complete client protocol is implemented, tested and independently reviewed. A passing transport/API smoke test is not a cryptographic proof.
