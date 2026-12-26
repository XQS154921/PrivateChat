//! Versioned, one-shot authenticated HPKE for a pair of pinned devices.
//! No ratchet or forward secrecy. The relay never distributes identity keys.
use crate::{ChunkLayout, FILE_CHUNK_BYTES, MAX_MESSAGE_BYTES};
use chacha20poly1305::{AeadInPlace, KeyInit, XChaCha20Poly1305};
use hpke::{
    aead::ChaCha20Poly1305, kdf::HkdfSha256, kem::X25519HkdfSha256 as Suite, Deserializable, Kem,
    OpModeR, OpModeS, Serializable,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use thiserror::Error;
use uuid::Uuid;
use zeroize::{ZeroizeOnDrop, Zeroizing};

const VERSION: &[u8] = b"PrivateChat/2/HPKE-Auth";
const HEADER_V2: usize = 3 + 16 + 32;
const HEADER_V3: usize = 3 + 16 + 32 + 32;
type Secret = <Suite as Kem>::PrivateKey;
type Public = <Suite as Kem>::PublicKey;

#[derive(Error, Debug)]
pub enum CryptoError {
    #[error("invalid device key or encrypted message")]
    Invalid,
    #[error("attachment size or name is invalid")]
    InvalidFile,
    #[error("file authentication failed")]
    Authentication,
    #[error("file could not be read or written")]
    Io(#[from] std::io::Error),
}
type Result<T> = std::result::Result<T, CryptoError>;

#[derive(Clone, Serialize, Deserialize, ZeroizeOnDrop)]
pub struct Identity([u8; 32]);

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Address {
    pub id: Uuid,
    pub public_key: [u8; 32],
}

impl Address {
    fn binding(self) -> [u8; 48] {
        let mut result = [0; 48];
        result[..16].copy_from_slice(self.id.as_bytes());
        result[16..].copy_from_slice(&self.public_key);
        result
    }
    pub fn safety_code(self, other: Self, origin: &str) -> String {
        let mut bindings = [self.binding(), other.binding()];
        bindings.sort_unstable();
        let digest = Sha256::new()
            .chain_update(b"PrivateChat/2/verify")
            .chain_update(bindings[0])
            .chain_update(bindings[1])
            .chain_update(origin.as_bytes())
            .finalize();
        digest[..16]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| format!("{:02X}{:02X}", p[0], p[1]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn context(sender: Address, receiver: Address, origin: &str) -> Vec<u8> {
    [
        VERSION,
        &sender.binding(),
        &receiver.binding(),
        origin.as_bytes(),
    ]
    .concat()
}

impl Identity {
    pub fn generate() -> Self {
        let (secret, _) = Suite::gen_keypair(&mut rand::rng());
        Self(secret.to_bytes().into())
    }
    fn key(&self) -> Secret {
        Secret::from_bytes(&self.0).expect("fixed width X25519 secret")
    }
    pub fn address(&self, id: Uuid) -> Address {
        Address {
            id,
            public_key: Suite::sk_to_pk(&self.key()).to_bytes().into(),
        }
    }
    pub fn seal(
        &self,
        own: Uuid,
        recipient: Address,
        origin: &str,
        plaintext: &[u8],
    ) -> Result<Vec<u8>> {
        if own == recipient.id
            || plaintext.is_empty()
            || plaintext.len() > MAX_MESSAGE_BYTES - HEADER_V3 - 16
        {
            return Err(CryptoError::Invalid);
        }
        let secret = self.key();
        let mode = OpModeS::Auth((secret.clone(), Suite::sk_to_pk(&secret)));
        let public = Public::from_bytes(&recipient.public_key).map_err(|_| CryptoError::Invalid)?;
        let info = context(self.address(own), recipient, origin);
        let (enc, body) = hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, Suite, _>(
            &mode,
            &public,
            &info,
            plaintext,
            b"PC2",
            &mut rand::rng(),
        )
        .map_err(|_| CryptoError::Invalid)?;
        let public = Suite::sk_to_pk(&secret).to_bytes();
        Ok([
            b"PC3".as_slice(),
            own.as_bytes(),
            public.as_slice(),
            enc.to_bytes().as_slice(),
            &body,
        ]
        .concat())
    }
    /// This untrusted routing hint only selects a locally pinned key for `open`.
    pub fn sender_hint(packet: &[u8]) -> Result<Uuid> {
        let header = if packet.starts_with(b"PC3") {
            HEADER_V3
        } else if packet.starts_with(b"PC2") {
            HEADER_V2
        } else {
            return Err(CryptoError::Invalid);
        };
        if !(header + 16..=MAX_MESSAGE_BYTES).contains(&packet.len()) {
            return Err(CryptoError::Invalid);
        }
        Uuid::from_slice(&packet[3..19]).map_err(|_| CryptoError::Invalid)
    }
    /// PC3 carries the sender's public key so an uncontacted recipient can
    /// decrypt and display a connection request. It remains untrusted until
    /// the user compares the safety code out of band.
    pub fn sender_public_hint(packet: &[u8]) -> Result<Option<[u8; 32]>> {
        Self::sender_hint(packet)?;
        if packet.starts_with(b"PC3") {
            Ok(Some(
                packet[19..51]
                    .try_into()
                    .map_err(|_| CryptoError::Invalid)?,
            ))
        } else {
            Ok(None)
        }
    }
    pub fn open(&self, own: Uuid, sender: Address, origin: &str, packet: &[u8]) -> Result<Vec<u8>> {
        if own == sender.id || Self::sender_hint(packet)? != sender.id {
            return Err(CryptoError::Invalid);
        }
        let public = Public::from_bytes(&sender.public_key).map_err(|_| CryptoError::Invalid)?;
        let (header, enc_start) = if packet.starts_with(b"PC3") {
            if packet.get(19..51) != Some(sender.public_key.as_slice()) {
                return Err(CryptoError::Invalid);
            }
            (HEADER_V3, 51)
        } else if packet.starts_with(b"PC2") {
            (HEADER_V2, 19)
        } else {
            return Err(CryptoError::Invalid);
        };
        let enc = <Suite as Kem>::EncappedKey::from_bytes(&packet[enc_start..header])
            .map_err(|_| CryptoError::Invalid)?;
        let info = context(sender, self.address(own), origin);
        hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, Suite>(
            &OpModeR::Auth(public),
            &self.key(),
            &enc,
            &info,
            &packet[header..],
            b"PC2",
        )
        .map_err(|_| CryptoError::Invalid)
    }
}

/// The key and detached tags travel ONLY in the authenticated HPKE message.
/// One fresh key per immutable spool, so even a 10 GiB input fits the relay limit.
#[derive(Clone, Serialize, Deserialize, ZeroizeOnDrop)]
pub struct Attachment {
    pub name: String,
    pub size: u64,
    pub image: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) thumbnail: Option<String>,
    key: [u8; 32],
    tags: Vec<[u8; 16]>,
    digest: [u8; 32],
}

impl Attachment {
    pub fn validate(&self) -> Result<ChunkLayout> {
        let layout = ChunkLayout::for_size(self.size).map_err(|_| CryptoError::InvalidFile)?;
        if self.tags.len() != layout.chunk_count as usize || !valid_name(&self.name) {
            return Err(CryptoError::InvalidFile);
        }
        Ok(layout)
    }
    pub fn stage(
        mut source: impl Read,
        mut output: impl Write,
        name: String,
        size: u64,
        image: bool,
    ) -> Result<Self> {
        let layout = ChunkLayout::for_size(size).map_err(|_| CryptoError::InvalidFile)?;
        if !valid_name(&name) {
            return Err(CryptoError::InvalidFile);
        }
        let mut item = Self {
            name,
            size,
            image,
            thumbnail: None,
            key: rand::random(),
            tags: vec![],
            digest: [0; 32],
        };
        let cipher = XChaCha20Poly1305::new((&item.key).into());
        let mut digest = Sha256::new();
        let mut buf = Zeroizing::new(vec![0; size.min(FILE_CHUNK_BYTES.into()) as usize]);
        for i in 0..layout.chunk_count {
            let chunk = &mut buf[..layout.expected_chunk_bytes(i).unwrap() as usize];
            source.read_exact(chunk)?;
            digest.update(&*chunk);
            let tag = cipher
                .encrypt_in_place_detached(&nonce(i).into(), &size.to_be_bytes(), chunk)
                .map_err(|_| CryptoError::Authentication)?;
            output.write_all(chunk)?;
            item.tags.push(tag.into());
        }
        if source.read(&mut [0])? != 0 {
            return Err(CryptoError::InvalidFile);
        }
        output.flush()?;
        item.digest = digest.finalize().into();
        Ok(item)
    }
    pub fn open_chunk(&self, index: u32, bytes: &mut [u8]) -> Result<()> {
        let expected = self
            .validate()?
            .expected_chunk_bytes(index)
            .ok_or(CryptoError::InvalidFile)?;
        if bytes.len() != expected as usize {
            return Err(CryptoError::InvalidFile);
        }
        XChaCha20Poly1305::new((&self.key).into())
            .decrypt_in_place_detached(
                &nonce(index).into(),
                &self.size.to_be_bytes(),
                bytes,
                (&self.tags[index as usize]).into(),
            )
            .map_err(|_| CryptoError::Authentication)
    }
    pub(crate) fn verify_plaintext(&self, mut input: impl Read) -> Result<bool> {
        let mut digest = Sha256::new();
        let mut buf = Zeroizing::new(vec![0u8; 256 * 1024]);
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            digest.update(&buf[..n]);
        }
        Ok(<[u8; 32]>::from(digest.finalize()) == self.digest)
    }
    /// Write to a temporary file and publish only after this returns success.
    pub fn restore(&self, mut source: impl Read, mut output: impl Write) -> Result<()> {
        let layout = self.validate()?;
        let mut digest = Sha256::new();
        let mut buffer = Zeroizing::new(vec![0; self.size.min(FILE_CHUNK_BYTES.into()) as usize]);
        for i in 0..layout.chunk_count {
            let chunk = &mut buffer[..layout.expected_chunk_bytes(i).unwrap() as usize];
            source.read_exact(chunk)?;
            self.open_chunk(i, chunk)?;
            digest.update(&*chunk);
            output.write_all(chunk)?;
        }
        if source.read(&mut [0])? != 0 || <[u8; 32]>::from(digest.finalize()) != self.digest {
            return Err(CryptoError::Authentication);
        }
        output.flush()?;
        Ok(())
    }
}
fn nonce(index: u32) -> [u8; 24] {
    let mut nonce = [0; 24];
    nonce[20..].copy_from_slice(&index.to_be_bytes());
    nonce
}
fn valid_name(name: &str) -> bool {
    !name.trim_matches([' ', '.']).is_empty()
        && name.len() <= 240
        && !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authenticated_packet_rejects_wrong_contact_context_and_tampering() {
        let a = Identity::generate();
        let b = Identity::generate();
        let c = Identity::generate();
        let alice = a.address(Uuid::new_v4());
        let bob = b.address(Uuid::new_v4());
        let text = b"plain secret message for one recipient";
        let mut wire = a.seal(alice.id, bob, "relay", text).unwrap();
        assert!(!wire.windows(text.len()).any(|s| s == text));
        assert_eq!(
            alice.safety_code(bob, "relay"),
            bob.safety_code(alice, "relay")
        );
        assert_ne!(
            alice.safety_code(bob, "relay"),
            alice.safety_code(c.address(bob.id), "relay")
        );
        assert_eq!(b.open(bob.id, alice, "relay", &wire).unwrap(), text);
        let hinted = Address {
            id: Identity::sender_hint(&wire).unwrap(),
            public_key: Identity::sender_public_hint(&wire).unwrap().unwrap(),
        };
        assert_eq!(b.open(bob.id, hinted, "relay", &wire).unwrap(), text);
        assert!(c.open(bob.id, alice, "relay", &wire).is_err());
        assert!(b.open(bob.id, c.address(alice.id), "relay", &wire).is_err());
        assert!(b.open(bob.id, alice, "different", &wire).is_err());
        *wire.last_mut().unwrap() ^= 1;
        assert!(b.open(bob.id, alice, "relay", &wire).is_err());
        assert!(a
            .seal(
                alice.id,
                Address {
                    id: bob.id,
                    public_key: [0; 32]
                },
                "relay",
                text
            )
            .is_err());
    }
    #[test]
    fn attachments_are_authenticated_and_bounded() {
        let mut spool = Vec::new();
        let bytes = b"private attachment";
        let item = Attachment::stage(
            &bytes[..],
            &mut spool,
            "doc.bin".into(),
            bytes.len() as u64,
            false,
        )
        .unwrap();
        assert_ne!(spool, bytes);
        let mut plain = Vec::new();
        item.restore(spool.as_slice(), &mut plain).unwrap();
        assert_eq!(plain, bytes);
        spool[0] ^= 1;
        assert!(item.restore(spool.as_slice(), Vec::new()).is_err());
        assert!(Attachment::stage(&bytes[..], Vec::new(), "../x".into(), 1, false).is_err());
        let mut item = item;
        item.size = crate::MAX_FILE_BYTES;
        item.tags = vec![[255; 16]; 1280];
        assert!(item.validate().is_ok());
        assert!(serde_json::to_vec(&item).unwrap().len() < MAX_MESSAGE_BYTES - 1024);
    }
}
