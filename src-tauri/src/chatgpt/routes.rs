//! ChatGPT's own routes (docs/CHATGPT.md); its conversations answer on the
//! session routes.
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/chatgpt` | Authed | [`View`]; read again in the background when what is known is old (never while it is off) |
//! | `PUT /api/chatgpt` `{enabled?, folder?, fallback?}` | DesktopOnly | *Use ChatGPT in Mother Claude*; where conversations without a project work ([`home`]; empty: `~/Mother Claude`); how Claude goes on once the plan is used up ([`super::fallback`]) |
//! | `POST /api/chatgpt/refresh` | Authed | look for Codex and read the account now |
//! | `POST /api/chatgpt/sign-in` | DesktopOnly | start signing in, and open the page |
//! | `POST /api/chatgpt/sign-in/open` `{browser}` | DesktopOnly | open it again, in that browser |
//! | `DELETE /api/chatgpt/sign-in` | DesktopOnly | stop it |
//! | `GET /api/chatgpt/models` | Authed | `{models}`: what a conversation can run with |
//! | `GET /api/chatgpt/conversations` `?q=&after=` | Authed | the ChatGPT app's own, to bring one in |
//! | `POST /api/chatgpt/conversations/{id}/bring` `{access?, folder?}` | Authed | `201 {id}` |
//! | `POST /api/sessions/{id}/access` `{access}` | Authed | what it may do (`full`: the dangerous right) |
//!
//! A change goes out as `{t:"chatgpt", what:"status"}`.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::account::{self, Account, SignInError, SignInView};
use super::fallback::Fallback;
use super::install::{Found, Place, MIN_VERSION};
use super::rpc::RpcError;
use super::{bring, home, models, threads};
use crate::claude::browser::Browser;
use crate::claude::model::{Access, PlanUsage};
use crate::claude::owned::Caller;
use crate::server::auth::{require_dangerous, Authed, DesktopOnly};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/chatgpt", get(get_status).put(put_settings))
        .route("/chatgpt/refresh", post(post_refresh))
        .route(
            "/chatgpt/sign-in",
            post(post_sign_in).delete(cancel_sign_in),
        )
        .route("/chatgpt/sign-in/open", post(open_sign_in))
        .route("/chatgpt/models", get(get_models))
        .route("/chatgpt/conversations", get(get_conversations))
        .route("/chatgpt/conversations/{id}/bring", post(post_bring))
        .route("/sessions/{id}/access", post(post_access))
        .route(
            "/sessions/{id}/pictures/{turn}/{item}/{n}",
            get(super::images::get),
        )
        .route(
            "/sessions/{id}/pictures/{turn}/{item}/{n}/save",
            post(super::images::save),
        )
}

/// How long [`known`] goes by what it knows.
const KNOWN_FOR_MS: i64 = 30 * 60_000;

/// How ChatGPT stands on this computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    /// Not on this computer (or this is no desktop).
    Missing,
    TooOld,
    /// It is there and does not start.
    Broken,
    /// Found, and not turned on.
    Off,
    /// Turned on, not read yet.
    Checking,
    SignedOut,
    Ready,
    /// Turned on, and Codex answers nothing.
    Failed,
}

/// `GET /api/chatgpt`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub enabled: bool,
    pub state: Standing,
    pub min_version: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Where Codex is from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<Account>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<PlanUsage>,
    /// The plan is used up for now: until this hour (epoch ms), when OpenAI
    /// says it.
    pub used_up: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_up_until: Option<i64>,
    /// The plan makes pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// The desktop only: the link opens the account.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<SignInView>,
    /// Where a conversation without a project works.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// How Claude goes on once the plan is used up.
    pub fallback: Fallback,
    /// Being read now.
    pub refreshing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// How it stands as known already, for an overview somebody asks for now and
/// then (`machines::resources`): Codex is looked for, and its account read,
/// only when that was never done or is half an hour ago.
pub async fn known(state: &AppState) -> View {
    account::refresh_if_older(state, KNOWN_FOR_MS);
    let found = state.chatgpt.found_within(KNOWN_FOR_MS).await;
    view_of(state, found, false)
}

/// The view as `ctx` may see it.
pub async fn view(state: &AppState, desktop: bool) -> View {
    let found = state.chatgpt.found(false).await;
    view_of(state, found, desktop)
}

fn view_of(state: &AppState, found: Found, desktop: bool) -> View {
    let enabled = state.chatgpt.is_on();
    let known = &state.chatgpt.account;
    let standing = match &found {
        Found::Missing => Standing::Missing,
        Found::TooOld(_) => Standing::TooOld,
        Found::Broken { .. } => Standing::Broken,
        Found::Ready(_) if !enabled => Standing::Off,
        Found::Ready(_) if known.account().is_some() => Standing::Ready,
        Found::Ready(_) if known.signed_out() => Standing::SignedOut,
        Found::Ready(_) if known.error().is_some() => Standing::Failed,
        Found::Ready(_) => Standing::Checking,
    };
    let install = found.install();
    let used_up = known.used_up();
    View {
        enabled,
        state: standing,
        min_version: MIN_VERSION,
        version: install.map(|i| i.version.clone()),
        place: install.map(|i| i.place),
        account: known.account(),
        usage: known.usage(),
        used_up: used_up.is_some(),
        used_up_until: used_up.flatten(),
        images: known.images(),
        sign_in: known.sign_in().filter(|_| desktop),
        folder: state
            .chatgpt
            .folder()
            .map(|f| f.to_string_lossy().into_owned()),
        fallback: state.chatgpt.fallback(),
        refreshing: known.is_reading(),
        error: found.problem().or_else(|| known.error()),
    }
}

/// `GET /api/chatgpt`.
pub async fn get_status(Authed(ctx): Authed, State(state): State<AppState>) -> Json<View> {
    account::refresh_if_old(&state);
    Json(view(&state, ctx.is_desktop()).await)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsBody {
    pub enabled: Option<bool>,
    pub folder: Option<String>,
    pub fallback: Option<Fallback>,
}

fn audit(state: &AppState, ctx: &ClientContext, action: &str, detail: serde_json::Value) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
}

/// `PUT /api/chatgpt`.
pub async fn put_settings(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<SettingsBody>,
) -> ApiResult<Json<View>> {
    if let Some(folder) = &body.folder {
        home::choose(&state, folder)?;
        super::publish(&state, "status");
        audit(&state, &ctx, "chatgpt.folder", json!({ "folder": folder }));
    }
    if let Some(to) = body.fallback {
        // (The desktop may choose a mode that asks nobody.)
        super::set_fallback(&state, to)?;
        let detail = json!({ "to": state.chatgpt.fallback() });
        audit(&state, &ctx, "chatgpt.fallback.set", detail);
    }
    if let Some(enabled) = body.enabled {
        if enabled {
            if let Some(why) = state.chatgpt.found(true).await.problem() {
                return Err(ApiError::conflict("chatgpt_unavailable", why));
            }
        }
        super::set_enabled(&state, enabled)
            .await
            .map_err(|e| ApiError::internal(format!("Could not save the setting: {e}")))?;
        audit(
            &state,
            &ctx,
            "chatgpt.enabled",
            json!({ "enabled": enabled }),
        );
        account::refresh_if_old(&state);
    }
    Ok(Json(view(&state, ctx.is_desktop()).await))
}

/// `POST /api/chatgpt/refresh`.
pub async fn post_refresh(Authed(ctx): Authed, State(state): State<AppState>) -> Json<View> {
    state.chatgpt.found(true).await;
    if state.chatgpt.is_on() {
        account::read(&state).await;
    }
    Json(view(&state, ctx.is_desktop()).await)
}

/// What a call to Codex failed with, as the API says it.
pub fn rpc_error(e: RpcError) -> ApiError {
    let status = match &e {
        RpcError::Off | RpcError::Unavailable(_) => StatusCode::CONFLICT,
        RpcError::Refused { .. } => StatusCode::UNPROCESSABLE_ENTITY,
        RpcError::Timeout => StatusCode::GATEWAY_TIMEOUT,
        RpcError::Start(_) | RpcError::Gone(_) => StatusCode::BAD_GATEWAY,
    };
    ApiError::new(status, e.code(), e.to_string())
}

fn sign_in_error(e: SignInError) -> ApiError {
    match e {
        SignInError::Codex(e) => rpc_error(e),
        SignInError::NotRunning => ApiError::conflict(e.code(), e.to_string()),
        SignInError::Browser(_) | SignInError::Link => {
            ApiError::new(StatusCode::BAD_GATEWAY, e.code(), e.to_string())
        }
    }
}

/// `POST /api/chatgpt/sign-in`.
pub async fn post_sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
) -> ApiResult<Response> {
    let view = account::sign_in(&state).await.map_err(sign_in_error)?;
    audit(&state, &ctx, "chatgpt.sign_in", json!({}));
    Ok((StatusCode::ACCEPTED, Json(json!({ "signIn": view }))).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenBody {
    pub browser: Browser,
}

/// `POST /api/chatgpt/sign-in/open`.
pub async fn open_sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<OpenBody>,
) -> ApiResult<Json<serde_json::Value>> {
    let view = account::open(&state, body.browser).map_err(sign_in_error)?;
    audit(
        &state,
        &ctx,
        "chatgpt.sign_in.open",
        json!({ "browser": body.browser }),
    );
    Ok(Json(json!({ "signIn": view })))
}

/// `DELETE /api/chatgpt/sign-in`.
pub async fn cancel_sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let view = account::cancel(&state).await.map_err(sign_in_error)?;
    audit(&state, &ctx, "chatgpt.sign_in.cancel", json!({}));
    Ok(Json(json!({ "signIn": view })))
}

/// `GET /api/chatgpt/models`.
pub async fn get_models(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let models = models::list(&state).await.map_err(rpc_error)?;
    Ok(Json(json!({ "models": models })))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ConversationsQuery {
    pub q: Option<String>,
    pub after: Option<String>,
}

/// `GET /api/chatgpt/conversations`.
pub async fn get_conversations(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Query(q): Query<ConversationsQuery>,
) -> ApiResult<Json<bring::Page>> {
    bring::list(&state, q.q.as_deref(), q.after.as_deref())
        .await
        .map(Json)
}

/// 403 unless the caller may let ChatGPT do everything unasked.
pub fn gate_access(ctx: &ClientContext, access: Access) -> ApiResult<()> {
    if access == Access::Full {
        require_dangerous(ctx, "Full access for ChatGPT, without asking,")?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct BringBody {
    pub access: Access,
    pub folder: Option<String>,
}

/// `POST /api/chatgpt/conversations/{id}/bring`.
pub async fn post_bring(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<BringBody>,
) -> ApiResult<Response> {
    gate_access(&ctx, body.access)?;
    bring::bring(
        &state,
        Caller::of(&ctx),
        &id,
        body.access,
        body.folder.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AccessBody {
    pub access: Access,
}

/// `POST /api/sessions/{id}/access`.
pub async fn post_access(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<AccessBody>,
) -> ApiResult<Json<serde_json::Value>> {
    crate::claude::ids::require_session_id(&id)?;
    if !state.chatgpt.threads.has(&id) {
        return Err(ApiError::conflict(
            "not_supported",
            "Only a ChatGPT conversation has this setting: change a Claude session's mode.",
        ));
    }
    // It asks before each change, which is how its team's guard sees it.
    if crate::orchestration::runner::is_role(&state, &id) {
        return Err(ApiError::conflict(
            "role_session",
            "This conversation is a role of a team: its team's guard decides what it may \
             change. Stop the team to use it for something else.",
        ));
    }
    gate_access(&ctx, body.access)?;
    threads::set_access(&state, &id, body.access).await?;
    audit(
        &state,
        &ctx,
        "chatgpt.access",
        json!({ "session": id, "access": body.access }),
    );
    Ok(Json(json!({ "ok": true })))
}
