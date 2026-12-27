use super::*;
use chacha20poly1305::{
    aead::stream::{DecryptorBE32, EncryptorBE32},
    KeyInit, XChaCha20Poly1305,
};
use std::{
    fs::{self, File},
    io::{Read, Write},
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"PCBACK01";
const BLOCK: usize = 1024 * 1024;
const INVALID: Error = Error::Input("备份密码错误、文件损坏或版本不支持");

fn cipher(password: &str, salt: &[u8]) -> Result<XChaCha20Poly1305> {
    if !(10..=256).contains(&password.chars().count()) {
        return Err(Error::Input("备份密码需要 10 至 256 个字符"));
    }
    let mut key = Zeroizing::new([0u8; 32]);
    argon2::Argon2::default()
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|_| INVALID)?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

fn allowed(name: &str) -> bool {
    if name == "private-chat.sqlite" {
        return true;
    }
    let Some((id, ext)) = name.split_once('.') else {
        return false;
    };
    Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id)
        && matches!(ext, "received" | "out" | "part" | "preview.jpg")
}

fn frame(out: &mut impl Write, bytes: &[u8]) -> Result<()> {
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)?;
    Ok(())
}
fn read_frame(input: &mut impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let size = u32::from_le_bytes(len) as usize;
    if size < 16 || size > limit + 16 {
        return Err(INVALID);
    }
    let mut data = vec![0; size];
    input.read_exact(&mut data)?;
    Ok(data)
}

impl Client {
    pub fn backup(
        &self,
        mut out: impl Write,
        password: &str,
        settings: &str,
        include_history: bool,
        include_files: bool,
    ) -> Result<()> {
        self.session()?;
        if settings.len() > 6 * BLOCK {
            return Err(Error::Input("本机偏好过大"));
        }
        let salt = rand::random::<[u8; 16]>();
        let nonce = rand::random::<[u8; 19]>();
        let mut enc = EncryptorBE32::from_aead(cipher(password, &salt)?, (&nonce).into());
        let temp = tempfile::tempdir_in(&self.dir)?;
        let dbfile = temp.path().join("private-chat.sqlite");
        let db = self.db()?;
        let transfers = self.transfers.lock().map_err(|_| Error::Interrupted)?;
        if !transfers.is_empty() {
            return Err(Error::Input("请先暂停文件传输"));
        }
        db.execute("VACUUM INTO ?1", [dbfile.to_str().ok_or(INVALID)?])?;
        drop(db);
        // Only edit the snapshot. Repack it so omitted content cannot survive in unused pages.
        let include_files = include_history && include_files;
        if !include_files {
            let copy = Connection::open(&dbfile)?;
            copy.execute_batch("PRAGMA secure_delete=ON;")?;
            if include_history {
                copy.execute_batch("
                    UPDATE files SET descriptor=CAST(json_remove(CAST(descriptor AS TEXT),'$.thumbnail') AS BLOB);
                    UPDATE files SET state='excluded', progress=0 WHERE state IN ('staged','received');
                    UPDATE messages SET state='excluded' WHERE file IN (SELECT id FROM files WHERE state='excluded') AND state='queued';
                    UPDATE files SET state='offered', progress=0 WHERE state IN ('partial','saved');
                ")?;
            } else {
                copy.execute_batch("DELETE FROM room_early; DELETE FROM room_rejoin; DELETE FROM room_future; DELETE FROM room_files; DELETE FROM room_sent; DELETE FROM messages; DELETE FROM files; DELETE FROM pending WHERE packet IS NOT NULL;")?;
            }
            copy.execute_batch("VACUUM;")?;
        }
        out.write_all(MAGIC)?;
        out.write_all(&salt)?;
        out.write_all(&nonce)?;
        frame(
            &mut out,
            &enc.encrypt_next(settings.as_bytes()).map_err(|_| INVALID)?,
        )?;
        let mut paths = vec![dbfile];
        if include_files {
            for entry in fs::read_dir(&self.dir)? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if entry.file_type()?.is_file() && name != "private-chat.sqlite" && allowed(&name) {
                    paths.push(entry.path());
                }
            }
        }
        let mut buf = Zeroizing::new(vec![0; BLOCK]);
        for path in paths {
            let mut file = File::open(&path)?;
            let mut left = file.metadata()?.len();
            let header =
                serde_json::to_vec(&(path.file_name().unwrap().to_str().ok_or(INVALID)?, left))?;
            frame(
                &mut out,
                &enc.encrypt_next(header.as_slice()).map_err(|_| INVALID)?,
            )?;
            while left > 0 {
                let n = left.min(BLOCK as u64) as usize;
                file.read_exact(&mut buf[..n])?;
                frame(&mut out, &enc.encrypt_next(&buf[..n]).map_err(|_| INVALID)?)?;
                left -= n as u64;
            }
        }
        frame(&mut out, &enc.encrypt_last(&[][..]).map_err(|_| INVALID)?)?;
        out.flush()?;
        Ok(())
    }

    pub(super) fn unpack(dir: &Path, mut input: impl Read, password: &str) -> Result<String> {
        let mut magic = [0; 8];
        input.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(INVALID);
        }
        let mut salt = [0; 16];
        let mut nonce = [0; 19];
        input.read_exact(&mut salt)?;
        input.read_exact(&mut nonce)?;
        let mut dec = DecryptorBE32::from_aead(cipher(password, &salt)?, (&nonce).into());
        let settings = String::from_utf8(
            dec.decrypt_next(read_frame(&mut input, 6 * BLOCK)?.as_slice())
                .map_err(|_| INVALID)?,
        )
        .map_err(|_| INVALID)?;
        loop {
            let record = read_frame(&mut input, 256)?;
            if record.len() == 16 {
                dec.decrypt_last(record.as_slice()).map_err(|_| INVALID)?;
                if input.read(&mut [0])? != 0 {
                    return Err(INVALID);
                }
                break;
            }
            let header = dec.decrypt_next(record.as_slice()).map_err(|_| INVALID)?;
            let (name, mut left): (String, u64) = serde_json::from_slice(&header)?;
            if !allowed(&name) {
                return Err(INVALID);
            }
            let mut file = File::create_new(dir.join(name))?;
            while left > 0 {
                let n = left.min(BLOCK as u64) as usize;
                let buf = Zeroizing::new(
                    dec.decrypt_next(read_frame(&mut input, n)?.as_slice())
                        .map_err(|_| INVALID)?,
                );
                if buf.len() != n {
                    return Err(INVALID);
                }
                file.write_all(&buf)?;
                left -= n as u64;
            }
            file.sync_all()?;
        }
        let db = Connection::open_with_flags(
            dir.join("private-chat.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        db.execute_batch("PRAGMA trusted_schema=OFF;")?;
        if db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))? != "ok"
            || db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 3
        {
            return Err(INVALID);
        }
        Ok(settings)
    }
}
