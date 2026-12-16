CREATE INDEX encrypted_messages_targeted_device_idx
    ON encrypted_messages (conversation_id, recipient_device_id, created_at DESC, id DESC)
    WHERE recipient_device_id IS NOT NULL;
