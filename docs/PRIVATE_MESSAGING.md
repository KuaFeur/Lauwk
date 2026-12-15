# Private messaging transport and API

**Status:** the authenticated server-side transport API and database schema are implemented. The web messaging interface, client-side encryption, post-quantum handshake/ratchet, group rekeying, and real-time delivery are not implemented. This is not yet a usable or production-ready encrypted messenger.

## Security boundary

The server is designed to relay opaque client-generated envelopes. It does not decrypt them, but the current API cannot prove that a client actually encrypted its data. A malicious or unfinished client could submit plaintext bytes. Until the client cryptographic implementation is integrated, no end-to-end encryption claim is valid and the UI must not send real user content through these endpoints.

- Message bodies, reaction payloads and group metadata are stored as opaque byte envelopes.
- Device bundles contain public protocol material only.
- Private identity keys, KEM secret keys, ratchet state, attachment keys and plaintext must remain on user devices.
- The server must never generate conversation content keys or accept a plaintext message field.
- Every conversation operation authenticates the session and checks active membership.
- Every message/reaction/upload write binds the sending device to the authenticated account.
- A revoked device cannot publish new messages or reactions.
- Group membership changes require client-side cryptographic rekeying. The current API only creates the initial membership set; it does not yet support adding/removing members.

## Database migrations

Migrations 0003–0006 define:

| Table | Purpose |
| --- | --- |
| `devices` | Account-owned devices and revocation timestamps |
| `device_key_bundles` | Bounded public key bundles and protocol version |
| `conversations` | Direct/group conversation metadata; group metadata is an opaque envelope |
| `conversation_members` | Membership and owner/member role |
| `direct_conversation_pairs` | Canonical pair uniqueness for direct conversations |
| `encrypted_messages` | Opaque message envelope, sender/device binding, reply reference and edit/delete state |
| `message_reactions` | Opaque reaction envelopes, actor/device binding and idempotency |
| `attachments` | Upload state, size, chunk count and whole-file digest |
| `attachment_chunks` | Per-chunk size and SHA-256 metadata; chunk bytes live on persistent storage |
| `message_attachments` | Links a completed attachment to one message |

No filename, MIME type, message plaintext, reaction text, private key or attachment key is stored in these tables. Conversation membership, sender IDs, timestamps, message relationships, file sizes and transfer metadata remain visible to the server.

## HTTP API

All routes are same-origin and require the existing `lauwk_session` cookie. State-changing requests also require the exact configured `Origin`. Responses use `Cache-Control: private, no-store`.

### Devices

- `GET /api/devices` — list the authenticated user's active devices and public bundles.
- `POST /api/devices` — register a device and publish its bounded public bundle. This binds the current unbound session to that device.
- `DELETE /api/devices/{device_id}` — revoke one of the authenticated user's devices and immediately expire all sessions bound to it.
- `GET /api/users/{username}/devices` — retrieve another user's active public device bundles.

Messaging API sessions must be bound to an active device. A newly authenticated session is initially unbound and cannot read or mutate messaging resources until it registers a device. Each session is bound to one device; revoking that device expires its sessions. A secure QR-based pairing flow, key transparency, signed bundle rotation and independent verification are still missing.

### Conversations

- `GET /api/conversations` — list conversations for the authenticated user, including active members.
- `POST /api/conversations/direct` — create or retrieve the unique direct conversation for a pseudonym.
- `POST /api/conversations/group` — create a private group with an encrypted metadata envelope and up to 100 members, including the owner.

The group metadata envelope is opaque. Group member addition/removal and authenticated membership-change events are not implemented.

### Messages

- `GET /api/conversations/{conversation_id}/messages` — fetch a bounded page of up to 50 messages, with an optional `before` message cursor.
- `POST /api/conversations/{conversation_id}/messages` — publish an opaque envelope, optional reply reference and up to 32 completed attachments.
- `PATCH /api/messages/{message_id}` — replace the sender's current envelope; only the original sender may edit.
- `DELETE /api/messages/{message_id}` — create a deletion tombstone; only the original sender may delete. Reactions are removed and attached files become unavailable.

A reply is represented by a message ID in the same conversation. The quoted text/preview must be included in the encrypted client envelope, not sent as plaintext metadata. Edits replace the current envelope; edit history is not currently exposed.

### Reactions

- `GET /api/messages/{message_id}/reactions` — retrieve opaque reaction envelopes for an active message.
- `POST /api/messages/{message_id}/reactions` — add a reaction envelope from an active device.
- `DELETE /api/reactions/{reaction_id}` — remove the authenticated user's reaction.

The server cannot read or deduplicate semantic reaction types because reaction content is opaque.

### Attachments (up to 500 MB)

- `POST /api/attachments/uploads` — create an upload.
- `PUT /api/attachments/uploads/{upload_id}/chunks/{index}` — upload one binary chunk.
- `GET /api/attachments/uploads/{upload_id}` — inspect uploaded chunks and resume an incomplete upload.
- `POST /api/attachments/uploads/{upload_id}` — finalize and verify the whole-file SHA-256 digest.
- `GET /api/attachments/{attachment_id}/chunks/{index}` — download one chunk, only for an active conversation member and only after the attachment is linked to a message.

Transfer properties:

- Maximum stored payload: **500,000,000 bytes (500 MB decimal)**.
- Fixed chunk size: **4 MiB**; the final chunk may be smaller.
- At most five incomplete uploads per user.
- Incomplete uploads expire after 24 hours and are cleaned during a later upload creation.
- Each chunk is checked against its stored SHA-256 digest; finalization verifies the SHA-256 digest of the complete byte stream.
- Re-uploading an identical chunk is idempotent; a different payload for an existing chunk is rejected.
- The server stores chunks under `DATA_DIR/attachments/{uuid}`; chunk writes are synced before their database records are committed. Startup reconciliation removes orphan/deleted directories, expires incomplete uploads and marks ready attachments unavailable if chunk files are missing or have incorrect lengths. The Pelican data volume must be persistent and included in backup/restore procedures.
- Completed files remain available until their owning message is deleted.
- The server stores no filename, MIME type or plaintext attachment key.

The upload API treats the bytes as opaque. It does **not** encrypt files itself or verify that the client encrypted them. The future client must encrypt each chunk before upload and keep the attachment key and original file metadata inside the message's encrypted envelope. Chunking avoids buffering a 500 MB file in RAM.

## Authorization and consistency rules

1. A direct conversation is unique per unordered account pair.
2. Every history read and message write requires active conversation membership.
3. Every write binds the device to the authenticated user and rejects revoked devices.
4. Message IDs are also used as client idempotency IDs per device.
5. Replies must reference an undeleted message in the same conversation.
6. Only the original sender may edit or delete a message.
7. Attachments must be complete, uploaded by the sender, and belong to the same conversation before they can be attached.
8. An attachment cannot be linked to more than one message.
9. A download requires active membership and a live message-attachment link.
10. Deleting a message removes its reactions, detaches its files, marks the files deleted and removes their chunk directory.

## Current limitations and release blockers

- No browser messaging UI is connected to these endpoints yet.
- No client-side encryption implementation is integrated.
- No PQXDH/ML-KEM handshake, Double/Triple Ratchet or SPQR/ML-KEM Braid is integrated.
- No authenticated multi-device pairing, key transparency, key verification UI or secure recovery.
- No group membership-change protocol or group rekeying.
- No WebSocket/SSE real-time delivery, push notifications or delivery receipts.
- No independent cryptographic or penetration-test audit.
- No per-IP/network message throttling or general message-rate quotas yet.
- CI smoke tests use opaque fixture bytes to test relay/storage mechanics; they do not prove encryption.

Do not deploy this as a user-facing messaging service until the client protocol, user interface, abuse controls, retention/backup operations and independent security review are complete.
