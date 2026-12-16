ALTER TABLE passkey_challenges DROP CONSTRAINT passkey_challenges_kind_check;
ALTER TABLE passkey_challenges ADD CONSTRAINT passkey_challenges_kind_check
    CHECK (kind IN ('register','authenticate','login_totp','authenticate_2fa'));
