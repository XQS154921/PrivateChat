use super::messages::{Content, Envelope};
use super::*;
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Room {
    #[serde(default, skip_serializing_if = "is_initial")]
    revision: u64,
    nonce: Uuid,
    title: String,
    // The creator is first. Addresses never become direct contacts.
    members: Vec<(Address, String)>,
}

fn is_initial(n: &u64) -> bool {
    *n == 0
}
impl Room {
    fn id(&self) -> Result<String> {
        Ok(format!(
            "group:{}",
            B64.encode(Sha256::digest(serde_json::to_vec(self)?))
        ))
    }
    fn valid(&self, me: Address, creator: Address) -> bool {
        (if self.revision == 0 { 3 } else { 1 }..=16).contains(&self.members.len())
            && self.members[0].0 == creator
            && name(&self.title).is_ok()
            && self.members.iter().any(|(a, _)| *a == me)
            && self.members.iter().enumerate().all(|(i, (a, n))| {
                name(n).is_ok()
                    && a.public_key != [0; 32]
                    && !self.members[..i]
                        .iter()
                        .any(|(b, _)| b.id == a.id || b.public_key == a.public_key)
            })
    }
    fn store(&self, db: &Connection, joined: bool) -> Result<String> {
        let id = self.id()?;
        db.execute(
            "INSERT INTO contacts(peer,label,public,removed) VALUES(?,?,X'',?)",
            params![id, self.title, !joined],
        )?;
        db.execute(
            "INSERT INTO rooms(peer,roster,status,created) VALUES(?,?,?,?)",
            params![id, serde_json::to_string(self)?, i32::from(joined), now()],
        )?;
        Ok(id)
    }
    fn load(db: &Connection, id: &str) -> Result<(Self, i32)> {
        let (raw, status): (String, i32) =
            db.query_row("SELECT roster,status FROM rooms WHERE peer=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok((serde_json::from_str(&raw)?, status))
    }
}

impl Client {
    async fn group_directory(&self) -> Result<Vec<(Address, String)>> {
        Ok(self
            .sync_members(true)
            .await?
            .into_iter()
            .map(|row| (row.address, row.display_name))
            .collect())
    }
    fn check_pins(db: &Connection, room: &Room) -> Result<()> {
        for (a, _) in &room.members {
            if db.query_row(
                "SELECT EXISTS(SELECT 1 FROM contacts WHERE peer=? AND public<>?)",
                params![a.id.to_string(), a.public_key.as_slice()],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error::Input("群成员与已保存的联系人身份不符"));
            }
        }
        Ok(())
    }
    pub async fn create_group(&self, title: String, ids: Vec<String>) -> Result<(String, i64)> {
        let me = self.session()?;
        if !(2..=15).contains(&ids.len()) {
            return Err(Error::Input("请选择 2 至 15 位成员"));
        }
        let mut room = Room {
            revision: 0,
            title: name(&title)?.into(),
            nonce: Uuid::new_v4(),
            members: vec![(me.address, me.display_name()?)],
        };
        let directory = self.group_directory().await?;
        for id in ids {
            room.members.push(
                directory
                    .iter()
                    .find(|(a, _)| a.id.to_string() == id)
                    .ok_or(Error::Input("成员已离开服务器"))?
                    .clone(),
            );
        }
        if !room.valid(me.address, me.address) {
            return Err(Error::Input("群成员重复或无效"));
        }
        let mut db = self.db()?;
        let tx = db.transaction()?;
        Self::check_pins(&tx, &room)?;
        let id = room.store(&tx, true)?;
        tx.execute("INSERT INTO messages(peer,mid,mine,body,at,state,expires) VALUES(?,?,1,'发起了群聊',?,'queued',?)",params![id,room.nonce.to_string(),now(),now()+7*86400])?;
        let seq = tx.last_insert_rowid();
        tx.commit()?;
        Ok((id, seq))
    }
    pub async fn respond_group(&self, id: String, accept: bool) -> Result<()> {
        let directory = if accept {
            self.group_directory().await?
        } else {
            vec![]
        };
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let (room, status) = Room::load(&tx, &id)?;
        if status != 0 {
            return Err(Error::Input("邀请已处理"));
        }
        let since: i64 = tx
            .query_row(
                "SELECT last_seq FROM room_rejoin WHERE room=?",
                [&id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        tx.execute("DELETE FROM room_rejoin WHERE room=?", [&id])?;
        if accept {
            Self::check_pins(&tx, &room)?;
            if !room
                .members
                .iter()
                .all(|(a, _)| directory.iter().any(|(b, _)| a == b))
            {
                return Err(Error::Input("群成员身份与服务器目录不一致，无法加入"));
            }
            tx.execute("UPDATE contacts SET removed=0 WHERE peer=?", [&id])?;
            tx.execute(
                "UPDATE messages SET unread=1 WHERE peer=? AND mine=0 AND seq>? AND state='received'",
                params![id,since],
            )?;
        } else {
            let files = {
                let mut q = tx.prepare(
                    "SELECT file FROM messages WHERE peer=? AND file IS NOT NULL AND seq>?",
                )?;
                let values = q.query_map(params![id, since], |r| r.get::<_, String>(0))?;
                values.collect::<rusqlite::Result<Vec<_>>>()?
            };
            tx.execute(
                "DELETE FROM messages WHERE peer=? AND seq>?",
                params![id, since],
            )?;
            for file in files {
                tx.execute("DELETE FROM files WHERE id=? AND NOT EXISTS(SELECT 1 FROM messages WHERE file=files.id)",[file])?;
            }
        }
        tx.execute(
            "UPDATE rooms SET status=? WHERE peer=?",
            params![if accept { 1 } else { -1 }, id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn room_names(db: &Connection, id: &str) -> Result<Vec<String>> {
        if !id.starts_with("group:") {
            return Ok(vec![]);
        }
        Ok(Room::load(db, id)?
            .0
            .members
            .into_iter()
            .map(|(a, n)| format!("{} · {}", n, &a.id.to_string()[..8]))
            .collect())
    }
    pub(super) async fn send_group(
        &self,
        id: &str,
        mid: &str,
        text: String,
        seq: i64,
    ) -> Result<()> {
        let (room, status) = {
            let db = self.db()?;
            Room::load(&db, id)?
        };
        if status != 1 {
            return Err(Error::Input("群聊已关闭"));
        }
        let mid = Uuid::parse_str(mid).map_err(|_| Error::Interrupted)?;
        let content = if mid == room.nonce {
            Content::GroupInvite(room.clone())
        } else if room.revision > 0 {
            Content::RoomText {
                group: id.into(),
                revision: room.revision,
                text,
            }
        } else {
            Content::GroupText {
                group: id.into(),
                text,
            }
        };
        self.deliver_room(id, seq, mid, room, content).await
    }
    async fn deliver_room(
        &self,
        id: &str,
        seq: i64,
        mid: Uuid,
        room: Room,
        content: Content,
    ) -> Result<()> {
        let me = self.session()?;
        if room.members.len() < 2 {
            return Err(Error::Input("请先邀请群成员"));
        }
        let plain = serde_json::to_vec(&Envelope {
            mid,
            content,
            look: None,
        })?;
        let mut failed = false;
        for (to, _) in &room.members {
            if *to == me.address {
                continue;
            }
            let peer = to.id.to_string();
            {
                let db = self.db()?;
                let (current, status) = Room::load(&db, id)?;
                if status != 1
                    || current.revision != room.revision
                    || db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM room_updates WHERE room=? AND recipient=?)",
                        params![id, peer],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    return Err(Error::Input("群成员正在变更，请同步后重试"));
                }
            }
            if !self.db()?.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE seq=? AND state='queued') AND NOT EXISTS(SELECT 1 FROM room_sent WHERE seq=? AND recipient=?)",params![seq,seq,peer],|r|r.get::<_,bool>(0))?{continue;}
            let packet =
                me.account
                    .identity
                    .seal(me.address.id, *to, &me.account.origin, &plain)?;
            if me
                .relay
                .send_ciphertext(&me.account.mailbox, &peer, &packet)
                .await
                .is_err()
            {
                failed = true;
                continue;
            }
            self.db()?.execute("INSERT OR IGNORE INTO room_sent SELECT seq,? FROM messages WHERE seq=? AND state='queued'",params![peer,seq])?;
        }
        if failed {
            return Err(Error::Input("部分成员尚未投递，将自动重试"));
        }
        let mut db = self.db()?;
        let tx = db.transaction()?;
        tx.execute(
            "UPDATE messages SET state='sent' WHERE seq=? AND state='queued'",
            [seq],
        )?;
        tx.execute("DELETE FROM room_sent WHERE seq=?", [seq])?;
        tx.commit()?;
        Ok(())
    }
    pub(super) fn receive_group(
        db: &Connection,
        me: &Session,
        sender: Address,
        env: Envelope,
    ) -> Result<bool> {
        // A sender may learn the new roster before another recipient. Buffer
        // the sealed-channel payload until that recipient sees the owner update.
        if let Content::GroupFile {
            group, revision, ..
        }
        | Content::RoomText {
            group, revision, ..
        } = &env.content
        {
            if !group.starts_with("group:") || group.len() != 49 || *revision > i64::MAX as u64 {
                return Ok(false);
            }
            let known = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=?)",
                [group],
                |r| r.get::<_, bool>(0),
            )?;
            let current = if known {
                Some(Room::load(db, group)?)
            } else {
                None
            };
            if current
                .as_ref()
                .is_some_and(|(r, status)| *status == -1 || r.revision > *revision)
            {
                return Ok(false);
            }
            if current.is_none_or(|(r, _)| r.revision < *revision) {
                db.execute("INSERT OR IGNORE INTO room_future SELECT ?,?,?,?,?,? WHERE (SELECT count(*) FROM room_future)<100",
                  params![group,revision,serde_json::to_string(&sender)?,env.mid.to_string(),serde_json::to_vec(&env)?,now()+604800])?;
                return Ok(false);
            }
        }
        match env.content {
            Content::RoomText { group, text, .. } if super::messages::good_text(&text) => {
                let (room, status) = Room::load(db, &group)?;
                if status < 0 {
                    return Ok(false);
                }
                room.insert_received(db, &group, sender, env.mid, &text, status == 1)
            }
            Content::GroupRoster { group, room } => {
                let revision = room.revision;
                let changed = Self::receive_roster(db, me, sender, &group, room)?;
                if changed {
                    Self::replay_group(db, me, &group, revision)?;
                }
                Ok(changed)
            }
            Content::GroupRemoved { group, revision } => {
                Self::receive_removal(db, me, sender, &group, revision)
            }
            Content::GroupPropose { group, ids } => {
                Self::receive_proposal(db, me, sender, &group, ids, env.mid)
            }
            Content::GroupFile {
                group,
                revision,
                remote,
                descriptor,
            } => Self::receive_room_file(db, sender, &group, revision, env.mid, remote, descriptor),
            Content::GroupInvite(room) => {
                if room.revision != 0 || !room.valid(me.address, sender) || room.nonce != env.mid {
                    return Ok(false);
                }
                let id = room.id()?;
                if db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=?) OR (SELECT count(*) FROM rooms WHERE status=0)>=64",
                    [&id], |r| r.get::<_,bool>(0)
                )? { return Ok(false); }
                room.store(db, false)?;
                room.insert_received(db, &id, sender, env.mid, "发起了群聊", false)?;
                // Replies may arrive first when the creator is still sending invitations.
                let mut q=db.prepare("SELECT sender,mid,body FROM room_early WHERE room=? AND expires>? ORDER BY rowid")?;
                let mut rows = q.query(params![id, now()])?;
                while let Some(row) = rows.next()? {
                    let author: Address = serde_json::from_str(&row.get::<_, String>(0)?)?;
                    let mid = Uuid::parse_str(&row.get::<_, String>(1)?)
                        .map_err(|_| Error::Interrupted)?;
                    room.insert_received(db, &id, author, mid, &row.get::<_, String>(2)?, false)?;
                }
                db.execute("DELETE FROM room_early WHERE room=?", [&id])?;
                Self::replay_group(db, me, &id, 0)?;
                Ok(true)
            }
            Content::GroupText { group, text }
                if group.starts_with("group:")
                    && group.len() == 49
                    && super::messages::good_text(&text) =>
            {
                let status: Option<i32> = db
                    .query_row("SELECT status FROM rooms WHERE peer=?", [&group], |r| {
                        r.get(0)
                    })
                    .optional()?;
                match status {
                    None => {
                        db.execute("INSERT OR IGNORE INTO room_early SELECT ?,?,?,?,? WHERE (SELECT count(*) FROM room_early)<100",
                            params![group,serde_json::to_string(&sender)?,env.mid.to_string(),text,now()+7*86400])?;
                        Ok(false)
                    }
                    Some(-1 | -2) => Ok(false),
                    Some(state) => Room::load(db, &group)?.0.insert_received(
                        db,
                        &group,
                        sender,
                        env.mid,
                        &text,
                        state == 1,
                    ),
                }
            }
            _ => Ok(false),
        }
    }
}

impl Room {
    fn insert_received(
        &self,
        db: &Connection,
        id: &str,
        sender: Address,
        mid: Uuid,
        text: &str,
        joined: bool,
    ) -> Result<bool> {
        let Some((_, label)) = self.members.iter().find(|(a, _)| *a == sender) else {
            return Ok(false);
        };
        if !joined
            && db.query_row("SELECT count(*) FROM messages WHERE peer=?", [id], |r| {
                r.get::<_, usize>(0)
            })? >= 101
        {
            return Ok(false);
        }
        let author = format!("{} · {}", label, &sender.id.to_string()[..8]);
        Ok(db.execute(
            "INSERT OR IGNORE INTO messages(peer,mid,mine,body,at,state,unread,expires)
             VALUES(?,?,0,?,?,'received',?,?)",
            params![
                id,
                format!("{}:{}", sender.id, mid),
                format!("{author}\n{text}"),
                now(),
                joined,
                now() + 7 * 86400
            ],
        )? > 0)
    }
}

impl Client {
    pub(super) fn room_ids(db: &Connection, id: &str) -> Result<Vec<String>> {
        if !id.starts_with("group:") {
            return Ok(vec![]);
        }
        Ok(Room::load(db, id)?
            .0
            .members
            .iter()
            .map(|(a, _)| a.id.to_string())
            .collect())
    }

    pub(super) fn proposals(db: &Connection, id: &str) -> Result<Vec<(String, String)>> {
        if !id.starts_with("group:") {
            return Ok(vec![]);
        }
        let mut q = db.prepare("SELECT candidate,requester FROM room_proposals WHERE room=?")?;
        let rows = q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn owns_room(&self, id: &str) -> Result<bool> {
        let db = self.db()?;
        Ok(Room::load(&db, id)?.0.members[0].0 == self.session()?.address)
    }

    fn seal_update(me: &Session, to: Address, content: Content) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(&Envelope {
            mid: Uuid::new_v4(),
            look: None,
            content,
        })?;
        Ok(me
            .account
            .identity
            .seal(me.address.id, to, &me.account.origin, &plain)?)
    }

    // A full roster replaces older unsent changes for this recipient. A late
    // response may only acknowledge the exact packet that was sent.
    pub(super) async fn flush_room_updates(&self) -> Result<()> {
        let me = self.session()?;
        let entries = {
            let db = self.db()?;
            let mut q = db.prepare(
                "SELECT room,recipient,packet FROM room_updates ORDER BY rowid LIMIT 32",
            )?;
            let rows = q.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (id, peer, packet) in entries {
            if me
                .relay
                .send_ciphertext(&me.account.mailbox, &peer, &packet)
                .await
                .is_ok()
            {
                self.db()?.execute(
                    "DELETE FROM room_updates WHERE room=? AND recipient=? AND packet=?",
                    params![id, peer, packet],
                )?;
            }
        }
        Ok(())
    }

    pub async fn change_group(
        &self,
        id: String,
        action: String,
        ids: Vec<String>,
    ) -> Result<String> {
        let ids = ids
            .iter()
            .map(|s| Uuid::parse_str(s).map_err(|_| Error::Input("无效的成员 ID")))
            .collect::<Result<Vec<_>>>()?;
        if ids.is_empty() || ids.len() > 15 || !id.starts_with("group:") {
            return Err(Error::Input("请选择群成员"));
        }
        let me = self.session()?;
        let directory = if action == "invite" {
            self.group_directory().await?
        } else {
            vec![]
        };
        let (mut room, status) = {
            let db = self.db()?;
            Room::load(&db, &id)?
        };
        if status != 1 {
            return Err(Error::Input("未加入群聊"));
        }
        let owner = room.members[0].0;
        if owner != me.address {
            if action != "invite" {
                return Err(Error::Input("只有群主可以移除成员或处理申请"));
            }
            let wire = Self::seal_update(me, owner, Content::GroupPropose { group: id, ids })?;
            me.relay
                .send_ciphertext(&me.account.mailbox, &owner.id.to_string(), &wire)
                .await?;
            return Ok("邀请申请已发给群主".into());
        }
        if action == "dismiss" {
            self.db()?.execute(
                "DELETE FROM room_proposals WHERE room=? AND candidate=?",
                params![id, ids[0].to_string()],
            )?;
            return Ok("已忽略邀请申请".into());
        }
        let old = room.members.clone();
        let mut names = Vec::new();
        let verb = match action.as_str() {
            "invite" => {
                for candidate in &ids {
                    let entry = directory
                        .iter()
                        .find(|(a, _)| a.id == *candidate)
                        .ok_or(Error::Input("成员不在当前服务器"))?;
                    if room.members.iter().any(|(a, _)| a.id == *candidate) {
                        return Err(Error::Input("该成员已在群内"));
                    }
                    names.push(entry.1.clone());
                    room.members.push(entry.clone());
                }
                "邀请"
            }
            "remove" if ids.len() == 1 && ids[0] != owner.id => {
                let index = room
                    .members
                    .iter()
                    .position(|(a, _)| a.id == ids[0])
                    .ok_or(Error::Input("已不在群内"))?;
                names.push(room.members.remove(index).1);
                "移除"
            }
            _ => return Err(Error::Input("不能移除群主或操作无效")),
        };
        let previous = room.revision;
        room.revision = previous.checked_add(1).ok_or(Error::Interrupted)?;
        if !room.valid(me.address, owner) {
            return Err(Error::Input("群成员不能重复，最多 16 人"));
        }
        {
            let mut db = self.db()?;
            let tx = db.transaction()?;
            let (stored, status) = Room::load(&tx, &id)?;
            if stored.revision != previous || status != 1 {
                return Err(Error::Input("群名单已变化，请刷新"));
            }
            Self::check_pins(&tx, &room)?;
            if tx.query_row("SELECT EXISTS(SELECT 1 FROM messages WHERE peer=? AND mid=? AND mine=1 AND state='queued')",params![id,room.nonce.to_string()],|r|r.get::<_,bool>(0))?{
                return Err(Error::Input("请先完成建群邀请的投递"));
            }
            let mut recipients = old;
            for entry in &room.members {
                if !recipients.iter().any(|(a, _)| a.id == entry.0.id) {
                    recipients.push(entry.clone());
                }
            }
            for (to, _) in recipients {
                if to == owner {
                    continue;
                }
                let content = if room.members.iter().any(|(a, _)| *a == to) {
                    Content::GroupRoster {
                        group: id.clone(),
                        room: room.clone(),
                    }
                } else {
                    Content::GroupRemoved {
                        group: id.clone(),
                        revision: room.revision,
                    }
                };
                let packet = Self::seal_update(me, to, content)?;
                tx.execute(
                    "INSERT OR REPLACE INTO room_updates(room,recipient,packet) VALUES(?,?,?)",
                    params![id, to.id.to_string(), packet],
                )?;
            }
            for uid in ids {
                tx.execute(
                    "DELETE FROM room_proposals WHERE room=? AND candidate=?",
                    params![id, uid.to_string()],
                )?;
            }
            Self::save_roster(&tx, &id, &room, 1)?;
            tx.execute("INSERT INTO messages(peer,mid,mine,body,at,state,expires) VALUES(?,?,1,?,?,'sent',?)",
                params![id,Uuid::new_v4().to_string(),format!("群主已{verb} {}",names.join("、")),now(),now()+604800])?;
            tx.commit()?;
        }
        self.flush_room_updates().await?;
        Ok(format!("已{verb} {}", names.join("、")))
    }

    fn save_roster(db: &Connection, id: &str, room: &Room, status: i32) -> Result<()> {
        db.execute(
            "UPDATE rooms SET roster=?,status=? WHERE peer=?",
            params![serde_json::to_string(room)?, status, id],
        )?;
        db.execute(
            "UPDATE contacts SET removed=? WHERE peer=?",
            params![status != 1, id],
        )?;
        // Never silently deliver previously queued content to newly invited devices.
        db.execute("UPDATE files SET state='expired' WHERE id IN (SELECT file FROM messages WHERE peer=? AND state='queued')",[id])?;
        db.execute("UPDATE messages SET state='expired',expires=0 WHERE peer=? AND mine=1 AND state='queued'",[id])?;
        if status != 1 {
            db.execute("UPDATE messages SET unread=0 WHERE peer=?", [id])?;
        }
        Ok(())
    }

    fn receive_roster(
        db: &Connection,
        me: &Session,
        sender: Address,
        id: &str,
        room: Room,
    ) -> Result<bool> {
        if !id.starts_with("group:")
            || id.len() != 49
            || room.revision == 0
            || !room.valid(me.address, sender)
        {
            return Ok(false);
        }
        match Self::check_pins(db, &room) {
            Err(Error::Input(_)) => return Ok(false),
            other => other?,
        }
        let known = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )?;
        let (state, message) = if known {
            let (prior, status) = Room::load(db, id)?;
            if prior.members[0].0 != sender
                || prior.nonce != room.nonce
                || prior.title != room.title
                || prior.revision >= room.revision
                || status == -1
            {
                return Ok(false);
            }
            if prior
                .members
                .iter()
                .any(|(a, _)| room.members.iter().any(|(b, _)| a.id == b.id && a != b))
            {
                return Ok(false);
            }
            let mut changes = vec![];
            for (a, n) in &room.members {
                if !prior.members.iter().any(|(b, _)| a == b) {
                    changes.push(format!("邀请 {n}"));
                }
            }
            for (a, n) in &prior.members {
                if !room.members.iter().any(|(b, _)| a == b) {
                    changes.push(format!("移除 {n}"));
                }
            }
            if status == -2 {
                db.execute("INSERT OR REPLACE INTO room_rejoin SELECT ?1,coalesce(max(seq),0) FROM messages WHERE peer=?1",[id])?;
            }
            let next = if status == -2 { 0 } else { status };
            Self::save_roster(db, id, &room, next)?;
            (next, format!("群主更新了成员名单 {}", changes.join("、")))
        } else {
            if db.query_row("SELECT count(*) FROM rooms WHERE status=0", [], |r| {
                r.get::<_, usize>(0)
            })? >= 64
            {
                return Ok(false);
            }
            db.execute(
                "INSERT INTO contacts(peer,label,public,removed) VALUES(?,?,X'',1)",
                params![id, room.title],
            )?;
            db.execute(
                "INSERT INTO rooms(peer,roster,status,created) VALUES(?,?,0,?)",
                params![id, serde_json::to_string(&room)?, now()],
            )?;
            (0, "邀请你加入群聊".to_owned())
        };
        room.insert_received(db, id, sender, Uuid::new_v4(), &message, state == 1)
    }

    fn receive_removal(
        db: &Connection,
        me: &Session,
        sender: Address,
        id: &str,
        revision: u64,
    ) -> Result<bool> {
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
        let (mut room, status) = Room::load(db, id)?;
        if room.members[0].0 != sender
            || sender == me.address
            || room.revision >= revision
            || status == -1
        {
            return Ok(false);
        }
        room.revision = revision;
        room.members.retain(|(a, _)| *a != me.address);
        Self::save_roster(db, id, &room, -2)?;
        Ok(true)
    }

    fn receive_proposal(
        db: &Connection,
        me: &Session,
        sender: Address,
        id: &str,
        ids: Vec<Uuid>,
        mid: Uuid,
    ) -> Result<bool> {
        if ids.is_empty()
            || ids.len() > 15
            || !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=? AND status=1)",
                [id],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(false);
        }
        let (room, _) = Room::load(db, id)?;
        let Some((_, label)) = room.members.iter().find(|(a, _)| *a == sender) else {
            return Ok(false);
        };
        if room.members[0].0 != me.address
            || !room.insert_received(
                db,
                id,
                sender,
                mid,
                "申请邀请新成员，请在群管理中查看",
                true,
            )?
        {
            return Ok(false);
        }
        for uid in ids {
            if !room.members.iter().any(|(a, _)| a.id == uid) {
                db.execute("INSERT OR IGNORE INTO room_proposals SELECT ?,?,? WHERE (SELECT count(*) FROM room_proposals WHERE room=?)<64",params![id,uid.to_string(),label,id])?;
            }
        }
        Ok(true)
    }
}

impl Client {
    pub(super) fn room_targets(&self, db: &Connection, id: &str) -> Result<Vec<String>> {
        let me = self.session()?;
        let (room, status) = Room::load(db, id)?;
        if status != 1
            || room.members.len() < 2
            || !room.members.iter().any(|(a, _)| *a == me.address)
        {
            return Err(Error::Input("未加入群聊或没有其他成员"));
        }
        Ok(room
            .members
            .iter()
            .filter(|(a, _)| *a != me.address)
            .map(|(a, _)| a.id.to_string())
            .collect())
    }
    pub(super) async fn deliver_room_file(
        &self,
        id: &str,
        mid: &str,
        remote: Uuid,
        descriptor: crate::crypto::Attachment,
    ) -> Result<()> {
        if !self.owns_room(id)? {
            self.sync_before_group_send().await?;
        }
        let (room, seq) = {
            let db = self.db()?;
            let (room, status) = Room::load(&db, id)?;
            let seq = db
                .query_row(
                    "SELECT seq FROM messages WHERE peer=? AND mid=? AND mine=1 AND state='queued'",
                    params![id, mid],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?;
            if status != 1 || seq.is_none() {
                return Err(Error::Input("群成员已变更，请重新选择文件"));
            }
            (room, seq.unwrap_or_default())
        };
        let content = Content::GroupFile {
            group: id.into(),
            revision: room.revision,
            remote,
            descriptor,
        };
        self.deliver_room(
            id,
            seq,
            Uuid::parse_str(mid).map_err(|_| Error::Interrupted)?,
            room,
            content,
        )
        .await
    }
    fn receive_room_file(
        db: &Connection,
        sender: Address,
        id: &str,
        revision: u64,
        mid: Uuid,
        remote: Uuid,
        descriptor: crate::crypto::Attachment,
    ) -> Result<bool> {
        if descriptor.validate().is_err()
            || !db.query_row(
                "SELECT EXISTS(SELECT 1 FROM rooms WHERE peer=? AND status>=0)",
                [id],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Ok(false);
        }
        let (room, status) = Room::load(db, id)?;
        if revision != room.revision {
            return Ok(false);
        }
        let Some((_, label)) = room.members.iter().find(|(a, _)| *a == sender) else {
            return Ok(false);
        };
        if status == 0
            && db.query_row("SELECT count(*) FROM messages WHERE peer=?", [id], |r| {
                r.get::<_, usize>(0)
            })? >= 101
        {
            return Ok(false);
        }
        let key = format!("{}:{}", sender.id, mid);
        if db.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE peer=? AND mine=0 AND mid=?)",
            params![id, key],
            |r| r.get::<_, bool>(0),
        )? {
            return Ok(false);
        }
        let file = Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO files(id,remote,outgoing,descriptor,state) VALUES(?,?,0,?,'offered')",
            params![file, remote.to_string(), serde_json::to_vec(&descriptor)?],
        )?;
        db.execute(
            "INSERT INTO room_files(file,author) VALUES(?,?)",
            params![file, format!("{} · {}", label, &sender.id.to_string()[..8])],
        )?;
        db.execute("INSERT INTO messages(peer,mid,mine,body,at,state,file,unread,expires) VALUES(?,?,0,?,?,'received',?,?,?)",params![id,key,descriptor.name,now(),file,status==1,now()+604800])?;
        Ok(true)
    }
}

impl Client {
    fn replay_group(db: &Connection, me: &Session, id: &str, revision: u64) -> Result<()> {
        let mut q=db.prepare("SELECT sender,payload FROM room_future WHERE room=? AND revision=? AND expires>? ORDER BY rowid")?;
        let mut rows = q.query(params![id, revision, now()])?;
        while let Some(row) = rows.next()? {
            let sender = serde_json::from_str(&row.get::<_, String>(0)?)?;
            let env: Envelope = serde_json::from_slice(&row.get::<_, Vec<u8>>(1)?)?;
            if matches!(
                env.content,
                Content::GroupFile { .. } | Content::RoomText { .. }
            ) {
                Self::receive_group(db, me, sender, env)?;
            }
        }
        db.execute(
            "DELETE FROM room_future WHERE room=? AND revision<=?",
            params![id, revision],
        )?;
        Ok(())
    }
}
