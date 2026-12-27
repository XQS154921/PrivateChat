use super::*;
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jlongArray},
    JNIEnv,
};
use std::{path::PathBuf, sync::Mutex, time::Duration};

// A separate service process opens the active database without starting a WebView.
static CLIENT: Mutex<Option<(PathBuf, Arc<Client>)>> = Mutex::new(None);
pub static REFRESH: AtomicBool = AtomicBool::new(false);

fn signal(webview: &Webview, transfer: Option<bool>) {
    let _ = webview.with_webview(move |view| {
        view.jni_handle().exec(move |env, activity, _| {
            let result = match transfer {
                Some(active) => env.call_method(
                    activity,
                    "fileWork",
                    "(Z)V",
                    &[jni::objects::JValue::Bool(active.into())],
                ),
                None => env.call_method(activity, "incoming", "()V", &[]),
            };
            if result.is_err() {
                let _ = env.exception_clear();
            }
        });
    });
}

pub fn incoming(webview: &Webview) {
    signal(webview, None);
}

pub struct FileWork<'a>(&'a Webview);
impl<'a> FileWork<'a> {
    pub fn start(webview: &'a Webview) -> Self {
        signal(webview, Some(true));
        Self(webview)
    }
}
impl Drop for FileWork<'_> {
    fn drop(&mut self) {
        signal(self.0, Some(false));
    }
}

fn shared_client(dir: PathBuf) -> Result<Arc<Client>, Error> {
    let mut current = CLIENT.lock().map_err(|_| Error::Interrupted)?;
    if let Some((path, client)) = current.as_ref() {
        if path == &dir && client.is_registered() {
            return Ok(client.clone());
        }
    }
    let client = Arc::new(Client::open(&dir)?);
    *current = Some((dir, client.clone()));
    Ok(client)
}

fn summary(env: &mut JNIEnv<'_>, directory: JString<'_>, background: bool) -> Option<jlongArray> {
    let dir: String = env.get_string(&directory).ok()?.into();
    let dir = Profiles::active_dir(&PathBuf::from(dir)).ok()?;
    if !dir.join("private-chat.sqlite").is_file() {
        return None;
    }
    let client = shared_client(dir).ok()?;
    if !client.is_registered() {
        return None;
    }
    if background {
        let before = client.unread_summary().ok()?;
        let poll = tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(40), client.poll()).await
        });
        if matches!(poll, Ok(Ok(n)) if n > 0) || client.unread_summary().ok()? != before {
            REFRESH.store(true, Ordering::Release);
        }
    }
    let (count, latest) = client.unread_summary().ok()?;
    let account = client.notification_key()?;
    let result = env.new_long_array(3).ok()?;
    env.set_long_array_region(&result, 0, &[count, latest, account])
        .ok()?;
    Some(result.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_app_privatechat_client_InboxAlerts_summary(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    directory: JString<'_>,
    background: jboolean,
) -> jlongArray {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        summary(&mut env, directory, background != 0)
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_app_privatechat_client_InboxAlerts_preview(
    env: JNIEnv<'_>,
    _class: JClass<'_>,
    account: jni::sys::jlong,
    seq: jni::sys::jlong,
) -> jni::sys::jstring {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let client = CLIENT.lock().ok()?.as_ref()?.1.clone();
        if client.notification_key() != Some(account) {
            return None;
        }
        let (title, text, public) = client.notification_preview(seq).ok()??;
        env.new_string(format!("{}\n{title}\n{text}", u8::from(public)))
            .ok()
            .map(|s| s.into_raw())
    }))
    .ok()
    .flatten()
    .unwrap_or(std::ptr::null_mut())
}
