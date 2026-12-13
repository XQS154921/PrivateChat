use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use private_chat_core::{DeviceMailbox, RelayClient, RelayError, FILE_CHUNK_BYTES};
use private_chat_relay::{router, AppState, DEFAULT_STORAGE_QUOTA_BYTES};
use tempfile::TempDir;

const ENROLLMENT: &str = "0123456789abcdef0123456789abcdef";

async fn launch_relay() -> (TempDir, String) {
    let data = TempDir::new().unwrap();
    let state = AppState::new(data.path(), ENROLLMENT.into(), DEFAULT_STORAGE_QUOTA_BYTES)
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router(state)).await.unwrap();
    });
    (data, format!("http://{address}"))
}

async fn enroll(client: &RelayClient) -> DeviceMailbox {
    client.enroll(ENROLLMENT).await.unwrap()
}

#[test]
fn relay_requires_tls_except_for_local_loopback_testing() {
    assert!(RelayClient::new("http://example.com").is_err());
    assert!(RelayClient::new("https://example.com/path").is_err());
    assert!(RelayClient::new("https://user:secret@example.com").is_err());
    assert!(RelayClient::new("http://localhost:8080").is_ok());
    assert!(RelayClient::new("http://127.0.0.1:8080").is_ok());
}

#[tokio::test]
async fn opaque_messages_are_received_then_deleted_only_after_ack() {
    let (_server_data, url) = launch_relay().await;
    let client = RelayClient::new(&url).unwrap();
    client.health_check().await.unwrap();

    let sender = enroll(&client).await;
    let receiver = enroll(&client).await;
    let ciphertext = b"opaque authenticated ciphertext -- not plaintext";
    client
        .send_ciphertext(&sender, &receiver.mailbox_id, ciphertext)
        .await
        .unwrap();

    let first_page = client.poll_ciphertext(&receiver, 0, 50).await.unwrap();
    assert_eq!(first_page.messages.len(), 1);
    assert_eq!(first_page.next_cursor, 1);
    assert_eq!(
        URL_SAFE_NO_PAD
            .decode(&first_page.messages[0].ciphertext_b64)
            .unwrap(),
        ciphertext
    );

    // Merely fetching a page does not delete the server copy.
    assert_eq!(
        client
            .poll_ciphertext(&receiver, 0, 50)
            .await
            .unwrap()
            .messages
            .len(),
        1
    );
    client
        .acknowledge_message(&receiver, &first_page.messages[0].message_id)
        .await
        .unwrap();
    assert!(client
        .poll_ciphertext(&receiver, 0, 50)
        .await
        .unwrap()
        .messages
        .is_empty());
}

#[tokio::test]
async fn file_upload_resumes_missing_chunks_and_verifies_download_integrity() {
    let (_server_data, url) = launch_relay().await;
    let client = RelayClient::new(&url).unwrap();
    let sender = enroll(&client).await;
    let recipient = enroll(&client).await;

    let mut payload = vec![0u8; FILE_CHUNK_BYTES as usize + 37];
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte = ((index * 31 + 17) % 251) as u8;
    }
    let created = client
        .create_file(
            &sender,
            payload.len() as u64,
            std::slice::from_ref(&recipient.mailbox_id),
        )
        .await
        .unwrap();
    assert_eq!(created.chunk_count, 2);

    client
        .upload_chunk(
            &sender,
            &created.file_id,
            0,
            payload[..FILE_CHUNK_BYTES as usize].to_vec(),
            FILE_CHUNK_BYTES,
        )
        .await
        .unwrap();

    let local_file = TempDir::new().unwrap();
    let path = local_file.path().join("encrypted.bin");
    tokio::fs::write(&path, &payload).await.unwrap();
    assert_eq!(
        client
            .upload_file_from_path(&sender, &created.file_id, &path)
            .await
            .unwrap(),
        1,
        "resume must skip the chunk that the relay already has"
    );

    let mut changed_local_file = payload.clone();
    changed_local_file[0] ^= 0xff;
    tokio::fs::write(&path, &changed_local_file).await.unwrap();
    assert!(matches!(
        client
            .upload_file_from_path(&sender, &created.file_id, &path)
            .await,
        Err(RelayError::FileChanged)
    ));
    tokio::fs::write(&path, &payload).await.unwrap();

    let status = client.file_status(&sender, &created.file_id).await.unwrap();
    assert_eq!(status.uploaded_chunks.len(), 2);
    assert_eq!(status.uploaded_chunks[0].index, 0);
    assert_eq!(status.uploaded_chunks[1].index, 1);

    let received_first = client
        .download_chunk(&recipient, &created.file_id, 0, FILE_CHUNK_BYTES)
        .await
        .unwrap();
    let received_last = client
        .download_chunk(&recipient, &created.file_id, 1, 37)
        .await
        .unwrap();
    assert_eq!(received_first, payload[..FILE_CHUNK_BYTES as usize]);
    assert_eq!(received_last, payload[FILE_CHUNK_BYTES as usize..]);

    client
        .complete_file(&recipient, &created.file_id)
        .await
        .unwrap();
    assert_eq!(
        client
            .download_chunk(&recipient, &created.file_id, 1, 37)
            .await
            .unwrap_err()
            .to_string(),
        "relay returned HTTP 404"
    );
}
