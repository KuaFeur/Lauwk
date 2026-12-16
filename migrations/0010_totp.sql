ALTER TABLE users
    ADD COLUMN totp_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN totp_secret BYTEA NULL,
    ADD COLUMN totp_pending_secret BYTEA NULL,
    ADD CONSTRAINT users_totp_state CHECK (
        (totp_enabled = TRUE AND totp_secret IS NOT NULL AND octet_length(totp_secret) BETWEEN 28 AND 64)
        OR
        (totp_enabled = FALSE AND totp_secret IS NULL)
    ),
    ADD CONSTRAINT users_totp_pending_size CHECK (
        totp_pending_secret IS NULL OR octet_length(totp_pending_secret) BETWEEN 28 AND 64
    );
