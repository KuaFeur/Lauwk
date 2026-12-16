ALTER TABLE users DROP CONSTRAINT users_avatar_pair;
ALTER TABLE users ADD CONSTRAINT users_avatar_pair CHECK (
    (avatar_mime IS NULL AND avatar_data IS NULL) OR
    (avatar_mime IS NOT NULL AND avatar_data IS NOT NULL
     AND avatar_mime IN ('image/png','image/jpeg','image/webp')
     AND octet_length(avatar_data) BETWEEN 1 AND 2097152)
);
