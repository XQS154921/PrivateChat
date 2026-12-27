use super::*;
use private_chat_relay::{router, AppState, DEFAULT_STORAGE_QUOTA_BYTES};
use std::fs::{self, File};
use tempfile::TempDir;

const TOKEN: &str = "test-only-device-enrollment-00000000";
async fn devices() -> (TempDir, Client, Client, Client) {
    devices_with_admin("").await
}
async fn devices_with_admin(hash: &str) -> (TempDir, Client, Client, Client) {
    devices_with_relay(hash, |app| app).await
}
async fn devices_with_relay(
    hash: &str,
    wrap: impl FnOnce(axum::Router) -> axum::Router,
) -> (TempDir, Client, Client, Client) {
    let dir = TempDir::new().unwrap();
    let state = AppState::new(dir.path(), TOKEN.into(), DEFAULT_STORAGE_QUOTA_BYTES)
        .await
        .unwrap()
        .with_admin_password_hash(hash)
        .unwrap();
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let app = wrap(router(state));
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let open = |name: &str| Client::open(dir.path().join(name)).unwrap();
    let (a, b, c) = (open("a"), open("b"), open("c"));
    for (client, name) in [(&a, "Windows"), (&b, "手机"), (&c, "平板")] {
        client.enroll(&url, name, TOKEN).await.unwrap();
    }
    (dir, a, b, c)
}
fn pair(a: &Client, b: &Client) -> (String, String) {
    let bid = a.add_contact(&b.invite().unwrap(), "").unwrap();
    let aid = b.add_contact(&a.invite().unwrap(), "").unwrap();
    // This helper models an already mutually exchanged card, not a pending request.
    a.db()
        .unwrap()
        .execute("DELETE FROM contact_requests WHERE direction='out'", [])
        .unwrap();
    b.db()
        .unwrap()
        .execute("DELETE FROM contact_requests WHERE direction='out'", [])
        .unwrap();
    (aid, bid)
}
async fn pending(client: &Client) -> Vec<crate::RelayMessage> {
    let me = client.session().unwrap();
    me.relay
        .poll_ciphertext(&me.account.mailbox, 0, 32)
        .await
        .unwrap()
        .messages
}
#[test]
fn history_pages_report_exact_boundary_and_refresh_without_gaps() {
    let dir = TempDir::new().unwrap();
    let client = Client::open(dir.path()).unwrap();
    client.db().unwrap().execute(
        "INSERT INTO contacts(peer,label,public) VALUES('peer','Peer',X'00'),('other','Other',X'00')",
        [],
    )
    .unwrap();
    let insert = |start: usize, end: usize| {
        let db = client.db().unwrap();
        for number in start..=end {
            for peer in ["peer", "other"] {
                db.execute(
                    "INSERT INTO messages(peer,mid,mine,body,at,state,unread,expires)
                    VALUES(?,?,0,?,0,'received',1,0)",
                    params![peer, number.to_string(), number.to_string()],
                )
                .unwrap();
            }
        }
    };
    let bodies = |page: &HistoryPage| {
        page.messages
            .iter()
            .map(|message| message.body.parse::<usize>().unwrap())
            .collect::<Vec<_>>()
    };

    insert(1, 60);
    let initial = client.history_page("peer", None, None).unwrap();
    assert_eq!(bodies(&initial), (1..=60).collect::<Vec<_>>());
    assert!(!initial.has_older);

    insert(61, 120);
    let latest = client.history_page("peer", None, None).unwrap();
    assert_eq!(bodies(&latest), (61..=120).collect::<Vec<_>>());
    assert!(latest.has_older);

    let first_loaded = latest.messages[0].seq;
    let older = client
        .history_page("peer", Some(first_loaded), None)
        .unwrap();
    assert_eq!(bodies(&older), (1..=60).collect::<Vec<_>>());
    assert!(!older.has_older);

    insert(121, 181);
    let refreshed = client
        .history_page("peer", None, Some(first_loaded))
        .unwrap();
    assert_eq!(bodies(&refreshed), (61..=181).collect::<Vec<_>>());
    assert!(refreshed.has_older);
}

#[tokio::test]
async fn pinned_device_outbox_ack_and_replay_survive_restart() {
    let (dir, a, b, _) = devices().await;
    let invitation = b.invite().unwrap();
    let bid = a.add_contact(&invitation, "").unwrap();
    let aid = b.add_contact(&a.invite().unwrap(), "").unwrap();
    a.db()
        .unwrap()
        .execute("DELETE FROM contact_requests WHERE direction='out'", [])
        .unwrap();
    b.db()
        .unwrap()
        .execute("DELETE FROM contact_requests WHERE direction='out'", [])
        .unwrap();
    let text = "设备之间的秘密文字，不应出现在中继的消息里";
    assert!(b.add_contact(&invitation, "").is_err());
    let card_bytes = B64
        .decode(invitation.strip_prefix("PC2-").unwrap())
        .unwrap();
    let card: Card = serde_json::from_slice(&card_bytes).unwrap();
    assert_eq!(card.version, 2);
    let mut fake = card;
    fake.version = 1;
    assert!(a
        .add_contact(
            &format!("PC2-{}", B64.encode(serde_json::to_vec(&fake).unwrap())),
            ""
        )
        .is_err());
    fake.version = 2;
    fake.address.public_key = Identity::generate().address(fake.address.id).public_key;
    assert!(a
        .add_contact(
            &format!("PC2-{}", B64.encode(serde_json::to_vec(&fake).unwrap())),
            ""
        )
        .is_err());
    let seq = a.queue_text(&bid, text).unwrap();
    drop(a);
    let a = Client::open(dir.path().join("a")).unwrap();
    assert!(a
        .history(&bid, None)
        .unwrap()
        .iter()
        .any(|m| m.seq == seq && m.state == "queued"));
    a.poll().await.unwrap();
    let wire = B64.decode(&pending(&b).await[0].ciphertext_b64).unwrap();
    assert!(!wire.windows(text.len()).any(|p| p == text.as_bytes()));
    drop(b);
    let b = Client::open(dir.path().join("b")).unwrap();
    assert_eq!(b.invite().unwrap(), invitation);
    assert_eq!(b.poll().await.unwrap(), 1);
    assert!(pending(&b).await.is_empty());
    let me = a.session().unwrap();
    let mut bad = wire.clone();
    *bad.last_mut().unwrap() ^= 1;
    for bytes in [wire, bad] {
        me.relay
            .send_ciphertext(&me.account.mailbox, &bid, &bytes)
            .await
            .unwrap();
    }
    assert_eq!(b.poll().await.unwrap(), 0);
    let history = b.history(&aid, None).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].body, text);
    assert_eq!(b.snapshot().unwrap().contacts[0].unread, 1);
    b.mark_read(&aid, history[0].seq).unwrap();
    assert_eq!(b.snapshot().unwrap().contacts[0].unread, 0);
    let serial = serde_json::to_string(&b.snapshot().unwrap()).unwrap();
    let card = String::from_utf8(card_bytes).unwrap();
    for value in [serial, card] {
        assert!(!value.contains(&b.session().unwrap().account.mailbox.read_token));
        assert!(!value.contains(&b.session().unwrap().account.mailbox.write_token));
        assert!(!value.contains("identity"));
        assert!(!value.contains(TOKEN));
    }
}
#[tokio::test]
async fn one_sided_card_add_delivers_a_request_the_recipient_can_accept() {
    let (_dir, a, b, _) = devices().await;
    let _bid = a.add_contact(&b.invite().unwrap(), "").unwrap();
    a.poll().await.unwrap();
    let packet = B64.decode(&pending(&b).await[0].ciphertext_b64).unwrap();
    let sender = crate::crypto::Address {
        id: Identity::sender_hint(&packet).unwrap(),
        public_key: Identity::sender_public_hint(&packet).unwrap().unwrap(),
    };
    let receiver = b.session().unwrap();
    let plain = receiver
        .account
        .identity
        .open(
            receiver.address.id,
            sender,
            &receiver.account.origin,
            &packet,
        )
        .unwrap();
    assert!(String::from_utf8_lossy(&plain).contains("ContactRequest"));
    assert_eq!(b.poll().await.unwrap(), 1);
    let request = b.snapshot().unwrap().requests.into_iter().next().unwrap();
    assert_eq!(
        request.mailbox_id,
        a.session().unwrap().address.id.to_string()
    );
    b.accept_contact_request(&request.mailbox_id).unwrap();
    assert!(b.snapshot().unwrap().requests.is_empty());
    let seq = a
        .queue_text(
            &b.session().unwrap().address.id.to_string(),
            "连接申请已通过后再加密聊天",
        )
        .unwrap();
    a.send_text(seq).await.unwrap();
    assert_eq!(b.poll().await.unwrap(), 1);
    assert_eq!(
        b.history(&request.mailbox_id, None).unwrap()[0].body,
        "连接申请已通过后再加密聊天"
    );
}
fn file_id(c: &Client, peer: &str) -> String {
    c.history(peer, None)
        .unwrap()
        .last()
        .unwrap()
        .file
        .as_ref()
        .unwrap()
        .id
        .clone()
}
fn remote_id(c: &Client, id: &str) -> String {
    c.db()
        .unwrap()
        .query_row("SELECT remote FROM files WHERE id=?", [id], |r| r.get(0))
        .unwrap()
}
#[tokio::test]
async fn selected_devices_receive_one_encrypted_object_then_sender_can_revoke_the_next() {
    let (dir, a, b, c) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let (_, cid) = pair(&a, &c);
    let input = dir.path().join("sample.dat");
    let data = b"file content is only visible to selected contacts";
    fs::write(&input, data).unwrap();
    let send = |peers: &[String]| {
        a.stage(
            peers,
            File::open(&input).unwrap(),
            data.len() as u64,
            "私密文档.bin".into(),
            false,
        )
        .unwrap()
    };
    let id = send(&[bid.clone(), cid.clone()]);
    a.run_transfer(&id).await.unwrap();
    let envelope = B64.decode(&pending(&b).await[0].ciphertext_b64).unwrap();
    assert!(!envelope
        .windows("私密文档.bin".len())
        .any(|v| v == "私密文档.bin".as_bytes()));
    assert!(!envelope.windows(data.len()).any(|v| v == data));
    let remote = remote_id(&a, &id);
    let sender = a.session().unwrap();
    let status = || sender.relay.file_status(&sender.account.mailbox, &remote);
    let receiver = b.session().unwrap();
    let wire = receiver
        .relay
        .download_chunk(&receiver.account.mailbox, &remote, 0, data.len() as u32)
        .await
        .unwrap();
    assert_ne!(wire, data);
    assert_eq!(b.poll().await.unwrap(), 1);
    assert_eq!(c.poll().await.unwrap(), 1);
    let bid_file = file_id(&b, &aid);
    let json = serde_json::to_string(&b.history(&aid, None).unwrap()).unwrap();
    assert!(!json.contains("key") && !json.contains("tags"));
    assert!(b.saved_file(&bid_file).is_err());
    assert!(b.revoke(&bid_file).await.is_err());
    b.run_transfer(&bid_file).await.unwrap();
    assert_eq!(
        fs::read(b.saved_file(&bid_file).unwrap().path).unwrap(),
        data
    );
    let partial = status().await.unwrap();
    assert!(!partial.deleted);
    assert_eq!(
        partial
            .recipients
            .unwrap()
            .iter()
            .filter(|r| r.completed)
            .count(),
        1
    );
    c.run_transfer(&file_id(&c, &aid)).await.unwrap();
    assert!(status().await.unwrap().deleted);
    let next = send(&[bid]);
    a.run_transfer(&next).await.unwrap();
    assert_eq!(b.poll().await.unwrap(), 1);
    assert_eq!(c.poll().await.unwrap(), 0);
    a.revoke(&next).await.unwrap();
    let revoked = file_id(&b, &aid);
    assert!(b.run_transfer(&revoked).await.is_err());
    assert!(b.saved_file(&revoked).is_err());
}
#[tokio::test]
async fn receive_reports_streamed_bytes_before_first_checkpoint() {
    let (dir, a, b, _) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let bytes = vec![17; 1024 * 1024];
    let path = dir.path().join("input");
    fs::write(&path, &bytes).unwrap();
    let id = a
        .stage(
            &[bid],
            File::open(path).unwrap(),
            bytes.len() as u64,
            "photo.jpg".into(),
            true,
        )
        .unwrap();
    a.run_transfer(&id).await.unwrap();
    b.poll().await.unwrap();
    let offered = file_id(&b, &aid);
    let mut saw_partial = false;
    let receive = b.run_transfer(&offered);
    tokio::pin!(receive);
    loop {
        tokio::select! {
            result = &mut receive => { result.unwrap(); break; }
            _ = tokio::task::yield_now() => {
                let db = b.db().unwrap();
                let view = b.file_view(&db, offered.clone()).unwrap();
                if view.active && view.progress > 0 && view.progress < view.size {
                    let durable: u64 = db.query_row("SELECT progress FROM files WHERE id=?", [&offered], |row| row.get(0)).unwrap();
                    assert_eq!(durable, 0);
                    saw_partial = true;
                }
            }
        }
    }
    assert!(
        saw_partial,
        "single-chunk receive jumped directly from zero to complete"
    );
    assert_eq!(
        fs::read(b.saved_file(&offered).unwrap().path).unwrap(),
        bytes
    );
}
#[tokio::test]
async fn second_request_starts_while_first_chunk_is_in_flight() {
    use axum::extract::Request;
    use axum::middleware::{from_fn, Next};
    use std::sync::Arc;
    use tokio::time::{timeout, Duration};
    let second = Arc::new(tokio::sync::Notify::new());
    let (dir, a, b, _) = devices_with_relay("", |app| {
        app.layer(from_fn(move |req: Request, next: Next| {
            let second = second.clone();
            async move {
                if req.method() == "GET" {
                    let path = req.uri().path();
                    if path.ends_with("/chunks/0") {
                        timeout(Duration::from_secs(5), second.notified())
                            .await
                            .expect("serialized downloads");
                    } else if path.ends_with("/chunks/1") {
                        second.notify_one();
                    }
                }
                next.run(req).await
            }
        }))
    })
    .await;
    let (aid, bid) = pair(&a, &b);
    let mut bytes = vec![23; crate::FILE_CHUNK_BYTES as usize];
    bytes.extend_from_slice(b"last chunk");
    let path = dir.path().join("input");
    fs::write(&path, &bytes).unwrap();
    let id = a
        .stage(
            &[bid],
            File::open(path).unwrap(),
            bytes.len() as u64,
            "file.bin".into(),
            false,
        )
        .unwrap();
    a.run_transfer(&id).await.unwrap();
    b.poll().await.unwrap();
    let offered = file_id(&b, &aid);
    b.run_transfer(&offered).await.unwrap();
    assert_eq!(
        fs::read(b.saved_file(&offered).unwrap().path).unwrap(),
        bytes
    );
}
#[tokio::test]
async fn interrupted_multi_chunk_receive_resumes_at_durable_boundary() {
    let (dir, a, b, _) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let bytes = vec![91; crate::FILE_CHUNK_BYTES as usize + 57];
    let path = dir.path().join("input");
    fs::write(&path, &bytes).unwrap();
    let id = a
        .stage_with_thumbnail(
            &[bid],
            File::open(&path).unwrap(),
            bytes.len() as u64,
            "photo.jpg".into(),
            true,
            Some(b"tiny-preview"),
        )
        .unwrap();
    a.run_transfer(&id).await.unwrap();
    b.poll().await.unwrap();
    let offered = file_id(&b, &aid);
    assert_eq!(
        b.incoming_thumbnail(&offered).unwrap().unwrap(),
        b"tiny-preview"
    );
    fs::write(
        b.dir.join(format!("{offered}.part")),
        &bytes[..crate::FILE_CHUNK_BYTES as usize],
    )
    .unwrap();
    b.db()
        .unwrap()
        .execute(
            "UPDATE files SET state='partial', progress=? WHERE id=?",
            params![crate::FILE_CHUNK_BYTES, offered],
        )
        .unwrap();
    drop(b);
    let b = Client::open(dir.path().join("b")).unwrap();
    b.run_transfer(&offered).await.unwrap();
    let saved = b.saved_file(&offered).unwrap();
    assert!(saved.image);
    assert_eq!(fs::read(saved.path).unwrap(), bytes);
}
#[tokio::test]
async fn offline_outbox_and_unstarted_file_expire_after_seven_days() {
    let (dir, a, b, _) = devices().await;
    let (_, bid) = pair(&a, &b);
    let text = a.queue_text(&bid, "仅用于测试过期").unwrap();
    a.db()
        .unwrap()
        .execute(
            "UPDATE messages SET expires=? WHERE seq=?",
            params![now() - 1, text],
        )
        .unwrap();
    assert!(matches!(
        a.send_text(text).await,
        Err(Error::Input("此消息已过期或已经发送"))
    ));
    assert!(pending(&b).await.is_empty());
    let path = dir.path().join("input");
    fs::write(&path, b"file").unwrap();
    let file = a
        .stage(
            std::slice::from_ref(&bid),
            File::open(&path).unwrap(),
            4,
            "file.bin".into(),
            false,
        )
        .unwrap();
    a.db()
        .unwrap()
        .execute(
            "UPDATE files SET expires=? WHERE id=?",
            params![now() - 1, file],
        )
        .unwrap();
    assert!(a
        .history(&bid, None)
        .unwrap()
        .iter()
        .any(|m| m.state == "expired"));
    assert!(matches!(
        a.run_transfer(&file).await,
        Err(Error::Input("文件未送达且已超过 7 天，请重新发送"))
    ));
    let peer = a
        .db()
        .unwrap()
        .query_row("SELECT peer FROM messages WHERE file=?", [file], |r| {
            r.get::<_, String>(0)
        })
        .unwrap();
    assert_eq!(
        a.history(&peer, None)
            .unwrap()
            .iter()
            .find(|m| m.file.is_some())
            .unwrap()
            .file
            .as_ref()
            .unwrap()
            .state,
        "expired"
    );
    assert!(pending(&b).await.is_empty());
}

#[tokio::test]
async fn open_relay_discovers_members_without_trusting_their_keys() {
    let dir = TempDir::new().unwrap();
    let state = AppState::new(dir.path(), String::new(), DEFAULT_STORAGE_QUOTA_BYTES)
        .await
        .unwrap();
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, router(state)).await.unwrap() });
    let a = Client::open(dir.path().join("a")).unwrap();
    let b = Client::open(dir.path().join("b")).unwrap();
    a.enroll(&url, "甲", "").await.unwrap();
    b.enroll(&url, "乙", "").await.unwrap();
    a.sync_members(false).await.unwrap();
    let rows = b.sync_members(true).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.online));
    let row = rows.iter().find(|row| row.display_name == "甲").unwrap();
    assert_eq!(row.invite, a.invite().unwrap());
    assert!(a.update_profile("  ").is_err());
    a.update_profile("小甲").unwrap();
    a.sync_members(false).await.unwrap();
    let updated = b.sync_members(true).await.unwrap();
    let updated = updated.iter().find(|m| m.display_name == "小甲").unwrap();
    assert_eq!(row.mailbox_id, updated.mailbox_id);
    let reopened = Client::open(dir.path().join("a")).unwrap();
    assert_eq!(
        reopened.snapshot().unwrap().display_name.as_deref(),
        Some("小甲")
    );
    assert_eq!(updated.invite, reopened.invite().unwrap());
    let id = b.add_contact(&row.invite, "").unwrap();
    assert!(b.queue_text(&id, "hello").is_ok());
}

#[test]
fn archive_is_readable_complete_and_does_not_include_private_tables() {
    use std::io::{Cursor, Read};
    let dir = TempDir::new().unwrap();
    let client = Client::open(dir.path()).unwrap();
    assert!(!client.has_messages("a").unwrap());
    let id = Uuid::new_v4().to_string();
    {
        let db = client.db().unwrap();
        db.execute_batch("INSERT INTO contacts(peer,label,public) VALUES('a','<甲>',X'00'),('b','乙',X'00');
            INSERT INTO account(id,data) VALUES(1,'secret-value');
            INSERT INTO messages(peer,mid,mine,body,at,state,expires) VALUES('b','x',1,'<script>alert(1)</script>',1,'sent',1);").unwrap();
        for i in 1..=65 {
            db.execute("INSERT INTO messages(peer,mid,mine,body,at,state,expires,unread) VALUES('a',?,0,?,0,'received',1,1)",
                params![i.to_string(),format!("消息{i}")]).unwrap();
        }
        db.execute(
            "INSERT INTO files(id,outgoing,descriptor,state) VALUES(?,0,?,'received')",
            params![
                id,
                serde_json::to_vec(
                    &crate::crypto::Attachment::stage(
                        &b"test"[..],
                        Vec::new(),
                        "file.txt".into(),
                        4,
                        false
                    )
                    .unwrap()
                )
                .unwrap()
            ],
        )
        .unwrap();
        db.execute("INSERT INTO messages(peer,mid,mine,body,at,state,expires,file) VALUES('a','file',0,'../奇怪.txt',0,'received',1,?)",[&id]).unwrap();
    }
    let path = client.dir.join(format!("{id}.received"));
    fs::write(&path, b"test").unwrap();
    assert_eq!(client.unread_summary().unwrap(), (65, 66));
    let page = client.search_history("a", None, "消息", false).unwrap();
    assert_eq!(page.messages.len(), 60);
    assert!(page.has_older);
    let older = client
        .search_history("a", Some(page.messages[0].seq), "消息", false)
        .unwrap();
    assert_eq!(older.messages.len(), 5);
    assert!(!older.has_older);
    assert_eq!(
        client
            .search_history("a", None, "奇怪.TXT", true)
            .unwrap()
            .messages
            .len(),
        1
    );
    for (peer, term, files) in [("b", "", true), ("a", "%", false), ("a", "script", false)] {
        assert!(client
            .search_history(peer, None, term, files)
            .unwrap()
            .messages
            .is_empty());
    }
    let mut other = Vec::new();
    assert!(client.export_chat("", &mut other, true).is_err());
    assert!(other.is_empty());
    client.export_chat("b", &mut other, true).unwrap();
    let mut other = zip::ZipArchive::new(Cursor::new(other)).unwrap();
    assert_eq!(other.len(), 1);
    let mut page = String::new();
    other
        .by_name("index.html")
        .unwrap()
        .read_to_string(&mut page)
        .unwrap();
    assert!(
        page.contains("&lt;script&gt;") && !page.contains("消息65") && !page.contains("奇怪.txt")
    );
    for (include, present) in [(true, true), (false, true), (true, false)] {
        if !present {
            fs::remove_file(&path).unwrap();
        }
        let mut output = Vec::new();
        let summary = client.export_chat("a", &mut output, include).unwrap();
        let json = serde_json::to_value(summary).unwrap();
        assert_eq!(json["chats"], 1);
        assert_eq!(json["messages"], 66);
        let copied = include && present;
        assert_eq!(json["files"], usize::from(copied));
        assert_eq!(json["skipped"], usize::from(!copied));
        let mut archive = zip::ZipArchive::new(Cursor::new(output)).unwrap();
        assert_eq!(archive.len(), 1 + usize::from(copied));
        let mut html = String::new();
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            assert!(file.enclosed_name().is_some());
            if file.name().ends_with(".html") {
                file.read_to_string(&mut html).unwrap();
            } else {
                assert_eq!(file.name(), "files/67.txt");
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes).unwrap();
                assert_eq!(bytes, b"test");
            }
        }
        assert!(html.contains("&lt;甲&gt;") && !html.contains("alert(1)") && !html.contains("乙"));
        assert!(!html.contains("secret-value") && !html.contains("<script>"));
        assert!(html.contains("消息1</p>") && html.contains("消息65</p>"));
        assert_eq!(html.contains("files/67.txt"), copied);
    }
    assert_eq!(
        client
            .db()
            .unwrap()
            .query_row("SELECT sum(unread) FROM messages", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        65
    );
    client.mark_read("a", 66).unwrap();
    assert_eq!(client.unread_summary().unwrap(), (0, 0));
}

#[tokio::test]
async fn text_recall_is_authenticated_scoped_and_survives_offline_delivery() {
    let (_dir, a, b, c) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let (_, cid) = pair(&a, &c);
    let seq = a.queue_text(&bid, "旧内容").unwrap();
    assert!(a.recall_text(&bid, seq).await.is_err());
    a.send_text(seq).await.unwrap();
    assert!(a.recall_text(&cid, seq).await.is_err());
    a.recall_text(&bid, seq).await.unwrap();
    b.poll().await.unwrap();
    let msgs = b.history(&aid, None).unwrap();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0].state, "recalled");
    assert_eq!(b.unread_summary().unwrap().0, 0);
    assert!(b.recall_text(&aid, msgs[0].seq).await.is_err());
    let seq = a.queue_text(&bid, "稍后删除").unwrap();
    a.send_text(seq).await.unwrap();
    b.poll().await.unwrap();
    let last = b.history(&aid, None).unwrap().pop().unwrap();
    assert!(b.hide_text(&aid, &[last.seq, 99999]).is_err());
    assert_eq!(b.unread_summary().unwrap().0, 1);
    b.hide_text(&aid, &[last.seq]).unwrap();
    a.recall_text(&bid, seq).await.unwrap();
    b.poll().await.unwrap();
    assert_eq!(b.history(&aid, None).unwrap().len(), 1);
    assert_eq!(b.unread_summary().unwrap().0, 0);
    assert!(!a
        .snapshot()
        .unwrap()
        .contacts
        .iter()
        .any(|x| x.last == "稍后删除"));
}

#[tokio::test]
async fn different_devices_can_login_and_logout_independently() {
    let password = "server administrator test phrase";
    let hash = private_chat_relay::hash_admin_password(password).unwrap();
    let (_dir, a, b, c) = devices_with_admin(&hash).await;
    let cid = c.snapshot().unwrap().mailbox_id.unwrap();
    assert!(a.admin_members().await.is_err());
    assert!(b.admin_login("invalid").await.is_err());
    assert!(b.remove_member(&cid).await.is_err());
    assert_eq!(a.admin_login(password).await.unwrap(), 900);
    assert_eq!(b.admin_login(password).await.unwrap(), 900);
    assert_eq!(a.admin_members().await.unwrap().len(), 3);
    a.admin_logout().await.unwrap();
    assert!(a.admin_members().await.is_err());
    b.remove_member(&cid).await.unwrap();
    assert_eq!(b.admin_members().await.unwrap().len(), 2);
    assert!(c.admin_login(password).await.is_err());
    b.admin_logout().await.unwrap();
    assert!(b.admin_members().await.is_err());
}

#[tokio::test]
async fn removing_contact_stops_delivery_but_keeps_history_and_other_recipients() {
    let (dir, a, b, c) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let (aid_c, cid) = pair(&a, &c);
    b.send_text(b.queue_text(&aid, "保留").unwrap())
        .await
        .unwrap();
    assert_eq!(a.poll().await.unwrap(), 1);
    let seq = a.queue_text(&bid, "取消").unwrap();
    let shared = a
        .stage(
            &[bid.clone(), cid.clone()],
            &b"shared"[..],
            6,
            "photo.png".into(),
            false,
        )
        .unwrap();
    let single = a
        .stage(
            std::slice::from_ref(&bid),
            &b"only"[..],
            4,
            "only.txt".into(),
            false,
        )
        .unwrap();
    a.remove_contact(&bid).unwrap();
    drop(a);
    let a = Client::open(dir.path().join("a")).unwrap();
    let contacts = a.snapshot().unwrap().contacts;
    assert_eq!(contacts.len(), 1);
    assert_eq!(contacts[0].mailbox_id, cid);
    assert_eq!(a.unread_summary().unwrap().0, 0);
    assert!(a.send_text(seq).await.is_err());
    assert!(a.queue_text(&bid, "拒绝").is_err());
    assert!(!a.path(&single, "out").exists());
    a.run_transfer(&shared).await.unwrap();
    assert_eq!(c.poll().await.unwrap(), 1);
    assert_eq!(c.history(&aid_c, None).unwrap()[0].body, "photo.png");
    assert!(pending(&b).await.is_empty());
    b.send_text(b.queue_text(&aid, "忽略").unwrap())
        .await
        .unwrap();
    assert_eq!(a.poll().await.unwrap(), 0);
    assert_eq!(a.snapshot().unwrap().pending, 0);
    assert!(pending(&a).await.is_empty());
    a.add_contact(&b.invite().unwrap(), "").unwrap();
    let history = a.history(&bid, None).unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].body, "保留");
    assert!(a.queue_text(&bid, "重新添加").is_ok());
}

#[tokio::test]
async fn version_two_contacts_upgrade_and_can_accept_a_new_request_after_removal() {
    let (dir, a, b, _) = devices().await;
    let (aid, bid) = pair(&a, &b);
    a.db()
        .unwrap()
        .execute_batch("ALTER TABLE contacts DROP COLUMN removed; PRAGMA user_version=2;")
        .unwrap();
    drop(a);
    let a = Client::open(dir.path().join("a")).unwrap();
    a.remove_contact(&bid).unwrap();
    assert!(a.snapshot().unwrap().contacts.is_empty());
    b.remove_contact(&aid).unwrap();
    b.add_contact(&a.invite().unwrap(), "").unwrap();
    b.poll().await.unwrap();
    assert_eq!(a.poll().await.unwrap(), 1);
    assert_eq!(a.snapshot().unwrap().requests[0].mailbox_id, bid);
    a.accept_contact_request(&bid).unwrap();
    let restored = a.snapshot().unwrap();
    assert_eq!(restored.contacts[0].mailbox_id, bid);
}

#[tokio::test]
async fn backup_switch_and_restore_preserves_identity_and_files() {
    let (dir, a, b, _) = devices().await;
    let (_, bid) = pair(&a, &b);
    a.queue_text(&bid, "backup-test").unwrap();
    let photo = format!("{}.received", Uuid::new_v4());
    let data = vec![42u8; 1024 * 1024 + 21];
    fs::write(a.dir.join(&photo), &data).unwrap();
    let profiles = Profiles::open(dir.path().join("b")).unwrap();
    let start = profiles.current().snapshot().unwrap().mailbox_id;
    let password = "test-only-passphrase";
    let mut bytes = Vec::new();
    a.backup(&mut bytes, password, "{}", true, true).unwrap();
    assert!(profiles.restore(&bytes[..], "incorrect-password").is_err());
    assert!(profiles
        .restore(&bytes[..bytes.len() - 1], password)
        .is_err());
    assert_eq!(profiles.current().snapshot().unwrap().mailbox_id, start);
    assert_eq!(profiles.restore(&bytes[..], password).unwrap(), "{}");
    let restored = profiles.current();
    assert_eq!(restored.invite().unwrap(), a.invite().unwrap());
    assert!(restored.has_messages(&bid).unwrap());
    assert_eq!(fs::read(restored.dir.join(&photo)).unwrap(), data);
    assert_eq!(profiles.list().unwrap().len(), 2);
    assert!(profiles.switch("../a").is_err());
    let staged = a
        .stage(
            std::slice::from_ref(&bid),
            &b"sample"[..],
            6,
            "file.txt".into(),
            false,
        )
        .unwrap();
    for history in [true, false] {
        let mut compact = Vec::new();
        a.backup(&mut compact, password, "{}", history, false)
            .unwrap();
        assert!(compact.len() < bytes.len());
        profiles.restore(&compact[..], password).unwrap();
        let profile = profiles.current();
        assert_eq!(profile.has_messages(&bid).unwrap(), history);
        assert_eq!(profile.snapshot().unwrap().contacts.len(), 1);
        assert!(!profile.dir.join(&photo).exists());
        if history {
            assert_eq!(
                profile
                    .file_view(&profile.db().unwrap(), staged.clone())
                    .unwrap()
                    .state,
                "excluded"
            );
        }
        assert!(a.has_messages(&bid).unwrap());
        assert!(a.dir.join(&photo).exists());
    }
    profiles.switch("default").unwrap();
    assert_eq!(
        Profiles::open(dir.path().join("b"))
            .unwrap()
            .current()
            .snapshot()
            .unwrap()
            .mailbox_id,
        start
    );
}

#[tokio::test]
async fn decorations_travel_with_authenticated_messages() {
    let (_dir, a, b, _) = devices().await;
    let (aid, bid) = pair(&a, &b);
    let style = r#"{"skin":"blue"}"#;
    a.set_look(&aid, style.into()).unwrap();
    let seq = a.queue_text(&bid, "hello").unwrap();
    a.send_text(seq).await.unwrap();
    b.poll().await.unwrap();
    assert_eq!(
        b.snapshot().unwrap().contacts[0].look.as_deref(),
        Some(style)
    );
    assert!(a.look_update(&bid).unwrap().is_none());
    a.set_look(&aid, String::new()).unwrap();
    let seq = a.queue_text(&bid, "bye").unwrap();
    a.send_text(seq).await.unwrap();
    b.poll().await.unwrap();
    assert_eq!(b.snapshot().unwrap().contacts[0].look.as_deref(), Some(""));
    a.set_look(&aid, style.into()).unwrap();
    let (_, reference) = a.look_update(&bid).unwrap().unwrap();
    assert!(reference.starts_with('@'));
    let seq = a.queue_text(&bid, "back").unwrap();
    a.send_text(seq).await.unwrap();
    let reopened = Client::open(&b.dir).unwrap();
    reopened.poll().await.unwrap();
    assert_eq!(
        reopened.snapshot().unwrap().contacts[0].look.as_deref(),
        Some(style)
    );
    assert!(a.look_update(&bid).unwrap().is_none());
}

#[tokio::test]
async fn group_without_friendships() {
    let (dir, a, b, c) = devices().await;
    b.sync_members(false).await.unwrap();
    c.sync_members(false).await.unwrap();
    let bid = b.session().unwrap().address.id.to_string();
    let cid = c.session().unwrap().address.id.to_string();
    assert!(a
        .create_group("重复".into(), vec![bid.clone(), bid.clone()])
        .await
        .is_err());
    let (id, seq) = a
        .create_group("周末".into(), vec![bid.clone(), cid.clone()])
        .await
        .unwrap();
    a.send_text(seq).await.unwrap();
    b.poll().await.unwrap();
    assert!(b.snapshot().unwrap().contacts.is_empty());
    assert_eq!(b.snapshot().unwrap().requests[0].members.len(), 3);
    assert!(b.queue_text(&id, "未加入").is_err());
    b.respond_group(id.clone(), true).await.unwrap();
    assert!(b.queue_text(&cid, "私聊").is_err());
    b.send_text(b.queue_text(&id, "一起去吗").unwrap())
        .await
        .unwrap();
    c.poll().await.unwrap();
    c.respond_group(id.clone(), true).await.unwrap();
    a.poll().await.unwrap();
    for client in [&a, &c] {
        let h = client.history(&id, None).unwrap();
        assert_eq!(h.len(), 2);
        assert!(h[1].body.contains("手机") && h[1].body.ends_with("\n一起去吗"));
    }
    let reopened = Client::open(dir.path().join("c")).unwrap();
    assert_eq!(reopened.snapshot().unwrap().contacts[0].members.len(), 3);
    c.remove_contact(&id).unwrap();
    let (other, seq) = a.create_group("周末".into(), vec![bid, cid]).await.unwrap();
    a.send_text(seq).await.unwrap();
    c.poll().await.unwrap();
    c.respond_group(other.clone(), false).await.unwrap();
    assert!(c.snapshot().unwrap().contacts.is_empty());
    assert!(c.snapshot().unwrap().requests.is_empty());
    assert!(c.history(&other, None).unwrap().is_empty());
}

#[tokio::test]
async fn group_reply_before_invite_is_scoped_and_deduplicated() {
    use super::messages::{Content, Envelope};
    let (_dir, a, b, c) = devices().await;
    b.sync_members(false).await.unwrap();
    c.sync_members(false).await.unwrap();
    let bid = b.session().unwrap().address;
    let cid = c.session().unwrap().address;
    let (id, seq) = a
        .create_group("测试".into(), vec![bid.id.to_string(), cid.id.to_string()])
        .await
        .unwrap();
    let mid = Uuid::new_v4();
    let receive = |sender| {
        Client::receive_group(
            &c.db().unwrap(),
            c.session().unwrap(),
            sender,
            Envelope {
                mid,
                content: Content::GroupText {
                    group: id.clone(),
                    text: "先到的消息".into(),
                },
                look: None,
            },
        )
        .unwrap()
    };
    let outsider = Address {
        id: bid.id,
        public_key: [42; 32],
    };
    assert!(!receive(outsider));
    assert!(!receive(bid));
    assert!(c.snapshot().unwrap().requests.is_empty());
    a.send_text(seq).await.unwrap();
    c.poll().await.unwrap();
    assert!(!receive(bid));
    assert!(!receive(outsider));
    assert_eq!(c.unread_summary().unwrap().0, 0);
    c.respond_group(id.clone(), true).await.unwrap();
    assert_eq!(c.unread_summary().unwrap().0, 2);
    let h = c.history(&id, None).unwrap();
    assert_eq!(h.len(), 2);
    assert!(h[1].body.ends_with("先到的消息"));
    let seq = h[1].seq;
    assert_eq!(
        c.notification_preview(seq).unwrap(),
        Some(("测试".into(), "手机：先到的消息".into(), true))
    );
    c.notification_options(None, Some(false)).unwrap();
    assert!(!c.notification_preview(seq).unwrap().unwrap().2);
    c.notification_options(Some(false), None).unwrap();
    assert!(c.notification_preview(seq).unwrap().is_none());
    c.notification_options(Some(true), Some(true)).unwrap();
    c.mark_read(&id, seq).unwrap();
    assert!(c.notification_preview(seq).unwrap().is_none());
    assert_eq!(c.unread_summary().unwrap().0, 0);
}

#[tokio::test]
async fn group_member_changes_and_shared_attachments() {
    let (dir, a, b, c) = devices().await;
    let d = Client::open(dir.path().join("fourth")).unwrap();
    d.enroll(&a.session().unwrap().account.origin, "成员四", TOKEN)
        .await
        .unwrap();
    for user in [&b, &c, &d] {
        user.sync_members(false).await.unwrap();
    }
    let who = |u: &Client| u.session().unwrap().address.id.to_string();
    let (id, seq) = a
        .create_group("附件测试".into(), vec![who(&b), who(&c)])
        .await
        .unwrap();
    a.send_text(seq).await.unwrap();
    for user in [&b, &c] {
        user.poll().await.unwrap();
        user.respond_group(id.clone(), true).await.unwrap();
    }
    let data = b"example file";
    let upload = |u: &Client, image: bool| {
        u.stage_with_thumbnail(
            std::slice::from_ref(&id),
            &data[..],
            data.len() as u64,
            if image {
                "photo.jpg".into()
            } else {
                "file.txt".into()
            },
            image,
            image.then_some(&b"thumbnail"[..]),
        )
        .unwrap()
    };
    let file = upload(&b, false);
    b.run_transfer(&file).await.unwrap();
    let remote = remote_id(&b, &file);
    assert_eq!(
        b.history(&id, None)
            .unwrap()
            .last()
            .unwrap()
            .file
            .as_ref()
            .unwrap()
            .recipients,
        2
    );
    for user in [&a, &c] {
        user.poll().await.unwrap();
        let fid = file_id(user, &id);
        assert_eq!(remote_id(user, &fid), remote);
        assert!(user
            .history(&id, None)
            .unwrap()
            .last()
            .unwrap()
            .author
            .as_ref()
            .unwrap()
            .contains("手机"));
        user.run_transfer(&fid).await.unwrap();
        assert_eq!(fs::read(user.saved_file(&fid).unwrap().path).unwrap(), data);
    }
    assert!(b
        .change_group(id.clone(), "remove".into(), vec![who(&c)])
        .await
        .is_err());
    assert!(a
        .change_group(id.clone(), "remove".into(), vec![who(&a)])
        .await
        .is_err());
    b.change_group(id.clone(), "invite".into(), vec![who(&d)])
        .await
        .unwrap();
    a.poll().await.unwrap();
    assert_eq!(a.snapshot().unwrap().contacts[0].pending_members.len(), 1);
    assert!(d.snapshot().unwrap().requests.is_empty());
    let stale = upload(&c, false);
    a.change_group(id.clone(), "invite".into(), vec![who(&d)])
        .await
        .unwrap();
    d.poll().await.unwrap();
    d.respond_group(id.clone(), true).await.unwrap();
    assert_eq!(d.history(&id, None).unwrap().len(), 1);
    for user in [&b, &c] {
        user.poll().await.unwrap();
        assert_eq!(user.snapshot().unwrap().contacts[0].members.len(), 4);
    }
    assert!(c.run_transfer(&stale).await.is_err());
    let pic = upload(&d, true);
    d.run_transfer(&pic).await.unwrap();
    for user in [&a, &b, &c] {
        user.poll().await.unwrap();
        let fid = file_id(user, &id);
        assert_eq!(
            user.incoming_thumbnail(&fid).unwrap().unwrap(),
            b"thumbnail"
        );
        user.run_transfer(&fid).await.unwrap();
        assert_eq!(fs::read(user.saved_file(&fid).unwrap().path).unwrap(), data);
    }
    a.change_group(id.clone(), "remove".into(), vec![who(&c)])
        .await
        .unwrap();
    c.poll().await.unwrap();
    assert!(c.snapshot().unwrap().contacts.is_empty());
    assert!(c.queue_text(&id, "no permission").is_err());
    let stale = b.queue_text(&id, "成员尚未同步").unwrap();
    assert!(b.send_text(stale).await.is_err());
    assert!(pending(&c).await.is_empty());
    b.send_text(b.queue_text(&id, "新消息").unwrap())
        .await
        .unwrap();
    assert!(pending(&c).await.is_empty());
    let next = upload(&b, false);
    b.run_transfer(&next).await.unwrap();
    assert!(pending(&c).await.is_empty());
    a.change_group(id.clone(), "invite".into(), vec![who(&c)])
        .await
        .unwrap();
    c.poll().await.unwrap();
    c.respond_group(id.clone(), true).await.unwrap();
    assert_eq!(c.snapshot().unwrap().contacts[0].members.len(), 4);
    assert_eq!(c.unread_summary().unwrap().0, 1);
    assert!(!c
        .history(&id, None)
        .unwrap()
        .iter()
        .any(|m| m.body.ends_with("新消息")));
    let before = c.history(&id, None).unwrap().len();
    a.change_group(id.clone(), "remove".into(), vec![who(&c)])
        .await
        .unwrap();
    c.poll().await.unwrap();
    a.change_group(id.clone(), "invite".into(), vec![who(&c)])
        .await
        .unwrap();
    c.poll().await.unwrap();
    c.respond_group(id.clone(), false).await.unwrap();
    assert_eq!(c.history(&id, None).unwrap().len(), before);
}
