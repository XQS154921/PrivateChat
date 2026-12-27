#[cfg(target_os = "android")]
mod android_inbox;
mod assistant;
mod packs;
mod pictures;
mod portable;
use private_chat_core::client::Profiles;
mod updates;
#[cfg(windows)]
mod windows_inbox;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use private_chat_core::{
    client::{AdminMember, Client, Error, ExportSummary, HistoryPage, ServerMember, Snapshot},
    RelayError,
};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Manager, Resource, ResourceId, State, Webview};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
use tauri_plugin_opener::OpenerExt;

type Runtime<'a> = State<'a, Arc<Profiles>>;
type Reply<T> = Result<T, String>;
fn explain(e: Error) -> String {
    match e {
        Error::Network(RelayError::HttpStatus(401 | 403)) => {
            "中继拒绝访问，请检查接入密钥或设备权限".into()
        }
        Error::Network(RelayError::HttpStatus(429 | 507)) => {
            "中继空间或信箱已满，请稍后重试".into()
        }
        Error::Network(RelayError::InsecureTransport | RelayError::InvalidUrl) => {
            "请输入中继的 HTTPS 根地址".into()
        }
        Error::Network(RelayError::Request(_)) => "暂时连不上中继，请检查网络或 HTTPS 证书".into(),
        Error::Network(RelayError::InvalidRecipients) => "请选择联系人作为收件人".into(),
        Error::Network(RelayError::InvalidFileSize) => "文件须为 1 字节至 10 GiB".into(),
        Error::Network(RelayError::HttpStatus(status)) => format!("中继返回错误 {status}"),
        Error::Network(_) => "传输失败，请检查中继和文件后重试".into(),
        _ => e.to_string(),
    }
}
#[tauri::command]
async fn set_look(runtime: Runtime<'_>, mailbox: String, look: String) -> Reply<()> {
    runtime.current().set_look(&mailbox, look).map_err(explain)
}
#[tauri::command]
async fn get_snapshot(runtime: Runtime<'_>) -> Reply<Snapshot> {
    runtime.current().snapshot().map_err(explain)
}
fn admin_error(err: Error) -> String {
    match err {
        Error::Network(RelayError::HttpStatus(403)) => "管理员登录已过期，请重新登录".into(),
        Error::Network(RelayError::HttpStatus(503)) => {
            "服务器尚未设置管理密码，请联系服务器所有者".into()
        }
        Error::Network(RelayError::HttpStatus(401)) => "设备身份已失效，请联系服务器管理员".into(),
        other => explain(other),
    }
}

#[tauri::command]
async fn admin_login(runtime: Runtime<'_>, password: String) -> Reply<u64> {
    runtime
        .current()
        .admin_login(&password)
        .await
        .map_err(|err| match err {
            Error::Network(RelayError::HttpStatus(403)) => "管理密码不正确".into(),
            Error::Network(RelayError::HttpStatus(429)) => "登录次数过多，请稍后再试".into(),
            Error::Network(RelayError::HttpStatus(404 | 405)) => {
                "请先将中继升级到支持密码登录的版本".into()
            }
            other => admin_error(other),
        })
}

#[tauri::command]
async fn admin_logout(runtime: Runtime<'_>) -> Reply<()> {
    runtime.current().admin_logout().await.map_err(admin_error)
}

#[tauri::command]
async fn admin_members(runtime: Runtime<'_>) -> Reply<Vec<AdminMember>> {
    runtime
        .current()
        .admin_members()
        .await
        .map_err(|err| match err {
            Error::Network(RelayError::HttpStatus(404 | 405)) => {
                "当前中继尚未支持服务器管理，请先升级中继".into()
            }
            other => admin_error(other),
        })
}

#[tauri::command]
async fn remove_member(runtime: Runtime<'_>, id: String) -> Reply<()> {
    runtime
        .current()
        .remove_member(&id)
        .await
        .map_err(|err| match err {
            Error::Network(RelayError::HttpStatus(404)) => "设备已不存在，请刷新成员列表".into(),
            other => admin_error(other),
        })
}

#[tauri::command]
async fn recall_text(runtime: Runtime<'_>, peer: String, seq: i64) -> Reply<()> {
    runtime
        .current()
        .recall_text(&peer, seq)
        .await
        .map_err(explain)
}

#[tauri::command]
fn hide_text(runtime: Runtime<'_>, peer: String, seqs: Vec<i64>) -> Reply<()> {
    runtime.current().hide_text(&peer, &seqs).map_err(explain)
}

#[tauri::command]
async fn sync_members(runtime: Runtime<'_>, list: bool) -> Reply<Vec<ServerMember>> {
    runtime
        .current()
        .sync_members(list)
        .await
        .map_err(|error| match error {
            Error::Network(RelayError::HttpStatus(404 | 405)) => {
                "当前服务器尚未支持成员列表，请升级中继".to_string()
            }
            other => explain(other),
        })
}

#[tauri::command]
async fn enroll_device(
    runtime: Runtime<'_>,
    relay_url: String,
    display_name: String,
    enrollment_token: Option<String>,
) -> Reply<()> {
    let _guard = runtime.operation.lock().await;
    let token = enrollment_token.as_deref().unwrap_or_default();
    let current = runtime.current();
    if current.is_registered() {
        runtime.enroll_new(&relay_url, &display_name, token).await
    } else {
        current.enroll(&relay_url, &display_name, token).await
    }
    .map_err(|err| match err {
        Error::Network(RelayError::HttpStatus(401 | 403)) => {
            "该服务器限制注册。请在下方展开限制注册选项，填写管理员提供的接入密钥。".to_string()
        }
        other => explain(other),
    })
}
#[tauri::command]
fn update_profile(runtime: Runtime<'_>, display_name: String) -> Reply<()> {
    runtime
        .current()
        .update_profile(&display_name)
        .map_err(explain)
}
#[tauri::command]
async fn make_invite(runtime: Runtime<'_>) -> Reply<String> {
    runtime.current().invite().map_err(explain)
}
#[tauri::command]
async fn add_contact(runtime: Runtime<'_>, invite: String, nickname: String) -> Reply<String> {
    runtime
        .current()
        .add_contact(&invite, &nickname)
        .map_err(explain)
}
#[tauri::command]
async fn remove_contact(runtime: Runtime<'_>, peer: String) -> Reply<()> {
    runtime.current().remove_contact(&peer).map_err(explain)
}
#[tauri::command]
async fn accept_contact_request(runtime: Runtime<'_>, peer: String) -> Reply<()> {
    runtime
        .current()
        .accept_contact_request(&peer)
        .map_err(explain)
}
#[tauri::command]
async fn reject_contact_request(runtime: Runtime<'_>, peer: String) -> Reply<()> {
    runtime
        .current()
        .reject_contact_request(&peer)
        .map_err(explain)
}
#[tauri::command]
async fn poll_inbox(runtime: Runtime<'_>, webview: Webview) -> Reply<usize> {
    #[cfg(windows)]
    let count = windows_inbox::poll(&runtime.current())
        .await
        .map_err(explain)?;
    #[cfg(not(windows))]
    let count = runtime.current().poll().await.map_err(explain)?;
    #[cfg(not(target_os = "android"))]
    let _ = webview;
    #[cfg(target_os = "android")]
    if count > 0 {
        android_inbox::incoming(&webview);
    }
    #[cfg(target_os = "android")]
    if android_inbox::REFRESH.swap(false, Ordering::AcqRel) {
        return Ok(count.max(1));
    }
    #[cfg(windows)]
    if windows_inbox::REFRESH.swap(false, Ordering::AcqRel) {
        return Ok(count.max(1));
    }
    Ok(count)
}
#[tauri::command]
async fn history(
    runtime: Runtime<'_>,
    peer: String,
    before: Option<i64>,
    from: Option<i64>,
) -> Reply<HistoryPage> {
    runtime
        .current()
        .history_page(&peer, before, from)
        .map_err(explain)
}
#[tauri::command]
async fn search_history(
    runtime: Runtime<'_>,
    peer: String,
    before: Option<i64>,
    query: String,
    files_only: bool,
) -> Reply<HistoryPage> {
    let client = runtime.current();
    tokio::task::spawn_blocking(move || {
        client
            .search_history(&peer, before, &query, files_only)
            .map_err(explain)
    })
    .await
    .map_err(|_| "搜索已中断")?
}
#[tauri::command]
async fn mark_read(runtime: Runtime<'_>, peer: String, through: i64) -> Reply<()> {
    runtime.current().mark_read(&peer, through).map_err(explain)
}
#[tauri::command]
async fn change_group(
    runtime: Runtime<'_>,
    id: String,
    action: String,
    ids: Vec<String>,
) -> Reply<String> {
    runtime
        .current()
        .change_group(id, action, ids)
        .await
        .map_err(explain)
}
#[tauri::command]
async fn create_group(
    runtime: Runtime<'_>,
    title: String,
    ids: Vec<String>,
) -> Reply<(String, i64)> {
    runtime
        .current()
        .create_group(title, ids)
        .await
        .map_err(explain)
}
#[tauri::command]
async fn respond_group(runtime: Runtime<'_>, id: String, accept: bool) -> Reply<()> {
    runtime
        .current()
        .respond_group(id, accept)
        .await
        .map_err(explain)
}
#[tauri::command]
async fn queue_text(runtime: Runtime<'_>, peer: String, text: String) -> Reply<i64> {
    runtime.current().queue_text(&peer, &text).map_err(explain)
}
#[tauri::command]
async fn send_text(runtime: Runtime<'_>, seq: i64) -> Reply<()> {
    runtime.current().send_text(seq).await.map_err(explain)
}
#[tauri::command]
async fn transfer(runtime: Runtime<'_>, webview: Webview, id: String) -> Reply<()> {
    #[cfg(target_os = "android")]
    let _work = android_inbox::FileWork::start(&webview);
    #[cfg(not(target_os = "android"))]
    let _ = webview;
    runtime.current().run_transfer(&id).await.map_err(explain)
}
#[tauri::command]
async fn pause(runtime: Runtime<'_>, id: String) -> Reply<()> {
    runtime.current().pause(&id).map_err(explain)
}
#[tauri::command]
async fn revoke(runtime: Runtime<'_>, id: String) -> Reply<()> {
    runtime.current().revoke(&id).await.map_err(explain)
}

fn picked_name(path: &FilePath, image: bool) -> String {
    let name = match path {
        FilePath::Path(p) => p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned(),
        FilePath::Url(url) => percent_encoding::percent_decode_str(url.path())
            .decode_utf8_lossy()
            .rsplit(['/', ':'])
            .next()
            .unwrap_or_default()
            .to_owned(),
    };
    if name.is_empty() || name.chars().all(|c| c.is_ascii_digit()) {
        if image {
            "图片".into()
        } else {
            "附件.bin".into()
        }
    } else {
        name
    }
}
#[derive(Serialize)]
struct AttachmentSelection {
    id: ResourceId,
    name: String,
}

struct PickedAttachment {
    path: FilePath,
    name: String,
    image: bool,
    staging: AtomicBool,
}

impl Resource for PickedAttachment {}

#[cfg(target_os = "android")]
async fn document_names(webview: &Webview, paths: &[FilePath]) -> Option<Vec<String>> {
    use jni::objects::{JString, JValue};
    if paths.is_empty() {
        return None;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    webview
        .with_webview(move |view| {
            view.jni_handle().exec(move |env, activity, _| {
                let context = env
                    .get_java_vm()
                    .and_then(|vm| Ok((vm, env.new_global_ref(activity)?)));
                let _ = tx.send(context.ok());
            });
        })
        .ok()?;
    let (vm, activity) = tokio::time::timeout(std::time::Duration::from_secs(3), rx)
        .await
        .ok()?
        .ok()??;
    let uris: Vec<_> = paths.iter().map(ToString::to_string).collect();
    // DocumentsProvider may query cloud storage. Keep it off the Android UI thread.
    tokio::task::spawn_blocking(move || {
        let mut env = vm.attach_current_thread().ok()?;
        Some(
            uris.iter()
                .map(|uri| {
                    let result: jni::errors::Result<String> = env.with_local_frame(8, |env| {
                        let arg = env.new_string(uri)?;
                        let value = env
                            .call_method(
                                activity.as_obj(),
                                "documentName",
                                "(Ljava/lang/String;)Ljava/lang/String;",
                                &[JValue::Object(&arg)],
                            )?
                            .l()?;
                        let name: String = env.get_string(&JString::from(value))?.into();
                        Ok(name)
                    });
                    if result.is_err() {
                        let _ = env.exception_clear();
                    }
                    result.unwrap_or_default()
                })
                .collect(),
        )
    })
    .await
    .ok()?
}

#[tauri::command]
async fn choose_attachments(
    app: AppHandle,
    webview: Webview,
    image: bool,
    selected: Vec<ResourceId>,
) -> Reply<Vec<AttachmentSelection>> {
    let paths = tokio::task::spawn_blocking(move || {
        let mut dialog = app.dialog().file();
        if image {
            dialog = dialog.add_filter("图片", &["jpg", "jpeg", "png", "webp", "gif"]);
        }
        dialog.blocking_pick_files().unwrap_or_default()
    })
    .await
    .map_err(|_| "文件选择中断")?;

    #[cfg(target_os = "android")]
    let names = document_names(&webview, &paths).await.unwrap_or_default();
    let mut resources = webview.resources_table();
    let mut known: HashSet<_> = selected
        .into_iter()
        .filter_map(|id| resources.get::<PickedAttachment>(id).ok())
        .map(|file| file.path.to_string())
        .collect();
    Ok(paths
        .into_iter()
        .enumerate()
        .filter(|(_, path)| known.insert(path.to_string()))
        .map(|(_index, path)| {
            let name = picked_name(&path, image);
            #[cfg(target_os = "android")]
            let name = names
                .get(_index)
                .filter(|n| {
                    !n.trim_matches([' ', '.']).is_empty()
                        && n.len() <= 240
                        && !n.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
                        && !n.chars().any(|c| {
                            c.is_control()
                                || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        })
                        && !n.chars().all(|c| c.is_ascii_digit())
                })
                .cloned()
                .unwrap_or(name);
            let id = resources.add(PickedAttachment {
                path,
                name: name.clone(),
                image,
                staging: AtomicBool::new(false),
            });
            AttachmentSelection { id, name }
        })
        .collect())
}

#[tauri::command]
fn discard_attachments(webview: Webview, ids: Vec<ResourceId>) {
    let mut resources = webview.resources_table();
    for id in ids {
        let _ = resources.take::<PickedAttachment>(id);
    }
}

#[tauri::command]
async fn stage_attachment(
    app: AppHandle,
    webview: Webview,
    runtime: Runtime<'_>,
    id: ResourceId,
    peers: Vec<String>,
) -> Reply<String> {
    let selected = webview
        .resources_table()
        .get::<PickedAttachment>(id)
        .map_err(|_| "请重新选择附件")?;
    if selected.staging.swap(true, Ordering::AcqRel) {
        return Err("此附件正在加密".into());
    }

    // Only the native picker creates these resources. No file path comes from the webview.
    #[cfg(target_os = "android")]
    let _work = android_inbox::FileWork::start(&webview);
    let client = runtime.current();
    let picked = selected.clone();
    let result =
        tokio::task::spawn_blocking(move || prepare_attachment(&app, &client, &picked, &peers))
            .await
            .unwrap_or_else(|_| Err("文件准备中断".into()));
    if result.is_ok() {
        let _ = webview.resources_table().take::<PickedAttachment>(id);
    } else {
        selected.staging.store(false, Ordering::Release);
    }
    result
}

// Some Android providers expose only a document ID. Keep file mode lossless,
// including for streams that cannot be rewound and for files shorter than 12 bytes.
fn file_source(mut file: impl Read, name: &str) -> Reply<(String, impl Read)> {
    let mut header = Vec::with_capacity(12);
    file.by_ref()
        .take(12)
        .read_to_end(&mut header)
        .map_err(|_| "无法读取文件头")?;
    let extension = match image_format(&header) {
        Some("jpeg") => Some("jpg"),
        Some(ext) => Some(ext),
        None if header.starts_with(b"BM") && header.len() == 12 => Some("bmp"),
        None if header.starts_with(b"II*\0") || header.starts_with(b"MM\0*") => Some("tiff"),
        None if header.get(4..8) == Some(b"ftyp") => match header.get(8..12) {
            Some(b"heic" | b"heix" | b"hevc" | b"hevx") => Some("heic"),
            Some(b"avif" | b"avis") => Some("avif"),
            _ => None,
        },
        _ => None,
    };
    let path = std::path::Path::new(name);
    let missing = path
        .extension()
        .and_then(|s| s.to_str())
        .is_none_or(|ext| ext.is_empty() || ext.eq_ignore_ascii_case("bin"));
    let filename = match extension {
        Some(ext) if missing => {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty() && *s != "附件" && s.len() <= 235)
                .unwrap_or("图片");
            format!("{stem}.{ext}")
        }
        _ => name.to_owned(),
    };
    Ok((filename, std::io::Cursor::new(header).chain(file)))
}

fn prepare_attachment(
    app: &AppHandle,
    client: &Client,
    selected: &PickedAttachment,
    peers: &[String],
) -> Reply<String> {
    let mut options = OpenOptions::new();
    options.read(true);
    let mut file = app
        .fs()
        .open(selected.path.clone(), options)
        .map_err(|_| "无法打开所选文件，请重新选择")?;
    let size = file.metadata().map_err(|_| "无法读取文件信息")?.len();

    if !selected.image {
        let (name, source) = file_source(file, &selected.name)?;
        return client
            .stage(peers, source, size, name, false)
            .map_err(explain);
    }

    let mut header = [0; 12];
    file.read_exact(&mut header).map_err(|_| "无法识别图片")?;
    let format = image_format(&header).ok_or("请选择 JPEG、PNG、WebP 或 GIF 图片")?;
    let stem = std::path::Path::new(&selected.name)
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("图片");
    let name = format!("{stem}.{format}");
    let input = std::io::Cursor::new(header).chain(file);
    pictures::stage_image(client, peers, input, size, name)
}
#[tauri::command]
async fn notification_options(
    runtime: Runtime<'_>,
    enabled: Option<bool>,
    lockscreen: Option<bool>,
) -> Reply<(bool, bool)> {
    runtime
        .current()
        .notification_options(enabled, lockscreen)
        .map_err(explain)
}
#[tauri::command]
async fn message_notifications(webview: Webview, open_settings: bool) -> Reply<bool> {
    android_setting(webview, Some(open_settings), None, false).await
}
#[tauri::command]
async fn background_messages(
    webview: Webview,
    enabled: Option<bool>,
    manage: Option<bool>,
    test_reminder: Option<bool>,
) -> Reply<bool> {
    #[cfg(target_os = "android")]
    if manage == Some(true) {
        webview
            .with_webview(move |view| {
                view.jni_handle().exec(move |env, activity, _| {
                    if env
                        .call_method(activity, "manageStartup", "()V", &[])
                        .is_err()
                    {
                        let _ = env.exception_clear();
                    }
                });
            })
            .map_err(|_| "请打开系统应用启动管理")?;
        return Ok(true);
    }
    let _ = manage;
    android_setting(webview, None, enabled, test_reminder.unwrap_or(false)).await
}
async fn android_setting(
    webview: Webview,
    open_settings: Option<bool>,
    enabled: Option<bool>,
    test_reminder: bool,
) -> Reply<bool> {
    let _ = test_reminder;
    #[cfg(target_os = "android")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        webview
            .with_webview(move |view| {
                view.jni_handle().exec(move |env, activity, _| {
                    let value = if let Some(open) = open_settings {
                        env.call_method(
                            activity,
                            "messageNotifications",
                            "(Z)Z",
                            &[jni::objects::JValue::Bool(open.into())],
                        )
                    } else {
                        env.call_method(
                            activity,
                            "backgroundMessages",
                            "(I)Z",
                            &[jni::objects::JValue::Int(if test_reminder {
                                2
                            } else {
                                enabled.map(i32::from).unwrap_or(-1)
                            })],
                        )
                    }
                    .and_then(|v| v.z());
                    if value.is_err() {
                        let _ = env.exception_clear();
                    }
                    let _ = tx.send(value.ok());
                });
            })
            .map_err(|_| "无法访问系统通知设置")?;
        tokio::time::timeout(std::time::Duration::from_secs(5), rx)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .ok_or_else(|| "请在系统设置中查看通知权限".to_string())
    }
    #[cfg(windows)]
    {
        if let Some(open) = open_settings {
            if open {
                webview
                    .app_handle()
                    .opener()
                    .open_url("ms-settings:notifications", None::<&str>)
                    .map_err(|_| "请打开 Windows 设置 → 系统 → 通知".to_string())?;
            }
            return Ok(true);
        }
        windows_inbox::background(webview.app_handle(), enabled)
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = (webview, open_settings, enabled);
        Ok(false)
    }
}

#[tauri::command]
fn open_project(app: AppHandle) -> Reply<()> {
    app.opener()
        .open_url("https://github.com/XQS154921/PrivateChat", None::<&str>)
        .map_err(|_| "无法打开浏览器，请复制项目地址".to_string())
}

#[tauri::command]
async fn export_chat(
    app: AppHandle,
    runtime: Runtime<'_>,
    peer: String,
    include_files: bool,
) -> Reply<Option<ExportSummary>> {
    let client = runtime.current();
    tokio::task::spawn_blocking(move || {
        if !client.has_messages(&peer).map_err(explain)? {
            return Err("该会话没有可导出的消息".to_string());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let Some(target) = app
            .dialog()
            .file()
            .set_file_name(format!("PrivateChat-{stamp}.zip"))
            .add_filter("ZIP", &["zip"])
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut output = app
            .fs()
            .open(target, options)
            .map_err(|_| "无法写入所选位置")?;
        let summary = client
            .export_chat(&peer, &mut output, include_files)
            .map_err(explain)?;
        output.sync_all().map_err(|_| "未能确认压缩包写入成功")?;
        Ok(Some(summary))
    })
    .await
    .map_err(|_| "导出中断")?
}

#[tauri::command]
async fn export_file(app: AppHandle, runtime: Runtime<'_>, id: String) -> Reply<bool> {
    let saved = runtime.current().saved_file(&id).map_err(explain)?;
    tokio::task::spawn_blocking(move || {
        let source = File::open(saved.path).map_err(|_| "本地附件不存在")?;
        let (name, mut source) = file_source(source, &saved.name)?;
        let dialog = app.dialog().file();
        #[cfg(target_os = "android")]
        let dialog = match std::path::Path::new(&name)
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some(
                ext @ ("jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "avif" | "bmp" | "tiff"),
            ) => dialog.add_filter("图片", &[ext]),
            _ => dialog,
        };
        let Some(target) = dialog.set_file_name(name).blocking_save_file() else {
            return Ok(false);
        };
        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        let mut output = app
            .fs()
            .open(target, options)
            .map_err(|_| "无法写入所选位置")?;
        let size = std::io::copy(&mut source, &mut output).map_err(|_| "保存失败，请检查空间")?;
        if size != saved.size {
            return Err("附件长度异常".to_string());
        }
        output.sync_all().map_err(|_| "未能确认写入成功")?;
        Ok(true)
    })
    .await
    .map_err(|_| "另存操作中断")?
}
fn image_format(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(assistant::Assistant::default())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            let client = Arc::new(Profiles::open(dir)?);
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                windows_inbox::setup(window, client.clone());
            }
            app.manage(client);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            packs::share_pack,
            packs::read_pack,
            packs::export_pack,
            portable::profiles,
            portable::switch_profile,
            portable::backup_profile,
            portable::restore_profile,
            set_look,
            get_snapshot,
            enroll_device,
            update_profile,
            sync_members,
            updates::check_update,
            updates::install_update,
            assistant::ai_models,
            assistant::configure_ai,
            assistant::ask_ai,
            assistant::clear_ai,
            admin_login,
            admin_logout,
            admin_members,
            remove_member,
            recall_text,
            hide_text,
            make_invite,
            add_contact,
            remove_contact,
            accept_contact_request,
            reject_contact_request,
            poll_inbox,
            history,
            search_history,
            mark_read,
            change_group,
            create_group,
            respond_group,
            queue_text,
            send_text,
            choose_attachments,
            discard_attachments,
            stage_attachment,
            transfer,
            pause,
            revoke,
            export_file,
            export_chat,
            open_project,
            notification_options,
            message_notifications,
            background_messages,
            pictures::preview_selection,
            pictures::preview_image
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Private Chat");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_preview_restricts_formats() {
        assert_eq!(image_format(b"<svg onload=...>"), None);
        assert_eq!(image_format(b"RIFF\x00\x00\x00\x00WEBP"), Some("webp"));
        assert_eq!(image_format(b"\x89PNG\r\n\x1a\n"), Some("png"));
    }
    #[test]
    fn file_mode_preserves_original_bytes_and_recovers_missing_image_extension() {
        let uri = FilePath::Url("content://media/document/image%3A312".parse().unwrap());
        let fallback = picked_name(&uri, false);
        for (bytes, expected) in [
            (&b"\x89PNG\r\n\x1a\n123456789"[..], "图片.png"),
            (&b"\xff\xd8\xfforiginal"[..], "图片.jpg"),
            (&b"RIFF1234WEBPdata"[..], "图片.webp"),
            (&b"GIF89a123456"[..], "图片.gif"),
            (&b"short"[..], "附件.bin"),
        ] {
            let (name, mut input) = file_source(bytes, &fallback).unwrap();
            assert_eq!(name, expected);
            let mut original = Vec::new();
            input.read_to_end(&mut original).unwrap();
            assert_eq!(original, bytes);
        }
        assert_eq!(
            file_source(&b"\xff\xd8\xff"[..], "原图.JPEG").unwrap().0,
            "原图.JPEG"
        );
    }
    #[test]
    fn android_document_names_use_only_last_segment() {
        let uri = FilePath::Url(
            "content://storage/document/primary%3ADownload%2Fimage%201.jpg"
                .parse()
                .unwrap(),
        );
        assert_eq!(picked_name(&uri, true), "image 1.jpg");
    }
}
