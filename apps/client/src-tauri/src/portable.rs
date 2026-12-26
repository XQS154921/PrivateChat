use super::*;
use private_chat_core::client::ProfileInfo;

#[tauri::command]
pub async fn profiles(runtime: Runtime<'_>) -> Reply<Vec<ProfileInfo>> {
    runtime.list().map_err(explain)
}

#[tauri::command]
pub async fn switch_profile(runtime: Runtime<'_>, id: String) -> Reply<()> {
    let _guard = runtime.operation.lock().await;
    runtime.switch(&id).map_err(explain)
}

#[tauri::command]
pub async fn backup_profile(
    app: AppHandle,
    runtime: Runtime<'_>,
    password: String,
    settings: String,
    include_history: bool,
    include_files: bool,
) -> Reply<bool> {
    let profiles = runtime.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _guard = profiles.operation.blocking_lock();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let Some(target) = app
            .dialog()
            .file()
            .set_file_name(format!("PrivateChat-{stamp}.pcbak"))
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut output = app
            .fs()
            .open(target, options)
            .map_err(|_| "无法写入备份文件")?;
        profiles
            .current()
            .backup(
                &mut output,
                &password,
                &settings,
                include_history,
                include_files,
            )
            .map_err(explain)?;
        output.sync_all().map_err(|_| "备份写入未完成")?;
        Ok(true)
    })
    .await
    .map_err(|_| "备份中断")?
}

#[tauri::command]
pub async fn restore_profile(
    app: AppHandle,
    runtime: Runtime<'_>,
    password: String,
) -> Reply<Option<String>> {
    let profiles = runtime.inner().clone();
    tokio::task::spawn_blocking(move || {
        let _guard = profiles.operation.blocking_lock();
        let Some(path) = app.dialog().file().blocking_pick_file() else {
            return Ok(None);
        };
        let mut options = OpenOptions::new();
        options.read(true);
        let input = app
            .fs()
            .open(path, options)
            .map_err(|_| "无法读取备份文件")?;
        profiles
            .restore(input, &password)
            .map(Some)
            .map_err(explain)
    })
    .await
    .map_err(|_| "恢复中断")?
}
