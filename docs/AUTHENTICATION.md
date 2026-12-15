# Account authentication

## Current scope

The account layer supports pseudonym/password registration, login, current-session lookup and logout. The messaging layer adds registered devices and binds each messaging session to one active device. Password reset, MFA/passkeys, authenticated QR pairing, device-to-device transfer and account deletion are not yet implemented. Lauwk does not request, store or use email addresses for accounts.

## HTTP API

All endpoints are same-origin and use JSON except logout's empty 204 response.

| Method | Path | Purpose |
| --- | --- | --- |
| POST | /api/auth/register | Create account and start a session |
| POST | /api/auth/login | Authenticate and start a session |
| POST | /api/auth/logout | Revoke the current session |
| GET | /api/auth/me | Return the current authenticated account |

Registration and login both accept username and password. Pseudonyms are normalized to lowercase and must be 3–24 ASCII characters using letters, digits, dot, hyphen or underscore. No email address is requested or stored. Unknown JSON fields are rejected. The request body limit is 16 KiB. Passwords must contain at least 12 bytes and no more than 1,024 bytes.

## Database

The embedded SQLx migration creates:
- users: account identifier, unique normalized pseudonym, Argon2id verifier and account disable timestamp.
- sessions: account reference, SHA-256 digest of the opaque session token, optional device binding, creation and expiry timestamps.
- auth_rate_limits: hashed action/pseudonym buckets and a 15-minute attempt window.

All untrusted values are passed using SQLx .bind() parameters. SQL text is static. Do not interpolate account input into SQL, and do not use user-controlled table or column identifiers.

## Passwords and sessions

Passwords use Argon2id with 19 MiB memory, two iterations and one lane, with a unique random salt. Hashing and verification run in Tokio's blocking pool, with at most four concurrent Argon2 operations per process.

A session token is generated from 32 bytes of operating-system randomness and encoded as URL-safe Base64. The raw token is only sent in a cookie; PostgreSQL stores its SHA-256 digest. The cookie is HttpOnly, SameSite=Lax, Secure by default, scoped to /, and expires after 30 days. Logout deletes the server-side session row.

## CSRF and abuse controls

POST endpoints require an exact Origin match against PUBLIC_ORIGIN. The cookie is SameSite=Lax. Authentication attempts are rate-limited per normalized pseudonym and action: five registrations or ten login attempts per 15-minute window. A process-local semaphore bounds concurrent password hashing. A successful login starts an unbound session. The client must register a device through `POST /api/devices`; this binds that session to the new device. All messaging API routes require a session bound to an active device. Revoking a device expires every session bound to it. Each browser/app session is bound to one device; secure QR-based pairing is future work.

The pseudonym-based limiter does not replace edge-level IP/network abuse protection. The deployment must use HTTPS and keep COOKIE_SECURE=true.

## Outstanding work before public launch

- Design secure password recovery and account deletion.
- Add MFA/passkeys, secure QR-based device pairing and account/session management.
- Add edge-level network throttling and abuse monitoring.
- Add database-backed integration tests, migration/restore tests and an independent security review.
- Complete privacy/legal notices for the actual account data collected and retention periods.
