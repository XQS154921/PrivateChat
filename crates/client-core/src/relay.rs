use crate::{ChunkLayout, DeviceMailbox, MAX_MESSAGE_BYTES};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use reqwest::{header, Client, Method, Response};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    path::Path,
};
use thiserror::Error;
use url::Url;

#[derive(Deserialize)]
pub(crate) struct Member {
    pub id: String,
    pub name: String,
    pub public_key: [u8; 32],
    pub online: bool,
}

#[derive(Deserialize)]
pub(crate) struct AdminGrant {
    pub token: String,
    pub expires_in: u64,
}

fn admin_header(token: &str) -> Result<header::HeaderValue, RelayError> {
    let mut value =
        header::HeaderValue::from_str(token).map_err(|_| RelayError::InvalidIdentifier)?;
    value.set_sensitive(true);
    Ok(value)
}

const MAX_RECIPIENTS: usize = 1_000;

#[derive(Debug, Error)]
pub enum RelayError {
    #[error("transfer paused")]
    Paused,
    #[error("relay URL is invalid")]
    InvalidUrl,
    #[error("relay must use HTTPS; plain HTTP is allowed only for loopback testing")]
    InsecureTransport,
    #[error("relay connection failed")]
    Request(#[from] reqwest::Error),
    #[error("relay identifier is invalid")]
    InvalidIdentifier,
    #[error("relay returned HTTP {0}")]
    HttpStatus(u16),
    #[error("relay response is malformed")]
    InvalidResponse(#[source] reqwest::Error),
    #[error("message ciphertext must contain between 1 byte and 256 KiB")]
    InvalidMessageSize,
    #[error("file size must be between 1 byte and 10 GiB")]
    InvalidFileSize,
    #[error("file recipient list must contain 1–1,000 unique mailbox IDs and exclude the sender")]
    InvalidRecipients,
    #[error("file chunk size does not match the declared transfer")]
    InvalidChunkSize,
    #[error("file chunk failed its SHA-256 integrity check")]
    ChunkIntegrity,
    #[error("file has changed since the transfer was created")]
    FileChanged,
    #[error("file I/O failed")]
    Io(#[from] std::io::Error),
}

#[derive(Clone)]
pub struct RelayClient {
    base_url: Url,
    http: Client,
}

impl RelayClient {
    pub fn new(base_url: &str) -> Result<Self, RelayError> {
        let mut parsed = Url::parse(base_url).map_err(|_| RelayError::InvalidUrl)?;
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(RelayError::InvalidUrl);
        }
        let is_loopback_http =
            parsed.scheme() == "http" && parsed.host_str().is_some_and(is_loopback_host);
        if parsed.scheme() != "https" && !is_loopback_http {
            return Err(RelayError::InsecureTransport);
        }
        if parsed.path() != "/" && !parsed.path().is_empty() {
            return Err(RelayError::InvalidUrl);
        }
        parsed.set_path("/");
        let http = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(15))
            .read_timeout(std::time::Duration::from_secs(90))
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(concat!("private-chat/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(RelayError::Request)?;
        Ok(Self {
            base_url: parsed,
            http,
        })
    }

    pub fn base_url(&self) -> &Url {
        &self.base_url
    }

    pub async fn health_check(&self) -> Result<(), RelayError> {
        let response = self.request(Method::GET, "healthz", None).send().await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub async fn enroll(&self, enrollment_token: &str) -> Result<DeviceMailbox, RelayError> {
        let mut request = self.request(Method::POST, "v1/mailboxes", None);
        if !enrollment_token.is_empty() {
            request = request.header("x-enrollment-token", enrollment_token);
        }
        let response = request.json(&serde_json::json!({})).send().await?;
        Self::parse_success(response).await
    }

    pub(crate) async fn heartbeat(
        &self,
        mailbox: &DeviceMailbox,
        name: &str,
        key: [u8; 32],
    ) -> Result<(), RelayError> {
        let response = self
            .request(Method::POST, "v1/presence", Some(&mailbox.read_token))
            .json(&serde_json::json!({"name": name, "public_key": key}))
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub(crate) async fn admin_login(
        &self,
        mailbox: &DeviceMailbox,
        password: &str,
    ) -> Result<AdminGrant, RelayError> {
        let response = self
            .request(Method::POST, "v1/admin/login", Some(&mailbox.read_token))
            .json(&serde_json::json!({"password":password}))
            .timeout(std::time::Duration::from_secs(25))
            .send()
            .await?;
        Self::parse_success(response).await
    }

    pub(crate) async fn admin_logout(
        &self,
        mailbox: &DeviceMailbox,
        token: &str,
    ) -> Result<(), RelayError> {
        let response = self
            .request(Method::POST, "v1/admin/logout", Some(&mailbox.read_token))
            .header("x-admin-session", admin_header(token)?)
            .timeout(std::time::Duration::from_secs(8))
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub(crate) async fn admin_members(
        &self,
        mailbox: &DeviceMailbox,
        token: &str,
        after: &str,
    ) -> Result<Vec<crate::client::AdminMember>, RelayError> {
        let response = self
            .request(Method::GET, "v1/admin/members", Some(&mailbox.read_token))
            .query(&[("after", after)])
            .header("x-admin-session", admin_header(token)?)
            .send()
            .await?;
        Self::parse_success(response).await
    }

    pub(crate) async fn remove_member(
        &self,
        mailbox: &DeviceMailbox,
        token: &str,
        id: &str,
    ) -> Result<(), RelayError> {
        validate_id(id)?;
        let response = self
            .request(
                Method::DELETE,
                &format!("v1/admin/members/{id}"),
                Some(&mailbox.read_token),
            )
            .header("x-admin-session", admin_header(token)?)
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub(crate) async fn members(
        &self,
        mailbox: &DeviceMailbox,
        after: &str,
    ) -> Result<Vec<Member>, RelayError> {
        let response = self
            .request(Method::GET, "v1/members", Some(&mailbox.read_token))
            .query(&[("after", after)])
            .send()
            .await?;
        Self::parse_success(response).await
    }

    /// Sends bytes exactly as provided. These MUST already be end-to-end ciphertext.
    pub async fn send_ciphertext(
        &self,
        mailbox: &DeviceMailbox,
        recipient_mailbox_id: &str,
        ciphertext: &[u8],
    ) -> Result<CreatedMessage, RelayError> {
        if ciphertext.is_empty() || ciphertext.len() > MAX_MESSAGE_BYTES {
            return Err(RelayError::InvalidMessageSize);
        }
        validate_id(recipient_mailbox_id)?;
        validate_id(&mailbox.mailbox_id)?;
        let response = self
            .request(
                Method::POST,
                &format!("v1/mailboxes/{recipient_mailbox_id}/messages"),
                Some(&mailbox.write_token),
            )
            .json(&serde_json::json!({
                "ciphertext_b64": URL_SAFE_NO_PAD.encode(ciphertext)
            }))
            .send()
            .await?;
        Self::parse_success(response).await
    }

    pub async fn poll_ciphertext(
        &self,
        mailbox: &DeviceMailbox,
        after: i64,
        limit: u8,
    ) -> Result<MessagePage, RelayError> {
        validate_id(&mailbox.mailbox_id)?;
        let mut url = self.endpoint(&format!("v1/mailboxes/{}/messages", mailbox.mailbox_id))?;
        url.query_pairs_mut()
            .append_pair("after", &after.max(0).to_string())
            .append_pair("limit", &limit.clamp(1, 100).to_string());
        let response = self
            .http
            .get(url)
            .bearer_auth(&mailbox.read_token)
            .send()
            .await?;
        Self::parse_success(response).await
    }

    /// Acknowledge only after ciphertext has been durably stored and processed.
    pub async fn acknowledge_message(
        &self,
        mailbox: &DeviceMailbox,
        message_id: &str,
    ) -> Result<(), RelayError> {
        validate_id(message_id)?;
        let response = self
            .request(
                Method::POST,
                &format!("v1/messages/{message_id}/ack"),
                Some(&mailbox.read_token),
            )
            .json(&serde_json::json!({}))
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub async fn create_file(
        &self,
        mailbox: &DeviceMailbox,
        total_size: u64,
        recipient_mailbox_ids: &[String],
    ) -> Result<CreatedFile, RelayError> {
        ChunkLayout::for_size(total_size).map_err(|_| RelayError::InvalidFileSize)?;
        validate_id(&mailbox.mailbox_id)?;
        for mailbox_id in recipient_mailbox_ids {
            validate_id(mailbox_id)?;
        }
        let unique: HashSet<&str> = recipient_mailbox_ids.iter().map(String::as_str).collect();
        if recipient_mailbox_ids.is_empty()
            || recipient_mailbox_ids.len() > MAX_RECIPIENTS
            || unique.len() != recipient_mailbox_ids.len()
            || unique.contains(mailbox.mailbox_id.as_str())
        {
            return Err(RelayError::InvalidRecipients);
        }
        let response = self
            .request(Method::POST, "v1/files", Some(&mailbox.write_token))
            .json(&serde_json::json!({
                "total_size": total_size,
                "recipients": recipient_mailbox_ids,
            }))
            .send()
            .await?;
        Self::parse_success(response).await
    }

    pub async fn file_status(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
    ) -> Result<FileStatus, RelayError> {
        validate_id(file_id)?;
        validate_id(&mailbox.mailbox_id)?;
        let response = self
            .request(
                Method::GET,
                &format!("v1/files/{file_id}/status"),
                Some(&mailbox.read_token),
            )
            .send()
            .await?;
        Self::parse_success(response).await
    }

    pub async fn upload_chunk(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
        index: u32,
        bytes: Vec<u8>,
        expected_size: u32,
    ) -> Result<UploadChunkResult, RelayError> {
        validate_id(file_id)?;
        if expected_size > crate::FILE_CHUNK_BYTES
            || bytes.len() != expected_size as usize
            || expected_size == 0
        {
            return Err(RelayError::InvalidChunkSize);
        }
        let expected_hash = hex_digest(&bytes);
        let response = self
            .request(
                Method::PUT,
                &format!("v1/files/{file_id}/chunks/{index}"),
                Some(&mailbox.write_token),
            )
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(bytes)
            .send()
            .await?;
        let result: UploadChunkResult = Self::parse_success(response).await?;
        if result.index != index || result.bytes != expected_size || result.sha256 != expected_hash
        {
            return Err(RelayError::ChunkIntegrity);
        }
        Ok(result)
    }

    pub async fn download_chunk(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
        index: u32,
        expected_size: u32,
    ) -> Result<Vec<u8>, RelayError> {
        self.download_with_progress(mailbox, file_id, index, expected_size, |_| true)
            .await
    }

    pub(crate) async fn download_with_progress(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
        index: u32,
        expected_size: u32,
        mut keep_going: impl FnMut(usize) -> bool,
    ) -> Result<Vec<u8>, RelayError> {
        validate_id(file_id)?;
        let response = self
            .request(
                Method::GET,
                &format!("v1/files/{file_id}/chunks/{index}"),
                Some(&mailbox.read_token),
            )
            .send()
            .await?;
        let response = Self::expect_success(response).await?;
        let expected_hash = response
            .headers()
            .get("x-content-sha256")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .ok_or(RelayError::ChunkIntegrity)?;
        if expected_size == 0 || expected_size > crate::FILE_CHUNK_BYTES {
            return Err(RelayError::InvalidChunkSize);
        }
        let mut response = response;
        let mut bytes = Vec::with_capacity(expected_size as usize);
        while let Some(part) = response.chunk().await? {
            if bytes.len() + part.len() > expected_size as usize {
                return Err(RelayError::ChunkIntegrity);
            }
            bytes.extend_from_slice(&part);
            if !keep_going(part.len()) {
                return Err(RelayError::Paused);
            }
        }
        if bytes.len() != expected_size as usize || hex_digest(&bytes) != expected_hash {
            return Err(RelayError::ChunkIntegrity);
        }
        Ok(bytes)
    }

    /// Uploads a local ciphertext file, skipping chunks already present at the relay.
    pub async fn upload_file_from_path(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
        path: impl AsRef<Path>,
    ) -> Result<usize, RelayError> {
        self.upload_with_progress(mailbox, file_id, path, |_| true)
            .await
    }

    pub async fn upload_with_progress(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
        path: impl AsRef<Path>,
        mut keep_going: impl FnMut(u64) -> bool,
    ) -> Result<usize, RelayError> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        validate_id(file_id)?;
        let path = path.as_ref();
        let mut file = tokio::fs::File::open(path).await?;
        let metadata = file.metadata().await?;
        let layout =
            ChunkLayout::for_size(metadata.len()).map_err(|_| RelayError::InvalidFileSize)?;
        let status = self.file_status(mailbox, file_id).await?;
        if status.deleted {
            return Err(RelayError::HttpStatus(404));
        }
        if status.total_size != layout.total_size || status.chunk_size != layout.chunk_size {
            return Err(RelayError::FileChanged);
        }
        let uploaded: HashMap<u32, UploadedChunk> = status
            .uploaded_chunks
            .into_iter()
            .map(|chunk| (chunk.index, chunk))
            .collect();
        let mut buffer = vec![0u8; layout.chunk_size as usize];
        let mut uploaded_now = 0usize;
        for index in 0..layout.chunk_count {
            let expected = layout
                .expected_chunk_bytes(index)
                .ok_or(RelayError::InvalidChunkSize)?;
            let offset = u64::from(index) * u64::from(layout.chunk_size);
            if !keep_going(offset) {
                return Err(RelayError::Paused);
            }
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            file.read_exact(&mut buffer[..expected as usize]).await?;
            let chunk = &buffer[..expected as usize];
            if let Some(existing) = uploaded.get(&index) {
                if existing.bytes != expected || existing.sha256 != hex_digest(chunk) {
                    return Err(RelayError::FileChanged);
                }
                continue;
            }
            self.upload_chunk(mailbox, file_id, index, chunk.to_vec(), expected)
                .await?;
            uploaded_now += 1;
        }
        if !keep_going(layout.total_size) {
            return Err(RelayError::Paused);
        }
        Ok(uploaded_now)
    }

    pub async fn complete_file(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
    ) -> Result<(), RelayError> {
        validate_id(file_id)?;
        let response = self
            .request(
                Method::POST,
                &format!("v1/files/{file_id}/complete"),
                Some(&mailbox.read_token),
            )
            .json(&serde_json::json!({}))
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    pub async fn delete_file(
        &self,
        mailbox: &DeviceMailbox,
        file_id: &str,
    ) -> Result<(), RelayError> {
        validate_id(file_id)?;
        let response = self
            .request(
                Method::DELETE,
                &format!("v1/files/{file_id}"),
                Some(&mailbox.write_token),
            )
            .send()
            .await?;
        Self::expect_success(response).await?;
        Ok(())
    }

    fn endpoint(&self, path: &str) -> Result<Url, RelayError> {
        self.base_url.join(path).map_err(|_| RelayError::InvalidUrl)
    }

    fn request(&self, method: Method, path: &str, token: Option<&str>) -> reqwest::RequestBuilder {
        let url = self.endpoint(path).expect("validated relative relay path");
        let request = self.http.request(method, url);
        match token {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn parse_success<T: DeserializeOwned>(response: Response) -> Result<T, RelayError> {
        let response = Self::expect_success(response).await?;
        response.json().await.map_err(RelayError::InvalidResponse)
    }

    async fn expect_success(response: Response) -> Result<Response, RelayError> {
        if response.status().is_success() {
            Ok(response)
        } else {
            Err(RelayError::HttpStatus(response.status().as_u16()))
        }
    }
}

fn validate_id(value: &str) -> Result<(), RelayError> {
    uuid::Uuid::parse_str(value)
        .map(|_| ())
        .map_err(|_| RelayError::InvalidIdentifier)
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut output = String::with_capacity(digest.len() * 2);
    for byte in digest {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CreatedMessage {
    pub message_id: String,
    pub sequence: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RelayMessage {
    pub message_id: String,
    pub sequence: i64,
    pub ciphertext_b64: String,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MessagePage {
    pub messages: Vec<RelayMessage>,
    pub next_cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CreatedFile {
    pub file_id: String,
    pub chunk_size: u32,
    pub chunk_count: u32,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UploadedChunk {
    pub index: u32,
    pub bytes: u32,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileRecipientStatus {
    pub mailbox_id: String,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileStatus {
    pub file_id: String,
    pub total_size: u64,
    pub chunk_size: u32,
    pub chunk_count: u32,
    pub expires_at: i64,
    pub deleted: bool,
    pub uploaded_chunks: Vec<UploadedChunk>,
    #[serde(default)]
    pub recipients: Option<Vec<FileRecipientStatus>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UploadChunkResult {
    pub index: u32,
    pub bytes: u32,
    pub sha256: String,
}
