//! Shared Windows/Android device encryption, attachment framing and HTTP transport.

pub mod crypto;
mod relay;

pub use relay::{
    CreatedFile, FileRecipientStatus, FileStatus, MessagePage, RelayClient, RelayError,
    RelayMessage, UploadChunkResult,
};

use serde::{Deserialize, Serialize};
use std::fmt;

pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024 * 1024;
pub const FILE_CHUNK_BYTES: u32 = 8 * 1024 * 1024;
pub const MAX_GROUP_DEVICE_MEMBERS: u16 = 1_000;
pub const GROUP_MEMBER_LIMITS: [u16; 6] = [5, 10, 50, 100, 500, 1_000];
pub const MAX_MESSAGE_BYTES: usize = 256 * 1024;

pub fn is_supported_group_limit(limit: u16) -> bool {
    GROUP_MEMBER_LIMITS.contains(&limit)
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceMailbox {
    pub mailbox_id: String,
    pub read_token: String,
    pub write_token: String,
}

impl fmt::Debug for DeviceMailbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceMailbox")
            .field("mailbox_id", &self.mailbox_id)
            .field("read_token", &"[REDACTED]")
            .field("write_token", &"[REDACTED]")
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkLayout {
    pub total_size: u64,
    pub chunk_size: u32,
    pub chunk_count: u32,
}

impl ChunkLayout {
    pub fn for_size(total_size: u64) -> Result<Self, &'static str> {
        if total_size == 0 {
            return Err("file must not be empty");
        }
        if total_size > MAX_FILE_BYTES {
            return Err("file exceeds the 10 GiB limit");
        }
        let size = u64::from(FILE_CHUNK_BYTES);
        let count = total_size.div_ceil(size);
        Ok(Self {
            total_size,
            chunk_size: FILE_CHUNK_BYTES,
            chunk_count: count as u32,
        })
    }

    pub fn expected_chunk_bytes(self, index: u32) -> Option<u32> {
        if index >= self.chunk_count {
            return None;
        }
        let start = u64::from(index) * u64::from(self.chunk_size);
        Some((self.total_size - start).min(u64::from(self.chunk_size)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_layout_handles_last_partial_chunk_and_limits() {
        let layout = ChunkLayout::for_size(u64::from(FILE_CHUNK_BYTES) + 7).unwrap();
        assert_eq!(layout.chunk_count, 2);
        assert_eq!(layout.expected_chunk_bytes(0), Some(FILE_CHUNK_BYTES));
        assert_eq!(layout.expected_chunk_bytes(1), Some(7));
        assert_eq!(layout.expected_chunk_bytes(2), None);
        assert!(ChunkLayout::for_size(0).is_err());
        assert!(ChunkLayout::for_size(MAX_FILE_BYTES + 1).is_err());
    }

    #[test]
    fn group_limit_choices_match_the_product_requirements() {
        assert_eq!(GROUP_MEMBER_LIMITS, [5, 10, 50, 100, 500, 1_000]);
        assert!(is_supported_group_limit(1_000));
        assert!(!is_supported_group_limit(20));
    }

    #[test]
    fn mailbox_debug_redacts_bearer_secrets() {
        let mailbox = DeviceMailbox {
            mailbox_id: "mailbox".into(),
            read_token: "secret-read".into(),
            write_token: "secret-write".into(),
        };
        let rendered = format!("{mailbox:?}");
        assert!(!rendered.contains("secret-read"));
        assert!(!rendered.contains("secret-write"));
    }
}

pub mod client;
