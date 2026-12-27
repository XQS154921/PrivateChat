use super::messages::{Content, Envelope};
use super::*;
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Room {
    nonce: Uuid,
    title: String,
    // The creator is first. Addresses never become direct contacts.
    members: Vec<(Address, String)>,
}

impl Room {
    fn id(&self) -> Result<String> {
        Ok(format!(
            "group:{}",
            B64.encode(Sha256::digest(serde_json::to_vec(self)?))
        ))
    }
    fn valid(&self, me: Address, creator: Address) -> bool {
        (3..=16).contains(&self.members.len())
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
                "UPDATE messages SET unread=1 WHERE peer=? AND mine=0",
                [&id],
            )?;
        } else {
            tx.execute("DELETE FROM messages WHERE peer=?", [&id])?;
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
        let me = self.session()?;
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
        } else {
            Content::GroupText {
                group: id.into(),
                text,
            }
        };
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
        match env.content {
            Content::GroupInvite(room) => {
                if !room.valid(me.address, sender) || room.nonce != env.mid {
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
                db.execute("DELETE FROM room_early WHERE room=?", [id])?;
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
                    Some(-1) => Ok(false),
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
