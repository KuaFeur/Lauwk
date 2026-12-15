# Contributing to Lauwk

Lauwk is an early-stage privacy-focused private messaging project. Security and correctness take priority over feature velocity.

## Before contributing

- Read [the architecture](docs/ARCHITECTURE.md), [threat model](docs/THREAT_MODEL.md) and [cryptography requirements](docs/CRYPTOGRAPHY.md).
- Read the [MIT License](LICENSE).
- For security vulnerabilities, follow [SECURITY.md](SECURITY.md), not a public issue.
- Discuss major architecture or protocol changes before implementing them.

## Contribution requirements

- By submitting a contribution, you confirm that you have the right to submit it and that it does not knowingly infringe third-party rights.
- Contributions included in the project are distributed under the MIT License.
- Use Rust for application and shared core code.
- Keep browser-specific and server-only capabilities separated.
- Keep changes focused and explain the security impact.
- Never add custom cryptography or substitute an unaudited primitive.
- Never log plaintext messages, secrets, credentials or private keys.
- Validate and bound all untrusted input.
- Enforce authorization on the server for every protected operation.
- Add tests for authorization boundaries, abuse limits and failure cases.
- Document new data collection, retention and third-party services.
- Do not add analytics, advertising SDKs or tracking without explicit project approval.
- Do not introduce application-platform work before the web-first stability milestone without prior agreement.

## Current development status

The Rust language and web-first rollout are decided. The Rust web framework, server runtime, WASM boundary and cryptographic protocol remain subject to documented architecture decisions.

## How to submit

1. Open an issue to discuss substantial changes before implementation.
2. Submit a focused pull request with tests and a clear description.
3. Identify any third-party code, assets or dependencies and their licenses.
4. Wait for maintainer review and explicit approval before considering the contribution accepted.
