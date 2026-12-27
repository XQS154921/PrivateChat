//! Shared native state. Only the explicitly public view models cross the WebView boundary.
mod backup;
mod profiles;
pub use profiles::{ProfileInfo, Profiles};
mod export;
mod files;
mod groups;
mod messages;
use crate::{
    crypto::{Address, Identity},
    DeviceMailbox, RelayClient, RelayError,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
pub use export::ExportSummary;
pub use files::{FileView, SavedFile};
pub use messages::{HistoryPage, Message};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum Error {
    #[error("{0}")]
    Input(&'static str),
    #[error("本机数据库操作失败，请检查存储空间")]
    Database(#[from] rusqlite::Error),
    #[error("本地文件操作失败，请检查权限和可用空间")]
    Disk(#[from] std::io::Error),
    #[error("数据格式不正确")]
    Data(#[from] serde_json::Error),
    #[error("加密或完整性验证失败，请检查文件名、大小和设备身份")]
    Crypto(#[from] crate::crypto::CryptoError),
    #[error("{0}")]
    Network(#[from] RelayError),
    #[error("操作已中断，请重试")]
    Interrupted,
}
type Result<T> = std::result::Result<T, Error>;
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn name(input: &str) -> Result<&str> {
    let n = input.trim();
    if !(1..=48).contains(&n.chars().count())
        || n.chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(Error::Input("昵称须为 1–48 个可见字符"));
    }
    Ok(n)
}
#[derive(Serialize, Deserialize)]
struct Account {
    origin: String,
    name: std::sync::RwLock<String>,
    mailbox: DeviceMailbox,
    identity: Identity,
}
struct Session {
    account: Account,
    address: Address,
    relay: RelayClient,
}
impl Session {
    fn from_account(account: Account) -> Result<Self> {
        let relay = RelayClient::new(&account.origin)?;
        let id = Uuid::parse_str(&account.mailbox.mailbox_id)
            .map_err(|_| Error::Input("信箱 ID 无效"))?;
        let address = account.identity.address(id);
        Ok(Self {
            account,
            address,
            relay,
        })
    }
    fn display_name(&self) -> Result<String> {
        Ok(self
            .account
            .name
            .read()
            .map_err(|_| Error::Interrupted)?
            .clone())
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    version: u8,
    origin: String,
    name: String,
    address: Address,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerMember {
    #[serde(skip)]
    address: Address,
    pub mailbox_id: String,
    pub display_name: String,
    pub online: bool,
    pub invite: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub member_ids: Vec<String>,
    pub pending_members: Vec<(String, String)>,
    pub pending_changes: usize,
    pub members: Vec<String>,
    pub mailbox_id: String,
    pub display_name: String,
    pub last: String,
    pub time: i64,
    pub unread: u32,
    pub look: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactRequest {
    pub members: Vec<String>,
    pub mailbox_id: String,
    pub display_name: String,
    pub time: i64,
}
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub relay_url: Option<String>,
    pub display_name: Option<String>,
    pub mailbox_id: Option<String>,
    pub contacts: Vec<Contact>,
    pub requests: Vec<ContactRequest>,
    pub pending: usize,
}

pub struct Client {
    db: Mutex<Connection>,
    admin_token: tokio::sync::Mutex<Option<String>>,
    dir: PathBuf,
    session: OnceLock<Session>,
    look: Mutex<Option<String>>,
    sync: tokio::sync::Mutex<()>,
    transfers: Mutex<std::collections::HashMap<String, std::sync::Arc<files::TransferStatus>>>,
    slots: tokio::sync::Semaphore,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminMember {
    pub mailbox_id: String,
    pub display_name: Option<String>,
    pub created_at: i64,
    pub last_seen: Option<i64>,
    pub online: bool,
}

impl Client {
    pub async fn admin_login(&self, password: &str) -> Result<u64> {
        let me = self.session()?;
        let mut slot = self.admin_token.lock().await;
        *slot = None;
        let grant = me.relay.admin_login(&me.account.mailbox, password).await?;
        *slot = Some(grant.token);
        Ok(grant.expires_in.min(900))
    }

    pub async fn admin_logout(&self) -> Result<()> {
        let me = self.session()?;
        let token = self.admin_token.lock().await.take();
        if let Some(token) = token {
            me.relay.admin_logout(&me.account.mailbox, &token).await?;
        }
        Ok(())
    }

    async fn admin_token(&self) -> Result<String> {
        self.admin_token
            .lock()
            .await
            .clone()
            .ok_or(Error::Input("请重新登录服务器管理"))
    }

    pub async fn admin_members(&self) -> Result<Vec<AdminMember>> {
        let me = self.session()?;
        let token = self.admin_token().await?;
        let mut members = Vec::new();
        let mut after = String::new();
        loop {
            let page = me
                .relay
                .admin_members(&me.account.mailbox, &token, &after)
                .await?;
            let last = page.len() < 100;
            for member in page {
                if member.mailbox_id <= after || Uuid::parse_str(&member.mailbox_id).is_err() {
                    return Err(Error::Input("服务器成员数据异常"));
                }
                after.clone_from(&member.mailbox_id);
                members.push(member);
            }
            if last {
                return Ok(members);
            }
        }
    }

    pub async fn remove_member(&self, id: &str) -> Result<()> {
        let me = self.session()?;
        if id == me.account.mailbox.mailbox_id {
            return Err(Error::Input("不能移除管理员自己"));
        }
        Ok(me
            .relay
            .remove_member(&me.account.mailbox, &self.admin_token().await?, id)
            .await?)
    }

    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_owned();
        std::fs::create_dir_all(&dir)?;
        let db = Connection::open(dir.join("private-chat.sqlite"))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;",
        )?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        match version {
            0..=2 => {
                let tx = db.unchecked_transaction()?;
                tx.execute_batch(include_str!("schema.sql"))?;
                tx.execute_batch(
                    "ALTER TABLE contacts ADD COLUMN removed INTEGER NOT NULL DEFAULT 0",
                )?;
                tx.pragma_update(None, "user_version", 3)?;
                tx.commit()?;
            }
            3 => (),
            _ => return Err(Error::Input("客户端数据库版本较新，请更新本机应用")),
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS rooms(peer TEXT PRIMARY KEY,roster TEXT NOT NULL,status INTEGER NOT NULL,created INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS room_updates(room TEXT,recipient TEXT,packet BLOB,PRIMARY KEY(room,recipient));
CREATE TABLE IF NOT EXISTS room_proposals(room TEXT,candidate TEXT,requester TEXT,PRIMARY KEY(room,candidate));
CREATE TABLE IF NOT EXISTS room_files(file TEXT PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE, recipients INTEGER,author TEXT);
CREATE TABLE IF NOT EXISTS room_rejoin(room TEXT PRIMARY KEY, last_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS room_future(room TEXT, revision INTEGER, sender TEXT, mid TEXT, payload BLOB, expires INTEGER,PRIMARY KEY(room,sender,mid));
CREATE TABLE IF NOT EXISTS room_early(room TEXT, sender TEXT, mid TEXT, body TEXT, expires INTEGER, PRIMARY KEY(room,sender,mid));
CREATE TABLE IF NOT EXISTS room_sent(seq INTEGER REFERENCES messages(seq) ON DELETE CASCADE,recipient TEXT,PRIMARY KEY(seq,recipient));
CREATE TABLE IF NOT EXISTS peer_looks(peer TEXT PRIMARY KEY, look TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS look_cache(peer TEXT, outgoing INTEGER, tag TEXT, value TEXT, PRIMARY KEY(peer,outgoing,tag));
             CREATE INDEX IF NOT EXISTS incoming_unread ON messages(seq) WHERE unread=1 AND mine=0",
        )?;
        let existing: Option<Vec<u8>> = db
            .query_row("SELECT data FROM account", [], |row| row.get(0))
            .optional()?;
        let session = OnceLock::new();
        if let Some(raw) = existing {
            let _ = session.set(Session::from_account(serde_json::from_slice(&raw)?)?);
        }
        Ok(Self {
            db: Mutex::new(db),
            admin_token: tokio::sync::Mutex::new(None),
            dir,
            session,
            look: Default::default(),
            sync: Default::default(),
            transfers: Default::default(),
            slots: tokio::sync::Semaphore::new(2),
        })
    }
    fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.db.lock().map_err(|_| Error::Interrupted)
    }
    pub fn notification_key(&self) -> Option<i64> {
        let id = Uuid::parse_str(&self.session.get()?.account.mailbox.mailbox_id).ok()?;
        Some(id.as_u128() as i64)
    }
    pub fn is_registered(&self) -> bool {
        self.session.get().is_some()
    }
    fn session(&self) -> Result<&Session> {
        self.session
            .get()
            .ok_or(Error::Input("请先连接中继并创建设备信箱"))
    }
    pub async fn enroll(&self, url: &str, display: &str, token: &str) -> Result<()> {
        let _guard = self.sync.lock().await;
        if self.session.get().is_some() {
            return Err(Error::Input("本机已有独立身份"));
        }
        let name = name(display)?.to_owned();
        if !token.trim().is_empty() && token.trim().len() < 32 {
            return Err(Error::Input("请填写中继的设备接入密钥，至少 32 字节"));
        }
        let relay = RelayClient::new(url.trim())?;
        let origin = relay.base_url().to_string();
        if origin.len() > 512 {
            return Err(Error::Input("中继地址过长"));
        }
        let mailbox = relay.enroll(token.trim()).await?;
        let session = Session::from_account(Account {
            origin,
            name: name.into(),
            mailbox,
            identity: Identity::generate(),
        })?;
        self.db()?.execute(
            "INSERT INTO account(id,data) VALUES(1,?)",
            [serde_json::to_vec(&session.account)?],
        )?;
        self.session.set(session).map_err(|_| Error::Interrupted)
    }
    pub fn update_profile(&self, display: &str) -> Result<()> {
        let me = self.session()?;
        let label = name(display)?;
        let mut db = self.db()?;
        let mut current = me.account.name.write().map_err(|_| Error::Interrupted)?;
        let tx = db.transaction()?;
        // Change only the display name. Identity, bearer tokens and inbox cursor stay intact.
        let raw: Vec<u8> = tx.query_row("SELECT data FROM account WHERE id=1", [], |r| r.get(0))?;
        let mut account: Account = serde_json::from_slice(&raw)?;
        account.name = label.to_owned().into();
        tx.execute(
            "UPDATE account SET data=? WHERE id=1",
            [serde_json::to_vec(&account)?],
        )?;
        tx.execute(
            "UPDATE contact_requests SET label=? WHERE direction='out'",
            [label],
        )?;
        tx.commit()?;
        *current = label.to_owned();
        Ok(())
    }
    pub async fn sync_members(&self, list: bool) -> Result<Vec<ServerMember>> {
        let me = self.session()?;
        let account = &me.account;
        me.relay
            .heartbeat(&account.mailbox, &me.display_name()?, me.address.public_key)
            .await?;
        let mut members = Vec::new();
        if !list {
            return Ok(members);
        }
        let mut after = String::new();
        loop {
            let page = me.relay.members(&account.mailbox, &after).await?;
            if page.is_empty() {
                break;
            }
            let last = page.len() < 100;
            for member in page {
                let id =
                    Uuid::parse_str(&member.id).map_err(|_| Error::Input("无效的服务器成员"))?;
                if member.id <= after || member.id != id.to_string() || member.public_key == [0; 32]
                {
                    return Err(Error::Input("服务器成员数据异常"));
                }
                after = member.id.clone();
                let display_name = name(&member.name)?.to_string();
                let card = Card {
                    version: 2,
                    origin: account.origin.clone(),
                    name: display_name.clone(),
                    address: Address {
                        id,
                        public_key: member.public_key,
                    },
                };
                members.push(ServerMember {
                    address: card.address,
                    mailbox_id: member.id,
                    display_name,
                    online: member.online,
                    invite: format!("PC2-{}", B64.encode(serde_json::to_vec(&card)?)),
                });
            }
            if last {
                break;
            }
        }
        Ok(members)
    }
    pub fn invite(&self) -> Result<String> {
        let me = self.session()?;
        Ok(format!(
            "PC2-{}",
            B64.encode(serde_json::to_vec(&Card {
                version: 2,
                origin: me.account.origin.clone(),
                name: me.display_name()?,
                address: me.address
            })?)
        ))
    }
    pub fn add_contact(&self, invite: &str, nickname: &str) -> Result<String> {
        let me = self.session()?;
        let invalid = Error::Input("请粘贴有效的 PC2 地址卡");
        if invite.len() > 2048 {
            return Err(invalid);
        }
        let raw = B64
            .decode(invite.trim().strip_prefix("PC2-").unwrap_or_default())
            .map_err(|_| invalid)?;
        let card: Card = serde_json::from_slice(&raw)?;
        if card.version != 2 {
            return Err(Error::Input("地址卡版本不受支持，请更新双方客户端"));
        }
        if card.origin != me.account.origin {
            return Err(Error::Input("双方需要连接到同一个中继"));
        }
        if card.address.id == me.address.id || card.address.public_key == me.address.public_key {
            return Err(Error::Input("不能添加本机"));
        }
        let label = name(if nickname.trim().is_empty() {
            &card.name
        } else {
            nickname
        })?;
        let id = card.address.id.to_string();
        let db = self.db()?;
        let changed=db.execute("INSERT INTO contacts(peer,label,public) VALUES(?,?,?) ON CONFLICT(peer) DO UPDATE SET label=excluded.label,removed=0 WHERE contacts.public=excluded.public",params![id,label,card.address.public_key.as_slice()])?;
        if changed == 0 {
            return Err(Error::Input("该信箱的公钥发生变化，已拒绝覆盖原身份"));
        }
        db.execute(
            "INSERT INTO contact_requests(peer,label,public,direction,created_at) VALUES(?,?,?,'out',?) ON CONFLICT(peer) DO UPDATE SET label=excluded.label,public=excluded.public,direction='out',created_at=excluded.created_at",
            params![id, me.display_name()?, card.address.public_key.as_slice(), now()],
        )?;
        Ok(id)
    }
    pub fn remove_contact(&self, peer: &str) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        tx.execute("UPDATE rooms SET status=-1 WHERE peer=?", [peer])?;
        let active = self.transfers.lock().map_err(|_| Error::Interrupted)?;
        for id in active.keys() {
            if tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM messages WHERE peer=? AND file=?)",
                params![peer, id],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(Error::Input("请先暂停与该联系人的文件传输，再删除联系人"));
            }
        }
        // Keep the pinned identity and delivered history. Re-adding requires verification.
        let changed = tx.execute(
            "UPDATE contacts SET removed=1 WHERE peer=? AND removed=0",
            [peer],
        )?;
        if changed == 0 {
            return Err(Error::Input("该联系人已删除或不存在"));
        }
        tx.execute("DELETE FROM contact_requests WHERE peer=?", [peer])?;
        tx.execute("UPDATE pending SET packet=NULL WHERE peer=?", [peer])?;
        tx.execute(
            "UPDATE messages SET unread=0 WHERE peer=? AND unread=1",
            [peer],
        )?;
        let queued = {
            let mut q = tx.prepare("SELECT file FROM messages WHERE peer=? AND mine=1 AND state='queued' AND file IS NOT NULL")?;
            let rows = q.query_map([peer], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        tx.execute(
            "DELETE FROM messages WHERE peer=? AND mine=1 AND state='queued'",
            [peer],
        )?;
        let mut unused = Vec::new();
        for id in queued {
            if tx.execute("DELETE FROM files WHERE id=? AND outgoing=1 AND NOT EXISTS(SELECT 1 FROM messages WHERE file=?)", params![id,id])? > 0 {
                unused.push(id);
            }
        }
        tx.commit()?;
        drop(active);
        drop(db);
        for id in unused {
            let _ = std::fs::remove_file(self.path(&id, "out"));
            let _ = std::fs::remove_file(self.path(&id, "preview.jpg"));
        }
        Ok(())
    }
    pub fn accept_contact_request(&self, peer: &str) -> Result<()> {
        let db = self.db()?;
        let (label, public): (String, Vec<u8>) = db
            .query_row(
                "SELECT label,public FROM contact_requests WHERE peer=? AND direction='in'",
                [peer],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Input("该好友申请不存在或已处理"))?;
        let changed = db.execute(
            "INSERT INTO contacts(peer,label,public) VALUES(?,?,?) ON CONFLICT(peer) DO UPDATE SET removed=0,label=excluded.label WHERE contacts.removed=1 AND contacts.public=excluded.public",
            params![peer, label, public],
        )?;
        if changed == 0 {
            return Err(Error::Input("联系人已存在或该信箱的公钥发生变化"));
        }
        db.execute("DELETE FROM contact_requests WHERE peer=?", [peer])?;
        Ok(())
    }
    pub fn reject_contact_request(&self, peer: &str) -> Result<()> {
        self.db()?
            .execute("DELETE FROM contact_requests WHERE peer=?", [peer])?;
        Ok(())
    }
    fn address(db: &Connection, peer: &str) -> Result<Address> {
        let public_key = db
            .query_row(
                "SELECT public FROM contacts WHERE peer=? AND removed=0",
                [peer],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(Error::Input("请先添加联系人"))?;
        Ok(Address {
            id: Uuid::parse_str(peer).map_err(|_| Error::Input("无效的联系人"))?,
            public_key,
        })
    }
    pub fn set_look(&self, mailbox: &str, look: String) -> Result<()> {
        if self.session()?.account.mailbox.mailbox_id != mailbox || look.len() > 2048 {
            return Err(Error::Input("装扮信息无效"));
        }
        *self.look.lock().map_err(|_| Error::Interrupted)? = Some(look);
        Ok(())
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let Some(me) = self.session.get() else {
            return Ok(Snapshot::default());
        };
        let db = self.db()?;
        let mut stmt=db.prepare("SELECT c.peer,c.label,substr(m.body,1,70),m.at,(SELECT COUNT(*) FROM messages u WHERE u.peer=c.peer AND u.unread=1),(SELECT look FROM peer_looks p WHERE p.peer=c.peer) FROM contacts c LEFT JOIN messages m ON m.rowid=(SELECT max(rowid) FROM messages t WHERE t.peer=c.peer AND t.state<>'hidden') WHERE c.removed=0 ORDER BY m.rowid DESC,c.rowid DESC")?;
        let mut rows = stmt.query([])?;
        let mut contacts = Vec::new();
        while let Some(r) = rows.next()? {
            let mailbox_id: String = r.get(0)?;
            contacts.push(Contact {
                member_ids: Self::room_ids(&db, &mailbox_id)?,
                pending_members: Self::proposals(&db, &mailbox_id)?,
                pending_changes: if mailbox_id.starts_with("group:") {
                    db.query_row(
                        "SELECT count(*) FROM room_updates WHERE room=?",
                        [&mailbox_id],
                        |r| r.get(0),
                    )?
                } else {
                    0
                },
                members: Self::room_names(&db, &mailbox_id)?,
                mailbox_id,
                display_name: r.get(1)?,
                last: r.get::<_, Option<_>>(2)?.unwrap_or_default(),
                time: r.get::<_, Option<_>>(3)?.unwrap_or_default(),
                unread: r.get(4)?,
                look: r.get(5)?,
            });
        }
        let pending = db.query_row(
            "SELECT count(*) FROM pending WHERE packet IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let mut request_stmt = db.prepare(
            "SELECT peer,label,public,created_at FROM contact_requests WHERE direction='in' ORDER BY created_at DESC",
        )?;
        let request_rows = request_stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Vec<u8>>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        let mut requests = Vec::new();
        for row in request_rows {
            let (mailbox_id, display_name, public_key, time) = row?;
            let _address = Address {
                id: Uuid::parse_str(&mailbox_id).map_err(|_| Error::Input("无效的好友申请"))?,
                public_key: public_key
                    .try_into()
                    .map_err(|_| Error::Input("无效的好友申请"))?,
            };
            requests.push(ContactRequest {
                members: vec![],
                mailbox_id,
                display_name,
                time,
            });
        }
        let mut q=db.prepare("SELECT r.peer,c.label,r.created FROM rooms r JOIN contacts c ON c.peer=r.peer WHERE r.status=0 ORDER BY r.created DESC")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            let mailbox_id: String = r.get(0)?;
            requests.push(ContactRequest {
                members: Self::room_names(&db, &mailbox_id)?,
                mailbox_id,
                display_name: r.get(1)?,
                time: r.get(2)?,
            });
        }
        Ok(Snapshot {
            relay_url: Some(me.account.origin.clone()),
            display_name: Some(me.display_name()?),
            mailbox_id: Some(me.account.mailbox.mailbox_id.clone()),
            contacts,
            requests,
            pending,
        })
    }
}

#[cfg(test)]
mod tests;
