-- Convert the initial email/display-name account model to pseudonym-only identity.
-- Existing accounts receive a deterministic temporary pseudonym based on their UUID.
ALTER TABLE users ADD COLUMN username VARCHAR(24);
UPDATE users
SET username = 'user_' || SUBSTRING(REPLACE(id::text, '-', '') FROM 1 FOR 12);
ALTER TABLE users ALTER COLUMN username SET NOT NULL;
ALTER TABLE users
    ADD CONSTRAINT users_username_length CHECK (char_length(username) BETWEEN 3 AND 24);
DROP INDEX IF EXISTS users_email_lower_unique;
ALTER TABLE users DROP COLUMN email;
ALTER TABLE users DROP COLUMN display_name;
CREATE UNIQUE INDEX users_username_lower_unique ON users (LOWER(username));
