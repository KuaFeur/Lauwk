ALTER TABLE encrypted_messages
    ADD COLUMN recipient_device_id UUID REFERENCES devices(id) ON DELETE SET NULL;

CREATE TABLE conversation_devices (
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    device_id UUID NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (conversation_id, device_id)
);

CREATE INDEX conversation_devices_user_idx
    ON conversation_devices (user_id, conversation_id);

CREATE TABLE conversation_device_join_locks (
    conversation_id UUID PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
    locked_by_device_id UUID NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL
);
