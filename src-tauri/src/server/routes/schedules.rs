//! Scheduled prompts' routes (`claude::schedule`, Help › Schedule a prompt).
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/sessions/{id}/schedules` | Authed | `{schedules: [...], zone}` — the session's, the next to send first |
//! | `POST /api/sessions/{id}/schedules` `{prompt, repeat}` | Authed (as sending a message) | `201` with the new one |
//! | `POST /api/sessions/{id}/schedules/preview` `{repeat}` | Authed | `{next: [ms…], zone}` — its next three times, or `422` saying what is wrong |
//! | `PATCH /api/sessions/{id}/schedules/{sid}` `{prompt?, repeat?, enabled?}` | Authed | the one as it is now |
//! | `DELETE /api/sessions/{id}/schedules/{sid}` | Authed | `{schedules}` left |
//! | `POST /api/sessions/{id}/schedules/{sid}/run` | Authed | sends it now; the one, its last run said |
//! | `GET /api/schedules` | Authed | every session's (Sessions › Scheduled), each with its session's `sessionName` and `projectName` while this computer knows it |
//!
//! `repeat` is `{kind: "once", at}` (epoch ms), `{kind: "daily", time}`
//! (`HH:MM`), `{kind: "weekly", days: [0–6, 0 Sunday], time}` or `{kind:
//! "cron", expr}`; times are this computer's local time, whose offset from
//! UTC `zone.offsetMinutes` gives. Another computer reaches the session's
//! routes through its proxy (`view` to read, `control` to change). Every
//! change is an audit line with the prompt's SHA-256, never its text, and a
//! `{t:"schedules", session}` frame.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{Local, Offset};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::claude::schedule::{self, Repeat, Schedule, ScheduleError};
use crate::server::auth::Authed;
use crate::server::context::{ClientContext, Principal};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// This computer's offset from UTC now (minutes), which its times are in.
fn zone() -> Value {
    let secs = Local::now().offset().fix().local_minus_utc();
    json!({ "offsetMinutes": secs / 60 })
}

fn unknown() -> ApiError {
    ApiError::not_found("schedule_unknown", "No such scheduled prompt.")
}

fn invalid(msg: String) -> ApiError {
    ApiError::unprocessable("invalid_schedule", msg)
}

fn error(e: ScheduleError) -> ApiError {
    match e {
        ScheduleError::NotFound => unknown(),
        ScheduleError::Invalid(m) => invalid(m),
    }
}

/// Who acts, by name: a paired device or computer, else this computer.
pub(crate) fn who(state: &AppState, ctx: &ClientContext) -> String {
    match &ctx.principal {
        Principal::Peer { machine, .. } => crate::machines::peer_name(state, machine),
        Principal::Device { .. } => ctx
            .device_id()
            .and_then(|device| state.devices.get(device))
            .map(|d| d.name)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "a paired device".to_string()),
        Principal::LocalScript => "a script on this computer".to_string(),
        _ => crate::claude::paths::machine_noun().to_string(),
    }
}

fn audit(state: &AppState, ctx: &ClientContext, action: &str, s: &Schedule) {
    state.devices.audit.record(AuditEntry {
        detail: Some(json!({
            "schedule": s.id,
            "session": s.session,
            "repeat": s.repeat,
            "enabled": s.enabled,
            "promptSha256": crate::claude::secrets::sha256_hex(s.prompt.as_bytes()),
        })),
        ..AuditEntry::from_ctx(ctx, action)
    });
    crate::server::auth::note_device_action(state, ctx, "changed a scheduled prompt");
}

fn list_answer(state: &AppState, session: &str) -> Value {
    let list: Vec<Value> = state
        .schedules
        .for_session(session)
        .iter()
        .map(Schedule::view)
        .collect();
    json!({ "schedules": list, "zone": zone() })
}

/// `GET /api/sessions/{id}/schedules`.
pub async fn list(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    crate::claude::ids::require_session_id(&id)?;
    Ok(Json(list_answer(&state, &id)))
}

/// `GET /api/schedules`.
pub async fn all(Authed(_): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut list: Vec<Value> = Vec::new();
    for s in state.schedules.all() {
        let mut v = s.view();
        // The list names each prompt's session, ended ones too (they are
        // continued with their prompt).
        if let (Some(sum), Some(obj)) = (state.find_session(&s.session).await, v.as_object_mut()) {
            obj.insert("sessionName".into(), json!(session_name(&sum)));
            obj.insert("projectName".into(), json!(sum.project_name));
        }
        list.push(v);
    }
    Json(json!({ "schedules": list, "zone": zone() }))
}

/// A session as people know it: its title, else its name, else its
/// project.
fn session_name(s: &crate::claude::model::SessionSummary) -> String {
    s.title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| Some(s.name.clone()).filter(|n| !n.trim().is_empty()))
        .unwrap_or_else(|| s.project_name.clone())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateBody {
    prompt: String,
    repeat: Repeat,
}

/// `POST /api/sessions/{id}/schedules`.
pub async fn create(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<CreateBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    crate::claude::ids::require_session_id(&id)?;
    if state.find_session(&id).await.is_none() {
        return Err(ApiError::not_found(
            "session_unknown",
            "No such session here.",
        ));
    }
    let s = Schedule::new(
        &id,
        &body.prompt,
        body.repeat,
        &who(&state, &ctx),
        ctx.may_dangerous(),
        ctx.is_desktop(),
        now_ms(),
    )
    .map_err(invalid)?;
    let s = state.schedules.add(s).map_err(error)?;
    audit(&state, &ctx, "schedule.add", &s);
    schedule::publish(&state, &id);
    Ok((StatusCode::CREATED, Json(s.view())))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewBody {
    repeat: Repeat,
}

/// `POST /api/sessions/{id}/schedules/preview`: its next three times.
pub async fn preview(
    Authed(_): Authed,
    Path(id): Path<String>,
    Body(body): Body<PreviewBody>,
) -> ApiResult<Json<Value>> {
    crate::claude::ids::require_session_id(&id)?;
    let now = now_ms();
    let repeat = body.repeat.checked(now).map_err(invalid)?;
    let mut next = Vec::new();
    let mut after = now;
    while next.len() < 3 {
        let Some(t) = (match &repeat {
            Repeat::Once { at } => (next.is_empty()).then_some(*at),
            r => r.next_after(after),
        }) else {
            break;
        };
        next.push(t);
        after = t;
    }
    Ok(Json(json!({ "next": next, "zone": zone() })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateBody {
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    repeat: Option<Repeat>,
    #[serde(default)]
    enabled: Option<bool>,
}

/// `PATCH /api/sessions/{id}/schedules/{sid}`: its prompt, its times, on or
/// paused. A new time, or turning it back on, counts its next time from now.
pub async fn update(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, sid)): Path<(String, String)>,
    Body(body): Body<UpdateBody>,
) -> ApiResult<Json<Value>> {
    crate::claude::ids::require_session_id(&id)?;
    if !schedule::is_schedule_id(&sid) {
        return Err(unknown());
    }
    let now = now_ms();
    let dangerous = ctx.may_dangerous();
    let desktop = ctx.is_desktop();
    let s = state
        .schedules
        .update(&id, &sid, |s| {
            if let Some(p) = &body.prompt {
                s.prompt = schedule::checked_prompt(p)?;
            }
            let mut recount = false;
            if let Some(r) = body.repeat.clone() {
                s.repeat = r.checked(now)?;
                recount = true;
            }
            if let Some(on) = body.enabled {
                recount |= on && !s.enabled;
                s.enabled = on;
            }
            if recount {
                s.next_at = match &s.repeat {
                    schedule::Repeat::Once { at } => (*at >= now - 60_000).then_some(*at),
                    r => r.next_after(now),
                };
                s.waiting = None;
            }
            // Its delivery acts with the right of who changed it last.
            s.dangerous = dangerous;
            s.desktop = desktop;
            Ok(())
        })
        .map_err(error)?;
    audit(&state, &ctx, "schedule.update", &s);
    schedule::publish(&state, &id);
    Ok(Json(s.view()))
}

/// `DELETE /api/sessions/{id}/schedules/{sid}`.
pub async fn remove(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, sid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    crate::claude::ids::require_session_id(&id)?;
    if !schedule::is_schedule_id(&sid) {
        return Err(unknown());
    }
    let s = state.schedules.remove(&id, &sid).ok_or_else(unknown)?;
    audit(&state, &ctx, "schedule.remove", &s);
    schedule::publish(&state, &id);
    Ok(Json(list_answer(&state, &id)))
}

/// `POST /api/sessions/{id}/schedules/{sid}/run`: *Send now*.
pub async fn run_now(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, sid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    crate::claude::ids::require_session_id(&id)?;
    if !schedule::is_schedule_id(&sid) {
        return Err(unknown());
    }
    // Sent with the right of who asks now.
    let dangerous = ctx.may_dangerous();
    let desktop = ctx.is_desktop();
    state
        .schedules
        .update(&id, &sid, |s| {
            s.dangerous = dangerous;
            s.desktop = desktop;
            Ok(())
        })
        .map_err(error)?;
    let by = who(&state, &ctx);
    let s = schedule::run_now(&state, &id, &sid, &by)
        .await
        .ok_or_else(unknown)?;
    crate::server::auth::note_device_action(&state, &ctx, "sent a scheduled prompt now");
    Ok(Json(s.view()))
}
