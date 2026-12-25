//! Discovery: health, capabilities, metadata, models, and the OpenAPI document.
//!
//! `GET /capabilities` is the contract a client should read instead of
//! hardcoding limits — it reports every cap, which backends are usable right
//! now, and whether this listener wants a token.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};

use super::ok;
use crate::bridge::error::BridgeResult;
use crate::bridge::host::{host_entry, RPC_TIMEOUT};
use crate::bridge::{events, inputs, messages, ops, servers, MountPolicy};
use crate::claude::AuthStatus;
use crate::state::AppState;

/// The sign-in of the account a server runs as only — the Default's is
/// `state.claude_auth`, another's what was last checked (`refresh`: checked
/// now) — or `None` for a server that does not run as one account.
async fn only_account_auth(
    state: &AppState,
    mount: &MountPolicy,
    refresh: bool,
) -> Option<(String, AuthStatus)> {
    let account = mount.only_account()?.to_string();
    if account == crate::claude::accounts::DEFAULT_ID {
        let status = if refresh {
            state.refresh_claude_auth().await
        } else {
            state.claude_auth.read().await.clone()
        };
        return Some((account, status));
    }
    let status = if refresh {
        crate::claude::accounts::status::refresh(state, &account)
            .await
            .unwrap_or_else(|e| AuthStatus {
                error: Some(e.to_string()),
                ..Default::default()
            })
    } else {
        state
            .accounts
            .runtime
            .status(&account)
            .auth
            .unwrap_or_else(|| AuthStatus {
                error: Some("not checked yet; ask GET /auth?refresh=true".into()),
                ..Default::default()
            })
    };
    Some((account, status))
}

/// `GET /health` — lifecycle only. It does not call the model, refresh a login
/// or acquire any lock, so it stays fast and side-effect free.
pub async fn health(State(state): State<AppState>, mount: MountPolicy) -> Response {
    let host_built = host_entry().is_some();
    let authenticated = match only_account_auth(&state, &mount, false).await {
        Some((_, status)) => status.logged_in,
        None => state.claude_auth.read().await.logged_in,
    };
    let body = json!({
        "status": if host_built { "ready" } else { "unavailable" },
        "backend": "claude-agent-sdk",
        "app": "mother-claude",
        "version": env!("CARGO_PKG_VERSION"),
        "host_running": state.bridge.host.is_running().await,
        "host_built": host_built,
        "messages_api": state.bridge.messages.is_configured(),
        "active_operations": state.bridge.ops.active_count(),
        // Whether Claude itself can reach Anthropic. Identifying details live
        // on GET /auth; a liveness probe does not need the account's email.
        "claude_authenticated": authenticated,
    });
    if host_built {
        ok(body)
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, axum::Json(body)).into_response()
    }
}

/// `GET /capabilities` — the machine-readable contract.
pub async fn capabilities(State(state): State<AppState>, policy: MountPolicy) -> Response {
    let mut body = json!({
        "app": "mother-claude",
        "version": env!("CARGO_PKG_VERSION"),
        "backends": {
            "agent_sdk": {
                "available": host_entry().is_some(),
                "features": [
                    "threads", "turns", "streaming", "steering", "interrupt",
                    "tool_approval", "questions", "fork", "structured_output",
                    "images", "documents", "mcp", "skills", "subagents",
                    "model_switching", "permission_modes", "context_usage",
                ],
            },
            "messages_api": {
                "available": state.bridge.messages.is_configured(),
                "features": [
                    "vision", "vision_coordinates", "files", "tool_use",
                    "programmatic_tool_calling", "server_tools",
                    "structured_output", "streaming", "token_counting",
                ],
                "requires": "ANTHROPIC_API_KEY",
            },
        },
        "limits": {
            "max_active_operations": ops::MAX_ACTIVE,
            "max_retained_operations": ops::MAX_RETAINED,
            "operation_retention_seconds": ops::RETENTION.as_secs(),
            "event_replay_limit": events::MAX_EVENTS,
            "event_replay_bytes": events::MAX_BYTES,
            "max_request_bytes": crate::bridge::MAX_BODY_BYTES,
            "max_image_bytes": inputs::MAX_IMAGE_BYTES,
            "max_image_edge": inputs::MAX_IMAGE_EDGE,
            "min_image_edge": inputs::MIN_IMAGE_EDGE,
            "max_images_per_message": inputs::MAX_IMAGES_PER_MESSAGE,
            "max_text_chars": inputs::MAX_TEXT_CHARS,
            "run_timeout_seconds": crate::bridge::RUN_TIMEOUT_SECS,
            "request_timeout_seconds": crate::bridge::host::REQUEST_TIMEOUT.as_secs(),
            "image_media_types": inputs::IMAGE_MEDIA_TYPES,
        },
        "defaults": {
            "cwd": super::threads::default_cwd(),
            "permission_mode": "default",
            "efforts": super::threads::EFFORT_LEVELS,
            "permission_modes": super::threads::PERMISSION_MODES,
            "messages_model": messages::DEFAULT_MODEL,
        },
        "auth": {
            // This mount's policy, not the other listener's: the loopback port
            // may be tokenless while the LAN mount never is.
            "require_token": policy.require_token(),
            // `required` | `local` (no token from this machine) | `never` (no
            // token from anywhere the port is reachable, tunnels included).
            "token_policy": policy.token,
            "token_sources": ["Authorization: Bearer", "?token= (this machine only)"],
        },
        "notes": [
            "Conversations are process-local: a conversation created here is lost \
             on restart until its first turn has written a transcript.",
            "Operations and event logs are in memory only and do not survive a restart.",
            "Requests are never retried or replayed; a disconnected client does not \
             interrupt a running turn.",
        ],
    });
    // Which API server this is, once there is more than the main one or more
    // than the Default account (docs/ACCOUNTS.md §13.5).
    if let Some(server) = servers::server_view(&state, &policy) {
        body["server"] = server;
    }
    ok(body)
}

/// `GET /metadata` — versions of everything in the chain.
pub async fn metadata(State(state): State<AppState>, mount: MountPolicy) -> Response {
    let cli = crate::proc::command(crate::claude::claude_bin())
        .arg("--version")
        .output()
        .await
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

    // A server that runs as one account reads and writes that account's
    // directory.
    let home = mount
        .only_account()
        .and_then(|a| state.accounts.home(a))
        .unwrap_or_else(|| state.home.clone());
    let mut body = json!({
        "app": "mother-claude",
        "version": env!("CARGO_PKG_VERSION"),
        "backend": "claude-agent-sdk",
        "claude_cli": cli,
        "claude_home": home.base().to_string_lossy(),
        "host_entry": host_entry().map(|p| p.to_string_lossy().into_owned()),
        "anthropic_version": messages::ANTHROPIC_VERSION,
    });
    if let Some(server) = servers::server_view(&state, &mount) {
        body["server"] = server;
    }
    ok(body)
}

/// The models this server's account can select: a live conversation's
/// rich `ModelInfo` list (effort support and all) when one runs; else the
/// same list as Claude Code last named it as it started
/// (`claude::model_list`: no message, no tokens); else, when it could not
/// say, the user's own saved Claude settings. With where it came from, and
/// the settings' selection when no conversation answered.
pub async fn model_list_from(state: &AppState, mount: &MountPolicy) -> (Vec<Value>, Value) {
    // A live conversation this server shows (one of its account's, when it
    // runs as one only).
    let live = state
        .bridge
        .threads()
        .await
        .into_iter()
        .find(|t| mount.only_account().is_none_or(|only| t.account == only));
    if let Some(thread) = live {
        if let Ok(result) = state
            .bridge
            .host
            .call(
                state,
                "session.models",
                json!({ "sessionId": thread.thread_id }),
                RPC_TIMEOUT,
            )
            .await
        {
            if let Some(models) = result.get("models").and_then(Value::as_array) {
                return (models.clone(), json!({ "source": "session" }));
            }
        }
    }

    use crate::claude::accounts::DEFAULT_ID;
    let account = mount.only_account().unwrap_or(DEFAULT_ID);
    let list = crate::claude::model_list::list(state, account).await;
    let home = state.accounts.home(account);
    let home = home.unwrap_or_else(|| state.home.clone());
    let defaults = crate::claude::read_launch_defaults(&home, list.as_ref());
    let (source, data) = match list {
        Some(list) => ("claude-code", list.raw),
        None => {
            let named = |m: &crate::claude::ModelOption| {
                json!({
                    "value": m.value,
                    "displayName": m.label,
                    "description": m.description,
                })
            };
            ("settings", defaults.models.iter().map(named).collect())
        }
    };
    (
        data,
        json!({
            "source": source,
            "selected": defaults.model,
            "effort": defaults.effort,
            "efforts": super::threads::EFFORT_LEVELS,
        }),
    )
}

/// [`model_list_from`]'s models alone.
pub async fn model_list(state: &AppState, mount: &MountPolicy) -> Vec<Value> {
    model_list_from(state, mount).await.0
}

/// `GET /models` — what this account can select. A request that speaks the
/// Claude API (an `anthropic-version` header, or `?format=anthropic`) gets
/// that API's list (docs/CLAUDE-API.md); any other the bridge's.
pub async fn models(
    State(state): State<AppState>,
    mount: MountPolicy,
    headers: axum::http::HeaderMap,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> BridgeResult<Response> {
    let (data, about) = model_list_from(&state, &mount).await;
    let api_shape = headers.contains_key("anthropic-version")
        || query.get("format").map(String::as_str) == Some("anthropic");
    if api_shape {
        let page = crate::bridge::claude_api::extras::api_models_page(
            crate::bridge::claude_api::extras::api_models(&data),
            &query,
        );
        return Ok(ok(page));
    }
    let mut body = json!({ "data": data });
    if let (Some(b), Some(a)) = (body.as_object_mut(), about.as_object()) {
        for (k, v) in a {
            b.insert(k.clone(), v.clone());
        }
    }
    Ok(ok(body))
}

/// `GET /auth` — which Anthropic account Claude is signed in as.
///
/// Cached from startup; `?refresh=true` re-runs the check, which spawns the
/// CLI and therefore is not what a polling client should do.
pub async fn auth(
    State(state): State<AppState>,
    mount: MountPolicy,
    axum::extract::Query(params): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let refresh = params.get("refresh").map(String::as_str) == Some("true");
    // A server that runs as one account reports that account's sign-in.
    if let Some((account, status)) = only_account_auth(&state, &mount, refresh).await {
        let mut body = auth_body(&status);
        let token = state
            .accounts
            .get(&account)
            .is_some_and(|a| a.kind == crate::claude::accounts::AccountKind::Token);
        body["login_hint"] = json!(if token {
            "This is a token account: give it a new token on the Mother Claude desktop \
             (Accounts)."
        } else {
            "POST /auth/login, or sign the account in on the Mother Claude desktop \
             (Accounts)."
        });
        if let Some(a) = state.accounts.get(&account) {
            body["account"] = json!({ "id": a.id, "name": a.name });
        }
        return ok(body);
    }
    let status = if refresh {
        state.refresh_claude_auth().await
    } else {
        state.claude_auth.read().await.clone()
    };
    ok(auth_body(&status))
}

/// What `GET /auth` says about a sign-in.
fn auth_body(status: &AuthStatus) -> Value {
    json!({
        "authenticated": status.logged_in,
        "summary": status.summary(),
        "method": status.auth_method,
        "api_provider": status.api_provider,
        "email": status.email,
        "organization": status.org_name,
        "subscription": status.subscription_type,
        "config_directory": status.config_directory,
        "error": status.error,
        "login_hint": "POST /auth/login, or run `claude auth login` in a terminal.",
    })
}

/// What `POST /auth/login` answers. The page the browser ends on shows a
/// code, and only the desktop's sign-in takes it (docs/ACCOUNTS.md §15.2).
const LOGIN_STARTED: &str = "A browser sign-in flow was launched on the host machine. \
                             After approving it, paste the code Claude shows into the \
                             sign-in on the Mother Claude desktop (Accounts), then poll \
                             GET /auth?refresh=true until `authenticated` is true.";

/// `POST /auth/login` — start the interactive sign-in flow.
///
/// Opens a browser on *this* machine, so it is restricted to local clients for
/// the same reason every other irreversible action is. It returns as soon as the
/// flow is launched: waiting for a human to finish an OAuth round trip inside an
/// HTTP handler would only ever produce a timeout. The code the browser shows
/// goes into the desktop's sign-in; then poll `GET /auth?refresh=true`.
pub async fn auth_login(
    State(state): State<AppState>,
    mount: MountPolicy,
    ctx: crate::server::context::ClientContext,
    super::Body(body): super::Body<LoginBody>,
) -> BridgeResult<Response> {
    if !ctx.may_dangerous() {
        return Err(crate::bridge::error::BridgeError::forbidden(
            "dangerous_blocked",
            "Signing in opens a browser on the host machine, so it is restricted \
             to local clients.",
        ));
    }

    // A server that runs as one account signs that account in (its own
    // directory's sign-in, never the Default's); any other signs the Default
    // in. Either way in a pseudo-terminal, the browser opened by Mother
    // Claude (docs/ACCOUNTS.md §15.2), one sign-in at a time.
    use crate::bridge::error::BridgeError;
    use crate::claude::accounts::{capture::SignInError, signin};
    let account = mount
        .only_account()
        .unwrap_or(crate::claude::accounts::DEFAULT_ID);
    let options = signin::LoginOptions {
        console: body.console,
        email: None,
    };
    signin::start_login(&state, account, options)
        .await
        .map_err(|e| match e {
            signin::Failure::SignIn(SignInError::Running { account, name }) => {
                BridgeError::conflict(
                    "sign_in_running",
                    format!("A sign-in for {name:?} is running; finish or cancel it first."),
                )
                .with("account", account)
            }
            other if mount.only_account().is_some() => {
                BridgeError::unprocessable("login_failed", other.to_string())
            }
            other => BridgeError::claude_error(other.to_string()),
        })?;
    if mount.only_account().is_some() {
        ctx.note_dangerous("account sign-in through the API");
        return Ok(ok(json!({ "status": "started", "message": LOGIN_STARTED })));
    }

    Ok(ok(json!({ "status": "started", "message": LOGIN_STARTED })))
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginBody {
    /// Sign in with an Anthropic Console account (API billing) instead of a
    /// Claude subscription.
    #[serde(default)]
    pub console: bool,
}

/// `GET /openapi.json` — generated per request so it always advertises this
/// listener's actual authentication policy.
pub async fn openapi(
    State(state): State<AppState>,
    policy: MountPolicy,
    axum::extract::OriginalUri(uri): axum::extract::OriginalUri,
) -> Response {
    // Strip our own filename to learn the prefix we are mounted at, so the
    // document's `servers` entry points back at this mount rather than at a
    // guessed root.
    let mount = uri
        .path()
        .strip_suffix("/openapi.json")
        .unwrap_or_default()
        .to_string();
    ok(crate::bridge::openapi::document_for(
        policy.token,
        state.bridge.messages.is_configured(),
        &mount,
        policy.server.has_key(),
    ))
}
