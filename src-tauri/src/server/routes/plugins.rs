//! `/api/plugins…`: Claude Code's plugins, connectors and desktop extensions
//! (docs/PLUGINS.md, `claude::plugins`). Reading — what is installed and
//! where, the marketplaces, what can be added — is for any signed-in caller.
//! Every change is the desktop's, on this computer (`DesktopOnly` + local): it
//! runs `claude plugin …` or `claude mcp …`, which adds code that runs here or
//! a service Claude talks to, and Claude Code writes its own settings. So is
//! everything that reads an extension's files. Each change is audited: its
//! name, the scope — never a project's path, an address, a setting or a
//! secret.

use axum::extract::{Path, Query, Request, State};
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::Body;
use crate::claude::plugins::extensions::source;
use crate::claude::plugins::{self, connectors, extensions, signin, Change, OfferKind, Scope};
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
    /// The person asks once more: for what could not be read just now, for a
    /// program they have installed meanwhile.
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

// ─────────────────────────────── extensions ───────────────────────────────

/// `GET /api/plugins/directory/{id}/releases` (desktop) → `{releases}`: the
/// ones its developers publish on GitHub.
pub async fn releases(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    let releases = source::releases(&state, &id).await?;
    Ok(Json(json!({ "releases": releases })))
}

/// `POST /api/plugins/extensions/read {from: "claudeApp", id}` or `{from:
/// "github", id, tag, file}` (desktop): get its files and say what it is.
/// Nothing is added yet.
pub async fn read_extension(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<source::Source>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    let run = async move { source::read(&state, body).await };
    Ok(late::answer(Unheard::Ends, run).await)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FileQuery {
    /// The directory's entry it is for (none: whatever it is).
    pub id: Option<String>,
}

/// `POST /api/plugins/extensions/file?id=` (desktop), the `.mcpb` file as the
/// body: the same for a file the person chose.
pub async fn read_extension_file(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Query(q): Query<FileQuery>,
    request: Request,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    let length = request.headers().get(axum::http::header::CONTENT_LENGTH);
    let length = length
        .and_then(|l| l.to_str().ok()?.parse().ok())
        .unwrap_or(0);
    let id = q.id.filter(|i| !i.is_empty());
    let file = request.into_body();
    let run = async move { source::read_file(&state, id, length, file).await };
    Ok(late::answer(Unheard::Ends, run).await)
}

/// `GET /api/plugins/extensions/read` (desktop) → `{progress}`: how far the
/// read is that runs.
pub async fn read_progress(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    let progress = state.extensions.reads.progress();
    Ok(Json(json!({ "progress": progress })))
}

/// `GET /api/plugins/extensions/read/{read}` (desktop): what was read, once
/// more (a program it needs may be here by now).
pub async fn look_at_read(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(read): Path<String>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    Ok(Json(source::look(&state, &read).await?))
}

/// `DELETE /api/plugins/extensions/read/{read}` (desktop): it is not added.
pub async fn drop_read(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(read): Path<String>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    state.extensions.reads.drop_read(&read);
    Ok(Json(json!({ "ok": true })))
}

/// `POST /api/plugins/extensions {read | name, settings, scope?, project?,
/// account?}` (desktop) → `{plugin, name, title, version, check?}`: add it, or
/// put it in its older one's place.
pub async fn install_extension(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<extensions::Install>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    to_its_end(async move {
        let (scope, account) = (body.scope.map(Scope::as_str), body.account.clone());
        let v = extensions::install(&state, body).await?;
        let detail = json!({
            "plugin": v["plugin"],
            "version": v["version"],
            "scope": scope,
            "account": account,
        });
        audit(&state, &ctx, "plugins.extension.add", detail);
        Ok(v)
    })
    .await
}

/// `GET /api/plugins/extensions/{name}?account=&again=` (desktop): its
/// settings; a secret is only said to be there.
pub async fn extension_settings(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    on_this_computer(&ctx)?;
    let v = extensions::settings(&state, &name, q.account.as_deref(), q.again);
    Ok(Json(v.await?))
}

/// `PUT /api/plugins/extensions/{name} {settings, account?}` (desktop) →
/// `{check?}`.
pub async fn change_extension(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Path(name): Path<String>,
    Body(body): Body<extensions::Change>,
) -> ApiResult<Response> {
    on_this_computer(&ctx)?;
    to_its_end(async move {
        let detail = json!({ "name": name, "account": body.account });
        let v = extensions::change(&state, &name, body).await?;
        audit(&state, &ctx, "plugins.extension.change", detail);
        Ok(v)
    })
    .await
}
