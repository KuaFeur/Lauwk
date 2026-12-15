-- Bind each authenticated browser/app session to exactly one registered device.
-- Revoking a device invalidates every session associated with it.
ALTER TABLE sessions
    ADD COLUMN device_id UUID NULL REFERENCES devices(id) ON DELETE SET NULL;

CREATE INDEX sessions_device_active_idx
    ON sessions (device_id, expires_at)
    WHERE device_id IS NOT NULL;
