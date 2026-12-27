use super::*;
use crate::crypto::Attachment;

#[derive(Serialize)]
pub struct Message {
    pub author: Option<String>,
    pub seq: i64,
    pub mine: bool,
    pub body: String,
    pub at: i64,
    pub state: String,
    pub file: Option<FileView>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPage {
    pub messages: Vec<Message>,
    pub has_older: bool,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Envelope {
    pub(super) mid: Uuid,
    pub(super) content: Content,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) look: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub(super) enum Content {
    Text(String),
    GroupInvite(super::groups::Room),
    RoomText {
        group: String,
        revision: u64,
        text: String,
    },
    GroupFile {
        group: String,
        revision: u64,
        remote: Uuid,
        descriptor: Attachment,
    },
    GroupRoster {
        group: String,
        room: super::groups::Room,
    },
    GroupRemoved {
        group: String,
        revision: u64,
    },
    GroupPropose {
        group: String,
        ids: Vec<Uuid>,
    },
    GroupText {
        group: String,
        text: String,
    },
    Recall,
    ContactRequest {
        display_name: String,
    },
    File {
        remote: Uuid,
        descriptor: Attachment,
    },
}
const MAX_TEXT: usize = 32 * 1024;
pub(super) fn good_text(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= MAX_TEXT
}

impl Client {
    pub fn history(&self, peer: &str, before: Option<i64>) -> Result<Vec<Message>> {
        Ok(self.history_page(peer, before, None)?.messages)
    }

    pub fn history_page(
        &self,
        peer: &str,
        before: Option<i64>,
        from: Option<i64>,
    ) -> Result<HistoryPage> {
        self.query_history(peer, before, from, "", false)
    }

    pub fn search_history(
        &self,
        peer: &str,
        before: Option<i64>,
        query: &str,
        files_only: bool,
    ) -> Result<HistoryPage> {
        if query.len() > 1024 {
            return Err(Error::Input("搜索词过长"));
        }
        self.query_history(peer, before, None, query.trim(), files_only)
    }

    fn query_history(
        &self,
        peer: &str,
        before: Option<i64>,
        from: Option<i64>,
        query: &str,
        files_only: bool,
    ) -> Result<HistoryPage> {
        const PAGE_SIZE: usize = 60;
        let db = self.db()?;
        // A refresh includes the loaded range and every newer row, even after a large batch.
        let limit = if from.is_some() {
            -1
        } else {
            (PAGE_SIZE + 1) as i64
        };
        let mut stmt = db.prepare(
            "SELECT seq,mine,body,at,state,file,expires FROM messages
            WHERE peer=? AND state<>'hidden' AND seq<? AND seq>=? AND (NOT ? OR file IS NOT NULL)
            AND (?5='' OR instr(lower(body),lower(?5))>0) ORDER BY seq DESC LIMIT ?6",
        )?;
        let mut rows = stmt.query(params![
            peer,
            before.unwrap_or(i64::MAX),
            from.unwrap_or(i64::MIN),
            files_only,
            query,
            limit,
        ])?;
        let mut messages = Vec::new();
        let mut has_older = false;
        while let Some(row) = rows.next()? {
            if from.is_none() && messages.len() == PAGE_SIZE {
                has_older = true;
                break;
            }
            let id: Option<String> = row.get(5)?;
            messages.push(Message {
                author: if peer.starts_with("group:") && id.is_some() {
                    db.query_row("SELECT author FROM room_files WHERE file=?", [&id], |r| {
                        r.get(0)
                    })
                    .optional()?
                    .flatten()
                } else {
                    None
                },
                seq: row.get(0)?,
                mine: row.get(1)?,
                body: row.get(2)?,
                at: row.get(3)?,
                state: {
                    let state: String = row.get(4)?;
                    if state == "queued" && row.get::<_, i64>(6)? <= now() {
                        "expired".into()
                    } else {
                        state
                    }
                },
                file: id.map(|id| self.file_view(&db, id)).transpose()?,
            });
        }
        if let Some(from) = from {
            has_older = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE peer=? AND state<>'hidden' AND seq<?)",
                params![peer, from.min(before.unwrap_or(i64::MAX))],
                |row| row.get(0),
            )?;
        }
        messages.reverse();
        Ok(HistoryPage {
            messages,
            has_older,
        })
    }

    // Local preferences are deliberately excluded from portable chat backups.
    pub fn notification_options(
        &self,
        enabled: Option<bool>,
        lockscreen: Option<bool>,
    ) -> Result<(bool, bool)> {
        let flag = |name: &str, value: Option<bool>| -> Result<bool> {
            let path = self.dir.join(name);
            match value {
                Some(false) => std::fs::write(&path, [])?,
                Some(true) if path.try_exists()? => std::fs::remove_file(&path)?,
                _ => (),
            }
            Ok(!path.try_exists()?)
        };
        Ok((
            flag("hide-preview", enabled)?,
            flag("hide-lock-preview", lockscreen)?,
        ))
    }

    pub fn notification_preview(&self, seq: i64) -> Result<Option<(String, String, bool)>> {
        let (enabled, public) = self.notification_options(None, None)?;
        if !enabled {
            return Ok(None);
        }
        let db = self.db()?;
        let item:Option<(String,String,String,Option<String>)>=db.query_row(
            "SELECT c.label,m.peer,substr(m.body,1,400),m.file FROM messages m JOIN contacts c ON c.peer=m.peer
             WHERE m.seq=? AND m.mine=0 AND m.unread=1 AND m.state='received' AND c.removed=0",
            [seq],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))
        ).optional()?;
        let Some((title, peer, body, file)) = item else {
            return Ok(None);
        };
        let text = if let Some(id) = file {
            let author: Option<String> = db
                .query_row("SELECT author FROM room_files WHERE file=?", [&id], |r| {
                    r.get(0)
                })
                .optional()?
                .flatten();
            let prefix = author
                .map(|a| format!("{}：", a.rsplit_once(" · ").map_or(a.as_str(), |(n, _)| n)))
                .unwrap_or_default();
            if self.file_view(&db, id)?.image {
                format!("{prefix}[图片]")
            } else {
                format!("{prefix}[文件] {body}")
            }
        } else if peer.starts_with("group:") {
            if let Some((sender, text)) = body.split_once('\n') {
                let label = sender.rsplit_once(" · ").map_or(sender, |(n, _)| n);
                format!("{label}：{text}")
            } else {
                body
            }
        } else {
            body
        };
        let clean = |s: &str, n: usize| {
            let mut out:String=s.chars().filter(|c|!matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{fffe}'|'\u{ffff}'))
                .map(|c|if c.is_control(){' '}else{c}).take(n).collect();
            if s.chars().count() > n {
                out.push('…');
            }
            out
        };
        Ok(Some((clean(&title, 48), clean(&text, 120), public)))
    }

    pub fn unread_summary(&self) -> Result<(i64, i64)> {
        Ok(self.db()?.query_row(
            "SELECT COUNT(*),coalesce(max(seq),0) FROM messages WHERE unread=1 AND mine=0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    pub fn mark_read(&self, peer: &str, through: i64) -> Result<()> {
        self.db()?.execute(
            "UPDATE messages SET unread=0 WHERE peer=? AND seq<=? AND unread=1",
            params![peer, through],
        )?;
        Ok(())
    }
    pub fn queue_text(&self, peer: &str, text: &str) -> Result<i64> {
        if !good_text(text) {
            return Err(Error::Input("消息不能为空，最多 32 KiB"));
        }
        let db = self.db()?;
        if peer.starts_with("group:") {
            if !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=? AND status=1)",
                [peer],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error::Input("未加入群聊"));
            }
        } else {
            Self::address(&db, peer)?;
        }
        let (count,bytes):(usize,usize)=db.query_row("SELECT COUNT(*),COALESCE(SUM(length(body)),0) FROM messages WHERE mine=1 AND state='queued' AND expires>?",[now()],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if count >= 1000 || bytes.saturating_add(text.len()) > 64 * 1024 * 1024 {
            return Err(Error::Input("本机待发送队列已满，请检查网络并稍后重试"));
        }
        db.execute(
            "INSERT INTO messages(peer,mid,mine,body,at,state,expires) VALUES(?,?,1,?,?,'queued',?)",
            params![peer, Uuid::new_v4().to_string(), text, now(),now()+7*86400],
        )?;
        Ok(db.last_insert_rowid())
    }
    pub async fn send_text(&self, seq: i64) -> Result<()> {
        let peer: Option<String> = self
            .db()?
            .query_row(
                "SELECT peer FROM messages WHERE seq=? AND peer LIKE 'group:%'",
                [seq],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(peer) = peer {
            if !self.owns_room(&peer)? {
                self.sync_before_group_send().await?;
            }
        }
        self.send_queued(seq).await
    }
    async fn send_queued(&self, seq: i64) -> Result<()> {
        let (peer,mid,text):(String,String,String)=self.db()?.query_row(
            "SELECT peer,mid,body FROM messages WHERE seq=? AND file IS NULL AND mine=1 AND state='queued' AND expires>?",
            params![seq,now()],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))
        ).optional()?.ok_or(Error::Input("此消息已过期或已经发送"))?;
        if peer.starts_with("group:") {
            return self.send_group(&peer, &mid, text, seq).await;
        }
        self.dispatch(&peer, &mid, Content::Text(text)).await
    }
    pub(super) async fn dispatch(&self, peer: &str, mid: &str, content: Content) -> Result<()> {
        self.submit_envelope(peer, mid, content).await?;
        self.db()?.execute(
            "UPDATE messages SET state='sent' WHERE peer=? AND mine=1 AND mid=? AND state NOT IN ('hidden','recalled')",
            params![peer, mid],
        )?;
        Ok(())
    }

    pub async fn recall_text(&self, peer: &str, seq: i64) -> Result<()> {
        let mid: String = self.db()?.query_row(
            "SELECT mid FROM messages WHERE peer=? AND seq=? AND mine=1 AND file IS NULL AND state='sent'",
            params![peer,seq], |row| row.get(0)
        ).optional()?.ok_or(Error::Input("只能撤回自己已发送的文字"))?;
        self.submit_envelope(peer, &mid, Content::Recall).await?;
        self.db()?.execute(
            "UPDATE messages SET state='recalled',body='你撤回了一条消息' WHERE peer=? AND seq=? AND state='sent'",
            params![peer,seq],
        )?;
        Ok(())
    }

    pub fn hide_text(&self, peer: &str, seqs: &[i64]) -> Result<()> {
        if seqs.is_empty() || seqs.len() > 100 {
            return Err(Error::Input("每次可删除 1 至 100 条文字消息"));
        }
        let mut db = self.db()?;
        let tx = db.transaction()?;
        for seq in seqs {
            let updated=tx.execute(
                "UPDATE messages SET state='hidden',body='',unread=0 WHERE peer=? AND seq=? AND file IS NULL",
                params![peer,seq],
            )?;
            if updated == 0 {
                return Err(Error::Input("只能删除本会话的文字消息"));
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn look_tag(value: &str) -> String {
        use sha2::{Digest, Sha256};
        format!("@{}", B64.encode(&Sha256::digest(value.as_bytes())[..16]))
    }

    // New design: send the small allowlisted recipe once. Unchanged: omit the entire field.
    // Returning to a known design: only the reference crosses the wire.
    pub(super) fn look_update(&self, peer: &str) -> Result<Option<(String, String)>> {
        let Some(value) = self.look.lock().map_err(|_| Error::Interrupted)?.clone() else {
            return Ok(None);
        };
        let tag = Self::look_tag(&value);
        let db = self.db()?;
        let last:Option<String>=db.query_row("SELECT tag FROM look_cache WHERE peer=? AND outgoing=1 ORDER BY rowid DESC LIMIT 1",[peer],|r|r.get(0)).optional()?;
        if last.as_ref() == Some(&tag) {
            return Ok(None);
        }
        let known: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM look_cache WHERE peer=? AND outgoing=1 AND tag=?)",
            params![peer, tag],
            |r| r.get(0),
        )?;
        let payload = if known { tag.clone() } else { value };
        Ok(Some((tag, payload)))
    }

    fn cache_look(
        db: &Connection,
        peer: &str,
        outgoing: bool,
        tag: &str,
        value: &str,
    ) -> Result<()> {
        db.execute(
            "INSERT OR REPLACE INTO look_cache(peer,outgoing,tag,value) VALUES(?,?,?,?)",
            params![peer, outgoing, tag, value],
        )?;
        db.execute("DELETE FROM look_cache WHERE rowid IN (SELECT rowid FROM look_cache WHERE peer=? AND outgoing=? ORDER BY rowid DESC LIMIT -1 OFFSET 64)",params![peer,outgoing])?;
        Ok(())
    }

    async fn submit_envelope(&self, peer: &str, mid: &str, content: Content) -> Result<()> {
        let me = self.session()?;
        let to = {
            let db = self.db()?;
            Self::address(&db, peer)?
        };
        let change = if matches!(content, Content::Text(_) | Content::File { .. }) {
            self.look_update(peer)?
        } else {
            None
        };
        let envelope = Envelope {
            mid: Uuid::parse_str(mid).map_err(|_| Error::Interrupted)?,
            look: change.as_ref().map(|(_, payload)| payload.clone()),
            content,
        };
        let wire = me.account.identity.seal(
            me.address.id,
            to,
            &me.account.origin,
            &serde_json::to_vec(&envelope)?,
        )?;
        me.relay
            .send_ciphertext(&me.account.mailbox, peer, &wire)
            .await?;
        if let Some((tag, _)) = change {
            // A cache write failure must not turn a delivered message into a failed send.
            if let Ok(db) = self.db() {
                let _ = Self::cache_look(&db, peer, true, &tag, "");
            }
        }
        Ok(())
    }
    // The encrypted message ID is stable across network retries. Relay IDs are untrusted.
    fn receive(db: &Connection, me: &Session, peer: &str, packet: &[u8]) -> Result<bool> {
        let address = Self::address(db, peer)?;
        let Ok(plain) =
            me.account
                .identity
                .open(me.address.id, address, &me.account.origin, packet)
        else {
            return Ok(false);
        };
        let Ok(envelope) = serde_json::from_slice::<Envelope>(&plain) else {
            return Ok(false);
        };
        if matches!(
            envelope.content,
            Content::GroupInvite(_)
                | Content::GroupText { .. }
                | Content::GroupFile { .. }
                | Content::RoomText { .. }
                | Content::GroupRoster { .. }
                | Content::GroupRemoved { .. }
                | Content::GroupPropose { .. }
        ) {
            return Self::receive_group(db, me, address, envelope);
        }
        let mid = envelope.mid.to_string();
        // Match only incoming text from this verified peer. A tombstone also covers
        // reordering and retransmission, including when the original never arrived.
        if matches!(envelope.content, Content::Recall) {
            return Ok(db.execute(
                "INSERT INTO messages(peer,mid,mine,body,at,state,unread,expires)
                 VALUES(?,?,0,'对方撤回了一条消息',?,'recalled',0,?)
                 ON CONFLICT DO UPDATE SET state='recalled',body=excluded.body,unread=0
                 WHERE messages.mine=0 AND messages.peer=excluded.peer AND messages.mid=excluded.mid
                 AND messages.file IS NULL AND messages.state='received'",
                params![peer, mid, now(), now() + 7 * 86400],
            )? > 0);
        }
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE peer=? AND mine=0 AND mid=?)",
            params![peer, mid],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
        let (body, file) = match envelope.content {
            Content::Text(text) if good_text(&text) => (text, None),
            Content::File { remote, descriptor } if descriptor.validate().is_ok() => {
                let id = Uuid::new_v4().to_string();
                db.execute("INSERT INTO files(id,remote,outgoing,descriptor,state) VALUES(?,?,0,?,'offered')",params![id,remote.to_string(),serde_json::to_vec(&descriptor)?])?;
                (descriptor.name.clone(), Some(id))
            }
            _ => return Ok(false),
        };
        if let Some(payload) = envelope.look.filter(|s| s.len() <= 2048) {
            let value: Option<String> = if payload.starts_with('@') {
                db.query_row(
                    "SELECT value FROM look_cache WHERE peer=? AND outgoing=0 AND tag=?",
                    params![peer, payload],
                    |r| r.get(0),
                )
                .optional()?
            } else {
                Some(payload)
            };
            if let Some(look) = value {
                Self::cache_look(db, peer, false, &Self::look_tag(&look), &look)?;
                db.execute(
                    "INSERT OR REPLACE INTO peer_looks(peer,look) VALUES(?,?)",
                    params![peer, look],
                )?;
            }
        }
        db.execute("INSERT INTO messages(peer,mid,mine,body,at,state,file,unread,expires) VALUES(?,?,0,? ,?,'received',?,1,?)",params![peer,mid,body,now(),file,now()+7*86400])?;
        Ok(true)
    }
    fn receive_contact_request(
        db: &Connection,
        me: &Session,
        peer: &str,
        packet: &[u8],
    ) -> Result<bool> {
        let Some(public_key) = Identity::sender_public_hint(packet)? else {
            return Ok(false);
        };
        let id = Uuid::parse_str(peer).map_err(|_| Error::Input("无效的好友申请"))?;
        if id == me.address.id {
            return Ok(false);
        }
        let sender = crate::crypto::Address { id, public_key };
        let Ok(plain) = me
            .account
            .identity
            .open(me.address.id, sender, &me.account.origin, packet)
        else {
            return Ok(false);
        };
        let Ok(envelope) = serde_json::from_slice::<Envelope>(&plain) else {
            return Ok(false);
        };
        if matches!(
            envelope.content,
            Content::GroupInvite(_)
                | Content::GroupText { .. }
                | Content::GroupFile { .. }
                | Content::RoomText { .. }
                | Content::GroupRoster { .. }
                | Content::GroupRemoved { .. }
                | Content::GroupPropose { .. }
        ) {
            return Self::receive_group(db, me, sender, envelope);
        }
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM contacts WHERE peer=? AND removed=0) OR EXISTS(SELECT 1 FROM contact_requests WHERE peer=? AND direction='in')",
            params![peer, peer], |r| r.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
        let Content::ContactRequest { display_name } = envelope.content else {
            return Ok(false);
        };
        let Ok(display_name) = super::name(&display_name) else {
            return Ok(false);
        };
        db.execute(
            "INSERT OR IGNORE INTO contact_requests(peer,label,public,direction,created_at) VALUES(?,?,?,'in',?)",
            params![peer, display_name, public_key.as_slice(), now()],
        )?;
        Ok(true)
    }
    fn process_pending(&self, me: &Session) -> Result<usize> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM room_early WHERE expires<=?", [now()])?;
        tx.execute("DELETE FROM room_future WHERE expires<=?", [now()])?;
        tx.execute("DELETE FROM pending WHERE expires<=?", [now()])?;
        let packets = {
            let mut q=tx.prepare("SELECT p.id,p.peer,p.packet,EXISTS(SELECT 1 FROM contacts c WHERE c.peer=p.peer AND c.removed=0) FROM pending p WHERE packet IS NOT NULL ORDER BY p.rowid LIMIT 32")?;
            let rows = q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, bool>(3)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut added = 0;
        for (id, peer, packet, exists) in packets {
            // Reject unauthenticated data without blocking other senders' queues.
            if exists {
                added += usize::from(Self::receive(&tx, me, &peer, &packet)?);
                tx.execute("UPDATE pending SET packet=NULL WHERE id=?", [id])?;
            } else {
                added += usize::from(Self::receive_contact_request(&tx, me, &peer, &packet)?);
                tx.execute("UPDATE pending SET packet=NULL WHERE id=?", [id])?;
            }
        }
        tx.commit()?;
        Ok(added)
    }
    pub async fn poll(&self) -> Result<usize> {
        Ok(self.read_inbox(true).await?.0)
    }
    pub(super) async fn sync_before_group_send(&self) -> Result<()> {
        for _ in 0..33 {
            if self.read_inbox(false).await?.1 {
                return Ok(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        }
        Err(Error::Input("正在同步群名单，请稍后重试"))
    }
    async fn read_inbox(&self, flush: bool) -> Result<(usize, bool)> {
        let _guard = self.sync.lock().await;
        // Android's service and WebView can overlap while changing foreground state.
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("poll.lock"))?;
        match lock.try_lock() {
            Ok(()) => (),
            Err(std::fs::TryLockError::WouldBlock) => return Ok((0, false)),
            Err(std::fs::TryLockError::Error(err)) => return Err(err.into()),
        }
        let me = self.session()?;
        let cursor = self
            .db()?
            .query_row("SELECT cursor FROM account", [], |r| r.get(0))?;
        let page = me
            .relay
            .poll_ciphertext(&me.account.mailbox, cursor, 32)
            .await?;
        let drained = page.messages.len() < 32;
        if !page.messages.is_empty() {
            let mut db = self.db()?;
            let tx = db.transaction()?;
            let mut last = cursor;
            for message in page.messages {
                if message.sequence <= last || Uuid::parse_str(&message.message_id).is_err() {
                    return Err(Error::Input("中继返回了无效的消息序号"));
                }
                last = message.sequence;
                let packet = B64.decode(message.ciphertext_b64).unwrap_or_default();
                let hint = Identity::sender_hint(&packet).ok();
                let expires = message.expires_at.min(now() + 7 * 86400);
                tx.execute(
                    "INSERT OR IGNORE INTO pending(id,peer,packet,expires) VALUES(?,?,?,?)",
                    params![
                        message.message_id,
                        hint.unwrap_or_default().to_string(),
                        hint.map(|_| packet),
                        expires
                    ],
                )?;
            }
            tx.execute("UPDATE account SET cursor=?", [last])?;
            tx.commit()?;
        }
        let added = self.process_pending(me)?;
        let ids = {
            let db = self.db()?;
            let mut q =
                db.prepare("SELECT id FROM pending WHERE packet IS NULL ORDER BY rowid LIMIT 64")?;
            let rows = q.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in ids {
            match me.relay.acknowledge_message(&me.account.mailbox, &id).await {
                Ok(()) | Err(RelayError::HttpStatus(404)) => {
                    self.db()?.execute("DELETE FROM pending WHERE id=?", [id])?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        let complete = drained
            && !self.db()?.query_row(
                "SELECT EXISTS(SELECT 1 FROM pending WHERE packet IS NOT NULL)",
                [],
                |r| r.get::<_, bool>(0),
            )?;
        if complete && flush {
            let _ = self.flush_room_updates().await;
            let _ = self.flush_outbox().await;
        }
        Ok((added, complete))
    }
    async fn flush_outbox(&self) -> Result<()> {
        let requests = {
            let db = self.db()?;
            let mut q = db.prepare("SELECT peer,label,public FROM contact_requests WHERE direction='out' ORDER BY created_at LIMIT 16")?;
            let rows = q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (peer, display_name, public_key) in requests {
            let me = self.session()?;
            let to = crate::crypto::Address {
                id: Uuid::parse_str(&peer).map_err(|_| Error::Interrupted)?,
                public_key: public_key.try_into().map_err(|_| Error::Interrupted)?,
            };
            let envelope = Envelope {
                mid: Uuid::new_v4(),
                look: None,
                content: Content::ContactRequest { display_name },
            };
            let packet = me.account.identity.seal(
                me.address.id,
                to,
                &me.account.origin,
                &serde_json::to_vec(&envelope)?,
            )?;
            if me
                .relay
                .send_ciphertext(&me.account.mailbox, &peer, &packet)
                .await
                .is_ok()
            {
                self.db()?.execute(
                    "DELETE FROM contact_requests WHERE peer=? AND direction='out'",
                    [&peer],
                )?;
            }
        }
        let pending = {
            let db = self.db()?;
            let mut q=db.prepare("SELECT m.seq FROM messages m JOIN contacts c ON c.peer=m.peer WHERE m.mine=1 AND m.file IS NULL AND m.state='queued' AND m.expires>? AND c.removed=0 ORDER BY m.seq LIMIT 16")?;
            let rows = q.query_map([now()], |r| r.get::<_, i64>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for seq in pending {
            if let Err(Error::Network(_)) = self.send_queued(seq).await {
                break;
            }
        }
        Ok(())
    }
}
