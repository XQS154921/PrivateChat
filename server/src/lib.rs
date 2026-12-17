mod admin;
mod admin_auth;
pub use admin_auth::hash_admin_password;
mod files;
mod mailboxes;
mod members;

use axum::{
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    SqlitePool,
};
use std::{
    collections::HashMap,
    io,
    path::{Path as FsPath, PathBuf},
    sync::{Arc, Weak},
    time::{SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tokio::{
    fs,
    sync::{Mutex, RwLock},
    time::{self, Duration},
};
use tower_http::{limit::RequestBodyLimitLayer, trace::TraceLayer};
use uuid::Uuid;

pub const RETENTION_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const CHUNK_SIZE: u32 = 8 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const MAX_GROUP_DEVICES: usize = 1_000;
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;
pub const MAX_PENDING_MESSAGES: i64 = 1_000;
pub const MAX_PENDING_MESSAGE_BYTES: i64 = 64 * 1024 * 1024;
pub const DEFAULT_STORAGE_QUOTA_BYTES: u64 = 12 * 1024 * 1024 * 1024;
const MAX_POLL_LIMIT: i64 = 100;
const DEFAULT_POLL_LIMIT: i64 = 50;

#[derive(Clone)]
pub struct AppState {
    db: SqlitePool,
    admin: Option<Arc<admin_auth::Admin>>,
    // Hold through authentication and insert so a removed sender cannot enqueue more work.
    membership: Arc<RwLock<()>>,
    files_dir: Arc<PathBuf>,
    enrollment_token_hash: Option<String>,
    max_storage_bytes: u64,
    file_locks: Arc<Mutex<HashMap<String, Weak<RwLock<()>>>>>,
    chunk_locks: Arc<Mutex<HashMap<String, Weak<Mutex<()>>>>>,
}

impl AppState {
    pub async fn new(
        data_dir: impl Into<PathBuf>,
        enrollment_token: String,
        max_storage_bytes: u64,
    ) -> anyhow::Result<Self> {
        if !enrollment_token.is_empty() && enrollment_token.len() < 32 {
            return Err(anyhow::anyhow!(
                "enrollment token must be at least 32 bytes"
            ));
        }
        if !(MAX_FILE_BYTES..=1024 * 1024 * 1024 * 1024).contains(&max_storage_bytes) {
            return Err(anyhow::anyhow!(
                "storage quota must be between 10 GiB and 1 TiB"
            ));
        }
        let data_dir = data_dir.into();
        let files_dir = data_dir.join("files");
        fs::create_dir_all(&files_dir).await?;
        let options = SqliteConnectOptions::new()
            .filename(data_dir.join("relay.sqlite"))
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal);
        let db = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await?;
        for sql in [
            "CREATE TABLE IF NOT EXISTS mailboxes (id TEXT PRIMARY KEY, read_token_hash TEXT NOT NULL UNIQUE, write_token_hash TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL)",
            "CREATE TABLE IF NOT EXISTS members (id TEXT PRIMARY KEY REFERENCES mailboxes(id) ON DELETE CASCADE, name TEXT NOT NULL, public_key BLOB NOT NULL, last_seen INTEGER NOT NULL)",
            "CREATE TABLE IF NOT EXISTS messages (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, mailbox_id TEXT NOT NULL REFERENCES mailboxes(id) ON DELETE CASCADE, ciphertext BLOB NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL)",
            "CREATE INDEX IF NOT EXISTS messages_inbox_seq ON messages(mailbox_id, seq)",
            "CREATE INDEX IF NOT EXISTS messages_expiry ON messages(expires_at)",
            "CREATE TABLE IF NOT EXISTS files (id TEXT PRIMARY KEY, sender_mailbox_id TEXT NOT NULL REFERENCES mailboxes(id), total_size INTEGER NOT NULL, chunk_size INTEGER NOT NULL, chunk_count INTEGER NOT NULL, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, deleted_at INTEGER NULL)",
            "CREATE TABLE IF NOT EXISTS pending_file_cleanup (id TEXT PRIMARY KEY)",
            "CREATE INDEX IF NOT EXISTS files_sender ON files(sender_mailbox_id)",
            "CREATE INDEX IF NOT EXISTS files_expiry ON files(expires_at)",
            "CREATE TABLE IF NOT EXISTS file_recipients (file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, mailbox_id TEXT NOT NULL REFERENCES mailboxes(id), completed_at INTEGER NULL, PRIMARY KEY(file_id, mailbox_id))",
            "CREATE INDEX IF NOT EXISTS recipients_mailbox ON file_recipients(mailbox_id)",
            "CREATE TABLE IF NOT EXISTS file_chunks (file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE, chunk_index INTEGER NOT NULL, byte_size INTEGER NOT NULL, sha256 TEXT NOT NULL, PRIMARY KEY(file_id, chunk_index))",
        ] { sqlx::query(sql).execute(&db).await?; }
        let state = Self {
            db,
            admin: None,
            membership: Arc::new(RwLock::new(())),
            files_dir: Arc::new(files_dir),
            enrollment_token_hash: (!enrollment_token.is_empty())
                .then(|| token_hash(&enrollment_token)),
            max_storage_bytes,
            file_locks: Arc::new(Mutex::new(HashMap::new())),
            chunk_locks: Arc::new(Mutex::new(HashMap::new())),
        };
        state.cleanup_expired().await?;
        Ok(state)
    }
    async fn file_lock(&self, id: &str) -> Arc<RwLock<()>> {
        let mut map = self.file_locks.lock().await;
        map.retain(|_, v| v.strong_count() > 0);
        if let Some(lock) = map.get(id).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(RwLock::new(()));
        map.insert(id.to_owned(), Arc::downgrade(&lock));
        lock
    }
    async fn chunk_lock(&self, id: &str, index: u32) -> Arc<Mutex<()>> {
        let key = format!("{id}:{index}");
        let mut map = self.chunk_locks.lock().await;
        map.retain(|_, v| v.strong_count() > 0);
        if let Some(lock) = map.get(&key).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(()));
        map.insert(key, Arc::downgrade(&lock));
        lock
    }
    async fn cleanup_expired(&self) -> anyhow::Result<()> {
        self.drain_file_cleanup().await?;
        let now = now_epoch();
        sqlx::query("DELETE FROM messages WHERE expires_at <= ?")
            .bind(now)
            .execute(&self.db)
            .await?;
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM files WHERE expires_at <= ? OR deleted_at IS NOT NULL",
        )
        .bind(now)
        .fetch_all(&self.db)
        .await?;
        for id in ids {
            let lock = self.file_lock(&id).await;
            let _guard = lock.write().await;
            remove_dir_if_exists(&self.files_dir.join(&id)).await?;
            sqlx::query("DELETE FROM files WHERE id=?")
                .bind(id)
                .execute(&self.db)
                .await?;
        }
        Ok(())
    }
}

#[derive(Debug)]
enum ApiError {
    BadRequest(&'static str),
    Unauthorized,
    Forbidden,
    AdminDisabled,
    LoginLimited,
    NotFound,
    Conflict(&'static str),
    TooLarge,
    InsufficientStorage,
    TooManyRequests,
    Internal,
}
#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, error) = match self {
            Self::BadRequest(s) => (StatusCode::BAD_REQUEST, s),
            Self::Forbidden => (StatusCode::FORBIDDEN, "administrator login required"),
            Self::AdminDisabled => (
                StatusCode::SERVICE_UNAVAILABLE,
                "administrator password not configured",
            ),
            Self::LoginLimited => (StatusCode::TOO_MANY_REQUESTS, "try again later"),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            Self::NotFound => (StatusCode::NOT_FOUND, "not found"),
            Self::Conflict(s) => (StatusCode::CONFLICT, s),
            Self::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "payload too large"),
            Self::InsufficientStorage => {
                (StatusCode::INSUFFICIENT_STORAGE, "storage quota reached")
            }
            Self::TooManyRequests => (StatusCode::TOO_MANY_REQUESTS, "mailbox queue limit reached"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal server error"),
        };
        (status, Json(ErrorBody { error })).into_response()
    }
}
fn internal<T, E>(r: Result<T, E>) -> Result<T, ApiError> {
    r.map_err(|_| ApiError::Internal)
}
pub(crate) fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}
fn token_matches(token: &str, hash: &str) -> bool {
    let Ok(expected) = hex::decode(hash) else {
        return false;
    };
    let actual = Sha256::digest(token.as_bytes());
    expected.as_slice().ct_eq(actual.as_slice()).into()
}
fn mint_token() -> Result<String, ApiError> {
    let mut bytes = [0u8; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| ApiError::Internal)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn bearer(headers: &HeaderMap) -> Result<String, ApiError> {
    let raw = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthorized)?;
    let (s, t) = raw.split_once(' ').ok_or(ApiError::Unauthorized)?;
    if !s.eq_ignore_ascii_case("bearer") || t.is_empty() || t.len() > 128 {
        return Err(ApiError::Unauthorized);
    }
    Ok(t.to_owned())
}
async fn authenticate_reader(state: &AppState, headers: &HeaderMap) -> Result<String, ApiError> {
    let token = bearer(headers)?;
    internal(
        sqlx::query_scalar::<_, String>("SELECT id FROM mailboxes WHERE read_token_hash=?")
            .bind(token_hash(&token))
            .fetch_optional(&state.db)
            .await,
    )?
    .ok_or(ApiError::Unauthorized)
}
async fn authenticate_mailbox_reader(
    state: &AppState,
    id: &str,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    if authenticate_reader(state, headers).await? != id {
        return Err(ApiError::Unauthorized);
    }
    Ok(())
}
async fn authenticate_writer_identity(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<String, ApiError> {
    let token = bearer(headers)?;
    let hash = token_hash(&token);
    internal(
        sqlx::query_scalar::<_, String>("SELECT id FROM mailboxes WHERE write_token_hash=?")
            .bind(hash)
            .fetch_optional(&state.db)
            .await,
    )?
    .ok_or(ApiError::Unauthorized)
}
#[derive(Serialize)]
struct MailboxCreated {
    mailbox_id: String,
    read_token: String,
    write_token: String,
}
async fn create_mailbox(
    axum::extract::State(state): axum::extract::State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, Json<MailboxCreated>), ApiError> {
    if let Some(hash) = &state.enrollment_token_hash {
        let supplied = headers
            .get("x-enrollment-token")
            .and_then(|v| v.to_str().ok())
            .ok_or(ApiError::Unauthorized)?;
        if !token_matches(supplied, hash) {
            return Err(ApiError::Unauthorized);
        }
    }
    let mailbox_id = Uuid::new_v4().to_string();
    let read_token = mint_token()?;
    let write_token = mint_token()?;
    internal(
        sqlx::query(
            "INSERT INTO mailboxes(id,read_token_hash,write_token_hash,created_at) VALUES(?,?,?,?)",
        )
        .bind(&mailbox_id)
        .bind(token_hash(&read_token))
        .bind(token_hash(&write_token))
        .bind(now_epoch())
        .execute(&state.db)
        .await,
    )?;
    Ok((
        StatusCode::CREATED,
        Json(MailboxCreated {
            mailbox_id,
            read_token,
            write_token,
        }),
    ))
}

pub(crate) async fn remove_dir_if_exists(path: &FsPath) -> io::Result<()> {
    match fs::remove_dir_all(path).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn router(state: AppState) -> axum::Router {
    use axum::{
        routing::{delete, get, post, put},
        Router,
    };
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/mailboxes", post(create_mailbox))
        .route(
            "/v1/presence",
            post(members::heartbeat).layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route("/v1/members", get(members::list))
        .route(
            "/v1/admin/login",
            post(admin_auth::login).layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route("/v1/admin/logout", post(admin_auth::logout))
        .route("/v1/admin/members", get(admin::list))
        .route("/v1/admin/members/{id}", delete(admin::remove))
        .route(
            "/v1/mailboxes/{mailbox_id}/messages",
            post(mailboxes::send_message).get(mailboxes::poll_messages),
        )
        .route(
            "/v1/messages/{message_id}/ack",
            post(mailboxes::acknowledge_message),
        )
        .route("/v1/files", post(files::create_file))
        .route("/v1/files/{file_id}/status", get(files::get_file_status))
        .route(
            "/v1/files/{file_id}/chunks/{index}",
            put(files::upload_chunk)
                .get(files::download_chunk)
                .layer(axum::extract::DefaultBodyLimit::max(CHUNK_SIZE as usize)),
        )
        .route("/v1/files/{file_id}/complete", post(files::complete_file))
        .route("/v1/files/{file_id}", delete(files::delete_file))
        .layer(tower::limit::ConcurrencyLimitLayer::new(8))
        .layer(RequestBodyLimitLayer::new(CHUNK_SIZE as usize + 1024))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
pub fn spawn_cleanup_task(state: AppState) {
    tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            if state.cleanup_expired().await.is_err() {
                tracing::error!("relay cleanup pass failed")
            }
        }
    });
}
pub fn configured_bind() -> anyhow::Result<std::net::SocketAddr> {
    Ok(std::env::var("RELAY_BIND")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()?)
}
pub fn configured_data_dir() -> PathBuf {
    std::env::var_os("RELAY_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("./data"))
}
pub fn configured_enrollment_token() -> anyhow::Result<String> {
    let token = match std::env::var("RELAY_ENROLLMENT_TOKEN") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(error) => return Err(error.into()),
    };
    if !token.is_empty() && token.len() < 32 {
        return Err(anyhow::anyhow!(
            "RELAY_ENROLLMENT_TOKEN must be empty or at least 32 bytes"
        ));
    }
    Ok(token)
}
pub fn configured_storage_quota() -> anyhow::Result<u64> {
    let gib = std::env::var("RELAY_MAX_STORAGE_GIB")
        .ok()
        .map(|v| v.parse::<u64>())
        .transpose()?
        .unwrap_or(12);
    if !(10..=1024).contains(&gib) {
        return Err(anyhow::anyhow!(
            "RELAY_MAX_STORAGE_GIB must be between 10 and 1024"
        ));
    }
    Ok(gib * 1024 * 1024 * 1024)
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn cleanup_deletes_expired_rows_and_chunks_but_keeps_live_sessions() -> anyhow::Result<()>
    {
        let temp = TempDir::new()?;
        let state = AppState::new(
            temp.path(),
            "0123456789abcdef0123456789abcdef".to_owned(),
            DEFAULT_STORAGE_QUOTA_BYTES,
        )
        .await?;
        let mailbox = Uuid::new_v4().to_string();
        internal(sqlx::query("INSERT INTO mailboxes(id,read_token_hash,write_token_hash,created_at) VALUES(?,?,?,?)")
            .bind(&mailbox).bind(token_hash("read-token")).bind(token_hash("write-token")).bind(now_epoch())
            .execute(&state.db).await).unwrap();

        let expired_message = Uuid::new_v4().to_string();
        let live_message = Uuid::new_v4().to_string();
        let now = now_epoch();
        for (id, expiry) in [(&expired_message, now - 1), (&live_message, now + 60)] {
            internal(sqlx::query("INSERT INTO messages(id,mailbox_id,ciphertext,created_at,expires_at) VALUES(?,?,?,?,?)")
                .bind(id).bind(&mailbox).bind(vec![1_u8, 2, 3]).bind(now).bind(expiry)
                .execute(&state.db).await).unwrap();
        }

        let expired_file = Uuid::new_v4().to_string();
        let live_file = Uuid::new_v4().to_string();
        for (id, expiry) in [(&expired_file, now - 1), (&live_file, now + 60)] {
            internal(sqlx::query("INSERT INTO files(id,sender_mailbox_id,total_size,chunk_size,chunk_count,created_at,expires_at) VALUES(?,?,?,?,?,?,?)")
                .bind(id).bind(&mailbox).bind(1_i64).bind(1_i64).bind(1_i64).bind(now).bind(expiry)
                .execute(&state.db).await).unwrap();
            let dir = state.files_dir.join(id);
            fs::create_dir_all(&dir).await?;
            fs::write(dir.join("0.chunk"), b"x").await?;
        }

        state.cleanup_expired().await?;
        let message_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages")
            .fetch_one(&state.db)
            .await?;
        let file_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM files")
            .fetch_one(&state.db)
            .await?;
        assert_eq!(message_count, 1);
        assert_eq!(file_count, 1);
        assert!(!state.files_dir.join(&expired_file).exists());
        assert!(state.files_dir.join(&live_file).exists());
        Ok(())
    }
}
