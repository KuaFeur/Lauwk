-- Store group metadata as an opaque client-encrypted envelope.
ALTER TABLE conversations
    ADD COLUMN metadata_envelope BYTEA NULL;

ALTER TABLE conversations
    ADD CONSTRAINT conversations_metadata_envelope_size
    CHECK (metadata_envelope IS NULL OR octet_length(metadata_envelope) BETWEEN 1 AND 4096);
