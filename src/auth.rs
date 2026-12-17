use argon2::{
    Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::{SaltString, rand_core::OsRng},
};
use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, delete, put},
};
use base64::{Engine as _, engine::general_purpose::{URL_SAFE_NO_PAD, STANDARD}};
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use rand_core::RngCore;
use qrcode::{render::svg, QrCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::sync::Arc;
use tokio::sync::Semaphore;
use uuid::Uuid;
use url::Url;
use webauthn_rs::prelude::*;

const SESSION_COOKIE: &str = "__Host-lauwk_session";
const DEV_SESSION_COOKIE: &str = "lauwk_session_dev";
const SESSION_SECONDS: i64 = 30 * 24 * 60 * 60;
const PASSWORD_MIN_BYTES: usize = 12;
const PASSWORD_MAX_BYTES: usize = 1024;

#[derive(Clone)]
pub struct AuthState {
    pool: PgPool,
    public_origin: Arc<str>,
    secure_cookie: bool,
    dummy_password_hash: Arc<str>,
    hash_slots: Arc<Semaphore>,
    webauthn: Arc<Webauthn>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegisterRequest {
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LoginSecondFactorRequest {
    challenge_id: Uuid,
    password: String,
    otp: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileRequest { username: String }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AvatarRequest { content_type: String, data: String }

#[derive(Debug, Serialize)]
struct ProfileResponse { username: String, avatar: Option<String>, two_factor_enabled: bool }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TotpPasswordRequest { password: String }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TotpVerifyRequest { password: String, code: String }

#[derive(Debug, Serialize)]
struct TotpSetupResponse { secret: String, otpauth_uri: String, qr_svg: String }

#[derive(Debug, Serialize)]
struct PublicUser {
    id: Uuid,
    username: String,
}

#[derive(Serialize)]
struct UserResponse {
    user: PublicUser,
}

#[derive(Serialize)]
struct ErrorResponse {
    error: &'static str,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: &'static str,
    retry_after: Option<u64>,
}

impl ApiError {
    fn new(status: StatusCode, message: &'static str) -> Self {
        Self {
            status,
            message,
            retry_after: None,
        }
    }

    fn with_retry_after(mut self, seconds: u64) -> Self {
        self.retry_after = Some(seconds);
        self
    }

    fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Une erreur interne est survenue.",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            Json(ErrorResponse {
                error: self.message,
            }),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Some(seconds) = self.retry_after {
            response.headers_mut().insert(
                axum::http::HeaderName::from_static("retry-after"),
                HeaderValue::from_str(&seconds.to_string()).expect("numeric Retry-After is valid"),
            );
        }
        response
    }
}

pub async fn initialize(
    pool: PgPool,
    public_origin: String,
    secure_cookie: bool,
) -> Result<AuthState, Box<dyn std::error::Error + Send + Sync>> {
    let origin = public_origin.trim_end_matches('/').to_owned();
    let Some((scheme, authority)) = origin.split_once("://") else {
        return Err(
            "PUBLIC_ORIGIN must be a single HTTPS origin (HTTP is allowed for localhost).".into(),
        );
    };
    let local_http = scheme == "http"
        && (authority == "localhost"
            || authority.starts_with("localhost:")
            || authority == "127.0.0.1"
            || authority.starts_with("127.0.0.1:"));
    if !(scheme == "https" || local_http)
        || authority.is_empty()
        || authority
            .chars()
            .any(|character| matches!(character, '/' | '?' | '#' | '*'))
        || authority.chars().any(char::is_whitespace)
    {
        return Err(
            "PUBLIC_ORIGIN must be a single HTTPS origin (HTTP is allowed for localhost).".into(),
        );
    }

    sqlx::migrate!("./migrations").run(&pool).await?;

    let rp_origin = Url::parse(&origin)?;
    let rp_id = rp_origin.host_str().ok_or("PUBLIC_ORIGIN has no valid host")?.to_owned();
    let webauthn = WebauthnBuilder::new(&rp_id, &rp_origin)?.rp_name("Lauwk").build()?;

    let dummy_password_hash = hash_password("lauwk-dummy-password-never-used")
        .map_err(|_| std::io::Error::other("could not initialize password hashing"))?;

    Ok(AuthState {
        pool,
        public_origin: Arc::from(origin),
        secure_cookie,
        dummy_password_hash: Arc::from(dummy_password_hash),
        hash_slots: Arc::new(Semaphore::new(4)),
        webauthn: Arc::new(webauthn),
    })
}

pub fn router(state: AuthState) -> Router {
    Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/login/verify", post(verify_login_second_factor))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .route("/account", delete(delete_account))
        .route("/profile", get(get_profile).patch(update_profile))
        .route("/profile/avatar", put(update_avatar).delete(delete_avatar))
        .route("/2fa/totp/setup", post(setup_totp))
        .route("/2fa/totp/enable", post(enable_totp))
        .route("/2fa/totp/disable", post(disable_totp))
        .route("/passkeys", get(list_passkeys))
        .route("/passkeys/{id}", delete(delete_passkey))
        .route("/passkeys/register/start", post(start_passkey_registration))
        .route("/passkeys/register/finish", post(finish_passkey_registration))
        .route("/passkeys/auth/start", post(start_passkey_authentication))
        .route("/passkeys/auth/finish", post(finish_passkey_authentication))
        .layer(axum::extract::DefaultBodyLimit::max(3 * 1024 * 1024))
        .with_state(state)
}

async fn register(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(input): Json<RegisterRequest>,
) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    let username = normalize_username(&input.username)?;
    validate_password(&input.password)?;

    enforce_rate_limit(&state, "register", &username, 5).await?;

    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| {
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Service momentanément occupé. Réessaie dans un instant.",
        )
        .with_retry_after(2)
    })?;
    let password = input.password;
    let password_hash = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        hash_password(&password)
    })
    .await
    .map_err(|_| ApiError::internal())?
    .map_err(|_| ApiError::internal())?;

    let user_id = Uuid::new_v4();
    let token = create_session_token();
    let token_hash = hash_session_token(&token);
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;

    let insert_user =
        sqlx::query("INSERT INTO users (id, username, password_hash) VALUES ($1, $2, $3)")
            .bind(user_id)
            .bind(&username)
            .bind(&password_hash)
            .execute(&mut *tx)
            .await;

    match insert_user {
        Ok(_) => {}
        Err(sqlx::Error::Database(database_error))
            if database_error.code().as_deref() == Some("23505") =>
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "Impossible de créer un compte avec ces informations.",
            ));
        }
        Err(_) => return Err(ApiError::internal()),
    }

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at) \
         VALUES ($1, $2, $3, NOW() + INTERVAL '30 days')",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(token_hash)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal())?;

    tx.commit().await.map_err(|_| ApiError::internal())?;

    let response = (
        StatusCode::CREATED,
        Json(UserResponse {
            user: PublicUser {
                id: user_id,
                username,
            },
        }),
    )
        .into_response();

    Ok(with_session_cookie(response, &state, &token))
}

async fn login(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(input): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    let username = normalize_username(&input.username)?;
    if input.password.is_empty() || input.password.len() > PASSWORD_MAX_BYTES {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Pseudonyme ou mot de passe incorrect.",
        ));
    }

    enforce_rate_limit(&state, "login", &username, 10).await?;

    let row = sqlx::query(
        "SELECT id, username, password_hash, disabled_at IS NULL AS enabled \
         FROM users WHERE username = $1",
    )
    .bind(&username)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;

    let (candidate_hash, user) = match row {
        Some(row) => {
            let hash: String = row
                .try_get("password_hash")
                .map_err(|_| ApiError::internal())?;
            let enabled: bool = row.try_get("enabled").map_err(|_| ApiError::internal())?;
            let user = if enabled {
                Some(PublicUser {
                    id: row.try_get("id").map_err(|_| ApiError::internal())?,
                    username: row.try_get("username").map_err(|_| ApiError::internal())?,
                })
            } else {
                None
            };
            (hash, user)
        }
        None => (state.dummy_password_hash.to_string(), None),
    };

    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| {
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Service momentanément occupé. Réessaie dans un instant.",
        )
        .with_retry_after(2)
    })?;
    let password = input.password.clone();
    let valid = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        verify_password(&password, &candidate_hash)
    })
    .await
    .map_err(|_| ApiError::internal())?;

    let user = match (valid, user) {
        (true, Some(user)) => user,
        _ => {
            return Err(ApiError::new(
                StatusCode::UNAUTHORIZED,
                "Pseudonyme ou mot de passe incorrect.",
            ));
        }
    };

    let (totp_enabled, passkey_available): (bool, bool) = sqlx::query_as(
        "SELECT u.totp_enabled, EXISTS(SELECT 1 FROM passkeys p WHERE p.user_id=u.id) FROM users u WHERE u.id=$1 AND u.disabled_at IS NULL"
    ).bind(user.id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if totp_enabled {
        let challenge_id = Uuid::new_v4();
        sqlx::query("INSERT INTO passkey_challenges(id,user_id,kind,state,expires_at) VALUES($1,$2,'login_totp','{}'::jsonb,NOW()+INTERVAL '5 minutes')")
            .bind(challenge_id).bind(user.id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
        let response = (StatusCode::ACCEPTED, Json(serde_json::json!({
            "two_factor_required": true,
            "challenge_id": challenge_id,
            "passkey_available": passkey_available
        }))).into_response();
        return Ok(clear_session_cookie(response, &state));
    }

    let token = create_session_token();
    let token_hash = hash_session_token(&token);
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at) \
         VALUES ($1, $2, $3, NOW() + INTERVAL '30 days')",
    )
    .bind(Uuid::new_v4())
    .bind(user.id)
    .bind(token_hash)
    .execute(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;

    let response = (StatusCode::OK, Json(UserResponse { user })).into_response();
    Ok(with_session_cookie(response, &state, &token))
}

async fn verify_login_second_factor(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(input): Json<LoginSecondFactorRequest>,
) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    if input.password.is_empty() || input.password.len() > PASSWORD_MAX_BYTES {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Authentification invalide."));
    }
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let row = sqlx::query(
        "SELECT u.id,u.username,u.password_hash,u.totp_secret,c.id AS challenge_id
         FROM passkey_challenges c JOIN users u ON u.id=c.user_id
         WHERE c.id=$1 AND c.kind='login_totp' AND c.expires_at>NOW()
           AND u.disabled_at IS NULL AND u.totp_enabled=TRUE
         FOR UPDATE OF c"
    ).bind(input.challenge_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "La demande de connexion a expiré. Recommencez."))?;
    let user_id: Uuid = row.try_get("id").map_err(|_| ApiError::internal())?;
    let username: String = row.try_get("username").map_err(|_| ApiError::internal())?;
    let password_hash: String = row.try_get("password_hash").map_err(|_| ApiError::internal())?;
    let encrypted_secret: Vec<u8> = row.try_get("totp_secret").map_err(|_| ApiError::internal())?;
    enforce_rate_limit(&state, "login", &username, 10).await?;
    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Service momentanément occupé.").with_retry_after(2))?;
    let password = input.password.clone();
    let valid = tokio::task::spawn_blocking(move || { let _permit = permit; verify_password(&password, &password_hash) })
        .await.map_err(|_| ApiError::internal())?;
    if !valid { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Pseudonyme ou mot de passe incorrect.")); }
    let secret = decrypt_totp_secret(&input.password, user_id, &encrypted_secret)?;
    if !verify_totp(&secret, &input.otp) {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Code d’authentification incorrect."));
    }
    sqlx::query("DELETE FROM passkey_challenges WHERE id=$1").bind(input.challenge_id)
        .execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    let token = create_session_token();
    let token_hash = hash_session_token(&token);
    sqlx::query("INSERT INTO sessions(id,user_id,token_hash,expires_at) VALUES($1,$2,$3,NOW()+INTERVAL '30 days')")
        .bind(Uuid::new_v4()).bind(user_id).bind(token_hash).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    let user = PublicUser { id: user_id, username };
    let response = (StatusCode::OK, Json(UserResponse { user })).into_response();
    Ok(with_session_cookie(response, &state, &token))
}

async fn logout(State(state): State<AuthState>, headers: HeaderMap) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    if let Some(token) = session_cookie(&headers, &state) {
        let token_hash = hash_session_token(token);
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(token_hash)
            .execute(&state.pool)
            .await
            .map_err(|_| ApiError::internal())?;
    }

    let response = StatusCode::NO_CONTENT.into_response();
    Ok(clear_session_cookie(response, &state))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteAccountRequest {
    password: String,
    otp: Option<String>,
}

async fn delete_account(
    State(state): State<AuthState>,
    headers: HeaderMap,
    Json(input): Json<DeleteAccountRequest>,
) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    if input.password.is_empty() || input.password.len() > PASSWORD_MAX_BYTES {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect."));
    }
    let token = session_cookie(&headers, &state).ok_or(ApiError::new(
        StatusCode::UNAUTHORIZED,
        "Authentification requise.",
    ))?;
    let token_hash = hash_session_token(token);
    let row = sqlx::query(
        "SELECT u.id, u.password_hash FROM sessions s JOIN users u ON u.id=s.user_id \
         WHERE s.token_hash=$1 AND s.expires_at>NOW() AND u.disabled_at IS NULL FOR UPDATE OF u",
    )
    .bind(&token_hash)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Session invalide ou expirée."))?;
    let user_id: Uuid = row.try_get("id").map_err(|_| ApiError::internal())?;
    let password_hash: String = row.try_get("password_hash").map_err(|_| ApiError::internal())?;
    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| {
        ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Service momentanément occupé.")
            .with_retry_after(2)
    })?;
    let password_for_totp = input.password.clone();
    let password = input.password;
    let valid = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        verify_password(&password, &password_hash)
    })
    .await
    .map_err(|_| ApiError::internal())?;
    if !valid {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect."));
    }
    let (totp_enabled, encrypted_secret): (bool, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT totp_enabled,totp_secret FROM users WHERE id=$1 AND disabled_at IS NULL"
    ).bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if totp_enabled {
        let code = input.otp.as_deref().ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Code OTP requis pour supprimer ce compte."))?;
        let encrypted = encrypted_secret.ok_or(ApiError::internal())?;
        let secret = decrypt_totp_secret(&password_for_totp, user_id, &encrypted)?;
        if !verify_totp(&secret, code) {
            return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Code OTP incorrect."));
        }
    }

    let tombstone = format!("deleted_{}", user_id.simple());
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let changed = sqlx::query(
        "UPDATE users SET username=$1, password_hash=$2, disabled_at=NOW(),avatar_mime=NULL,avatar_data=NULL,totp_secret=NULL,totp_pending_secret=NULL,totp_enabled=FALSE \
         WHERE id=$3 AND disabled_at IS NULL",
    )
    .bind(tombstone)
    .bind(state.dummy_password_hash.as_ref())
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(|_| ApiError::internal())?;
    if changed.rows_affected() != 1 {
        return Err(ApiError::new(StatusCode::CONFLICT, "Ce compte a déjà été supprimé."));
    }
    sqlx::query("DELETE FROM sessions WHERE user_id=$1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE devices SET revoked_at=COALESCE(revoked_at,NOW()) WHERE user_id=$1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM device_key_bundles WHERE device_id IN (SELECT id FROM devices WHERE user_id=$1)")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE calls SET status='ended',ended_at=COALESCE(ended_at,NOW()) WHERE (caller_user_id=$1 OR callee_user_id=$1) AND status IN ('ringing','active')").bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM call_signals WHERE sender_user_id=$1 OR target_user_id=$1").bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM passkeys WHERE user_id=$1").bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM passkey_challenges WHERE user_id=$1").bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM user_blocks WHERE blocker_user_id=$1 OR blocked_user_id=$1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE group_invitations SET status='revoked',responded_at=NOW() WHERE (inviter_user_id=$1 OR invitee_user_id=$1) AND status='pending'")
        .bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query(
        "UPDATE conversations c SET created_by=(SELECT cm.user_id FROM conversation_members cm WHERE cm.conversation_id=c.id AND cm.user_id<>$1 AND cm.left_at IS NULL ORDER BY cm.joined_at,cm.user_id LIMIT 1) WHERE c.kind='group' AND c.created_by=$1 AND EXISTS(SELECT 1 FROM conversation_members cm WHERE cm.conversation_id=c.id AND cm.user_id<>$1 AND cm.left_at IS NULL)"
    ).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query(
        "UPDATE conversation_members cm SET role='owner' FROM conversations c WHERE c.id=cm.conversation_id AND c.kind='group' AND c.created_by=cm.user_id AND c.created_by<>$1 AND cm.left_at IS NULL"
    ).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE conversation_members SET left_at=COALESCE(left_at,NOW()) WHERE user_id=$1")
        .bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM conversation_devices WHERE device_id IN (SELECT id FROM devices WHERE user_id=$1)")
        .bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM conversation_device_join_locks WHERE locked_by_device_id IN (SELECT id FROM devices WHERE user_id=$1)")
        .bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE calls SET status='ended',ended_at=NOW() WHERE (caller_user_id=$1 OR callee_user_id=$1) AND status IN ('ringing','active')")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM call_signals WHERE call_id IN (SELECT id FROM calls WHERE caller_user_id=$1 OR callee_user_id=$1)")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;

    let response = StatusCode::NO_CONTENT.into_response();
    Ok(clear_session_cookie(response, &state))
}


fn totp_key(password: &str, user_id: Uuid) -> [u8; 32] {
    Sha256::digest([b"Lauwk TOTP encryption v1:".as_slice(), user_id.as_bytes(), password.as_bytes()].concat()).into()
}

fn encrypt_totp_secret(password: &str, user_id: Uuid, secret: &[u8]) -> Result<Vec<u8>, ApiError> {
    let cipher = ChaCha20Poly1305::new_from_slice(&totp_key(password, user_id)).map_err(|_| ApiError::internal())?;
    let mut nonce = [0_u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let encrypted = cipher.encrypt(Nonce::from_slice(&nonce), secret).map_err(|_| ApiError::internal())?;
    let mut output = nonce.to_vec();
    output.extend_from_slice(&encrypted);
    Ok(output)
}

fn decrypt_totp_secret(password: &str, user_id: Uuid, encrypted: &[u8]) -> Result<Vec<u8>, ApiError> {
    if encrypted.len() < 12 + 16 { return Err(ApiError::internal()); }
    let cipher = ChaCha20Poly1305::new_from_slice(&totp_key(password, user_id)).map_err(|_| ApiError::internal())?;
    cipher.decrypt(Nonce::from_slice(&encrypted[..12]), &encrypted[12..])
        .map_err(|_| ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect."))
}

fn base32_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut output = String::new();
    let mut buffer = 0_u32;
    let mut bits = 0_u8;
    for byte in bytes {
        buffer = (buffer << 8) | *byte as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            output.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 { output.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char); }
    output
}

fn totp_code(secret: &[u8], unix_seconds: u64) -> String {
    let counter = (unix_seconds / 30).to_be_bytes();
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(secret).expect("HMAC accepts any key length");
    mac.update(&counter);
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | digest[offset + 3] as u32;
    format!("{:06}", binary % 1_000_000)
}

fn verify_totp(secret: &[u8], code: &str) -> bool {
    if code.len() != 6 || !code.bytes().all(|byte| byte.is_ascii_digit()) { return false; }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
    (0..=2).any(|window| {
        let timestamp = if window == 0 { now.saturating_sub(30) } else if window == 1 { now } else { now.saturating_add(30) };
        constant_time_eq(totp_code(secret, timestamp).as_bytes(), code.as_bytes())
    })
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() { return false; }
    left.iter().zip(right).fold(0_u8, |diff, (a,b)| diff | (a ^ b)) == 0
}


#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PasskeyRegistrationFinishRequest {
    challenge_id: Uuid,
    credential: RegisterPublicKeyCredential,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PasskeyAuthenticationStartRequest { username: String, login_challenge_id: Option<Uuid> }

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PasskeyAuthenticationFinishRequest {
    challenge_id: Uuid,
    credential: PublicKeyCredential,
}

#[derive(Debug, Serialize)]
struct PasskeyListItem { id: Uuid, label: String, created_at: String }

async fn list_passkeys(State(state): State<AuthState>, headers: HeaderMap) -> Result<Json<Vec<PasskeyListItem>>, ApiError> {
    let user_id = authenticated_user(&state, &headers).await?;
    let rows = sqlx::query("SELECT id,label,created_at::text AS created_at FROM passkeys WHERE user_id=$1 ORDER BY created_at DESC")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let items = rows.into_iter().map(|row| Ok(PasskeyListItem {
        id: row.try_get("id").map_err(|_| ApiError::internal())?,
        label: row.try_get("label").map_err(|_| ApiError::internal())?,
        created_at: row.try_get("created_at").map_err(|_| ApiError::internal())?,
    })).collect::<Result<Vec<_>, ApiError>>()?;
    Ok(Json(items))
}

async fn delete_passkey(State(state): State<AuthState>, headers: HeaderMap, axum::extract::Path(id): axum::extract::Path<Uuid>) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let result = sqlx::query("DELETE FROM passkeys WHERE id=$1 AND user_id=$2").bind(id).bind(user_id)
        .execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    if result.rows_affected() == 0 { return Err(ApiError::new(StatusCode::NOT_FOUND, "Clé d’accès introuvable.")); }
    Ok(StatusCode::NO_CONTENT)
}

async fn start_passkey_registration(State(state): State<AuthState>, headers: HeaderMap) -> Result<Json<serde_json::Value>, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let username: String = sqlx::query_scalar("SELECT username FROM users WHERE id=$1 AND disabled_at IS NULL")
        .bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let existing: Vec<Passkey> = sqlx::query_scalar::<_, serde_json::Value>("SELECT credential FROM passkeys WHERE user_id=$1")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?
        .into_iter().map(|value| serde_json::from_value(value).map_err(|_| ApiError::internal()))
        .collect::<Result<Vec<_>, _>>()?;
    let exclude = existing.iter().map(|passkey| passkey.cred_id().clone()).collect::<Vec<_>>();
    let (challenge, registration) = state.webauthn.start_passkey_registration(
        user_id, &username, &username, if exclude.is_empty() { None } else { Some(exclude) }
    ).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Impossible de préparer l’enregistrement de cette clé."))?;
    let challenge_id = Uuid::new_v4();
    let state_json = serde_json::to_value(registration).map_err(|_| ApiError::internal())?;
    sqlx::query("INSERT INTO passkey_challenges(id,user_id,kind,state,expires_at) VALUES($1,$2,'register',$3,NOW()+INTERVAL '5 minutes')")
        .bind(challenge_id).bind(user_id).bind(state_json).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(Json(serde_json::json!({"challenge_id":challenge_id,"options":challenge})))
}

async fn finish_passkey_registration(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<PasskeyRegistrationFinishRequest>) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let row = sqlx::query("SELECT user_id,state FROM passkey_challenges WHERE id=$1 AND kind='register' AND expires_at>NOW() FOR UPDATE")
        .bind(input.challenge_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::BAD_REQUEST, "Défi d’enregistrement expiré ou invalide."))?;
    let challenge_user: Uuid = row.try_get("user_id").map_err(|_| ApiError::internal())?;
    if challenge_user != user_id { return Err(ApiError::new(StatusCode::FORBIDDEN, "Défi associé à un autre compte.")); }
    let state_json: serde_json::Value = row.try_get("state").map_err(|_| ApiError::internal())?;
    let registration: PasskeyRegistration = serde_json::from_value(state_json).map_err(|_| ApiError::internal())?;
    let passkey = state.webauthn.finish_passkey_registration(&input.credential, &registration)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "La vérification de la clé d’accès a échoué."))?;
    let credential_id = serde_json::to_string(passkey.cred_id()).map_err(|_| ApiError::internal())?;
    let credential = serde_json::to_value(passkey).map_err(|_| ApiError::internal())?;
    sqlx::query("INSERT INTO passkeys(id,user_id,credential_id,credential,label) VALUES($1,$2,$3,$4,'Clé d’accès')")
        .bind(Uuid::new_v4()).bind(user_id).bind(credential_id).bind(credential)
        .execute(&mut *tx).await.map_err(|error| {
            if matches!(error, sqlx::Error::Database(ref db) if db.code().as_deref()==Some("23505")) {
                ApiError::new(StatusCode::CONFLICT, "Cette clé d’accès est déjà associée à un compte.")
            } else { ApiError::internal() }
        })?;
    sqlx::query("DELETE FROM passkey_challenges WHERE id=$1").bind(input.challenge_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn start_passkey_authentication(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<PasskeyAuthenticationStartRequest>) -> Result<Json<serde_json::Value>, ApiError> {
    require_same_origin(&state, &headers)?;
    let username = normalize_username(&input.username)?;
    let row = sqlx::query("SELECT id FROM users WHERE username=$1 AND disabled_at IS NULL")
        .bind(username).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Aucune clé d’accès disponible pour ce pseudonyme."))?;
    let user_id: Uuid = row.try_get("id").map_err(|_| ApiError::internal())?;
    if let Some(login_challenge_id) = input.login_challenge_id {
        let valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM passkey_challenges WHERE id=$1 AND user_id=$2 AND kind='login_totp' AND expires_at>NOW())")
            .bind(login_challenge_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
        if !valid { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "La demande de connexion a expiré. Recommencez.")); }
    }
    let values: Vec<serde_json::Value> = sqlx::query_scalar("SELECT credential FROM passkeys WHERE user_id=$1")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let passkeys: Vec<Passkey> = values.into_iter().map(|value| serde_json::from_value(value).map_err(|_| ApiError::internal()))
        .collect::<Result<Vec<_>, _>>()?;
    if passkeys.is_empty() { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Aucune clé d’accès disponible pour ce pseudonyme.")); }
    let (challenge, authentication) = state.webauthn.start_passkey_authentication(&passkeys)
        .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Impossible de préparer l’authentification."))?;
    let challenge_id = Uuid::new_v4();
    let (kind, state_json) = if let Some(login_challenge_id) = input.login_challenge_id {
        ("authenticate_2fa", serde_json::json!({
            "authentication": authentication,
            "login_challenge_id": login_challenge_id
        }))
    } else {
        ("authenticate", serde_json::to_value(authentication).map_err(|_| ApiError::internal())?)
    };
    sqlx::query("INSERT INTO passkey_challenges(id,user_id,kind,state,expires_at) VALUES($1,$2,$3,$4,NOW()+INTERVAL '5 minutes')")
        .bind(challenge_id).bind(user_id).bind(kind).bind(state_json).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(Json(serde_json::json!({"challenge_id":challenge_id,"options":challenge})))
}

async fn finish_passkey_authentication(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<PasskeyAuthenticationFinishRequest>) -> Result<Response, ApiError> {
    require_same_origin(&state, &headers)?;
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let row = sqlx::query("SELECT user_id,kind,state FROM passkey_challenges WHERE id=$1 AND kind IN ('authenticate','authenticate_2fa') AND expires_at>NOW() FOR UPDATE")
        .bind(input.challenge_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::BAD_REQUEST, "Défi d’authentification expiré ou invalide."))?;
    let user_id: Uuid = row.try_get("user_id").map_err(|_| ApiError::internal())?;
    let kind: String = row.try_get("kind").map_err(|_| ApiError::internal())?;
    let state_json: serde_json::Value = row.try_get("state").map_err(|_| ApiError::internal())?;
    let (authentication, login_challenge_id) = if kind == "authenticate_2fa" {
        let authentication: PasskeyAuthentication = serde_json::from_value(
            state_json.get("authentication").cloned().ok_or(ApiError::internal())?
        ).map_err(|_| ApiError::internal())?;
        let login_challenge_id = state_json.get("login_challenge_id").and_then(serde_json::Value::as_str)
            .and_then(|value| Uuid::parse_str(value).ok()).ok_or(ApiError::internal())?;
        let valid = sqlx::query("SELECT id FROM passkey_challenges WHERE id=$1 AND user_id=$2 AND kind='login_totp' AND expires_at>NOW() FOR UPDATE")
            .bind(login_challenge_id).bind(user_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?;
        if valid.is_none() { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "La demande de connexion a expiré. Recommencez.")); }
        (authentication, Some(login_challenge_id))
    } else {
        (serde_json::from_value(state_json).map_err(|_| ApiError::internal())?, None)
    };
    let rows = sqlx::query("SELECT id,credential FROM passkeys WHERE user_id=$1").bind(user_id)
        .fetch_all(&mut *tx).await.map_err(|_| ApiError::internal())?;
    let mut credentials = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(|_| ApiError::internal())?;
        let value: serde_json::Value = row.try_get("credential").map_err(|_| ApiError::internal())?;
        let passkey: Passkey = serde_json::from_value(value).map_err(|_| ApiError::internal())?;
        credentials.push((id, passkey));
    }
    let mut passkeys = credentials.iter().map(|(_, passkey)| passkey.clone()).collect::<Vec<_>>();
    let result = state.webauthn.finish_passkey_authentication(&input.credential, &authentication)
        .map_err(|_| ApiError::new(StatusCode::UNAUTHORIZED, "La vérification de la clé d’accès a échoué."))?;
    for (index, passkey) in passkeys.iter_mut().enumerate() {
        if passkey.update_credential(&result).is_some() {
            let value = serde_json::to_value(passkey).map_err(|_| ApiError::internal())?;
            sqlx::query("UPDATE passkeys SET credential=$1 WHERE id=$2").bind(value).bind(credentials[index].0)
                .execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
        }
    }
    sqlx::query("DELETE FROM passkey_challenges WHERE id=$1").bind(input.challenge_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    if let Some(login_challenge_id) = login_challenge_id {
        sqlx::query("DELETE FROM passkey_challenges WHERE id=$1 AND user_id=$2 AND kind='login_totp'")
            .bind(login_challenge_id).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    }
    let username: String = sqlx::query_scalar("SELECT username FROM users WHERE id=$1 AND disabled_at IS NULL")
        .bind(user_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Compte indisponible."))?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    let token = create_session_token();
    let token_hash = hash_session_token(&token);
    sqlx::query("INSERT INTO sessions(id,user_id,token_hash,expires_at) VALUES($1,$2,$3,NOW()+INTERVAL '30 days')")
        .bind(Uuid::new_v4()).bind(user_id).bind(token_hash).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    let user = PublicUser { id: user_id, username };
    let response = (StatusCode::OK, Json(UserResponse { user })).into_response();
    Ok(with_session_cookie(response, &state, &token))
}

async fn setup_totp(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<TotpPasswordRequest>) -> Result<Json<TotpSetupResponse>, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let password_hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1 AND disabled_at IS NULL")
        .bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Service momentanément occupé."))?;
    let password = input.password.clone();
    let hash = password_hash.clone();
    let valid = tokio::task::spawn_blocking(move || { let _permit = permit; verify_password(&password, &hash) }).await.map_err(|_| ApiError::internal())?;
    if !valid { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect.")); }
    let mut secret = [0_u8; 20];
    OsRng.fill_bytes(&mut secret);
    let encrypted = encrypt_totp_secret(&input.password, user_id, &secret)?;
    sqlx::query("UPDATE users SET totp_pending_secret=$1 WHERE id=$2 AND disabled_at IS NULL")
        .bind(encrypted).bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    let encoded = base32_encode(&secret);
    let username: String = sqlx::query_scalar("SELECT username FROM users WHERE id=$1").bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let uri = format!("otpauth://totp/Lauwk:{username}?secret={encoded}&issuer=Lauwk&algorithm=SHA1&digits=6&period=30");
    let rendered_qr = QrCode::new(uri.as_bytes())
        .map_err(|_| ApiError::internal())?
        .render::<svg::Color>()
        .min_dimensions(256, 256)
        .dark_color(svg::Color("#14231a"))
        .light_color(svg::Color("#ffffff"))
        .build();
    // qrcode-rust prepends an XML declaration; omit it so the SVG can be
    // embedded directly in an <img> data URL and starts with the SVG element.
    let qr_svg = rendered_qr
        .strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>")
        .unwrap_or(&rendered_qr)
        .to_owned();
    Ok(Json(TotpSetupResponse { secret: encoded, otpauth_uri: uri, qr_svg }))
}

async fn enable_totp(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<TotpVerifyRequest>) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Service momentanément occupé."))?;
    let password = input.password.clone();
    let valid = tokio::task::spawn_blocking(move || { let _permit = permit; verify_password(&password, &hash) }).await.map_err(|_| ApiError::internal())?;
    if !valid { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect.")); }
    let encrypted: Vec<u8> = sqlx::query_scalar("SELECT totp_pending_secret FROM users WHERE id=$1")
        .bind(user_id).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .flatten().ok_or(ApiError::new(StatusCode::CONFLICT, "Aucune configuration OTP en attente."))?;
    let secret = decrypt_totp_secret(&input.password, user_id, &encrypted)?;
    if !verify_totp(&secret, &input.code) { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Code OTP incorrect.")); }
    sqlx::query("UPDATE users SET totp_secret=totp_pending_secret,totp_pending_secret=NULL,totp_enabled=TRUE WHERE id=$1")
        .bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn disable_totp(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<TotpVerifyRequest>) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id=$1").bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let permit = state.hash_slots.clone().try_acquire_owned().map_err(|_| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Service momentanément occupé."))?;
    let password = input.password.clone();
    let valid = tokio::task::spawn_blocking(move || { let _permit = permit; verify_password(&password, &hash) }).await.map_err(|_| ApiError::internal())?;
    if !valid { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Mot de passe incorrect.")); }
    let encrypted: Vec<u8> = sqlx::query_scalar("SELECT totp_secret FROM users WHERE id=$1 AND totp_enabled=TRUE")
        .bind(user_id).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .flatten().ok_or(ApiError::new(StatusCode::CONFLICT, "La double authentification OTP n’est pas activée."))?;
    let secret = decrypt_totp_secret(&input.password, user_id, &encrypted)?;
    if !verify_totp(&secret, &input.code) { return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Code OTP incorrect.")); }
    sqlx::query("UPDATE users SET totp_secret=NULL,totp_pending_secret=NULL,totp_enabled=FALSE WHERE id=$1")
        .bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn authenticated_user(state: &AuthState, headers: &HeaderMap) -> Result<Uuid, ApiError> {
    let token = session_cookie(headers, state).ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Authentification requise."))?;
    let token_hash = hash_session_token(token);
    sqlx::query_scalar(
        "SELECT u.id FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=$1 AND s.expires_at>NOW() AND u.disabled_at IS NULL"
    )
    .bind(token_hash).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Session invalide ou expirée."))
}

async fn get_profile(State(state): State<AuthState>, headers: HeaderMap) -> Result<Json<ProfileResponse>, ApiError> {
    let user_id = authenticated_user(&state, &headers).await?;
    let row = sqlx::query("SELECT username,avatar_mime,avatar_data,totp_enabled FROM users WHERE id=$1 AND disabled_at IS NULL")
        .bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let username: String = row.try_get("username").map_err(|_| ApiError::internal())?;
    let mime: Option<String> = row.try_get("avatar_mime").map_err(|_| ApiError::internal())?;
    let data: Option<Vec<u8>> = row.try_get("avatar_data").map_err(|_| ApiError::internal())?;
    let avatar = match (mime, data) {
        (Some(mime), Some(data)) => Some(format!("data:{mime};base64,{}", STANDARD.encode(data))),
        _ => None,
    };
    let two_factor_enabled: bool = row.try_get("totp_enabled").map_err(|_| ApiError::internal())?;
    Ok(Json(ProfileResponse { username, avatar, two_factor_enabled }))
}

async fn update_profile(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<ProfileRequest>) -> Result<Json<ProfileResponse>, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let username = normalize_username(&input.username)?;
    let changed = sqlx::query("UPDATE users SET username=$1 WHERE id=$2 AND disabled_at IS NULL")
        .bind(&username).bind(user_id).execute(&state.pool).await;
    if let Err(error) = &changed {
        if let sqlx::Error::Database(db) = error
            && db.code().as_deref() == Some("23505")
        {
            return Err(ApiError::new(StatusCode::CONFLICT, "Ce pseudonyme est déjà utilisé."));
        }
        return Err(ApiError::internal());
    }
    get_profile(State(state), headers).await
}

async fn update_avatar(State(state): State<AuthState>, headers: HeaderMap, Json(input): Json<AvatarRequest>) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    let mime = input.content_type.as_str();
    let data = STANDARD.decode(input.data.as_bytes()).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Image invalide."))?;
    if data.is_empty() || data.len() > 2 * 1024 * 1024 {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "L’image doit peser au maximum 2 Mo."));
    }
    let valid = match mime {
        "image/png" => data.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => data.starts_with(&[0xff, 0xd8, 0xff]),
        "image/webp" => data.len() >= 12 && &data[..4] == b"RIFF" && &data[8..12] == b"WEBP",
        _ => false,
    };
    if !valid { return Err(ApiError::new(StatusCode::BAD_REQUEST, "Formats acceptés : PNG, JPEG ou WebP.")); }
    sqlx::query("UPDATE users SET avatar_mime=$1,avatar_data=$2 WHERE id=$3 AND disabled_at IS NULL")
        .bind(mime).bind(data).bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_avatar(State(state): State<AuthState>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    require_same_origin(&state, &headers)?;
    let user_id = authenticated_user(&state, &headers).await?;
    sqlx::query("UPDATE users SET avatar_mime=NULL,avatar_data=NULL WHERE id=$1 AND disabled_at IS NULL")
        .bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn me(State(state): State<AuthState>, headers: HeaderMap) -> Result<Response, ApiError> {
    let token = session_cookie(&headers, &state).ok_or(ApiError::new(
        StatusCode::UNAUTHORIZED,
        "Authentification requise.",
    ))?;
    let token_hash = hash_session_token(token);

    let row = sqlx::query(
        "SELECT u.id, u.username \
         FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token_hash = $1 AND s.expires_at > NOW() AND u.disabled_at IS NULL",
    )
    .bind(token_hash)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(
        StatusCode::UNAUTHORIZED,
        "Session invalide ou expirée.",
    ))?;

    let user = PublicUser {
        id: row.try_get("id").map_err(|_| ApiError::internal())?,
        username: row.try_get("username").map_err(|_| ApiError::internal())?,
    };

    let mut response = (StatusCode::OK, Json(UserResponse { user })).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

fn require_same_origin(state: &AuthState, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if origin == Some(state.public_origin.as_ref()) {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Origine de la requête refusée.",
        ))
    }
}

async fn enforce_rate_limit(
    state: &AuthState,
    action: &str,
    username: &str,
    limit: i64,
) -> Result<(), ApiError> {
    let bucket = Sha256::digest(format!("{action}:{username}").as_bytes()).to_vec();
    let attempts: i64 = sqlx::query_scalar(
        "INSERT INTO auth_rate_limits (bucket_hash, window_started_at, attempts) \
         VALUES ($1, NOW(), 1) \
         ON CONFLICT (bucket_hash) DO UPDATE SET \
           attempts = CASE \
             WHEN auth_rate_limits.window_started_at <= NOW() - INTERVAL '15 minutes' THEN 1 \
             ELSE auth_rate_limits.attempts + 1 \
           END, \
           window_started_at = CASE \
             WHEN auth_rate_limits.window_started_at <= NOW() - INTERVAL '15 minutes' THEN NOW() \
             ELSE auth_rate_limits.window_started_at \
           END \
         RETURNING attempts",
    )
    .bind(bucket)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;

    let _ = sqlx::query(
        "DELETE FROM auth_rate_limits WHERE window_started_at < NOW() - INTERVAL '1 day'",
    )
    .execute(&state.pool)
    .await;
    let _ = sqlx::query("DELETE FROM sessions WHERE expires_at <= NOW()")
        .execute(&state.pool)
        .await;

    if attempts > limit {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Trop de tentatives. Réessaie dans quinze minutes.",
        )
        .with_retry_after(900));
    }
    Ok(())
}

fn normalize_username(value: &str) -> Result<String, ApiError> {
    let username = value.trim();
    let valid = (3..=24).contains(&username.len())
        && username.is_ascii()
        && username
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && username.as_bytes()[0].is_ascii_alphanumeric()
        && username.as_bytes()[username.len() - 1].is_ascii_alphanumeric();
    if !valid {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Le pseudonyme doit contenir 3 à 24 caractères : lettres, chiffres, point, tiret ou tiret bas.",
        ));
    }
    Ok(username.to_ascii_lowercase())
}

fn validate_password(password: &str) -> Result<(), ApiError> {
    if !(PASSWORD_MIN_BYTES..=PASSWORD_MAX_BYTES).contains(&password.len()) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Le mot de passe doit contenir au moins 12 caractères et au maximum 1 024 octets.",
        ));
    }
    Ok(())
}

fn argon2id() -> Argon2<'static> {
    let params = Params::new(19 * 1024, 2, 1, None).expect("valid Argon2id parameters");
    Argon2::new(argon2::Algorithm::Argon2id, Version::V0x13, params)
}

fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(argon2id()
        .hash_password(password.as_bytes(), &salt)?
        .to_string())
}

fn verify_password(password: &str, encoded_hash: &str) -> bool {
    PasswordHash::new(encoded_hash).ok().is_some_and(|parsed| {
        argon2id()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok()
    })
}

fn create_session_token() -> String {
    let mut bytes = [0_u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn hash_session_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn session_cookie<'a>(headers: &'a HeaderMap, state: &AuthState) -> Option<&'a str> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    let expected = session_cookie_name(state);
    let mut matching = raw.split(';').filter_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        (name == expected).then_some(value)
    });
    let value = matching.next()?;
    // Never choose arbitrarily between duplicate same-name cookies: older Path/Domain
    // variants can otherwise authenticate the browser as a different account.
    if matching.next().is_some() || value.is_empty() || value.len() > 64 { return None; }
    Some(value)
}

fn session_cookie_name(state: &AuthState) -> &'static str {
    if state.secure_cookie { SESSION_COOKIE } else { DEV_SESSION_COOKIE }
}

fn clear_session_cookie(mut response: Response, state: &AuthState) -> Response {
    let cookie = format!("{}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax{}", session_cookie_name(state), if state.secure_cookie { "; Secure" } else { "" });
    response.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).expect("generated clearing cookie is valid"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn with_session_cookie(mut response: Response, state: &AuthState, token: &str) -> Response {
    let mut cookie = format!(
        "{}={token}; Path=/; Max-Age={SESSION_SECONDS}; HttpOnly; SameSite=Lax",
        session_cookie_name(state)
    );
    if state.secure_cookie {
        cookie.push_str("; Secure");
    }
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).expect("generated session cookie is valid"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_matches_rfc_6238_sha1_vector() {
        assert_eq!(totp_code(b"12345678901234567890", 59), "287082");
    }

    #[test]
    fn encrypted_totp_secret_is_bound_to_password_and_account() {
        let user_id = Uuid::new_v4();
        let secret = b"01234567890123456789";
        let encrypted = encrypt_totp_secret("a-long-test-password", user_id, secret).unwrap();
        assert_eq!(decrypt_totp_secret("a-long-test-password", user_id, &encrypted).unwrap(), secret);
        assert!(decrypt_totp_secret("wrong-password", user_id, &encrypted).is_err());
        assert!(decrypt_totp_secret("a-long-test-password", Uuid::new_v4(), &encrypted).is_err());
    }

    #[test]
    fn usernames_are_normalized_and_bounded() {
        assert_eq!(normalize_username("  Alice_01 ").unwrap(), "alice_01");
        assert!(normalize_username("ab").is_err());
        assert!(normalize_username("a b").is_err());
        assert!(normalize_username("' OR 1=1 --").is_err());
        assert!(normalize_username("étoile").is_err());
        assert!(normalize_username(".alice").is_err());
    }

    #[test]
    fn session_tokens_are_random_and_url_safe() {
        let first = create_session_token();
        let second = create_session_token();
        assert_ne!(first, second);
        assert_eq!(URL_SAFE_NO_PAD.decode(first).unwrap().len(), 32);
    }

    #[test]
    fn password_hashes_are_not_reversible_and_verify() {
        let hash = hash_password("a-long-test-password").unwrap();
        assert!(verify_password("a-long-test-password", &hash));
        assert!(!verify_password("wrong-password", &hash));
        assert!(hash.starts_with("$argon2id$"));
    }
}
