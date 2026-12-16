CREATE TABLE calls (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    caller_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    callee_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    call_type TEXT NOT NULL CHECK (call_type IN ('audio','video')),
    status TEXT NOT NULL CHECK (status IN ('ringing','active','ended','missed','declined')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    answered_at TIMESTAMPTZ NULL,
    ended_at TIMESTAMPTZ NULL,
    CONSTRAINT calls_distinct_participants CHECK (caller_user_id <> callee_user_id)
);
CREATE INDEX calls_caller_recent_idx ON calls(caller_user_id,created_at DESC);
CREATE INDEX calls_callee_recent_idx ON calls(callee_user_id,created_at DESC);
CREATE TABLE call_signals (
    id BIGSERIAL PRIMARY KEY,
    call_id UUID NOT NULL REFERENCES calls(id) ON DELETE CASCADE,
    sender_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    target_user_id UUID NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('offer','answer','ice')),
    payload JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT call_signals_distinct_users CHECK (sender_user_id <> target_user_id),
    CONSTRAINT call_signals_payload_size CHECK (octet_length(payload::text) BETWEEN 1 AND 65536)
);
CREATE INDEX call_signals_delivery_idx ON call_signals(call_id,target_user_id,id);
