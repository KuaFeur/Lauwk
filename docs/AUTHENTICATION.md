# Account authentication and security

## Current scope

Lauwk supports pseudonym/password registration and login, session revocation, profile editing, avatar management, TOTP two-factor authentication, WebAuthn passkeys, connected-device management, blocking and account deletion. Lauwk does not request, store or use email addresses for accounts. Password reset and account recovery are not implemented.

## HTTP API

All endpoints are same-origin and use JSON except empty 204 responses.

| Method | Path | Purpose |
| --- | --- | --- |
| POST | `/api/auth/register` | Create account and start a session |
| POST | `/api/auth/login` | Authenticate with password and optional OTP |
| POST | `/api/auth/logout` | Revoke the current session |
| GET | `/api/auth/me` | Return the current authenticated account |
| DELETE | `/api/auth/account` | Permanently disable/delete the account identity and revoke sessions |
| GET/PATCH | `/api/auth/profile` | Read or change the pseudonym/profile |
| PUT/DELETE | `/api/auth/profile/avatar` | Upload or remove a PNG/JPEG/WebP avatar |
| POST | `/api/auth/2fa/totp/setup` | Create a pending TOTP secret |
| POST | `/api/auth/2fa/totp/enable` | Verify and enable TOTP |
| POST | `/api/auth/2fa/totp/disable` | Verify and disable TOTP |
| GET | `/api/auth/passkeys` | List registered passkeys |
| POST | `/api/auth/passkeys/register/start` | Start WebAuthn registration |
| POST | `/api/auth/passkeys/register/finish` | Verify and store a passkey |
| DELETE | `/api/auth/passkeys/{id}` | Remove a passkey |
| POST | `/api/auth/passkeys/auth/start` | Start passkey authentication |
| POST | `/api/auth/passkeys/auth/finish` | Verify a passkey and start a session |

Registration and password login accept username and password. When TOTP is enabled, login additionally requires a six-digit OTP code. Passkeys provide an alternative WebAuthn authentication flow. Pseudonyms are normalized to lowercase and must be 3–24 ASCII characters using letters, digits, dot, hyphen or underscore. No email address is requested or stored. Unknown JSON fields are rejected. Passwords must contain at least 12 bytes and no more than 1,024 bytes.

## Database

The SQLx migrations create:
- `users`: immutable account UUID, unique normalized pseudonym, Argon2id verifier, profile/avatar fields, TOTP state and account-disable timestamp.
- `sessions`: account reference, SHA-256 digest of the opaque session token, optional device binding, creation and expiry timestamps.
- `auth_rate_limits`: hashed action/pseudonym buckets and a 15-minute attempt window.
- `passkeys` and `passkey_challenges`: WebAuthn credential records and expiring ceremony state.
- Device and messaging tables: active device registry, public KeyPackages and conversation membership.

All untrusted values are passed using SQLx bind parameters. SQL text is static. Do not interpolate account input into SQL.

## Passwords and sessions

Passwords use Argon2id with 19 MiB memory, two iterations and one lane, with a unique random salt. Hashing and verification run in Tokio's blocking pool, with at most four concurrent Argon2 operations per process.

A session token is generated from 32 bytes of operating-system randomness and encoded as URL-safe Base64. The raw token is only sent in an HttpOnly cookie; PostgreSQL stores its SHA-256 digest. The cookie is SameSite=Lax, Secure by default, scoped to /, and expires after 30 days. Logout deletes the server-side session row.

## TOTP and passkeys

TOTP uses RFC 6238 with six-digit, 30-second SHA-1 codes. The secret is encrypted at rest using a key derived from the account password and bound to the immutable account UUID. Setup requires password confirmation and a valid first OTP code. When TOTP is enabled, password login and account deletion require a valid OTP.

Passkeys use WebAuthn with the relying-party ID derived from `PUBLIC_ORIGIN`. Registration and authentication challenges are stored server-side with an expiry and bound to the relevant account/ceremony. Passkey login is an alternative strong authentication method. Password reset, recovery codes and cross-device passkey recovery are not implemented.

## CSRF and abuse controls

State-changing authentication endpoints require an exact Origin match against `PUBLIC_ORIGIN`. The cookie is SameSite=Lax. Authentication attempts are rate-limited per normalized pseudonym and action: five registrations or ten password-login attempts per 15-minute window. A process-local semaphore bounds concurrent password hashing.

The pseudonym-based limiter does not replace edge-level IP/network abuse protection. No general per-IP/network rate limiter is implemented. The deployment must use HTTPS and keep `COOKIE_SECURE=true`.

## Device sessions

A successful password or passkey login starts a session. The client registers a device through `POST /api/devices`; this binds that session to the new device. Messaging API routes require a session bound to an active device. Revoking a device expires every session bound to it and removes its public KeyPackage. A secure QR-based pairing flow, key transparency and independent device verification remain incomplete.

## Account deletion and identity isolation

Account deletion requires password confirmation and, when TOTP is enabled, a valid OTP. The transaction:
- Replaces the pseudonym with a unique tombstone and disables the immutable account UUID.
- Revokes sessions and devices and removes public KeyPackages.
- Removes passkeys, pending WebAuthn challenges, avatar data and TOTP secrets.
- Ends active calls and removes call signalling.
- Revokes pending group invitations, transfers ownership of groups to the earliest remaining active member and removes the deleted account's active conversation/device membership.
- Releases the original pseudonym for reuse.

Old messages and conversation records remain as ciphertext/history for the other participants. A later account reusing the same pseudonym receives a new UUID and does not inherit the previous account's conversations or device keys. The UI displays deleted identities as “Utilisateur inconnu” where a former participant is referenced.

## Outstanding work before public launch

- Secure password reset and account/key recovery.
- Recovery codes and robust recovery for TOTP/passkeys.
- Secure QR-based device pairing, key verification and key transparency.
- Edge-level network throttling, abuse monitoring and general message-rate quotas.
- Database backup/restore and retention tests.
- Independent security review and external penetration testing.
- Complete privacy/legal notices for the actual account data collected and retention periods.
