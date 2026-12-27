use super::*;
use reqwest::{redirect::Policy, Client as Http};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

const REPO: &str = "XQS154921/PrivateChat";
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Source {
    Auto,
    Github,
    Proxy,
    Backup,
    Net,
}

impl Source {
    fn url(self, upstream: &str) -> String {
        match self {
            Self::Proxy => format!("https://gh-proxy.com/{upstream}"),
            Self::Backup => format!("https://gh-proxy.org/{upstream}"),
            Self::Net => format!("https://ghproxy.net/{upstream}"),
            Self::Github | Self::Auto => upstream.to_owned(),
        }
    }
    fn metadata(self, android: bool) -> &'static [Self] {
        // Windows installers lack an independent package signature. Their digest
        // must always come directly from the official release API.
        if !android {
            return &[Self::Github];
        }
        match self {
            Self::Auto => &[Self::Github, Self::Proxy, Self::Backup],
            Self::Github => &[Self::Github],
            Self::Proxy => &[Self::Proxy],
            Self::Backup => &[Self::Backup],
            Self::Net => &[],
        }
    }
    fn assets(self, resolved: Self) -> Vec<Self> {
        if self != Self::Auto {
            return vec![self];
        }
        let mut order = vec![resolved];
        order.extend(
            [Self::Github, Self::Proxy, Self::Backup, Self::Net]
                .into_iter()
                .filter(|s| *s != resolved),
        );
        order
    }
}

const LIMIT: u64 = 128 * 1024 * 1024;
static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Update {
    source: Source,
    version: String,
    notes: String,
    size: u64,
    #[serde(skip)]
    url: String,
    #[serde(skip)]
    sha256: String,
}

fn select(release: Release, current: &str, android: bool) -> Reply<Option<Update>> {
    let version = release.tag_name.strip_prefix('v').ok_or("版本标签无效")?;
    let parsed = Version::parse(version).map_err(|_| "无法识别版本号")?;
    if !parsed.pre.is_empty()
        || !parsed.build.is_empty()
        || parsed <= Version::parse(current).map_err(|_| "本机版本无效")?
    {
        return Ok(None);
    }
    let name = if android {
        format!("PrivateChat-Android-ARM64-{version}-signed.apk")
    } else {
        format!("Private.Chat_{version}_x64-setup.exe")
    };
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == name)
        .ok_or("新版尚未提供适用的安装包")?;
    let hash = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
        .ok_or("安装包缺少 SHA-256 校验值")?;
    if !(1..=LIMIT).contains(&asset.size) {
        return Err("安装包大小异常".into());
    }
    Ok(Some(Update {
        source: Source::Github,
        version: version.to_string(),
        notes: release
            .body
            .unwrap_or_default()
            .chars()
            .take(4000)
            .collect(),
        url: format!("https://github.com/{REPO}/releases/download/v{version}/{name}"),
        size: asset.size,
        sha256: hash.to_lowercase(),
    }))
}

fn http() -> Reply<Http> {
    Http::builder()
        .https_only(true)
        .user_agent("PrivateChat-Updater")
        .connect_timeout(Duration::from_secs(6))
        .read_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() < 5
                && matches!(
                    attempt.url().host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| "无法创建下载连接".into())
}

async fn fetch_release(source: Source) -> Reply<Release> {
    let url = source.url(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    ));
    let mut response = http()?
        .get(url)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| "无法连接更新源")?
        .error_for_status()
        .map_err(|_| "更新源暂不可用")?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "无法读取版本信息")? {
        if data.len() + chunk.len() > 1024 * 1024 {
            return Err("版本信息过大".into());
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "版本信息格式错误".into())
}

#[tauri::command]
pub(super) async fn check_update(source: Source) -> Reply<Option<Update>> {
    let android = cfg!(target_os = "android");
    let mut last = String::from("请选择有效的更新源");
    for &candidate in source.metadata(android) {
        match fetch_release(candidate)
            .await
            .and_then(|r| select(r, env!("CARGO_PKG_VERSION"), android))
        {
            Ok(Some(mut update)) => {
                update.source = candidate;
                return Ok(Some(update));
            }
            Ok(None) => return Ok(None),
            Err(e) => last = e,
        }
    }
    Err(format!("{last}，请切换更新线路或稍后再试"))
}

fn valid(update: &Update, data: &[u8]) -> bool {
    data.len() as u64 == update.size && format!("{:x}", Sha256::digest(data)) == update.sha256
}

#[derive(Clone, Serialize)]
pub(super) struct Progress {
    phase: &'static str,
    source: Source,
    bytes: usize,
    total: u64,
}
type ProgressChannel = tauri::ipc::Channel<Progress>;

fn report(
    channel: Option<&ProgressChannel>,
    update: &Update,
    source: Source,
    phase: &'static str,
    bytes: usize,
) {
    if let Some(channel) = channel {
        let _ = channel.send(Progress {
            phase,
            source,
            bytes,
            total: update.size,
        });
    }
}

// Preserve verified-length progress between sources. A server that ignores
// Range returns a complete 200 response, so restart instead of appending it.
async fn append_download(
    update: &Update,
    source: Source,
    data: &mut Vec<u8>,
    channel: Option<&ProgressChannel>,
) -> Reply<()> {
    let mut request = http()?.get(source.url(&update.url));
    if !data.is_empty() {
        request = request.header(reqwest::header::RANGE, format!("bytes={}-", data.len()));
    }
    let response = tokio::time::timeout(Duration::from_secs(15), request.send())
        .await
        .map_err(|_| "连接更新线路超时")?
        .map_err(|_| "下载失败，请检查网络")?;
    read_package(response, update, source, data, channel).await
}

async fn read_package(
    mut response: reqwest::Response,
    update: &Update,
    source: Source,
    data: &mut Vec<u8>,
    channel: Option<&ProgressChannel>,
) -> Reply<()> {
    match response.status().as_u16() {
        200 => data.clear(),
        206 => {
            let expected = format!("bytes {}-{}/{}", data.len(), update.size - 1, update.size);
            if response
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                != Some(expected.as_str())
            {
                return Err("续传范围不符".into());
            }
        }
        _ => return Err("此线路的安装包暂不可用".into()),
    }
    report(channel, update, source, "downloading", data.len());
    let mut tick = std::time::Instant::now();
    while let Some(chunk) = response.chunk().await.map_err(|_| "下载中断，请重试")? {
        if (data.len() + chunk.len()) as u64 > update.size {
            data.clear();
            return Err("安装包大小不符".into());
        }
        data.extend_from_slice(&chunk);
        if tick.elapsed() >= Duration::from_millis(160) {
            report(channel, update, source, "downloading", data.len());
            tick = std::time::Instant::now();
        }
        if data.len() as u64 == update.size {
            break;
        }
    }
    if (data.len() as u64) < update.size {
        return Err("安装包下载不完整".into());
    }
    report(channel, update, source, "verifying", data.len());
    if !valid(update, data) {
        data.clear();
        return Err("安装包校验失败，已停止安装".into());
    }
    Ok(())
}

async fn download(
    update: &Update,
    source: Source,
    channel: Option<&ProgressChannel>,
) -> Reply<Vec<u8>> {
    let mut data = Vec::with_capacity(update.size as usize);
    let mut last = String::from("无可用线路");
    for (i, candidate) in source.assets(update.source).into_iter().enumerate() {
        report(
            channel,
            update,
            candidate,
            if i == 0 { "connecting" } else { "switching" },
            data.len(),
        );
        match append_download(update, candidate, &mut data, channel).await {
            Ok(()) => return Ok(data),
            Err(e) => last = e,
        }
    }
    Err(format!("{last}，请切换更新线路或稍后重试"))
}

#[tauri::command]
pub(super) async fn install_update(
    app: AppHandle,
    webview: Webview,
    version: String,
    source: Source,
    progress: ProgressChannel,
) -> Reply<()> {
    let _lock = DOWNLOAD.try_lock().map_err(|_| "更新正在进行中")?;
    // Re-resolve on the native side. Never accept a path, URL or hash from the webview.
    let update = check_update(source)
        .await?
        .filter(|u| u.version == version)
        .ok_or("版本已变化，请重新检查")?;
    let cache = app.path().app_cache_dir().map_err(|_| "找不到缓存目录")?;
    tokio::fs::create_dir_all(&cache)
        .await
        .map_err(|_| "无法创建更新目录")?;
    let file = cache.join(if cfg!(target_os = "android") {
        "PrivateChat-update.apk"
    } else {
        "PrivateChat-update.exe"
    });
    let cached = tokio::fs::metadata(&file)
        .await
        .is_ok_and(|m| m.len() == update.size)
        && tokio::fs::read(&file)
            .await
            .is_ok_and(|data| valid(&update, &data));
    if !cached {
        let data = download(&update, source, Some(&progress)).await?;
        tokio::fs::write(&file, data)
            .await
            .map_err(|_| "无法写入安装包，请检查可用空间")?;
    }
    report(
        Some(&progress),
        &update,
        update.source,
        "installing",
        update.size as usize,
    );
    #[cfg(target_os = "android")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        webview
            .with_webview(move |view| {
                view.jni_handle().exec(move |env, activity, _| {
                    let value = env
                        .call_method(activity, "installUpdate", "()I", &[])
                        .and_then(|v| v.i());
                    if value.is_err() {
                        let _ = env.exception_clear();
                    }
                    let _ = tx.send(value.ok());
                })
            })
            .map_err(|_| "无法调用系统安装程序")?;
        match tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
        {
            Some(1) => Ok(()),
            Some(2) => Err("请允许此应用安装更新，返回后再次点安装".into()),
            Some(0) => Err("安装包签名、应用 ID 或版本不符".into()),
            _ => Err("系统无法打开安装程序".into()),
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = webview;
        app.opener()
            .open_path(file.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|_| "无法启动安装程序".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release(name: &str) -> Release {
        Release {
            tag_name: "v1.10.0".into(),
            body: None,
            assets: vec![Asset {
                name: name.into(),
                size: 3,
                digest: Some(format!("sha256:{:x}", Sha256::digest(b"abc"))),
            }],
        }
    }
    #[tokio::test]
    #[ignore = "manual network test, downloads both public installers without running them"]
    async fn public_release_assets_match() {
        for android in [true, false] {
            let release: Release = http()
                .unwrap()
                .get(format!(
                    "https://api.github.com/repos/{REPO}/releases/latest"
                ))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .json()
                .await
                .unwrap();
            let update = select(release, "0.0.0", android).unwrap().unwrap();
            let data = download(&update, Source::Auto, None).await.unwrap();
            assert!(valid(&update, &data));
        }
    }

    #[tokio::test]
    async fn progress_follows_received_bytes_when_changing_sources() {
        use std::io::{Read, Write};
        use tauri::ipc::InvokeResponseBody;
        let update = select(
            release("PrivateChat-Android-ARM64-1.10.0-signed.apk"),
            "1.9.0",
            true,
        )
        .unwrap()
        .unwrap();
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/asset", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for reply in [
                "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\na",
                "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 1-2/3\r\nContent-Length: 2\r\nConnection: close\r\n\r\nbc",
            ]{
                let (mut stream,_)=socket.accept().unwrap();
                let mut request=[0;1024];
                assert!(stream.read(&mut request).unwrap()>0);
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let channel = ProgressChannel::new(move |body| {
            if let InvokeResponseBody::Json(json) = body {
                tx.send(serde_json::from_str::<serde_json::Value>(&json).unwrap())
                    .unwrap();
            }
            Ok(())
        });
        let http = Http::builder().no_proxy().build().unwrap();
        let mut data = vec![];
        let first = http.get(&url).send().await.unwrap();
        assert!(
            read_package(first, &update, Source::Github, &mut data, Some(&channel))
                .await
                .is_err()
        );
        assert_eq!(data, b"a");
        let second = http
            .get(url)
            .header("Range", "bytes=1-")
            .send()
            .await
            .unwrap();
        read_package(second, &update, Source::Proxy, &mut data, Some(&channel))
            .await
            .unwrap();
        server.join().unwrap();
        let events: Vec<_> = rx.try_iter().collect();
        assert!(events
            .iter()
            .any(|e| e["source"] == "proxy" && e["bytes"] == 1 && e["total"] == 3));
        assert_eq!(events.last().unwrap()["phase"], "verifying");
        assert_eq!(events.last().unwrap()["bytes"], 3);
        assert_eq!(data, b"abc");
    }

    #[test]
    fn source_policy() {
        assert_eq!(
            Source::Auto.metadata(true),
            &[Source::Github, Source::Proxy, Source::Backup]
        );
        for source in [
            Source::Auto,
            Source::Proxy,
            Source::Backup,
            Source::Github,
            Source::Net,
        ] {
            assert_eq!(source.metadata(false), &[Source::Github]);
        }
        assert_eq!(
            Source::Auto.assets(Source::Proxy),
            vec![Source::Proxy, Source::Github, Source::Backup, Source::Net]
        );
        assert_eq!(Source::Github.assets(Source::Github), vec![Source::Github]);
        assert!(serde_json::from_str::<Source>(r#""https://example.com""#).is_err());
    }

    #[tokio::test]
    #[ignore = "live Android mirror check without installing"]
    async fn mirror_assets_match_official_digest() {
        let release = fetch_release(Source::Github).await.unwrap();
        let official = select(release, "0.0.0", true).unwrap().unwrap();
        for source in [Source::Proxy, Source::Backup] {
            let mirrored = select(fetch_release(source).await.unwrap(), "0.0.0", true)
                .unwrap()
                .unwrap();
            assert_eq!(mirrored.sha256, official.sha256);
            download(&official, source, None).await.unwrap();
            println!("{source:?} verified");
        }
    }

    #[test]
    fn update_requires_newer_semver_matching_platform_and_digest() {
        let apk = "PrivateChat-Android-ARM64-1.10.0-signed.apk";
        let newer = select(release(apk), "1.9.9", true).unwrap().unwrap();
        assert!(valid(&newer, b"abc"));
        assert!(!valid(&newer, b"abd"));
        assert!(select(release(apk), "1.10.0", true).unwrap().is_none());
        assert!(select(release(apk), "1.11.0", true).unwrap().is_none());
        assert!(select(release(apk), "1.0.0", false).is_err());
        let mut bad = release(apk);
        bad.assets[0].digest = None;
        assert!(select(bad, "1.0.0", true).is_err());
    }
}
