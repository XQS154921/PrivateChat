use super::*;
use std::{sync::atomic::AtomicI64, time::Duration};
use windows::{
    core::HSTRING,
    Data::Xml::Dom::XmlDocument,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
};

pub static REFRESH: AtomicBool = AtomicBool::new(false);
static LAST_ALERT: AtomicI64 = AtomicI64::new(0);

fn notify(client: &Client, total: i64, newest: i64) -> windows::core::Result<()> {
    let escape = |s: String| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let (title, body) = client
        .notification_preview(newest)
        .ok()
        .flatten()
        .map(|(title, body, _)| (escape(title), escape(body)))
        .unwrap_or_else(|| ("Private Chat".into(), format!("你有 {total} 条未读消息")));
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual><audio src="ms-winsoundevent:Notification.IM"/></toast>"#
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
            let _ = notify(client, total, newest);
        }
    }
    result
}

static KEEP_RUNNING: AtomicBool = AtomicBool::new(false);
static HAS_TRAY: AtomicBool = AtomicBool::new(false);

pub fn background(app: &AppHandle, enabled: Option<bool>) -> Reply<bool> {
    if !HAS_TRAY.load(Ordering::Acquire) {
        return Err("系统托盘不可用".into());
    }
    if let Some(value) = enabled {
        let dir = app
            .path()
            .app_local_data_dir()
            .map_err(|_| "无法定位设置目录")?;
        std::fs::write(dir.join("close-to-tray"), if value { "1" } else { "0" })
            .map_err(|_| "无法保存后台设置")?;
        KEEP_RUNNING.store(value, Ordering::Release);
    }
    Ok(KEEP_RUNNING.load(Ordering::Acquire))
}

fn restore(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    use tauri::{
        menu::MenuBuilder,
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let menu = MenuBuilder::new(app)
        .text("show-chat", "打开 Private Chat")
        .separator()
        .text("exit-chat", "退出并停止收信")
        .build()?;
    let mut tray = TrayIconBuilder::new()
        .tooltip("Private Chat")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show-chat" => restore(app),
            "exit-chat" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                restore(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn setup(window: tauri::WebviewWindow, profiles: Arc<Profiles>) {
    let app = window.app_handle();
    if install_tray(app).is_ok() {
        HAS_TRAY.store(true, Ordering::Release);
        let enabled = app
            .path()
            .app_local_data_dir()
            .ok()
            .and_then(|dir| std::fs::read_to_string(dir.join("close-to-tray")).ok())
            .as_deref()
            != Some("0");
        KEEP_RUNNING.store(enabled, Ordering::Release);
        let main = window.clone();
        window.on_window_event(move |event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if KEEP_RUNNING.load(Ordering::Acquire) && main.hide().is_ok() {
                    api.prevent_close();
                }
            }
        });
    }
    tauri::async_runtime::spawn(async move {
        let mut last_identity = None;
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let client = profiles.current();
            if last_identity != client.notification_key() {
                last_identity = client.notification_key();
                LAST_ALERT.store(0, Ordering::Release);
            }
            if client.is_registered()
                && (window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true))
                && matches!(poll(&client).await, Ok(n) if n > 0)
            {
                REFRESH.store(true, Ordering::Release);
            }
        }
    });
}
