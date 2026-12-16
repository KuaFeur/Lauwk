CREATE TABLE group_member_removal_events (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    removed_user_id UUID NOT NULL,
    removed_device_id UUID NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    claimed_by_device_id UUID REFERENCES devices(id) ON DELETE SET NULL,
    claim_expires_at TIMESTAMPTZ NULL,
    processed_at TIMESTAMPTZ NULL,
    processed_by_device_id UUID REFERENCES devices(id) ON DELETE SET NULL,
    CONSTRAINT group_member_removal_processed_pair CHECK (
        (processed_at IS NULL AND processed_by_device_id IS NULL)
        OR (processed_at IS NOT NULL AND processed_by_device_id IS NOT NULL)
    ),
    UNIQUE (conversation_id, removed_device_id)
);

CREATE INDEX group_member_removal_pending_idx
    ON group_member_removal_events (conversation_id, created_at)
    WHERE processed_at IS NULL;
