//! Ready processes for the Claude API's new conversations
//! (docs/CLAUDE-API.md "Ready processes"): a Claude Code process started
//! ahead of a new conversation with the settings it will run with, so its
//! first message goes out at once instead of after Claude Code's start (the
//! Agent SDK's `prewarm()`; the host's `spare.*`).
//!
//! **When one is kept.** A request's settings are everything a
//! conversation's process starts with but its folder and title: its account,
//! model, system prompt, tools, thinking, effort, output format and
//! `max_tokens` ([`key`]). Once a request with the same settings comes a
//! second time to the same API server ([`WANTED`]: a client whose settings
//! change at each request gets none), one process with them is kept ready
//! for that server — at most [`limit`] for each server
//! (`MOTHER_CLAUDE_API_SPARES`, [`DEFAULT_LIMIT`] by default, `0` turns them
//! off); a new one puts out that server's one whose settings were asked for
//! longest ago.
//!
//! **Kept for a client folder.** A client folder named in [`KEEP_ENV`]
//! (`xiangqi-solver`: that folder and every folder inside it, whole parts
//! only) has one process of its own on each API server its requests come
//! to, apart from [`limit`]: started at its first request, with the
//! settings of its latest one; started again at once when a new
//! conversation takes it, and at the next look ([`Spares::sweep`]) after it
//! died, its host stopped or its server started again; never closed for
//! being idle. A request from inside the folder with other settings
//! replaces it: never two for one folder. What it keeps is saved in
//! [`KEEP_FILE`] (0600), so it is back as soon as its server starts again.
//!
//! **Who takes it.** A new conversation with those settings that begins on
//! that server (never a fork or a resume, which start from a transcript): it
//! gets the id the process was started with, and its process is the ready
//! one. A process the conversation could not use is let go and the
//! conversation starts as before. Each API server has a room of its own: one
//! server's clients never take, nor put out, another server's.
//!
//! **When it closes.** When nobody asked for its settings in [`IDLE`] (never
//! one kept for a client folder), when the host stops, when its account's
//! sign-in fails (none for that account until a turn works again) and when
//! its server stops.
//!
//! **Where it waits.** `<app data>/api-spares`, an empty folder of ours:
//! Claude Code moves to the conversation's folder when it takes it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::state::AppState;

/// The folder under the app data dir ready processes wait in.
pub const PARK_DIR: &str = "api-spares";
/// How many are kept at most when `MOTHER_CLAUDE_API_SPARES` does not say.
pub const DEFAULT_LIMIT: usize = 2;
/// The variable that sets how many are kept (`0`: none).
pub const LIMIT_ENV: &str = "MOTHER_CLAUDE_API_SPARES";
/// The variable naming the client folders that keep one ready of their own
/// (`xiangqi-solver`, several separated by commas).
pub const KEEP_ENV: &str = "MOTHER_CLAUDE_API_KEEP_READY";
/// What the client folders keep ready, beside [`PARK_DIR`] in the app data
/// dir.
pub const KEEP_FILE: &str = "api-keep-ready.json";
/// How many requests with the same settings before one is kept for them.
pub const WANTED: u32 = 2;
/// One whose settings nobody asked for in this long is closed.
pub const IDLE: Duration = Duration::from_secs(60 * 60);
/// A start that failed, or a ready process that died, is not tried again
/// for these settings for this long.
pub const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// How long a process may take to start (the host's own limit is 60 s).
const START_TIMEOUT: Duration = Duration::from_secs(90);
/// A process handed to a conversation that did not open in this long (its
/// request went away) is let go.
const TAKEN_FOR: Duration = Duration::from_secs(2 * 60);

/// What a new conversation's process starts with, for a ready one: the
/// conversation's options but its folder, title and resume (its account's
/// environment is added when it starts), for the API server asked.
pub struct Want {
    pub key: String,
    pub server: String,
    pub account: String,
    /// The folder of the client that asked (`store::Client::id`): whether
    /// these settings are kept for it ([`KEEP_ENV`]).
    pub client: String,
    pub options: Value,
}

impl Want {
    /// None when `account` is not one.
    pub fn new(
        state: &AppState,
        server: &str,
        account: &str,
        client: &str,
        options: Value,
    ) -> Option<Self> {
        Some(Self {
            key: key_for(state, server, account, &options)?,
            server: server.to_string(),
            account: account.to_string(),
            client: client.to_string(),
            options,
        })
    }
}

/// The settings a ready process is kept for, as one digest: the API server
/// it is kept for, the options, and the account as its registry has it —
/// its directory, and the SHA-256 of its token and of who signed in, so a
/// new token or sign-in changes it (its secret is read only when a process
/// starts).
pub fn key_for(state: &AppState, server: &str, account: &str, options: &Value) -> Option<String> {
    let a = state.accounts.get(account)?;
    Some(key(
        server,
        &json!({
            "id": a.id,
            "dir": a.dir,
            "token": a.token_sha256,
            "identity": a.identity_sha256,
        }),
        options,
    ))
}

fn key(server: &str, account: &Value, options: &Value) -> String {
    super::convert::digest(&json!({
        "server": server,
        "account": account,
        "options": options,
    }))
}

/// The client folders [`KEEP_ENV`] names, written as clients' folders are
/// ([`super::store::client_path`]): separated by commas or spaces, empty
/// ones left out.
pub fn folders_from(raw: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = raw
        .unwrap_or_default()
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|p| {
            p.split('/')
                .any(|part| !part.trim().trim_matches('.').is_empty())
        })
        .map(super::store::client_path)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Whether client folder `client` is `folder` or inside it, whole parts
/// only (`xiangqi-solver` holds `xiangqi-solver/pc/2026-12-20`, never
/// `xiangqi-solver-dev/pc`).
pub fn inside(client: &str, folder: &str) -> bool {
    client
        .strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What a client folder keeps ready on one API server: the settings of its
/// latest request there.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Slot {
    server: String,
    /// The client folder ([`KEEP_ENV`]).
    folder: String,
    account: String,
    options: Value,
    /// Their digest ([`key_for`]), once known in this run.
    #[serde(skip)]
    key: Option<String>,
}

impl Slot {
    fn want(&self, key: String) -> Want {
        Want {
            key,
            server: self.server.clone(),
            account: self.account.clone(),
            client: self.folder.clone(),
            options: self.options.clone(),
        }
    }
}

/// [`KEEP_FILE`].
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct KeepFile {
    kept: Vec<Slot>,
}

/// What [`KEEP_FILE`] keeps, read entry by entry: one that cannot be read
/// is left out.
fn load_kept(path: &Path) -> Vec<Slot> {
    let Some(file) = crate::persist::read_json::<Value>(path) else {
        return Vec::new();
    };
    let mut out: Vec<Slot> = Vec::new();
    for entry in file
        .get("kept")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Ok(slot) = serde_json::from_value::<Slot>(entry.clone()) else {
            continue;
        };
        let whole = !slot.server.is_empty()
            && !slot.folder.is_empty()
            && !slot.account.is_empty()
            && slot.options.is_object();
        if whole
            && !out
                .iter()
                .any(|s| s.server == slot.server && s.folder == slot.folder)
        {
            out.push(slot);
        }
    }
    out
}

#[derive(Debug)]
struct Parked {
    id: String,
    server: String,
    account: String,
}

#[derive(Debug)]
struct Starting {
    id: String,
    server: String,
    account: String,
}

#[derive(Debug, Clone, Copy)]
struct Wanted {
    times: u32,
    last: Instant,
}

#[derive(Debug, Default)]
struct Inner {
    /// Ready, by settings.
    parked: HashMap<String, Parked>,
    /// Starting, by settings.
    starting: HashMap<String, Starting>,
    /// Handed to a new conversation that has not opened yet: id → settings.
    taken: HashMap<String, (String, Instant)>,
    /// Settings asked for: how often, and when last.
    wanted: HashMap<String, Wanted>,
    /// Settings whose process could not start or died, and when.
    failed: HashMap<String, Instant>,
    /// Accounts whose sign-in failed: none for them until a turn works.
    held: HashSet<String>,
    /// Bumped when every process went (the host stopped): a start asked
    /// before is not kept.
    epoch: u64,
    /// The client folders that keep one ready of their own ([`KEEP_ENV`]).
    folders: Vec<String>,
    /// What they keep, per server (a folder no longer named counts for
    /// nothing, and is not saved again).
    kept: Vec<Slot>,
}

impl Inner {
    /// Whether `slot`'s folder is one that keeps one ready.
    fn counts(&self, slot: &Slot) -> bool {
        self.folders.contains(&slot.folder)
    }

    /// Whether these settings are kept for a client folder.
    fn pinned(&self, key: &str) -> bool {
        self.kept
            .iter()
            .any(|s| self.counts(s) && s.key.as_deref() == Some(key))
    }

    /// The folder keeping one ready that `client` is in (the deepest).
    fn folder_of(&self, client: &str) -> Option<String> {
        self.folders
            .iter()
            .filter(|f| inside(client, f))
            .max_by_key(|f| f.len())
            .cloned()
    }

    /// Whether one may start for `want` now: none is ready or starting for
    /// its settings, its account's sign-in did not fail, and they did not
    /// fail lately.
    fn may_start(&self, want: &Want, now: Instant) -> bool {
        !self.parked.contains_key(&want.key)
            && !self.starting.contains_key(&want.key)
            && !self.held.contains(&want.account)
            && !self
                .failed
                .get(&want.key)
                .is_some_and(|at| now.duration_since(*at) < RETRY_AFTER)
    }

    /// Starts one for `want` when it may: its id, and the epoch it starts
    /// in.
    fn begin(&mut self, want: &Want, now: Instant) -> Option<(String, u64)> {
        if !self.may_start(want, now) {
            return None;
        }
        let id = uuid::Uuid::new_v4().to_string();
        self.starting.insert(
            want.key.clone(),
            Starting {
                id: id.clone(),
                server: want.server.clone(),
                account: want.account.clone(),
            },
        );
        Some((id, self.epoch))
    }

    /// `folder`'s latest request on `want.server` had these settings: they
    /// are what it keeps now. The process of the ones it kept before goes,
    /// unless another folder keeps them too (one starting is let go when it
    /// is ready). Whether anything changed (to be saved), and the process to
    /// let go.
    fn keep_for(&mut self, folder: &str, want: &Want) -> (bool, Option<String>) {
        let at = self
            .kept
            .iter()
            .position(|s| s.server == want.server && s.folder == folder);
        if at.is_some_and(|i| self.kept[i].key.as_deref() == Some(want.key.as_str())) {
            return (false, None);
        }
        let before = at.and_then(|i| self.kept[i].key.clone());
        let slot = Slot {
            server: want.server.clone(),
            folder: folder.to_string(),
            account: want.account.clone(),
            options: want.options.clone(),
            key: Some(want.key.clone()),
        };
        match at {
            Some(i) => self.kept[i] = slot,
            None => self.kept.push(slot),
        }
        let put_out = before
            .filter(|k| *k != want.key && !self.pinned(k))
            .and_then(|k| {
                self.starting.remove(&k);
                self.parked.remove(&k).map(|p| p.id)
            });
        (true, put_out)
    }

    /// The ready ones whose settings nobody asked for in [`IDLE`], as of
    /// `now` (never one kept for a client folder).
    fn idle(&self, now: Instant) -> Vec<String> {
        self.parked
            .keys()
            .filter(|k| {
                !self.pinned(k)
                    && self
                        .wanted
                        .get(*k)
                        .is_none_or(|w| now.duration_since(w.last) >= IDLE)
            })
            .cloned()
            .collect()
    }

    /// What [`KEEP_FILE`] gets: the folders that count.
    fn to_save(&self) -> KeepFile {
        KeepFile {
            kept: self
                .kept
                .iter()
                .filter(|s| self.counts(s))
                .cloned()
                .collect(),
        }
    }
}

/// The ready processes and what decides them.
#[derive(Debug)]
pub struct Spares {
    /// Where they wait; none, none kept.
    park: Option<PathBuf>,
    /// [`KEEP_FILE`] (none without a data dir).
    keep_file: Option<PathBuf>,
    limit: AtomicUsize,
    inner: Mutex<Inner>,
    /// Held while [`KEEP_FILE`] is written, so the last write is the latest.
    saving: Mutex<()>,
}

impl Default for Spares {
    fn default() -> Self {
        Self::new(None)
    }
}

fn lock(m: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The limit `MOTHER_CLAUDE_API_SPARES` sets.
fn limit_from(raw: Option<&str>) -> usize {
    raw.and_then(|v| v.trim().parse::<usize>().ok())
        .map(|n| n.min(8))
        .unwrap_or(DEFAULT_LIMIT)
}

impl Spares {
    pub fn new(park: Option<PathBuf>) -> Self {
        let keep_file = park
            .as_deref()
            .and_then(Path::parent)
            .map(|d| d.join(KEEP_FILE));
        let kept = keep_file.as_deref().map(load_kept).unwrap_or_default();
        Self {
            park,
            keep_file,
            limit: AtomicUsize::new(limit_from(std::env::var(LIMIT_ENV).ok().as_deref())),
            inner: Mutex::new(Inner {
                folders: folders_from(std::env::var(KEEP_ENV).ok().as_deref()),
                kept,
                ..Inner::default()
            }),
            saving: Mutex::new(()),
        }
    }

    /// How many are kept at most for each API server (`0`: none).
    pub fn limit(&self) -> usize {
        if self.park.is_none() {
            return 0;
        }
        self.limit.load(Ordering::Relaxed)
    }

    pub fn set_limit(&self, limit: usize) {
        self.limit.store(limit, Ordering::Relaxed);
    }

    pub fn enabled(&self) -> bool {
        self.limit() > 0
    }

    /// The client folders that keep one ready of their own.
    pub fn kept_folders(&self) -> Vec<String> {
        lock(&self.inner).folders.clone()
    }

    /// Names the client folders that keep one ready of their own, as
    /// [`KEEP_ENV`] does.
    pub fn set_kept_folders(&self, folders: &[&str]) {
        lock(&self.inner).folders = folders_from(Some(&folders.join(",")));
    }

    /// Whether requests from client folder `client` keep one ready of their
    /// own.
    pub fn keeps(&self, client: &str) -> bool {
        self.park.is_some() && lock(&self.inner).folder_of(client).is_some()
    }

    /// The ready processes' ids (for tests and the status).
    pub fn parked_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = lock(&self.inner)
            .parked
            .values()
            .map(|p| p.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// The ready process for these settings, handed to a new conversation:
    /// its id, which the conversation takes. One kept for a client folder
    /// is started again by [`Spares::fill`].
    pub fn take(&self, key: &str) -> Option<String> {
        let mut inner = lock(&self.inner);
        let parked = inner.parked.remove(key)?;
        inner
            .taken
            .insert(parked.id.clone(), (key.to_string(), Instant::now()));
        Some(parked.id)
    }

    /// Whether conversation `id` opens in the ready process it was handed,
    /// with settings `key`; one handed with other settings is let go.
    pub fn opens(&self, state: &AppState, id: &str, key: &str) -> bool {
        let taken = lock(&self.inner).taken.remove(id);
        match taken {
            Some((k, _)) if k == key => true,
            Some(_) => {
                close(state, id.to_string());
                false
            }
            None => false,
        }
    }

    /// A conversation handed a ready process did not open: let it go.
    pub fn discard(&self, state: &AppState, id: &str) {
        if lock(&self.inner).taken.remove(id).is_some() {
            close(state, id.to_string());
        }
    }

    /// A request with these settings was answered: keep one ready for the
    /// next new conversation with them, when they were asked for before —
    /// or at once, and in place of what it kept before, for a client folder
    /// that keeps one of its own.
    pub fn wanted(&self, state: &AppState, want: Want) {
        let Some(park) = self.park.clone() else {
            return;
        };
        let now = Instant::now();
        let (start, put_out, changed) = {
            let mut inner = lock(&self.inner);
            let times = {
                let w = inner.wanted.entry(want.key.clone()).or_insert(Wanted {
                    times: 0,
                    last: now,
                });
                w.times = w.times.saturating_add(1);
                w.last = now;
                w.times
            };
            if let Some(folder) = inner.folder_of(&want.client) {
                let (changed, put_out) = inner.keep_for(&folder, &want);
                (inner.begin(&want, now), put_out, changed)
            } else {
                let limit = self.limit();
                if limit == 0 || times < WANTED || !inner.may_start(&want, now) {
                    return;
                }
                let mut put_out = None;
                // The ones kept for client folders count apart.
                let kept = inner
                    .parked
                    .iter()
                    .filter(|(k, p)| p.server == want.server && !inner.pinned(k))
                    .count()
                    + inner
                        .starting
                        .iter()
                        .filter(|(k, s)| s.server == want.server && !inner.pinned(k))
                        .count();
                if kept >= limit {
                    // This server's one whose settings were asked for longest
                    // ago goes; another server's are never touched.
                    let oldest = inner
                        .parked
                        .iter()
                        .filter(|(k, p)| p.server == want.server && !inner.pinned(k))
                        .min_by_key(|(k, _)| inner.wanted.get(*k).map(|w| w.last))
                        .map(|(k, _)| k.clone());
                    match oldest {
                        Some(k) => put_out = inner.parked.remove(&k).map(|p| p.id),
                        // All of them are starting.
                        None => return,
                    }
                }
                (inner.begin(&want, now), put_out, false)
            }
        };
        if let Some(old) = put_out {
            close(state, old);
        }
        if changed {
            self.save();
        }
        if let Some((id, epoch)) = start {
            self.launch(state, park, want, id, epoch);
        }
    }

    /// Starts the processes the client folders keep that have none — taken
    /// by a new conversation, died, gone with their host, or not started
    /// yet in this run — on the API servers that run, for accounts whose
    /// sign-in did not fail.
    pub fn fill(&self, state: &AppState) {
        let Some(park) = self.park.clone() else {
            return;
        };
        let slots: Vec<Slot> = {
            let inner = lock(&self.inner);
            inner
                .kept
                .iter()
                .filter(|s| inner.counts(s))
                .cloned()
                .collect()
        };
        if slots.is_empty() {
            return;
        }
        // Outside the lock: which servers run, and the settings' digest as
        // the account is now (a new token or sign-in changes it).
        let ready: Vec<(Slot, String)> = slots
            .into_iter()
            .filter(|s| {
                state
                    .bridge
                    .server(&s.server)
                    .is_some_and(|server| server.is_running())
            })
            .filter_map(|s| {
                let key = key_for(state, &s.server, &s.account, &s.options)?;
                Some((s, key))
            })
            .collect();
        let now = Instant::now();
        let mut put_out = Vec::new();
        let starts: Vec<(Want, String, u64)> = {
            let mut inner = lock(&self.inner);
            let mut out = Vec::new();
            for (slot, key) in ready {
                // Still what the folder keeps (a request may have changed it
                // meanwhile).
                let Some(i) = inner.kept.iter().position(|s| {
                    s.server == slot.server
                        && s.folder == slot.folder
                        && s.account == slot.account
                        && s.options == slot.options
                }) else {
                    continue;
                };
                let before = inner.kept[i].key.replace(key.clone());
                if let Some(old) = before.filter(|k| *k != key && !inner.pinned(k)) {
                    inner.starting.remove(&old);
                    put_out.extend(inner.parked.remove(&old).map(|p| p.id));
                }
                let want = slot.want(key);
                if let Some((id, epoch)) = inner.begin(&want, now) {
                    out.push((want, id, epoch));
                }
            }
            out
        };
        for id in put_out {
            close(state, id);
        }
        for (want, id, epoch) in starts {
            tracing::info!(
                server = %want.server,
                folder = %want.client,
                "starting the Claude Code kept ready for a client folder"
            );
            self.launch(state, park.clone(), want, id, epoch);
        }
    }

    /// An API server started: the processes its client folders keep come
    /// back, and the look that keeps them runs.
    pub fn restore(&self, state: &AppState) {
        let any = {
            let inner = lock(&self.inner);
            inner.kept.iter().any(|s| inner.counts(s))
        };
        if any {
            super::sweep::ensure(state);
            self.fill(state);
        }
    }

    /// Starts a ready process for `want` under `id` (already noted as
    /// starting in `epoch`), and keeps it once it is ready.
    fn launch(&self, state: &AppState, park: PathBuf, want: Want, id: String, epoch: u64) {
        let state = state.clone();
        tokio::spawn(async move {
            let result = match (make_park(&park), state.accounts.env(&want.account)) {
                (Ok(()), Ok(env)) => state
                    .bridge
                    .host
                    .call(
                        &state,
                        "spare.prewarm",
                        json!({
                            "sessionId": id,
                            "options": super::routes::with_env(want.options, &env),
                            "parkDir": park.to_string_lossy(),
                        }),
                        START_TIMEOUT,
                    )
                    .await
                    .map_err(|e| e.to_string()),
                (Err(e), _) => Err(format!("{}: {e}", park.display())),
                (_, Err(e)) => Err(e.to_string()),
            };
            let spares = &state.bridge.api.spares;
            let keep = {
                let mut inner = lock(&spares.inner);
                let current = inner.starting.get(&want.key).is_some_and(|s| s.id == id)
                    && inner.epoch == epoch;
                if current {
                    inner.starting.remove(&want.key);
                }
                match &result {
                    Ok(_) if current => {
                        inner.parked.insert(
                            want.key.clone(),
                            Parked {
                                id: id.clone(),
                                server: want.server.clone(),
                                account: want.account.clone(),
                            },
                        );
                        true
                    }
                    Ok(_) => false,
                    Err(_) => {
                        inner.failed.insert(want.key.clone(), Instant::now());
                        false
                    }
                }
            };
            match result {
                Ok(_) if keep => {
                    tracing::debug!(spare = %id, "a ready Claude Code waits for a conversation")
                }
                // Let go meanwhile (its account failed, the host stopped, its
                // folder asked for other settings).
                Ok(_) => close(&state, id),
                Err(e) => {
                    tracing::info!("could not start a ready Claude Code: {e}");
                    // It may still be starting in the host.
                    close(&state, id);
                }
            }
        });
    }

    /// Writes [`KEEP_FILE`] as things are now.
    fn save(&self) {
        let Some(path) = &self.keep_file else {
            return;
        };
        let _saving = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let file = lock(&self.inner).to_save();
        if let Err(e) = crate::persist::write_json_private(path, &file) {
            tracing::warn!(path = %path.display(), error = %e, "could not save what client folders keep ready");
        }
    }

    /// A ready process died: its settings wait [`RETRY_AFTER`] before one
    /// starts again.
    pub fn exited(&self, id: &str) {
        let mut inner = lock(&self.inner);
        let died: Vec<String> = inner
            .parked
            .iter()
            .filter(|(_, p)| p.id == id)
            .map(|(k, _)| k.clone())
            .collect();
        for key in died {
            inner.parked.remove(&key);
            inner.failed.insert(key, Instant::now());
        }
        inner.taken.remove(id);
    }

    /// The host stopped: every process went with it.
    pub fn clear(&self) {
        let mut inner = lock(&self.inner);
        inner.parked.clear();
        inner.starting.clear();
        inner.taken.clear();
        inner.epoch = inner.epoch.wrapping_add(1);
    }

    /// Lets `server`'s ready processes go (it stopped: nothing asks it for
    /// a new conversation now).
    pub fn close_server(&self, state: &AppState, server: &str) {
        let ids: Vec<String> = {
            let mut inner = lock(&self.inner);
            inner.starting.retain(|_, s| s.server != server);
            let keys: Vec<String> = inner
                .parked
                .iter()
                .filter(|(_, p)| p.server == server)
                .map(|(k, _)| k.clone())
                .collect();
            keys.iter()
                .filter_map(|k| inner.parked.remove(k))
                .map(|p| p.id)
                .collect()
        };
        for id in ids {
            close(state, id);
        }
    }

    /// `account`'s sign-in failed: its ready processes go, and none starts
    /// for it until [`Spares::account_ok`].
    pub fn account_failed(&self, state: &AppState, account: &str) {
        let ids: Vec<String> = {
            let mut inner = lock(&self.inner);
            if !inner.held.insert(account.to_string())
                && !inner.parked.values().any(|p| p.account == account)
            {
                return;
            }
            inner.starting.retain(|_, s| s.account != account);
            let keys: Vec<String> = inner
                .parked
                .iter()
                .filter(|(_, p)| p.account == account)
                .map(|(k, _)| k.clone())
                .collect();
            keys.iter()
                .filter_map(|k| inner.parked.remove(k))
                .map(|p| p.id)
                .collect()
        };
        for id in ids {
            close(state, id);
        }
    }

    /// A turn of `account` worked.
    pub fn account_ok(&self, account: &str) {
        let mut inner = lock(&self.inner);
        if !inner.held.is_empty() {
            inner.held.remove(account);
        }
    }

    /// One look (the Claude API's sweep): processes whose settings nobody
    /// asked for in [`IDLE`] go (never one kept for a client folder), as do
    /// ones handed to a conversation that never opened; what is remembered
    /// of old settings is forgotten; and what the client folders keep is
    /// started again where it is missing.
    pub fn sweep(&self, state: &AppState, now: Instant) {
        let ids: Vec<String> = {
            let mut inner = lock(&self.inner);
            let keys = inner.idle(now);
            let mut ids: Vec<String> = keys
                .iter()
                .filter_map(|k| inner.parked.remove(k))
                .map(|p| p.id)
                .collect();
            let stale: Vec<String> = inner
                .taken
                .iter()
                .filter(|(_, (_, at))| now.duration_since(*at) >= TAKEN_FOR)
                .map(|(id, _)| id.clone())
                .collect();
            for id in &stale {
                inner.taken.remove(id);
            }
            ids.extend(stale);
            let Inner {
                wanted,
                parked,
                starting,
                failed,
                ..
            } = &mut *inner;
            wanted.retain(|k, w| {
                now.duration_since(w.last) < IDLE
                    || parked.contains_key(k)
                    || starting.contains_key(k)
            });
            failed.retain(|_, at| now.duration_since(*at) < RETRY_AFTER);
            ids
        };
        for id in ids {
            close(state, id);
        }
        self.fill(state);
    }
}

/// The folder they wait in: ours, empty, only for this user.
fn make_park(park: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(park)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(park, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Lets a ready process go (nothing to do when the host is not running).
fn close(state: &AppState, id: String) {
    let state = state.clone();
    tokio::spawn(async move {
        let _ = state
            .bridge
            .host
            .call_if_running(
                &state,
                "spare.close",
                json!({ "sessionId": id }),
                Duration::from_secs(10),
            )
            .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limit_comes_from_the_environment_and_has_a_ceiling() {
        assert_eq!(limit_from(None), DEFAULT_LIMIT);
        assert_eq!(limit_from(Some("0")), 0);
        assert_eq!(limit_from(Some(" 3 ")), 3);
        assert_eq!(limit_from(Some("100")), 8);
        assert_eq!(limit_from(Some("many")), DEFAULT_LIMIT);
    }

    #[test]
    fn without_a_folder_to_wait_in_none_is_kept() {
        let s = Spares::new(None);
        s.set_limit(2);
        assert!(!s.enabled());
        s.set_kept_folders(&["xiangqi-solver"]);
        assert!(!s.keeps("xiangqi-solver/pc"), "nowhere to wait");
        let s = Spares::new(Some(PathBuf::from("/tmp/x")));
        s.set_limit(2);
        assert!(s.enabled());
        s.set_limit(0);
        assert!(!s.enabled());
    }

    #[test]
    fn the_key_is_the_server_the_account_and_the_settings() {
        let key = |server: &str, account: &str, options: &Value| {
            key(server, &json!({ "id": account }), options)
        };
        let a = key(
            "main",
            "default",
            &json!({ "model": "opus", "systemPrompt": "s" }),
        );
        assert_eq!(
            a,
            key(
                "main",
                "default",
                &json!({ "systemPrompt": "s", "model": "opus" })
            )
        );
        assert_ne!(
            a,
            key(
                "main",
                "acc_2",
                &json!({ "model": "opus", "systemPrompt": "s" })
            )
        );
        assert_ne!(
            a,
            key(
                "main",
                "default",
                &json!({ "model": "sonnet", "systemPrompt": "s" })
            )
        );
        assert_ne!(
            a,
            key(
                "general",
                "default",
                &json!({ "model": "opus", "systemPrompt": "s" })
            ),
            "each server has its own"
        );
    }

    #[test]
    fn a_taken_process_is_handed_once_and_a_died_one_never() {
        let s = Spares::new(Some(PathBuf::from("/tmp/x")));
        {
            let mut inner = lock(&s.inner);
            inner.parked.insert(
                "k1".into(),
                Parked {
                    id: "a".into(),
                    server: "main".into(),
                    account: "default".into(),
                },
            );
            inner.parked.insert(
                "k2".into(),
                Parked {
                    id: "b".into(),
                    server: "main".into(),
                    account: "default".into(),
                },
            );
        }
        assert_eq!(s.take("k0"), None);
        assert_eq!(s.take("k1").as_deref(), Some("a"));
        assert_eq!(s.take("k1"), None, "once");
        s.exited("b");
        assert_eq!(s.take("k2"), None, "it died");
        assert!(s.parked_ids().is_empty());
        assert!(
            lock(&s.inner).failed.contains_key("k2"),
            "not started again at once"
        );
        s.clear();
        assert!(lock(&s.inner).taken.is_empty());
    }

    #[test]
    fn client_folders_are_named_as_folders_and_hold_whole_parts() {
        assert_eq!(
            folders_from(Some(" xiangqi-solver, Tools/Bot  ,, / ,xiangqi-solver")),
            vec!["tools/bot".to_string(), "xiangqi-solver".to_string()]
        );
        assert!(folders_from(None).is_empty());
        assert!(inside("xiangqi-solver/pc-1/2026-12-20", "xiangqi-solver"));
        assert!(inside("xiangqi-solver", "xiangqi-solver"));
        assert!(!inside("xiangqi-solver-dev/pc", "xiangqi-solver"));
        assert!(!inside("xiangqi", "xiangqi-solver"));
        assert!(inside("tools/bot/x", "tools/bot"));
        assert!(!inside("tools/bots", "tools/bot"));
    }

    fn want(key: &str, client: &str, prompt: &str) -> Want {
        Want {
            key: key.into(),
            server: "main".into(),
            account: "default".into(),
            client: client.into(),
            options: json!({ "systemPrompt": prompt }),
        }
    }

    fn parked(inner: &mut Inner, key: &str, id: &str) {
        inner.parked.insert(
            key.into(),
            Parked {
                id: id.into(),
                server: "main".into(),
                account: "default".into(),
            },
        );
    }

    #[test]
    fn a_folder_keeps_the_settings_of_its_latest_request_and_never_two() {
        let mut inner = Inner {
            folders: folders_from(Some("xiangqi-solver")),
            ..Inner::default()
        };
        let folder = inner.folder_of("xiangqi-solver/pc/2026-12-20").unwrap();
        assert_eq!(folder, "xiangqi-solver");
        assert_eq!(inner.folder_of("other/pc"), None);

        let first = want("k1", "xiangqi-solver/pc/d", "one");
        assert_eq!(inner.keep_for(&folder, &first), (true, None));
        assert!(inner.pinned("k1"));
        assert_eq!(
            inner.begin(&first, Instant::now()).map(|(_, e)| e),
            Some(0),
            "at its first request"
        );
        assert_eq!(inner.begin(&first, Instant::now()), None, "one at a time");
        let id = inner.starting.remove("k1").unwrap().id;
        parked(&mut inner, "k1", &id);

        // The same settings again: nothing changes.
        assert_eq!(inner.keep_for(&folder, &first), (false, None));

        // Other settings: they are kept instead, and the ready one goes.
        let second = want("k2", "xiangqi-solver/tablet/d", "two");
        assert_eq!(inner.keep_for(&folder, &second), (true, Some(id)));
        assert!(!inner.pinned("k1"));
        assert!(inner.pinned("k2"));
        assert!(inner.parked.is_empty());
        assert_eq!(inner.kept.len(), 1, "one per folder and server");

        // Another server keeps its own.
        let mut there = want("k3", "xiangqi-solver/pc/d", "two");
        there.server = "general".into();
        assert_eq!(inner.keep_for(&folder, &there), (true, None));
        assert_eq!(inner.kept.len(), 2);

        // A folder no longer named counts for nothing and is not saved.
        inner.folders.clear();
        assert!(!inner.pinned("k2"));
        assert!(inner.to_save().kept.is_empty());
    }

    #[test]
    fn what_a_folder_keeps_is_never_put_out_for_others_nor_for_being_idle() {
        let mut inner = Inner {
            folders: folders_from(Some("xiangqi-solver")),
            ..Inner::default()
        };
        inner.keep_for(
            "xiangqi-solver",
            &want("kept", "xiangqi-solver/pc/d", "one"),
        );
        parked(&mut inner, "kept", "a");
        parked(&mut inner, "other", "b");
        let counted = inner.parked.keys().filter(|k| !inner.pinned(k)).count();
        assert_eq!(counted, 1, "it counts apart from the limit");
        let later = Instant::now() + IDLE + Duration::from_secs(60);
        assert_eq!(inner.idle(later), vec!["other".to_string()]);
        assert!(
            inner.idle(Instant::now()).contains(&"other".to_string()),
            "never asked for"
        );
    }

    #[test]
    fn what_folders_keep_is_saved_and_read_back_entry_by_entry() {
        let dir = tempfile::tempdir().unwrap();
        let park = dir.path().join(PARK_DIR);
        let s = Spares::new(Some(park.clone()));
        s.set_kept_folders(&["xiangqi-solver"]);
        lock(&s.inner).keep_for("xiangqi-solver", &want("k", "xiangqi-solver/pc", "board"));
        s.save();
        let path = dir.path().join(KEEP_FILE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["kept"][0]["folder"], "xiangqi-solver");
        assert_eq!(saved["kept"][0]["server"], "main");
        assert_eq!(saved["kept"][0]["options"]["systemPrompt"], "board");
        assert!(saved["kept"][0].get("key").is_none(), "no digest on disk");

        // Read back; a broken entry and a second one for the same folder
        // are left out.
        let mut file = saved.clone();
        file["kept"].as_array_mut().unwrap().extend([
            json!({ "server": "main" }),
            saved["kept"][0].clone(),
            json!(7),
        ]);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let again = Spares::new(Some(park));
        let inner = lock(&again.inner);
        assert_eq!(inner.kept.len(), 1);
        assert_eq!(inner.kept[0].options["systemPrompt"], "board");
        assert_eq!(inner.kept[0].key, None, "its digest is worked out again");
    }
}
