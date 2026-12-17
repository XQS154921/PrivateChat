use crate::{
    authenticate_reader, authenticate_writer_identity, internal, now_epoch, remove_dir_if_exists,
    ApiError, AppState, CHUNK_SIZE, MAX_FILE_BYTES, MAX_GROUP_DEVICES, RETENTION_SECONDS,
};
use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use std::collections::HashSet;
use tokio::{fs, io::AsyncWriteExt};
use uuid::Uuid;

#[derive(Deserialize)]
pub(crate) struct CreateFile {
    total_size: u64,
    recipients: Vec<String>,
}
#[derive(Serialize)]
pub(crate) struct FileCreated {
    file_id: String,
    chunk_size: u32,
    chunk_count: u32,
    expires_at: i64,
}
pub(crate) async fn create_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<CreateFile>,
) -> Result<(StatusCode, Json<FileCreated>), ApiError> {
    let _membership = state.membership.read().await;
    let sender = authenticate_writer_identity(&state, &headers).await?;
    if req.total_size == 0 {
        return Err(ApiError::BadRequest("total_size must be greater than zero"));
    }
    if req.total_size > MAX_FILE_BYTES {
        return Err(ApiError::TooLarge);
    }
    if req.recipients.is_empty() || req.recipients.len() > MAX_GROUP_DEVICES {
        return Err(ApiError::BadRequest("select between 1 and 1000 recipients"));
    }
    let unique: HashSet<&str> = req.recipients.iter().map(String::as_str).collect();
    if unique.len() != req.recipients.len() || unique.contains(sender.as_str()) {
        return Err(ApiError::BadRequest(
            "recipients must be unique and exclude the sender",
        ));
    }
    let marks = vec!["?"; req.recipients.len()].join(",");
    let sql = format!("SELECT COUNT(*) FROM mailboxes WHERE id IN ({marks})");
    let mut query = sqlx::query_scalar::<_, i64>(&sql);
    for id in &req.recipients {
        query = query.bind(id.as_str())
    }
    let found = internal(query.fetch_one(&state.db).await)?;
    if found as usize != req.recipients.len() {
        return Err(ApiError::BadRequest("one or more recipients do not exist"));
    }
    let id = Uuid::new_v4().to_string();
    let created = now_epoch();
    let expires = created + RETENTION_SECONDS;
    let count = req.total_size.div_ceil(u64::from(CHUNK_SIZE)) as u32;
    let mut tx = internal(state.db.begin().await)?;
    let reserved:i64=internal(sqlx::query_scalar("SELECT COALESCE(SUM(total_size),0) FROM files WHERE deleted_at IS NULL AND expires_at > ?").bind(created).fetch_one(&mut *tx).await)?;
    if (reserved.max(0) as u64).saturating_add(req.total_size) > state.max_storage_bytes {
        return Err(ApiError::InsufficientStorage);
    }
    internal(sqlx::query("INSERT INTO files(id,sender_mailbox_id,total_size,chunk_size,chunk_count,created_at,expires_at) VALUES(?,?,?,?,?,?,?)").bind(&id).bind(&sender).bind(req.total_size as i64).bind(CHUNK_SIZE as i64).bind(count as i64).bind(created).bind(expires).execute(&mut *tx).await)?;
    for recipient in req.recipients {
        internal(
            sqlx::query("INSERT INTO file_recipients(file_id,mailbox_id) VALUES(?,?)")
                .bind(&id)
                .bind(recipient)
                .execute(&mut *tx)
                .await,
        )?;
    }
    internal(tx.commit().await)?;
    Ok((
        StatusCode::CREATED,
        Json(FileCreated {
            file_id: id,
            chunk_size: CHUNK_SIZE,
            chunk_count: count,
            expires_at: expires,
        }),
    ))
}
#[derive(FromRow, Clone)]
struct FileRow {
    id: String,
    sender_mailbox_id: String,
    total_size: i64,
    chunk_size: i64,
    chunk_count: i64,
    expires_at: i64,
    deleted_at: Option<i64>,
}
impl FileRow {
    fn deleted(&self) -> bool {
        self.deleted_at.is_some() || self.expires_at <= now_epoch()
    }
}
async fn file_row(state: &AppState, id: &str) -> Result<FileRow, ApiError> {
    internal(sqlx::query_as::<_,FileRow>("SELECT id,sender_mailbox_id,total_size,chunk_size,chunk_count,expires_at,deleted_at FROM files WHERE id=?").bind(id).fetch_optional(&state.db).await)?.ok_or(ApiError::NotFound)
}
async fn recipient(state: &AppState, file: &str, mailbox: &str) -> Result<bool, ApiError> {
    Ok(internal(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM file_recipients WHERE file_id=? AND mailbox_id=?",
        )
        .bind(file)
        .bind(mailbox)
        .fetch_one(&state.db)
        .await,
    )? > 0)
}
fn chunk_path(state: &AppState, file: &str, index: u32) -> Result<std::path::PathBuf, ApiError> {
    Uuid::parse_str(file).map_err(|_| ApiError::NotFound)?;
    Ok(state.files_dir.join(file).join(format!("{index}.chunk")))
}
#[derive(Serialize)]
pub(crate) struct ChunkStatus {
    index: u32,
    bytes: u32,
    sha256: String,
}
#[derive(Serialize)]
struct RecipientStatus {
    mailbox_id: String,
    completed: bool,
}
#[derive(Serialize)]
pub(crate) struct FileStatus {
    file_id: String,
    total_size: u64,
    chunk_size: u32,
    chunk_count: u32,
    expires_at: i64,
    deleted: bool,
    uploaded_chunks: Vec<ChunkStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recipients: Option<Vec<RecipientStatus>>,
}
pub(crate) async fn get_file_status(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<FileStatus>, ApiError> {
    let mailbox = authenticate_reader(&state, &headers).await?;
    let file = file_row(&state, &id).await?;
    let sender = file.sender_mailbox_id == mailbox;
    let is_recipient = recipient(&state, &id, &mailbox).await?;
    if !sender && !is_recipient {
        return Err(ApiError::NotFound);
    }
    let deleted = file.deleted();
    let chunks = if deleted {
        vec![]
    } else {
        internal(sqlx::query_as::<_,(i64,i64,String)>("SELECT chunk_index,byte_size,sha256 FROM file_chunks WHERE file_id=? ORDER BY chunk_index").bind(&id).fetch_all(&state.db).await)?.into_iter().map(|(i,n,h)|ChunkStatus{index:i as u32,bytes:n as u32,sha256:h}).collect()
    };
    let recipients = if sender {
        Some(internal(sqlx::query_as::<_,(String,Option<i64>)>("SELECT mailbox_id,completed_at FROM file_recipients WHERE file_id=? ORDER BY mailbox_id").bind(&id).fetch_all(&state.db).await)?.into_iter().map(|(mailbox_id,done)|RecipientStatus{mailbox_id,completed:done.is_some()}).collect())
    } else {
        None
    };
    Ok(Json(FileStatus {
        file_id: file.id,
        total_size: file.total_size as u64,
        chunk_size: file.chunk_size as u32,
        chunk_count: file.chunk_count as u32,
        expires_at: file.expires_at,
        deleted,
        uploaded_chunks: chunks,
        recipients,
    }))
}
pub(crate) async fn upload_chunk(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, u32)>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<ChunkStatus>, ApiError> {
    let mailbox = authenticate_writer_identity(&state, &headers).await?;
    let lifecycle = state.file_lock(&id).await;
    let _life = lifecycle.read().await;
    let chunklock = state.chunk_lock(&id, index).await;
    let _chunk = chunklock.lock().await;
    let file = file_row(&state, &id).await?;
    if file.sender_mailbox_id != mailbox {
        return Err(ApiError::Unauthorized);
    }
    if file.deleted() {
        return Err(ApiError::NotFound);
    }
    if index as i64 >= file.chunk_count {
        return Err(ApiError::BadRequest("chunk index is outside this file"));
    }
    let expected = (file.total_size as u64 - u64::from(index) * file.chunk_size as u64)
        .min(file.chunk_size as u64) as usize;
    if body.len() != expected {
        return Err(ApiError::BadRequest(
            "chunk length does not match the declared file size",
        ));
    }
    let hash = hex::encode(Sha256::digest(&body));
    if let Some((n, old)) = internal(
        sqlx::query_as::<_, (i64, String)>(
            "SELECT byte_size,sha256 FROM file_chunks WHERE file_id=? AND chunk_index=?",
        )
        .bind(&id)
        .bind(index as i64)
        .fetch_optional(&state.db)
        .await,
    )? {
        if n == body.len() as i64 && old == hash {
            return Ok(Json(ChunkStatus {
                index,
                bytes: body.len() as u32,
                sha256: hash,
            }));
        }
        return Err(ApiError::Conflict(
            "chunk already exists with different content",
        ));
    }
    let path = chunk_path(&state, &id, index)?;
    let dir = path.parent().ok_or(ApiError::Internal)?;
    fs::create_dir_all(dir)
        .await
        .map_err(|_| ApiError::Internal)?;
    let temp = dir.join(format!(".{index}.{}.tmp", Uuid::new_v4()));
    let result = async {
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .await?;
        out.write_all(&body).await?;
        out.sync_all().await?;
        drop(out);
        fs::rename(&temp, &path).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(&temp).await;
        return Err(ApiError::Internal);
    }
    if internal(
        sqlx::query(
            "INSERT INTO file_chunks(file_id,chunk_index,byte_size,sha256) VALUES(?,?,?,?)",
        )
        .bind(&id)
        .bind(index as i64)
        .bind(body.len() as i64)
        .bind(&hash)
        .execute(&state.db)
        .await,
    )
    .is_err()
    {
        let _ = fs::remove_file(&path).await;
        return Err(ApiError::Internal);
    }
    Ok(Json(ChunkStatus {
        index,
        bytes: body.len() as u32,
        sha256: hash,
    }))
}
pub(crate) async fn download_chunk(
    State(state): State<AppState>,
    Path((id, index)): Path<(String, u32)>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let mailbox = authenticate_reader(&state, &headers).await?;
    let lifecycle = state.file_lock(&id).await;
    let _life = lifecycle.read().await;
    let file = file_row(&state, &id).await?;
    if file.deleted() || index as i64 >= file.chunk_count {
        return Err(ApiError::NotFound);
    }
    let sender = file.sender_mailbox_id == mailbox;
    let is_recipient = recipient(&state, &id, &mailbox).await?;
    if !sender && !is_recipient {
        return Err(ApiError::NotFound);
    }
    if is_recipient {
        let done = internal(
            sqlx::query_scalar::<_, Option<i64>>(
                "SELECT completed_at FROM file_recipients WHERE file_id=? AND mailbox_id=?",
            )
            .bind(&id)
            .bind(&mailbox)
            .fetch_optional(&state.db)
            .await,
        )?
        .flatten()
        .is_some();
        if done {
            return Err(ApiError::NotFound);
        }
    }
    let (size, hash): (i64, String) = internal(
        sqlx::query_as(
            "SELECT byte_size,sha256 FROM file_chunks WHERE file_id=? AND chunk_index=?",
        )
        .bind(&id)
        .bind(index as i64)
        .fetch_optional(&state.db)
        .await,
    )?
    .ok_or(ApiError::NotFound)?;
    let bytes = fs::read(chunk_path(&state, &id, index)?)
        .await
        .map_err(|_| ApiError::NotFound)?;
    if bytes.len() as i64 != size || hex::encode(Sha256::digest(&bytes)) != hash {
        return Err(ApiError::Internal);
    }
    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    response.headers_mut().insert(
        "x-content-sha256",
        HeaderValue::from_str(&hash).map_err(|_| ApiError::Internal)?,
    );
    Ok(response)
}
#[derive(Serialize)]
pub(crate) struct Complete {
    completed: bool,
    file_deleted: bool,
}
pub(crate) async fn complete_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Complete>, ApiError> {
    let mailbox = authenticate_reader(&state, &headers).await?;
    let lifecycle = state.file_lock(&id).await;
    let _life = lifecycle.write().await;
    let file = file_row(&state, &id).await?;
    if !recipient(&state, &id, &mailbox).await? {
        return Err(ApiError::NotFound);
    }
    if file.deleted() {
        let done = internal(
            sqlx::query_scalar::<_, Option<i64>>(
                "SELECT completed_at FROM file_recipients WHERE file_id=? AND mailbox_id=?",
            )
            .bind(&id)
            .bind(&mailbox)
            .fetch_optional(&state.db)
            .await,
        )?
        .flatten()
        .is_some();
        return if done {
            Ok(Json(Complete {
                completed: true,
                file_deleted: true,
            }))
        } else {
            Err(ApiError::NotFound)
        };
    }
    let uploaded: i64 = internal(
        sqlx::query_scalar("SELECT COUNT(*) FROM file_chunks WHERE file_id=?")
            .bind(&id)
            .fetch_one(&state.db)
            .await,
    )?;
    if uploaded != file.chunk_count {
        return Err(ApiError::Conflict("file is not fully uploaded"));
    }
    let now = now_epoch();
    internal(sqlx::query("UPDATE file_recipients SET completed_at=COALESCE(completed_at,?) WHERE file_id=? AND mailbox_id=?").bind(now).bind(&id).bind(&mailbox).execute(&state.db).await)?;
    let remaining: i64 = internal(
        sqlx::query_scalar(
            "SELECT COUNT(*) FROM file_recipients WHERE file_id=? AND completed_at IS NULL",
        )
        .bind(&id)
        .fetch_one(&state.db)
        .await,
    )?;
    let all = remaining == 0;
    if all {
        internal(
            sqlx::query("UPDATE files SET deleted_at=COALESCE(deleted_at,?) WHERE id=?")
                .bind(now)
                .bind(&id)
                .execute(&state.db)
                .await,
        )?;
        remove_dir_if_exists(&state.files_dir.join(&id))
            .await
            .map_err(|_| ApiError::Internal)?
    }
    Ok(Json(Complete {
        completed: true,
        file_deleted: all,
    }))
}
pub(crate) async fn delete_file(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let mailbox = authenticate_writer_identity(&state, &headers).await?;
    let lifecycle = state.file_lock(&id).await;
    let _life = lifecycle.write().await;
    let file = file_row(&state, &id).await?;
    if file.sender_mailbox_id != mailbox {
        return Err(ApiError::NotFound);
    }
    if file.deleted_at.is_none() {
        internal(
            sqlx::query("UPDATE files SET deleted_at=? WHERE id=?")
                .bind(now_epoch())
                .bind(&id)
                .execute(&state.db)
                .await,
        )?;
    }
    remove_dir_if_exists(&state.files_dir.join(&id))
        .await
        .map_err(|_| ApiError::Internal)?;
    Ok(StatusCode::NO_CONTENT)
}
