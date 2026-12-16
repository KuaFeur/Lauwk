-- Deleted accounts use an immutable, UUID-derived tombstone that cannot be
-- registered as an active username. Active usernames remain limited to 24 chars.
ALTER TABLE users
    ALTER COLUMN username TYPE VARCHAR(40);

ALTER TABLE users
    DROP CONSTRAINT users_username_length;

ALTER TABLE users
    ADD CONSTRAINT users_username_length CHECK (
        (disabled_at IS NULL AND char_length(username) BETWEEN 3 AND 24)
        OR
        (disabled_at IS NOT NULL AND char_length(username) BETWEEN 3 AND 40)
    );
