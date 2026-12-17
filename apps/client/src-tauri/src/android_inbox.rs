use super::*;
use jni::{
    objects::{JClass, JString},
    sys::{jboolean, jlongArray},
    JNIEnv,
};
use std::{path::PathBuf, sync::Mutex, time::Duration};

// A job can start before MainActivity. Both entry points must share one poll lock and cursor.
static CLIENT: Mutex<Option<Arc<Client>>> = Mutex::new(None);
pub static REFRESH: AtomicBool = AtomicBool::new(false);

pub fn shared_client(dir: PathBuf) -> Result<Arc<Client>, Error> {
    let mut current = CLIENT.lock().map_err(|_| Error::Interrupted)?;
    if let Some(client) = current.as_ref() {
        return Ok(client.clone());
    }
    let client = Arc::new(Client::open(dir)?);
    *current = Some(client.clone());
    Ok(client)
}

fn summary(env: &mut JNIEnv<'_>, directory: JString<'_>, background: bool) -> Option<jlongArray> {
    let dir: String = env.get_string(&directory).ok()?.into();
    let dir = PathBuf::from(dir);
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
    let result = env.new_long_array(2).ok()?;
    env.set_long_array_region(&result, 0, &[count, latest])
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
