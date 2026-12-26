//! Desktop extensions (docs/PLUGINS.md "Desktop extensions"): programs made
//! for the Claude app, `.mcpb` files. Each is an MCP server that runs on this
//! computer, so Claude Code can run it too — as a plugin. Mother Claude keeps
//! those plugins in a marketplace of its own, a folder in its data folder:
//!
//! ```text
//! <app data>/extensions/.claude-plugin/marketplace.json
//! <app data>/extensions/extensions.json                  (what is known of each)
//! <app data>/extensions/plugins/<name>/.claude-plugin/plugin.json
//! <app data>/extensions/plugins/<name>/bundle/…          (its files)
//! <app data>/extensions/reading/…                        (read, not added)
//! <app data>/extensions/before/<name>/…                  (while it is replaced)
//! ```
//!
//! Claude Code installs from there with `claude plugin marketplace add` and
//! `install`, as from any other, and runs them in place (CLI 2.1.358): one
//! copy serves every account, a change of settings needs no new install. A
//! secret goes to `claude plugin configure` on its standard input and is kept
//! by Claude Code, for each account; the file here only names it.
//!
//! The files go once no account has the plugin any more ([`after_uninstall`]).

pub mod files;
pub mod manifest;
pub mod source;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use self::manifest::{Answers, Folders, Manifest, System, BUNDLE, SERVER};
use super::connectors::{self, free_name, slug, Check};
use super::directory::Entry;
use super::{account_env, Call, Installed, Scope, CHANGE_TIMEOUT, READ_TIMEOUT};
use crate::claude::accounts::AccountEnv;
use crate::persist;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Mother Claude's own marketplace, for these.
pub const MARKETPLACE: &str = "mother-claude-extensions";

/// What is kept about one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Record {
    /// The plugin's name.
    pub name: String,
    /// Its own, in its manifest.
    pub called: String,
    pub title: String,
    pub version: String,
    /// The version its release was called, when it came from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// Anthropic's directory knows it as this.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    pub from: source::Origin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub added_at: i64,
    /// The settings that are no secrets, as the person gave them.
    pub settings: Map<String, Value>,
    /// The names of the secrets some account gave.
    pub secrets: BTreeSet<String>,
}

impl Record {
    fn plugin(&self) -> String {
        format!("{}@{MARKETPLACE}", self.name)
    }

    /// Whether it is the extension of this entry, or without one the same by
    /// its name and its maker.
    fn is(&self, entry: Option<&str>, called: &str, publisher: Option<&str>) -> bool {
        match (self.entry.as_deref(), entry) {
            (Some(a), Some(b)) => a == b,
            _ => self.called == called && self.publisher.as_deref() == publisher,
        }
    }
}

/// What the app keeps in memory for them.
#[derive(Debug, Default)]
pub struct Extensions {
    pub reads: source::Shelf,
    /// One change at a time.
    changing: tokio::sync::Mutex<()>,
    /// What an earlier run left behind was looked for.
    tidied: AtomicBool,
}

// ─────────────────────────────── the folder ───────────────────────────────

/// What the list names: the extensions, and entries this version cannot read
/// (a later one wrote them), kept as they are.
#[derive(Debug, Clone, Default, PartialEq)]
struct List {
    records: Vec<Record>,
    odd: Vec<Value>,
}

impl List {
    /// The same with `r` in it, in place of what had its name.
    fn with(&self, r: Record) -> Self {
        let mut new = self.clone();
        new.records.retain(|x| x.name != r.name);
        new.records.push(r);
        new.records.sort_by(|a, b| a.name.cmp(&b.name));
        new
    }

    fn without(&self, name: &str) -> Self {
        let mut new = self.clone();
        new.records.retain(|x| x.name != name);
        new
    }
}

/// The marketplace's folder.
#[derive(Debug, Clone)]
pub struct Place(PathBuf);

impl Place {
    pub fn of(state: &AppState) -> ApiResult<Self> {
        let data = state.auth.config_dir.as_deref();
        let data = data.ok_or_else(|| ApiError::internal("Mother Claude has no data folder."))?;
        let place = Self(data.join("extensions"));
        if !state.extensions.tidied.swap(true, Ordering::SeqCst) {
            place.tidy(&crate::server::auth::random_token("old_"));
        }
        Ok(place)
    }

    fn list(&self) -> PathBuf {
        self.0.join("extensions.json")
    }

    fn reading(&self) -> PathBuf {
        self.0.join("reading")
    }

    fn plugin(&self, name: &str) -> PathBuf {
        self.0.join("plugins").join(name)
    }

    fn bundle(&self, name: &str) -> PathBuf {
        self.plugin(name).join("bundle")
    }

    /// Where a version waits until it is clear that the new one stays.
    fn before(&self, name: &str) -> PathBuf {
        self.0.join("before").join(name)
    }

    /// The extensions here, to look at.
    pub fn records(&self) -> Vec<Record> {
        self.known().unwrap_or_default().records
    }

    /// What is here, to change it: `Err` when the list is there and cannot be
    /// read, since what it named would be lost with the next change.
    fn known(&self) -> Result<List, String> {
        let odd = |e: String| {
            format!(
                "{} could not be read ({e}). Nothing was changed.",
                self.list().display()
            )
        };
        let text = match std::fs::read(self.list()) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(List::default()),
            Err(e) => return Err(odd(e.to_string())),
        };
        let mut v: Value = serde_json::from_slice(&text).map_err(|e| odd(e.to_string()))?;
        let Value::Array(all) = v["extensions"].take() else {
            return Err(odd("it is no list".into()));
        };
        let mut list = List::default();
        for e in all {
            match serde_json::from_value::<Record>(e.clone()) {
                Ok(r) if super::name_like(&r.name, 120) => list.records.push(r),
                _ => list.odd.push(e),
            }
        }
        Ok(list)
    }

    /// Keep them, and tell the marketplace.
    fn keep(&self, list: &List) -> Result<(), String> {
        let plugins = list.records.iter().map(|r| {
            json!({
                "name": r.name,
                "source": format!("./plugins/{}", r.name),
                "description": format!("{} (a desktop extension)", r.title),
            })
        });
        let market = json!({
            "name": MARKETPLACE,
            "owner": { "name": "Mother Claude" },
            "metadata": { "description": "Desktop extensions added in Mother Claude" },
            "plugins": plugins.collect::<Vec<Value>>(),
        });
        let mut all: Vec<Value> = list.records.iter().map(|r| json!(r)).collect();
        all.extend(list.odd.iter().cloned());
        let write = |path: PathBuf, v: &Value| {
            persist::write_json_private(&path, v)
                .map_err(|e| format!("{} could not be written: {e}", path.display()))
        };
        write(self.list(), &json!({ "extensions": all }))?;
        write(self.0.join(".claude-plugin/marketplace.json"), &market)
    }

    /// After a start: put back a version whose replacement was not finished,
    /// and clear away what an earlier run read and never added, and the files
    /// of extensions that went while they were in use. Moved aside at once, so
    /// nothing new is ever in the way, and deleted behind that. Without a list
    /// that can be read whole nobody knows what may go: it all stays.
    fn tidy(&self, aside: &str) {
        let inside = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten();
        let mut goes = vec![self.reading()];
        for e in inside(self.0.join("before")) {
            match self.put_back(&e.file_name().to_string_lossy()) {
                Ok(()) => goes.push(e.path()),
                Err(why) => tracing::warn!(why, "an extension's earlier version is put back later"),
            }
        }
        if let Ok(list) = self.known() {
            let whole = list.odd.is_empty() && self.list().exists();
            let mine = |name: &str| list.records.iter().any(|r| r.name == name);
            let there = inside(self.0.join("plugins")).filter(|_| whole);
            goes.extend(
                there
                    .filter(|e| !mine(&e.file_name().to_string_lossy()))
                    .map(|e| e.path()),
            );
        }
        // What an earlier clearing did not finish.
        let left = inside(self.0.clone());
        goes.extend(
            left.filter(|e| e.file_name().to_string_lossy().starts_with("old_"))
                .map(|e| e.path()),
        );
        goes.retain(|p| p.exists());
        self.clear(aside, goes);
    }

    /// Delete these behind what goes on, moved out of the way first.
    fn clear(&self, aside: &str, goes: Vec<PathBuf>) {
        let old = self.0.join(aside);
        if goes.is_empty() || std::fs::create_dir_all(&old).is_err() {
            return;
        }
        for (i, p) in goes.iter().enumerate() {
            let _ = std::fs::rename(p, old.join(i.to_string()));
        }
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(old);
        });
    }

    fn plugin_json(&self, name: &str) -> PathBuf {
        self.plugin(name).join(".claude-plugin").join("plugin.json")
    }

    /// Its `plugin.json` as it is, to put back.
    fn said(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.plugin_json(name)).ok()
    }

    fn say_again(&self, name: &str, said: Option<Vec<u8>>) {
        if let Some(bytes) = said {
            let _ = persist::write_private(&self.plugin_json(name), &bytes);
        }
    }

    fn write_plugin(&self, name: &str, plugin: &Value) -> Result<(), String> {
        let to = self.plugin_json(name);
        persist::write_json_private(&to, plugin)
            .map_err(|e| format!("{} could not be written: {e}", to.display()))
    }

    /// The version that waits, back in its place, when what is there is not
    /// whole (its `plugin.json` is written last): an update was cut short, or
    /// could not be undone. `Err`: not now; it goes on waiting.
    fn put_back(&self, name: &str) -> Result<(), String> {
        let (to, before) = (self.plugin(name), self.before(name));
        if !before.exists() || self.plugin_json(name).is_file() {
            return Ok(());
        }
        let _ = std::fs::remove_dir_all(&to);
        rename(&before, &to).map_err(in_use)
    }

    /// Put the files that were read in their place; what was there waits in
    /// [`Self::before`].
    fn put(&self, name: &str, read: &source::Read) -> Result<(), String> {
        let (to, before) = (self.plugin(name), self.before(name));
        self.put_back(name)?;
        let _ = std::fs::remove_dir_all(&before);
        let had = to.exists();
        if had {
            let there = before.parent().map(std::fs::create_dir_all).transpose();
            there.and_then(|_| rename(&to, &before)).map_err(in_use)?;
        }
        let placed = std::fs::create_dir_all(&to)
            .and_then(|_| rename(&read.folder.bundle(), &to.join("bundle")));
        placed.map_err(|e| {
            self.take_back(name, read);
            format!("Its files could not be put in place: {e}")
        })
    }

    /// Undo [`Self::put`]: what was read can be added again, what was there is
    /// there again. Should that fail, it still waits: it is put back when it
    /// is needed next, or at the next start.
    fn take_back(&self, name: &str, read: &source::Read) {
        let to = self.plugin(name);
        // First of all it is no plugin any more, however far the rest gets.
        let _ = std::fs::remove_file(self.plugin_json(name));
        let _ = rename(&to.join("bundle"), &read.folder.bundle());
        if to.exists() && rename(&to, &read.folder.failed()).is_err() {
            let _ = std::fs::remove_dir_all(&to);
        }
        if let Err(why) = self.put_back(name) {
            tracing::warn!(why, "an extension's earlier version is put back later");
        }
    }
}

fn in_use(e: std::io::Error) -> String {
    format!("Its files here are in use ({e}). End the sessions that use it, then try again.")
}

/// Move a folder. Windows refuses while a scanner still looks at files that
/// were just written: tried again for a moment.
fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    /// Windows: another program has a file in it open.
    const SHARING_VIOLATION: i32 = 32;
    let mut left = if cfg!(windows) { 20 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            Err(e)
                if left > 0
                    && (e.kind() == std::io::ErrorKind::PermissionDenied
                        || e.raw_os_error() == Some(SHARING_VIOLATION)) =>
            {
                left -= 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            other => return other,
        }
    }
}

/// The one here that `entry` (or its own name) is, when there is one.
fn record_for(state: &AppState, entry: Option<&str>, m: &Manifest) -> ApiResult<Option<Record>> {
    let records = Place::of(state)?.records();
    let mine = |r: &Record| r.is(entry, &m.name, m.publisher.as_deref());
    Ok(records.into_iter().find(mine))
}

/// The one here of this entry of the directory: `{name, version}`.
pub fn here(state: &AppState, entry: &str) -> Option<Value> {
    let records = Place::of(state).ok()?.records();
    let r = records.iter().find(|r| r.entry.as_deref() == Some(entry))?;
    Some(json!({ "name": r.name, "version": r.version }))
}

/// What the page shows of an installed plugin that is an extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct About {
    pub title: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// The version the directory lists, when that is a later one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newer: Option<String>,
}

pub fn about(records: &[Record], known: &[Entry], plugin: &str) -> Option<About> {
    let r = records.iter().find(|r| r.plugin() == plugin)?;
    let listed = known
        .iter()
        .find(|e| Some(&e.id) == r.entry.as_ref())
        .and_then(Entry::extension)
        .map(|e| e.version.clone())
        // (A release may be called later than what its manifest says.)
        .filter(|v| manifest::is_later(v, &r.version))
        .filter(|v| {
            let release = r.release.as_deref();
            release.is_none_or(|r| manifest::is_later(v, r) && r != v)
        });
    Some(About {
        title: r.title.clone(),
        version: r.version.clone(),
        publisher: r.publisher.clone(),
        entry: r.entry.clone(),
        newer: listed,
    })
}

// ─────────────────────────────── Claude Code's side ───────────────────────────────

/// The plugins of this marketplace an account has.
async fn installed(env: &AccountEnv) -> ApiResult<Vec<Installed>> {
    let out = Call::new(
        &super::args(&["plugin", "list", "--json"]),
        env,
        READ_TIMEOUT,
    )
    .run()
    .await?;
    if !out.ok {
        return Err(super::failed(&out));
    }
    let v: Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
    // (Another shape than the two known ones says nothing of what is there.)
    if !v.is_array() && !v["installed"].is_array() {
        return Err(ApiError::unprocessable(
            "plugin_cli_unreadable",
            "Claude Code's list of plugins could not be read.",
        ));
    }
    let ours = |p: &Installed| p.marketplace.as_deref() == Some(MARKETPLACE);
    Ok(super::parse_installed(&v)
        .into_iter()
        .filter(ours)
        .collect())
}

/// The folder a plugin is on for, the first place an account has it in: Claude
/// Code knows one of a project only there (verified on CLI 2.1.358).
fn folder_of(spots: &[Spot]) -> Option<&Path> {
    let everywhere = spots.iter().any(|s| s.scope == Scope::User);
    let first = spots.iter().find(|_| !everywhere)?;
    first.project.as_deref()
}

/// The secrets of `m` an account's Claude Code has for `plugin`, asked in
/// `folder`.
async fn secrets_there(
    env: &AccountEnv,
    plugin: &str,
    m: &Manifest,
    folder: Option<&Path>,
) -> ApiResult<BTreeSet<String>> {
    if !m.settings.iter().any(|s| s.secret) {
        return Ok(BTreeSet::new());
    }
    let argv = super::args(&["plugin", "configure", plugin, "--json"]);
    let out = Call {
        cwd: folder,
        ..Call::new(&argv, env, READ_TIMEOUT)
    }
    .run()
    .await?;
    let v: Value = serde_json::from_str(out.stdout.trim()).unwrap_or_default();
    let set: BTreeSet<&str> = v
        .get("configured")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let keys = m.settings.iter().filter(|s| s.secret).map(|s| &s.key);
    Ok(keys
        .filter(|k| set.contains(manifest::option_name(k).as_str()))
        .cloned()
        .collect())
}

/// Hand Claude Code the secrets given now, on its standard input.
async fn give_secrets(
    env: &AccountEnv,
    plugin: &str,
    a: &Answers,
    folder: Option<&Path>,
) -> ApiResult<()> {
    if a.secrets.is_empty() {
        return Ok(());
    }
    let values: Map<String, Value> = a
        .secrets
        .iter()
        .map(|(k, v)| (manifest::option_name(k), json!(v)))
        .collect();
    let input = Value::Object(values).to_string();
    let argv = super::args(&["plugin", "configure", plugin, "--values-stdin", "--json"]);
    let out = Call {
        input: Some(&input),
        cwd: folder,
        ..Call::new(&argv, env, READ_TIMEOUT)
    }
    .run()
    .await?;
    if out.ok {
        return Ok(());
    }
    // Its words, never what it was given.
    let mut why = out.message();
    for secret in a.secrets.values() {
        why = why.replace(secret.as_str(), "…");
    }
    Err(ApiError::unprocessable("plugin_cli_failed", why))
}

/// How it starts, asked of Claude Code; nothing when it cannot say.
async fn starts(
    state: &AppState,
    name: &str,
    project: Option<&Path>,
    account: Option<&str>,
) -> Option<Check> {
    let server = format!("plugin:{name}:{SERVER}");
    connectors::check(state, &server, project, account)
        .await
        .ok()
}

// ─────────────────────────────── adding ───────────────────────────────

/// An extension to add, or to replace with what was read.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Install {
    /// What was read …
    pub read: Option<String>,
    /// … or one whose files are here (another account has it).
    pub name: Option<String>,
    pub settings: Map<String, Value>,
    /// Where it goes; none: where this account has it (an update), else
    /// everywhere.
    pub scope: Option<Scope>,
    pub project: Option<String>,
    pub account: Option<String>,
}

/// One place an account has a plugin, or gets it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Spot {
    scope: Scope,
    project: Option<PathBuf>,
    /// It is not there yet.
    new: bool,
}

/// Where an account has `plugin`. `Err`: only in projects whose folders are
/// not there now (a disk that is not connected).
fn spots_of(plugin: &str, there: &[Installed]) -> Result<Vec<Spot>, String> {
    let mine: Vec<&Installed> = there.iter().filter(|p| p.id == plugin).collect();
    let spots: Vec<Spot> = mine
        .iter()
        .filter_map(|p| {
            let project = p.project.as_deref().map(PathBuf::from);
            let scope = match p.scope.as_str() {
                "user" => Scope::User,
                "local" => Scope::Local,
                _ => return None,
            };
            let gone = project.as_ref().is_some_and(|d| !d.is_dir());
            (!gone && scope.needs_project() == project.is_some()).then_some(Spot {
                scope,
                project,
                new: false,
            })
        })
        .collect();
    match (mine.first(), spots.is_empty()) {
        (Some(p), true) => Err(format!(
            "The project it is on for is not there now: {}.",
            p.project.as_deref().unwrap_or("another place")
        )),
        _ => Ok(spots),
    }
}

/// Where `plugin` goes. `asked`: where the person said; without that, where
/// the account has it, else everywhere.
fn spots(
    plugin: &str,
    there: &[Installed],
    asked: Option<(Scope, Option<PathBuf>)>,
) -> Result<Vec<Spot>, String> {
    let Some((scope, project)) = asked else {
        let mut spots = spots_of(plugin, there)?;
        if spots.is_empty() {
            spots.push(Spot {
                scope: Scope::User,
                project: None,
                new: true,
            });
        }
        return Ok(spots);
    };
    let new = !spots_of(plugin, there).unwrap_or_default().iter().any(|s| {
        s.scope == scope
            && match (&s.project, &project) {
                (Some(a), Some(b)) => super::same_folder(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    });
    Ok(vec![Spot {
        scope,
        project,
        new,
    }])
}

fn bad(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_extension", why)
}

/// The scopes one can be for: a project's shared settings would name a
/// folder nobody else has.
fn check_scope(scope: Scope) -> ApiResult<()> {
    if scope == Scope::Project {
        return Err(bad(
            "An extension's files are on this computer only: add it everywhere, or to a project \
             only for you.",
        ));
    }
    Ok(())
}

/// Python under the name it has here: Windows calls it `python` (its
/// `python3` only opens the Store), a Mac has `python3` alone.
fn as_it_is_called(command: &str, found: &dyn Fn(&str) -> bool) -> String {
    let other = match command {
        "python" => "python3",
        "python3" => "python",
        _ => return command.to_string(),
    };
    if !found(command) && found(other) {
        return other.to_string();
    }
    command.to_string()
}

/// Whether one of these programs is here, where programs are looked for.
/// (Windows has a `python3` of its own that only opens the Store.)
fn on_path(programs: &[&str]) -> bool {
    crate::machines::resources::programs::on_path(programs, &crate::proc::path())
        .iter()
        .any(|p| !p.to_string_lossy().contains("WindowsApps"))
}

/// The person's folders, where this computer has them (Windows may have moved
/// them into OneDrive).
fn folders() -> Folders {
    let home = crate::claude::user_home_dir().unwrap_or_default();
    let mut f = Folders::below(&home);
    if let Some(dirs) = directories::UserDirs::new() {
        for (at, is) in [
            (&mut f.desktop, dirs.desktop_dir()),
            (&mut f.documents, dirs.document_dir()),
            (&mut f.downloads, dirs.download_dir()),
        ] {
            if let Some(is) = is {
                *at = is.to_string_lossy().into_owned();
            }
        }
    }
    f
}

/// The `plugin.json` it gets, with the settings in it.
fn plugin_of(m: &Manifest, name: &str, a: &Answers, bundle: &Path) -> Result<Value, String> {
    let has = |p: &str| bundle.join(p).exists();
    let mut line = m.line(a, &folders(), System::here(), &has)?;
    line.command = as_it_is_called(&line.command, &|p| on_path(&[p]));
    if let Some(own) = line.command.strip_prefix(BUNDLE) {
        files::may_run(&bundle.join(own.trim_start_matches('/')));
    }
    Ok(m.plugin(name, &line, a))
}

/// Everything of one change that is decided before anything is written.
struct Planned {
    name: String,
    manifest: Manifest,
    answers: Answers,
    record: Record,
}

fn plan(
    m: Manifest,
    name: String,
    before: Option<&Record>,
    given: &Map<String, Value>,
    had: &BTreeSet<String>,
) -> Result<Planned, String> {
    let mut answers = manifest::answers(&m.settings, given, had)?;
    // Another account's secrets stay named in the one file all of them use.
    let secret = |k: &String| m.settings.iter().any(|s| s.secret && s.key == *k);
    let theirs = before.map(|b| b.secrets.clone()).unwrap_or_default();
    answers.kept.extend(theirs.into_iter().filter(secret));
    let plain = m.settings.iter().filter(|s| !s.secret);
    let settings = plain
        .filter_map(|s| {
            let v = given.get(&s.key)?;
            answers
                .plain
                .get(&s.key)
                .map(|_| (s.key.clone(), v.clone()))
        })
        .collect();
    let record = Record {
        name: name.clone(),
        called: m.name.clone(),
        title: m.title.clone(),
        version: m.version.clone(),
        publisher: m.publisher.clone(),
        settings,
        secrets: answers.kept.clone(),
        ..before.cloned().unwrap_or_default()
    };
    Ok(Planned {
        name,
        manifest: m,
        answers,
        record,
    })
}

/// Names that are something else: what our own plugins are called in the
/// sessions we run, and what our routes have in a name's place.
const TAKEN: [&str; 4] = ["mother-claude", "session", "read", "file"];

/// Its name among the plugins: short and plain, a folder's on every system,
/// and nobody else's.
fn new_name(m: &Manifest, list: &List) -> String {
    let own = m.name.rsplit('/').next().unwrap_or(&m.name);
    let base = match slug(own).as_str() {
        "" => "extension".to_string(),
        s => s.to_string(),
    };
    let odd = |n: &str| list.odd.iter().any(|v| v["name"] == n);
    free_name(&base, |n| {
        TAKEN.contains(&n)
            || crate::claude::paths::portable_name(n) != n
            || list.records.iter().any(|r| r.name == n)
            || odd(n)
    })
}

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(bad)
}

/// Add an extension, or put a newer version in its place: `{plugin, name,
/// title, version, check}`.
pub async fn install(state: &AppState, body: Install) -> ApiResult<Value> {
    let ex = &state.extensions;
    let _one = ex.changing.lock().await;
    let place = Place::of(state)?;
    let asked = match body.scope {
        Some(scope) => {
            check_scope(scope)?;
            let project = connectors::place(state, scope, body.project.as_deref())?;
            Some((scope, project))
        }
        None => None,
    };
    let account = body.account.as_deref();
    let env = account_env(state, account)?;
    let list = place.known().map_err(bad)?;

    let read = body
        .read
        .as_deref()
        .map(|id| ex.reads.get(id))
        .transpose()?;
    let (before, m) = match (&read, &body.name) {
        (Some(r), _) => {
            let m = r.manifest.clone();
            if let Some(why) = manifest::not_for(&m.platforms, System::here()) {
                return Err(bad(why));
            }
            let mine = |x: &&Record| x.is(r.entry.as_deref(), &m.name, m.publisher.as_deref());
            (list.records.iter().find(mine).cloned(), m)
        }
        (None, Some(name)) => {
            heal(&place, name).await?;
            let (r, m) = kept(&place, name).await?;
            (Some(r), m)
        }
        (None, None) => return Err(bad("Say which extension.")),
    };
    let name = match &before {
        Some(b) => b.name.clone(),
        None => new_name(&m, &list),
    };
    let plugin = format!("{name}@{MARKETPLACE}");
    let there = installed(&env).await?;
    let spots = spots(&plugin, &there, asked).map_err(bad)?;
    let had = match spots_of(&plugin, &there).unwrap_or_default() {
        now if now.is_empty() => BTreeSet::new(),
        now => secrets_there(&env, &plugin, &m, folder_of(&now)).await?,
    };
    let mut planned = plan(m, name, before.as_ref(), &body.settings, &had).map_err(bad)?;
    if let Some(r) = &read {
        planned.record.entry = r.entry.clone().or(planned.record.entry);
        planned.record.from = r.from;
        planned.record.repository = r.repository.clone();
        planned.record.release = r.release.clone();
        planned.record.sha256 = r.sha256.clone();
    }
    planned.record.added_at = crate::claude::registry::now_ms();

    // Its files, then what Claude Code is told of them.
    let (place_, read_, list_) = (place.clone(), read.clone(), list.clone());
    let (planned, said) = blocking(move || {
        let name = &planned.name;
        let said = place_.said(name);
        if let Some(r) = &read_ {
            place_.put(name, r)?;
        }
        let bundle = place_.bundle(name);
        let written = plugin_of(&planned.manifest, name, &planned.answers, &bundle)
            .and_then(|p| place_.write_plugin(name, &p))
            .and_then(|_| place_.keep(&list_.with(planned.record.clone())));
        if let Err(why) = written {
            undo(&place_, name, read_.as_deref(), said, &list_);
            return Err(why);
        }
        Ok((planned, said))
    })
    .await?;

    let mut told = tell(&place, &env, &plugin, &spots).await;
    if told.is_ok() {
        let folder = folder_of(&spots);
        told = give_secrets(&env, &plugin, &planned.answers, folder).await;
    }
    if let Err(e) = told {
        // Nothing of it stays half done: it can be tried again as it was.
        for s in spots.iter().filter(|s| s.new) {
            let _ = plugin_run("uninstall", &plugin, s, &env).await;
        }
        if there.is_empty() {
            forget_marketplace(&env).await;
        }
        let (place, name) = (place.clone(), planned.name.clone());
        blocking(move || {
            undo(&place, &name, read.as_deref(), said, &list);
            Ok(())
        })
        .await?;
        return Err(e);
    }
    let (place_, name) = (place.clone(), planned.name.clone());
    blocking(move || {
        let aside = crate::server::auth::random_token("old_");
        let before = place_.before(&name);
        place_.clear(
            &aside,
            before.exists().then_some(before).into_iter().collect(),
        );
        Ok(())
    })
    .await?;
    state.plugin_catalogs.forget();
    if let Some(r) = &read {
        ex.reads.drop_read(&r.id);
    }
    let check = starts(state, &planned.name, folder_of(&spots), account).await;
    Ok(json!({
        "plugin": plugin,
        "name": planned.name,
        "title": planned.record.title,
        "version": planned.record.version,
        "check": check,
    }))
}

/// Everything as it was before a change that could not be made.
fn undo(
    place: &Place,
    name: &str,
    read: Option<&source::Read>,
    said: Option<Vec<u8>>,
    list: &List,
) {
    match read {
        Some(r) => place.take_back(name, r),
        None => place.say_again(name, said),
    }
    if let Err(e) = place.keep(list) {
        tracing::warn!(error = %e, "the list of extensions could not be put back");
    }
}

/// An account without one of ours needs no marketplace of ours.
async fn forget_marketplace(env: &AccountEnv) {
    let argv = super::args(&["plugin", "marketplace", "remove", MARKETPLACE, "--json"]);
    let _ = Call::new(&argv, env, CHANGE_TIMEOUT).run().await;
}

/// Claude Code's part of it: the marketplace, and the plugin from it.
async fn tell(place: &Place, env: &AccountEnv, plugin: &str, spots: &[Spot]) -> ApiResult<()> {
    let folder = place.0.to_string_lossy().into_owned();
    let market = [
        "plugin",
        "marketplace",
        "add",
        &folder,
        "--scope",
        "user",
        "--json",
    ];
    let argv = super::args(&market);
    let out = Call::new(&argv, env, CHANGE_TIMEOUT).run().await?;
    if !out.ok {
        return Err(super::failed(&out));
    }
    for s in spots {
        let verb = if s.new { "install" } else { "update" };
        plugin_run(verb, plugin, s, env).await?;
    }
    Ok(())
}

/// `claude plugin <verb>` of one of ours, in one place.
async fn plugin_run(verb: &str, plugin: &str, at: &Spot, env: &AccountEnv) -> ApiResult<()> {
    let scope = at.scope.as_str();
    let argv = super::args(&["plugin", verb, plugin, "--scope", scope, "--json"]);
    let out = Call {
        cwd: at.project.as_deref(),
        ..Call::new(&argv, env, CHANGE_TIMEOUT)
    }
    .run()
    .await?;
    match out.ok {
        true => Ok(()),
        false => Err(super::failed(&out)),
    }
}

/// One whose files are here, and what they say.
async fn kept(place: &Place, name: &str) -> ApiResult<(Record, Manifest)> {
    let gone = || {
        ApiError::not_found(
            "extension_not_found",
            "There is no such extension here any more.",
        )
    };
    let record = place.records().into_iter().find(|r| r.name == name);
    let record = record.ok_or_else(gone)?;
    let folder = place.bundle(name);
    let m = blocking(move || files::manifest(&folder)).await?;
    Ok((record, m))
}

/// A version that could not be put back when its update failed: now, perhaps.
/// Only for who holds [`Extensions::changing`]: in the middle of a change the
/// new version is not whole yet either.
async fn heal(place: &Place, name: &str) -> ApiResult<()> {
    let (place, name) = (place.clone(), name.to_string());
    blocking(move || place.put_back(&name)).await
}

// ─────────────────────────────── its settings ───────────────────────────────

/// Its settings: what it asks for, what it has. A secret is only said to be
/// there. `again`: the program it needs is looked for now.
pub async fn settings(
    state: &AppState,
    name: &str,
    account: Option<&str>,
    again: bool,
) -> ApiResult<Value> {
    let place = Place::of(state)?;
    if let Ok(_one) = state.extensions.changing.try_lock() {
        let _ = heal(&place, name).await;
    }
    let (record, m) = kept(&place, name).await?;
    if again {
        source::look_again(state, &m).await;
    }
    let env = account_env(state, account)?;
    let plugin = record.plugin();
    let there = installed(&env).await?;
    let here = there.iter().any(|p| p.id == plugin);
    let spots = spots_of(&plugin, &there).unwrap_or_default();
    let set = match spots.is_empty() {
        true => BTreeSet::new(),
        false => secrets_there(&env, &plugin, &m, folder_of(&spots)).await?,
    };
    Ok(json!({
        "name": record.name,
        "title": record.title,
        "version": record.version,
        "publisher": record.publisher,
        "description": m.description,
        "line": m.started_as(System::here()),
        "tools": m.tools,
        "settings": m.settings,
        "values": record.settings,
        "secrets": set,
        "need": source::need(state, &m).await,
        "installed": here,
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Change {
    pub settings: Map<String, Value>,
    pub account: Option<String>,
}

/// Change its settings, for every account that has it (a secret: for this
/// one): `{check}`. When Claude Code does not take a secret, all of it stays
/// as it was.
pub async fn change(state: &AppState, name: &str, body: Change) -> ApiResult<Value> {
    let _one = state.extensions.changing.lock().await;
    let place = Place::of(state)?;
    let account = body.account.as_deref();
    let env = account_env(state, account)?;
    let list = place.known().map_err(bad)?;
    heal(&place, name).await?;
    let (record, m) = kept(&place, name).await?;
    let plugin = record.plugin();
    let spots = spots_of(&plugin, &installed(&env).await?).map_err(bad)?;
    if spots.is_empty() {
        return Err(bad("This account does not have it."));
    }
    let folder = folder_of(&spots);
    let had = secrets_there(&env, &plugin, &m, folder).await?;
    let planned = plan(m, record.name.clone(), Some(&record), &body.settings, &had);
    let planned = planned.map_err(bad)?;
    let (place_, list_) = (place.clone(), list.clone());
    let (planned, said) = blocking(move || {
        let name = &planned.name;
        let said = place_.said(name);
        let bundle = place_.bundle(name);
        let written = plugin_of(&planned.manifest, name, &planned.answers, &bundle)
            .and_then(|p| place_.write_plugin(name, &p))
            .and_then(|_| place_.keep(&list_.with(planned.record.clone())));
        if let Err(why) = written {
            undo(&place_, name, None, said, &list_);
            return Err(why);
        }
        Ok((planned, said))
    })
    .await?;
    if let Err(e) = give_secrets(&env, &plugin, &planned.answers, folder).await {
        blocking(move || {
            undo(&place, &planned.name, None, said, &list);
            Ok(())
        })
        .await?;
        return Err(e);
    }
    let check = starts(state, &planned.name, folder, account).await;
    Ok(json!({ "ok": true, "check": check }))
}

// ─────────────────────────────── taking away ───────────────────────────────

/// After an account's `plugin` was uninstalled: its files go when no account
/// has it any more, and the marketplace from an account that has none of it.
/// When one account cannot be asked, everything stays.
pub async fn after_uninstall(state: &AppState, account: Option<&str>, plugin: &str) {
    let _one = state.extensions.changing.lock().await;
    let Ok(place) = Place::of(state) else { return };
    let mut used = false;
    for (id, _) in state.accounts.homes() {
        let there = match state.accounts.env(&id) {
            Ok(env) => installed(&env).await,
            Err(_) => return,
        };
        match there {
            Ok(all) => used |= all.iter().any(|p| p.id == plugin),
            Err(e) => {
                tracing::info!(error = %e.message, "an account's plugins could not be read");
                return;
            }
        }
    }
    let name = plugin.split('@').next().unwrap_or_default().to_string();
    let list = place.known();
    if let Ok(list) = list.map_err(|e| tracing::warn!(error = %e, "extensions")) {
        if !used && list.records.iter().any(|r| r.name == name) {
            let folder = place.clone();
            let cleared = blocking(move || {
                folder.keep(&list.without(&name))?;
                // One still in use on Windows goes at the next start.
                let aside = crate::server::auth::random_token("old_");
                folder.clear(&aside, vec![folder.plugin(&name)]);
                Ok(())
            })
            .await;
            if let Err(e) = cleared {
                tracing::warn!(error = %e.message, "an extension's files could not be cleared");
            }
        }
    }
    let Ok(env) = account_env(state, account) else {
        return;
    };
    if installed(&env).await.is_ok_and(|all| all.is_empty()) {
        forget_marketplace(&env).await;
    }
}

#[cfg(test)]
mod tests;
