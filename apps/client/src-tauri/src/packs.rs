use super::*;
use std::io::Write;

fn check(filename: &str, data: &str) -> Reply<()> {
    if data.len() > 1_600_000
        || filename.len() > 128
        || filename.contains(['/', '\\', ':'])
        || filename.chars().any(char::is_control)
    {
        return Err("文件名无效或外观包过大".into());
    }
    let value: serde_json::Value = serde_json::from_str(data).map_err(|_| "外观包格式无效")?;
    if value["version"] != 1
        || !matches!(
            (value["kind"].as_str(), filename.rsplit('.').next()),
            (Some("skin"), Some("pcskin")) | (Some("bubble"), Some("pcbubble"))
        )
    {
        return Err("外观包类型或版本不正确".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn share_pack(
    runtime: Runtime<'_>,
    peer: String,
    filename: String,
    data: String,
) -> Reply<String> {
    check(&filename, &data)?;
    let client = runtime.current();
    tokio::task::spawn_blocking(move || {
        client
            .stage(&[peer], data.as_bytes(), data.len() as u64, filename, false)
            .map_err(explain)
    })
    .await
    .map_err(|_| "外观包准备中断")?
}

#[tauri::command]
pub async fn export_pack(app: AppHandle, filename: String, data: String) -> Reply<bool> {
    check(&filename, &data)?;
    tokio::task::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .set_file_name(filename)
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut file = app.fs().open(path, options).map_err(|_| "无法创建文件")?;
        file.write_all(data.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| "保存外观包失败")?;
        Ok(true)
    })
    .await
    .map_err(|_| "保存中断")?
}

#[tauri::command]
pub async fn read_pack(runtime: Runtime<'_>, id: String) -> Reply<String> {
    let saved = runtime.current().saved_file(&id).map_err(explain)?;
    let mut data = String::new();
    File::open(saved.path)
        .map_err(|_| "本地外观包不存在")?
        .take(1_600_001)
        .read_to_string(&mut data)
        .map_err(|_| "无法读取外观包")?;
    check(&saved.name, &data)?;
    Ok(data)
}
