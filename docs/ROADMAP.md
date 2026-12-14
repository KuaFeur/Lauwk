# Security-first development roadmap

This roadmap tracks the five foundation priorities. Items are not complete merely because documentation exists; each requires review and evidence.

## 1. Architecture and threat model

- [x] Publish an initial logical architecture.
- [x] Identify assets, trust boundaries and principal threats.
- [ ] Select backend, client, storage and delivery technologies.
- [ ] Review the threat model with an independent security specialist.
- [ ] Record architecture decision records (ADRs).

## 2. Cryptographic protocol

- [x] Publish protocol requirements and evaluation candidates.
- [ ] Select established protocols and maintained implementations.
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
- [ ] Choose application ecosystems after the stack is approved.
- [ ] Add language-specific SAST, secret scanning and dependency auditing.
- [ ] Protect release workflows and signing keys.
- [ ] Require passing checks and human review before release.

## 5. Implementation gates

- [ ] Build authentication, authorisation and device foundations.
- [ ] Implement rate limits, payload limits and explicit HTTP 429 behaviour.
- [ ] Add automated security, fuzz, abuse and isolation tests.
- [ ] Run an external penetration test.
- [ ] Resolve critical/high findings before public launch.

## Release rule

No production release may claim end-to-end or post-quantum security until the relevant protocol is implemented, tested and independently reviewed. A documentation milestone is not proof of implementation.
