//! Pausing one session by hand and resuming one session
//! (`claude::usage_guard`, the session's *Pause…* and *Resume*).
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/sessions/{id}/pause` | Authed | what runs in it (`PausePreview`): the step, an answer it waits for, its background work; `confirm` when pausing asks first |
//! | `POST /api/sessions/{id}/pause` `{now?, background?, confirmed?}` | Authed (as the Interrupt button) | `{paused}`: it pauses at its safe moment (`now`: at once); `409 confirm_pause` (with `preview`) until confirmed when work runs, `409 cannot_pause` saying why, `409 already_paused`. Asked again while it waits for its moment: `now` and `background` from this one |
//! | `POST /api/sessions/{id}/resume` | Authed | `Resumed`: out of every pause that holds it (by hand or near a limit; the others stay), told what stopped; `409 not_paused` |
//!
//! Another computer reaches them through its proxy (`view` to read,
//! `control` to pause or resume). Each pause and resume is an audit line and,
//! from a device, a desktop notice.

use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

use super::Body;
use crate::claude::usage_guard::{self, PausePreview, PauseRequest, Resumed};
use crate::server::auth::{note_device_action, Authed};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::ApiResult;
use crate::state::AppState;

fn audit(state: &AppState, ctx: &ClientContext, action: &str, detail: Value, what: &str) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
    note_device_action(state, ctx, what);
}

/// `GET /api/sessions/{id}/pause`.
pub async fn preview(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<PausePreview>> {
    Ok(Json(usage_guard::preview(&state, &id).await?))
}

/// `POST /api/sessions/{id}/pause`.
pub async fn pause(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<PauseRequest>,
) -> ApiResult<Json<Value>> {
    let by = super::schedules::who(&state, &ctx);
    let paused = usage_guard::pause_session(&state, &by, &id, &body).await?;
    audit(
        &state,
        &ctx,
        "session.pause",
        json!({
            "session": id,
            "pause": paused.pause,
            "now": body.now,
            "background": body.background,
        }),
        "paused a session",
    );
    Ok(Json(json!({ "paused": paused })))
}

/// `POST /api/sessions/{id}/resume`.
pub async fn resume(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Resumed>> {
    let resumed = usage_guard::resume_session(&state, &id).await?;
    audit(
        &state,
        &ctx,
        "session.resume",
        json!({
            "session": id,
            "pauses": resumed.pauses,
            "told": resumed.told,
        }),
        "resumed a paused session",
    );
    Ok(Json(resumed))
}
