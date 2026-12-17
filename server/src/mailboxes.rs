use crate::{
    authenticate_mailbox_reader, authenticate_reader, authenticate_writer_identity, internal,
    now_epoch, ApiError, AppState, DEFAULT_POLL_LIMIT, MAX_MESSAGE_BYTES, MAX_PENDING_MESSAGES,
    MAX_PENDING_MESSAGE_BYTES, MAX_POLL_LIMIT, RETENTION_SECONDS,
};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Deserialize)]
pub(crate) struct SendMessage {
    ciphertext_b64: String,
}
#[derive(Serialize)]
pub(crate) struct MessageCreated {
    message_id: String,
    sequence: i64,
    expires_at: i64,
}
pub(crate) async fn send_message(
    State(state): State<AppState>,
    Path(mailbox_id): Path<String>,
    headers: HeaderMap,
    Json(request): Json<SendMessage>,
) -> Result<(StatusCode, Json<MessageCreated>), ApiError> {
    let _membership = state.membership.read().await;
    authenticate_writer_identity(&state, &headers).await?;
    let exists: i64 = internal(
        sqlx::query_scalar("SELECT COUNT(*) FROM mailboxes WHERE id=?")
            .bind(&mailbox_id)
            .fetch_one(&state.db)
            .await,
    )?;
    if exists == 0 {
        return Err(ApiError::NotFound);
    }
    let ciphertext = URL_SAFE_NO_PAD
        .decode(request.ciphertext_b64.as_bytes())
        .map_err(|_| ApiError::BadRequest("ciphertext_b64 must be base64url"))?;
    if ciphertext.is_empty() {
        return Err(ApiError::BadRequest("ciphertext must not be empty"));
    }
    if ciphertext.len() > MAX_MESSAGE_BYTES {
        return Err(ApiError::TooLarge);
    }
    let (pending_count,pending_bytes):(i64,i64)=internal(sqlx::query_as("SELECT COUNT(*),COALESCE(SUM(length(ciphertext)),0) FROM messages WHERE mailbox_id=? AND expires_at>?").bind(&mailbox_id).bind(now_epoch()).fetch_one(&state.db).await)?;
    if pending_count >= MAX_PENDING_MESSAGES
        || pending_bytes.saturating_add(ciphertext.len() as i64) > MAX_PENDING_MESSAGE_BYTES
    {
        return Err(ApiError::TooManyRequests);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let created = now_epoch();
    let expires = created + RETENTION_SECONDS;
    let row=internal(sqlx::query("INSERT INTO messages(id,mailbox_id,ciphertext,created_at,expires_at) VALUES(?,?,?,?,?)").bind(&id).bind(&mailbox_id).bind(ciphertext).bind(created).bind(expires).execute(&state.db).await)?;
    Ok((
        StatusCode::CREATED,
        Json(MessageCreated {
            message_id: id,
            sequence: row.last_insert_rowid(),
            expires_at: expires,
        }),
    ))
}
#[derive(Deserialize)]
pub(crate) struct PollQuery {
    after: Option<i64>,
    limit: Option<i64>,
}
#[derive(Serialize)]
struct MessageItem {
    message_id: String,
    sequence: i64,
    ciphertext_b64: String,
    created_at: i64,
    expires_at: i64,
}
#[derive(Serialize)]
pub(crate) struct MessagePage {
    messages: Vec<MessageItem>,
    next_cursor: i64,
}
#[derive(FromRow)]
struct MessageRow {
    seq: i64,
    id: String,
    ciphertext: Vec<u8>,
    created_at: i64,
    expires_at: i64,
}
pub(crate) async fn poll_messages(
    State(state): State<AppState>,
    Path(mailbox_id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<PollQuery>,
) -> Result<Json<MessagePage>, ApiError> {
    authenticate_mailbox_reader(&state, &mailbox_id, &headers).await?;
    let after = query.after.unwrap_or(0).max(0);
    let limit = query
        .limit
        .unwrap_or(DEFAULT_POLL_LIMIT)
        .clamp(1, MAX_POLL_LIMIT);
    let rows=internal(sqlx::query_as::<_,MessageRow>("SELECT seq,id,ciphertext,created_at,expires_at FROM messages WHERE mailbox_id=? AND seq>? AND expires_at>? ORDER BY seq ASC LIMIT ?").bind(&mailbox_id).bind(after).bind(now_epoch()).bind(limit).fetch_all(&state.db).await)?;
    let next_cursor = rows.last().map(|r| r.seq).unwrap_or(after);
    let messages = rows
        .into_iter()
        .map(|r| MessageItem {
            message_id: r.id,
            sequence: r.seq,
            ciphertext_b64: URL_SAFE_NO_PAD.encode(r.ciphertext),
            created_at: r.created_at,
            expires_at: r.expires_at,
        })
        .collect();
    Ok(Json(MessagePage {
        messages,
        next_cursor,
    }))
}
pub(crate) async fn acknowledge_message(
    State(state): State<AppState>,
    Path(message_id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let mailbox = authenticate_reader(&state, &headers).await?;
    let row = internal(
        sqlx::query("DELETE FROM messages WHERE id=? AND mailbox_id=?")
            .bind(message_id)
            .bind(mailbox)
            .execute(&state.db)
            .await,
    )?;
    if row.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}
