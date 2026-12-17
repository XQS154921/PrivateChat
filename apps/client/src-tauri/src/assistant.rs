//! Volatile, isolated assistant session. No chat client, account or filesystem handle.
use reqwest::{redirect::Policy, Client as Http, Url};
use serde::{Deserialize, Serialize};
use std::{sync::Mutex, time::Duration};
use tauri::State;

type Reply<T> = Result<T, String>;
#[derive(Default)]
pub(super) struct Assistant(Mutex<Option<Session>>);
struct Session {
    endpoint: Endpoint,
    model: String,
    history: Vec<Turn>,
    id: u64,
    revision: u64,
}
#[derive(Clone, Serialize, Deserialize)]
struct Turn {
    role: String,
    content: String,
}
struct Endpoint {
    base: Url,
    key: String,
}
impl Endpoint {
    fn new(url: &str, key: String) -> Reply<Self> {
        let mut base = Url::parse(url.trim()).map_err(|_| "请输入完整的接口地址")?;
        if !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.scheme() != "https"
            || base.host().is_none()
        {
            return Err("请使用不含账号和查询参数的 HTTPS 接口地址".into());
        }
        let path = base.path().trim_end_matches('/');
        let path = path
            .strip_suffix("/chat/completions")
            .or_else(|| path.strip_suffix("/models"))
            .unwrap_or(path);
        let path = if path.is_empty() {
            "/v1/".to_owned()
        } else {
            format!("{path}/")
        };
        base.set_path(&path);
        if key.is_empty() || key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("请检查 API Key".into());
        }
        Ok(Self { base, key })
    }
    fn request(&self, method: reqwest::Method, path: &str) -> Reply<reqwest::RequestBuilder> {
        let http = Http::builder()
            .https_only(true)
            .redirect(Policy::none())
            .timeout(Duration::from_secs(90))
            .connect_timeout(Duration::from_secs(12))
            .build()
            .map_err(|_| "无法创建连接")?;
        Ok(http
            .request(method, self.base.join(path).map_err(|_| "接口地址无效")?)
            .bearer_auth(&self.key))
    }
}

async fn response<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder) -> Reply<T> {
    let mut response = request
        .send()
        .await
        .map_err(|_| "连接失败，请检查地址、证书或网络")?;
    match response.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err("接口拒绝访问，请检查 Key 和模型权限".into()),
        429 => return Err("服务繁忙或额度不足，请稍后重试".into()),
        status => return Err(format!("接口返回 {status}，请检查接口地址和模型")),
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "响应中断")? {
        if data.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err("响应过大".into());
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "接口响应不符合 OpenAI 兼容格式".into())
}

#[derive(Deserialize)]
struct Models {
    data: Vec<Model>,
}
#[derive(Deserialize)]
struct Model {
    id: String,
}
impl Models {
    fn ids(self) -> Vec<String> {
        let mut ids: Vec<_> = self
            .data
            .into_iter()
            .map(|m| m.id)
            .filter(|id| valid_model(id))
            .take(4096)
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }
}
fn valid_model(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

#[tauri::command]
pub(super) async fn ai_models(url: String, key: String) -> Reply<Vec<String>> {
    let endpoint = Endpoint::new(&url, key)?;
    let models: Models = response(
        endpoint
            .request(reqwest::Method::GET, "models")?
            .timeout(Duration::from_secs(18)),
    )
    .await?;
    Ok(models.ids())
}

#[tauri::command]
pub(super) fn configure_ai(
    state: State<'_, Assistant>,
    url: String,
    key: String,
    model: String,
) -> Reply<String> {
    if !valid_model(&model) {
        return Err("模型名称无效".into());
    }
    let endpoint = Endpoint::new(&url, key)?;
    let address = endpoint.base.to_string();
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    *state.0.lock().map_err(|_| "AI 会话不可用")? = Some(Session {
        endpoint,
        model,
        history: Vec::new(),
        id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        revision: 0,
    });
    Ok(address)
}

#[tauri::command]
pub(super) fn clear_ai(state: State<'_, Assistant>, disable: bool) -> Reply<()> {
    let mut session = state.0.lock().map_err(|_| "AI 会话不可用")?;
    if disable {
        *session = None;
    } else if let Some(s) = session.as_mut() {
        s.history.clear();
        s.revision += 1;
    }
    Ok(())
}

#[derive(Deserialize)]
struct Chat {
    choices: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    message: Turn,
}
#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    messages: &'a [Turn],
}

#[tauri::command]
pub(super) async fn ask_ai(state: State<'_, Assistant>, text: String) -> Reply<String> {
    if text.trim().is_empty() || text.len() > 32768 {
        return Err("请输入 1 至 32768 字节的内容".into());
    }
    let (request, id, revision, mut turns) = {
        let guard = state.0.lock().map_err(|_| "AI 会话不可用")?;
        let session = guard.as_ref().ok_or("AI 未开启")?;
        let mut turns = session.history.clone();
        turns.push(Turn {
            role: "user".into(),
            content: text,
        });
        let request = session
            .endpoint
            .request(reqwest::Method::POST, "chat/completions")?
            .json(&Request {
                model: &session.model,
                messages: &turns,
            });
        (request, session.id, session.revision, turns)
    };
    let result: Chat = response(request).await?;
    let answer = result
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content)
        .filter(|t| !t.trim().is_empty() && t.len() <= 128 * 1024)
        .ok_or("未收到有效的文字回复")?;
    let mut guard = state.0.lock().map_err(|_| "AI 会话不可用")?;
    let session = guard
        .as_mut()
        .filter(|s| s.id == id && s.revision == revision)
        .ok_or("会话已清空")?;
    turns.push(Turn {
        role: "assistant".into(),
        content: answer.clone(),
    });
    turns.drain(..turns.len().saturating_sub(20));
    session.history = turns;
    session.revision += 1;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize_and_limit_ai_destinations() {
        for url in [
            "https://example.org",
            "https://example.org/v1/",
            "https://example.org/v1/chat/completions",
        ] {
            assert_eq!(
                Endpoint::new(url, "test".into()).unwrap().base.as_str(),
                "https://example.org/v1/"
            );
        }
        for url in [
            "http://example.org",
            "https://example.org?key=test",
            "https://user@example.org",
        ] {
            assert!(Endpoint::new(url, "test".into()).is_err());
        }
        let models: Models =
            serde_json::from_str(r#"{"data":[{"id":"z"},{"id":"a"},{"id":"z"},{"id":""}]}"#)
                .unwrap();
        assert_eq!(models.ids(), ["a", "z"]);
    }
    #[test]
    fn assistant_request_contains_only_its_own_turns() {
        let turns = [Turn {
            role: "user".into(),
            content: "hello".into(),
        }];
        let data = serde_json::to_value(Request {
            model: "demo",
            messages: &turns,
        })
        .unwrap();
        assert_eq!(
            data,
            serde_json::json!({"model":"demo","messages":[{"role":"user","content":"hello"}]})
        );
    }
}
