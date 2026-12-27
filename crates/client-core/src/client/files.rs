use super::{messages::Content, *};
use crate::{crypto::Attachment, FILE_CHUNK_BYTES};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::{stream, StreamExt};
use std::{
    fs::{self, File},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

#[derive(Serialize)]
pub struct FileView {
    pub id: String,
    pub size: u64,
    pub image: bool,
    pub thumbnail: bool,
    pub state: String,
    pub progress: u64,
    pub active: bool,
    pub recipients: usize,
}
pub struct SavedFile {
    pub name: String,
    pub path: PathBuf,
    pub image: bool,
    pub size: u64,
}
struct Transfer {
    id: String,
    remote: Option<String>,
    outgoing: bool,
    descriptor: Attachment,
    state: String,
    progress: u64,
    expires: i64,
}
#[derive(Default)]
pub(super) struct TransferStatus {
    paused: AtomicBool,
    // Network bytes are transient. Only authenticated, synced chunks advance SQLite.
    received: AtomicU64,
}
struct Running<'a> {
    client: &'a Client,
    id: String,
    status: Arc<TransferStatus>,
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.client.transfers.lock() {
            map.remove(&self.id);
        }
    }
}
impl Client {
    fn lock_transfer(&self, id: &str) -> Result<Running<'_>> {
        let mut map = self.transfers.lock().map_err(|_| Error::Interrupted)?;
        if map.contains_key(id) {
            return Err(Error::Input("任务进行中，请先暂停"));
        }
        let status = Arc::new(TransferStatus::default());
        map.insert(id.to_owned(), status.clone());
        Ok(Running {
            client: self,
            id: id.to_owned(),
            status,
        })
    }
    pub fn pause(&self, id: &str) -> Result<()> {
        if let Some(flag) = self
            .transfers
            .lock()
            .map_err(|_| Error::Interrupted)?
            .get(id)
        {
            flag.paused.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
    fn transfer(db: &Connection, id: &str) -> Result<Transfer> {
        let (remote, outgoing, raw, state, progress, expires) = db.query_row(
            "SELECT remote,outgoing,descriptor,state,progress,expires FROM files WHERE id=?",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )?;
        Ok(Transfer {
            id: id.to_owned(),
            remote,
            outgoing,
            descriptor: serde_json::from_slice(&raw)?,
            state,
            progress,
            expires,
        })
    }
    pub(super) fn file_view(&self, db: &Connection, id: String) -> Result<FileView> {
        let task = Self::transfer(db, &id)?;
        let live = self
            .transfers
            .lock()
            .map_err(|_| Error::Interrupted)?
            .get(&id)
            .map(|status| status.received.load(Ordering::Relaxed));
        let recipients =
            db.query_row("SELECT coalesce((SELECT recipients FROM room_files WHERE file=?1),COUNT(*)) FROM messages WHERE file=?1", [&id], |r| {
                r.get(0)
            })?;
        let state = if task.outgoing && task.state == "staged" && task.expires <= now() {
            "expired".to_owned()
        } else {
            task.state
        };
        Ok(FileView {
            id,
            size: task.descriptor.size,
            image: task.descriptor.image,
            thumbnail: task.descriptor.image
                && task.descriptor.thumbnail.is_some()
                && matches!(state.as_str(), "offered" | "partial"),
            state,
            progress: task
                .progress
                .max(live.unwrap_or_default())
                .min(task.descriptor.size),
            active: live.is_some(),
            recipients,
        })
    }
    pub(super) fn path(&self, id: &str, ext: &str) -> PathBuf {
        self.dir.join(format!("{id}.{ext}"))
    }
    /// Only accept open native file handles. Never resolve a WebView- or peer-supplied path.
    pub fn stage(
        &self,
        peers: &[String],
        source: impl std::io::Read,
        size: u64,
        name: String,
        image: bool,
    ) -> Result<String> {
        self.stage_with_thumbnail(peers, source, size, name, image, None)
    }

    pub fn stage_with_thumbnail(
        &self,
        peers: &[String],
        source: impl std::io::Read,
        size: u64,
        name: String,
        image: bool,
        thumbnail: Option<&[u8]>,
    ) -> Result<String> {
        let group = peers.iter().any(|p| p.starts_with("group:"));
        if group && peers.len() != 1 {
            return Err(RelayError::InvalidRecipients.into());
        }
        let unique: std::collections::HashSet<_> = peers.iter().collect();
        if unique.len() != peers.len() || !(1..=1000).contains(&peers.len()) {
            return Err(RelayError::InvalidRecipients.into());
        }
        let staged_for = {
            let db = self.db()?;
            if group {
                self.room_targets(&db, &peers[0])?
            } else {
                for peer in peers {
                    Self::address(&db, peer)?;
                }
                Vec::new()
            }
        };
        let id = Uuid::new_v4().to_string();
        let path = self.path(&id, "out");
        let spool = File::create_new(&path)?;
        let result = (|| -> Result<()> {
            let mut desc = Attachment::stage(source, &spool, name, size, image)?;
            desc.thumbnail = thumbnail
                .filter(|data| image && data.len() <= 12 * 1024)
                .map(|data| STANDARD.encode(data));
            spool.sync_all()?;
            let mut db = self.db()?;
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO files(id,outgoing,descriptor,state,expires) VALUES(?,1,?,'staged',?)",
                params![id, serde_json::to_vec(&desc)?, now() + 7 * 86400],
            )?;
            for peer in peers {
                if group {
                    if self.room_targets(&tx, peer)? != staged_for {
                        return Err(Error::Input("加密期间群成员发生变更，请确认名单后重新发送"));
                    }
                    let count = staged_for.len();
                    tx.execute(
                        "INSERT INTO room_files(file,recipients) VALUES(?,?)",
                        params![id, count],
                    )?;
                } else {
                    Self::address(&tx, peer)?;
                }
                tx.execute("INSERT INTO messages(peer,mid,mine,body,at,state,file,expires) VALUES(?,?,1,?,?,'queued',?,?)",params![peer,Uuid::new_v4().to_string(),desc.name,now(),id,now()+7*86400])?;
            }
            tx.commit()?;
            Ok(())
        })();
        drop(spool);
        if result.is_err() {
            let _ = fs::remove_file(path);
        }
        result.map(|_| id)
    }
    fn update_file(&self, id: &str, state: &str, progress: u64) -> Result<()> {
        let changed=self.db()?.execute(
            "UPDATE files SET state=?1,progress=?2 WHERE id=?3 AND (?1<>'staged' OR state='staged')",
            params![state, progress, id],
        )?;
        if changed == 0 {
            return Err(Error::Input("传输已取消"));
        }
        Ok(())
    }
    pub async fn run_transfer(&self, id: &str) -> Result<()> {
        let running = self.lock_transfer(id)?;
        let _slot = self.slots.acquire().await.map_err(|_| Error::Interrupted)?;
        let task = {
            let db = self.db()?;
            Self::transfer(&db, id)?
        };
        if task.outgoing && task.state == "staged" && task.remote.is_none() && task.expires <= now()
        {
            self.update_file(id, "expired", task.progress)?;
            return Err(Error::Input("文件未送达且已超过 7 天，请重新发送"));
        }
        if running.status.paused.load(Ordering::Relaxed) {
            return Ok(());
        }
        let result = match (task.outgoing, task.state.as_str()) {
            (true, "staged") => self.upload(&task, &running.status.paused).await,
            (false, "offered" | "partial" | "saved") => self.download(&task, &running.status).await,
            _ => return Err(Error::Input("此文件任务已结束")),
        };
        match result {
            Err(Error::Network(RelayError::Paused)) => Ok(()),
            Err(Error::Network(RelayError::HttpStatus(404)))
                if !task.outgoing && task.state == "saved" =>
            {
                self.update_file(id, "received", task.descriptor.size)
            }
            Err(Error::Network(RelayError::HttpStatus(404))) if !task.outgoing => {
                self.update_file(id, "gone", 0)?;
                let _ = fs::remove_file(self.path(id, "part"));
                Err(Error::Input("文件已被撤销或已过期"))
            }
            Err(Error::Network(RelayError::HttpStatus(404)))
                if task.outgoing && task.state == "staged" =>
            {
                self.update_file(id, "gone", task.progress)?;
                let _ = fs::remove_file(self.path(id, "out"));
                Err(Error::Input("中继文件已删除或过期，请重新选择文件发送"))
            }
            other => other,
        }
    }
    async fn upload(&self, task: &Transfer, paused: &AtomicBool) -> Result<()> {
        let me = self.session()?;
        let id = &task.id;
        let targets = {
            let db = self.db()?;
            let mut stmt = db.prepare(
                "SELECT peer,mid FROM messages WHERE file=? AND state='queued' ORDER BY seq",
            )?;
            let rows = stmt.query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if targets.is_empty() {
            return Err(Error::Input("群成员已变更或附件已取消，请重新发送"));
        }
        let remote = if let Some(remote) = &task.remote {
            remote.clone()
        } else {
            let peers = if targets[0].0.starts_with("group:") {
                if !self.owns_room(&targets[0].0)? {
                    self.sync_before_group_send().await?;
                }
                let db = self.db()?;
                if !db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM messages WHERE file=? AND state='queued')",
                    [id],
                    |r| r.get::<_, bool>(0),
                )? {
                    return Err(Error::Input("群名单已变化，请重新发送"));
                }
                self.room_targets(&db, &targets[0].0)?
            } else {
                targets.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>()
            };
            let remote = me
                .relay
                .create_file(&me.account.mailbox, task.descriptor.size, &peers)
                .await?
                .file_id;
            Uuid::parse_str(&remote).map_err(|_| RelayError::InvalidIdentifier)?;
            self.db()?
                .execute("UPDATE files SET remote=? WHERE id=?", params![remote, id])?;
            remote
        };
        let path = self.path(id, "out");
        if task.progress < task.descriptor.size {
            me.relay
                .upload_with_progress(&me.account.mailbox, &remote, &path, |sent| {
                    self.update_file(id, "staged", sent).is_ok() && !paused.load(Ordering::Relaxed)
                })
                .await?;
        }
        let remote = Uuid::parse_str(&remote).map_err(|_| RelayError::InvalidIdentifier)?;
        for (peer, mid) in targets {
            if paused.load(Ordering::Relaxed) {
                return Ok(());
            }
            if peer.starts_with("group:") {
                self.deliver_room_file(&peer, &mid, remote, task.descriptor.clone())
                    .await?;
                continue;
            }
            self.dispatch(
                &peer,
                &mid,
                Content::File {
                    remote,
                    descriptor: task.descriptor.clone(),
                },
            )
            .await?;
        }
        self.update_file(id, "sent", task.descriptor.size)?;
        let _ = fs::remove_file(path);
        Ok(())
    }
    async fn download(&self, task: &Transfer, status: &TransferStatus) -> Result<()> {
        let me = self.session()?;
        let id = &task.id;
        let remote = task.remote.as_ref().ok_or(Error::Interrupted)?;
        let desc = &task.descriptor;
        let part = self.path(id, "part");
        let saved = self.path(id, "received");
        if task.state != "saved" && !saved.exists() {
            let layout = desc.validate()?;
            let mut target = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&part)
                .await?;
            let durable = task
                .progress
                .min(target.metadata().await?.len())
                .min(desc.size);
            let chunk = u64::from(FILE_CHUNK_BYTES);
            let offset = if durable == desc.size {
                layout.chunk_count
            } else {
                (durable / chunk) as u32
            };
            let start = (u64::from(offset) * chunk).min(desc.size);
            if start != task.progress {
                self.update_file(id, "partial", start)?;
            }
            status.received.store(start, Ordering::Relaxed);
            target.seek(std::io::SeekFrom::Start(start)).await?;
            // Overlap two requests, but commit in order so a restart always sees a
            // contiguous verified prefix. Dropping the stream cancels prefetch.
            let mut chunks = stream::iter(offset..layout.chunk_count)
                .map(|i| async move {
                    if status.paused.load(Ordering::Relaxed) {
                        return Err(Error::Network(RelayError::Paused));
                    }
                    let size = layout.expected_chunk_bytes(i).ok_or(Error::Interrupted)?;
                    let bytes = me
                        .relay
                        .download_with_progress(&me.account.mailbox, remote, i, size, |n| {
                            status.received.fetch_add(n as u64, Ordering::Relaxed);
                            !status.paused.load(Ordering::Relaxed)
                        })
                        .await?;
                    Ok((i, size, bytes))
                })
                .buffered(2);
            while let Some(result) = chunks.next().await {
                let (i, size, mut bytes) = result?;
                if status.paused.load(Ordering::Relaxed) {
                    return Ok(());
                }
                desc.open_chunk(i, &mut bytes)?;
                target.write_all(&bytes).await?;
                target.sync_data().await?;
                self.update_file(
                    id,
                    "partial",
                    u64::from(i) * u64::from(FILE_CHUNK_BYTES) + u64::from(size),
                )?;
            }
            target.set_len(desc.size).await?;
            target.sync_all().await?;
            drop(target);
            let input = File::open(&part)?;
            let check = desc.clone();
            if !tokio::task::spawn_blocking(move || check.verify_plaintext(input))
                .await
                .map_err(|_| Error::Interrupted)??
            {
                self.update_file(id, "offered", 0)?;
                let _ = fs::remove_file(&part);
                return Err(Error::Input("文件完整性校验失败，请重新接收"));
            }
            fs::rename(&part, &saved)?;
            #[cfg(unix)]
            File::open(&self.dir)?.sync_all()?;
        }
        if fs::metadata(&saved)?.len() != desc.size {
            return Err(Error::Input("本地附件不完整"));
        }
        self.update_file(id, "saved", desc.size)?;
        match me.relay.complete_file(&me.account.mailbox, remote).await {
            Ok(()) | Err(RelayError::HttpStatus(404)) => {
                self.update_file(id, "received", desc.size)
            }
            Err(e) => Err(e.into()),
        }
    }
    pub fn incoming_thumbnail(&self, id: &str) -> Result<Option<Vec<u8>>> {
        let db = self.db()?;
        let task = Self::transfer(&db, id)?;
        if task.outgoing
            || !task.descriptor.image
            || !matches!(task.state.as_str(), "offered" | "partial")
        {
            return Ok(None);
        }
        Ok(task
            .descriptor
            .thumbnail
            .as_ref()
            .filter(|s| s.len() <= 16384)
            .and_then(|s| STANDARD.decode(s).ok()))
    }

    pub fn outgoing_preview(&self, id: &str) -> Result<PathBuf> {
        let id = Uuid::parse_str(id)
            .map_err(|_| Error::Input("图片 ID 无效"))?
            .to_string();
        let db = self.db()?;
        let task = Self::transfer(&db, &id)?;
        if !task.outgoing || !task.descriptor.image || task.state == "revoked" {
            return Err(Error::Input("本机没有这张图片的预览"));
        }
        Ok(self.path(&id, "preview.jpg"))
    }
    pub fn saved_file(&self, id: &str) -> Result<SavedFile> {
        let db = self.db()?;
        let task = Self::transfer(&db, id)?;
        if task.outgoing || !matches!(task.state.as_str(), "received" | "saved") {
            return Err(Error::Input("请先完整接收文件"));
        }
        Ok(SavedFile {
            name: task.descriptor.name.clone(),
            path: self.path(id, "received"),
            size: task.descriptor.size,
            image: task.descriptor.image,
        })
    }
    pub async fn revoke(&self, id: &str) -> Result<()> {
        let _running = self.lock_transfer(id)?;
        let task = {
            let db = self.db()?;
            Self::transfer(&db, id)?
        };
        if !task.outgoing {
            return Err(Error::Input("仅发送人可以撤销文件"));
        }
        if let Some(remote) = task.remote {
            let me = self.session()?;
            match me.relay.delete_file(&me.account.mailbox, &remote).await {
                Ok(()) | Err(RelayError::HttpStatus(404)) => (),
                Err(e) => return Err(e.into()),
            }
        }
        self.update_file(id, "revoked", 0)?;
        let _ = fs::remove_file(self.path(id, "preview.jpg"));
        let _ = fs::remove_file(self.path(id, "out"));
        Ok(())
    }
}
