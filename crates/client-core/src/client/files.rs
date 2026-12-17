use super::{messages::Content, *};
use crate::{crypto::Attachment, FILE_CHUNK_BYTES};
use std::{
    fs::{self, File},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

#[derive(Serialize)]
pub struct FileView {
    pub id: String,
    pub size: u64,
    pub image: bool,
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
struct Running<'a> {
    client: &'a Client,
    id: String,
    paused: Arc<AtomicBool>,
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
        let paused = Arc::new(AtomicBool::new(false));
        map.insert(id.to_owned(), paused.clone());
        Ok(Running {
            client: self,
            id: id.to_owned(),
            paused,
        })
    }
    pub fn pause(&self, id: &str) -> Result<()> {
        if let Some(flag) = self
            .transfers
            .lock()
            .map_err(|_| Error::Interrupted)?
            .get(id)
        {
            flag.store(true, Ordering::Relaxed);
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
        let active = self
            .transfers
            .lock()
            .map_err(|_| Error::Interrupted)?
            .contains_key(&id);
        let recipients =
            db.query_row("SELECT COUNT(*) FROM messages WHERE file=?", [&id], |r| {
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
            state,
            progress: task.progress,
            active,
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
        let unique: std::collections::HashSet<_> = peers.iter().collect();
        if unique.len() != peers.len() || !(1..=1000).contains(&peers.len()) {
            return Err(RelayError::InvalidRecipients.into());
        }
        {
            let db = self.db()?;
            for peer in peers {
                Self::address(&db, peer, true)?;
            }
        }
        let id = Uuid::new_v4().to_string();
        let path = self.path(&id, "out");
        let spool = File::create_new(&path)?;
        let result = (|| -> Result<()> {
            let desc = Attachment::stage(source, &spool, name, size, image)?;
            spool.sync_all()?;
            let mut db = self.db()?;
            let tx = db.transaction()?;
            tx.execute(
                "INSERT INTO files(id,outgoing,descriptor,state,expires) VALUES(?,1,?,'staged',?)",
                params![id, serde_json::to_vec(&desc)?, now() + 7 * 86400],
            )?;
            for peer in peers {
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
        self.db()?.execute(
            "UPDATE files SET state=?,progress=? WHERE id=?",
            params![state, progress, id],
        )?;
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
        if running.paused.load(Ordering::Relaxed) {
            return Ok(());
        }
        let result = match (task.outgoing, task.state.as_str()) {
            (true, "staged") => self.upload(&task, &running.paused).await,
            (false, "offered" | "partial" | "saved") => self.download(&task, &running.paused).await,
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
        let remote = if let Some(remote) = &task.remote {
            remote.clone()
        } else {
            let peers = targets.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>();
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
    async fn download(&self, task: &Transfer, paused: &AtomicBool) -> Result<()> {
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
            let offset =
                task.progress.min(target.metadata().await?.len()) / u64::from(FILE_CHUNK_BYTES);
            target
                .seek(std::io::SeekFrom::Start(
                    offset * u64::from(FILE_CHUNK_BYTES),
                ))
                .await?;
            for i in offset as u32..layout.chunk_count {
                if paused.load(Ordering::Relaxed) {
                    return Ok(());
                }
                let size = layout.expected_chunk_bytes(i).ok_or(Error::Interrupted)?;
                let mut bytes = me
                    .relay
                    .download_chunk(&me.account.mailbox, remote, i, size)
                    .await?;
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
