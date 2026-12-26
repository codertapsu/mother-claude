//! `/api/plugins…`: Claude Code's plugins (docs/PLUGINS.md,
//! `claude::plugins`). Reading — what is installed and where, the
//! marketplaces, the catalog — is for any signed-in caller. Every change is
//! the desktop's, on this computer (`DesktopOnly` + local): it runs
//! `claude plugin …`, which installs code that runs here, and Claude Code
//! writes its own settings. Each change is audited (the plugin, the scope,
//! never a project's path).

use axum::extract::{Path, Query, State};
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::Body;
use crate::claude::plugins::{self, connectors, signin, Change, OfferKind, Scope};
use crate::server::auth::{Authed, DesktopOnly};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::late::{self, Unheard};
use crate::state::AppState;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    /// The Claude account whose plugins (none: the Default).
    pub account: Option<String>,
    /// A project folder to see its own plugins from.
    pub project: Option<String>,
    /// A search of what can be added.
    pub q: Option<String>,
    /// `plugin`, `connector` or `extension` (none: all of them).
    pub kind: Option<OfferKind>,
    /// The person asks once more for what could not be read just now.
    pub again: bool,
}

fn project_of(state: &AppState, raw: Option<&str>) -> ApiResult<Option<std::path::PathBuf>> {
    raw.map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| plugins::check_project(state, p))
        .transpose()
}

/// `GET /api/plugins?account=&project=` → `{installed, connectors,
/// marketplaces, project}`.
pub async fn list(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let project = project_of(&state, q.project.as_deref())?;
    Ok(Json(
        plugins::overview(&state, q.account.as_deref(), project.as_deref()).await?,
    ))
}

/// `GET /api/plugins/available?q=&kind=&account=` → `{plugins, total,
/// catalog, kinds, directory}`: the plugins, connectors and extensions that
/// match, the best name first, then the most used.
pub async fn available(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let search: String = q.q.unwrap_or_default().chars().take(200).collect();
    if q.again {
        state.plugin_directory.try_again();
    }
    Ok(Json(
        plugins::available(&state, q.account.as_deref(), &search, q.kind).await?,
    ))
}

/// `GET /api/plugins/directory/{id}`: everything about a connector or an
/// extension of Anthropic's directory.
pub async fn entry(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(Json(plugins::entry(&state, &id).await?))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChangeBody {
    /// `name@marketplace`.
    pub plugin: String,
    /// `user` (everywhere, the default), `project` or `local`.
    pub scope: Option<Scope>,
    /// The project folder of a `project` or `local` scope.
    pub project: Option<String>,
    pub account: Option<String>,
    /// The SHA-256 of the marketplace-declared command the person saw.
    pub accept_command: Option<String>,
    /// `POST /plugins/enabled`: on or off.
    pub enabled: Option<bool>,
}

fn on_this_computer(ctx: &ClientContext) -> ApiResult<()> {
    if ctx.local {
        Ok(())
    } else {
        Err(ApiError::dangerous_blocked(
            "Plugins are installed and changed on this computer, in Mother Claude's own window.",
        ))
    }
}

fn audit(state: &AppState, ctx: &ClientContext, action: &str, detail: Value) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
}

/// Runs to its end also when the window that asked for it is closed meanwhile:
/// half of a change helps nobody. It may take its time (a repository is
/// cloned, a program starts for the first time).
async fn to_its_end(
    run: impl std::future::Future<Output = ApiResult<Value>> + Send + 'static,
) -> ApiResult<Response> {
    Ok(late::answer(Unheard::GoesOn, run).await)
}

async fn run_change(
    state: &AppState,
    ctx: &ClientContext,
    change: Change,
    body: ChangeBody,
) -> ApiResult<Response> {
    let (state, ctx) = (state.clone(), ctx.clone());
    to_its_end(async move { changed(&state, &ctx, change, body).await }).await
}

async fn changed(
    state: &AppState,
    ctx: &ClientContext,
    change: Change,
    body: ChangeBody,
) -> ApiResult<Value> {
    on_this_computer(ctx)?;
    let scope = body.scope.unwrap_or(Scope::User);
    let raw = body.project.as_deref().map(str::trim);
    let project = match raw.filter(|p| !p.is_empty()) {
        _ if !scope.needs_project() => None,
        Some(p) if change == Change::Uninstall => Some(plugins::check_project_to_leave(state, p)?),
        Some(p) => Some(plugins::check_project(state, p)?),
        None => {
            return Err(ApiError::unprocessable(
                "invalid_project",
                "Choose the project this is for.",
            ))
        }
    };
    let action = format!("plugins.{change:?}").to_lowercase();
    let v = plugins::change(
        state,
        change,
        &body.plugin,
        scope,
        project.as_deref(),
        body.account.as_deref(),
        body.accept_command.as_deref(),
    )
    .await?;
    audit(
        state,
        ctx,
        &action,
        json!({
            "plugin": body.plugin,
            "scope": scope.as_str(),
            "account": body.account,
            "acceptedCommand": body.accept_command.is_some(),
        }),
    );
    Ok(v)
}

/// `POST /api/plugins/install {plugin, scope?, project?, account?,
/// acceptCommand?}` (desktop). `409 confirm_command {command, sha256}`
/// when the marketplace runs a command to install it: shown to the person,
/// then sent again with `acceptCommand`.
pub async fn install(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<ChangeBody>,
) -> ApiResult<Response> {
    run_change(&state, &ctx, Change::Install, body).await
}

/// `POST /api/plugins/uninstall {plugin, scope?, project?, account?}`
/// (desktop).
pub async fn uninstall(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<ChangeBody>,
) -> ApiResult<Response> {
    run_change(&state, &ctx, Change::Uninstall, body).await
}

/// `POST /api/plugins/enabled {plugin, enabled, scope?, project?,
/// account?}` (desktop): on or off where the scope says.
pub async fn set_enabled(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<ChangeBody>,
) -> ApiResult<Response> {
    let change = match body.enabled {
        Some(true) => Change::Enable,
        Some(false) => Change::Disable,
        None => {
            return Err(ApiError::unprocessable(
                "invalid_body",
                "Say whether to turn it on or off.",
            ))
        }
    };
    run_change(&state, &ctx, change, body).await
}

/// `POST /api/plugins/update {plugin, scope?, project?, account?,
/// acceptCommand?}` (desktop).
pub async fn update(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<ChangeBody>,
) -> ApiResult<Response> {
    run_change(&state, &ctx, Change::Update, body).await
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MarketplaceBody {
    /// GitHub `owner/repo`, a git URL or a folder on this computer.
    pub source: String,
    pub account: Option<String>,
}

/// `POST /api/plugins/marketplaces {source, account?}` (desktop): adds a
/// marketplace for this person, everywhere.
pub async fn add_marketplace(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<MarketplaceBody>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    to_its_end(async move {
        let v = plugins::add_marketplace(&state, &body.source, body.account.as_deref()).await?;
        let source = plugins::source_to_tell(&body.source);
        let detail = json!({ "source": source, "account": body.account });
        audit(&state, &ctx, "plugins.marketplace.add", detail);
        Ok(v)
    })
    .await
}

/// `DELETE /api/plugins/marketplaces/{name}?account=` (desktop).
pub async fn remove_marketplace(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    let v = plugins::remove_marketplace(&state, &name, q.account.as_deref()).await?;
    audit(
        &state,
        &ctx,
        "plugins.marketplace.remove",
        json!({ "marketplace": name, "account": q.account }),
    );
    Ok(Json(v))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ReloadAllBody {
    /// Only the sessions with this account's plugins: its own, for the Default
    /// its token accounts' too (none: every session).
    pub account: Option<String>,
    /// Also the ones whose next message then re-reads their conversation.
    pub force: bool,
}

/// How long after a change of the settings a running session has noticed it:
/// asked sooner to read them again, it reads the old ones (measured on CLI
/// 2.1.358: half a second is enough).
const NOTICED: std::time::Duration = std::time::Duration::from_secs(2);

/// `POST /api/plugins/reload {account?, force?}` (desktop) → `{reloaded,
/// held, busy, failed}`: every session Mother Claude runs that is between
/// turns reads its plugins and connectors again, as after a change here. One
/// whose next message would then re-read its whole conversation is left as it
/// is (`held`) unless the person says so (`force`), as is one that works
/// (`busy`): its Info tab reloads it.
pub async fn reload_everywhere(
    DesktopOnly(_ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<ReloadAllBody>,
) -> ApiResult<Json<Value>> {
    let want = body
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let folder = |account: &str| {
        let home = state.accounts.home(account);
        home.map(|h| h.base().to_path_buf())
    };
    let want = want.map(folder);
    state.plugin_catalogs.settled(NOTICED).await;
    let (mut reloaded, mut held, mut busy, mut failed) = (0u32, 0u32, 0u32, 0u32);
    for (id, account) in state.control.accounts() {
        if want
            .as_ref()
            .is_some_and(|w| w.is_none() || *w != folder(&account))
        {
            continue;
        }
        if state.control.is_idle(&id) != Some(true) {
            busy += 1;
            continue;
        }
        match crate::claude::owned::reload_plugins(&state, &id, body.force, None).await {
            Ok(v) if v["held"] == true => held += 1,
            Ok(_) => reloaded += 1,
            Err(e) if e.message.contains("busy") => busy += 1,
            Err(e) => {
                tracing::debug!(session = %id, error = %e.message, "reload_plugins");
                failed += 1;
            }
        }
    }
    Ok(Json(json!({
        "reloaded": reloaded,
        "held": held,
        "busy": busy,
        "failed": failed,
    })))
}

// ─────────────────────────────── connectors ───────────────────────────────

fn scope_of(scope: Option<Scope>) -> &'static str {
    scope.unwrap_or(Scope::User).as_str()
}

/// `POST /api/plugins/connectors {id, scope?, project?, account?, url?,
/// fields?, clientId?, clientSecret?}` (desktop) → `{name, title, signsIn}`.
pub async fn add_connector(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<connectors::Add>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    let detail = json!({
        "id": body.id,
        "scope": scope_of(body.scope),
        "account": body.account,
    });
    to_its_end(async move {
        let v = connectors::add(&state, body).await?;
        audit(&state, &ctx, "plugins.connector.add", detail);
        Ok(v)
    })
    .await
}

/// `POST /api/plugins/connectors/remove {name, scope?, project?, account?}`
/// (desktop).
pub async fn remove_connector(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(which): Body<connectors::Which>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    to_its_end(async move {
        let v = connectors::remove(&state, &which).await?;
        let detail = json!({
            "name": which.name,
            "scope": scope_of(which.scope),
            "account": which.account,
        });
        audit(&state, &ctx, "plugins.connector.remove", detail);
        Ok(v)
    })
    .await
}

/// `POST /api/plugins/connectors/check {name, scope?, project?, account?}`
/// (desktop) → `{status, issue?}`: Claude Code asks the service.
pub async fn check_connector(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(which): Body<connectors::Which>,
) -> ApiResult<Json<connectors::Check>> {
    on_this_computer(&ctx)?;
    which.check()?;
    let scope = which.scope.unwrap_or(Scope::User);
    let project = connectors::place(&state, scope, which.project.as_deref())?;
    let account = which.account.as_deref();
    let check = connectors::check(&state, &which.name, project.as_deref(), account);
    Ok(Json(check.await?))
}

/// `POST /api/plugins/connectors/sign-in {name, scope?, project?, account?}`
/// (desktop): Claude Code opens the service's page and waits.
pub async fn start_sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(which): Body<connectors::Which>,
) -> ApiResult<Json<signin::View>> {
    on_this_computer(&ctx)?;
    let view = signin::start(&state, &which)?;
    let detail = json!({ "name": which.name, "account": which.account });
    audit(&state, &ctx, "plugins.connector.signin", detail);
    Ok(Json(view))
}

/// `GET /api/plugins/connectors/sign-in` (desktop) → `{signIn}`: the one that
/// runs, or ran last.
pub async fn sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    Ok(Json(json!({ "signIn": state.connector_sign_ins.view() })))
}

/// `DELETE /api/plugins/connectors/sign-in` (desktop): stop it.
pub async fn stop_sign_in(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    let stopped = state
        .connector_sign_ins
        .stop(None, signin::State::Stopped, None);
    Ok(Json(json!({ "signIn": stopped })))
}
