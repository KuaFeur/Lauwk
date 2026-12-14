# Security policy

## Reporting a vulnerability

Please do not publish exploitable vulnerabilities in public issues.

Until a dedicated security contact is published, use GitHub's **Report a vulnerability** flow for this repository (Security tab → Advisories → Report a vulnerability), if available. If that option is unavailable, contact the repository owner privately through a verified channel. Do not include exploit details in a public discussion.

Please include:

- Affected component, version or commit.
- Impact and realistic attack scenario.
- Reproduction steps or a minimal proof of concept.
- Any suggested mitigation.

Do not access, modify, delete or exfiltrate other people's data; do not perform denial-of-service testing against production systems; and stop testing if you encounter real user data.

## Response expectations

This project is at an early stage and does not yet promise a fixed response SLA. Reports will be triaged, acknowledged where possible, and prioritised by severity and exploitability. Coordinated disclosure is requested: allow maintainers reasonable time to investigate, fix and prepare an advisory before public disclosure.

## Security scope

In scope: authentication, authorisation, cryptographic protocol and key handling, data exposure, injection, request parsing, rate limiting, denial-of-service weaknesses, dependency/build pipeline and device/session management.

Out of scope: social engineering unrelated to the project, vulnerabilities in unsupported third-party services, and reports based only on missing security headers without a demonstrated impact.

## Security claims

Do not describe Lauwk as audited, certified, quantum-proof or production-secure unless evidence supporting that exact claim is published.
