use super::*;
use reqwest::{redirect::Policy, Client as Http};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

const REPO: &str = "XQS154921/PrivateChat";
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
        .connect_timeout(Duration::from_secs(12))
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

#[tauri::command]
pub(super) async fn check_update() -> Reply<Option<Update>> {
    let response = http()?
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| "无法连接 GitHub，请检查网络")?;
    if !response.status().is_success() {
        return Err(format!("GitHub 返回 {}，请稍后重试", response.status()));
    }
    let release = response.json().await.map_err(|_| "无法读取发行信息")?;
    select(
        release,
        env!("CARGO_PKG_VERSION"),
        cfg!(target_os = "android"),
    )
}

fn valid(update: &Update, data: &[u8]) -> bool {
    data.len() as u64 == update.size && format!("{:x}", Sha256::digest(data)) == update.sha256
}

async fn download(update: &Update) -> Reply<Vec<u8>> {
    let mut response = http()?
        .get(&update.url)
        .send()
        .await
        .map_err(|_| "下载失败，请检查网络")?;
    if !response.status().is_success() {
        return Err("GitHub 安装包暂不可用".into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "下载中断，请重试")? {
        if (data.len() + chunk.len()) as u64 > update.size {
            return Err("安装包大小不符".into());
        }
        data.extend_from_slice(&chunk);
    }
    if !valid(update, &data) {
        return Err("安装包校验失败，已停止安装".into());
    }
    Ok(data)
}

#[tauri::command]
pub(super) async fn install_update(app: AppHandle, webview: Webview, version: String) -> Reply<()> {
    let _lock = DOWNLOAD.try_lock().map_err(|_| "更新正在进行中")?;
    // Re-resolve on the native side. Never accept a path, URL or hash from the webview.
    let update = check_update()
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
        let data = download(&update).await?;
        tokio::fs::write(&file, data)
            .await
            .map_err(|_| "无法写入安装包，请检查可用空间")?;
    }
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
            let data = download(&update).await.unwrap();
            assert!(valid(&update, &data));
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
