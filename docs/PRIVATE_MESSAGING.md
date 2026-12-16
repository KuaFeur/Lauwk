# Private messaging, groups and transport

**Status:** the web application, authenticated messaging API and browser-facing MLS/WASM client are integrated. The cryptographic implementation is experimental and has not received an independent security audit. CI verifies compilation and selected protocol/API flows; it does not certify production security.

## Security boundary

The server relays opaque client-generated envelopes. It does not hold MLS private keys or decrypt message content. It cannot prove that arbitrary client-supplied bytes are valid ciphertext.

- The browser client uses OpenMLS with the draft `MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87` ciphersuite and the libcrux provider.
- The selected suite uses ML-KEM-1024, ML-DSA-87, AES-256-GCM and SHA-512.
- The application uses a separate local unlock passphrase; it is not sent to the server.
- Encrypted MLS state snapshots and a locally encrypted message cache are stored in IndexedDB.
- The client persists updated MLS state before sending outbound messages or acknowledging inbound state-changing events.
- Attachments are encrypted in the browser before chunked upload. Attachment keys and file metadata travel inside encrypted message content.
- Group invitations are sent as encrypted invitation cards in direct conversations. An invitee becomes a group member only after explicit acceptance.
- The server still sees account/device identifiers, conversation membership, sender IDs, timestamps, message relationships, file sizes and transfer metadata.

This is not a claim of independently verified end-to-end or post-quantum security. The ciphersuite is draft-based and OpenMLS is a release candidate. See [Cryptography](CRYPTOGRAPHY.md) and [the cryptographic runtime notes](../crypto-prototype/README.md).

## Database migrations

Migrations 0003–0019 define:

| Table | Purpose |
| --- | --- |
| `devices` | Account-owned devices and revocation timestamps |
| `device_key_bundles` | Public device KeyPackages and protocol version |
| `conversations` | Direct/group conversation metadata |
| `conversation_members` | Active membership and owner/member role |
| `direct_conversation_pairs` | Canonical pair uniqueness for direct conversations |
| `encrypted_messages` | Opaque message envelope, sender/device binding, optional target device, replies and edit/delete state |
| `message_reactions` | Opaque reaction envelopes, actor/device binding and idempotency |
| `attachments` | Upload state, size, chunk count and whole-file digest |
| `attachment_chunks` | Per-chunk size and SHA-256 metadata; chunk bytes live on persistent storage |
| `message_attachments` | Links a completed attachment to one message |
| `user_blocks` | Account-level block relationships |
| `conversation_devices` | Device membership in an MLS conversation |
| `conversation_device_join_locks` | Serializes concurrent device-join operations |
| `group_invitations` | Pending, accepted, declined, revoked and expiring group invitations |
| `group_member_removal_events` | Pending MLS device removals, exclusive short-lived claims and completion records for account deletion/device revocation |

No filename, MIME type, message plaintext, reaction text, private key or attachment key is stored in these tables.

## HTTP API

All routes are same-origin and use the `lauwk_session` cookie. State-changing requests require the exact configured `Origin`. Responses use `Cache-Control: private, no-store`.

### Devices

- `GET /api/devices` — list the authenticated user's active devices.
- `POST /api/devices` — register a device and publish its public KeyPackage.
- `PUT /api/devices/{device_id}/key-package` — rotate the public KeyPackage.
- `POST /api/devices/{device_id}/bind` — bind the current session to an existing device.
- `DELETE /api/devices/{device_id}` — revoke one of the authenticated user's devices and expire its bound sessions.
- `GET /api/users/{username}/devices` — retrieve another user's active public device bundles.
- `POST /api/conversations/{conversation_id}/devices/self` — mark the current device as joined to an MLS group.
- `POST|DELETE /api/conversations/{conversation_id}/device-joins/claim` — claim/release the short-lived lock used to add pending devices and deliver targeted Welcomes.

A session is bound to one device for messaging writes. Revoked devices cannot publish new messages or reactions. A secure QR-based pairing flow, key transparency, signed bundle rotation and independent device verification remain incomplete.

### Conversations and group invitations

- `GET /api/conversations` — list active conversations and members.
- `POST /api/conversations/direct` — create or retrieve the unique direct conversation for a pseudonym.
- `POST /api/conversations/group` — create a private group. The creator is the only initial member; selected people are not silently added.
- `POST /api/conversations/{conversation_id}/invites` — create a pending invitation for a pseudonym. The creator receives an invitation ID.
- `POST /api/group-invitations/{invitation_id}/accept` — accept an invitation and become a group member.
- `POST /api/group-invitations/{invitation_id}/decline` — decline an invitation.
- `POST /api/conversations/{conversation_id}/member-removals/claim` — claim pending MLS device removals in a direct or group conversation.
- `DELETE /api/conversations/{conversation_id}/member-removals/claim` — release unprocessed removal claims.
- `POST /api/conversations/{conversation_id}/member-removals/{event_id}/complete` — complete a removal after its MLS Commit is delivered and merged.
- `PATCH /api/conversations/{conversation_id}/metadata` — store an opaque group metadata envelope.

The browser creates or reuses a direct MLS conversation with each invitee and sends the invitation card as encrypted application content. The card identifies the group, inviter and invitation ID and includes a **Rejoindre le groupe** action. The server validates the invitation against the authenticated invitee before adding membership. The owner client then adds the invitee's active devices to the MLS group and sends targeted Welcome messages. The inbox refresh process retries pending device joins while the inviter is online.

An invitation is not membership. Declined invitations can be reissued; invitations expire after 14 days. Blocks are checked both when an invitation is created and when it is accepted. Groups are capped at 100 combined active members and pending invitations.

### Messages

- `GET /api/conversations/{conversation_id}/messages` — fetch a bounded page of messages, with an optional `before` cursor.
- `POST /api/conversations/{conversation_id}/messages` — publish an opaque envelope, optional reply reference and completed attachments.
- `PATCH /api/messages/{message_id}` — replace the sender's current envelope; only the original sender may edit.
- `DELETE /api/messages/{message_id}` — create a deletion tombstone; only the original sender may delete.

Replies are represented by a message ID in the same conversation. Quoted text is kept inside encrypted client content, not plaintext server metadata. Edits replace the current envelope; edit history is not exposed.

### Reactions

- `GET /api/messages/{message_id}/reactions` — retrieve opaque reaction envelopes for an active message.
- `POST /api/messages/{message_id}/reactions` — add a reaction envelope from an active device.
- `DELETE /api/reactions/{reaction_id}` — remove the authenticated user's reaction.

The server cannot read semantic reaction types because reaction content is opaque.

### Attachments (up to 500 MB)

- `POST /api/attachments/uploads` — create an upload.
- `PUT /api/attachments/uploads/{upload_id}/chunks/{index}` — upload one encrypted binary chunk.
- `GET /api/attachments/uploads/{upload_id}` — inspect uploaded chunks and resume an incomplete upload.
- `POST /api/attachments/uploads/{upload_id}` — finalize and verify the whole-file SHA-256 digest.
- `GET /api/attachments/{attachment_id}/chunks/{index}` — download one chunk, only for an active conversation member and only after the attachment is linked to a message.

Transfer properties:

- Maximum plaintext payload: **500,000,000 bytes (500 MB decimal)**.
- Fixed chunk size: **4 MiB**; the final chunk may be smaller.
- Encrypted ciphertext overhead is bounded separately.
- At most five incomplete uploads per user.
- Incomplete uploads expire after 24 hours and are cleaned during later upload creation/startup reconciliation.
- Each chunk is checked against its stored SHA-256 digest; finalization verifies the SHA-256 digest of the complete ciphertext stream.
- Re-uploading an identical chunk is idempotent; a different payload for an existing chunk is rejected.
- Chunks are stored under `DATA_DIR/attachments/{uuid}`; the Pelican data volume must be persistent and included in backup/restore procedures.
- Completed files remain available until their owning message is deleted.
- The server stores no filename, MIME type or plaintext attachment key.

The server does not encrypt attachments itself or verify that the client encrypted them. The browser encrypts chunks before upload and keeps the attachment key and original file metadata inside the encrypted message envelope.

## Authorization and consistency rules

1. A direct conversation is unique per unordered account pair.
2. Every history read and message write requires active conversation membership.
3. Every write binds the device to the authenticated user and rejects revoked devices.
4. Message IDs are also used as client idempotency IDs per device.
5. Replies must reference an undeleted message in the same conversation.
6. Only the original sender may edit or delete a message.
7. Attachments must be complete, uploaded by the sender and belong to the same conversation before they can be attached.
8. An attachment cannot be linked to more than one message.
9. A download requires active membership and a live message-attachment link.
10. Deleting a message removes its reactions, detaches its files, marks the files deleted and removes their chunk directory.
11. Group invitees are not members until the invitation is accepted.
12. Accepting a group invitation rechecks block relationships and invitation expiry.
13. Account deletion and device revocation create MLS removal events for joined direct/group devices; ordinary conversation writes remain blocked until a claimed device sends and merges the removal Commit. The immutable account UUID is not reused.

## Current limitations and release blockers

- The MLS ciphersuite is draft-based and the OpenMLS dependency is a release candidate; no independent cryptographic audit has been completed.
- No key transparency, safety-number/key verification UI, QR-based device pairing or secure account/key recovery.
- No complete interoperability matrix across browsers, devices and concurrent multi-device joins or adversarial rekey/recovery edge cases.
- No WebSocket/SSE delivery or push notifications. The browser currently polls the inbox and selected message history.
- No per-IP/network message throttling or general message-rate quotas.
- Redis is bundled but is not yet used by messaging APIs.
- Long-term message/attachment retention and verified backup/restore operations are not finalized.
- CI smoke tests verify transport, group invitation acceptance, account deletion isolation, MLS removal-event gating, commit retention beyond the history page and selected crypto round trips; they do not prove complete end-to-end security.

Do not claim production-grade end-to-end or post-quantum security until the protocol and implementation have undergone independent review, interoperability testing, fuzzing, crash/replay testing and an external penetration test.
