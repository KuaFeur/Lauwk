-- Private messaging transport foundation.
-- The server stores opaque client-generated ciphertext and public device bundles only.
-- No plaintext message, private key, or session secret belongs in this schema.

CREATE TABLE devices (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    label VARCHAR(48) NOT NULL DEFAULT 'Appareil',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_seen_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    revoked_at TIMESTAMPTZ NULL,
    CONSTRAINT devices_label_length CHECK (char_length(label) BETWEEN 1 AND 48),
    CONSTRAINT devices_id_user_unique UNIQUE (id, user_id)
);

CREATE INDEX devices_user_active_idx
    ON devices (user_id, created_at)
    WHERE revoked_at IS NULL;

CREATE TABLE device_key_bundles (
    device_id UUID PRIMARY KEY REFERENCES devices(id) ON DELETE CASCADE,
    protocol_version SMALLINT NOT NULL CHECK (protocol_version > 0),
    bundle BYTEA NOT NULL,
    published_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NULL,
    CONSTRAINT device_key_bundle_size CHECK (octet_length(bundle) BETWEEN 1 AND 65536)
);

CREATE TABLE conversations (
    id UUID PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('direct', 'group')),
    created_by UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE conversation_members (
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role TEXT NOT NULL DEFAULT 'member' CHECK (role IN ('owner', 'member')),
    joined_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    left_at TIMESTAMPTZ NULL,
    PRIMARY KEY (conversation_id, user_id)
);

CREATE INDEX conversation_members_active_user_idx
    ON conversation_members (user_id, conversation_id)
    WHERE left_at IS NULL;

CREATE TABLE encrypted_messages (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    sender_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    sender_device_id UUID NOT NULL,
    client_message_id UUID NOT NULL,
    protocol_version SMALLINT NOT NULL CHECK (protocol_version > 0),
    envelope BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT encrypted_messages_envelope_size
        CHECK (octet_length(envelope) BETWEEN 1 AND 1048576),
    CONSTRAINT encrypted_messages_sender_device
        FOREIGN KEY (sender_device_id, sender_user_id)
        REFERENCES devices (id, user_id) ON DELETE RESTRICT,
    CONSTRAINT encrypted_messages_idempotency
        UNIQUE (sender_device_id, client_message_id)
);

CREATE INDEX encrypted_messages_conversation_cursor_idx
    ON encrypted_messages (conversation_id, created_at DESC, id DESC);

CREATE INDEX encrypted_messages_sender_idx
    ON encrypted_messages (sender_user_id, created_at DESC);
