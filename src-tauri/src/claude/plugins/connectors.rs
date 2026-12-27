//! Connectors (docs/PLUGINS.md "Connectors"): services on the internet Claude
//! Code reaches as MCP servers. Each change is one `claude mcp …` run by
//! Claude Code — for every session (`user`), for a project and everyone who
//! works on it (`project`, its `.mcp.json`), or for a project and only this
//! person (`local`). The addresses come from Anthropic's directory; one the
//! person types is held to the pattern the directory gives for it.
//!
//! What is configured is read from Claude Code's own files, and served as a
//! name and a host: an address can hold a key, and so can a header.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::directory::{self, Connector, Entry};
use super::{account_env, Call, Scope, CHANGE_TIMEOUT, READ_TIMEOUT};
use crate::claude::index::loose::Obj;
use crate::claude::ClaudeHome;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The longest name made for a connector.
const NAME_MAX: usize = 40;

fn bad(code: &'static str, why: impl Into<String>) -> ApiError {
    ApiError::unprocessable(code, why)
}

/// A server's name, as Claude Code takes one.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

// ─────────────────────────────── configured ───────────────────────────────

/// A remote server Claude Code has in its settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Configured {
    pub name: String,
    pub scope: Scope,
    /// The folder of a `project` or `local` one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    pub host: String,
    /// What the directory knows it as.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// It has an account to sign in to; absent when nobody knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signs_in: Option<bool>,
    #[serde(skip)]
    pub url: String,
}

type Servers = Obj<BTreeMap<String, Value>>;

/// The one part of `.claude.json`, or of a project's `.mcp.json`, that is
/// read.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    #[serde(rename = "mcpServers")]
    servers: Servers,
    projects: Obj<BTreeMap<String, Obj<Project>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Project {
    #[serde(rename = "mcpServers")]
    servers: Servers,
}

fn settings(path: &Path) -> Settings {
    std::fs::File::open(path)
        .ok()
        .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok())
        .unwrap_or_default()
}

/// A folder's path as Claude Code writes it in its settings on Windows, and
/// as it is elsewhere.
fn slashed(path: &str) -> String {
    let p = path.replace('\\', "/");
    let p = p.trim_end_matches('/').to_string();
    if cfg!(windows) {
        p.to_lowercase()
    } else {
        p
    }
}

/// Where Claude Code files the servers of a project that are only one
/// person's: under the top of its repository, for a worktree the main
/// checkout's (verified on CLI 2.1.358); a folder outside of one under itself.
fn filed_under(dir: &Path) -> PathBuf {
    let Ok(repo) = git2::Repository::discover(dir) else {
        return dir.to_path_buf();
    };
    let top = match repo.is_worktree() {
        true => repo.commondir().parent().map(Path::to_path_buf),
        false => repo.workdir().map(Path::to_path_buf),
    };
    top.map_or_else(
        || dir.to_path_buf(),
        |t| dunce::canonicalize(&t).unwrap_or(t),
    )
}

/// Every server of an account, and with a project its own too: its name, where
/// it is on, and what the settings say of it.
fn servers(home: &ClaudeHome, project: Option<&Path>) -> Vec<(String, Scope, Value)> {
    let all = settings(&home.claude_json());
    let mut out: Vec<(String, Scope, Value)> = Vec::new();
    let mut take = |servers: Servers, scope: Scope| {
        let named = servers.0.unwrap_or_default().into_iter();
        out.extend(named.map(|(name, v)| (name, scope, v)));
    };
    take(all.servers, Scope::User);
    if let Some(dir) = project {
        let here = slashed(&filed_under(dir).to_string_lossy());
        for (path, p) in all.projects.0.unwrap_or_default() {
            if slashed(&path) == here {
                take(p.0.unwrap_or_default().servers, Scope::Local);
            }
        }
        take(settings(&dir.join(".mcp.json")).servers, Scope::Project);
    }
    out
}

/// The remote servers of an account, and with a project its own too.
pub fn configured(home: &ClaudeHome, project: Option<&Path>, known: &[Entry]) -> Vec<Configured> {
    let all = servers(home, project).into_iter();
    let mut out: Vec<Configured> = all
        .filter_map(|(name, scope, v)| {
            let url = v.get("url")?.as_str()?.to_string();
            let host = reqwest::Url::parse(&url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string));
            let entry = known.iter().find(|e| is_at(e, &url));
            let its = project.filter(|_| scope.needs_project());
            Some(Configured {
                name: name.chars().take(100).collect(),
                scope,
                project: its.map(|p| p.to_string_lossy().into_owned()),
                host: host.unwrap_or_default(),
                entry: entry.map(|e| e.id.clone()),
                title: entry.map(|e| e.name.clone()),
                signs_in: entry.and_then(Entry::connector).map(|c| c.signs_in),
                url,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let title = |c: &Configured| c.title.clone().unwrap_or(c.name.clone()).to_lowercase();
        title(a).cmp(&title(b))
    });
    out
}

/// Two addresses of one service: the same but for a last slash and what
/// follows a `?`.
fn same_place(a: &str, b: &str) -> bool {
    let place = |raw: &str| {
        let u = reqwest::Url::parse(raw).ok()?;
        let path = u.path().trim_end_matches('/').to_string();
        Some((u.host_str()?.to_string(), u.port_or_known_default(), path))
    };
    matches!((place(a), place(b)), (Some(x), Some(y)) if x == y)
}

/// Whether a server at `url` is this entry's.
fn is_at(e: &Entry, url: &str) -> bool {
    let Some(c) = e.connector() else { return false };
    c.url.as_deref().is_some_and(|u| same_place(u, url))
        || c.choices.iter().any(|o| same_place(&o.url, url))
        || (c.url.is_none() && c.pattern.as_deref().is_some_and(|p| matches(p, url)))
}

/// Whether `text` is what the directory's pattern describes. A pattern this
/// computer cannot read describes nothing.
fn matches(pattern: &str, text: &str) -> bool {
    regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .is_ok_and(|r| r.is_match(text))
}

// ─────────────────────────────── adding ───────────────────────────────

/// A connector to add.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Add {
    /// The directory's entry.
    pub id: String,
    pub scope: Option<Scope>,
    pub project: Option<String>,
    pub account: Option<String>,
    /// The address chosen or typed, where it has no one address.
    pub url: Option<String>,
    /// The parts of its address the person knows.
    pub fields: BTreeMap<String, String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

fn given(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// The address to add. `Err`: what is missing or wrong with what was given.
fn address(c: &Connector, add: &Add) -> Result<String, String> {
    let asked = given(&add.url);
    if let Some(template) = &c.template {
        let mut url = template.clone();
        for f in &c.fields {
            let value = add.fields.get(&f.key).map_or("", |v| v.trim());
            if value.is_empty() {
                return Err(format!("{} is missing.", f.title));
            }
            // It becomes a part of an address: nothing that ends that part.
            let plain = value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
            let fits = f.pattern.as_deref().is_none_or(|p| matches(p, value));
            if !plain || value.len() > 200 || !fits {
                return Err(format!("{} does not look right.", f.title));
            }
            url = url.replace(&format!("${{user_config.{}}}", f.key), value);
        }
        return directory::https(&url)
            .filter(|u| !u.contains("${"))
            .ok_or_else(|| "The directory's address for it could not be filled in.".to_string());
    }
    if !c.choices.is_empty() {
        return c
            .choices
            .iter()
            .find(|o| Some(o.url.as_str()) == asked)
            .map(|o| o.url.clone())
            .ok_or_else(|| "Choose which one is yours.".to_string());
    }
    if let Some(url) = &c.url {
        return Ok(url.clone());
    }
    let url = asked.ok_or("Its address is missing.")?;
    let url = directory::https(url).ok_or("Its address starts with https://.")?;
    match c.pattern.as_deref() {
        Some(p) if !matches(p, &url) => {
            Err("That is not an address of this service. Check it on the page it is from.".into())
        }
        _ => Ok(url),
    }
}

/// A name Claude Code takes, from the one people know it by.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= NAME_MAX {
            break;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// `base`, or with a number behind it when that is taken.
pub fn free_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// The argv that adds one (`claude mcp add --help`, CLI 2.1.358). Its secret
/// is no part of it: Claude Code takes that from [`SECRET_VAR`].
pub fn add_argv(
    c: &Connector,
    name: &str,
    url: &str,
    scope: Scope,
    client_id: Option<&str>,
    secret: bool,
) -> Vec<String> {
    let mut a = super::args(&["mcp", "add", "--transport", c.transport.as_str()]);
    a.extend(super::args(&["--scope", scope.as_str()]));
    if let Some(id) = client_id {
        a.extend(super::args(&["--client-id", id]));
    }
    if let Some(port) = c.callback_port {
        a.extend(super::args(&["--callback-port", &port.to_string()]));
    }
    if secret {
        a.push("--client-secret".into());
    }
    a.extend(super::args(&[name, url]));
    a
}

/// Where Claude Code reads an OAuth client's secret from.
const SECRET_VAR: &str = "MCP_CLIENT_SECRET";

/// The project folder a scope needs, and none where it needs none.
pub fn place(state: &AppState, scope: Scope, project: Option<&str>) -> ApiResult<Option<PathBuf>> {
    if !scope.needs_project() {
        return Ok(None);
    }
    super::check_project(state, project.unwrap_or_default()).map(Some)
}

fn home(state: &AppState, account: Option<&str>) -> ApiResult<ClaudeHome> {
    let id = account
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .unwrap_or(crate::claude::accounts::DEFAULT_ID);
    state
        .accounts
        .home(id)
        .ok_or_else(|| ApiError::not_found("account_not_found", format!("No account {id:?}.")))
}

/// An account's remote servers (with a project, its own too).
pub async fn list(
    state: &AppState,
    account: Option<&str>,
    project: Option<&Path>,
) -> ApiResult<Vec<Configured>> {
    let home = home(state, account)?;
    let project = project.map(Path::to_path_buf);
    let known = state.plugin_directory.known();
    tokio::task::spawn_blocking(move || configured(&home, project.as_deref(), &known))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// The names servers have already, programs' too: one name is one server.
pub(crate) async fn names(
    state: &AppState,
    account: Option<&str>,
    project: Option<&Path>,
) -> ApiResult<Vec<String>> {
    let home = home(state, account)?;
    let project = project.map(Path::to_path_buf);
    let all = tokio::task::spawn_blocking(move || servers(&home, project.as_deref())).await;
    let all = all.map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(all.into_iter().map(|(name, _, _)| name).collect())
}

/// Add one: `{name, signsIn}`.
pub async fn add(state: &AppState, add: Add) -> ApiResult<Value> {
    let entry = state.plugin_directory.entry(add.id.trim()).await;
    let entry = entry.ok_or_else(|| {
        ApiError::not_found(
            "connector_not_found",
            "Anthropic's directory has no such connector.",
        )
    })?;
    let c = entry.connector().ok_or_else(|| {
        bad(
            "invalid_connector",
            "That is a desktop extension, not a connector.",
        )
    })?;
    if !c.works_here {
        return Err(bad(
            "connector_elsewhere",
            "The directory does not list it for Claude Code. Connect it on claude.ai instead.",
        ));
    }
    let scope = add.scope.unwrap_or(Scope::User);
    let project = place(state, scope, add.project.as_deref())?;
    let url = address(c, &add).map_err(|why| bad("invalid_address", why))?;
    let own = given(&add.client_id);
    if own.is_some_and(|id| !directory::valid_client_id(id)) {
        return Err(bad("invalid_client", "That is not an OAuth client's ID."));
    }
    let secret = given(&add.client_secret);
    let needs = c.client.clone().unwrap_or_default();
    if own.is_none() && (secret.is_some() || needs.required) {
        return Err(bad("invalid_client", "The OAuth client's ID is missing."));
    }
    if secret.is_none() && needs.secret_required {
        return Err(bad(
            "invalid_client",
            "The OAuth client's secret is missing.",
        ));
    }
    let there = list(state, add.account.as_deref(), project.as_deref()).await?;
    let mine = |s: &&Configured| s.scope == scope;
    if let Some(s) = there.iter().filter(mine).find(|s| s.url == url) {
        return Err(ApiError::conflict(
            "connector_exists",
            format!("It is added already, as {}.", s.name),
        ));
    }
    let base = c.called.clone().filter(|n| valid_name(n));
    let base = base.unwrap_or_else(|| slug(&entry.name));
    let base = if base.is_empty() { "connector" } else { &base };
    let taken = names(state, add.account.as_deref(), project.as_deref()).await?;
    let name = free_name(base, |n| taken.iter().any(|t| t == n));
    let client_id = own.or(c.client_id.as_deref());
    let env = account_env(state, add.account.as_deref())?;
    let out = Call {
        cwd: project.as_deref(),
        secret: secret.map(|s| (SECRET_VAR, s)),
        ..Call::new(
            &add_argv(c, &name, &url, scope, client_id, secret.is_some()),
            &env,
            CHANGE_TIMEOUT,
        )
    }
    .run()
    .await?;
    if !out.ok {
        return Err(super::failed(&out));
    }
    state.plugin_catalogs.forget();
    Ok(json!({ "name": name, "title": entry.name, "signsIn": c.signs_in }))
}

// ─────────────────────────────── one that is there ───────────────────────────────

/// One of the servers Claude Code has.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Which {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<Scope>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

impl Which {
    pub fn check(&self) -> ApiResult<()> {
        if valid_name(&self.name) {
            Ok(())
        } else {
            Err(bad("invalid_connector", "That is not a connector's name."))
        }
    }
}

/// Take one away, its sign-in with it (Claude Code forgets both).
pub async fn remove(state: &AppState, which: &Which) -> ApiResult<Value> {
    which.check()?;
    let scope = which.scope.unwrap_or(Scope::User);
    let project = match which.project.as_deref() {
        Some(p) if scope.needs_project() => Some(super::check_project_to_leave(state, p)?),
        project => place(state, scope, project)?,
    };
    let env = account_env(state, which.account.as_deref())?;
    let argv = super::args(&["mcp", "remove", "--scope", scope.as_str(), &which.name]);
    let out = Call {
        cwd: project.as_deref(),
        ..Call::new(&argv, &env, CHANGE_TIMEOUT)
    }
    .run()
    .await?;
    if !out.ok {
        return Err(super::failed(&out));
    }
    state.plugin_catalogs.forget();
    Ok(json!({ "ok": true }))
}

/// How a server stands, as Claude Code finds it when it asks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    Connected,
    NeedsSignIn,
    /// A project's: Claude Code asks once in a terminal before it uses it.
    WaitsForYou,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    pub status: Standing,
    /// Why it failed, in Claude Code's words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
}

/// What `claude mcp get <name>` prints (CLI 2.1.358): `Status: ✔ Connected`,
/// `! Needs authentication`, `✘ Failed to connect` with an `Issue:` line,
/// `✘ Connection error`, `✘ Blocked by …`, `⏸ Pending approval (…)`,
/// `⊘ Disabled`, `- Not checked (…)`. What has no word of ours is told in its
/// own.
pub fn parse_check(printed: &str) -> Check {
    let after = |key: &str| {
        printed
            .lines()
            .find_map(|l| l.trim().strip_prefix(key))
            .map(|v| v.trim().chars().take(400).collect::<String>())
    };
    let said = after("Status:").unwrap_or_default();
    let status = said.to_lowercase();
    let status = if status.contains("needs authentication") {
        Standing::NeedsSignIn
    } else if status.contains("pending approval") {
        Standing::WaitsForYou
    } else if status.contains("failed") || status.starts_with('✘') {
        Standing::Failed
    } else if status.contains("connected") {
        Standing::Connected
    } else {
        Standing::Unknown
    };
    // Its own words, without the mark before them.
    let said = said.trim_start_matches(|c: char| !c.is_alphanumeric());
    let own = (!said.is_empty() && said != "Failed to connect").then(|| said.to_string());
    Check {
        status,
        issue: match status {
            Standing::Failed => after("Issue:").or(own),
            Standing::Unknown => own,
            _ => None,
        },
    }
}

/// Ask Claude Code how `server` stands: it connects to that one alone, sends
/// it nothing else, and no message to Claude. A program of an extension is
/// started only in a folder the person trusted, so it is asked in one.
pub async fn check(
    state: &AppState,
    server: &str,
    project: Option<&Path>,
    account: Option<&str>,
) -> ApiResult<Check> {
    let env = account_env(state, account)?;
    let folder = match project {
        Some(p) => Some(p.to_path_buf()),
        // (In another project's folder a server of its own could answer.)
        None if !server.starts_with("plugin:") => None,
        None => {
            let home = home(state, account)?;
            tokio::task::spawn_blocking(move || trusted_folder(&home))
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?
        }
    };
    let argv = super::args(&["mcp", "get", server]);
    let out = Call {
        cwd: folder.as_deref(),
        ..Call::new(&argv, &env, READ_TIMEOUT)
    }
    .run()
    .await?;
    Ok(parse_check(&out.stdout))
}

/// A folder this account's Claude Code runs programs in without asking.
fn trusted_folder(home: &ClaudeHome) -> Option<PathBuf> {
    crate::claude::settings::trusted_projects(home)
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_dir())
}

#[cfg(test)]
mod tests;
