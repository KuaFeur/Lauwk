-- Finalized attachments remain available until the owning message is deleted.
-- Cap the stored ciphertext payload at 500 MB (decimal), not 500 MiB.
ALTER TABLE attachments
    ALTER COLUMN expires_at DROP NOT NULL;

ALTER TABLE attachments
    DROP CONSTRAINT attachments_size_bytes_check;

ALTER TABLE attachments
    ADD CONSTRAINT attachments_size_bytes_check
    CHECK (size_bytes BETWEEN 1 AND 500000000);
