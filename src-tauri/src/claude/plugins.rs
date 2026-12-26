//! Claude Code's plugins, managed from Mother Claude (docs/PLUGINS.md): what
//! is installed and where it is turned on, the marketplaces plugins come
//! from, what they offer, and the desktop's explicit changes. Each change is
//! one `claude plugin …` run — Claude Code itself writes its settings, never
//! our code — with the account's environment (a directory account manages
//! its own directory) and, for a project's scopes, in that project's folder.
//!
//! Reading answers what the CLI says, field by field and tolerant of what it
//! adds; a plugin's MCP servers are named with their kind and host only (a
//! header or an environment value can hold a secret). Mother Claude's own
//! plugin is shown but changed only from *Sessions started elsewhere*.
//!
//! What a search finds are three kinds of things: the marketplaces' plugins,
//! and from Anthropic's directory ([`directory`]) the services
//! ([`connectors`]) and the programs made for the Claude app
//! ([`extensions`]), which no marketplace lists.

pub mod connectors;
pub mod directory;
pub mod extensions;
mod fetch;
pub mod signin;
mod terminal;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::claude::accounts::AccountEnv;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Where a plugin is turned on: for this person everywhere (`user`), for a
/// project and everyone who works on it (`project`, its
/// `.claude/settings.json`), or for a project and only this person
/// (`local`, its `.claude/settings.local.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    User,
    Project,
    Local,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Project => "project",
            Scope::Local => "local",
        }
    }

    /// Its settings live in a project's folder.
    pub fn needs_project(self) -> bool {
        !matches!(self, Scope::User)
    }
}

/// Reading: listing what is installed, the marketplaces, the catalog.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// A change may clone a repository (an install, an update, a marketplace).
const CHANGE_TIMEOUT: Duration = Duration::from_secs(300);
/// How long the catalog of available plugins is reused.
const CATALOG_TTL_MS: i64 = 10 * 60_000;
/// The most plugins one catalog search answers.
pub const SEARCH_LIMIT: usize = 60;

/// What one `claude plugin …` run said.
#[derive(Debug, Clone)]
pub struct CliRun {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl CliRun {
    /// The last line of its output that is a JSON object (`--json` prints
    /// one result line, after anything else it says).
    pub fn result(&self) -> Option<Value> {
        self.stdout
            .lines()
            .rev()
            .map(str::trim)
            .filter(|l| l.starts_with('{'))
            .find_map(|l| serde_json::from_str::<Value>(l).ok())
    }

    /// What went wrong, in the CLI's words (bounded).
    pub fn message(&self) -> String {
        let from_json = self.result().and_then(|r| {
            ["error", "message"]
                .iter()
                .find_map(|k| r.get(*k).and_then(Value::as_str).map(str::to_string))
        });
        let text = from_json.unwrap_or_else(|| {
            let err = self.stderr.trim();
            if err.is_empty() {
                self.stdout.trim().to_string()
            } else {
                err.to_string()
            }
        });
        let s: String = text.chars().take(2000).collect();
        if s.is_empty() {
            "Claude Code reported a failure without a message.".into()
        } else {
            s
        }
    }
}

/// One run of `claude <args>` with the account's environment (and none of
/// the variables that would make it think it runs inside a session), in `cwd`
/// when given, within `timeout`.
struct Call<'a> {
    args: &'a [String],
    env: &'a AccountEnv,
    cwd: Option<&'a Path>,
    timeout: Duration,
    /// What it reads on its standard input (none: closed).
    input: Option<&'a str>,
    /// A secret it reads from its environment: never an argument, which every
    /// program here can see.
    secret: Option<(&'a str, &'a str)>,
}

impl<'a> Call<'a> {
    fn new(args: &'a [String], env: &'a AccountEnv, timeout: Duration) -> Self {
        Self {
            args,
            env,
            cwd: None,
            timeout,
            input: None,
            secret: None,
        }
    }

    async fn run(self) -> ApiResult<CliRun> {
        use tokio::io::AsyncWriteExt as _;
        let mut cmd = crate::proc::command(crate::claude::claude_bin());
        cmd.args(self.args)
            .stdin(match self.input {
                Some(_) => std::process::Stdio::piped(),
                None => std::process::Stdio::null(),
            })
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        if let Some(dir) = self.cwd {
            cmd.current_dir(dir);
        }
        for k in crate::claude::hooks::ENV_DENYLIST {
            cmd.env_remove(k);
        }
        self.env.apply(&mut cmd);
        if let Some((name, value)) = self.secret {
            cmd.env(name, value);
        }
        let mut child = cmd.spawn().map_err(|e| {
            ApiError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "claude_unavailable",
                format!("Claude Code could not be started: {e}"),
            )
        })?;
        if let (Some(input), Some(mut to)) = (self.input, child.stdin.take()) {
            // One that ended before it read it says so by itself.
            let _ = to.write_all(input.as_bytes()).await;
        }
        let out = tokio::time::timeout(self.timeout, child.wait_with_output())
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::GATEWAY_TIMEOUT,
                    "plugin_cli_timeout",
                    format!(
                        "Claude Code did not finish within {} s.",
                        self.timeout.as_secs()
                    ),
                )
            })?
            .map_err(|e| ApiError::internal(format!("`claude` failed: {e}")))?;
        Ok(CliRun {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

async fn run(
    args: &[String],
    env: &AccountEnv,
    cwd: Option<&Path>,
    timeout: Duration,
) -> ApiResult<CliRun> {
    let call = Call::new(args, env, timeout);
    Call { cwd, ..call }.run().await
}

fn failed(run: &CliRun) -> ApiError {
    ApiError::unprocessable("plugin_cli_failed", run.message())
}

// ─────────────────────────────── checks ───────────────────────────────

fn name_like(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with(['-', '.'])
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A GitHub owner's or repository's name.
fn repo_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('-')
        && s != "."
        && s != ".."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `name` or `name@marketplace`.
pub fn valid_plugin_id(s: &str) -> bool {
    match s.split_once('@') {
        Some((name, market)) => name_like(name, 120) && name_like(market, 120),
        None => name_like(s, 120),
    }
}

pub fn valid_marketplace_name(s: &str) -> bool {
    name_like(s, 120)
}

/// Where a marketplace comes from: a GitHub `owner/repo` (optionally
/// `#ref`), an `https://`, `ssh://` or `git@host:path` git URL, or a folder
/// (or `marketplace.json`) on this computer. Never anything that reads as
/// an option.
pub fn check_source(raw: &str) -> ApiResult<String> {
    let s = raw.trim();
    let bad = |why: &str| ApiError::unprocessable("invalid_source", why.to_string());
    if s.is_empty() {
        return Err(bad(
            "Say where the marketplace is: a GitHub owner/repo, a git URL or a folder.",
        ));
    }
    if s.len() > 1000 || s.chars().any(char::is_control) || s.starts_with('-') {
        return Err(bad("That is not a marketplace source."));
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("ssh://") || lower.starts_with("git@") {
        return Ok(s.to_string());
    }
    if lower.starts_with("http://") {
        return Err(bad(
            "Use an https:// address: plugins run code on this computer.",
        ));
    }
    let path = Path::new(s);
    if path.is_absolute() {
        return if path.exists() {
            Ok(s.to_string())
        } else {
            Err(bad("There is no such folder or file on this computer."))
        };
    }
    let github = |t: &str| {
        let (repo, reference) = t.split_once('#').unwrap_or((t, ""));
        let mut parts = repo.split('/');
        let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        repo_part(owner)
            && repo_part(name)
            && reference.len() <= 200
            && reference
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
    };
    if github(s) {
        return Ok(s.to_string());
    }
    Err(bad(
        "Use a GitHub owner/repo (e.g. anthropics/claude-plugins-official), an https:// git URL, \
         or the full path of a folder on this computer.",
    ))
}

/// A marketplace's source for the audit: neither a folder's path nor what
/// signs in to an address (`https://user:token@…`).
pub fn source_to_tell(source: &str) -> String {
    let source = source.trim();
    if Path::new(source).is_absolute() {
        return "a folder".into();
    }
    let plain = match source.split_once("://") {
        Some((kind, rest)) => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = host.rsplit('@').next().unwrap_or(host);
            let path = path.split(['?', '#']).next().unwrap_or(path);
            format!("{kind}://{host}/{path}")
        }
        None => source.to_string(),
    };
    plain.chars().take(300).collect()
}

/// The project folder a project or local scope writes into: an existing
/// folder on this computer, never inside a Claude configuration directory.
pub fn check_project(state: &AppState, raw: &str) -> ApiResult<PathBuf> {
    let bad = |why: &str| ApiError::unprocessable("invalid_project", why.to_string());
    let p = Path::new(raw.trim());
    if raw.trim().is_empty() || !p.is_absolute() {
        return Err(bad("Choose the project's folder."));
    }
    let dir =
        dunce::canonicalize(p).map_err(|_| bad("There is no such folder on this computer."))?;
    if !dir.is_dir() {
        return Err(bad("That is not a folder."));
    }
    let config =
        dunce::canonicalize(state.home.base()).unwrap_or_else(|_| state.home.base().to_path_buf());
    if dir.starts_with(&config) {
        return Err(bad(
            "That folder is Claude Code's own configuration, not a project.",
        ));
    }
    Ok(dir)
}

/// [`check_project`], to take something away from it. Claude Code does that
/// only in the folder it is on for (an empty one in its place will do,
/// verified on CLI 2.1.358).
pub fn check_project_to_leave(state: &AppState, raw: &str) -> ApiResult<PathBuf> {
    let at = Path::new(raw.trim());
    if at.is_absolute() && !at.exists() {
        return Err(ApiError::unprocessable(
            "project_gone",
            format!(
                "The project's folder is not there any more, and Claude Code takes this away \
                 only in it. Make an empty folder at {}, then try again.",
                at.display()
            ),
        ));
    }
    check_project(state, raw)
}

/// Two paths name the same folder (as written, or once resolved).
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (dunce::canonicalize(a), dunce::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

/// The account's environment (`None`: the Default, ours unchanged).
pub fn account_env(state: &AppState, account: Option<&str>) -> ApiResult<AccountEnv> {
    match account.map(str::trim).filter(|a| !a.is_empty()) {
        None => Ok(AccountEnv::Inherit),
        Some(id) => state
            .accounts
            .env(id)
            .map_err(crate::claude::owned::account_error),
    }
}

// ─────────────────────────────── reading ───────────────────────────────

/// An MCP server a plugin brings, without anything that could be a secret.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    pub name: String,
    /// `stdio`, `http`, `sse`, …
    pub kind: String,
    /// An http server's host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// A stdio server's program, its name only (never its arguments).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

fn servers_of(v: Option<&Value>) -> Vec<ServerView> {
    let Some(map) = v.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut out: Vec<ServerView> = map
        .iter()
        .map(|(name, cfg)| {
            let url = cfg.get("url").and_then(Value::as_str);
            let kind = cfg
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| if url.is_some() { "http" } else { "stdio" }.to_string());
            let host = url.and_then(|u| {
                let rest = u.split_once("://").map(|(_, r)| r).unwrap_or(u);
                let host = rest.split(['/', '?', '#']).next().unwrap_or("");
                // Never credentials in the authority.
                let host = host.rsplit('@').next().unwrap_or(host);
                (!host.is_empty()).then(|| host.chars().take(200).collect())
            });
            let program = cfg.get("command").and_then(Value::as_str).and_then(|c| {
                Path::new(c)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.chars().take(100).collect())
            });
            ServerView {
                name: name.chars().take(200).collect(),
                kind: kind.chars().take(20).collect(),
                host,
                program,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// One installed plugin, as this page shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    /// `name@marketplace`.
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marketplace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// `user`, `project`, `local`, `managed`, `synced`, … as Claude Code
    /// says.
    pub scope: String,
    pub enabled: bool,
    /// `enabled` holds: Claude Code says whether a plugin is on for the
    /// folder it runs in, so a project's own plugin is known only when the
    /// list was read in that project.
    pub enabled_known: bool,
    /// On in the project the list was read in (when one was).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_enabled: Option<bool>,
    /// The project folder of a `project` or `local` plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    pub mcp_servers: Vec<ServerView>,
    /// Mother Claude's own (changed from Sessions started elsewhere).
    pub ours: bool,
    /// It is a desktop extension added here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<extensions::About>,
    /// Its scope is one this page changes (user, project, local).
    pub changeable: bool,
    /// What Claude Code notes about it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(|s| s.chars().take(300).collect())
}

pub fn parse_installed(v: &Value) -> Vec<Installed> {
    let list = v
        .as_array()
        .or_else(|| v.get("installed").and_then(Value::as_array));
    let Some(list) = list else {
        return Vec::new();
    };
    let mut out: Vec<Installed> = list
        .iter()
        .filter_map(|p| {
            let id = text(p, "id")?;
            let (name, marketplace) = match id.split_once('@') {
                Some((n, m)) => (n.to_string(), Some(m.to_string())),
                None => (id.clone(), None),
            };
            let scope = text(p, "scope").unwrap_or_else(|| "user".into());
            let notes = p
                .get("notes")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .take(5)
                        .map(|s| s.chars().take(300).collect())
                        .collect()
                })
                .unwrap_or_default();
            Some(Installed {
                ours: id == crate::claude::hooks::PLUGIN_ID,
                extension: None,
                changeable: matches!(scope.as_str(), "user" | "project" | "local"),
                version: text(p, "folderVersion").or_else(|| text(p, "version")),
                enabled: p.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                enabled_known: true,
                project_enabled: p.get("projectEnabled").and_then(Value::as_bool),
                project: p
                    .get("projectPath")
                    .and_then(Value::as_str)
                    .filter(|_| matches!(scope.as_str(), "project" | "local"))
                    .map(|s| s.chars().take(1000).collect()),
                installed_at: text(p, "installedAt"),
                updated_at: text(p, "lastUpdated"),
                mcp_servers: servers_of(p.get("mcpServers")),
                id,
                name,
                marketplace,
                scope,
                notes,
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name).then(a.scope.cmp(&b.scope)));
    out
}

/// A marketplace plugins come from.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Marketplace {
    pub name: String,
    /// `github`, `git`, `url`, `directory`, `file`, … as Claude Code says.
    pub source: String,
    /// Its repository, address or folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    pub ours: bool,
}

/// Mother Claude's own: its plugin's, and the one of the extensions added
/// here.
fn is_our_marketplace(name: &str) -> bool {
    name == crate::claude::hooks::MARKETPLACE || name == extensions::MARKETPLACE
}

pub fn parse_marketplaces(v: &Value) -> Vec<Marketplace> {
    let Some(list) = v.as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|m| {
            let name = text(m, "name")?;
            Some(Marketplace {
                ours: is_our_marketplace(&name),
                source: text(m, "source").unwrap_or_default(),
                location: text(m, "repo")
                    .or_else(|| text(m, "url"))
                    .or_else(|| text(m, "path")),
                name,
            })
        })
        .collect()
}

/// A plugin a marketplace offers.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Available {
    pub id: String,
    pub name: String,
    pub description: String,
    pub marketplace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_count: Option<u64>,
}

pub fn parse_available(v: &Value) -> Vec<Available> {
    let Some(list) = v.get("available").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|p| {
            let id = text(p, "pluginId")?;
            let name = text(p, "name").unwrap_or_else(|| id.split('@').next().unwrap_or("").into());
            Some(Available {
                description: p
                    .get("description")
                    .and_then(Value::as_str)
                    .map(|d| d.chars().take(400).collect())
                    .unwrap_or_default(),
                marketplace: text(p, "marketplaceName")
                    .or_else(|| id.split_once('@').map(|(_, m)| m.to_string()))
                    .unwrap_or_default(),
                install_count: p.get("installCount").and_then(Value::as_u64),
                id,
                name,
            })
        })
        .collect()
}

/// What an offer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OfferKind {
    /// A marketplace's plugin.
    Plugin,
    /// A service on the internet.
    Connector,
    /// A program made for the Claude app.
    Extension,
}

/// Something a search found.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub kind: OfferKind,
    /// `name@marketplace`, or the directory's id.
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub marketplace: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub install_count: Option<u64>,
    /// Claude Code can have it on this computer, as far as the directory says.
    pub works_here: bool,
}

impl From<&Available> for Offer {
    fn from(p: &Available) -> Self {
        Self {
            kind: OfferKind::Plugin,
            id: p.id.clone(),
            name: p.name.clone(),
            description: p.description.clone(),
            marketplace: p.marketplace.clone(),
            publisher: None,
            install_count: p.install_count,
            works_here: true,
        }
    }
}

impl From<&directory::Entry> for Offer {
    fn from(e: &directory::Entry) -> Self {
        Self {
            kind: match e.kind() {
                directory::Kind::Connector => OfferKind::Connector,
                directory::Kind::Extension => OfferKind::Extension,
            },
            id: e.id.clone(),
            name: e.name.clone(),
            description: e.summary.clone(),
            marketplace: String::new(),
            publisher: e.publisher.clone(),
            install_count: None,
            works_here: match &e.what {
                directory::What::Connector(c) => c.works_here,
                directory::What::Extension(x) => {
                    let here = extensions::manifest::System::here();
                    extensions::manifest::not_for(&x.platforms, here).is_none()
                }
            },
        }
    }
}

/// How well something fits a search: its name is that, starts with it, has
/// all of it; or the rest about it does.
fn fits(words: &[String], name: &str, rest: &str) -> Option<u8> {
    if words.is_empty() {
        return Some(1);
    }
    let name = name.to_lowercase();
    let asked = words.join(" ");
    let in_name = |w: &String| name.contains(w.as_str());
    if name == asked {
        return Some(4);
    }
    if words.iter().all(in_name) {
        return Some(if name.starts_with(&asked) { 3 } else { 2 });
    }
    let rest = rest.to_lowercase();
    let anywhere = |w: &String| in_name(w) || rest.contains(w.as_str());
    words.iter().all(anywhere).then_some(1)
}

/// What a search found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub offers: Vec<Offer>,
    /// How many there are of the kind asked for.
    pub total: usize,
    /// How many match of each kind.
    pub plugins: usize,
    pub connectors: usize,
    pub extensions: usize,
}

/// Everything that matches `q` by its name, its maker or what it does, of
/// one `kind` or of all: the best name first, then the most used. Plugins and
/// the directory's entries are counted in different ways, so each is weighed
/// among its own kind: the first of a hundred is as high as the first of a
/// thousand.
pub fn search(
    plugins: &[Available],
    entries: &[directory::Entry],
    q: &str,
    kind: Option<OfferKind>,
    limit: usize,
) -> Found {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    let mut found = Found::default();
    // (how well, the place among its kind, the offer)
    let mut hits: Vec<(u8, f64, Offer)> = Vec::new();

    let mut by_use: Vec<&Available> = plugins
        .iter()
        .filter(|p| p.marketplace != extensions::MARKETPLACE)
        .collect();
    by_use.sort_by_key(|p| std::cmp::Reverse(p.install_count.unwrap_or(0)));
    let most = by_use.len().max(1) as f64;
    for (i, p) in by_use.iter().enumerate() {
        let rest = format!("{} {}", p.id, p.description);
        if let Some(level) = fits(&words, &p.name, &rest) {
            found.plugins += 1;
            hits.push((level, i as f64 / most, Offer::from(*p)));
        }
    }
    for of in [directory::Kind::Connector, directory::Kind::Extension] {
        let mut by_use: Vec<&directory::Entry> =
            entries.iter().filter(|e| e.kind() == of).collect();
        by_use.sort_by_key(|e| std::cmp::Reverse(e.popularity));
        let most = by_use.len().max(1) as f64;
        for (i, e) in by_use.iter().enumerate() {
            let maker = e.publisher.as_deref().unwrap_or_default();
            let rest = format!("{maker} {} {}", e.summary, e.description);
            if let Some(level) = fits(&words, &e.name, &rest) {
                match of {
                    directory::Kind::Connector => found.connectors += 1,
                    directory::Kind::Extension => found.extensions += 1,
                }
                hits.push((level, i as f64 / most, Offer::from(*e)));
            }
        }
    }
    hits.retain(|(_, _, o)| kind.is_none_or(|k| k == o.kind));
    found.total = hits.len();
    hits.sort_by(|(la, pa, a), (lb, pb, b)| {
        lb.cmp(la)
            // (One program may be listed once for each system.)
            .then(b.works_here.cmp(&a.works_here))
            .then(pa.total_cmp(pb))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    found.offers = hits.into_iter().take(limit).map(|(_, _, o)| o).collect();
    found
}

/// One account's catalog and when it was read (ms).
type Catalog = (i64, std::sync::Arc<Vec<Available>>);

/// The catalogs read lately, per account (`None`: the Default).
#[derive(Default)]
pub struct Catalogs {
    by_account: Mutex<HashMap<String, Catalog>>,
    /// When something was last changed here.
    changed: Mutex<Option<std::time::Instant>>,
}

impl Catalogs {
    fn get(&self, key: &str, now: i64) -> Option<std::sync::Arc<Vec<Available>>> {
        let map = self.by_account.lock().unwrap_or_else(|e| e.into_inner());
        map.get(key)
            .filter(|(at, _)| now - *at < CATALOG_TTL_MS)
            .map(|(_, list)| list.clone())
    }

    fn put(&self, key: &str, now: i64, list: Vec<Available>) -> std::sync::Arc<Vec<Available>> {
        let list = std::sync::Arc::new(list);
        self.by_account
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), (now, list.clone()));
        list
    }

    /// Wait until the last change is `long` ago.
    pub async fn settled(&self, long: Duration) {
        let changed = *self.changed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(left) = changed.and_then(|at| long.checked_sub(at.elapsed())) {
            tokio::time::sleep(left).await;
        }
    }

    /// A change of plugins, connectors or marketplaces: read the catalog
    /// again.
    pub fn forget(&self) {
        *self.changed.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::time::Instant::now());
        self.by_account
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

/// What is installed (seen from `project` when given) and the marketplaces.
pub async fn overview(
    state: &AppState,
    account: Option<&str>,
    project: Option<&Path>,
) -> ApiResult<Value> {
    let env = account_env(state, account)?;
    let list = run(
        &args(&["plugin", "list", "--json"]),
        &env,
        project,
        READ_TIMEOUT,
    )
    .await?;
    if !list.ok {
        return Err(failed(&list));
    }
    let mut installed = serde_json::from_str::<Value>(list.stdout.trim())
        .map(|v| parse_installed(&v))
        .map_err(|_| {
            ApiError::unprocessable(
                "plugin_cli_unreadable",
                "Claude Code's list of plugins could not be read.",
            )
        })?;
    let known = state.plugin_directory.known();
    let records = extensions::Place::of(state).map(|p| p.records());
    let records = records.unwrap_or_default();
    // A project's own plugin is on or off for that project: known only
    // when the list was read there.
    for p in &mut installed {
        p.extension = extensions::about(&records, &known, &p.id);
        if let Some(theirs) = &p.project {
            p.enabled_known = project.is_some_and(|here| same_folder(here, Path::new(theirs)));
        }
    }
    let markets = run(
        &args(&["plugin", "marketplace", "list", "--json"]),
        &env,
        project,
        READ_TIMEOUT,
    )
    .await?;
    let marketplaces = if markets.ok {
        serde_json::from_str::<Value>(markets.stdout.trim())
            .map(|v| parse_marketplaces(&v))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let connectors = connectors::list(state, account, project).await?;
    Ok(json!({
        "installed": installed,
        "connectors": connectors,
        "marketplaces": marketplaces,
        "project": project.map(|p| p.to_string_lossy().into_owned()),
    }))
}

/// The marketplaces' plugins, as Claude Code lists them.
async fn catalog(
    state: &AppState,
    account: Option<&str>,
) -> ApiResult<std::sync::Arc<Vec<Available>>> {
    let key = account.unwrap_or("").to_string();
    let now = crate::claude::registry::now_ms();
    if let Some(c) = state.plugin_catalogs.get(&key, now) {
        return Ok(c);
    }
    let env = account_env(state, account)?;
    let out = run(
        &args(&["plugin", "list", "--json", "--available"]),
        &env,
        None,
        CHANGE_TIMEOUT,
    )
    .await?;
    if !out.ok {
        return Err(failed(&out));
    }
    let v = serde_json::from_str::<Value>(out.stdout.trim()).map_err(|_| {
        ApiError::unprocessable(
            "plugin_cli_unreadable",
            "Claude Code's catalog of plugins could not be read.",
        )
    })?;
    Ok(state.plugin_catalogs.put(&key, now, parse_available(&v)))
}

/// Everything that can be added and matches `q`: plugins, connectors and
/// desktop extensions. The directory being out of reach leaves the plugins.
pub async fn available(
    state: &AppState,
    account: Option<&str>,
    q: &str,
    kind: Option<OfferKind>,
) -> ApiResult<Value> {
    let (catalog, listing) = tokio::join!(catalog(state, account), directory::listing(state));
    let catalog = catalog?;
    let found = search(&catalog, &listing.entries, q, kind, SEARCH_LIMIT);
    Ok(json!({
        "plugins": found.offers,
        "total": found.total,
        "catalog": catalog.len() + listing.entries.len(),
        "kinds": {
            "plugin": found.plugins,
            "connector": found.connectors,
            "extension": found.extensions,
        },
        "directory": listing.standing,
    }))
}

/// Everything about one of the directory's entries, for the window that adds
/// it.
pub async fn entry(state: &AppState, id: &str) -> ApiResult<Value> {
    let e = state.plugin_directory.entry(id).await.ok_or_else(|| {
        ApiError::not_found(
            "entry_not_found",
            "Anthropic's directory has no such entry.",
        )
    })?;
    let mut v = json!({
        "kind": e.kind(),
        "id": e.id,
        "name": e.name,
        "summary": e.summary,
        "description": e.description,
        "publisher": e.publisher,
        "links": e.links,
        "page": e.page(),
        "tools": e.tools,
    });
    match &e.what {
        directory::What::Connector(c) => {
            v["connector"] = json!({
                "host": c.url.as_deref().and_then(host_of),
                "choices": c.choices,
                "fields": c.fields,
                "asksForAddress": c.url.is_none() && c.choices.is_empty() && c.template.is_none(),
                "addressHelp": c.url_help,
                "client": c.client,
                "signsIn": c.signs_in,
                "worksHere": c.works_here,
            });
        }
        directory::What::Extension(x) => {
            // What it needs is looked for by the time its files are here.
            state.machines.resources.look_if_old(state);
            v["extension"] = json!({
                "version": x.version,
                "size": x.size,
                "repository": x.repository,
                "onGithub": extensions::source::repository(&e).is_some(),
                "appPage": e.app_page(),
                "inApp": extensions::source::in_app(state, &e.id).await,
                "problem": extensions::manifest::not_for(
                    &x.platforms,
                    extensions::manifest::System::here(),
                ),
                "here": extensions::here(state, &e.id),
            });
        }
    }
    Ok(v)
}

fn host_of(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    url.host_str().map(str::to_string)
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

// ─────────────────────────────── changes ───────────────────────────────

/// A change to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Install,
    Uninstall,
    Enable,
    Disable,
    Update,
}

impl Change {
    fn verb(&self) -> &'static str {
        match self {
            Change::Install => "install",
            Change::Uninstall => "uninstall",
            Change::Enable => "enable",
            Change::Disable => "disable",
            Change::Update => "update",
        }
    }

    /// It may run a command the marketplace declares (an install from a
    /// command, or a fetch through a helper): shown, then accepted.
    fn may_declare_command(&self) -> bool {
        matches!(self, Change::Install | Change::Update)
    }
}

/// The argv of a change (verified with `claude plugin <verb> --help` on CLI
/// 2.1.325).
pub fn change_argv(
    change: &Change,
    plugin: &str,
    scope: Scope,
    accept: Option<&str>,
) -> Vec<String> {
    let mut a = args(&[
        "plugin",
        change.verb(),
        plugin,
        "--scope",
        scope.as_str(),
        "--json",
    ]);
    if let Some(sha) = accept.filter(|_| change.may_declare_command()) {
        a.push("--accept-command".into());
        a.push(sha.to_string());
    }
    a
}

/// The command a marketplace declares, when Claude Code wants a person to
/// see it before it runs (`shownCommand` of a `--json` result).
pub fn shown_command(result: &Value) -> Option<(String, String)> {
    let shown = result
        .get("shownCommand")
        .or_else(|| result.get("shown_command"))?;
    let sha = shown.get("sha256").and_then(Value::as_str)?;
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let command = ["command", "text", "display"]
        .iter()
        .find_map(|k| shown.get(*k).and_then(Value::as_str))
        .unwrap_or("")
        .chars()
        .take(4000)
        .collect();
    Some((command, sha.to_string()))
}

/// Installs, removes, turns on or off, or updates a plugin where `scope`
/// says (`project` for the project scopes). `accept`: the SHA-256 of the
/// marketplace-declared command the person saw and accepted.
pub async fn change(
    state: &AppState,
    change: Change,
    plugin: &str,
    scope: Scope,
    project: Option<&Path>,
    account: Option<&str>,
    accept: Option<&str>,
) -> ApiResult<Value> {
    if !valid_plugin_id(plugin) {
        return Err(ApiError::unprocessable(
            "invalid_plugin",
            "That is not a plugin's name.",
        ));
    }
    if plugin == crate::claude::hooks::PLUGIN_ID
        || plugin == crate::claude::hooks::PLUGIN
        || plugin.ends_with(&format!("@{}", crate::claude::hooks::MARKETPLACE))
    {
        return Err(ApiError::conflict(
            "plugin_is_ours",
            "Mother Claude's own plugin is turned on and off in Sessions started elsewhere.",
        ));
    }
    let extension = plugin.ends_with(&format!("@{}", extensions::MARKETPLACE));
    if extension && matches!(change, Change::Install | Change::Update) {
        return Err(ApiError::unprocessable(
            "invalid_plugin",
            "A desktop extension is added and updated with its settings.",
        ));
    }
    if scope.needs_project() != project.is_some() {
        return Err(ApiError::unprocessable(
            "invalid_project",
            if scope.needs_project() {
                "Choose the project this is for."
            } else {
                "A plugin for everywhere takes no project."
            },
        ));
    }
    if let Some(sha) = accept {
        if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(ApiError::unprocessable(
                "invalid_command",
                "That is not the command that was shown.",
            ));
        }
    }
    let env = account_env(state, account)?;
    let out = run(
        &change_argv(&change, plugin, scope, accept),
        &env,
        project,
        CHANGE_TIMEOUT,
    )
    .await?;
    state.plugin_catalogs.forget();
    let result = out.result().unwrap_or(Value::Null);
    if !out.ok {
        if let Some((command, sha)) = shown_command(&result) {
            return Err(ApiError::conflict(
                "confirm_command",
                "The marketplace runs a command to install this plugin. Read it, and run it only \
                 if you trust it.",
            )
            .with("command", json!(command))
            .with("sha256", json!(sha)));
        }
        return Err(failed(&out));
    }
    if extension && change == Change::Uninstall {
        extensions::after_uninstall(state, account, plugin).await;
    }
    Ok(json!({ "ok": true, "result": sanitize_result(&result) }))
}

/// A result line without anything that could be a secret or a long dump.
fn sanitize_result(v: &Value) -> Value {
    let Some(obj) = v.as_object() else {
        return Value::Null;
    };
    let mut out = serde_json::Map::new();
    for k in [
        "message",
        "plugin",
        "pluginId",
        "scope",
        "version",
        "restartRequired",
    ] {
        if let Some(x) = obj.get(k) {
            if x.is_string() || x.is_boolean() || x.is_number() {
                out.insert(k.to_string(), x.clone());
            }
        }
    }
    Value::Object(out)
}

/// Adds a marketplace (for this person, everywhere).
pub async fn add_marketplace(
    state: &AppState,
    source: &str,
    account: Option<&str>,
) -> ApiResult<Value> {
    let source = check_source(source)?;
    let env = account_env(state, account)?;
    let out = run(
        &[
            "plugin".into(),
            "marketplace".into(),
            "add".into(),
            source,
            "--scope".into(),
            "user".into(),
            "--json".into(),
        ],
        &env,
        None,
        CHANGE_TIMEOUT,
    )
    .await?;
    state.plugin_catalogs.forget();
    if !out.ok {
        return Err(failed(&out));
    }
    Ok(json!({ "ok": true, "result": sanitize_result(&out.result().unwrap_or(Value::Null)) }))
}

/// Removes a marketplace from every scope that declares it.
pub async fn remove_marketplace(
    state: &AppState,
    name: &str,
    account: Option<&str>,
) -> ApiResult<Value> {
    if !valid_marketplace_name(name) {
        return Err(ApiError::unprocessable(
            "invalid_marketplace",
            "That is not a marketplace's name.",
        ));
    }
    if name == crate::claude::hooks::MARKETPLACE {
        return Err(ApiError::conflict(
            "plugin_is_ours",
            "Mother Claude's own marketplace goes with its plugin, in Sessions started elsewhere.",
        ));
    }
    if name == extensions::MARKETPLACE {
        return Err(ApiError::conflict(
            "plugin_is_ours",
            "The desktop extensions you added are in it: it goes with the last of them.",
        ));
    }
    let env = account_env(state, account)?;
    let out = run(
        &args(&["plugin", "marketplace", "remove", name, "--json"]),
        &env,
        None,
        CHANGE_TIMEOUT,
    )
    .await?;
    state.plugin_catalogs.forget();
    if !out.ok {
        return Err(failed(&out));
    }
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests;
