-- Encrypted attachments add one AES-GCM tag per chunk.
-- Keep the user-visible plaintext limit at 500 MB while allowing tag overhead.
ALTER TABLE attachments
    ALTER COLUMN expected_sha256 DROP NOT NULL;

ALTER TABLE attachments
    DROP CONSTRAINT attachments_size_bytes_check;

ALTER TABLE attachments
    ADD CONSTRAINT attachments_size_bytes_check
    CHECK (size_bytes BETWEEN 1 AND 502000000);
