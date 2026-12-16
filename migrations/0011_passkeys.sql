CREATE TABLE passkeys (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    credential_id TEXT NOT NULL UNIQUE,
    credential JSONB NOT NULL,
    label VARCHAR(48) NOT NULL DEFAULT 'Clé d’accès',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT passkeys_label_length CHECK (char_length(label) BETWEEN 1 AND 48)
);
CREATE INDEX passkeys_user_idx ON passkeys(user_id,created_at DESC);

CREATE TABLE passkey_challenges (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('register','authenticate')),
    state JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX passkey_challenges_expiry_idx ON passkey_challenges(expires_at);
