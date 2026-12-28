//! Permissions' routes (`pending::rules`, docs/PERMISSIONS.md).
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/permissions` | Authed | `{rules: […], paused}` |
//! | `PATCH /api/permissions` `{paused}` | ManageData (resuming: the dangerous right) | pauses or resumes them all; answers the list |
//! | `POST /api/permissions` `{kind: "sessions", scope: "computer", ungated?, crossing?}` | ManageData and the dangerous right | every session here may talk to the others without asking (Settings › Sessions working together); `201` with the rule |
//! | … `{kind: "unasked", scope: "computer"}` | the same | *Never ask*: no session here that runs in Bypass permissions is asked what Claude Code still asks there (`pending::unasked`) |
//! | `PATCH /api/permissions/{id}` `{patterns?, scope?, ungated?, crossing?}` | ManageData (a change that allows more: the dangerous right) | the rule as it is now |
//! | `DELETE /api/permissions/{id}` | ManageData | removes one; answers the list |
//!
//! Rules are made by answering a card with `remember` (`pending::respond`),
//! but two that Settings turns on: every session talking to the others, and
//! no session in Bypass permissions being asked.
//! Pausing and removing only ever take away, so any paired device that may
//! manage data does them; resuming and a change that lets a rule allow more
//! are a standing grant, so they need the dangerous right, as saving one
//! for a project or the computer does. Each change is audited (never a
//! pattern's text) and told to every client as `{t:"permissions"}`.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::claude::model::{RuleKind, RuleScope};
use crate::pending::rules::{self, RuleError};
use crate::server::auth::{note_device_action, Authed, ManageData};
use crate::server::context::{ClientContext, Principal};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::server::ws::ServerEvent;
use crate::state::AppState;

fn list_answer(state: &AppState) -> Value {
    let (list, paused) = state.rules.list();
    let rules: Vec<Value> = list.iter().map(|r| rules::view(state, r)).collect();
    json!({ "rules": rules, "paused": paused })
}

fn unknown() -> ApiError {
    ApiError::not_found("permission_unknown", "No such permission.")
}

fn changed(state: &AppState, ctx: &ClientContext, action: &str, detail: Value, what: &str) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
    note_device_action(state, ctx, what);
    state.broadcast(ServerEvent::Permissions);
}

/// The dangerous right, for a change that lets Claude do more without
/// asking.
fn require_dangerous(ctx: &ClientContext, what: &str) -> ApiResult<()> {
    if !ctx.may_dangerous() {
        return Err(ApiError::dangerous_blocked(format!(
            "{what} lets Claude do more without asking: it needs this computer, or a device you \
             allowed dangerous actions."
        )));
    }
    ctx.note_dangerous(what);
    Ok(())
}

/// `GET /api/permissions`.
pub async fn list(Authed(_): Authed, State(state): State<AppState>) -> Json<Value> {
    Json(list_answer(&state))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PausedBody {
    paused: bool,
}

/// `PATCH /api/permissions` `{paused}`.
pub async fn set_paused(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(body): Body<PausedBody>,
) -> ApiResult<Json<Value>> {
    if body.paused == state.rules.paused() {
        return Ok(Json(list_answer(&state)));
    }
    if !body.paused {
        require_dangerous(&ctx, "Turning the permissions back on")?;
    }
    state.rules.set_paused(body.paused);
    if !body.paused {
        // What nobody wants to be asked about may wait since.
        crate::pending::settle_unasked(&state).await;
    }
    let (action, what) = if body.paused {
        ("permission.pause", "paused every permission")
    } else {
        ("permission.resume", "turned the permissions back on")
    };
    changed(&state, &ctx, action, json!({}), what);
    Ok(Json(list_answer(&state)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateBody {
    kind: RuleKind,
    scope: RuleScope,
    #[serde(default)]
    ungated: bool,
    #[serde(default)]
    crossing: bool,
}

/// Who saves a permission, by name: a paired device or computer, else this
/// computer.
fn saved_by(state: &AppState, ctx: &ClientContext) -> String {
    match &ctx.principal {
        Principal::Peer { machine, .. } => crate::machines::peer_name(state, machine),
        Principal::Device { .. } => ctx
            .device_id()
            .and_then(|device| state.devices.get(device))
            .map(|d| d.name)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "a paired device".to_string()),
        _ => crate::claude::paths::machine_noun().to_string(),
    }
}

/// `POST /api/permissions` `{kind: "sessions", scope: "computer", ungated?,
/// crossing?}`: every session here may read, message, ask and start the
/// others without asking — with `ungated`, sessions that run without
/// permission prompts too; with `crossing`, also between Claude and ChatGPT.
/// `{kind: "unasked", scope: "computer"}`: no session in Bypass permissions is
/// asked what Claude Code still asks there ([`crate::pending`]'s `unasked`).
/// Either is a standing grant: the dangerous right. The cards it covers that
/// wait now are answered.
pub async fn create(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(body): Body<CreateBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let never = body.kind == RuleKind::Unasked && !body.ungated && !body.crossing;
    if !(never || body.kind == RuleKind::Sessions) || body.scope != RuleScope::Computer {
        return Err(ApiError::unprocessable(
            "invalid_permission",
            "Only talking to other sessions, from every session here, and never asking sessions \
             in Bypass permissions are allowed this way: other permissions come from Allow for… \
             on a card.",
        ));
    }
    let what = match (never, body.ungated) {
        (true, _) => "Never asking sessions that run in Bypass permissions",
        (_, true) => "Letting sessions talk to sessions that run without permission prompts",
        _ => "Letting every session talk to the others",
    };
    require_dangerous(&ctx, what)?;
    let by = saved_by(&state, &ctx);
    let rule = state.rules.add(match never {
        true => rules::unasked_everywhere(&by),
        false => rules::sessions_everywhere(body.ungated, body.crossing, &by),
    });
    let did = match never {
        true => "turned off every question to sessions in Bypass permissions",
        false => "let sessions talk to each other without asking",
    };
    changed(
        &state,
        &ctx,
        "permission.add",
        rules::audit_detail(&rule),
        did,
    );
    crate::pending::settle_covered(&state, &rule).await;
    Ok((StatusCode::CREATED, Json(rules::view(&state, &rule))))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateBody {
    #[serde(default)]
    patterns: Option<Vec<String>>,
    #[serde(default)]
    scope: Option<RuleScope>,
    /// Talking to other sessions: also sessions that run without
    /// permission prompts.
    #[serde(default)]
    ungated: Option<bool>,
    /// Also what goes between Claude and ChatGPT.
    #[serde(default)]
    crossing: Option<bool>,
}

impl UpdateBody {
    fn change(&self) -> rules::Change<'_> {
        rules::Change {
            patterns: self.patterns.as_deref(),
            scope: self.scope,
            ungated: self.ungated,
            crossing: self.crossing,
        }
    }
}

/// `PATCH /api/permissions/{id}` `{patterns?, scope?, ungated?, crossing?}`.
pub async fn update(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<UpdateBody>,
) -> ApiResult<Json<Value>> {
    if !rules::is_rule_id(&id) {
        return Err(unknown());
    }
    let before = state.rules.get(&id).ok_or_else(unknown)?;
    // Judged first: a change that allows more needs the right.
    let (_, widened) = rules::changed(&before, body.change()).map_err(rule_error)?;
    if widened {
        require_dangerous(&ctx, "Widening a permission")?;
    }
    let (rule, _) = state.rules.update(&id, body.change()).map_err(rule_error)?;
    if widened {
        // What it allows now may answer cards that wait.
        crate::pending::settle_covered(&state, &rule).await;
    }
    changed(
        &state,
        &ctx,
        "permission.update",
        rules::audit_detail(&rule),
        "changed a permission",
    );
    Ok(Json(rules::view(&state, &rule)))
}

/// `DELETE /api/permissions/{id}`.
pub async fn remove(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if !rules::is_rule_id(&id) {
        return Err(unknown());
    }
    let rule = state.rules.remove(&id).ok_or_else(unknown)?;
    changed(
        &state,
        &ctx,
        "permission.remove",
        rules::audit_detail(&rule),
        "removed a permission",
    );
    Ok(Json(list_answer(&state)))
}

fn rule_error(e: RuleError) -> ApiError {
    match e {
        RuleError::NotFound => unknown(),
        RuleError::Invalid(m) => ApiError::unprocessable("invalid_pattern", m),
    }
}
