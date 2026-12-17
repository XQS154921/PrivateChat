use super::*;
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::extract::State;
use serde::Deserialize;
use std::time::Instant;

const SESSION_TTL: Duration = Duration::from_secs(15 * 60);
const LOGIN_WINDOW: Duration = Duration::from_secs(60);
const SESSION_HEADER: &str = "x-admin-session";

pub fn hash_admin_password(password: &str) -> anyhow::Result<String> {
    anyhow::ensure!(
        (12..=128).contains(&password.chars().count())
            && !password.trim().is_empty()
            && !password.chars().any(char::is_control),
        "Choose a password of 12 to 128 characters without control characters"
    );
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| anyhow::anyhow!("Cannot hash password"))
}

pub(super) struct Admin {
    verifier: String,
    sessions: Mutex<HashMap<String, Session>>,
    attempts: Mutex<Vec<(String, Instant)>>,
    workers: Arc<tokio::sync::Semaphore>,
}

struct Session {
    digest: String,
    expires: Instant,
}

impl Admin {
    async fn begin_attempt(
        &self,
        caller: &str,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, ApiError> {
        let permit = self
            .workers
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::LoginLimited)?;
        let mut attempts = self.attempts.lock().await;
        attempts.retain(|(_, start)| start.elapsed() < LOGIN_WINDOW);
        if attempts.len() >= 30 || attempts.iter().filter(|(id, _)| id == caller).count() >= 5 {
            return Err(ApiError::LoginLimited);
        }
        attempts.push((caller.to_owned(), Instant::now()));
        Ok(permit)
    }

    async fn valid_session(&self, caller: &str, token: &str) -> bool {
        let mut sessions = self.sessions.lock().await;
        sessions.retain(|_, s| s.expires > Instant::now());
        sessions
            .get(caller)
            .is_some_and(|s| token_matches(token, &s.digest))
    }
}

impl AppState {
    pub fn with_admin_password_hash(mut self, hash: &str) -> anyhow::Result<Self> {
        self.admin = if hash.is_empty() {
            None
        } else {
            let phc = PasswordHash::new(hash)
                .map_err(|_| anyhow::anyhow!("Invalid RELAY_ADMIN_PASSWORD_HASH"))?;
            anyhow::ensure!(
                phc.algorithm.as_str() == "argon2id" && phc.salt.is_some() && phc.hash.is_some(),
                "Use --hash-admin-password to generate RELAY_ADMIN_PASSWORD_HASH"
            );
            Some(Arc::new(Admin {
                verifier: hash.to_string(),
                sessions: Mutex::default(),
                attempts: Mutex::default(),
                workers: Arc::new(tokio::sync::Semaphore::new(2)),
            }))
        };
        Ok(self)
    }

    pub(super) async fn require_admin(&self, headers: &HeaderMap) -> Result<String, ApiError> {
        let caller = authenticate_reader(self, headers).await?;
        let admin = self.admin.as_ref().ok_or(ApiError::AdminDisabled)?;
        let token = headers
            .get(SESSION_HEADER)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() == 43)
            .ok_or(ApiError::Forbidden)?;
        if !admin.valid_session(&caller, token).await {
            return Err(ApiError::Forbidden);
        }
        Ok(caller)
    }

    pub(super) async fn end_admin_session(&self, caller: &str) {
        if let Some(admin) = self.admin.as_ref() {
            admin.sessions.lock().await.remove(caller);
        }
    }
}

#[derive(Deserialize)]
pub(super) struct Login {
    password: String,
}

#[derive(Serialize)]
pub(super) struct Grant {
    token: String,
    expires_in: u64,
}

pub(super) async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(login): Json<Login>,
) -> Result<impl IntoResponse, ApiError> {
    let caller = authenticate_reader(&state, &headers).await?;
    let admin = state.admin.as_ref().ok_or(ApiError::AdminDisabled)?;
    let permit = admin.begin_attempt(&caller).await?;
    let verifier = admin.verifier.clone();
    // Keep the CPU and memory cost off the async runtime, including on disconnect.
    let valid = internal(
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            PasswordHash::new(&verifier).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(login.password.as_bytes(), &hash)
                    .is_ok()
            })
        })
        .await,
    )?;
    if !valid {
        return Err(ApiError::Forbidden);
    }
    let _guard = state.membership.read().await;
    authenticate_reader(&state, &headers).await?;
    let token = mint_token()?;
    let mut sessions = admin.sessions.lock().await;
    sessions.retain(|_, s| s.expires > Instant::now());
    sessions.insert(
        caller,
        Session {
            digest: token_hash(&token),
            expires: Instant::now() + SESSION_TTL,
        },
    );
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(Grant {
            token,
            expires_in: SESSION_TTL.as_secs(),
        }),
    ))
}

pub(super) async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let caller = authenticate_reader(&state, &headers).await?;
    let admin = state.admin.as_ref().ok_or(ApiError::AdminDisabled)?;
    let token = headers
        .get(SESSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Forbidden)?;
    let mut sessions = admin.sessions.lock().await;
    if sessions
        .get(&caller)
        .is_some_and(|s| token_matches(token, &s.digest))
    {
        sessions.remove(&caller);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn expired_grants_and_bounded_attempts() {
        assert!(hash_admin_password("too short").is_err());
        let admin = Admin {
            verifier: String::new(),
            sessions: Mutex::default(),
            attempts: Mutex::default(),
            workers: Arc::new(tokio::sync::Semaphore::new(2)),
        };
        admin.sessions.lock().await.insert(
            "one".into(),
            Session {
                digest: token_hash("session"),
                expires: Instant::now(),
            },
        );
        assert!(!admin.valid_session("one", "session").await);
        for _ in 0..5 {
            drop(admin.begin_attempt("one").await.unwrap());
        }
        assert!(matches!(
            admin.begin_attempt("one").await,
            Err(ApiError::LoginLimited)
        ));
        assert!(admin.begin_attempt("two").await.is_ok());
    }
}
