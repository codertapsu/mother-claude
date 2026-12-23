//! ChatGPT's own routes.
//!
//! | Route | Who | Does |
//! |---|---|---|
//! | `GET /api/chatgpt` | Authed | [`View`]; read again in the background when what is known is old (never while it is off) |
//! | `PUT /api/chatgpt` `{enabled}` | DesktopOnly | *Use ChatGPT in Mother Claude* |
//! | `POST /api/chatgpt/refresh` | Authed | look for Codex and read the account now |
//!
//! A change goes out as `{t:"chatgpt", what:"status"}`.

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::account::{self, Account};
use super::install::{Found, Place, MIN_VERSION};
use super::rpc::RpcError;
use crate::claude::model::PlanUsage;
use crate::server::auth::{Authed, DesktopOnly};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/chatgpt", get(get_status).put(put_enabled))
        .route("/chatgpt/refresh", post(post_refresh))
}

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
    /// The plan makes pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    /// Being read now.
    pub refreshing: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub async fn view(state: &AppState) -> View {
    let found = state.chatgpt.found(false).await;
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
    View {
        enabled,
        state: standing,
        min_version: MIN_VERSION,
        version: install.map(|i| i.version.clone()),
        place: install.map(|i| i.place),
        account: known.account(),
        usage: known.usage(),
        images: known.images(),
        refreshing: known.is_reading(),
        error: found.problem().or_else(|| known.error()),
    }
}

/// `GET /api/chatgpt`.
pub async fn get_status(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<View> {
    account::refresh_if_old(&state);
    Json(view(&state).await)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EnabledBody {
    pub enabled: bool,
}

fn audit(state: &AppState, ctx: &ClientContext, action: &str, detail: serde_json::Value) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
}

/// `PUT /api/chatgpt`.
pub async fn put_enabled(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<EnabledBody>,
) -> ApiResult<Json<View>> {
    if body.enabled {
        if let Some(why) = state.chatgpt.found(true).await.problem() {
            return Err(ApiError::conflict("chatgpt_unavailable", why));
        }
    }
    super::set_enabled(&state, body.enabled)
        .await
        .map_err(|e| ApiError::internal(format!("Could not save the setting: {e}")))?;
    audit(
        &state,
        &ctx,
        "chatgpt.enabled",
        json!({ "enabled": body.enabled }),
    );
    account::refresh_if_old(&state);
    Ok(Json(view(&state).await))
}

/// `POST /api/chatgpt/refresh`.
pub async fn post_refresh(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<View> {
    state.chatgpt.found(true).await;
    if state.chatgpt.is_on() {
        account::read(&state).await;
    }
    Json(view(&state).await)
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
