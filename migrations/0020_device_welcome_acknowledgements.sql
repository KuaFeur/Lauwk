ALTER TABLE conversation_devices
    ADD COLUMN welcome_acked_at TIMESTAMPTZ,
    ADD COLUMN invitation_sent_at TIMESTAMPTZ;

-- Preserve existing device membership; an uninitialized local client can
-- explicitly request a fresh Welcome through the device-join endpoint.
UPDATE conversation_devices
SET welcome_acked_at = joined_at
WHERE welcome_acked_at IS NULL;

CREATE INDEX conversation_devices_pending_invites_idx
    ON conversation_devices (conversation_id, invitation_sent_at)
    WHERE welcome_acked_at IS NULL;
