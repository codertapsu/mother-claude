//! Sessions a restart stopped (`claude::restarts`): the Sessions page's
//! *Stopped by a restart* group, and how long it keeps them (Settings ›
//! Session list).
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/restarts` | Authed | `{keepDays, maxKeepDays, count}` |
//! | `PUT /api/restarts {keepDays}` | ManageData | keeps them that many days (1–365); `null`: until continued or dismissed |
//! | `DELETE /api/restarts` | Authed | dismisses them all: `{dismissed}` |
//! | `DELETE /api/sessions/{id}/restart` | Authed, a peer's `control` | dismisses one: `{dismissed}` (false: it had no mark) |
//!
//! A session's mark comes with its summary (`SessionSummary::restart`);
//! a dismiss takes it off at once. Continuing one is the session's own
//! `POST /api/sessions/{id}/continue`: once it runs, its mark goes. A
//! change of the days, or *Dismiss all*, goes out as `{t:"restarts"}`.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Body;
use crate::claude::ids;
use crate::claude::restarts::RestartsView;
use crate::server::auth::{note_device_action, Authed, ManageData};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws::{self, ServerEvent};
use crate::state::AppState;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Take the marks off these sessions' summaries.
async fn unmark(state: &AppState, ids: &[String]) {
    for id in ids {
        ws::patch_session(state, id, |s| s.restart = None).await;
    }
}

/// `GET /api/restarts`.
pub async fn get(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<RestartsView> {
    Json(state.restarts.view(now_ms()))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct KeepBody {
    /// Days to keep them; `null`: until continued or dismissed.
    pub keep_days: Option<u32>,
}

/// `PUT /api/restarts {keepDays}`.
pub async fn put(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(body): Body<KeepBody>,
) -> ApiResult<Json<RestartsView>> {
    let now = now_ms();
    let gone = state
        .restarts
        .set_keep_days(body.keep_days, now)
        .map_err(|m| ApiError::unprocessable("invalid_keep_days", m))?;
    unmark(&state, &gone).await;
    state.devices.audit.record(AuditEntry {
        detail: Some(json!({ "keepDays": body.keep_days })),
        ..AuditEntry::from_ctx(&ctx, "sessions.restarts.keep")
    });
    note_device_action(
        &state,
        &ctx,
        "changed how long sessions a restart stopped stay in the list",
    );
    state.broadcast(ServerEvent::Restarts);
    Ok(Json(state.restarts.view(now)))
}

/// `DELETE /api/restarts`: how many marks went.
#[derive(Debug, Serialize)]
pub struct DismissedAll {
    pub dismissed: usize,
}

/// `DELETE /api/restarts`.
pub async fn dismiss_all(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
) -> Json<DismissedAll> {
    let ids = state.restarts.dismiss_all();
    unmark(&state, &ids).await;
    if !ids.is_empty() {
        state.broadcast(ServerEvent::Restarts);
    }
    Json(DismissedAll {
        dismissed: ids.len(),
    })
}

/// `DELETE /api/sessions/{id}/restart`: whether it had a mark.
#[derive(Debug, Serialize)]
pub struct Dismissed {
    pub dismissed: bool,
}

/// `DELETE /api/sessions/{id}/restart`.
pub async fn dismiss(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Dismissed>> {
    ids::require_session_id(&id)?;
    let dismissed = state.restarts.dismiss(&id);
    if dismissed {
        unmark(&state, std::slice::from_ref(&id)).await;
    }
    Ok(Json(Dismissed { dismissed }))
}
