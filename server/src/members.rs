use super::*;
use axum::extract::{Query, State};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Profile {
    name: String,
    public_key: [u8; 32],
}

#[derive(Serialize)]
pub(super) struct Member {
    id: String,
    name: String,
    public_key: [u8; 32],
    online: bool,
}

#[derive(Deserialize)]
pub(super) struct Page {
    after: Option<String>,
}

// The mailbox comes only from the authenticated session, never from the profile.
pub(super) async fn heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(profile): Json<Profile>,
) -> Result<StatusCode, ApiError> {
    let _membership = state.membership.read().await;
    let id = authenticate_reader(&state, &headers).await?;
    let name = profile.name.trim();
    if !(1..=48).contains(&name.chars().count())
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        || profile.public_key == [0; 32]
    {
        return Err(ApiError::BadRequest("invalid profile"));
    }
    let updated = internal(
        sqlx::query(
            "INSERT INTO members(id,name,public_key,last_seen) VALUES(?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET last_seen=excluded.last_seen,name=excluded.name
         WHERE members.public_key=excluded.public_key",
        )
        .bind(id)
        .bind(name)
        .bind(profile.public_key.as_slice())
        .bind(now_epoch())
        .execute(&state.db)
        .await,
    )?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::Conflict("device key changed"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(page): Query<Page>,
) -> Result<Json<Vec<Member>>, ApiError> {
    authenticate_reader(&state, &headers).await?;
    let rows = internal(
        sqlx::query_as::<_, (String, String, Vec<u8>, i64)>(
            "SELECT id,name,public_key,last_seen FROM members WHERE id>? ORDER BY id LIMIT 100",
        )
        .bind(page.after.unwrap_or_default())
        .fetch_all(&state.db)
        .await,
    )?;
    let cutoff = now_epoch() - 90;
    let mut members = Vec::with_capacity(rows.len());
    for (id, name, key, seen) in rows {
        members.push(Member {
            id,
            name,
            public_key: internal(key.try_into())?,
            online: seen >= cutoff,
        });
    }
    Ok(Json(members))
}
