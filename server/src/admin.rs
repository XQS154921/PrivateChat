use super::*;
use axum::extract::{Path, Query, State};
use serde::Deserialize;

impl AppState {
    /// Only the operator can designate a device. A public mailbox ID is not a login credential.
    pub fn with_admin_mailbox(mut self, id: &str) -> anyhow::Result<Self> {
        self.admin_mailbox = if id.is_empty() {
            None
        } else {
            Some(
                Uuid::parse_str(id)
                    .map_err(|_| anyhow::anyhow!("Invalid RELAY_ADMIN_MAILBOX_ID"))?
                    .to_string(),
            )
        };
        Ok(self)
    }

    async fn require_admin(&self, headers: &HeaderMap) -> Result<String, ApiError> {
        let caller = authenticate_reader(self, headers).await?;
        if self.admin_mailbox.as_ref() != Some(&caller) {
            return Err(ApiError::Forbidden);
        }
        Ok(caller)
    }

    // The database commit revokes access immediately. Keep a durable work list across
    // restarts so interruption during disk cleanup never leaves unreachable chunks forever.
    pub(super) async fn drain_file_cleanup(&self) -> anyhow::Result<()> {
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM pending_file_cleanup")
            .fetch_all(&self.db)
            .await?;
        for id in ids {
            let lock = self.file_lock(&id).await;
            let _guard = lock.write().await;
            if remove_dir_if_exists(&self.files_dir.join(&id))
                .await
                .is_err()
            {
                tracing::warn!("File cleanup deferred until the next relay sweep");
                continue;
            }
            sqlx::query("DELETE FROM pending_file_cleanup WHERE id=?")
                .bind(id)
                .execute(&self.db)
                .await?;
        }
        Ok(())
    }

    async fn remove_mailbox(&self, id: &str) -> Result<(), ApiError> {
        let _membership = self.membership.write().await;
        let mut tx = internal(self.db.begin_with("BEGIN IMMEDIATE").await)?;
        // Keep other senders' shared transfers if another recipient is still waiting.
        internal(sqlx::query(
            "INSERT INTO pending_file_cleanup(id)
             SELECT id FROM files WHERE sender_mailbox_id=?
             UNION
             SELECT r.file_id FROM file_recipients r WHERE r.mailbox_id=?
             AND NOT EXISTS (SELECT 1 FROM file_recipients other
                WHERE other.file_id=r.file_id AND other.mailbox_id<>? AND other.completed_at IS NULL)"
        ).bind(id).bind(id).bind(id).execute(&mut *tx).await)?;
        internal(
            sqlx::query("DELETE FROM files WHERE id IN (SELECT id FROM pending_file_cleanup)")
                .execute(&mut *tx)
                .await,
        )?;
        internal(
            sqlx::query("DELETE FROM file_recipients WHERE mailbox_id=?")
                .bind(id)
                .execute(&mut *tx)
                .await,
        )?;
        // Cascades to the directory profile and this device's queued messages.
        let deleted = internal(
            sqlx::query("DELETE FROM mailboxes WHERE id=?")
                .bind(id)
                .execute(&mut *tx)
                .await,
        )?;
        if deleted.rows_affected() == 0 {
            return Err(ApiError::NotFound);
        }
        internal(tx.commit().await)
    }
}

#[derive(Deserialize)]
pub(super) struct Page {
    after: Option<String>,
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    mailbox_id: String,
    display_name: Option<String>,
    created_at: i64,
    last_seen: Option<i64>,
    online: bool,
}

pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Entry>>, ApiError> {
    state.require_admin(&headers).await?;
    // Include abandoned enrollments which never published a profile.
    let rows = internal(
        sqlx::query_as(
            "SELECT b.id AS mailbox_id,m.name AS display_name,b.created_at,m.last_seen,
         COALESCE(m.last_seen>=?,0) AS online FROM mailboxes b LEFT JOIN members m ON m.id=b.id
         WHERE b.id>? ORDER BY b.id LIMIT 100",
        )
        .bind(now_epoch() - 90)
        .bind(page.after.unwrap_or_default())
        .fetch_all(&state.db)
        .await,
    )?;
    Ok(Json(rows))
}

pub(super) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let admin = state.require_admin(&headers).await?;
    if id == admin {
        return Err(ApiError::Conflict("cannot remove the administrator device"));
    }
    state.remove_mailbox(&id).await?;
    if state.drain_file_cleanup().await.is_err() {
        tracing::warn!("Deferred removed mailbox file cleanup");
    }
    Ok(StatusCode::NO_CONTENT)
}
