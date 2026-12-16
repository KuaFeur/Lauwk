CREATE TABLE group_invitations (
    id UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    inviter_user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    invitee_user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','accepted','declined','revoked','expired')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at TIMESTAMPTZ NOT NULL DEFAULT NOW() + INTERVAL '14 days',
    responded_at TIMESTAMPTZ NULL,
    CONSTRAINT group_invitation_distinct_users CHECK (inviter_user_id <> invitee_user_id)
);
CREATE UNIQUE INDEX group_invitations_pending_unique_idx ON group_invitations(conversation_id, invitee_user_id) WHERE status='pending';
CREATE INDEX group_invitations_inbox_idx ON group_invitations(invitee_user_id, created_at DESC) WHERE status='pending';
CREATE INDEX group_invitations_group_idx ON group_invitations(conversation_id, status);
