use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{sse::{Event, KeepAlive, Sse}, IntoResponse, Response},
    routing::{get, post, put, patch, delete},
};
use base64::{Engine as _, engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{fs, io::{AsyncReadExt, AsyncWriteExt}, sync::broadcast};
use tokio_stream::wrappers::BroadcastStream;
use futures_util::StreamExt;
use tower_http::set_header::SetResponseHeaderLayer;
use uuid::Uuid;

const MAX_ENVELOPE: usize = 1_048_576;
const MAX_REACTION_ENVELOPE: usize = 4_096;
const ENVELOPE_MAGIC: &[u8; 4] = b"LWK1";
const ENVELOPE_APPLICATION: u8 = 1;
const ENVELOPE_COMMIT: u8 = 2;
const ENVELOPE_WELCOME: u8 = 3;
const ENVELOPE_METADATA: u8 = 4;
const ENVELOPE_REACTION: u8 = 5;
const MAX_FILE_BYTES: i64 = 500_000_000;
const MAX_ATTACHMENT_CIPHERTEXT: i64 = 502_000_000;
const CHUNK_SIZE: usize = 4 * 1024 * 1024;
const MAX_GROUP_MEMBERS: usize = 100;
const MESSAGE_PAGE_SIZE: i64 = 50;

#[derive(Clone)]
pub struct MessagingState {
    pool: PgPool,
    public_origin: Arc<str>,
    storage_dir: Arc<PathBuf>,
    events: broadcast::Sender<UserEvent>,
}

impl MessagingState {
    pub fn new(pool: PgPool, public_origin: String, storage_dir: PathBuf) -> Self {
        Self {
            pool,
            public_origin: Arc::from(public_origin.trim_end_matches('/').to_owned()),
            storage_dir: Arc::new(storage_dir),
            events: broadcast::channel(2048).0,
        }
    }

    pub async fn initialize(
        pool: PgPool,
        public_origin: String,
        storage_dir: PathBuf,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let state = Self::new(pool, public_origin, storage_dir);
        let root = state.storage_dir.join("attachments");
        fs::create_dir_all(&root).await?;

        let expired: Vec<Uuid> = sqlx::query_scalar(
            "DELETE FROM attachments WHERE state='uploading' AND expires_at<=NOW() RETURNING id"
        )
        .fetch_all(&state.pool)
        .await?;
        for id in expired {
            let _ = fs::remove_dir_all(state.attachment_dir(id)).await;
        }

        let rows = sqlx::query("SELECT id,state,chunk_count FROM attachments")
            .fetch_all(&state.pool)
            .await?;
        let mut records = HashMap::with_capacity(rows.len());
        for row in rows {
            let id: Uuid = row.try_get("id")?;
            let status: String = row.try_get("state")?;
            let count: i32 = row.try_get("chunk_count")?;
            records.insert(id, (status, count));
        }

        let mut entries = fs::read_dir(&root).await?;
        while let Some(entry) = entries.next_entry().await? {
            if !entry.file_type().await?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let keep = Uuid::parse_str(&name)
                .ok()
                .and_then(|id| records.get(&id))
                .is_some_and(|(status, _)| status != "deleted");
            if !keep {
                let _ = fs::remove_dir_all(entry.path()).await;
            }
        }

        for (id, (status, count)) in records {
            if status == "deleted" {
                let _ = fs::remove_dir_all(state.attachment_dir(id)).await;
                continue;
            }
            if status != "ready" {
                continue;
            }
            let chunks = sqlx::query(
                "SELECT chunk_index,byte_length FROM attachment_chunks WHERE attachment_id=$1 ORDER BY chunk_index"
            )
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
            let mut valid = chunks.len() == count as usize;
            for (expected_index, chunk) in chunks.iter().enumerate() {
                let index: i32 = chunk.try_get("chunk_index")?;
                let byte_length: i32 = chunk.try_get("byte_length")?;
                if index != expected_index as i32 {
                    valid = false;
                    break;
                }
                match fs::metadata(state.chunk_path(id, index)).await {
                    Ok(metadata) if metadata.len() == byte_length as u64 => {}
                    _ => {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid {
                sqlx::query("UPDATE attachments SET state='deleted' WHERE id=$1")
                    .bind(id)
                    .execute(&state.pool)
                    .await?;
                let _ = fs::remove_dir_all(state.attachment_dir(id)).await;
            }
        }

        Ok(state)
    }

    fn attachment_dir(&self, id: Uuid) -> PathBuf {
        self.storage_dir.join("attachments").join(id.to_string())
    }

    fn chunk_path(&self, id: Uuid, index: i32) -> PathBuf {
        self.attachment_dir(id).join(format!("chunk-{index:03}"))
    }
}


#[derive(Clone, Debug)]
struct UserEvent {
    user_id: Uuid,
    event: String,
    conversation_id: Option<Uuid>,
}

async fn publish_conversation_event(state: &MessagingState, conversation_id: Uuid, event: &'static str) {
    let recipients = sqlx::query_scalar::<_, Uuid>(
        "SELECT user_id FROM conversation_members WHERE conversation_id=$1 AND left_at IS NULL"
    ).bind(conversation_id).fetch_all(&state.pool).await;
    if let Ok(user_ids) = recipients {
        for user_id in user_ids {
            let _ = state.events.send(UserEvent { user_id, event: event.to_owned(), conversation_id: Some(conversation_id) });
        }
    }
}

async fn event_stream(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let user_id = current_user(&state, &headers).await?;
    let receiver = state.events.subscribe();
    let stream = BroadcastStream::new(receiver).filter_map(move |message| {
        let user_id = user_id;
        async move {
            match message {
                Ok(item) if item.user_id == user_id => {
                    let mut event = Event::default().event(item.event);
                    if let Some(conversation_id) = item.conversation_id {
                        event = event.json_data(serde_json::json!({"conversation_id": conversation_id})).ok()?;
                    }
                    Some(Ok(event))
                }
                _ => None,
            }
        }
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(20)).text("keepalive")))
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: &'static str,
}

impl ApiError {
    fn new(status: StatusCode, message: &'static str) -> Self {
        Self { status, message }
    }
    fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Une erreur interne est survenue.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (self.status, Json(serde_json::json!({"error": self.message}))).into_response();
        response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        response
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DirectRequest { username: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockRequest { username: String }

#[derive(Serialize)]
struct BlockItem { username: String, blocked_at: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupRequest { name_envelope: Option<String>, members: Vec<String>, device_id: Uuid }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupInvitationRequest { username: String }

#[derive(Serialize)]
struct GroupInvitationResponse { id: Uuid, conversation_id: Uuid, username: String }

#[derive(Serialize)]
struct GroupInvitationAccepted { conversation_id: Uuid }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MetadataRequest { envelope: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewDeviceRequest { id: Uuid, label: String, protocol_version: i16, bundle: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateDeviceBundleRequest { protocol_version: i16, bundle: String }

#[derive(Serialize)]
struct DeviceItem { id: Uuid, label: String, protocol_version: i16, bundle: String, created_at: String, last_seen_at: String }

#[derive(Serialize)]
struct PublicDeviceBundle { device_id: Uuid, protocol_version: i16, bundle: String, published_at: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewMessageRequest {
    id: Uuid,
    device_id: Uuid,
    protocol_version: i16,
    envelope: String,
    reply_to_message_id: Option<Uuid>,
    attachment_ids: Vec<Uuid>,
    recipient_device_id: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditMessageRequest { protocol_version: i16, envelope: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewReactionRequest {
    id: Uuid,
    device_id: Uuid,
    envelope: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewUploadRequest {
    conversation_id: Uuid,
    device_id: Uuid,
    size_bytes: i64,
    sha256: Option<String>,
}

#[derive(Deserialize)]
struct MessageQuery {
    before: Option<Uuid>,
    sync: Option<bool>,
}

#[derive(Serialize)]
struct IceServersResponse { ice_servers: Vec<serde_json::Value>, turn_configured: bool }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallRequest { conversation_id: Uuid, call_type: String }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallSignalRequest { kind: String, payload: serde_json::Value }

#[derive(Deserialize)]
struct CallSignalQuery { after: Option<i64> }

#[derive(Serialize)]
struct CallCreated { id: Uuid, conversation_id: Uuid, peer_user_id: Uuid, call_type: String }

#[derive(Serialize)]
struct IncomingCallItem { id: Uuid, conversation_id: Uuid, caller_user_id: Uuid, caller_username: String, call_type: String, created_at: String }

#[derive(Serialize)]
struct CallHistoryItem { id: Uuid, conversation_id: Uuid, peer_username: String, direction: String, call_type: String, status: String, created_at: String, answered_at: Option<String>, ended_at: Option<String> }

#[derive(Serialize)]
struct CallSignalItem { id: i64, sender_user_id: Uuid, kind: String, payload: serde_json::Value, created_at: String }

#[derive(Serialize)]
struct CallSignalBatch { status: String, signals: Vec<CallSignalItem> }

#[derive(Serialize)]
struct ConversationItem {
    id: Uuid,
    kind: String,
    created_at: String,
    updated_at: String,
    members: Vec<MemberItem>,
    metadata_envelope: Option<String>,
}

#[derive(Serialize)]
struct MemberItem {
    user_id: Uuid,
    username: String,
    role: String,
    avatar_url: Option<String>,
}

#[derive(Serialize)]
struct PendingDeviceJoin {
    device_id: Uuid,
    user_id: Uuid,
    username: String,
    label: String,
    bundle: String,
}

#[derive(Serialize)]
struct MessageItem {
    id: Uuid,
    sender_user_id: Uuid,
    sender_device_id: Uuid,
    protocol_version: i16,
    envelope: String,
    reply_to_message_id: Option<Uuid>,
    attachment_ids: Vec<Uuid>,
    recipient_device_id: Option<Uuid>,
    created_at: String,
    edited_at: Option<String>,
    deleted: bool,
}

#[derive(Serialize)]
struct ReactionItem {
    id: Uuid,
    message_id: Uuid,
    actor_user_id: Uuid,
    actor_device_id: Uuid,
    envelope: String,
    created_at: String,
}

#[derive(Serialize)]
struct AttachmentConfig { max_file_bytes: i64, chunk_size: usize, gcm_tag_bytes: usize }

#[derive(Serialize)]
struct UploadCreated {
    id: Uuid,
    chunk_size: usize,
    chunk_count: usize,
    expires_in_seconds: u64,
}

#[derive(Serialize)]
struct UploadStatus {
    id: Uuid,
    state: String,
    uploaded_chunks: Vec<i32>,
    chunk_count: i32,
}

#[derive(Serialize)]
struct UploadCompleted {
    attachment_id: Uuid,
    size_bytes: i64,
    sha256: String,
}

pub fn router(state: MessagingState) -> Router {
    Router::new()
        .route("/events", get(event_stream))
        .route("/devices", get(list_devices).post(create_device))
        .route("/devices/{id}/bind", post(bind_device))
        .route("/devices/{id}/key-package", put(update_device_key_package))
        .route("/blocks", get(list_blocks).post(create_block))
        .route("/blocks/{username}", delete(remove_block))
        .route("/devices/{id}", delete(revoke_device))
        .route("/users/{username}/devices", get(list_user_device_bundles))
        .route("/users/{id}/avatar", get(get_member_avatar))
        .route("/conversations", get(list_conversations))
        .route("/conversations/direct", post(create_direct))
        .route("/conversations/group", post(create_group))
        .route("/conversations/{id}/invites", post(create_group_invitation))
        .route("/group-invitations/{id}/accept", post(accept_group_invitation))
        .route("/group-invitations/{id}/decline", post(decline_group_invitation))
        .route("/conversations/{id}/metadata", patch(update_conversation_metadata))
        .route("/conversations/{id}/messages", get(list_messages).post(send_message))
        .route("/messages/{id}", patch(edit_message).delete(delete_message))
        .route("/messages/{id}/reactions", get(list_reactions).post(add_reaction))
        .route("/conversations/{id}/reactions", get(list_conversation_reactions))
        .route("/conversations/{id}/device-joins/claim", post(claim_device_joins).delete(release_device_joins))
        .route("/conversations/{id}/device-joins/request", post(request_device_join_retry))
        .route("/conversations/{id}/devices/self", post(mark_current_device_joined))
        .route("/reactions/{id}", delete(remove_reaction))
        .route("/calls/ice-servers", get(get_ice_servers))
        .route("/calls", post(create_call))
        .route("/calls/incoming", get(list_incoming_calls))
        .route("/calls/recent", get(list_recent_calls))
        .route("/calls/{id}/signals", get(list_call_signals).post(send_call_signal))
        .route("/calls/{id}/answer", post(answer_call))
        .route("/calls/{id}/end", post(end_call))
        .route("/attachments/config", get(attachment_config))
        .route("/attachments/uploads", post(create_upload))
        .route("/attachments/uploads/{id}", get(upload_status).post(finish_upload))
        .route("/attachments/uploads/{id}/chunks/{index}", put(upload_chunk))
        .route("/attachments/{id}/chunks/{index}", get(download_chunk))
        .route("/attachments/{id}", delete(delete_attachment))
        .layer(axum::extract::DefaultBodyLimit::max(CHUNK_SIZE + 1024))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        ))
        .with_state(state)
}

fn require_origin(state: &MessagingState, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if origin == Some(state.public_origin.as_ref()) {
        Ok(())
    } else {
        Err(ApiError::new(StatusCode::FORBIDDEN, "Origine de la requête refusée."))
    }
}

fn session_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    let mut matching = raw.split(';').filter_map(|part| {
        let (name, value) = part.trim().split_once('=')?;
        matches!(name, "__Host-lauwk_session" | "lauwk_session_dev")
            .then_some(value)
    });
    let value = matching.next()?;
    // Accept only one Lauwk session cookie; never select an ambiguous account.
    if matching.next().is_some() || value.is_empty() || value.len() > 64 {
        return None;
    }
    Some(value)
}

async fn current_account(
    state: &MessagingState,
    headers: &HeaderMap,
) -> Result<(Uuid, Vec<u8>, Option<Uuid>), ApiError> {
    let token = session_token(headers)
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Authentification requise."))?;
    let token_hash = Sha256::digest(token.as_bytes()).to_vec();
    let row = sqlx::query(
        "SELECT u.id,s.device_id FROM sessions s JOIN users u ON u.id=s.user_id \
         WHERE s.token_hash=$1 AND s.expires_at>NOW() AND u.disabled_at IS NULL"
    )
    .bind(&token_hash)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Session invalide ou expirée."))?;
    Ok((
        row.try_get("id").map_err(|_| ApiError::internal())?,
        token_hash,
        row.try_get("device_id").map_err(|_| ApiError::internal())?,
    ))
}

async fn current_user(state: &MessagingState, headers: &HeaderMap) -> Result<Uuid, ApiError> {
    let (user_id, _, device_id) = current_account(state, headers).await?;
    let device_id = device_id.ok_or(ApiError::new(
        StatusCode::FORBIDDEN,
        "Enregistre cet appareil avant d'utiliser la messagerie.",
    ))?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM devices WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL)"
    )
    .bind(device_id)
    .bind(user_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;
    if !active {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "Cet appareil a été révoqué."));
    }
    Ok(user_id)
}

async fn require_member(state: &MessagingState, user_id: Uuid, conversation_id: Uuid) -> Result<(), ApiError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM conversation_members WHERE conversation_id=$1 AND user_id=$2 AND left_at IS NULL)"
    )
    .bind(conversation_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if exists { Ok(()) } else { Err(ApiError::new(StatusCode::NOT_FOUND, "Conversation introuvable.")) }
}

async fn require_device(
    state: &MessagingState,
    user_id: Uuid,
    device_id: Uuid,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let token = session_token(headers)
        .ok_or(ApiError::new(StatusCode::UNAUTHORIZED, "Authentification requise."))?;
    let token_hash = Sha256::digest(token.as_bytes()).to_vec();
    let bound: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sessions s JOIN devices d ON d.id=s.device_id \
         WHERE s.token_hash=$1 AND s.user_id=$2 AND s.device_id=$3 \
         AND s.expires_at>NOW() AND d.revoked_at IS NULL)"
    )
    .bind(token_hash)
    .bind(user_id)
    .bind(device_id)
    .fetch_one(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;
    if bound {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "L'appareil ne correspond pas à cette session ou a été révoqué.",
        ))
    }
}


async fn list_blocks(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Json<Vec<BlockItem>>, ApiError> {
    let user_id = current_account(&state, &headers).await?.0;
    let rows = sqlx::query("SELECT u.username, b.created_at::text AS blocked_at FROM user_blocks b JOIN users u ON u.id=b.blocked_user_id WHERE b.blocker_user_id=$1 AND u.disabled_at IS NULL ORDER BY b.created_at DESC")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let items = rows.into_iter().map(|row| Ok(BlockItem {
        username: row.try_get("username").map_err(|_| ApiError::internal())?,
        blocked_at: row.try_get("blocked_at").map_err(|_| ApiError::internal())?,
    })).collect::<Result<Vec<_>, ApiError>>()?;
    Ok(Json(items))
}

async fn create_block(State(state): State<MessagingState>, headers: HeaderMap, Json(input): Json<BlockRequest>) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_account(&state, &headers).await?.0;
    let username = input.username.trim().to_ascii_lowercase();
    if !(3..=24).contains(&username.len()) || !username.is_ascii()
        || !username.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        || !username.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !username.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Pseudonyme invalide."));
    }
    let blocked_user_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username=$1 AND disabled_at IS NULL")
        .bind(username).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Utilisateur introuvable."))?;
    if blocked_user_id == user_id {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Vous ne pouvez pas bloquer votre propre compte."));
    }
    sqlx::query("INSERT INTO user_blocks(blocker_user_id,blocked_user_id) VALUES($1,$2) ON CONFLICT DO NOTHING")
        .bind(user_id).bind(blocked_user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    let ended_calls: Vec<Uuid> = sqlx::query_scalar("UPDATE calls SET status='ended',ended_at=NOW() WHERE ((caller_user_id=$1 AND callee_user_id=$2) OR (caller_user_id=$2 AND callee_user_id=$1)) AND status IN ('ringing','active') RETURNING id")
        .bind(user_id).bind(blocked_user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    for call_id in ended_calls {
        sqlx::query("DELETE FROM call_signals WHERE call_id=$1").bind(call_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_block(State(state): State<MessagingState>, Path(username): Path<String>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_account(&state, &headers).await?.0;
    let normalized = username.trim().to_ascii_lowercase();
    let result = sqlx::query("DELETE FROM user_blocks b USING users u WHERE b.blocker_user_id=$1 AND b.blocked_user_id=u.id AND u.username=$2")
        .bind(user_id).bind(normalized).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    if result.rows_affected() == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Compte bloqué introuvable."));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn list_user_device_bundles(
    State(state): State<MessagingState>,
    Path(username): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Vec<PublicDeviceBundle>>, ApiError> {
    let _requester = current_user(&state, &headers).await?;
    let normalized = username.trim().to_ascii_lowercase();
    if !(3..=24).contains(&normalized.len())
        || !normalized.is_ascii()
        || !normalized.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Pseudonyme invalide."));
    }
    let rows = sqlx::query(
        "SELECT d.id,b.protocol_version,b.bundle,b.published_at::text AS published_at \
         FROM devices d JOIN device_key_bundles b ON b.device_id=d.id \
         JOIN users u ON u.id=d.user_id \
         WHERE u.username=$1 AND u.disabled_at IS NULL AND d.revoked_at IS NULL \
         AND (b.expires_at IS NULL OR b.expires_at>NOW()) ORDER BY d.created_at"
    )
    .bind(normalized)
    .fetch_all(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?;
    let bundles = rows.into_iter().map(|row| Ok(PublicDeviceBundle {
        device_id: row.try_get("id").map_err(|_| ApiError::internal())?,
        protocol_version: row.try_get("protocol_version").map_err(|_| ApiError::internal())?,
        bundle: URL_SAFE_NO_PAD.encode(row.try_get::<Vec<u8>, _>("bundle").map_err(|_| ApiError::internal())?),
        published_at: row.try_get("published_at").map_err(|_| ApiError::internal())?,
    })).collect::<Result<Vec<_>, ApiError>>()?;
    Ok(Json(bundles))
}

async fn list_devices(State(state):State<MessagingState>,headers:HeaderMap)->Result<Json<Vec<DeviceItem>>,ApiError>{
    let user_id=current_user(&state,&headers).await?;
    let rows=sqlx::query("SELECT d.id,d.label,d.created_at::text AS created_at,d.last_seen_at::text AS last_seen_at,b.protocol_version,b.bundle FROM devices d JOIN device_key_bundles b ON b.device_id=d.id WHERE d.user_id=$1 AND d.revoked_at IS NULL ORDER BY d.created_at")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    let items=rows.into_iter().map(|r|Ok(DeviceItem{
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        label:r.try_get("label").map_err(|_|ApiError::internal())?,
        protocol_version:r.try_get("protocol_version").map_err(|_|ApiError::internal())?,
        bundle:URL_SAFE_NO_PAD.encode(r.try_get::<Vec<u8>,_>("bundle").map_err(|_|ApiError::internal())?),
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
        last_seen_at:r.try_get("last_seen_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(items))
}

async fn create_device(State(state):State<MessagingState>,headers:HeaderMap,Json(input):Json<NewDeviceRequest>)->Result<(StatusCode,Json<DeviceItem>),ApiError>{
    require_origin(&state,&headers)?;
    let (user_id, token_hash, session_device) = current_account(&state, &headers).await?;
    if session_device.is_some() {
        return Err(ApiError::new(StatusCode::CONFLICT, "Cette session est déjà liée à un appareil."));
    }
    let label=input.label.trim();
    if label.is_empty()||label.len()>48||input.protocol_version<=0{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Informations d'appareil invalides."));}
    let bundle=decode_envelope(&input.bundle,65536)?;
    let mut tx=state.pool.begin().await.map_err(|_|ApiError::internal())?;
    sqlx::query("INSERT INTO devices(id,user_id,label) VALUES($1,$2,$3)")
        .bind(input.id).bind(user_id).bind(label).execute(&mut *tx).await.map_err(|e|if matches!(e,sqlx::Error::Database(ref d) if d.code().as_deref()==Some("23505")){ApiError::new(StatusCode::CONFLICT,"Cet identifiant d'appareil existe déjà.")}else{ApiError::internal()})?;
    sqlx::query("INSERT INTO device_key_bundles(device_id,protocol_version,bundle,expires_at) VALUES($1,$2,$3,NOW()+INTERVAL '7 days')")
        .bind(input.id).bind(input.protocol_version).bind(&bundle).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    let bound = sqlx::query("UPDATE sessions SET device_id=$1 WHERE token_hash=$2 AND user_id=$3 AND device_id IS NULL AND expires_at>NOW()")
        .bind(input.id).bind(&token_hash).bind(user_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    if bound.rows_affected() != 1 {
        return Err(ApiError::new(StatusCode::CONFLICT, "La session a déjà été associée à un appareil."));
    }
    tx.commit().await.map_err(|_|ApiError::internal())?;
    let row=sqlx::query("SELECT created_at::text AS created_at,last_seen_at::text AS last_seen_at FROM devices WHERE id=$1")
        .bind(input.id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok((StatusCode::CREATED,Json(DeviceItem{
        id:input.id,
        label:label.to_owned(),
        protocol_version:input.protocol_version,
        bundle:URL_SAFE_NO_PAD.encode(bundle),
        created_at:row.try_get("created_at").map_err(|_|ApiError::internal())?,
        last_seen_at:row.try_get("last_seen_at").map_err(|_|ApiError::internal())?,
    })))
}

async fn update_device_key_package(State(state): State<MessagingState>, Path(device_id): Path<Uuid>, headers: HeaderMap, Json(input): Json<UpdateDeviceBundleRequest>) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    require_device(&state, user_id, device_id, &headers).await?;
    if input.protocol_version != 1 {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Version de protocole MLS non prise en charge."));
    }
    let bundle = decode_envelope(&input.bundle, 65_536)?;
    let updated = sqlx::query("UPDATE device_key_bundles SET protocol_version=$1,bundle=$2,published_at=NOW(),expires_at=NOW()+INTERVAL '7 days' WHERE device_id=$3")
        .bind(input.protocol_version).bind(bundle).bind(device_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if updated.rows_affected() != 1 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Appareil introuvable."));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn bind_device(State(state): State<MessagingState>, Path(device_id): Path<Uuid>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, token_hash, session_device) = current_account(&state, &headers).await?;
    if session_device == Some(device_id) {
        return Ok(StatusCode::NO_CONTENT);
    }
    if session_device.is_some() {
        return Err(ApiError::new(StatusCode::CONFLICT, "Cette session est déjà liée à un autre appareil."));
    }
    let active: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM devices WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL)")
        .bind(device_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if !active {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Appareil introuvable ou révoqué."));
    }
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let bound = sqlx::query("UPDATE sessions SET device_id=$1 WHERE token_hash=$2 AND user_id=$3 AND device_id IS NULL AND expires_at>NOW()")
        .bind(device_id).bind(token_hash).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    if bound.rows_affected() != 1 {
        return Err(ApiError::new(StatusCode::CONFLICT, "La session a déjà été associée à un appareil."));
    }
    sqlx::query("UPDATE devices SET last_seen_at=NOW() WHERE id=$1 AND user_id=$2")
        .bind(device_id).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke_device(State(state):State<MessagingState>,Path(device_id):Path<Uuid>,headers:HeaderMap)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let result=sqlx::query("UPDATE devices SET revoked_at=NOW() WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL")
        .bind(device_id).bind(user_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0{return Err(ApiError::new(StatusCode::NOT_FOUND,"Appareil introuvable."));}
    sqlx::query("UPDATE sessions SET expires_at=NOW() WHERE device_id=$1")
        .bind(device_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    sqlx::query("DELETE FROM conversation_device_join_locks WHERE locked_by_device_id=$1")
        .bind(device_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    sqlx::query("DELETE FROM conversation_devices WHERE device_id=$1")
        .bind(device_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_member_avatar(
    State(state): State<MessagingState>,
    Path(target_user_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let viewer_id = current_user(&state, &headers).await?;
    let row = sqlx::query(
        "SELECT u.avatar_mime,u.avatar_data FROM users u
         WHERE u.id=$2 AND u.disabled_at IS NULL
           AND EXISTS (
             SELECT 1 FROM conversation_members mine
             JOIN conversation_members peer ON peer.conversation_id=mine.conversation_id
             WHERE mine.user_id=$1 AND peer.user_id=u.id
               AND mine.left_at IS NULL AND peer.left_at IS NULL
           )"
    )
    .bind(viewer_id)
    .bind(target_user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Photo de profil introuvable."))?;
    let mime: Option<String> = row.try_get("avatar_mime").map_err(|_| ApiError::internal())?;
    let data: Option<Vec<u8>> = row.try_get("avatar_data").map_err(|_| ApiError::internal())?;
    let (mime, data) = match (mime, data) {
        (Some(mime), Some(data)) => (mime, data),
        _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "Photo de profil introuvable.")),
    };
    let mut response = (StatusCode::OK, [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-store".to_owned())], axum::body::Body::from(data)).into_response();
    response.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(response)
}

async fn list_conversations(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Json<Vec<ConversationItem>>, ApiError> {
    let user_id = current_user(&state, &headers).await?;
    let rows = sqlx::query(
        "SELECT c.id, c.kind, c.metadata_envelope, c.created_at::text AS created_at, c.updated_at::text AS updated_at          FROM conversations c JOIN conversation_members mine ON mine.conversation_id=c.id          WHERE mine.user_id=$1 AND mine.left_at IS NULL ORDER BY c.updated_at DESC LIMIT 200"
    ).bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let id: Uuid = row.try_get("id").map_err(|_| ApiError::internal())?;
        let members = sqlx::query(
            "SELECT u.id AS user_id,CASE WHEN u.disabled_at IS NOT NULL THEN 'Utilisateur inconnu' ELSE u.username END AS username,cm.role,(u.avatar_mime IS NOT NULL AND u.disabled_at IS NULL) AS has_avatar FROM conversation_members cm JOIN users u ON u.id=cm.user_id WHERE cm.conversation_id=$1 AND cm.left_at IS NULL ORDER BY cm.joined_at"
        ).bind(id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
        let members = members.into_iter().map(|m| Ok(MemberItem {
            user_id: m.try_get("user_id").map_err(|_| ApiError::internal())?,
            username: m.try_get("username").map_err(|_| ApiError::internal())?,
            role: m.try_get("role").map_err(|_| ApiError::internal())?,
            avatar_url: if m.try_get::<bool, _>("has_avatar").map_err(|_| ApiError::internal())? {
                Some(format!("/api/users/{}/avatar", m.try_get::<Uuid, _>("user_id").map_err(|_| ApiError::internal())?))
            } else { None },
        })).collect::<Result<Vec<_>, ApiError>>()?;
        items.push(ConversationItem {
            id,
            kind: row.try_get("kind").map_err(|_| ApiError::internal())?,
            created_at: row.try_get("created_at").map_err(|_| ApiError::internal())?,
            updated_at: row.try_get("updated_at").map_err(|_| ApiError::internal())?,
            members,
            metadata_envelope: row.try_get::<Option<Vec<u8>>,_>("metadata_envelope").map_err(|_| ApiError::internal())?.map(|v| URL_SAFE_NO_PAD.encode(v)),
        });
    }
    Ok(Json(items))
}

async fn create_direct(State(state): State<MessagingState>, headers: HeaderMap, Json(input): Json<DirectRequest>) -> Result<(StatusCode, Json<ConversationItem>), ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    let username = input.username.trim().to_ascii_lowercase();
    if !(3..=24).contains(&username.len()) || !username.is_ascii() ||
       !username.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'_'|b'-'|b'.')) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Pseudonyme invalide."));
    }
    let peer_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE username=$1 AND disabled_at IS NULL")
        .bind(username).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Utilisateur introuvable."))?;
    if peer_id == user_id { return Err(ApiError::new(StatusCode::BAD_REQUEST, "Une conversation avec soi-même n'est pas possible.")); }
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_user_id=$1 AND blocked_user_id=$2) OR (blocker_user_id=$2 AND blocked_user_id=$1))")
        .bind(user_id).bind(peer_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Cette conversation n'est pas disponible en raison d'un blocage.")); }
    let (low, high) = if user_id < peer_id { (user_id, peer_id) } else { (peer_id, user_id) };
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    if let Some(id) = sqlx::query_scalar::<_, Uuid>("SELECT id FROM direct_conversation_pairs WHERE user_low=$1 AND user_high=$2")
        .bind(low).bind(high).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())? {
        tx.commit().await.map_err(|_| ApiError::internal())?;
        return conversation_response(&state, id, StatusCode::OK).await;
    }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO conversations(id,kind,created_by) VALUES($1,'direct',$2)")
        .bind(id).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    for member in [user_id, peer_id] {
        sqlx::query("INSERT INTO conversation_members(conversation_id,user_id,role) VALUES($1,$2,CASE WHEN $2=$3 THEN 'owner' ELSE 'member' END)")
            .bind(id).bind(member).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    }
    let inserted = sqlx::query("INSERT INTO direct_conversation_pairs(id,user_low,user_high) VALUES($1,$2,$3) ON CONFLICT(user_low,user_high) DO NOTHING")
        .bind(id).bind(low).bind(high).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    if inserted.rows_affected() == 0 {
        tx.rollback().await.map_err(|_| ApiError::internal())?;
        let existing: Uuid = sqlx::query_scalar("SELECT id FROM direct_conversation_pairs WHERE user_low=$1 AND user_high=$2")
            .bind(low).bind(high).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
        return conversation_response(&state, existing, StatusCode::OK).await;
    }
    tx.commit().await.map_err(|_| ApiError::internal())?;
    publish_conversation_event(&state, id, "conversation").await;
    conversation_response(&state, id, StatusCode::CREATED).await
}

async fn update_conversation_metadata(State(state): State<MessagingState>, Path(conversation_id): Path<Uuid>, headers: HeaderMap, Json(input): Json<MetadataRequest>) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Enregistre cet appareil avant d'utiliser la messagerie."))?;
    require_member(&state, user_id, conversation_id).await?;
    require_device(&state, user_id, device_id, &headers).await?;
    let is_group_owner: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM conversations c JOIN conversation_members cm ON cm.conversation_id=c.id WHERE c.id=$1 AND c.kind='group' AND cm.user_id=$2 AND cm.role='owner' AND cm.left_at IS NULL)"
    ).bind(conversation_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if !is_group_owner {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Seul le propriétaire du groupe peut modifier ses métadonnées."));
    }
    let envelope = decode_envelope(&input.envelope, 4096)?;
    if envelope_kind(&envelope) != Some(ENVELOPE_METADATA) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Enveloppe de métadonnées invalide."));
    }
    sqlx::query("UPDATE conversations SET metadata_envelope=$1,updated_at=NOW() WHERE id=$2")
        .bind(envelope).bind(conversation_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    publish_conversation_event(&state, conversation_id, "conversation").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_group(State(state): State<MessagingState>, headers: HeaderMap, Json(input): Json<GroupRequest>) -> Result<(StatusCode, Json<ConversationItem>), ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    require_device(&state, user_id, input.device_id, &headers).await?;
    let name = input.name_envelope.as_deref().map(|value| decode_envelope(value, 4096)).transpose()?;
    if name.as_deref().is_some_and(|bytes| envelope_kind(bytes) != Some(ENVELOPE_METADATA)) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Les métadonnées du groupe doivent utiliser une enveloppe metadata."));
    }
    if input.members.len() > MAX_GROUP_MEMBERS - 1 { return Err(ApiError::new(StatusCode::BAD_REQUEST, "Un groupe ne peut pas dépasser 100 membres.")); }
    let mut usernames = input.members.into_iter().map(|n| n.trim().to_ascii_lowercase()).collect::<Vec<_>>();
    usernames.sort(); usernames.dedup();
    let mut ids = Vec::with_capacity(usernames.len()+1); ids.push(user_id);
    for username in usernames {
        let id = sqlx::query_scalar::<_,Uuid>("SELECT id FROM users WHERE username=$1 AND disabled_at IS NULL")
            .bind(username).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
            .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Un membre du groupe est introuvable."))?;
        if id != user_id { ids.push(id); }
    }
    if ids.len() < 2 { return Err(ApiError::new(StatusCode::BAD_REQUEST, "Ajoute au moins un autre membre.")); }
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_user_id=$1 AND blocked_user_id=ANY($2)) OR (blocked_user_id=$1 AND blocker_user_id=ANY($2)))")
        .bind(user_id).bind(&ids).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Un membre du groupe est bloqué.")); }
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO conversations(id,kind,created_by,metadata_envelope) VALUES($1,'group',$2,$3)")
        .bind(id).bind(user_id).bind(&name).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    // Invitees are deliberately not members yet. They gain access only after
    // accepting a private invitation; the owner remains the sole initial member.
    sqlx::query("INSERT INTO conversation_members(conversation_id,user_id,role) VALUES($1,$2,'owner')")
        .bind(id).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    publish_conversation_event(&state, id, "conversation").await;
    conversation_response(&state, id, StatusCode::CREATED).await
}

async fn create_group_invitation(
    State(state): State<MessagingState>,
    Path(conversation_id): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<GroupInvitationRequest>,
) -> Result<(StatusCode, Json<GroupInvitationResponse>), ApiError> {
    require_origin(&state, &headers)?;
    let inviter_id = current_user(&state, &headers).await?;
    let username = input.username.trim().to_ascii_lowercase();
    if !(3..=24).contains(&username.len()) || !username.is_ascii()
        || !username.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Pseudonyme invalide."));
    }
    let is_owner: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM conversations c JOIN conversation_members cm ON cm.conversation_id=c.id WHERE c.id=$1 AND c.kind='group' AND c.created_by=$2 AND cm.user_id=$2 AND cm.left_at IS NULL)"
    ).bind(conversation_id).bind(inviter_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if !is_owner {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Seul le créateur du groupe peut envoyer des invitations."));
    }
    let invitee = sqlx::query("SELECT id,username FROM users WHERE username=$1 AND disabled_at IS NULL")
        .bind(&username).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Utilisateur introuvable."))?;
    let invitee_id: Uuid = invitee.try_get("id").map_err(|_| ApiError::internal())?;
    let canonical_username: String = invitee.try_get("username").map_err(|_| ApiError::internal())?;
    if invitee_id == inviter_id {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Vous ne pouvez pas vous inviter vous-même."));
    }
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_user_id=$1 AND blocked_user_id=$2) OR (blocker_user_id=$2 AND blocked_user_id=$1))"
    ).bind(inviter_id).bind(invitee_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if blocked {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Invitation impossible en raison d'un blocage."));
    }
    let already_member: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM conversation_members WHERE conversation_id=$1 AND user_id=$2 AND left_at IS NULL)"
    ).bind(conversation_id).bind(invitee_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if already_member {
        return Err(ApiError::new(StatusCode::CONFLICT, "Cette personne est déjà membre du groupe."));
    }
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    sqlx::query("SELECT id FROM conversations WHERE id=$1 FOR UPDATE")
        .bind(conversation_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Groupe introuvable."))?;
    let already_pending: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM group_invitations WHERE conversation_id=$1 AND invitee_user_id=$2 AND status='pending' AND expires_at>NOW())"
    ).bind(conversation_id).bind(invitee_id).fetch_one(&mut *tx).await.map_err(|_| ApiError::internal())?;
    let occupied: i64 = sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) FROM conversation_members WHERE conversation_id=$1 AND left_at IS NULL) + (SELECT COUNT(*) FROM group_invitations WHERE conversation_id=$1 AND status='pending' AND expires_at>NOW())"
    ).bind(conversation_id).fetch_one(&mut *tx).await.map_err(|_| ApiError::internal())?;
    if !already_pending && occupied >= MAX_GROUP_MEMBERS as i64 {
        return Err(ApiError::new(StatusCode::CONFLICT, "Ce groupe a atteint sa limite de 100 membres et invitations."));
    }
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO group_invitations(id,conversation_id,inviter_user_id,invitee_user_id) VALUES($1,$2,$3,$4) ON CONFLICT(conversation_id,invitee_user_id) WHERE status='pending' DO UPDATE SET id=EXCLUDED.id,inviter_user_id=EXCLUDED.inviter_user_id,created_at=NOW(),expires_at=NOW()+INTERVAL '14 days',responded_at=NULL"
    ).bind(id).bind(conversation_id).bind(inviter_id).bind(invitee_id)
      .execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    Ok((StatusCode::CREATED, Json(GroupInvitationResponse { id, conversation_id, username: canonical_username })))
}

async fn accept_group_invitation(
    State(state): State<MessagingState>,
    Path(invitation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<GroupInvitationAccepted>, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let row = sqlx::query(
        "SELECT conversation_id,inviter_user_id FROM group_invitations WHERE id=$1 AND invitee_user_id=$2 AND status='pending' AND expires_at>NOW() FOR UPDATE"
    ).bind(invitation_id).bind(user_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
      .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Invitation introuvable, expirée ou déjà traitée."))?;
    let conversation_id: Uuid = row.try_get("conversation_id").map_err(|_| ApiError::internal())?;
    let inviter_id: Uuid = row.try_get("inviter_user_id").map_err(|_| ApiError::internal())?;
    let blocked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_user_id=$1 AND blocked_user_id=$2) OR (blocker_user_id=$2 AND blocked_user_id=$1))"
    ).bind(user_id).bind(inviter_id).fetch_one(&mut *tx).await.map_err(|_| ApiError::internal())?;
    if blocked {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Vous ne pouvez pas rejoindre ce groupe en raison d'un blocage."));
    }
    sqlx::query(
        "INSERT INTO conversation_members(conversation_id,user_id,role) VALUES($1,$2,'member') ON CONFLICT(conversation_id,user_id) DO UPDATE SET left_at=NULL,joined_at=NOW(),role='member'"
    ).bind(conversation_id).bind(user_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("UPDATE group_invitations SET status='accepted',responded_at=NOW() WHERE id=$1")
        .bind(invitation_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    publish_conversation_event(&state, conversation_id, "conversation").await;
    Ok(Json(GroupInvitationAccepted { conversation_id }))
}

async fn decline_group_invitation(
    State(state): State<MessagingState>,
    Path(invitation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    let result = sqlx::query(
        "UPDATE group_invitations SET status='declined',responded_at=NOW() WHERE id=$1 AND invitee_user_id=$2 AND status='pending'"
    ).bind(invitation_id).bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    if result.rows_affected() == 0 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Invitation introuvable ou déjà traitée."));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn conversation_response(state: &MessagingState, id: Uuid, status: StatusCode) -> Result<(StatusCode, Json<ConversationItem>), ApiError> {
    let row = sqlx::query("SELECT id,kind,metadata_envelope,created_at::text AS created_at,updated_at::text AS updated_at FROM conversations WHERE id=$1")
        .bind(id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    let rows = sqlx::query("SELECT u.id AS user_id,CASE WHEN u.disabled_at IS NOT NULL THEN 'Utilisateur inconnu' ELSE u.username END AS username,cm.role,(u.avatar_mime IS NOT NULL AND u.disabled_at IS NULL) AS has_avatar FROM conversation_members cm JOIN users u ON u.id=cm.user_id WHERE cm.conversation_id=$1 AND cm.left_at IS NULL ORDER BY cm.joined_at")
        .bind(id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let members = rows.into_iter().map(|m| Ok(MemberItem {
        user_id:m.try_get("user_id").map_err(|_|ApiError::internal())?,
        username:m.try_get("username").map_err(|_|ApiError::internal())?,
        role:m.try_get("role").map_err(|_|ApiError::internal())?,
        avatar_url: if m.try_get::<bool,_>("has_avatar").map_err(|_|ApiError::internal())? {
            Some(format!("/api/users/{}/avatar", m.try_get::<Uuid,_>("user_id").map_err(|_|ApiError::internal())?))
        } else { None },
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok((status,Json(ConversationItem {
        id:row.try_get("id").map_err(|_|ApiError::internal())?,
        kind:row.try_get("kind").map_err(|_|ApiError::internal())?,
        created_at:row.try_get("created_at").map_err(|_|ApiError::internal())?,
        updated_at:row.try_get("updated_at").map_err(|_|ApiError::internal())?,
        members,
        metadata_envelope:row.try_get::<Option<Vec<u8>>,_>("metadata_envelope").map_err(|_|ApiError::internal())?.map(|v|URL_SAFE_NO_PAD.encode(v)),
    })))
}

async fn mark_current_device_joined(
    State(state): State<MessagingState>,
    Path(conversation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Appareil non enregistré."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    require_member(&state, user_id, conversation_id).await?;
    sqlx::query("INSERT INTO conversation_devices(conversation_id,device_id,user_id,welcome_acked_at) VALUES($1,$2,$3,NOW()) ON CONFLICT(conversation_id,device_id) DO UPDATE SET welcome_acked_at=NOW(),invitation_sent_at=NULL")
        .bind(conversation_id).bind(device_id).bind(user_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn request_device_join_retry(
    State(state): State<MessagingState>,
    Path(conversation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Appareil non enregistré."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    require_member(&state, user_id, conversation_id).await?;
    sqlx::query(
        "UPDATE conversation_devices
         SET welcome_acked_at=NULL,invitation_sent_at=NULL
         WHERE conversation_id=$1 AND device_id=$2 AND user_id=$3
           AND (welcome_acked_at IS NOT NULL OR invitation_sent_at IS NULL
                OR invitation_sent_at<=NOW()-INTERVAL '2 minutes')"
    )
    .bind(conversation_id).bind(device_id).bind(user_id)
    .execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn claim_device_joins(
    State(state): State<MessagingState>,
    Path(conversation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Vec<PendingDeviceJoin>>, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Appareil non enregistré."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    require_member(&state, user_id, conversation_id).await?;
    let lock = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO conversation_device_join_locks(conversation_id,locked_by_device_id,expires_at) VALUES($1,$2,NOW()+INTERVAL '5 minutes') ON CONFLICT(conversation_id) DO UPDATE SET locked_by_device_id=EXCLUDED.locked_by_device_id,expires_at=EXCLUDED.expires_at WHERE conversation_device_join_locks.expires_at<=NOW() OR conversation_device_join_locks.locked_by_device_id=EXCLUDED.locked_by_device_id RETURNING conversation_id"
    ).bind(conversation_id).bind(device_id).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?;
    if lock.is_none() {
        return Err(ApiError::new(StatusCode::CONFLICT, "Un autre appareil prépare déjà les invitations de cette conversation."));
    }
    let rows = sqlx::query(
        "SELECT d.id AS device_id,d.user_id,u.username,d.label,b.bundle FROM conversation_members cm JOIN users u ON u.id=cm.user_id AND u.disabled_at IS NULL JOIN devices d ON d.user_id=cm.user_id AND d.revoked_at IS NULL JOIN device_key_bundles b ON b.device_id=d.id AND b.expires_at>NOW() LEFT JOIN conversation_devices cd ON cd.conversation_id=cm.conversation_id AND cd.device_id=d.id WHERE cm.conversation_id=$1 AND cm.left_at IS NULL AND d.id<>$2 AND (cd.device_id IS NULL OR (cd.welcome_acked_at IS NULL AND (cd.invitation_sent_at IS NULL OR cd.invitation_sent_at<=NOW()-INTERVAL '2 minutes'))) AND NOT EXISTS(SELECT 1 FROM user_blocks ub WHERE (ub.blocker_user_id=$3 AND ub.blocked_user_id=cm.user_id) OR (ub.blocked_user_id=$3 AND ub.blocker_user_id=cm.user_id)) ORDER BY cm.joined_at,d.created_at LIMIT 100"
    ).bind(conversation_id).bind(device_id).bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let devices = rows.into_iter().map(|row| Ok(PendingDeviceJoin {
        device_id: row.try_get("device_id").map_err(|_| ApiError::internal())?,
        user_id: row.try_get("user_id").map_err(|_| ApiError::internal())?,
        username: row.try_get("username").map_err(|_| ApiError::internal())?,
        label: row.try_get("label").map_err(|_| ApiError::internal())?,
        bundle: URL_SAFE_NO_PAD.encode(row.try_get::<Vec<u8>, _>("bundle").map_err(|_| ApiError::internal())?),
    })).collect::<Result<Vec<_>, ApiError>>()?;
    Ok(Json(devices))
}

async fn release_device_joins(
    State(state): State<MessagingState>,
    Path(conversation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Appareil non enregistré."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    sqlx::query("DELETE FROM conversation_device_join_locks WHERE conversation_id=$1 AND locked_by_device_id=$2")
        .bind(conversation_id).bind(device_id).execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_messages(State(state): State<MessagingState>, Path(conversation_id): Path<Uuid>, Query(query): Query<MessageQuery>, headers: HeaderMap) -> Result<Json<Vec<MessageItem>>, ApiError> {
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Appareil non enregistré."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    require_member(&state,user_id,conversation_id).await?;
    let sync_only = query.sync.unwrap_or(false);
    let rows = sqlx::query(
        "WITH page AS (
            SELECT pm.id
            FROM encrypted_messages pm
            WHERE pm.conversation_id=$1
              AND ($2::uuid IS NULL OR (pm.created_at,pm.id)<(
                    SELECT bm.created_at,bm.id FROM encrypted_messages bm
                    WHERE bm.id=$2 AND bm.conversation_id=$1
                  ))
              AND (
                    NOT $4::boolean
                    OR substring(pm.envelope from 1 for 5) IN (
                        decode('4c574b3102','hex'),
                        decode('4c574b3104','hex')
                    )
                    OR (
                        substring(pm.envelope from 1 for 5)=decode('4c574b3103','hex')
                        AND pm.recipient_device_id=$3
                    )
                  )
              AND (NOT $4::boolean OR pm.deleted_at IS NULL)
            ORDER BY pm.created_at DESC,pm.id DESC
            LIMIT $5
        ),
        targeted AS (
            SELECT tm.id FROM encrypted_messages tm
            WHERE tm.conversation_id=$1
              AND tm.recipient_device_id=$3
              AND NOT $4::boolean
        ),
        selected AS (SELECT id FROM page UNION SELECT id FROM targeted)
        SELECT m.id,m.sender_user_id,m.sender_device_id,m.protocol_version,m.envelope,
               m.reply_to_message_id,m.recipient_device_id,m.created_at::text AS created_at,
               m.edited_at::text AS edited_at,m.deleted_at IS NOT NULL AS deleted,
               COALESCE(array_agg(ma.attachment_id) FILTER (WHERE ma.attachment_id IS NOT NULL),ARRAY[]::uuid[]) AS attachment_ids
        FROM encrypted_messages m
        LEFT JOIN message_attachments ma ON ma.message_id=m.id
        WHERE m.id IN (SELECT id FROM selected)
        GROUP BY m.id
        ORDER BY m.created_at DESC,m.id DESC"
    ).bind(conversation_id).bind(query.before).bind(device_id).bind(sync_only).bind(MESSAGE_PAGE_SIZE)
     .fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    let mut messages=Vec::with_capacity(rows.len());
    for row in rows {
        let deleted:bool=row.try_get("deleted").map_err(|_|ApiError::internal())?;
        let envelope:Vec<u8>=row.try_get("envelope").map_err(|_|ApiError::internal())?;
        messages.push(MessageItem{
            id:row.try_get("id").map_err(|_|ApiError::internal())?,
            sender_user_id:row.try_get("sender_user_id").map_err(|_|ApiError::internal())?,
            sender_device_id:row.try_get("sender_device_id").map_err(|_|ApiError::internal())?,
            protocol_version:row.try_get("protocol_version").map_err(|_|ApiError::internal())?,
            envelope:if deleted { String::new() } else { URL_SAFE_NO_PAD.encode(envelope) },
            reply_to_message_id:row.try_get("reply_to_message_id").map_err(|_|ApiError::internal())?,
            recipient_device_id:row.try_get("recipient_device_id").map_err(|_|ApiError::internal())?,
            attachment_ids:row.try_get("attachment_ids").map_err(|_|ApiError::internal())?,
            created_at:row.try_get("created_at").map_err(|_|ApiError::internal())?,
            edited_at:row.try_get("edited_at").map_err(|_|ApiError::internal())?,
            deleted,
        });
    }
    messages.reverse();
    Ok(Json(messages))
}

async fn send_message(State(state):State<MessagingState>,Path(conversation_id):Path<Uuid>,headers:HeaderMap,Json(input):Json<NewMessageRequest>)->Result<(StatusCode,Json<MessageItem>),ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    require_member(&state,user_id,conversation_id).await?;
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM conversation_members cm JOIN user_blocks b ON (b.blocker_user_id=$1 AND b.blocked_user_id=cm.user_id) OR (b.blocker_user_id=cm.user_id AND b.blocked_user_id=$1) WHERE cm.conversation_id=$2 AND cm.user_id<>$1 AND cm.left_at IS NULL)")
        .bind(user_id).bind(conversation_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Envoi impossible dans cette conversation en raison d'un blocage.")); }
    require_device(&state,user_id,input.device_id,&headers).await?;
    if input.protocol_version != 1{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Version de protocole invalide."));}
    let envelope=decode_envelope(&input.envelope,MAX_ENVELOPE)?;
    let kind = envelope_kind(&envelope)
        .ok_or(ApiError::new(StatusCode::BAD_REQUEST, "Format d’enveloppe Lauwk inconnu."))?;
    if !matches!(kind, ENVELOPE_APPLICATION | ENVELOPE_COMMIT | ENVELOPE_WELCOME | ENVELOPE_METADATA) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Type d’enveloppe interdit pour un message."));
    }
    match (kind, input.recipient_device_id) {
        (ENVELOPE_WELCOME, None) => return Err(ApiError::new(StatusCode::BAD_REQUEST, "Un Welcome MLS doit viser un appareil précis.")),
        (kind, Some(_)) if kind != ENVELOPE_WELCOME => return Err(ApiError::new(StatusCode::BAD_REQUEST, "Seul un Welcome MLS peut viser un appareil précis.")),
        _ => {}
    }
    if kind == ENVELOPE_METADATA {
        let owner: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM conversations c JOIN conversation_members cm ON cm.conversation_id=c.id WHERE c.id=$1 AND c.kind='group' AND c.created_by=$2 AND cm.user_id=$2 AND cm.role='owner' AND cm.left_at IS NULL)"
        ).bind(conversation_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
        if !owner {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "Seul le propriétaire du groupe peut envoyer ses métadonnées chiffrées."));
        }
    }
    if let Some(target_device_id) = input.recipient_device_id {
        let target_valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM devices d JOIN device_key_bundles b ON b.device_id=d.id AND b.expires_at>NOW() JOIN conversation_members cm ON cm.user_id=d.user_id AND cm.conversation_id=$1 AND cm.left_at IS NULL WHERE d.id=$2 AND d.revoked_at IS NULL AND d.id<>$3)")
            .bind(conversation_id).bind(target_device_id).bind(input.device_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
        if !target_valid { return Err(ApiError::new(StatusCode::BAD_REQUEST, "Appareil destinataire invalide pour cette conversation.")); }
        let lock_valid: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM conversation_device_join_locks WHERE conversation_id=$1 AND locked_by_device_id=$2 AND expires_at>NOW())")
            .bind(conversation_id).bind(input.device_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
        if !lock_valid { return Err(ApiError::new(StatusCode::CONFLICT, "Verrou d’invitation d’appareil absent ou expiré.")); }
    }
    if let Some(reply)=input.reply_to_message_id{
        let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM encrypted_messages WHERE id=$1 AND conversation_id=$2 AND deleted_at IS NULL AND substring(envelope from 1 for 5)=decode('4c574b3101','hex'))")
            .bind(reply).bind(conversation_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
        if !valid{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Message de réponse introuvable."));}
    }
    if kind != ENVELOPE_APPLICATION && (input.reply_to_message_id.is_some() || !input.attachment_ids.is_empty()) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Les événements MLS ne peuvent pas contenir de réponse ni de pièce jointe."));
    }
    if input.attachment_ids.len()>32{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Trop de pièces jointes pour un message."));}
    let unique_attachments: HashSet<Uuid> = input.attachment_ids.iter().copied().collect();
    if unique_attachments.len() != input.attachment_ids.len() {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Une pièce jointe ne peut apparaître qu'une fois par message."));
    }
    let mut tx=state.pool.begin().await.map_err(|_|ApiError::internal())?;
    for attachment_id in &input.attachment_ids{
        let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attachments a WHERE a.id=$1 AND a.conversation_id=$2 AND a.sender_user_id=$3 AND a.state='ready' AND NOT EXISTS(SELECT 1 FROM message_attachments ma WHERE ma.attachment_id=a.id))")
            .bind(attachment_id).bind(conversation_id).bind(user_id).fetch_one(&mut *tx).await.map_err(|_|ApiError::internal())?;
        if !valid{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Pièce jointe invalide ou non finalisée."));}
    }
    let inserted=sqlx::query("INSERT INTO encrypted_messages(id,conversation_id,sender_user_id,sender_device_id,client_message_id,protocol_version,envelope,reply_to_message_id,recipient_device_id) VALUES($1,$2,$3,$4,$1,$5,$6,$7,$8) ON CONFLICT(sender_device_id,client_message_id) DO NOTHING")
        .bind(input.id).bind(conversation_id).bind(user_id).bind(input.device_id).bind(input.protocol_version).bind(envelope.clone()).bind(input.reply_to_message_id).bind(input.recipient_device_id)
        .execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    if inserted.rows_affected()==0{return Err(ApiError::new(StatusCode::CONFLICT,"Ce message a déjà été envoyé."));}
    for attachment_id in &input.attachment_ids{
        sqlx::query("INSERT INTO message_attachments(message_id,attachment_id) VALUES($1,$2)")
            .bind(input.id).bind(attachment_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    }
    sqlx::query("INSERT INTO conversation_devices(conversation_id,device_id,user_id,welcome_acked_at) VALUES($1,$2,$3,NOW()) ON CONFLICT(conversation_id,device_id) DO UPDATE SET welcome_acked_at=COALESCE(conversation_devices.welcome_acked_at,NOW())")
        .bind(conversation_id).bind(input.device_id).bind(user_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    if let Some(target_device_id) = input.recipient_device_id {
        let target_user_id: Uuid = sqlx::query_scalar("SELECT user_id FROM devices WHERE id=$1")
            .bind(target_device_id).fetch_one(&mut *tx).await.map_err(|_|ApiError::internal())?;
        sqlx::query("INSERT INTO conversation_devices(conversation_id,device_id,user_id,welcome_acked_at,invitation_sent_at) VALUES($1,$2,$3,NULL,NOW()) ON CONFLICT(conversation_id,device_id) DO UPDATE SET welcome_acked_at=NULL,invitation_sent_at=NOW()")
            .bind(conversation_id).bind(target_device_id).bind(target_user_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    }
    sqlx::query("UPDATE conversations SET updated_at=NOW() WHERE id=$1").bind(conversation_id).execute(&mut *tx).await.map_err(|_|ApiError::internal())?;
    tx.commit().await.map_err(|_|ApiError::internal())?;
    publish_conversation_event(&state, conversation_id, "message").await;
    let created_at:String=sqlx::query_scalar("SELECT created_at::text FROM encrypted_messages WHERE id=$1").bind(input.id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok((StatusCode::CREATED,Json(MessageItem{id:input.id,sender_user_id:user_id,sender_device_id:input.device_id,protocol_version:input.protocol_version,envelope:URL_SAFE_NO_PAD.encode(envelope),reply_to_message_id:input.reply_to_message_id,attachment_ids:input.attachment_ids,recipient_device_id:input.recipient_device_id,created_at,edited_at:None,deleted:false})))
}

async fn edit_message(State(state):State<MessagingState>,Path(message_id):Path<Uuid>,headers:HeaderMap,Json(input):Json<EditMessageRequest>)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let (user_id, _, device_id) = current_account(&state, &headers).await?;
    let device_id = device_id.ok_or(ApiError::new(StatusCode::FORBIDDEN, "Enregistre cet appareil avant de modifier un message."))?;
    require_device(&state, user_id, device_id, &headers).await?;
    let envelope=decode_envelope(&input.envelope,MAX_ENVELOPE)?;
    if envelope_kind(&envelope) != Some(ENVELOPE_APPLICATION) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Seuls les messages applicatifs peuvent être modifiés."));
    }
    if input.protocol_version != 1{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Version de protocole invalide."));}
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM encrypted_messages m JOIN conversation_members cm ON cm.conversation_id=m.conversation_id AND cm.user_id<>$2 AND cm.left_at IS NULL JOIN user_blocks b ON (b.blocker_user_id=$2 AND b.blocked_user_id=cm.user_id) OR (b.blocked_user_id=$2 AND b.blocker_user_id=cm.user_id) WHERE m.id=$1)")
        .bind(message_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Une relation de blocage empêche cette modification.")); }
    let result=sqlx::query("UPDATE encrypted_messages m SET envelope=$1,protocol_version=$2,sender_device_id=$5,edited_at=NOW() WHERE m.id=$3 AND m.sender_user_id=$4 AND m.deleted_at IS NULL AND substring(m.envelope from 1 for 5)=decode('4c574b3101','hex') AND EXISTS(SELECT 1 FROM conversation_members cm WHERE cm.conversation_id=m.conversation_id AND cm.user_id=$4 AND cm.left_at IS NULL)")
        .bind(envelope).bind(input.protocol_version).bind(message_id).bind(user_id).bind(device_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0{return Err(ApiError::new(StatusCode::NOT_FOUND,"Message introuvable ou modification non autorisée."));}
    let conversation_id: Uuid = sqlx::query_scalar("SELECT conversation_id FROM encrypted_messages WHERE id=$1").bind(message_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    publish_conversation_event(&state, conversation_id, "message").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_message(State(state):State<MessagingState>,Path(message_id):Path<Uuid>,headers:HeaderMap)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    let mut tx = state.pool.begin().await.map_err(|_| ApiError::internal())?;
    let conversation_id: Uuid = sqlx::query_scalar(
        "UPDATE encrypted_messages m SET envelope=decode('00','hex'),deleted_at=NOW(),edited_at=NULL \
         WHERE m.id=$1 AND m.sender_user_id=$2 AND m.deleted_at IS NULL AND substring(m.envelope from 1 for 5)=decode('4c574b3101','hex') \
         AND EXISTS(SELECT 1 FROM conversation_members cm WHERE cm.conversation_id=m.conversation_id AND cm.user_id=$2 AND cm.left_at IS NULL) \
         RETURNING m.conversation_id"
    )
    .bind(message_id).bind(user_id).fetch_optional(&mut *tx).await.map_err(|_| ApiError::internal())?
    .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Message introuvable ou suppression non autorisée."))?;
    let attachment_ids: Vec<Uuid> = sqlx::query_scalar("SELECT attachment_id FROM message_attachments WHERE message_id=$1")
        .bind(message_id).fetch_all(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM message_reactions WHERE message_id=$1")
        .bind(message_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    sqlx::query("DELETE FROM message_attachments WHERE message_id=$1")
        .bind(message_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    for attachment_id in &attachment_ids {
        sqlx::query("UPDATE attachments SET state='deleted' WHERE id=$1")
            .bind(attachment_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    }
    sqlx::query("UPDATE conversations SET updated_at=NOW() WHERE id=$1")
        .bind(conversation_id).execute(&mut *tx).await.map_err(|_| ApiError::internal())?;
    tx.commit().await.map_err(|_| ApiError::internal())?;
    for attachment_id in attachment_ids {
        let _ = fs::remove_dir_all(state.attachment_dir(attachment_id)).await;
    }
    publish_conversation_event(&state, conversation_id, "message").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_reactions(State(state):State<MessagingState>,Path(message_id):Path<Uuid>,headers:HeaderMap)->Result<Json<Vec<ReactionItem>>,ApiError>{
    let user_id=current_user(&state,&headers).await?;
    let rows=sqlx::query("SELECT r.id,r.message_id,r.actor_user_id,r.actor_device_id,r.envelope,r.created_at::text AS created_at FROM message_reactions r JOIN encrypted_messages m ON m.id=r.message_id JOIN conversation_members cm ON cm.conversation_id=m.conversation_id AND cm.user_id=$2 AND cm.left_at IS NULL WHERE r.message_id=$1 AND m.deleted_at IS NULL ORDER BY r.created_at")
        .bind(message_id).bind(user_id).fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    let items=rows.into_iter().map(|r|Ok(ReactionItem{
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        message_id:r.try_get("message_id").map_err(|_|ApiError::internal())?,
        actor_user_id:r.try_get("actor_user_id").map_err(|_|ApiError::internal())?,
        actor_device_id:r.try_get("actor_device_id").map_err(|_|ApiError::internal())?,
        envelope:URL_SAFE_NO_PAD.encode(r.try_get::<Vec<u8>,_>("envelope").map_err(|_|ApiError::internal())?),
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(items))
}

async fn list_conversation_reactions(State(state):State<MessagingState>,Path(conversation_id):Path<Uuid>,headers:HeaderMap)->Result<Json<Vec<ReactionItem>>,ApiError>{
    let user_id=current_user(&state,&headers).await?;
    require_member(&state,user_id,conversation_id).await?;
    let rows=sqlx::query("SELECT r.id,r.message_id,r.actor_user_id,r.actor_device_id,r.envelope,r.created_at::text AS created_at FROM message_reactions r JOIN encrypted_messages m ON m.id=r.message_id WHERE m.conversation_id=$1 AND m.deleted_at IS NULL ORDER BY r.created_at ASC LIMIT 1000")
        .bind(conversation_id).fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    let items=rows.into_iter().map(|r|Ok(ReactionItem{
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        message_id:r.try_get("message_id").map_err(|_|ApiError::internal())?,
        actor_user_id:r.try_get("actor_user_id").map_err(|_|ApiError::internal())?,
        actor_device_id:r.try_get("actor_device_id").map_err(|_|ApiError::internal())?,
        envelope:URL_SAFE_NO_PAD.encode(r.try_get::<Vec<u8>,_>("envelope").map_err(|_|ApiError::internal())?),
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(items))
}

async fn add_reaction(State(state):State<MessagingState>,Path(message_id):Path<Uuid>,headers:HeaderMap,Json(input):Json<NewReactionRequest>)->Result<(StatusCode,Json<ReactionItem>),ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    require_device(&state,user_id,input.device_id,&headers).await?;
    let envelope=decode_envelope(&input.envelope,MAX_REACTION_ENVELOPE)?;
    if envelope_kind(&envelope) != Some(ENVELOPE_REACTION) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Enveloppe de réaction invalide."));
    }
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM encrypted_messages m JOIN conversation_members cm ON cm.conversation_id=m.conversation_id WHERE m.id=$1 AND m.deleted_at IS NULL AND substring(m.envelope from 1 for 5)=decode('4c574b3101','hex') AND cm.user_id=$2 AND cm.left_at IS NULL)")
        .bind(message_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if !valid{return Err(ApiError::new(StatusCode::NOT_FOUND,"Message introuvable."));}
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM encrypted_messages m JOIN conversation_members cm ON cm.conversation_id=m.conversation_id AND cm.user_id<>$2 AND cm.left_at IS NULL JOIN user_blocks b ON (b.blocker_user_id=$2 AND b.blocked_user_id=cm.user_id) OR (b.blocked_user_id=$2 AND b.blocker_user_id=cm.user_id) WHERE m.id=$1)")
        .bind(message_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Une relation de blocage empêche cette réaction.")); }
    sqlx::query("INSERT INTO message_reactions(id,message_id,actor_user_id,actor_device_id,client_reaction_id,envelope) VALUES($1,$2,$3,$4,$1,$5)")
        .bind(input.id).bind(message_id).bind(user_id).bind(input.device_id).bind(envelope.clone()).execute(&state.pool).await.map_err(|e|if matches!(e,sqlx::Error::Database(ref d) if d.code().as_deref()==Some("23505")){ApiError::new(StatusCode::CONFLICT,"Réaction déjà envoyée.")}else{ApiError::internal()})?;
    let conversation_id: Uuid = sqlx::query_scalar("SELECT conversation_id FROM encrypted_messages WHERE id=$1").bind(message_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    publish_conversation_event(&state, conversation_id, "reaction").await;
    let created_at:String=sqlx::query_scalar("SELECT created_at::text FROM message_reactions WHERE id=$1")
        .bind(input.id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok((StatusCode::CREATED,Json(ReactionItem{id:input.id,message_id,actor_user_id:user_id,actor_device_id:input.device_id,envelope:URL_SAFE_NO_PAD.encode(envelope),created_at})))
}

async fn remove_reaction(State(state):State<MessagingState>,Path(reaction_id):Path<Uuid>,headers:HeaderMap)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    let conversation_id: Uuid = sqlx::query_scalar("SELECT m.conversation_id FROM message_reactions r JOIN encrypted_messages m ON m.id=r.message_id WHERE r.id=$1 AND r.actor_user_id=$2")
        .bind(reaction_id).bind(user_id).fetch_optional(&state.pool).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Réaction introuvable."))?;
    let result=sqlx::query("DELETE FROM message_reactions WHERE id=$1 AND actor_user_id=$2")
        .bind(reaction_id).bind(user_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0{return Err(ApiError::new(StatusCode::NOT_FOUND,"Réaction introuvable."));}
    publish_conversation_event(&state, conversation_id, "reaction").await;
    Ok(StatusCode::NO_CONTENT)
}


async fn get_ice_servers(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Json<IceServersResponse>, ApiError> {
    let user_id = current_user(&state, &headers).await?;
    let mut ice_servers = vec![serde_json::json!({ "urls": "stun:stun.l.google.com:19302" })];
    if std::env::var("TURN_ENABLED").is_ok_and(|value| value.eq_ignore_ascii_case("true")) {
        let urls = std::env::var("TURN_URLS").map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Les adresses TURN ne sont pas configurées."))?
            .split(',')
            .map(str::trim)
            .filter(|value| value.starts_with("turn:"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let secret = std::env::var("TURN_SHARED_SECRET").map_err(|_| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "Le secret TURN n’est pas configuré."))?;
        if urls.is_empty() || secret.len() < 32 {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "La configuration TURN est invalide."));
        }
        let expiry = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() + 3600;
        let username = format!("{expiry}:{}", user_id.simple());
        let mut mac = Hmac::<Sha1>::new_from_slice(secret.as_bytes()).map_err(|_| ApiError::internal())?;
        mac.update(username.as_bytes());
        let credential = STANDARD.encode(mac.finalize().into_bytes());
        ice_servers.push(serde_json::json!({
            "urls": urls,
            "username": username,
            "credential": credential,
        }));
        Ok(Json(IceServersResponse { ice_servers, turn_configured: true }))
    } else {
        Ok(Json(IceServersResponse { ice_servers, turn_configured: false }))
    }
}

async fn create_call(State(state): State<MessagingState>, headers: HeaderMap, Json(input): Json<CallRequest>) -> Result<(StatusCode, Json<CallCreated>), ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    if input.call_type != "audio" && input.call_type != "video" {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Type d’appel invalide."));
    }
    let peer_id: Uuid = sqlx::query_scalar(
        "SELECT cm.user_id FROM conversations c JOIN conversation_members mine ON mine.conversation_id=c.id AND mine.user_id=$1 AND mine.left_at IS NULL JOIN conversation_members cm ON cm.conversation_id=c.id AND cm.user_id<>$1 AND cm.left_at IS NULL WHERE c.id=$2 AND c.kind='direct' LIMIT 1"
    ).bind(user_id).bind(input.conversation_id).fetch_optional(&state.pool).await.map_err(|_| ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Conversation directe introuvable."))?;
    let blocked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM user_blocks WHERE (blocker_user_id=$1 AND blocked_user_id=$2) OR (blocker_user_id=$2 AND blocked_user_id=$1))")
        .bind(user_id).bind(peer_id).fetch_one(&state.pool).await.map_err(|_| ApiError::internal())?;
    if blocked { return Err(ApiError::new(StatusCode::FORBIDDEN, "Cet appel n’est pas disponible.")); }
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO calls(id,conversation_id,caller_user_id,callee_user_id,call_type,status) VALUES($1,$2,$3,$4,$5,'ringing')")
        .bind(id).bind(input.conversation_id).bind(user_id).bind(peer_id).bind(&input.call_type)
        .execute(&state.pool).await.map_err(|_| ApiError::internal())?;
    Ok((StatusCode::CREATED, Json(CallCreated { id, conversation_id: input.conversation_id, peer_user_id: peer_id, call_type: input.call_type })))
}

async fn list_incoming_calls(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Json<Vec<IncomingCallItem>>, ApiError> {
    let _ = sqlx::query("UPDATE calls SET status='missed',ended_at=NOW() WHERE status='ringing' AND created_at<NOW()-INTERVAL '90 seconds'").execute(&state.pool).await;
    let user_id = current_user(&state, &headers).await?;
    let rows = sqlx::query("SELECT c.id,c.conversation_id,c.caller_user_id,u.username AS caller_username,c.call_type,c.created_at::text AS created_at FROM calls c JOIN users u ON u.id=c.caller_user_id WHERE c.callee_user_id=$1 AND c.status='ringing' AND c.created_at>NOW()-INTERVAL '90 seconds' ORDER BY c.created_at DESC LIMIT 5")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let items = rows.into_iter().map(|r| Ok(IncomingCallItem {
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        conversation_id:r.try_get("conversation_id").map_err(|_|ApiError::internal())?,
        caller_user_id:r.try_get("caller_user_id").map_err(|_|ApiError::internal())?,
        caller_username:r.try_get("caller_username").map_err(|_|ApiError::internal())?,
        call_type:r.try_get("call_type").map_err(|_|ApiError::internal())?,
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(items))
}

async fn list_recent_calls(State(state): State<MessagingState>, headers: HeaderMap) -> Result<Json<Vec<CallHistoryItem>>, ApiError> {
    let _ = sqlx::query("UPDATE calls SET status='missed',ended_at=NOW() WHERE status='ringing' AND created_at<NOW()-INTERVAL '90 seconds'").execute(&state.pool).await;
    let _ = sqlx::query("DELETE FROM call_signals WHERE call_id IN (SELECT id FROM calls WHERE status IN ('missed','ended','declined') AND ended_at<NOW()-INTERVAL '1 minute')").execute(&state.pool).await;
    let user_id = current_user(&state, &headers).await?;
    let rows = sqlx::query("SELECT c.id,c.conversation_id,CASE WHEN u.disabled_at IS NOT NULL THEN 'Utilisateur inconnu' ELSE u.username END AS peer_username,CASE WHEN c.caller_user_id=$1 THEN 'outgoing' ELSE 'incoming' END AS direction,c.call_type,c.status,c.created_at::text AS created_at,c.answered_at::text AS answered_at,c.ended_at::text AS ended_at FROM calls c JOIN users u ON u.id=CASE WHEN c.caller_user_id=$1 THEN c.callee_user_id ELSE c.caller_user_id END WHERE c.caller_user_id=$1 OR c.callee_user_id=$1 ORDER BY c.created_at DESC LIMIT 100")
        .bind(user_id).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    let items = rows.into_iter().map(|r| Ok(CallHistoryItem {
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        conversation_id:r.try_get("conversation_id").map_err(|_|ApiError::internal())?,
        peer_username:r.try_get("peer_username").map_err(|_|ApiError::internal())?,
        direction:r.try_get("direction").map_err(|_|ApiError::internal())?,
        call_type:r.try_get("call_type").map_err(|_|ApiError::internal())?,
        status:r.try_get("status").map_err(|_|ApiError::internal())?,
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
        answered_at:r.try_get("answered_at").map_err(|_|ApiError::internal())?,
        ended_at:r.try_get("ended_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(items))
}

async fn send_call_signal(State(state): State<MessagingState>, Path(call_id): Path<Uuid>, headers: HeaderMap, Json(input): Json<CallSignalRequest>) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    if !matches!(input.kind.as_str(), "offer" | "answer" | "ice") {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Signal d’appel invalide."));
    }
    let payload = serde_json::to_vec(&input.payload).map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Signal invalide."))?;
    if payload.is_empty() || payload.len() > 65_536 {
        return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, "Signal trop volumineux."));
    }
    let row = sqlx::query("SELECT caller_user_id,callee_user_id,status FROM calls WHERE id=$1 AND (caller_user_id=$2 OR callee_user_id=$2)")
        .bind(call_id).bind(user_id).fetch_optional(&state.pool).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Appel introuvable."))?;
    let caller: Uuid = row.try_get("caller_user_id").map_err(|_|ApiError::internal())?;
    let callee: Uuid = row.try_get("callee_user_id").map_err(|_|ApiError::internal())?;
    let status: String = row.try_get("status").map_err(|_|ApiError::internal())?;
    if status == "ended" || status == "missed" || status == "declined" {
        return Err(ApiError::new(StatusCode::CONFLICT, "Cet appel est terminé."));
    }
    let target = if user_id == caller { callee } else { caller };
    sqlx::query("INSERT INTO call_signals(call_id,sender_user_id,target_user_id,kind,payload) VALUES($1,$2,$3,$4,$5)")
        .bind(call_id).bind(user_id).bind(target).bind(input.kind).bind(input.payload)
        .execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_call_signals(State(state): State<MessagingState>, Path(call_id): Path<Uuid>, Query(query): Query<CallSignalQuery>, headers: HeaderMap) -> Result<Json<CallSignalBatch>, ApiError> {
    let user_id = current_user(&state, &headers).await?;
    let participant: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM calls WHERE id=$1 AND (caller_user_id=$2 OR callee_user_id=$2))")
        .bind(call_id).bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if !participant { return Err(ApiError::new(StatusCode::NOT_FOUND, "Appel introuvable.")); }
    let status: String = sqlx::query_scalar("SELECT status FROM calls WHERE id=$1").bind(call_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    let after = query.after.unwrap_or(0);
    let rows = sqlx::query("SELECT id,sender_user_id,kind,payload,created_at::text AS created_at FROM call_signals WHERE call_id=$1 AND target_user_id=$2 AND id>$3 ORDER BY id ASC LIMIT 100")
        .bind(call_id).bind(user_id).bind(after).fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    let items = rows.into_iter().map(|r| Ok(CallSignalItem {
        id:r.try_get("id").map_err(|_|ApiError::internal())?,
        sender_user_id:r.try_get("sender_user_id").map_err(|_|ApiError::internal())?,
        kind:r.try_get("kind").map_err(|_|ApiError::internal())?,
        payload:r.try_get("payload").map_err(|_|ApiError::internal())?,
        created_at:r.try_get("created_at").map_err(|_|ApiError::internal())?,
    })).collect::<Result<Vec<_>,ApiError>>()?;
    Ok(Json(CallSignalBatch { status, signals: items }))
}

async fn answer_call(State(state): State<MessagingState>, Path(call_id): Path<Uuid>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    let result = sqlx::query("UPDATE calls SET status='active',answered_at=NOW() WHERE id=$1 AND callee_user_id=$2 AND status='ringing' AND created_at>NOW()-INTERVAL '90 seconds'")
        .bind(call_id).bind(user_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0 { return Err(ApiError::new(StatusCode::CONFLICT, "Cet appel n’est plus disponible.")); }
    Ok(StatusCode::NO_CONTENT)
}

async fn end_call(State(state): State<MessagingState>, Path(call_id): Path<Uuid>, headers: HeaderMap) -> Result<StatusCode, ApiError> {
    require_origin(&state, &headers)?;
    let user_id = current_user(&state, &headers).await?;
    let result = sqlx::query("UPDATE calls SET status=CASE WHEN status='ringing' AND callee_user_id=$2 THEN 'missed' ELSE 'ended' END,ended_at=NOW() WHERE id=$1 AND (caller_user_id=$2 OR callee_user_id=$2) AND status IN ('ringing','active')")
        .bind(call_id).bind(user_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0 { return Err(ApiError::new(StatusCode::NOT_FOUND, "Appel introuvable ou déjà terminé.")); }
    sqlx::query("DELETE FROM call_signals WHERE call_id=$1").bind(call_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn attachment_config(State(state):State<MessagingState>,headers:HeaderMap)->Result<Json<AttachmentConfig>,ApiError>{
    let _ = current_account(&state,&headers).await?;
    Ok(Json(AttachmentConfig { max_file_bytes: MAX_FILE_BYTES, chunk_size: CHUNK_SIZE, gcm_tag_bytes: 16 }))
}

async fn create_upload(State(state):State<MessagingState>,headers:HeaderMap,Json(input):Json<NewUploadRequest>)->Result<(StatusCode,Json<UploadCreated>),ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    require_member(&state,user_id,input.conversation_id).await?;
    require_device(&state,user_id,input.device_id,&headers).await?;
    if !(1..=MAX_ATTACHMENT_CIPHERTEXT).contains(&input.size_bytes){return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE,"Transfert chiffré trop volumineux."));}
    let digest=input.sha256.as_deref().map(decode_sha256).transpose()?;
    let expired: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM attachments WHERE state='uploading' AND expires_at<=NOW() RETURNING id"
    ).fetch_all(&state.pool).await.map_err(|_| ApiError::internal())?;
    for expired_id in expired {
        let _ = fs::remove_dir_all(state.attachment_dir(expired_id)).await;
    }
    let active:i64=sqlx::query_scalar("SELECT COUNT(*) FROM attachments WHERE sender_user_id=$1 AND state='uploading' AND expires_at>NOW()")
        .bind(user_id).fetch_one(&state.pool).await.map_err(|_|ApiError::internal())?;
    if active>=5{return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS,"Cinq transferts simultanés maximum."));}
    let count = (input.size_bytes as usize).div_ceil(CHUNK_SIZE) as i32;
    let id=Uuid::new_v4();
    sqlx::query("INSERT INTO attachments(id,conversation_id,sender_user_id,sender_device_id,size_bytes,chunk_size,chunk_count,expected_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8)")
        .bind(id).bind(input.conversation_id).bind(user_id).bind(input.device_id).bind(input.size_bytes).bind(CHUNK_SIZE as i32).bind(count).bind(digest)
        .execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if fs::create_dir_all(state.attachment_dir(id)).await.is_err() {
        let _ = sqlx::query("DELETE FROM attachments WHERE id=$1").bind(id).execute(&state.pool).await;
        return Err(ApiError::internal());
    }
    Ok((StatusCode::CREATED,Json(UploadCreated{id,chunk_size:CHUNK_SIZE,chunk_count:count as usize,expires_in_seconds:86400})))
}

async fn upload_status(State(state):State<MessagingState>,Path(id):Path<Uuid>,headers:HeaderMap)->Result<Json<UploadStatus>,ApiError>{
    let user_id=current_user(&state,&headers).await?;
    let row=sqlx::query("SELECT state,chunk_count FROM attachments WHERE id=$1 AND sender_user_id=$2")
        .bind(id).bind(user_id).fetch_optional(&state.pool).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Transfert introuvable."))?;
    let uploaded:Vec<i32>=sqlx::query_scalar("SELECT chunk_index FROM attachment_chunks WHERE attachment_id=$1 ORDER BY chunk_index")
        .bind(id).fetch_all(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok(Json(UploadStatus{id,state:row.try_get("state").map_err(|_|ApiError::internal())?,uploaded_chunks:uploaded,chunk_count:row.try_get("chunk_count").map_err(|_|ApiError::internal())?}))
}

async fn upload_chunk(State(state):State<MessagingState>,Path((id,index)):Path<(Uuid,i32)>,headers:HeaderMap,body:Bytes)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    if body.is_empty()||body.len()>CHUNK_SIZE{return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE,"Bloc de transfert invalide."));}
    let mut tx=state.pool.begin().await.map_err(|_|ApiError::internal())?;
    let row=sqlx::query("SELECT size_bytes,chunk_count,state,expires_at>NOW() AS alive FROM attachments WHERE id=$1 AND sender_user_id=$2 FOR UPDATE")
        .bind(id).bind(user_id).fetch_optional(&mut *tx).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Transfert introuvable."))?;
    let size:i64=row.try_get("size_bytes").map_err(|_|ApiError::internal())?;
    let count:i32=row.try_get("chunk_count").map_err(|_|ApiError::internal())?;
    let state_value:String=row.try_get("state").map_err(|_|ApiError::internal())?;
    let alive:bool=row.try_get("alive").map_err(|_|ApiError::internal())?;
    if state_value!="uploading"||!alive{return Err(ApiError::new(StatusCode::CONFLICT,"Transfert expiré ou déjà finalisé."));}
    if index<0||index>=count{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Index de bloc invalide."));}
    let expected=if index==count-1{(size-(index as i64*CHUNK_SIZE as i64)) as usize}else{CHUNK_SIZE};
    if body.len()!=expected{return Err(ApiError::new(StatusCode::BAD_REQUEST,"Taille de bloc incorrecte."));}
    let digest=Sha256::digest(&body).to_vec();
    if let Some(existing)=sqlx::query("SELECT sha256 FROM attachment_chunks WHERE attachment_id=$1 AND chunk_index=$2")
        .bind(id).bind(index).fetch_optional(&mut *tx).await.map_err(|_|ApiError::internal())?{
        let old:Vec<u8>=existing.try_get("sha256").map_err(|_|ApiError::internal())?;
        if old==digest{tx.commit().await.map_err(|_|ApiError::internal())?;return Ok(StatusCode::NO_CONTENT);}
        return Err(ApiError::new(StatusCode::CONFLICT,"Ce bloc existe déjà avec un contenu différent."));
    }
    let dir=state.attachment_dir(id);
    fs::create_dir_all(&dir).await.map_err(|_|ApiError::internal())?;
    let final_path=state.chunk_path(id,index);
    let temp_path=dir.join(format!(".chunk-{index}-{}.tmp",Uuid::new_v4()));
    let mut temp_file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .await
        .map_err(|_| ApiError::internal())?;
    if temp_file.write_all(&body).await.is_err() || temp_file.sync_all().await.is_err() {
        drop(temp_file);
        let _ = fs::remove_file(&temp_path).await;
        return Err(ApiError::internal());
    }
    drop(temp_file);
    if fs::rename(&temp_path,&final_path).await.is_err(){let _=fs::remove_file(&temp_path).await;return Err(ApiError::internal());}
    if let Ok(directory) = fs::File::open(&dir).await {
        directory.sync_all().await.map_err(|_| ApiError::internal())?;
    }
    let inserted=sqlx::query("INSERT INTO attachment_chunks(attachment_id,chunk_index,byte_length,sha256) VALUES($1,$2,$3,$4)")
        .bind(id).bind(index).bind(body.len() as i32).bind(digest).execute(&mut *tx).await;
    if inserted.is_err(){let _=fs::remove_file(&final_path).await;return Err(ApiError::internal());}
    tx.commit().await.map_err(|_|ApiError::internal())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn finish_upload(State(state):State<MessagingState>,Path(id):Path<Uuid>,headers:HeaderMap)->Result<Json<UploadCompleted>,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    let mut tx=state.pool.begin().await.map_err(|_|ApiError::internal())?;
    let row=sqlx::query("SELECT size_bytes,chunk_count,expected_sha256,state,COALESCE(expires_at>NOW(),TRUE) AS alive FROM attachments WHERE id=$1 AND sender_user_id=$2 FOR UPDATE")
        .bind(id).bind(user_id).fetch_optional(&mut *tx).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Transfert introuvable."))?;
    let size:i64=row.try_get("size_bytes").map_err(|_|ApiError::internal())?;
    let count:i32=row.try_get("chunk_count").map_err(|_|ApiError::internal())?;
    let expected:Option<Vec<u8>>=row.try_get("expected_sha256").map_err(|_|ApiError::internal())?;
    let state_value:String=row.try_get("state").map_err(|_|ApiError::internal())?;
    let alive:bool=row.try_get("alive").map_err(|_|ApiError::internal())?;
    if state_value=="ready" {
        tx.commit().await.map_err(|_| ApiError::internal())?;
        return Ok(Json(UploadCompleted {
            attachment_id: id,
            size_bytes: size,
            sha256: hex(&expected.ok_or(ApiError::internal())?),
        }));
    }
    if state_value!="uploading"||!alive{return Err(ApiError::new(StatusCode::CONFLICT,"Transfert expiré."));}
    let chunks=sqlx::query("SELECT chunk_index,byte_length,sha256 FROM attachment_chunks WHERE attachment_id=$1 ORDER BY chunk_index")
        .bind(id).fetch_all(&mut *tx).await.map_err(|_|ApiError::internal())?;
    if chunks.len()!=count as usize{return Err(ApiError::new(StatusCode::CONFLICT,"Certains blocs sont manquants."));}
    let mut total=0_i64;
    for (expected_index,row) in chunks.iter().enumerate(){
        let index:i32=row.try_get("chunk_index").map_err(|_|ApiError::internal())?;
        if index!=expected_index as i32{return Err(ApiError::new(StatusCode::CONFLICT,"Certains blocs sont manquants."));}
        total+=row.try_get::<i32,_>("byte_length").map_err(|_|ApiError::internal())? as i64;
    }
    if total!=size{return Err(ApiError::new(StatusCode::CONFLICT,"La taille du transfert ne correspond pas."));}
    tx.commit().await.map_err(|_|ApiError::internal())?;
    let mut hasher=Sha256::new();
    for (index,row) in chunks.iter().enumerate(){
        let expected_chunk:Vec<u8>=row.try_get("sha256").map_err(|_|ApiError::internal())?;
        let mut chunk_hasher=Sha256::new();
        let mut file=fs::File::open(state.chunk_path(id,index as i32)).await.map_err(|_|ApiError::internal())?;
        let mut buffer=vec![0_u8;256*1024];
        loop {
            let read=file.read(&mut buffer).await.map_err(|_|ApiError::internal())?;
            if read==0 { break; }
            hasher.update(&buffer[..read]);
            chunk_hasher.update(&buffer[..read]);
        }
        if chunk_hasher.finalize().to_vec()!=expected_chunk {
            return Err(ApiError::new(StatusCode::BAD_REQUEST,"Un bloc chiffré a échoué à la vérification d’intégrité."));
        }
    }
    let actual=hasher.finalize().to_vec();
    if expected.as_ref().is_some_and(|digest| digest != &actual) {
        sqlx::query("UPDATE attachments SET state='deleted' WHERE id=$1").bind(id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
        let _=fs::remove_dir_all(state.attachment_dir(id)).await;
        return Err(ApiError::new(StatusCode::BAD_REQUEST,"La vérification d'intégrité du fichier a échoué."));
    }
    sqlx::query("UPDATE attachments SET expected_sha256=$1,state='ready',completed_at=NOW(),expires_at=NULL WHERE id=$2 AND sender_user_id=$3")
        .bind(&actual).bind(id).bind(user_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    Ok(Json(UploadCompleted{attachment_id:id,size_bytes:size,sha256:hex(&actual)}))
}

async fn delete_attachment(State(state):State<MessagingState>,Path(id):Path<Uuid>,headers:HeaderMap)->Result<StatusCode,ApiError>{
    require_origin(&state,&headers)?;
    let user_id=current_user(&state,&headers).await?;
    let result=sqlx::query("DELETE FROM attachments a WHERE a.id=$1 AND a.sender_user_id=$2 AND NOT EXISTS(SELECT 1 FROM message_attachments ma WHERE ma.attachment_id=a.id)")
        .bind(id).bind(user_id).execute(&state.pool).await.map_err(|_|ApiError::internal())?;
    if result.rows_affected()==0 {
        return Err(ApiError::new(StatusCode::CONFLICT,"Cette pièce jointe est déjà liée à un message ou n’existe pas."));
    }
    let _=fs::remove_dir_all(state.attachment_dir(id)).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn download_chunk(State(state):State<MessagingState>,Path((id,index)):Path<(Uuid,i32)>,headers:HeaderMap)->Result<Response,ApiError>{
    let user_id=current_user(&state,&headers).await?;
    let row=sqlx::query("SELECT a.chunk_count,a.conversation_id,c.byte_length,c.sha256 FROM attachments a JOIN conversation_members cm ON cm.conversation_id=a.conversation_id AND cm.user_id=$2 AND cm.left_at IS NULL JOIN attachment_chunks c ON c.attachment_id=a.id AND c.chunk_index=$3 WHERE a.id=$1 AND a.state='ready' AND EXISTS(SELECT 1 FROM message_attachments ma JOIN encrypted_messages m ON m.id=ma.message_id WHERE ma.attachment_id=a.id AND m.deleted_at IS NULL)")
        .bind(id).bind(user_id).bind(index).fetch_optional(&state.pool).await.map_err(|_|ApiError::internal())?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND,"Fichier introuvable."))?;
    let count:i32=row.try_get("chunk_count").map_err(|_|ApiError::internal())?;
    if index<0||index>=count{return Err(ApiError::new(StatusCode::NOT_FOUND,"Bloc introuvable."));}
    let bytes=fs::read(state.chunk_path(id,index)).await.map_err(|_|ApiError::internal())?;
    let expected_len:i32=row.try_get("byte_length").map_err(|_|ApiError::internal())?;
    if bytes.len()!=expected_len as usize{return Err(ApiError::internal());}
    let digest:Vec<u8>=row.try_get("sha256").map_err(|_|ApiError::internal())?;
    if Sha256::digest(&bytes).as_slice()!=digest.as_slice(){return Err(ApiError::internal());}
    let mut response=Response::new(axum::body::Body::from(bytes));
    *response.status_mut()=StatusCode::OK;
    response.headers_mut().insert(header::CONTENT_TYPE,HeaderValue::from_static("application/octet-stream"));
    response.headers_mut().insert(header::CACHE_CONTROL,HeaderValue::from_static("private, no-store"));
    response.headers_mut().insert(header::CONTENT_LENGTH,HeaderValue::from_str(&expected_len.to_string()).map_err(|_|ApiError::internal())?);
    Ok(response)
}

fn envelope_kind(bytes: &[u8]) -> Option<u8> {
    if bytes.len() < 6 || bytes.get(..ENVELOPE_MAGIC.len()) != Some(ENVELOPE_MAGIC.as_slice()) {
        return None;
    }
    bytes.get(ENVELOPE_MAGIC.len()).copied()
}

fn decode_envelope(encoded:&str,max:usize)->Result<Vec<u8>,ApiError>{
    if encoded.len()>max.saturating_mul(2){return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE,"Enveloppe trop volumineuse."));}
    let bytes=URL_SAFE_NO_PAD.decode(encoded).map_err(|_|ApiError::new(StatusCode::BAD_REQUEST,"Enveloppe chiffrée invalide."))?;
    if bytes.is_empty()||bytes.len()>max{return Err(ApiError::new(StatusCode::PAYLOAD_TOO_LARGE,"Enveloppe chiffrée invalide ou trop volumineuse."));}
    Ok(bytes)
}

fn decode_sha256(encoded:&str)->Result<Vec<u8>,ApiError>{
    if encoded.len()!=64||!encoded.bytes().all(|b|b.is_ascii_hexdigit()){return Err(ApiError::new(StatusCode::BAD_REQUEST,"Empreinte SHA-256 invalide."));}
    let mut out=Vec::with_capacity(32);
    let (pairs, _) = encoded.as_bytes().as_chunks::<2>();
    for pair in pairs {
        let text = std::str::from_utf8(pair)
            .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Empreinte invalide."))?;
        out.push(
            u8::from_str_radix(text, 16)
                .map_err(|_| ApiError::new(StatusCode::BAD_REQUEST, "Empreinte invalide."))?,
        );
    }
    Ok(out)
}

fn hex(bytes:&[u8])->String{bytes.iter().map(|b|format!("{b:02x}")).collect()}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_parser_accepts_exact_32_byte_digest() {
        let digest = "00".repeat(32);
        assert_eq!(decode_sha256(&digest).expect("valid SHA-256"), vec![0_u8; 32]);
    }

    #[test]
    fn sha256_hex_parser_rejects_wrong_length_and_non_hex() {
        assert!(decode_sha256("00").is_err());
        assert!(decode_sha256(&"gg".repeat(32)).is_err());
    }

    #[test]
    fn envelope_decoder_enforces_base64url_and_size() {
        assert_eq!(decode_envelope("aGVsbG8", 5).expect("valid envelope"), b"hello");
        assert!(decode_envelope("not base64", 64).is_err());
        assert!(decode_envelope("aGVsbG8", 4).is_err());
        assert!(decode_envelope("", 64).is_err());
    }

    #[test]
    fn envelope_kind_accepts_only_valid_lauwk_prefixes() {
        assert_eq!(envelope_kind(b"LWK1\x01payload"), Some(ENVELOPE_APPLICATION));
        assert_eq!(envelope_kind(b"LWK1\x02payload"), Some(ENVELOPE_COMMIT));
        assert_eq!(envelope_kind(b"LWK1\x03payload"), Some(ENVELOPE_WELCOME));
        assert_eq!(envelope_kind(b"LWK1\x04payload"), Some(ENVELOPE_METADATA));
        assert_eq!(envelope_kind(b"LWK1\x05payload"), Some(ENVELOPE_REACTION));
        assert_eq!(envelope_kind(b"wrong\x01payload"), None);
        assert_eq!(envelope_kind(b"LWK1\x01"), None);
    }


    #[test]
    fn attachment_chunking_covers_the_500_mb_limit() {
        let chunks = (MAX_ATTACHMENT_CIPHERTEXT as usize).div_ceil(CHUNK_SIZE);
        assert_eq!(chunks, 120);
        assert!(chunks <= 125);
        assert_eq!((CHUNK_SIZE * 2).div_ceil(CHUNK_SIZE), 2);
        assert_eq!((CHUNK_SIZE + 1).div_ceil(CHUNK_SIZE), 2);
    }

    #[test]
    fn digest_hex_encoding_is_lowercase_and_fixed_width() {
        assert_eq!(hex(&[0x00, 0x0a, 0xff]), "000aff");
    }
}
