use super::*;
use std::{sync::atomic::AtomicI64, time::Duration};
use windows::{
    core::HSTRING,
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
};

pub static REFRESH: AtomicBool = AtomicBool::new(false);
static LAST_ALERT: AtomicI64 = AtomicI64::new(0);

fn notify(total: i64) -> windows::core::Result<()> {
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>Private Chat</text><text>你有 {total} 条未读消息</text></binding></visual></toast>"#
    )))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetTag(&HSTRING::from("inbox"))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("app.privatechat.client"))?
        .Show(&toast)
}

pub async fn poll(client: &Client) -> Result<usize, Error> {
    let before = client.unread_summary()?.1;
    let result = client.poll().await;
    if let Ok((total, newest)) = client.unread_summary() {
        if newest > before && newest > LAST_ALERT.fetch_max(newest, Ordering::AcqRel) {
            // Notification policy or missing shortcut registration must not fail sync.
            let _ = notify(total);
        }
    }
    result
}

pub fn watch(window: tauri::WebviewWindow, client: Arc<Client>) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if client.is_registered()
                && window.is_minimized().unwrap_or(false)
                && matches!(poll(&client).await, Ok(n) if n > 0)
            {
                REFRESH.store(true, Ordering::Release);
            }
        }
    });
}
