ALTER TABLE users
    ADD COLUMN avatar_mime TEXT NULL,
    ADD COLUMN avatar_data BYTEA NULL,
    ADD CONSTRAINT users_avatar_pair CHECK (
        (avatar_mime IS NULL AND avatar_data IS NULL) OR
        (avatar_mime IN ('image/png','image/jpeg','image/webp') AND octet_length(avatar_data) BETWEEN 1 AND 2097152)
    );
