use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
};
use private_chat_relay::{router, AppState, CHUNK_SIZE, MAX_FILE_BYTES, RETENTION_SECONDS};
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

struct Client {
    id: String,
    read: String,
    write: String,
}
async fn setup() -> (TempDir, axum::Router) {
    let temp = TempDir::new().unwrap();
    let state = AppState::new(
        temp.path(),
        "0123456789abcdef0123456789abcdef".into(),
        12 * 1024 * 1024 * 1024,
    )
    .await
    .unwrap();
    (temp, router(state))
}
async fn call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Value,
    extra: Option<(&str, &str)>,
) -> (StatusCode, Value, axum::http::HeaderMap) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"))
    }
    if let Some((k, v)) = extra {
        builder = builder.header(k, v)
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let data = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let value = if data.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&data)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&data).into_owned()))
    };
    (status, value, headers)
}
async fn bytes_call(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: &str,
    data: &[u8],
) -> (StatusCode, Vec<u8>, axum::http::HeaderMap) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/octet-stream")
        .body(Body::from(data.to_vec()))
        .unwrap();
    let response = app.clone().oneshot(req).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = to_bytes(response.into_body(), CHUNK_SIZE as usize + 1)
        .await
        .unwrap()
        .to_vec();
    (status, body, headers)
}
async fn mailbox(app: &axum::Router) -> Client {
    let (s, v, _) = call(
        app,
        Method::POST,
        "/v1/mailboxes",
        None,
        json!({}),
        Some(("x-enrollment-token", "0123456789abcdef0123456789abcdef")),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    Client {
        id: v["mailbox_id"].as_str().unwrap().into(),
        read: v["read_token"].as_str().unwrap().into(),
        write: v["write_token"].as_str().unwrap().into(),
    }
}

#[tokio::test]
async fn enrollment_is_gated_and_health_is_available() {
    let (_temp, app) = setup().await;
    assert_eq!(
        call(&app, Method::GET, "/healthz", None, json!({}), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&app, Method::POST, "/v1/mailboxes", None, json!({}), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}
#[tokio::test]
async fn mailbox_tokens_are_separated_and_ack_deletes_message() {
    let (_temp, app) = setup().await;
    let sender = mailbox(&app).await;
    let receiver = mailbox(&app).await;
    let (s, _, _) = call(
        &app,
        Method::POST,
        &format!("/v1/mailboxes/{}/messages", receiver.id),
        Some(&sender.write),
        json!({"ciphertext_b64":"b3BhcXVl"}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (s, page, _) = call(
        &app,
        Method::GET,
        &format!("/v1/mailboxes/{}/messages?after=0", receiver.id),
        Some(&receiver.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(page["messages"].as_array().unwrap().len(), 1);
    assert_eq!(page["messages"][0]["ciphertext_b64"], "b3BhcXVl");
    let expiry = page["messages"][0]["expires_at"].as_i64().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!((expiry - (now + RETENTION_SECONDS)).abs() <= 2);
    let id = page["messages"][0]["message_id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v1/messages/{id}/ack"),
            Some(&sender.read),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v1/messages/{id}/ack"),
            Some(&receiver.read),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v1/mailboxes/{}/messages?after=0", receiver.id),
            Some(&receiver.read),
            json!({}),
            None
        )
        .await
        .1["messages"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            &format!("/v1/mailboxes/{}/messages", receiver.id),
            Some(&sender.write),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}
#[tokio::test]
async fn targeted_multi_recipient_file_survives_until_each_accepts_then_deletes() {
    let (_temp, app) = setup().await;
    let sender = mailbox(&app).await;
    let alice = mailbox(&app).await;
    let bob = mailbox(&app).await;
    let stranger = mailbox(&app).await;
    let (s, meta, _) = call(
        &app,
        Method::POST,
        "/v1/files",
        Some(&sender.write),
        json!({"total_size":5,"recipients":[alice.id,bob.id]}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{meta}");
    let file = meta["file_id"].as_str().unwrap();
    let expiry = meta["expires_at"].as_i64().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!((expiry - (now + RETENTION_SECONDS)).abs() <= 2);
    let (s, _, _) = bytes_call(
        &app,
        Method::PUT,
        &format!("/v1/files/{file}/chunks/0"),
        &sender.write,
        b"hello",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        bytes_call(
            &app,
            Method::GET,
            &format!("/v1/files/{file}/chunks/0"),
            &stranger.read,
            b""
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (s, data, _) = bytes_call(
        &app,
        Method::GET,
        &format!("/v1/files/{file}/chunks/0"),
        &alice.read,
        b"",
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(data, b"hello");
    let (s, v, _) = call(
        &app,
        Method::POST,
        &format!("/v1/files/{file}/complete"),
        Some(&alice.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["file_deleted"], false);
    assert_eq!(
        bytes_call(
            &app,
            Method::GET,
            &format!("/v1/files/{file}/chunks/0"),
            &alice.read,
            b""
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        bytes_call(
            &app,
            Method::GET,
            &format!("/v1/files/{file}/chunks/0"),
            &bob.read,
            b""
        )
        .await
        .0,
        StatusCode::OK
    );
    let (s, v, _) = call(
        &app,
        Method::POST,
        &format!("/v1/files/{file}/complete"),
        Some(&bob.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["file_deleted"], true);
    let (s, v, _) = call(
        &app,
        Method::GET,
        &format!("/v1/files/{file}/status"),
        Some(&sender.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["deleted"], true);
}
#[tokio::test]
async fn file_upload_is_resumable_idempotent_and_limited_to_ten_gib() {
    let (_temp, app) = setup().await;
    let sender = mailbox(&app).await;
    let receiver = mailbox(&app).await;
    let (s, meta, _) = call(
        &app,
        Method::POST,
        "/v1/files",
        Some(&sender.write),
        json!({"total_size":MAX_FILE_BYTES,"recipients":[receiver.id]}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(meta["chunk_size"], CHUNK_SIZE);
    assert_eq!(meta["chunk_count"], 1280);
    let id = meta["file_id"].as_str().unwrap();
    let (s, status, _) = call(
        &app,
        Method::GET,
        &format!("/v1/files/{id}/status"),
        Some(&sender.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(status["uploaded_chunks"].as_array().unwrap().len(), 0);
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v1/files",
            Some(&sender.write),
            json!({"total_size":MAX_FILE_BYTES+1,"recipients":[receiver.id]}),
            None
        )
        .await
        .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let (s, _, _) = call(
        &app,
        Method::POST,
        "/v1/files",
        Some(&sender.write),
        json!({"total_size":2*1024_u64*1024*1024+1,"recipients":[receiver.id]}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/v1/files/{id}"),
            Some(&sender.write),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v1/files",
            Some(&sender.write),
            json!({"total_size":2*1024_u64*1024*1024+1,"recipients":[receiver.id]}),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );
}
#[tokio::test]
async fn sender_can_revoke_file_for_every_recipient() {
    let (_temp, app) = setup().await;
    let sender = mailbox(&app).await;
    let receiver = mailbox(&app).await;
    let (s, meta, _) = call(
        &app,
        Method::POST,
        "/v1/files",
        Some(&sender.write),
        json!({"total_size":1,"recipients":[receiver.id]}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let id = meta["file_id"].as_str().unwrap();
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/v1/files/{id}"),
            Some(&receiver.write),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("/v1/files/{id}"),
            Some(&sender.write),
            json!({}),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (s, v, _) = call(
        &app,
        Method::GET,
        &format!("/v1/files/{id}/status"),
        Some(&receiver.read),
        json!({}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["deleted"], true);
}
#[tokio::test]
async fn upload_requires_exact_chunk_size_and_rejects_duplicate_changes() {
    let (_temp, app) = setup().await;
    let sender = mailbox(&app).await;
    let receiver = mailbox(&app).await;
    let (s, meta, _) = call(
        &app,
        Method::POST,
        "/v1/files",
        Some(&sender.write),
        json!({"total_size":3,"recipients":[receiver.id]}),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let id = meta["file_id"].as_str().unwrap();
    assert_eq!(
        bytes_call(
            &app,
            Method::PUT,
            &format!("/v1/files/{id}/chunks/0"),
            &sender.write,
            b"no"
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        bytes_call(
            &app,
            Method::PUT,
            &format!("/v1/files/{id}/chunks/0"),
            &sender.write,
            b"yes"
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        bytes_call(
            &app,
            Method::PUT,
            &format!("/v1/files/{id}/chunks/0"),
            &sender.write,
            b"bad"
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn member_visibility_requires_device_read_permission_and_expires() {
    let temp = TempDir::new().unwrap();
    let state = AppState::new(temp.path(), String::new(), 12 * 1024 * 1024 * 1024)
        .await
        .unwrap();
    let app = router(state);
    let (status, device, _) =
        call(&app, Method::POST, "/v1/mailboxes", None, json!({}), None).await;
    assert_eq!(status, StatusCode::CREATED);
    let read = device["read_token"].as_str();
    let profile = json!({"name":"甲","public_key":vec![1;32]});
    for token in [None, device["write_token"].as_str()] {
        assert_eq!(
            call(
                &app,
                Method::POST,
                "/v1/presence",
                token,
                profile.clone(),
                None
            )
            .await
            .0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(&app, Method::GET, "/v1/members", token, json!({}), None)
                .await
                .0,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        call(&app, Method::POST, "/v1/presence", read, profile, None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let bad = json!({"name":"甲","public_key":vec![2;32]});
    assert_eq!(
        call(&app, Method::POST, "/v1/presence", read, bad, None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let db = sqlx::SqlitePool::connect(&format!(
        "sqlite://{}",
        temp.path().join("relay.sqlite").display()
    ))
    .await
    .unwrap();
    sqlx::query("UPDATE members SET last_seen=0")
        .execute(&db)
        .await
        .unwrap();
    let (_, list, _) = call(&app, Method::GET, "/v1/members", read, json!({}), None).await;
    assert_eq!(
        list,
        json!([{"name":"甲","public_key":vec![1;32],"id":device["mailbox_id"],"online":false}])
    );
    let next = format!(
        "/v1/members?after={}",
        device["mailbox_id"].as_str().unwrap()
    );
    assert_eq!(
        call(&app, Method::GET, &next, read, json!({}), None)
            .await
            .1,
        json!([])
    );
}

#[tokio::test]
async fn administrator_revokes_only_the_selected_mailbox() {
    let (temp, original) = setup().await;
    let owner = mailbox(&original).await;
    let victim = mailbox(&original).await;
    let sender = mailbox(&original).await;
    let peer = mailbox(&original).await;
    let list = "/v1/admin/members";
    let target = format!("{list}/{}", victim.id);
    let get = |app, token| call(app, Method::GET, list, token, Value::Null, None);
    assert_eq!(
        get(&original, Some(&owner.read)).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    let state = AppState::new(temp.path(), String::new(), 12 * 1024 * 1024 * 1024)
        .await
        .unwrap();
    assert!(state.clone().with_admin_password_hash("invalid").is_err());
    let password = "test server administrator";
    let hash = private_chat_relay::hash_admin_password(password).unwrap();
    let app = router(state.with_admin_password_hash(&hash).unwrap());
    for (token, expected) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(owner.write.as_str()), StatusCode::UNAUTHORIZED),
        (Some(peer.read.as_str()), StatusCode::FORBIDDEN),
    ] {
        assert_eq!(get(&app, token).await.0, expected);
        assert_eq!(
            call(&app, Method::DELETE, &target, token, Value::Null, None)
                .await
                .0,
            expected
        );
    }
    let login = "/v1/admin/login";
    assert_eq!(
        call(
            &app,
            Method::POST,
            login,
            Some(&owner.read),
            json!({"password":"wrong"}),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, grant, headers) = call(
        &app,
        Method::POST,
        login,
        Some(&owner.read),
        json!({"password":password}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["cache-control"], "no-store");
    assert_eq!(grant["expires_in"], 900);
    let session = Some(("x-admin-session", grant["token"].as_str().unwrap()));
    assert_eq!(
        call(
            &app,
            Method::GET,
            list,
            Some(&peer.read),
            Value::Null,
            session
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let (status, other, _) = call(
        &app,
        Method::POST,
        login,
        Some(&peer.read),
        json!({"password":password}),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let other = Some(("x-admin-session", other["token"].as_str().unwrap()));
    assert_eq!(
        call(
            &app,
            Method::GET,
            list,
            Some(&peer.read),
            Value::Null,
            other
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v1/admin/logout",
            Some(&peer.read),
            Value::Null,
            other
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            list,
            Some(&peer.read),
            Value::Null,
            other
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            Method::DELETE,
            &format!("{list}/{}", owner.id),
            Some(&owner.read),
            Value::Null,
            session
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let profile = json!({"name":"旧手机","public_key":vec![4u8;32]});
    assert!(call(
        &app,
        Method::POST,
        "/v1/presence",
        Some(&victim.read),
        profile.clone(),
        None
    )
    .await
    .0
    .is_success());
    let (_, members, _) = call(
        &app,
        Method::GET,
        list,
        Some(&owner.read),
        Value::Null,
        session,
    )
    .await;
    assert_eq!(members.as_array().unwrap().len(), 4);
    assert!(members
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["displayName"] == "旧手机" && m["online"] == true));
    let inbox = format!("/v1/mailboxes/{}/messages", victim.id);
    let send = json!({"ciphertext_b64":"aGk"});
    assert_eq!(
        call(
            &app,
            Method::POST,
            &inbox,
            Some(&sender.write),
            send.clone(),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let mut files = vec![];
    for (from, to) in [
        (&victim, vec![&peer.id]),
        (&sender, vec![&victim.id]),
        (&sender, vec![&victim.id, &peer.id]),
    ] {
        let (s, v, _) = call(
            &app,
            Method::POST,
            "/v1/files",
            Some(&from.write),
            json!({"total_size":5,"recipients":to}),
            None,
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
        let file = v["file_id"].as_str().unwrap().to_owned();
        assert_eq!(
            bytes_call(
                &app,
                Method::PUT,
                &format!("/v1/files/{file}/chunks/0"),
                &from.write,
                b"hello"
            )
            .await
            .0,
            StatusCode::OK
        );
        files.push(file);
    }
    for status in [StatusCode::NO_CONTENT, StatusCode::NOT_FOUND] {
        assert_eq!(
            call(
                &app,
                Method::DELETE,
                &target,
                Some(&owner.read),
                Value::Null,
                session
            )
            .await
            .0,
            status
        );
    }
    assert_eq!(
        call(
            &app,
            Method::GET,
            list,
            Some(&owner.read),
            Value::Null,
            session
        )
        .await
        .1
        .as_array()
        .unwrap()
        .len(),
        3
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            "/v1/members",
            Some(&peer.read),
            Value::Null,
            None
        )
        .await
        .1,
        json!([])
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            "/v1/presence",
            Some(&victim.read),
            profile,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::GET,
            &inbox,
            Some(&victim.read),
            Value::Null,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &inbox,
            Some(&sender.write),
            send.clone(),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &app,
            Method::POST,
            &format!("/v1/mailboxes/{}/messages", peer.id),
            Some(&victim.write),
            send,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    for file in &files[..2] {
        assert!(!temp.path().join("files").join(file).exists());
    }
    let path = format!("/v1/files/{}/chunks/0", files[2]);
    assert_eq!(
        bytes_call(&app, Method::GET, &path, &peer.read, b"")
            .await
            .1,
        b"hello"
    );
    let db = sqlx::SqlitePool::connect(temp.path().join("relay.sqlite").to_str().unwrap())
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM messages")
            .fetch_one(&db)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM file_recipients")
            .fetch_one(&db)
            .await
            .unwrap(),
        1
    );
}
