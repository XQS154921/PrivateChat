use private_chat_relay::{
    configured_bind, configured_data_dir, configured_enrollment_token, configured_storage_quota,
    router, spawn_cleanup_task, AppState,
};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--hash-admin-password") {
        use std::io::IsTerminal;
        anyhow::ensure!(
            !std::io::stdin().is_terminal(),
            "Use the install script's hidden password prompt"
        );
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let password = line.trim_end_matches(['\r', '\n']);
        println!("{}", private_chat_relay::hash_admin_password(password)?);
        return Ok(());
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .with_target(false)
        .init();
    let enrollment = configured_enrollment_token()?;
    let state = AppState::new(
        configured_data_dir(),
        enrollment,
        configured_storage_quota()?,
    )
    .await?
    .with_admin_password_hash(&match std::env::var("RELAY_ADMIN_PASSWORD_HASH") {
        Ok(id) => id,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(err) => return Err(err.into()),
    })?;
    spawn_cleanup_task(state.clone());
    let bind = configured_bind()?;
    let listener = TcpListener::bind(bind).await?;
    tracing::info!(address=%listener.local_addr()?,"private-chat relay listening");
    axum::serve(listener, router(state)).await?;
    Ok(())
}
