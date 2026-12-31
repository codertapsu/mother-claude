//! Driving sessions (design §4.5 "Control", §5.3).
//!
//! Owner: **B3 (owned control)**. The foundation wrote the dispatchers: every
//! control route resolves the session's channel ([`route_for`]) and calls the
//! owning subsystem's facade:
//!
//! | channel | callee (owner) |
//! |---|---|
//! | HTTP bridge conversation | `crate::bridge` |
//! | owned (live control handle) | `crate::claude::owned` (B3) |
//! | tmux | `crate::claude::tmux` (B4) |
//! | hooks active | `crate::server::hooks` (B4) |
//! | experimental PTY (background) | `super::foreign::pty_inject_text` (B4) |
//! | none | `409 no_channel` with the session's capability notes |
//!
//! The channel for foreign sessions comes from `SessionSummary.control.channel`
//! (computed by `claude::caps`), so B4 changes routing by changing the caps.
//! B3 fills in the owned facade and may extend these handlers; keep the
//! dispatcher order (bridge → owned → caps channel).
//!
//! **No unapproved execution for callers without dangerous rights:** a
//! message, `/continue` or spawn into a session whose effective permission
//! mode is bypassPermissions needs L (`may_dangerous`), whatever the channel.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::foreign;
use super::Body;
use crate::claude::model::{
    Access, Assistant, ControlChannel, Delivery, ImageInput, MessageReceipt, NoticeLevel,
    PendingItem, PendingKind, PendingSource, Question, QuestionOption, QueueStatus, SessionSummary,
};
use crate::claude::owned::{self, Caller, ContinueRequest, SpawnRequest};
use crate::claude::tmux;
use crate::machines::work::roles::host;
use crate::orchestration::launcher::wake::{self, Said};
use crate::orchestration::roster;
use crate::pending::{self, Decision, RespondBody};
use crate::server::auth::{require_dangerous, Authed, SidecarOnly};
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::server::{hooks, ws};
use crate::state::AppState;

/// How a session can be reached right now.
#[derive(Debug, Clone)]
pub enum Route {
    /// A conversation of the HTTP bridge's Agent SDK host.
    Bridge,
    /// A ChatGPT conversation (docs/CHATGPT.md).
    ChatGpt,
    /// A child Mother Claude holds a live control handle for.
    Owned,
    /// A foreign session in a tmux pane.
    Tmux(SessionSummary),
    /// A foreign session with the hooks plugin active.
    Hooks(SessionSummary),
    /// A background session driven through experimental PTY attach.
    Pty(SessionSummary),
    /// Nothing reaches it.
    None(SessionSummary),
}

/// Resolve the channel for session `id` (404 when unknown).
pub async fn route_for(state: &AppState, id: &str) -> ApiResult<Route> {
    if state.bridge.thread(id).await.is_some() {
        return Ok(Route::Bridge);
    }
    if state.chatgpt.threads.has(id) {
        return Ok(Route::ChatGpt);
    }
    // Restarting with other settings: not even its new process takes
    // anything before the restart is done (one that ends before it took its
    // first message puts the session back as it ran).
    if state.control.switches.is_restarting(id) {
        return Err(owned::session_restarting());
    }
    if owned::has_handle(state, id) {
        return Ok(Route::Owned);
    }
    // Between its stop and its resume under another account.
    if let Some(e) = state.control.switches.holding(id) {
        return Err(e);
    }
    // It lives on another computer now (or is moving there): driven there.
    crate::machines::lease::require_here(state, id)?;
    let s = state
        .find_session(id)
        .await
        .ok_or_else(|| ApiError::no_such_session(id))?;
    Ok(match s.control.channel {
        ControlChannel::Tmux => Route::Tmux(s),
        ControlChannel::Hooks => Route::Hooks(s),
        ControlChannel::Pty => Route::Pty(s),
        // `Owned` in the caps without a live handle = the child is gone.
        ControlChannel::Owned | ControlChannel::None => Route::None(s),
    })
}

/// `409 no_channel`, carrying the capability notes for the UI.
pub fn no_channel(s: &SessionSummary) -> ApiError {
    ApiError::conflict(
        "no_channel",
        "Mother Claude cannot reach this session. Turn on Sessions started elsewhere on the \
         desktop (Sessions started elsewhere), or continue it here as an owned \
         session.",
    )
    .with("notes", json!(s.control.notes))
    .with("limits", json!(s.control.limits))
}

fn unsupported(what: &str, route: &Route) -> ApiError {
    match route {
        Route::None(s) => no_channel(s),
        _ => ApiError::conflict(
            "not_supported",
            format!("{what} is not supported for this session's control channel."),
        ),
    }
}

fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

/// How long a dashboard → bridge-host call may take.
const BRIDGE_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// 403 unless the caller may cause unapproved execution: the target runs in
/// bypassPermissions, so anything it is told runs with nobody approving it.
async fn gate_unapproved(state: &AppState, ctx: &ClientContext, id: &str) -> ApiResult<()> {
    if owned::runs_unapproved(state, id).await {
        require_dangerous(
            ctx,
            "This session runs without permission prompts (bypassPermissions); driving it",
        )?;
    }
    Ok(())
}

/// `POST /api/sessions` → `201 {id}` (bypass-class modes = L).
pub async fn spawn(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(req): Body<SpawnRequest>,
) -> ApiResult<Response> {
    if req.assistant == Some(Assistant::ChatGpt) {
        let id = spawn_chatgpt(&state, &ctx, req).await?;
        return Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response());
    }
    if req.cwd.trim().is_empty() {
        return Err(ApiError::unprocessable("invalid_cwd", "`cwd` is required."));
    }
    if owned::is_dangerous_mode(req.permission_mode.as_deref()) {
        require_dangerous(&ctx, "Starting a session without permission prompts")?;
    }
    let id = owned::spawn_as(&state, Caller::of(&ctx), req).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `POST /api/sessions {assistant: "chatgpt"}`: a ChatGPT conversation, in
/// a folder the same rules as for Claude's sessions let the caller use —
/// without one, in the folder for conversations about no project
/// (`chatgpt::home`).
async fn spawn_chatgpt(
    state: &AppState,
    ctx: &ClientContext,
    req: SpawnRequest,
) -> ApiResult<String> {
    use crate::chatgpt::{home, routes::gate_access, threads};
    let access = req.access.unwrap_or_default();
    gate_access(ctx, access)?;
    let none = req.cwd.trim().is_empty() || state.chatgpt.is_folder(&req.cwd);
    let cwd = match none {
        true => home::ready(state).await?,
        false => owned::launch_cwd(&state.home, &req.cwd, Caller::of(ctx))?,
    };
    let given = |v: Option<String>| v.filter(|v| !v.trim().is_empty());
    let id = threads::start(
        state,
        threads::Start {
            cwd,
            prompt: req.prompt.unwrap_or_default(),
            images: req.images,
            model: given(req.model)
                .as_deref()
                .map(owned::validate_model)
                .transpose()?,
            effort: given(req.effort)
                .as_deref()
                .map(threads::check_effort)
                .transpose()?,
            access,
            name: None,
            restricted: !ctx.may_dangerous(),
        },
    )
    .await?;
    if access == Access::Full {
        ctx.note_dangerous("a ChatGPT conversation with full access");
    }
    Ok(id)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageBody {
    pub text: String,
    pub images: Vec<ImageInput>,
}

/// `POST /api/sessions/{id}/message` → `{delivery, messageId}`.
pub async fn message(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<MessageBody>,
) -> ApiResult<Json<MessageReceipt>> {
    if body.text.trim().is_empty() && body.images.is_empty() {
        return Err(ApiError::unprocessable("empty_message", "Send some text."));
    }
    let sent = deliver_with(&state, &ctx, &id, &body.text, &body.images);
    sent.await.map(Json)
}

/// A message to the stopped session of a role of a team here: the role goes
/// on with it, started as its team starts it (`launcher::wake`). `None`: it
/// goes to the session as any message does.
async fn wake_role(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<Option<MessageReceipt>> {
    let said = || Said::new(text, images);
    let woken = wake::wake_with(state, ctx.may_dangerous(), id, said).await?;
    if let Some(session) = woken.as_ref().and_then(|r| r.session.as_deref()) {
        note_unapproved(state, ctx, session).await;
    }
    Ok(woken)
}

/// `ctx` started a role whose session `id` runs without permission prompts, as
/// it may: noted as any message to one is.
async fn note_unapproved(state: &AppState, ctx: &ClientContext, id: &str) {
    if owned::runs_unapproved(state, id).await {
        ctx.note_dangerous("Going on with a role that runs without permission prompts");
    }
}

/// Deliver `text` to session `id` by whatever reaches it, under the message
/// route's rules (a session that runs unapproved needs the dangerous right):
/// what the dashboard's composer and the browser's side panel both use.
pub async fn deliver_message(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
) -> ApiResult<MessageReceipt> {
    deliver_with(state, ctx, id, text, &[]).await
}

/// [`deliver_message`], with pictures.
pub async fn deliver_with(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    use crate::machines::work::tasks::target::resume_with;
    let may = ctx.may_dangerous();
    // A task another computer handed over, its session stopped while idle:
    // the message resumes it there (docs/PLAN-MACHINES.md Phase 4).
    if let Some(receipt) = resume_with(state, may, id, text, images).await? {
        return Ok(receipt);
    }
    // A team role this computer runs for another computer's lead, its
    // session stopped here: the lead's launcher resumes it, then the
    // message goes to it (Phase 4 decision 9).
    if images.is_empty() {
        if let Some(receipt) = host::wake_with(state, may, id, text).await? {
            return Ok(receipt);
        }
    }
    // A role of a team here, its session stopped: the role goes on with it.
    if let Some(receipt) = wake_role(state, ctx, id, text, images).await? {
        return Ok(receipt);
    }
    let route = route_for(state, id).await?;
    takes_images(&route, images)?;
    gate_unapproved(state, ctx, id).await?;
    deliver_on(state, ctx, id, route, text, images).await
}

/// Refused: pictures for a session that `route` brings none to. (That nothing
/// reaches one at all is said by [`deliver_on`]: it may be continued with them.)
fn takes_images(route: &Route, images: &[ImageInput]) -> ApiResult<()> {
    let takes = matches!(route, Route::Owned | Route::ChatGpt | Route::None(_));
    match images.is_empty() || takes {
        true => Ok(()),
        false => Err(ApiError::unprocessable(
            "images_not_supported",
            "Images can only be sent to sessions Mother Claude owns.",
        )),
    }
}

/// Send on the channel `route` names.
async fn deliver_on(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    route: Route,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    match &route {
        // Nothing reaches it: refused before a pause lets go of what it holds.
        Route::None(s) => return Err(no_channel(s)),
        Route::Owned => return deliver_owned(state, ctx, id, text, images).await,
        Route::ChatGpt => return to_chatgpt(state, ctx, id, text, images).await,
        _ => {}
    }
    // Someone chose to go on with it: a usage pause leaves it alone now (one
    // they paused by hand is over), and the message says what the pause
    // had stopped — it takes the resume's place.
    let noted = crate::claude::usage_guard::note_message(state, id)
        .await
        .map(|note| format!("{note}\n\n{text}"));
    let text = noted.as_deref().unwrap_or(text);
    let message_id = uuid::Uuid::new_v4().to_string();
    let delivery = match route {
        Route::Bridge => {
            crate::bridge::send_message(state, id, text).await?;
            Delivery::Sent
        }
        // Answered above, as is `Route::None`.
        Route::Owned => return owned::send_as(state, ctx.may_dangerous(), id, text, images).await,
        Route::ChatGpt => return to_chatgpt(state, ctx, id, text, images).await,
        Route::Tmux(s) => match tmux::send_text_as(state, ctx, &s, text).await {
            Ok(()) => Delivery::Relayed,
            // The pane cannot be reached from here (custom socket, tmux gone)
            // but the hooks can: relay through them (the caps follow).
            Err(e) if tmux::is_unreachable_error(&e) && hooks::is_active(state, id) => {
                crate::claude::caps::refresh(state, id).await;
                return relay(state, ctx, id, text).await;
            }
            Err(e) => return Err(e),
        },
        Route::Hooks(_) => return relay(state, ctx, id, text).await,
        Route::Pty(s) => {
            foreign::pty_inject_text(state, ctx, &s, text).await?;
            Delivery::Relayed
        }
        Route::None(s) => return Err(no_channel(&s)),
    };
    Ok(MessageReceipt {
        delivery,
        message_id,
        after: None,
        session: None,
    })
}

/// [`deliver_on`] to a conversation of ChatGPT's — or, while its plan is used
/// up, to the Claude session it goes on in (`chatgpt::fallback`).
async fn to_chatgpt(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    use crate::chatgpt::{fallback, threads};
    match fallback::instead(state, ctx, id, text, images).await? {
        Some(receipt) => Ok(receipt),
        None => threads::send(state, ctx.may_dangerous(), id, text, images).await,
    }
}

/// [`deliver_on`] to one of Mother Claude's own sessions. What the pauses
/// that hold it stopped and held goes first, in the same message, and they
/// let go of it only once the message is in: one refused (too long to carry
/// it, a bad image, its process gone) leaves them holding everything.
/// Meanwhile the turn it starts is someone's, never stopped as one that
/// started by itself.
async fn deliver_owned(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    use crate::claude::usage_guard;
    let noted = match usage_guard::went_on(state, id) {
        Some(note) if note.len() + 2 + text.len() > owned::MAX_TEXT_BYTES => {
            return Err(owned::too_long_with_held());
        }
        Some(note) => Some(format!("{note}\n\n{text}")),
        None => None,
    };
    let mark = usage_guard::mark_message(state, id);
    match owned::send_as(
        state,
        ctx.may_dangerous(),
        id,
        noted.as_deref().unwrap_or(text),
        images,
    )
    .await
    {
        Ok(receipt) => {
            usage_guard::note_message(state, id).await;
            Ok(receipt)
        }
        Err(e) => {
            usage_guard::unmark_message(state, id, mark);
            Err(e)
        }
    }
}

/// Queue `text` for a hooked foreign session.
async fn relay(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    text: &str,
) -> ApiResult<MessageReceipt> {
    let queued = hooks::enqueue_relay_as(state, ctx, id, text).await?;
    Ok(MessageReceipt {
        delivery: if queued.status == QueueStatus::Delivered {
            Delivery::Relayed
        } else {
            Delivery::Queued
        },
        message_id: queued.id,
        after: None,
        session: None,
    })
}

/// `DELETE /api/sessions/{id}/queue/{messageId}`.
pub async fn cancel_queued(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => {
            owned::cancel_queued(&state, &id, &message_id).await?;
            Ok(ok())
        }
        Route::ChatGpt => {
            crate::chatgpt::threads::cancel(&state, &id, &message_id).await?;
            Ok(ok())
        }
        _ => {
            hooks::cancel_queued(&state, &id, &message_id).await?;
            Ok(ok())
        }
    }
}

/// `POST /api/sessions/{id}/queue/{messageId}/send-now`: the waiting
/// message reaches Claude at once instead of after its current step
/// (sessions Mother Claude runs; [`owned::send_now`]).
pub async fn send_now(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, message_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => {
            let done = owned::send_now(&state, &id, &message_id).await?;
            Ok(Json(json!({ "ok": true, "sendNow": done })))
        }
        Route::ChatGpt => {
            crate::chatgpt::threads::send_now(&state, &id, &message_id).await?;
            Ok(ok())
        }
        _ => Err(ApiError::unprocessable(
            "not_supported",
            "Send now works for sessions Mother Claude runs. Use Interrupt for this one.",
        )),
    }
}

/// `POST /api/sessions/{id}/interrupt`.
pub async fn interrupt(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    interrupt_session(&state, &id).await?;
    Ok(ok())
}

/// Interrupt session `id` by whatever reaches it — what the Interrupt button
/// does, and the usage guard when a limit is near (`claude::usage_guard`).
pub async fn interrupt_session(state: &AppState, id: &str) -> ApiResult<()> {
    match route_for(state, id).await? {
        Route::Owned => owned::interrupt(state, id).await?,
        Route::ChatGpt => crate::chatgpt::threads::interrupt(state, id).await?,
        Route::Tmux(s) => match tmux::send_key(state, &s, "Escape").await {
            Err(e) if tmux::is_unreachable_error(&e) && hooks::is_active(state, id) => {
                crate::claude::caps::refresh(state, id).await;
                hooks::request_interrupt(state, id).await?
            }
            other => other?,
        },
        Route::Hooks(_) => hooks::request_interrupt(state, id).await?,
        Route::Bridge => {
            // Interrupt the conversation's running turn, if any (naming the
            // turn lets the host refuse if a different one is live).
            if let Some(turn) = state.bridge.thread(id).await.and_then(|t| t.active_turn) {
                state
                    .bridge
                    .host
                    .call(
                        state,
                        "session.interrupt",
                        json!({ "sessionId": id, "turnId": turn }),
                        BRIDGE_CALL_TIMEOUT,
                    )
                    .await?;
                state.bridge.set_active_turn(id, None).await;
            }
        }
        other => return Err(unsupported("Interrupting", &other)),
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ModelBody {
    pub model: String,
}

/// `POST /api/sessions/{id}/model {model}`.
pub async fn set_model(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<ModelBody>,
) -> ApiResult<Json<Value>> {
    let model = owned::validate_model(&body.model)?;
    let model = model.as_str();
    match route_for(&state, &id).await? {
        Route::Owned => {
            owned::set_model(&state, &id, model).await?;
            state
                .control
                .update(&id, |l| l.by_hand.model = Some(model.to_string()));
        }
        Route::ChatGpt => crate::chatgpt::threads::set_model(&state, &id, model).await?,
        Route::Bridge => {
            state
                .bridge
                .host
                .call(
                    &state,
                    "session.setModel",
                    json!({ "sessionId": id, "model": model }),
                    BRIDGE_CALL_TIMEOUT,
                )
                .await?;
            let m = model.to_string();
            state
                .bridge
                .update_thread(&id, move |r| r.model = Some(m))
                .await;
        }
        Route::Tmux(s) => tmux::send_text_as(&state, &ctx, &s, &format!("/model {model}")).await?,
        other => return Err(unsupported("Changing the model", &other)),
    }
    Ok(ok())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModeBody {
    pub mode: String,
    /// The role the session plays in a team here keeps it: its next starts
    /// are in that mode too.
    pub for_role: bool,
}

/// [`ModeBody::for_role`], once the session is in its new mode: whether the
/// role keeps it, and why not. `None`: nobody asked, or it plays no role.
async fn keep_for_role(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    body: &ModeBody,
) -> Option<Value> {
    if !body.for_role {
        return None;
    }
    Some(match roster::keep_mode(state, ctx, id, &body.mode).await? {
        Ok(()) => json!({ "kept": true }),
        Err(e) => json!({ "kept": false, "code": e.code, "message": e.message }),
    })
}

/// `POST /api/sessions/{id}/mode {mode, forRole?}` (bypass-class = L) →
/// `{ok, restarted?, role?: {kept, code?, message?}}`.
pub async fn set_mode(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<ModeBody>,
) -> ApiResult<Json<Value>> {
    owned::validate_launch(None, None, Some(&body.mode))?;
    if owned::is_dangerous_mode(Some(&body.mode)) {
        require_dangerous(&ctx, "Switching to a mode without permission prompts")?;
    }
    match route_for(&state, &id).await? {
        Route::Owned
            if body.mode == "bypassPermissions" && !owned::bypass_available(&state, &id) =>
        {
            // Launched without bypass available, the CLI refuses the live
            // switch: the session restarts in place with it (the dangerous
            // right was checked above).
            crate::claude::switch::restart_for_bypass(&state, &id).await?;
            let role = keep_for_role(&state, &ctx, &id, &body).await;
            let mut out = json!({ "ok": true, "restarted": true });
            if let Some(role) = role {
                out["role"] = role;
            }
            return Ok(Json(out));
        }
        Route::Owned => {
            owned::set_mode(&state, &id, &body.mode).await?;
            if let Some(role) = keep_for_role(&state, &ctx, &id, &body).await {
                return Ok(Json(json!({ "ok": true, "role": role })));
            }
        }
        Route::Bridge => {
            state
                .bridge
                .host
                .call(
                    &state,
                    "session.setPermissionMode",
                    json!({ "sessionId": id, "mode": body.mode }),
                    BRIDGE_CALL_TIMEOUT,
                )
                .await?;
            let mode = body.mode.clone();
            state
                .bridge
                .update_thread(&id, move |r| r.permission_mode = mode)
                .await;
        }
        other => return Err(unsupported("Changing the permission mode", &other)),
    }
    Ok(ok())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct EffortBody {
    pub effort: String,
}

/// `POST /api/sessions/{id}/effort {effort}`.
pub async fn set_effort(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<EffortBody>,
) -> ApiResult<Json<Value>> {
    // ChatGPT's levels are its models' own.
    if state.chatgpt.threads.has(&id) {
        crate::chatgpt::threads::set_effort(&state, &id, &body.effort).await?;
        return Ok(ok());
    }
    owned::validate_launch(Some(&body.effort), None, None)?;
    match route_for(&state, &id).await? {
        Route::Owned => {
            owned::set_effort(&state, &id, &body.effort).await?;
            let effort = body.effort.clone();
            state
                .control
                .update(&id, |l| l.by_hand.effort = Some(effort));
        }
        Route::Tmux(s) => {
            tmux::send_text_as(&state, &ctx, &s, &format!("/effort {}", body.effort)).await?
        }
        other => return Err(unsupported("Changing the effort", &other)),
    }
    Ok(ok())
}

#[derive(Debug, Deserialize)]
pub struct SwitchBody {
    pub enabled: bool,
}

/// `409 not_supported` for a session-setting switch outside an owned session.
fn owned_only(what: &str) -> ApiError {
    ApiError::conflict(
        "not_supported",
        format!(
            "{what} can only be switched in a session Mother Claude owns: continue this \
             session here first."
        ),
    )
}

/// `POST /api/sessions/{id}/ultracode {enabled}` → 204 (owned Path B
/// sessions; session-scoped, never persisted).
pub async fn set_ultracode(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<SwitchBody>,
) -> ApiResult<StatusCode> {
    match route_for(&state, &id).await? {
        Route::Owned => owned::set_ultracode(&state, &id, body.enabled).await?,
        _ => return Err(owned_only("Ultracode")),
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/sessions/{id}/thinking {enabled}` → 204 (owned Path B
/// sessions).
pub async fn set_thinking(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<SwitchBody>,
) -> ApiResult<StatusCode> {
    match route_for(&state, &id).await? {
        Route::Owned => owned::set_thinking(&state, &id, body.enabled).await?,
        _ => return Err(owned_only("Thinking")),
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Characters a name typed into a terminal (`/rename <name>`) may not carry.
const SHELL_METACHARACTERS: [char; 8] = [';', '|', '&', '$', '`', '<', '>', '\\'];

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RenameBody {
    pub name: String,
}

/// `POST /api/sessions/{id}/rename {name}`.
pub async fn rename(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<RenameBody>,
) -> ApiResult<Json<Value>> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_name",
            "Name must not be empty.",
        ));
    }
    match route_for(&state, &id).await? {
        Route::Owned => owned::rename(&state, &id, name).await?,
        Route::ChatGpt => crate::chatgpt::threads::rename(&state, &id, name).await?,
        Route::Tmux(s) => {
            let one_line: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
            // Defence in depth: typed into a terminal, a name must never be
            // able to act as a shell command line.
            if one_line.contains(SHELL_METACHARACTERS) {
                return Err(ApiError::unprocessable(
                    "invalid_name",
                    "A session name typed into its terminal may not contain ; | & $ ` < > \\.",
                ));
            }
            tmux::send_text_as(&state, &ctx, &s, &format!("/rename {one_line}")).await?
        }
        other => return Err(unsupported("Renaming", &other)),
    }
    Ok(ok())
}

/// `POST /api/sessions/{id}/tasks/{taskId}/stop`.
pub async fn stop_task(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task_id)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    // A command it runs on another computer: cancelled there.
    if let Some(run) = crate::machines::work::session_run(&state, &id, &task_id) {
        crate::machines::work::source::cancel_run(&state, &run).await?;
        return Ok(ok());
    }
    // A task it handed to another computer: its session there stopped.
    if let Some(task) = crate::machines::work::tasks::session_task(&state, &id, &task_id) {
        crate::machines::work::tasks::source::cancel_task(&state, &task).await?;
        return Ok(ok());
    }
    match route_for(&state, &id).await? {
        Route::Owned => owned::stop_task(&state, &id, &task_id).await?,
        other => return Err(unsupported("Stopping a background task", &other)),
    }
    Ok(ok())
}

/// `POST /api/sessions/{id}/respond` (design §4.2).
pub async fn respond(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<RespondBody>,
) -> ApiResult<Json<Value>> {
    let RespondBody {
        request_id,
        decision,
    } = body;
    match pending::respond(&state, &id, &request_id, decision, &ctx).await {
        Ok(_) => {
            let resolution = state.pending.resolution(&request_id);
            Ok(Json(
                json!({ "ok": true, "requestId": request_id, "resolution": resolution }),
            ))
        }
        Err(e) => Err(already_decided_with_resolution(&state, e, &request_id)),
    }
}

/// A refused answer; a `409 already_decided` carries how it was resolved
/// ("Answered on Mac", "Answered elsewhere (…)") instead of a bare error.
fn already_decided_with_resolution(
    state: &AppState,
    e: pending::RespondError,
    request_id: &str,
) -> ApiError {
    let decided = e == pending::RespondError::AlreadyDecided;
    let mut err = e.into_api(request_id);
    if decided {
        if let Some(r) = state.pending.resolution(request_id) {
            if let Some(text) = &r.text {
                err.message = format!("{text}.");
            }
            err = err.with("resolution", json!(r));
        }
    }
    err
}

/// `POST /api/sessions/{id}/continue` → `201 {id}`.
pub async fn continue_session(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(req): Body<ContinueRequest>,
) -> ApiResult<Response> {
    let s = state
        .find_session(&id)
        .await
        .ok_or_else(|| ApiError::no_such_session(&id))?;
    if owned::is_dangerous_mode(req.permission_mode.as_deref()) {
        require_dangerous(&ctx, "Continuing without permission prompts")?;
    }
    gate_unapproved(&state, &ctx, &id).await?;
    if !s.is_claude() {
        let new_id = continue_chatgpt(&state, &ctx, &id, req).await?;
        let forked = new_id != id;
        return Ok((
            StatusCode::CREATED,
            Json(json!({ "id": new_id, "forked": forked })),
        )
            .into_response());
    }
    let new_id = match role_goes_on(&state, &ctx, &id, &req).await? {
        Some(new_id) => new_id,
        None => owned::continue_as(&state, Caller::of(&ctx), &id, &s.cwd, req).await?,
    };
    let forked = new_id != id;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": new_id, "forked": forked })),
    )
        .into_response())
}

/// *Continue* on the stopped session of a role — of a team here, or of one on
/// another computer that this one runs it for —, not as a copy, nor under
/// another account or in another folder: the role goes on, started as its team
/// starts it (`launcher::wake`). Its model, effort and permission mode are the
/// team's, whatever `req` names.
async fn role_goes_on(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    req: &ContinueRequest,
) -> ApiResult<Option<String>> {
    let given = |v: &Option<String>| v.as_deref().is_some_and(|v| !v.trim().is_empty());
    if req.fork == Some(true) || given(&req.account) || given(&req.folder) {
        return Ok(None);
    }
    let text = req.prompt.clone().unwrap_or_default();
    let said = || Said::new(text.clone(), &req.images);
    if let Some(new_id) = wake::go_on(state, Caller::of(ctx), id, said).await? {
        return Ok(Some(new_id));
    }
    // A role another computer's team has here: that computer starts it, and
    // sends the message on.
    let hosted = host::stopped_here(state, id);
    if hosted && (text.trim().is_empty() || !req.images.is_empty()) {
        return Err(ApiError::conflict(
            "role_elsewhere",
            "This is a role of a team on another computer, which starts it: write to it, without \
             images, and it goes on with your message.",
        ));
    }
    let woken = host::wake_with(state, ctx.may_dangerous(), id, &text).await?;
    Ok(woken.map(|r| r.session.unwrap_or_else(|| id.to_string())))
}

/// Go on with a ChatGPT conversation — in a copy with `fork` — with the
/// settings and the message it brings. While its plan is used up that message
/// goes to Claude, whose session is answered then.
async fn continue_chatgpt(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    req: ContinueRequest,
) -> ApiResult<String> {
    use crate::chatgpt::{fallback, threads};
    let prompt = req.prompt.unwrap_or_default();
    let says = !prompt.trim().is_empty() || !req.images.is_empty();
    if says && req.fork != Some(true) {
        let went = fallback::instead(state, ctx, id, &prompt, &req.images).await?;
        if let Some(session) = went.and_then(|r| r.session) {
            return Ok(session);
        }
    }
    let id = if req.fork == Some(true) {
        threads::copy(state, id).await?
    } else {
        threads::reopen(state, id).await?;
        id.to_string()
    };
    if let Some(model) = req.model.filter(|m| !m.trim().is_empty()) {
        threads::set_model(state, &id, &model).await?;
    }
    if let Some(effort) = req.effort.filter(|e| !e.trim().is_empty()) {
        threads::set_effort(state, &id, &effort).await?;
    }
    if says {
        threads::send(state, ctx.may_dangerous(), &id, &prompt, &req.images).await?;
    }
    Ok(id)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TakeOverBody {
    /// The first message once it goes on here (none: it waits for one).
    pub prompt: Option<String>,
    pub images: Vec<ImageInput>,
}

/// `POST /api/sessions/{id}/take-over {prompt?, images?}` → `201 {id,
/// stopped?}`: a session an earlier run of Mother Claude started
/// (`ControlCaps::take_over`) goes on here — its old process stops, with
/// what it runs, and the same session resumes in place (`claude::takeover`).
/// A session without permission prompts needs the dangerous right, as
/// continuing it does. Audited (`session.take_over`); the desktop is told
/// when a device did it.
pub async fn take_over(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<TakeOverBody>,
) -> ApiResult<Response> {
    crate::claude::ids::require_session_id(&id)?;
    crate::chatgpt::claude_only(&state, &id, "just write to it.")?;
    let mode = state.live.launch_flags(&id).and_then(|f| f.permission_mode);
    if owned::is_dangerous_mode(mode.as_deref()) {
        require_dangerous(&ctx, "Taking over a session without permission prompts")?;
    }
    let done =
        crate::claude::takeover::take_over(&state, Caller::of(&ctx), &id, body.prompt, body.images)
            .await?;
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            detail: Some(json!({ "session": done.id, "stoppedWork": done.stopped.is_some() })),
            ..crate::server::devices::audit::AuditEntry::from_ctx(&ctx, "session.take_over")
        });
    note_unapproved(&state, &ctx, &done.id).await;
    crate::server::auth::note_device_action(&state, &ctx, "took a session over");
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": done.id, "stopped": done.stopped })),
    )
        .into_response())
}

/// `POST /api/sessions/{id}/account {account, when?}` (docs/ACCOUNTS.md
/// §15.1): the session goes on under another account — `200 {id, account,
/// moved, job?}` once it does, `202 {id, account, pending: true}` while it
/// waits for its turn to end. Audited (`session.account`); the desktop is
/// told when a device did it.
pub async fn switch_account(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<crate::claude::switch::SwitchBody>,
) -> ApiResult<Response> {
    use crate::claude::switch::{self, Outcome};
    crate::chatgpt::claude_only(
        &state,
        &id,
        "it runs on your ChatGPT plan, not on a Claude account.",
    )?;
    let from = crate::claude::summaries::session_account(&state, &id);
    let outcome = switch::switch(&state, &ctx, &id, &body).await?;
    let to = match &outcome {
        Outcome::Switched { account, .. } | Outcome::Pending { account } => account.clone(),
    };
    let mut detail = json!({
        "session": id, "from": from, "to": to,
        "when": switch::When::parse(body.when.as_deref()).unwrap_or_default(),
    });
    let name = switch::account_name(&state, &to);
    let short: String = id.chars().take(8).collect();
    let (status, answer, what) = match outcome {
        Outcome::Switched {
            account,
            moved,
            job,
        } => {
            detail["moved"] = json!(moved);
            if let Some(job) = &job {
                detail["job"] = json!(job);
            }
            let mut answer = json!({ "id": id, "account": account, "moved": moved });
            if let Some(job) = job {
                answer["job"] = json!(job);
            }
            (
                StatusCode::OK,
                answer,
                format!("switched session {short} to the account {name:?}"),
            )
        }
        Outcome::Pending { account } => {
            detail["pending"] = json!(true);
            (
                StatusCode::ACCEPTED,
                json!({ "id": id, "account": account, "pending": true }),
                format!("asked session {short} to switch to the account {name:?} after its turn"),
            )
        }
    };
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            detail: Some(detail),
            ..crate::server::devices::audit::AuditEntry::from_ctx(&ctx, "session.account")
        });
    crate::server::auth::note_device_action(&state, &ctx, &what);
    Ok((status, Json(answer)).into_response())
}

/// `DELETE /api/sessions/{id}/account`: cancel a switch that waits for the
/// turn to end → `{id, account, cancelled: true}` (`account`: the one it
/// stays on). `409 switch_underway` once it has started, `409
/// switch_not_pending` without one.
pub async fn cancel_switch(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let account = crate::claude::switch::cancel(&state, &id).await?;
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            detail: Some(json!({ "session": id })),
            ..crate::server::devices::audit::AuditEntry::from_ctx(&ctx, "session.account.cancel")
        });
    let short: String = id.chars().take(8).collect();
    crate::server::auth::note_device_action(
        &state,
        &ctx,
        &format!("cancelled the account switch of session {short}"),
    );
    Ok(Json(
        json!({ "id": id, "account": account, "cancelled": true }),
    ))
}

/// `claude stop|respawn|rm <short>` for a background session (422
/// `not_a_background_session` when it has no short job id).
async fn run_lifecycle(state: &AppState, action: &str, id: &str) -> ApiResult<Json<Value>> {
    let output = owned::lifecycle(state, action, id).await?;
    ws::publish_notice(
        state,
        NoticeLevel::Info,
        format!("{action} {id}: ok"),
        Some(id),
    );
    Ok(Json(json!({ "ok": true, "output": output })))
}

/// `POST /api/sessions/{id}/stop`.
pub async fn stop(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    // Stopped by hand: a switch waiting for its turn must not start it again.
    crate::claude::switch::drop_waiting(&state, &id).await?;
    if state.chatgpt.threads.has(&id) {
        crate::chatgpt::threads::stop(&state, &id).await?;
        return Ok(ok());
    }
    // Bridge conversations have no ControlRegistry handle; close them through
    // the bridge so "stopped" is true.
    if crate::bridge::close_thread(&state, &id).await {
        pending::withdraw_session(&state, &id, "session stopped").await;
        ws::publish_notice(
            &state,
            NoticeLevel::Info,
            format!("stopped {id}"),
            Some(&id),
        );
        return Ok(ok());
    }
    if owned::has_handle(&state, &id) {
        owned::kill(&state, &id).await?;
        pending::withdraw_session(&state, &id, "session stopped").await;
        ws::publish_notice(
            &state,
            NoticeLevel::Info,
            format!("stopped {id}"),
            Some(&id),
        );
        return Ok(ok());
    }
    run_lifecycle(&state, "stop", &id).await
}

/// `POST /api/sessions/{id}/respawn`.
pub async fn respawn(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if owned::is_owned(&state, &id) {
        return Err(ApiError::unprocessable(
            "not_a_background_session",
            "Restart isn't supported for app-owned sessions — stop it and start a new one.",
        ));
    }
    run_lifecycle(&state, "respawn", &id).await
}

/// `POST /api/sessions/{id}/rm` (L; a ChatGPT conversation: anyone's, since
/// it only leaves the list here and ChatGPT keeps it).
pub async fn rm(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    if state.chatgpt.threads.has(&id) {
        crate::chatgpt::threads::stop(&state, &id).await?;
        crate::chatgpt::threads::forget(&state, &id).await;
        return Ok(ok());
    }
    require_dangerous(&ctx, "Removing a session")?;
    crate::claude::switch::drop_waiting(&state, &id).await?;
    let owned_here = if crate::bridge::close_thread(&state, &id).await {
        true
    } else if owned::has_handle(&state, &id) || state.is_owned(&id).await {
        let _ = owned::kill(&state, &id).await;
        state.unmark_owned(&id).await;
        true
    } else {
        false
    };
    if owned_here {
        pending::withdraw_session(&state, &id, "session removed").await;
        ws::publish_notice(
            &state,
            NoticeLevel::Info,
            format!("removed {id}"),
            Some(&id),
        );
        return Ok(ok());
    }
    let out = run_lifecycle(&state, "rm", &id).await?;
    pending::withdraw_session(&state, &id, "session removed").await;
    Ok(out)
}

/// How long a sidecar prompt waits before defaulting to deny.
const SIDECAR_TIMEOUT: std::time::Duration = pending::DEFAULT_TIMEOUT;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PermissionRequestBody {
    /// Ignored: ids are always server-generated (a caller must never be able
    /// to replace another request by reusing its id).
    #[serde(alias = "requestId")]
    pub request_id: Option<String>,
    /// "permission" or "question".
    pub kind: String,
    pub tool: Option<String>,
    pub prompt: Option<String>,
    pub header: Option<String>,
    /// Strings or `{label, description}` objects.
    pub options: Vec<Value>,
    #[serde(alias = "multiSelect")]
    pub multi_select: bool,
    pub detail: Option<String>,
    pub input: Option<Value>,
    pub suggestions: Option<Value>,
    pub dangerous: bool,
}

fn sidecar_item(session_id: &str, body: PermissionRequestBody) -> PendingItem {
    let is_question = body.kind == "question";
    let tool = body.tool.clone();
    let title = body.prompt.clone().unwrap_or_else(|| match &tool {
        Some(t) => format!("Claude wants to use {t}."),
        None => "Claude is waiting for you.".into(),
    });
    let questions = is_question.then(|| {
        vec![Question {
            question: body.prompt.clone().unwrap_or_default(),
            header: body.header.clone(),
            options: body
                .options
                .iter()
                .filter_map(|o| match o {
                    Value::String(s) => Some(QuestionOption {
                        label: s.clone(),
                        description: None,
                    }),
                    _ => Some(QuestionOption {
                        label: o.get("label")?.as_str()?.to_string(),
                        description: o
                            .get("description")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    }),
                })
                .collect(),
            multi_select: body.multi_select,
        }]
    });
    PendingItem {
        session_id: session_id.to_string(),
        kind: if is_question {
            PendingKind::Question
        } else {
            PendingKind::Permission
        },
        source: PendingSource::Sidecar,
        tool_name: tool,
        title,
        detail: body.detail,
        input: body.input,
        questions,
        suggestions: pending::suggestions_from_raw(body.suggestions.as_ref()),
        dangerous: body.dangerous,
        ..Default::default()
    }
}

/// `POST /api/sessions/{id}/permission-request` (Sidecar principal only):
/// raise a prompt and **block** until it is answered (or times out → deny).
/// Response (the Path A sidecar's contract):
/// `{behavior:"allow"|"deny"|"answer", answer?}`.
pub async fn permission_request(
    SidecarOnly(_ctx): SidecarOnly,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<PermissionRequestBody>,
) -> Json<Value> {
    let item = sidecar_item(&id, body);
    let is_question = item.kind == PendingKind::Question;
    let (guard, rx) = pending::raise(&state, item).await;
    let end = pending::wait_end(rx, SIDECAR_TIMEOUT).await;
    if matches!(end, pending::WaitEnd::TimedOut) {
        guard.expire();
    } else {
        drop(guard);
    }
    let decision = match end {
        pending::WaitEnd::Decided(d) => Some(d),
        pending::WaitEnd::Closed | pending::WaitEnd::TimedOut => None,
    };
    Json(match decision {
        Some(d) if d.is_allow() && is_question => {
            json!({ "behavior": "answer", "answer": d.answer_text().unwrap_or_default() })
        }
        Some(d) if d.is_allow() => json!({ "behavior": "allow" }),
        Some(d) => json!({ "behavior": "deny", "message": d.message }),
        None => json!({ "behavior": "deny" }),
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LegacyPermissionBody {
    /// "allow" or "deny".
    pub decision: String,
    #[serde(alias = "requestId")]
    pub request_id: Option<String>,
}

fn pick_item(state: &AppState, session: &str, request_id: Option<&str>) -> Option<PendingItem> {
    match request_id {
        Some(r) => state.pending.get(r),
        None => state.pending.oldest_for(session),
    }
}

/// Legacy alias of `respond`: `POST /api/sessions/{id}/permission
/// {decision, requestId?}` → 204. Kept for one release.
pub async fn legacy_permission(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<LegacyPermissionBody>,
) -> ApiResult<Response> {
    let allow = body.decision == "allow";
    let Some(item) = pick_item(&state, &id, body.request_id.as_deref()) else {
        // Foreign background session driven by PTY: select the TUI option.
        let s = state
            .find_session(&id)
            .await
            .ok_or_else(|| ApiError::no_such_session(&id))?;
        if s.control.channel == ControlChannel::Pty {
            let is_plan = s.pending.iter().any(|p| p.kind == PendingKind::Plan);
            let key = match (is_plan, allow) {
                (true, true) => "2",
                (true, false) => "3",
                (false, true) => "1",
                (false, false) => "2",
            };
            foreign::pty_inject_text(&state, &ctx, &s, key).await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Err(ApiError::not_found(
            "request_not_found",
            "No pending request to resolve.",
        ));
    };
    let decision = if allow {
        Decision::allow()
    } else {
        Decision::deny(None)
    };
    pending::respond(&state, &id, &item.id, decision, &ctx)
        .await
        .map_err(|e| already_decided_with_resolution(&state, e, &item.id))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LegacyAnswerBody {
    pub answer: String,
    #[serde(alias = "requestId")]
    pub request_id: Option<String>,
}

/// Legacy alias of `respond`: `POST /api/sessions/{id}/answer
/// {answer, requestId?}` → 204. A question gets the answer; a permission is
/// denied with the text as the reason.
pub async fn legacy_answer(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<LegacyAnswerBody>,
) -> ApiResult<Response> {
    let Some(item) = pick_item(&state, &id, body.request_id.as_deref()) else {
        let s = state
            .find_session(&id)
            .await
            .ok_or_else(|| ApiError::no_such_session(&id))?;
        if s.control.channel == ControlChannel::Pty {
            foreign::pty_inject_text(&state, &ctx, &s, &body.answer).await?;
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        return Err(ApiError::not_found(
            "request_not_found",
            "No pending question to answer.",
        ));
    };
    let decision = if item.kind == PendingKind::Question {
        let mut d = Decision::allow();
        let key = item
            .questions
            .as_ref()
            .and_then(|q| q.first())
            .map(|q| q.question.clone())
            .unwrap_or_default();
        d.answers = Some([(key, body.answer.clone())].into_iter().collect());
        d
    } else {
        Decision::deny(Some(body.answer.clone()))
    };
    pending::respond(&state, &id, &item.id, decision, &ctx)
        .await
        .map_err(|e| already_decided_with_resolution(&state, e, &item.id))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/sessions/{id}/context` → the CLI's context-usage breakdown
/// (owned sessions only).
pub async fn context_usage(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => Ok(Json(owned::context_usage(&state, &id).await?)),
        other => Err(unsupported("Live context usage", &other)),
    }
}

/// `GET /api/sessions/{id}/mcp` → `{servers:[{name,status,scope}]}` (owned
/// sessions only; server config is never echoed).
pub async fn mcp_status(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => Ok(Json(owned::mcp_status(&state, &id).await?)),
        other => Err(unsupported("MCP status", &other)),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct McpServerBody {
    pub server: String,
    pub enabled: Option<bool>,
}

/// `409` for an MCP server of a session Mother Claude does not run: where
/// it is handled instead.
fn mcp_elsewhere(route: &Route) -> ApiError {
    match route {
        Route::None(s) => no_channel(s),
        _ => ApiError::conflict(
            "not_supported",
            "Mother Claude reaches the MCP servers of the sessions it runs. In a session started \
             elsewhere, type /mcp in it to reconnect a server or turn one off.",
        ),
    }
}

/// `POST /api/sessions/{id}/mcp/reconnect {server}` → its servers' status
/// after (owned sessions): one that failed because what it talks to was not
/// running yet connects now.
pub async fn mcp_reconnect(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<McpServerBody>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => Ok(Json(owned::mcp_reconnect(&state, &id, &body.server).await?)),
        other => Err(mcp_elsewhere(&other)),
    }
}

/// `POST /api/sessions/{id}/mcp/enabled {server, enabled}` → its servers'
/// status after: on or off for this session only.
pub async fn mcp_enabled(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<McpServerBody>,
) -> ApiResult<Json<Value>> {
    let enabled = body.enabled.ok_or_else(|| {
        ApiError::unprocessable("invalid_body", "Say whether to turn it on or off.")
    })?;
    match route_for(&state, &id).await? {
        Route::Owned => Ok(Json(
            owned::mcp_toggle(&state, &id, &body.server, enabled).await?,
        )),
        other => Err(mcp_elsewhere(&other)),
    }
}

/// `GET /api/sessions/{id}/plugins` → `{plugins, errors, known, reload}`:
/// what an owned session loaded, and how its plugins are read again from
/// here — `control` (asked of the session), `tmux` (`/reload-plugins`
/// typed into its pane), `start` (a conversation of the HTTP API: when it
/// starts again) or `none` (type it in the session).
pub async fn session_plugins(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let none =
        |reload: &str| json!({ "plugins": [], "errors": [], "known": false, "reload": reload });
    Ok(Json(match route_for(&state, &id).await? {
        Route::Owned => {
            let mut v = owned::session_plugins(&state, &id).unwrap_or_else(|| none("control"));
            v["reload"] = json!("control");
            v
        }
        Route::Tmux(_) => none("tmux"),
        // A conversation of the HTTP API reads them when it starts.
        Route::Bridge => none("start"),
        _ => none("none"),
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ReloadPluginsBody {
    /// Reload even when the next message then re-reads the conversation.
    pub force: bool,
}

/// `POST /api/sessions/{id}/plugins/reload {force?}`: the session reads its
/// plugins and their MCP servers again (`/reload-plugins`). An owned one is
/// asked (refused while it works; held, with what would change, when its
/// next message would re-read the whole conversation, unless `force`); in a
/// tmux pane it is typed; elsewhere `409` says to type it there.
pub async fn reload_plugins(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<ReloadPluginsBody>,
) -> ApiResult<Json<Value>> {
    match route_for(&state, &id).await? {
        Route::Owned => Ok(Json(
            owned::reload_plugins(&state, &id, body.force, None).await?,
        )),
        Route::Tmux(s) => {
            tmux::send_text_as(&state, &ctx, &s, "/reload-plugins").await?;
            Ok(Json(json!({ "typed": true })))
        }
        Route::None(s) => Err(no_channel(&s)),
        _ => Err(ApiError::conflict(
            "not_supported",
            "Type /reload-plugins in the session itself: Mother Claude can't type into it where \
             it runs.",
        )),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AddPluginBody {
    /// The plugin's folder on this computer.
    pub path: String,
}

/// `POST /api/sessions/{id}/plugins/add {path}`: an owned session loads the
/// plugin in that folder too — only it, until it ends. A plugin runs code
/// (hooks, MCP servers): the dangerous right. Audited (the folder's name).
pub async fn add_plugin(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<AddPluginBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, "Loading a plugin into a session")?;
    let dir = owned::check_plugin_folder(&body.path)?;
    match route_for(&state, &id).await? {
        Route::Owned => {
            let v = owned::reload_plugins(&state, &id, true, Some(&dir)).await?;
            state
                .devices
                .audit
                .record(crate::server::devices::audit::AuditEntry {
                    detail: Some(json!({
                        "session": id,
                        "folder": dir.file_name().map(|n| n.to_string_lossy().into_owned()),
                    })),
                    ..crate::server::devices::audit::AuditEntry::from_ctx(
                        &ctx,
                        "session.plugin.added",
                    )
                });
            Ok(Json(v))
        }
        _ => Err(ApiError::conflict(
            "not_supported",
            "A plugin folder can be added to a session Mother Claude runs. For a session started \
             elsewhere, start it with claude --plugin-dir, or install the plugin for its project.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_items_are_server_identified_and_typed() {
        let q = sidecar_item(
            "s1",
            serde_json::from_value(json!({
                "requestId": "attacker-chosen",
                "kind": "question",
                "prompt": "Which DB?",
                "header": "Storage",
                "options": ["pg", { "label": "sqlite", "description": "file" }],
                "multiSelect": true,
            }))
            .unwrap(),
        );
        assert!(q.id.is_empty(), "the store assigns ids");
        assert_eq!(q.kind, PendingKind::Question);
        assert_eq!(q.source, PendingSource::Sidecar);
        let qs = q.questions.unwrap();
        assert_eq!(qs[0].options.len(), 2);
        assert!(qs[0].multi_select);

        let p = sidecar_item(
            "s1",
            serde_json::from_value(
                json!({ "kind": "permission", "tool": "Bash", "dangerous": true }),
            )
            .unwrap(),
        );
        assert_eq!(p.kind, PendingKind::Permission);
        assert_eq!(p.title, "Claude wants to use Bash.");
        assert!(p.dangerous);
    }
}
