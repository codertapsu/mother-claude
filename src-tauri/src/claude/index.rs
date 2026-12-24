//! Incremental transcript index (design §3.2, amended §10 B2).
//!
//! One [`FileIndex`] per transcript file — main transcripts
//! (`projects/<enc>/<sid>.jsonl`) and every subagent / workflow-agent file
//! (`projects/<enc>/<sid>/subagents/**/agent-*.jsonl`). Each remembers its
//! inode, size, mtime and the byte offset just past the last complete line,
//! so a refresh never re-reads unchanged bytes.
//!
//! * **Location by session id**: discovery lists `projects/*/` and maps every
//!   `<uuid>.jsonl` and `<uuid>/` directory to its session, independent of the
//!   (drifting) cwd. When a session has transcripts in several project dirs,
//!   the largest is the main one; subagents are gathered from all of them.
//! * **Bootstrap**: live transcripts larger than 8 MB start with a tail-window
//!   scan (the last 8 MB: model, titles, pending tools, todos, context…); a
//!   background worker (concurrency 1) then runs the full pass for lifetime
//!   aggregates and swaps it in. Historical files are indexed by the same
//!   worker, most recent first. The one "now" value that depends on older
//!   history, ultracode (the last marker Claude Code sees), is seeded right
//!   away by a bounded backward scan for that marker when the window alone
//!   does not decide it (`FileIndex::seed_ultra`).
//! * **Streaming**: lines are read one at a time with a bounded buffer and
//!   parsed into typed records that skip everything they do not need
//!   (`loose.rs`); lines up to 64 MB are parsed, longer ones skipped.
//! * **Checkpoints** (`index-cache.json` in the app data dir, 0600, written
//!   atomically every 30 s when dirty) hold `{path, inode, size, offset,
//!   aggregates}` of fully indexed files, so a restart resumes where it left
//!   off instead of rescanning ~1 GB.
//!
//! AppState field: `state.index`. All methods that touch the disk are
//! blocking: call them from `spawn_blocking` (the monitor does).

pub mod agg;
pub mod loose;
pub mod window;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub use agg::{
    classify_path, notes_ultracode, stamp_of, AgentCall, Aggregates, BgTask, CronJob, FileIndex,
    FileKind, LastAct, Mark, MarkKind, PendingTool, QueuedPrompt, QuotaHit, Schedule, Stamp,
    Totals, UltraReplay, UltraSeen, UltraState, UltraUnknown, Wakeup,
};

use super::home::ClaudeHome;
use super::ids;

/// Live transcripts larger than this start from a tail window of this size.
pub const TAIL_WINDOW: u64 = 8 * 1024 * 1024;
/// A monitor tick scans at most this much of one file (the rest next tick).
pub const TICK_SCAN_MAX: u64 = 64 * 1024 * 1024;
/// A checkpoint further behind than this is caught up by the worker.
const CATCH_UP_INLINE_MAX: u64 = 32 * 1024 * 1024;
/// Subagent files touched this recently are indexed immediately.
const RECENT_SUBAGENT: Duration = Duration::from_secs(15 * 60);
/// Bumped when checkpointed aggregates change meaning, so finished files
/// (never re-scanned otherwise) are rebuilt once. 3: `UsageAcc::last_fold`
/// and `UsageAcc::recent`, `Aggregates::first_cwd`. 4: main-chain effort
/// (`perTurnEffort ?? effort`) with its timestamp, `fast`, the ultracode
/// marker, the last thinking block and the last `quotaLimits` — without the
/// bump, ended sessions would show no ultracode and live ones resumed from a
/// checkpoint none until their next marker. The re-index runs once, in the
/// background worker, most recent files first. 5: a main-chain request
/// without effort (a model that has none) clears the effort instead of
/// keeping the previous one. 6: the ultracode marker became a replay of what
/// Claude Code sees (`Aggregates::ultra`): a regular prompt without a marker
/// confirms the state, dated to that prompt, and compactions hide markers —
/// without the bump, ended sessions would keep no ultracode state at all.
/// 7: the `/loop` wakeup and the session cron jobs (`Aggregates::wakeup`,
/// `crons`) — without the bump, a session live across the upgrade would miss
/// what it scheduled before it and show as idle while it will resume.
const CACHE_VERSION: u32 = 7;
const PERSIST_EVERY: Duration = Duration::from_secs(30);

/// A subagent / workflow-agent transcript of a session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubagentFile {
    pub agent_id: String,
    pub path: PathBuf,
    /// `agent-<id>.meta.json` next to it.
    pub meta: PathBuf,
    /// `wf_…` for workflow agents.
    pub run_id: Option<String>,
    pub mtime: i64,
    pub size: u64,
}

/// Everything discovery found for one session id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionFiles {
    pub id: String,
    /// The main transcript (largest candidate).
    pub main: Option<PathBuf>,
    pub main_size: u64,
    pub main_mtime: i64,
    /// `projects/<enc>` holding the main transcript.
    pub project_dir: Option<PathBuf>,
    /// `projects/<enc>/<sid>/` dirs (subagents, workflows, tool-results).
    pub session_dirs: Vec<PathBuf>,
    /// By agent id.
    pub subagents: BTreeMap<String, SubagentFile>,
    /// `subagents/workflows/<run>/journal.jsonl` by run id.
    pub journals: BTreeMap<String, PathBuf>,
    /// `workflows/<run>.json` (written when a run finishes) by run id.
    pub run_files: BTreeMap<String, PathBuf>,
    /// The account whose config directory holds it (`None`: the Default's).
    /// A session id in two directories (a copied session) is the most
    /// recently written one (docs/ACCOUNTS.md §5.3).
    pub account: Option<String>,
}

/// New bytes consumed from a file by [`TranscriptIndex::update`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advance {
    pub session_id: String,
    /// `None` = the main transcript.
    pub agent_id: Option<String>,
    pub path: PathBuf,
    pub from: u64,
    pub to: u64,
}

/// A queued background indexing job.
#[derive(Debug, Clone)]
pub struct Job {
    pub path: PathBuf,
    pub kind: FileKind,
    pub session_id: String,
    /// A checkpoint to continue from.
    pub base: Option<FileIndex>,
    prio: u8,
    mtime: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct CacheFile {
    version: u32,
    files: Vec<FileIndex>,
}

type Shared = Arc<Mutex<FileIndex>>;

/// One config directory the index covers.
#[derive(Debug, Clone, PartialEq, Eq)]
struct HomeDir {
    /// `default` or the directory account's id.
    account: String,
    projects: PathBuf,
}

#[derive(Debug, Default)]
struct Idx {
    cache_loaded: bool,
    /// The homes of the last discovery (the Default first).
    homes: Vec<HomeDir>,
    /// Checkpoint files read so far, by account.
    caches_read: HashSet<String>,
    /// Checkpoints not yet adopted.
    cache: HashMap<PathBuf, FileIndex>,
    sessions: HashMap<String, SessionFiles>,
    files: HashMap<PathBuf, Shared>,
    jobs: Vec<Job>,
    queued: HashSet<PathBuf>,
    dirty: bool,
    last_persist: Option<Instant>,
}

/// The index.
#[derive(Debug, Default)]
pub struct TranscriptIndex {
    /// `<app data dir>/index-cache.json`, or `None` (tests: in-memory).
    pub cache_path: Option<PathBuf>,
    inner: Mutex<Idx>,
    notify: tokio::sync::Notify,
}

fn lock_file(f: &Shared) -> MutexGuard<'_, FileIndex> {
    f.lock().unwrap_or_else(|p| p.into_inner())
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    stamp_of(meta).mtime
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Run a job to completion (blocking): continue from the checkpoint, or scan
/// from the start.
pub fn run_job(job: &Job) -> FileIndex {
    let mut fi = job
        .base
        .clone()
        .unwrap_or_else(|| FileIndex::new(job.path.clone(), job.kind, &job.session_id));
    if let Err(e) = fi.scan(None) {
        tracing::debug!(error = %e, path = %job.path.display(), "indexing failed");
    }
    fi
}

impl TranscriptIndex {
    /// Tolerant constructor; `None` ⇒ no persisted checkpoints. Nothing is
    /// read here: the checkpoint file is loaded by [`Self::load_cache`].
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            cache_path: data_dir.map(|d| d.join("index-cache.json")),
            ..Default::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Idx> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Load `index-cache.json` once (tolerant: missing/corrupt ⇒ empty).
    pub fn load_cache(&self) {
        if self.lock().cache_loaded {
            return;
        }
        let cache = self
            .cache_path
            .as_deref()
            .map(read_cache_file)
            .unwrap_or_default();
        let mut g = self.lock();
        g.cache_loaded = true;
        g.caches_read
            .insert(super::accounts::DEFAULT_ID.to_string());
        g.cache = cache;
    }

    /// The checkpoint file of an account: `index-cache.json` for the
    /// Default, `index-cache-<acc_…>.json` for a directory account.
    fn cache_path_for(&self, account: &str) -> Option<PathBuf> {
        let base = self.cache_path.as_ref()?;
        if account == super::accounts::DEFAULT_ID {
            return Some(base.clone());
        }
        super::accounts::is_account_id(account)
            .then(|| base.with_file_name(format!("index-cache-{account}.json")))
    }

    /// Read the checkpoints of homes that joined since the last discovery.
    fn load_caches_for(&self, homes: &[HomeDir]) {
        let wanted: Vec<String> = {
            let g = self.lock();
            if !g.cache_loaded {
                return;
            }
            homes
                .iter()
                .map(|h| h.account.clone())
                .filter(|a| !g.caches_read.contains(a))
                .collect()
        };
        for account in wanted {
            let files = self
                .cache_path_for(&account)
                .map(|p| read_cache_file(&p))
                .unwrap_or_default();
            let mut g = self.lock();
            g.caches_read.insert(account);
            for (path, f) in files {
                g.cache.entry(path).or_insert(f);
            }
        }
    }

    /// Delete a removed account's checkpoint file (our own app data).
    pub fn forget_checkpoint(&self, account: &str) {
        if account == super::accounts::DEFAULT_ID {
            return;
        }
        if let Some(path) = self.cache_path_for(account) {
            let _ = std::fs::remove_file(path);
        }
        self.lock().caches_read.remove(account);
    }

    /// The account whose directory holds a session's transcript (`None`:
    /// the Default's, or unknown).
    pub fn account_of(&self, session_id: &str) -> Option<String> {
        self.lock()
            .sessions
            .get(session_id)
            .and_then(|s| s.account.clone())
    }

    /// [`Self::account_of`] that tells the two `None`s apart: `Some("default")`
    /// for a transcript in the Default's directory, `None` when the session
    /// is not indexed at all.
    pub fn home_account_of(&self, session_id: &str) -> Option<String> {
        self.lock().sessions.get(session_id).map(|s| {
            s.account
                .clone()
                .unwrap_or_else(|| super::accounts::DEFAULT_ID.to_string())
        })
    }

    /// The main transcript of a session, located by id (independent of cwd).
    pub fn transcript_path(&self, session_id: &str) -> Option<PathBuf> {
        self.lock()
            .sessions
            .get(session_id)
            .and_then(|s| s.main.clone())
    }

    /// Every session id discovery knows.
    pub fn session_ids(&self) -> Vec<String> {
        self.lock().sessions.keys().cloned().collect()
    }

    /// What discovery found for a session.
    pub fn session_files(&self, session_id: &str) -> Option<SessionFiles> {
        self.lock().sessions.get(session_id).cloned()
    }

    /// Paths of indexed (adopted) files of a session.
    pub fn indexed_paths(&self, session_id: &str) -> Vec<PathBuf> {
        let g = self.lock();
        let Some(s) = g.sessions.get(session_id) else {
            return Vec::new();
        };
        s.main
            .iter()
            .chain(s.subagents.values().map(|a| &a.path))
            .filter(|p| g.files.contains_key(*p))
            .cloned()
            .collect()
    }

    fn shared(&self, path: &Path) -> Option<Shared> {
        self.lock().files.get(path).cloned()
    }

    /// Read a file's index under its lock.
    pub fn with_file<R>(&self, path: &Path, f: impl FnOnce(&FileIndex) -> R) -> Option<R> {
        let shared = self.shared(path)?;
        let g = lock_file(&shared);
        Some(f(&g))
    }

    /// Read a session's main index.
    pub fn with_main<R>(&self, session_id: &str, f: impl FnOnce(&FileIndex) -> R) -> Option<R> {
        let path = self.transcript_path(session_id)?;
        self.with_file(&path, f)
    }

    /// Read one subagent's index.
    pub fn with_subagent<R>(
        &self,
        session_id: &str,
        agent_id: &str,
        f: impl FnOnce(&FileIndex) -> R,
    ) -> Option<R> {
        let path = self
            .lock()
            .sessions
            .get(session_id)?
            .subagents
            .get(agent_id)?
            .path
            .clone();
        self.with_file(&path, f)
    }

    /// The transcript file of a subagent (validated id; located via
    /// discovery, never built from the id).
    pub fn subagent_path(&self, session_id: &str, agent_id: &str) -> Option<PathBuf> {
        if !ids::is_agent_id(agent_id) {
            return None;
        }
        self.lock()
            .sessions
            .get(session_id)?
            .subagents
            .get(agent_id)
            .map(|a| a.path.clone())
    }

    /// Background jobs still queued (0 once the bootstrap finished).
    pub fn pending_jobs(&self) -> usize {
        self.lock().jobs.len()
    }

    // ─────────────────────────────── discovery ──────────────────────────────

    /// List `projects/` and rebuild the session → files map. Returns the ids
    /// of sessions whose files changed. Blocking.
    pub fn discover(&self, home: &ClaudeHome) -> Vec<String> {
        self.discover_homes(&[(super::accounts::DEFAULT_ID.to_string(), home.clone())])
    }

    /// [`Self::discover`] over every account's config directory (the Default
    /// first). A session id found in two directories (a copied session) is
    /// the one written most recently; its files in the other are not used.
    pub fn discover_homes(&self, homes: &[(String, ClaudeHome)]) -> Vec<String> {
        let dirs: Vec<HomeDir> = homes
            .iter()
            .map(|(account, home)| HomeDir {
                account: account.clone(),
                projects: home.projects_dir(),
            })
            .collect();
        self.load_caches_for(&dirs);
        let mut found: HashMap<String, SessionFiles> = HashMap::new();
        let mut any = false;
        for home in &dirs {
            let mut one: HashMap<String, SessionFiles> = HashMap::new();
            if !discover_projects(&home.projects, &mut one) {
                continue;
            }
            any = true;
            let account =
                (home.account != super::accounts::DEFAULT_ID).then(|| home.account.clone());
            for (sid, mut files) in one {
                files.account = account.clone();
                match found.get(&sid) {
                    Some(prev) if prev.main_mtime >= files.main_mtime => {}
                    _ => {
                        found.insert(sid, files);
                    }
                }
            }
        }
        if !any {
            return Vec::new();
        }
        self.lock().homes = dirs;
        let changed = self.install_discovery(found);
        // What changed is indexed now or queued for the worker: a caller that
        // only wanted the new map (a move's rescan, a lookup) never passes
        // these ids on, and the next sweep finds nothing new to report.
        for sid in &changed {
            self.ensure(sid, false);
        }
        changed
    }

    /// Swap in a discovery's session map; the ids whose files changed.
    fn install_discovery(&self, found: HashMap<String, SessionFiles>) -> Vec<String> {
        let mut g = self.lock();
        let mut changed: Vec<String> = found
            .iter()
            .filter(|(sid, s)| g.sessions.get(*sid) != Some(*s))
            .map(|(sid, _)| sid.clone())
            .collect();
        changed.extend(
            g.sessions
                .keys()
                .filter(|sid| !found.contains_key(*sid))
                .cloned(),
        );
        // Forget files that disappeared.
        let known: HashSet<PathBuf> = found
            .values()
            .flat_map(|s| {
                s.main
                    .iter()
                    .cloned()
                    .chain(s.subagents.values().map(|a| a.path.clone()))
            })
            .collect();
        // Checkpoints of transcripts that are gone (deleted, or Claude Code
        // pruned them) hold their last prompt and answer: they leave the
        // cache file at the next write, not only when something else changes.
        let held = g.files.len() + g.cache.len();
        g.files.retain(|p, _| known.contains(p));
        g.cache.retain(|p, _| known.contains(p));
        if g.files.len() + g.cache.len() != held {
            g.dirty = true;
        }
        g.jobs.retain(|j| known.contains(&j.path));
        let jobs_left: HashSet<PathBuf> = g.jobs.iter().map(|j| j.path.clone()).collect();
        g.queued = jobs_left;
        g.sessions = found;
        changed.sort();
        changed
    }
}

/// List one `projects/` into `found`: `false` when it cannot be read.
fn discover_projects(projects: &Path, found: &mut HashMap<String, SessionFiles>) -> bool {
    {
        let Ok(dirs) = std::fs::read_dir(projects) else {
            return false;
        };
        let mut session_dirs: Vec<(String, PathBuf)> = Vec::new();
        for dir in dirs.flatten() {
            let Ok(ft) = dir.file_type() else { continue };
            if !ft.is_dir() {
                continue;
            }
            let project_dir = dir.path();
            let Ok(entries) = std::fs::read_dir(&project_dir) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name();
                let Some(name) = name.to_str() else { continue };
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_file() {
                    let Some(sid) = name.strip_suffix(".jsonl") else {
                        continue;
                    };
                    if !ids::is_session_id(sid) {
                        continue;
                    }
                    let Ok(meta) = e.metadata() else { continue };
                    let entry = found
                        .entry(sid.to_string())
                        .or_insert_with(|| SessionFiles {
                            id: sid.to_string(),
                            ..Default::default()
                        });
                    if entry.main.is_none() || meta.len() > entry.main_size {
                        entry.main = Some(e.path());
                        entry.main_size = meta.len();
                        entry.main_mtime = mtime_ms(&meta);
                        entry.project_dir = Some(project_dir.clone());
                    }
                } else if ft.is_dir() && ids::is_session_id(name) {
                    session_dirs.push((name.to_string(), e.path()));
                }
            }
        }
        for (sid, dir) in session_dirs {
            let entry = found.entry(sid.clone()).or_insert_with(|| SessionFiles {
                id: sid.clone(),
                ..Default::default()
            });
            scan_session_dir(entry, &dir);
            entry.session_dirs.push(dir);
        }
    }
    true
}

impl TranscriptIndex {
    /// Re-list one session's directories (after a watcher event named a file
    /// we did not know). Blocking.
    pub fn rediscover_session(&self, session_id: &str) {
        let dirs = self
            .lock()
            .sessions
            .get(session_id)
            .map(|s| s.session_dirs.clone())
            .unwrap_or_default();
        let mut updated = match self.lock().sessions.get(session_id).cloned() {
            Some(s) => s,
            None => return,
        };
        updated.subagents.clear();
        updated.journals.clear();
        updated.run_files.clear();
        for d in &dirs {
            scan_session_dir(&mut updated, d);
        }
        self.lock().sessions.insert(session_id.to_string(), updated);
    }

    // ─────────────────────────────── adoption ───────────────────────────────

    /// Make sure a session's files are indexed or queued. `live` sessions get
    /// their main transcript indexed now (tail window when large) and recent
    /// subagent files scanned immediately; everything else goes to the
    /// background worker. Blocking.
    pub fn ensure(&self, session_id: &str, live: bool) {
        let Some(files) = self.session_files(session_id) else {
            return;
        };
        let now = now_ms();
        if let Some(main) = &files.main {
            self.ensure_file(main, FileKind::Main, session_id, live, files.main_mtime);
        }
        for a in files.subagents.values() {
            let recent = now - a.mtime < RECENT_SUBAGENT.as_millis() as i64;
            self.ensure_file(
                &a.path,
                FileKind::Subagent,
                session_id,
                live && recent,
                a.mtime,
            );
        }
    }

    /// Queue every discovered file that is neither indexed nor queued
    /// (history bootstrap). Recent files first.
    pub fn queue_all(&self) {
        let sessions: Vec<SessionFiles> = self.lock().sessions.values().cloned().collect();
        for s in sessions {
            if let Some(main) = &s.main {
                self.ensure_file(main, FileKind::Main, &s.id, false, s.main_mtime);
            }
            for a in s.subagents.values() {
                self.ensure_file(&a.path, FileKind::Subagent, &s.id, false, a.mtime);
            }
        }
    }

    fn ensure_file(&self, path: &Path, kind: FileKind, sid: &str, now: bool, mtime: i64) {
        let checkpoint = {
            let mut g = self.lock();
            if g.files.contains_key(path) {
                return;
            }
            if g.queued.contains(path) && !now {
                return;
            }
            g.cache.remove(path)
        };
        let Ok(meta) = std::fs::metadata(path) else {
            return;
        };
        let st = stamp_of(&meta);
        // A checkpoint is usable when the file is the same inode and only grew.
        let checkpoint =
            checkpoint.filter(|c| (c.ino == 0 || c.ino == st.ino) && c.offset <= st.size);
        let prio = if now {
            0
        } else if now_ms() - mtime < 24 * 3600 * 1000 {
            1
        } else {
            2
        };
        match checkpoint {
            Some(mut c) if st.size - c.offset <= CATCH_UP_INLINE_MAX || !now => {
                if st.size - c.offset <= CATCH_UP_INLINE_MAX {
                    // Bytes written while we were away are consumed by the
                    // next `update` (reported as one advance).
                    c.ui_cursor = c.offset;
                    self.adopt(c);
                } else {
                    self.queue(Job {
                        path: path.to_path_buf(),
                        kind,
                        session_id: sid.to_string(),
                        base: Some(c),
                        prio,
                        mtime,
                    });
                }
            }
            Some(c) => {
                // Far behind and live: tail window now (seeded from the
                // checkpoint), catch-up in background.
                self.bootstrap_window(path, kind, sid, Some(&c));
                self.queue(Job {
                    path: path.to_path_buf(),
                    kind,
                    session_id: sid.to_string(),
                    base: Some(c),
                    prio: 0,
                    mtime,
                });
            }
            None if now => {
                if st.size > TAIL_WINDOW {
                    self.bootstrap_window(path, kind, sid, None);
                    self.queue(Job {
                        path: path.to_path_buf(),
                        kind,
                        session_id: sid.to_string(),
                        base: None,
                        prio: 0,
                        mtime,
                    });
                } else {
                    let mut fi = FileIndex::new(path.to_path_buf(), kind, sid);
                    if let Err(e) = fi.scan(None) {
                        tracing::debug!(error = %e, path = %path.display(), "indexing failed");
                    }
                    fi.ui_cursor = fi.offset;
                    self.adopt(fi);
                }
            }
            None => self.queue(Job {
                path: path.to_path_buf(),
                kind,
                session_id: sid.to_string(),
                base: None,
                prio,
                mtime,
            }),
        }
    }

    /// Index the last [`TAIL_WINDOW`] of a live file now (the scan reads up
    /// to the current EOF). `base`: a checkpoint of the file, far behind.
    fn bootstrap_window(&self, path: &Path, kind: FileKind, sid: &str, base: Option<&FileIndex>) {
        let mut fi = FileIndex::new(path.to_path_buf(), kind, sid);
        if let Err(e) = fi.seek_window(TAIL_WINDOW) {
            tracing::debug!(error = %e, path = %path.display(), "tail window failed");
        }
        let window_start = fi.offset;
        if let Err(e) = fi.scan(None) {
            tracing::debug!(error = %e, path = %path.display(), "tail window scan failed");
        }
        if !fi.is_complete() {
            fi.seed_ultra(window_start, base);
        }
        fi.ui_cursor = fi.offset;
        self.adopt(fi);
    }

    fn adopt(&self, fi: FileIndex) {
        let mut g = self.lock();
        g.dirty = true;
        if fi.is_complete() && g.queued.remove(&fi.path) {
            g.jobs.retain(|j| j.path != fi.path);
        }
        g.files.insert(fi.path.clone(), Arc::new(Mutex::new(fi)));
    }

    fn queue(&self, job: Job) {
        let mut g = self.lock();
        if g.queued.insert(job.path.clone()) {
            g.jobs.push(job);
        } else if job.prio == 0 {
            if let Some(j) = g.jobs.iter_mut().find(|j| j.path == job.path) {
                j.prio = 0;
            }
        }
        drop(g);
        self.notify.notify_one();
    }

    /// The next background job (highest priority, most recent first).
    pub fn next_job(&self) -> Option<Job> {
        let mut g = self.lock();
        let idx = g
            .jobs
            .iter()
            .enumerate()
            .min_by_key(|(_, j)| (j.prio, std::cmp::Reverse(j.mtime)))
            .map(|(i, _)| i)?;
        Some(g.jobs.swap_remove(idx))
    }

    /// Wait until a job may be available.
    pub async fn job_notified(&self) {
        self.notify.notified().await;
    }

    /// Install a finished background job, replacing a tail-window entry (its
    /// publish cursor is carried over so live appends are not re-sent).
    pub fn install(&self, mut fi: FileIndex) {
        let path = fi.path.clone();
        let existing = {
            let mut g = self.lock();
            g.queued.remove(&path);
            let known = g.sessions.get(&fi.session_id).is_some_and(|s| {
                s.main.as_deref() == Some(path.as_path())
                    || s.subagents.values().any(|a| a.path == path)
            });
            if !known {
                // Discovery dropped the file while the job ran (it moved or
                // was deleted): its result belongs to nothing now.
                return;
            }
            g.dirty = true;
            g.files.get(&path).cloned()
        };
        match existing {
            Some(shared) => {
                let mut cur = lock_file(&shared);
                if cur.is_complete() && cur.offset >= fi.offset && cur.ino == fi.ino {
                    return; // already at least as far along
                }
                fi.ui_cursor = cur.ui_cursor.max(cur.offset);
                *cur = fi;
            }
            None => {
                fi.ui_cursor = fi.offset;
                self.lock().files.insert(path, Arc::new(Mutex::new(fi)));
            }
        }
    }

    /// Run every queued job inline (tests and `monitor::refresh_once`).
    pub fn drain_jobs_blocking(&self) {
        while let Some(job) = self.next_job() {
            let fi = run_job(&job);
            self.install(fi);
        }
    }

    // ─────────────────────────────── updates ────────────────────────────────

    /// Scan the given files (only adopted ones; unchanged files cost a
    /// `stat`). Returns the byte ranges newly consumed. Blocking.
    pub fn update(&self, paths: &[PathBuf]) -> Vec<Advance> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            let Some(shared) = self.shared(path) else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(path) else {
                continue;
            };
            let st = stamp_of(&meta);
            let mut fi = lock_file(&shared);
            if st.ino == fi.ino
                && st.size == fi.size
                && st.mtime == fi.mtime
                && st.size == fi.offset
            {
                continue;
            }
            match fi.scan(Some(TICK_SCAN_MAX)) {
                Ok(_) => {}
                Err(e) => {
                    tracing::debug!(error = %e, path = %path.display(), "tail scan failed");
                    continue;
                }
            }
            if fi.ui_cursor > st.size {
                fi.ui_cursor = fi.offset; // file was truncated/replaced
            }
            if fi.offset > fi.ui_cursor {
                out.push(Advance {
                    session_id: fi.session_id.clone(),
                    agent_id: fi.agent_id.clone(),
                    path: path.clone(),
                    from: fi.ui_cursor,
                    to: fi.offset,
                });
                fi.ui_cursor = fi.offset;
            }
            drop(fi);
            self.lock().dirty = true;
        }
        out
    }

    /// The files a refresh tick should stat for these sessions: their main
    /// transcripts plus the files written within `recent_ms` (all files when
    /// `recent_ms` is `None`).
    pub fn tick_paths(
        &self,
        sessions: &[String],
        now_ms: i64,
        recent_ms: Option<i64>,
    ) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for sid in sessions {
            for p in self.indexed_paths(sid) {
                let keep = match recent_ms {
                    None => true,
                    Some(window) => self
                        .with_file(&p, |f| {
                            f.kind == FileKind::Main || now_ms - f.mtime < window
                        })
                        .unwrap_or(false),
                };
                if keep {
                    out.push(p);
                }
            }
        }
        out
    }

    /// Every adopted file of the given sessions (for periodic stat sweeps).
    pub fn files_of(&self, sessions: &[String]) -> Vec<PathBuf> {
        sessions
            .iter()
            .flat_map(|s| self.indexed_paths(s))
            .collect()
    }

    // ────────────────────────────── persistence ─────────────────────────────

    /// Write `index-cache.json` when dirty and due (or `force`). Only complete
    /// files are checkpointed. Blocking.
    pub fn persist(&self, force: bool) -> bool {
        let Some(default_path) = self.cache_path.clone() else {
            return false;
        };
        let shared: Vec<Shared> = {
            let mut g = self.lock();
            let due = g.last_persist.is_none_or(|t| t.elapsed() >= PERSIST_EVERY);
            if !g.dirty || (!force && !due) {
                return false;
            }
            g.dirty = false;
            g.last_persist = Some(Instant::now());
            g.files.values().cloned().collect()
        };
        let recent_from = now_ms() - agg::RECENT_KEEP_MS;
        let mut files: Vec<FileIndex> = shared
            .iter()
            .map(|s| lock_file(s).clone())
            .filter(|f| f.is_complete())
            .map(|mut f| {
                f.agg.usage.compact();
                f.agg.usage.forget_recent_before(recent_from);
                if f.kind == FileKind::Subagent {
                    // Not shown for subagents; keeps the checkpoint small.
                    f.agg.last_prompt = None;
                    f.agg.last_text = None;
                }
                f
            })
            .collect();
        // Keep unadopted checkpoints too (history not yet touched this run).
        {
            let g = self.lock();
            let adopted: HashSet<&PathBuf> = files.iter().map(|f| &f.path).collect();
            let extra: Vec<FileIndex> = g
                .cache
                .values()
                .filter(|c| !adopted.contains(&c.path))
                .cloned()
                .collect();
            drop(adopted);
            files.extend(extra);
        }
        // One file per home: the Default's `index-cache.json` holds exactly
        // what it always held; a directory account's files go to its own.
        let homes = self.lock().homes.clone();
        let mut parts: BTreeMap<String, Vec<FileIndex>> = BTreeMap::new();
        parts.insert(super::accounts::DEFAULT_ID.to_string(), Vec::new());
        for f in files {
            let account = homes
                .iter()
                .skip(1)
                .find(|h| f.path.starts_with(&h.projects))
                .map_or(super::accounts::DEFAULT_ID, |h| h.account.as_str())
                .to_string();
            parts.entry(account).or_default().push(f);
        }
        for h in homes.iter().skip(1) {
            parts.entry(h.account.clone()).or_default();
        }
        let mut ok = true;
        for (account, files) in parts {
            let Some(path) = self.cache_path_for(&account) else {
                continue;
            };
            let path = if account == super::accounts::DEFAULT_ID {
                default_path.clone()
            } else {
                path
            };
            let body = CacheFile {
                version: CACHE_VERSION,
                files,
            };
            if let Err(e) = crate::persist::write_json_private(&path, &body) {
                tracing::warn!(error = %e, account, "could not write the index cache");
                ok = false;
            }
        }
        if !ok {
            self.lock().dirty = true;
        }
        ok
    }
}

/// One checkpoint file's entries by path (tolerant: missing/corrupt ⇒ empty).
fn read_cache_file(path: &Path) -> HashMap<PathBuf, FileIndex> {
    let mut cache = HashMap::new();
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<CacheFile>(&bytes) {
            Ok(c) if c.version == CACHE_VERSION => {
                for f in c.files {
                    cache.insert(f.path.clone(), f);
                }
            }
            Ok(_) => tracing::info!("index cache from another version ignored"),
            Err(e) => tracing::warn!(error = %e, "index cache unreadable; rebuilding"),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!(error = %e, "index cache unreadable; rebuilding"),
    }
    cache
}

/// Fill `entry` from one `projects/<enc>/<sid>/` directory.
fn scan_session_dir(entry: &mut SessionFiles, dir: &Path) {
    let subagents = dir.join("subagents");
    for e in std::fs::read_dir(&subagents)
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_file() {
            add_agent_file(entry, &e.path(), name, None);
        } else if ft.is_dir() && name == "workflows" {
            for run in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                let run_name = run.file_name();
                let Some(run_id) = run_name.to_str() else {
                    continue;
                };
                if !ids::is_run_id(run_id) {
                    continue;
                }
                for f in std::fs::read_dir(run.path())
                    .into_iter()
                    .flatten()
                    .flatten()
                {
                    let fname = f.file_name();
                    let Some(fname) = fname.to_str() else {
                        continue;
                    };
                    if fname == "journal.jsonl" {
                        entry.journals.insert(run_id.to_string(), f.path());
                    } else {
                        add_agent_file(entry, &f.path(), fname, Some(run_id));
                    }
                }
            }
        }
    }
    for e in std::fs::read_dir(dir.join("workflows"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(run) = name.strip_suffix(".json") {
            if ids::is_run_id(run) {
                entry.run_files.insert(run.to_string(), e.path());
            }
        }
    }
}

fn add_agent_file(entry: &mut SessionFiles, path: &Path, name: &str, run: Option<&str>) {
    let Some(agent) = name
        .strip_prefix("agent-")
        .and_then(|n| n.strip_suffix(".jsonl"))
    else {
        return;
    };
    if !ids::is_agent_id(agent) {
        return;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    entry.subagents.insert(
        agent.to_string(),
        SubagentFile {
            agent_id: agent.to_string(),
            path: path.to_path_buf(),
            meta: path.with_file_name(format!("agent-{agent}.meta.json")),
            run_id: run.map(str::to_string),
            mtime: mtime_ms(&meta),
            size: meta.len(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SID: &str = "e2b6972f-7126-4f6e-a490-5ce75cb6a9f9";

    fn asst(id: &str, out: u64) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-09-25T10:00:00.000Z","cwd":"/p/app","message":{{"id":"{id}","model":"claude-haiku-4-5","content":[{{"type":"text","text":"hi"}}],"usage":{{"input_tokens":1,"output_tokens":{out}}}}}}}"#
        ) + "\n"
    }

    fn layout(base: &Path) -> (PathBuf, PathBuf) {
        let proj = base.join("projects/-p-app");
        let sdir = proj.join(SID);
        std::fs::create_dir_all(sdir.join("subagents/workflows/wf_abc-1")).unwrap();
        std::fs::create_dir_all(sdir.join("workflows")).unwrap();
        let main = proj.join(format!("{SID}.jsonl"));
        std::fs::write(&main, asst("m1", 10)).unwrap();
        std::fs::write(sdir.join("subagents/agent-a1.jsonl"), asst("s1", 3)).unwrap();
        std::fs::write(sdir.join("subagents/agent-a1.meta.json"), "{}").unwrap();
        std::fs::write(
            sdir.join("subagents/workflows/wf_abc-1/agent-a2.jsonl"),
            asst("s2", 4),
        )
        .unwrap();
        std::fs::write(sdir.join("subagents/workflows/wf_abc-1/journal.jsonl"), "").unwrap();
        std::fs::write(sdir.join("workflows/wf_abc-1.json"), "{}").unwrap();
        // Noise that must be ignored.
        std::fs::write(proj.join("agent-old.jsonl"), asst("x", 1)).unwrap();
        std::fs::write(proj.join("not-a-session.jsonl"), asst("x", 1)).unwrap();
        (main, sdir)
    }

    /// docs/ACCOUNTS.md §5.3: one index over every account's directory, a
    /// duplicated session id resolved to its most recent copy, and one
    /// checkpoint file per directory.
    #[test]
    fn several_homes_are_one_index_with_a_checkpoint_each() {
        let tmp = tempfile::tempdir().unwrap();
        let default = tmp.path().join("default");
        let work = tmp.path().join("work");
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let (main_default, _) = layout(&default);
        let stays = "cccccccc-dddd-4eee-8fff-000000000000";
        std::fs::write(
            default.join(format!("projects/-p-app/{stays}.jsonl")),
            asst("d1", 5),
        )
        .unwrap();
        let other = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
        let work_proj = work.join("projects/-p-app");
        std::fs::create_dir_all(&work_proj).unwrap();
        std::fs::write(work_proj.join(format!("{other}.jsonl")), asst("w1", 7)).unwrap();
        let homes = vec![
            ("default".to_string(), ClaudeHome::with_base(&default)),
            (
                "acc_0123456789ab".to_string(),
                ClaudeHome::for_account_dir(&work),
            ),
        ];
        let idx = TranscriptIndex::new(Some(&data));
        idx.load_cache();
        let mut changed = idx.discover_homes(&homes);
        changed.sort();
        assert_eq!(changed.len(), 3);
        assert_eq!(idx.account_of(SID), None, "the Default's");
        assert_eq!(idx.account_of(other).as_deref(), Some("acc_0123456789ab"));

        // A copy of the Default's session in Work, written later: Work's
        // copy is the one used.
        std::thread::sleep(Duration::from_millis(20));
        let copy = work_proj.join(format!("{SID}.jsonl"));
        std::fs::copy(&main_default, &copy).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options()
            .write(true)
            .open(&copy)
            .unwrap()
            .set_modified(later)
            .unwrap();
        idx.discover_homes(&homes);
        assert_eq!(idx.account_of(SID).as_deref(), Some("acc_0123456789ab"));
        assert_eq!(idx.transcript_path(SID).as_deref(), Some(copy.as_path()));

        // Checkpoints: each home's files in its own file.
        idx.queue_all();
        idx.drain_jobs_blocking();
        assert!(idx.persist(true));
        let read = |name: &str| -> Vec<PathBuf> {
            let c: CacheFile =
                serde_json::from_slice(&std::fs::read(data.join(name)).unwrap()).unwrap();
            c.files.into_iter().map(|f| f.path).collect()
        };
        let default_files = read("index-cache.json");
        let work_files = read("index-cache-acc_0123456789ab.json");
        assert!(default_files
            .iter()
            .any(|p| p.ends_with(format!("{stays}.jsonl"))));
        assert!(default_files.iter().all(|p| p.starts_with(&default)));
        assert!(work_files.iter().all(|p| p.starts_with(&work)));
        assert!(work_files
            .iter()
            .any(|p| p.ends_with(format!("{other}.jsonl"))));

        // A fresh index (a restart) reads both checkpoints back.
        let again = TranscriptIndex::new(Some(&data));
        again.load_cache();
        again.discover_homes(&homes);
        again.ensure(other, false);
        assert_eq!(
            again.with_main(other, |f| f.agg.usage.total().output),
            Some(7),
            "adopted from its own checkpoint without a scan job"
        );
        assert_eq!(again.pending_jobs(), 0);
    }

    #[test]
    fn discovers_by_session_id_and_indexes() {
        let tmp = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let (main, _) = layout(tmp.path());
        let idx = TranscriptIndex::new(None);
        let changed = idx.discover(&home);
        assert_eq!(changed, vec![SID.to_string()]);
        let files = idx.session_files(SID).unwrap();
        assert_eq!(files.main.as_deref(), Some(main.as_path()));
        assert_eq!(files.subagents.len(), 2);
        assert_eq!(files.subagents["a2"].run_id.as_deref(), Some("wf_abc-1"));
        assert!(files.journals.contains_key("wf_abc-1"));
        assert!(files.run_files.contains_key("wf_abc-1"));
        assert_eq!(idx.session_ids().len(), 1);
        // Unchanged rediscovery reports nothing.
        assert!(idx.discover(&home).is_empty());

        // History bootstrap via the worker queue.
        idx.queue_all();
        assert_eq!(idx.pending_jobs(), 3);
        idx.drain_jobs_blocking();
        assert_eq!(idx.pending_jobs(), 0);
        let out = idx.with_main(SID, |f| f.agg.usage.total().output).unwrap();
        assert_eq!(out, 10);
        assert_eq!(
            idx.with_subagent(SID, "a2", |f| f.agg.usage.total().output),
            Some(4)
        );

        // Appends are consumed incrementally and reported once.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&main)
            .unwrap();
        f.write_all(asst("m2", 5).as_bytes()).unwrap();
        f.flush().unwrap();
        let adv = idx.update(std::slice::from_ref(&main));
        assert_eq!(adv.len(), 1);
        assert_eq!(adv[0].session_id, SID);
        assert!(adv[0].to > adv[0].from);
        assert!(idx.update(std::slice::from_ref(&main)).is_empty());
        assert_eq!(
            idx.with_main(SID, |f| f.agg.usage.total().messages),
            Some(2)
        );
    }

    #[test]
    fn cwd_drift_picks_the_largest_main_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let a = tmp.path().join("projects/-old-dir");
        let b = tmp.path().join("projects/-new-dir");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join(format!("{SID}.jsonl")), asst("m1", 1)).unwrap();
        std::fs::write(
            b.join(format!("{SID}.jsonl")),
            asst("m1", 1) + &asst("m2", 1),
        )
        .unwrap();
        std::fs::create_dir_all(a.join(SID).join("subagents")).unwrap();
        std::fs::write(a.join(SID).join("subagents/agent-z9.jsonl"), asst("s", 1)).unwrap();
        let idx = TranscriptIndex::new(None);
        idx.discover(&home);
        let files = idx.session_files(SID).unwrap();
        assert_eq!(
            files.main.as_deref(),
            Some(b.join(format!("{SID}.jsonl")).as_path())
        );
        // Subagents are found in the other dir.
        assert!(files.subagents.contains_key("z9"));
        assert_eq!(
            idx.transcript_path(SID),
            Some(b.join(format!("{SID}.jsonl")))
        );
    }

    #[test]
    fn live_large_files_bootstrap_from_a_tail_window_then_complete() {
        let tmp = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let proj = tmp.path().join("projects/-p");
        std::fs::create_dir_all(&proj).unwrap();
        let main = proj.join(format!("{SID}.jsonl"));
        // ~9 MB: bigger than the tail window.
        let line = asst("m", 1);
        let mut text = String::with_capacity(9 * 1024 * 1024 + line.len());
        let mut i = 0;
        while (text.len() as u64) < TAIL_WINDOW + 1024 * 1024 {
            text += &asst(&format!("m{i}"), 1);
            i += 1;
        }
        std::fs::write(&main, &text).unwrap();
        let idx = TranscriptIndex::new(None);
        idx.discover(&home);
        idx.ensure(SID, true);
        let (complete, partial_msgs) = idx
            .with_main(SID, |f| (f.is_complete(), f.agg.usage.total().messages))
            .unwrap();
        assert!(!complete);
        assert!(partial_msgs < i as u64);
        assert_eq!(idx.pending_jobs(), 1);
        idx.drain_jobs_blocking();
        let (complete, msgs) = idx
            .with_main(SID, |f| (f.is_complete(), f.agg.usage.total().messages))
            .unwrap();
        assert!(complete);
        assert_eq!(msgs, i as u64);
        // Nothing new: no advance even though the index was replaced.
        assert!(idx.update(std::slice::from_ref(&main)).is_empty());
    }

    #[test]
    fn a_live_tail_window_knows_ultracode_before_the_full_pass() {
        let tmp = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let proj = tmp.path().join("projects/-p");
        std::fs::create_dir_all(&proj).unwrap();
        let main = proj.join(format!("{SID}.jsonl"));
        let prompt = |ts: &str| {
            format!(
                r#"{{"type":"user","timestamp":"{ts}","version":"2.1.284","origin":{{"kind":"human"}},"promptSource":"sdk","message":{{"role":"user","content":"go on"}}}}"#
            ) + "\n"
        };
        // Switched on long ago (more than the tail window back)…
        let mut text = prompt("2026-09-25T09:00:00.000Z")
            + r#"{"type":"attachment","uuid":"u1","timestamp":"2026-09-25T09:00:00.000Z","attachment":{"type":"ultra_effort_enter","reminderType":"full"}}"#
            + "\n";
        let mut i = 0;
        while (text.len() as u64) < TAIL_WINDOW + 1024 * 1024 {
            text += &asst(&format!("m{i}"), 1);
            i += 1;
        }
        // …and confirmed by a message in the window that wrote no marker.
        text += &prompt("2026-09-25T10:00:05.000Z");
        text += &asst("last", 1);
        std::fs::write(&main, &text).unwrap();
        let idx = TranscriptIndex::new(None);
        idx.discover(&home);
        idx.ensure(SID, true);
        let at = agg::parse_ts(Some("2026-09-25T10:00:05.000Z"));
        let now = idx
            .with_main(SID, |f| (f.is_complete(), f.agg.ultra.state.clone()))
            .unwrap();
        assert!(!now.0, "still the tail window");
        let state = now.1.unwrap();
        assert_eq!((state.on, state.at, state.marker), (Some(true), at, false));
        // The full pass says the same.
        idx.drain_jobs_blocking();
        let full = idx
            .with_main(SID, |f| (f.is_complete(), f.agg.ultra.state.clone()))
            .unwrap();
        assert!(full.0);
        assert_eq!(full.1, Some(state));
    }

    #[test]
    fn checkpoints_persist_and_resume_without_rescanning() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let (main, _) = layout(tmp.path());
        {
            let idx = TranscriptIndex::new(Some(data.path()));
            idx.load_cache();
            idx.discover(&home);
            idx.queue_all();
            idx.drain_jobs_blocking();
            assert!(idx.persist(true));
        }
        let cache = data.path().join("index-cache.json");
        assert!(cache.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&cache).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // Append, then restart: the checkpoint is adopted and only the new
        // bytes are read.
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&main)
            .unwrap();
        f.write_all(asst("m2", 7).as_bytes()).unwrap();
        f.flush().unwrap();
        let idx = TranscriptIndex::new(Some(data.path()));
        idx.load_cache();
        idx.discover(&home);
        idx.ensure(SID, false);
        // Adopted from the checkpoint (no job needed for the main file).
        let before = idx.with_main(SID, |f| f.offset).unwrap();
        assert!(before > 0);
        let adv = idx.update(std::slice::from_ref(&main));
        assert_eq!(adv.len(), 1, "only the appended line is new");
        assert_eq!(idx.with_main(SID, |f| f.agg.usage.total().output), Some(17));
        // A corrupt cache is ignored.
        std::fs::write(&cache, "{not json").unwrap();
        let idx = TranscriptIndex::new(Some(data.path()));
        idx.load_cache();
        idx.discover(&home);
        idx.ensure(SID, false);
        assert!(idx.pending_jobs() > 0);
    }

    #[test]
    fn checkpoints_of_pruned_transcripts_are_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(tmp.path());
        let (main, sdir) = layout(tmp.path());
        {
            let idx = TranscriptIndex::new(Some(data.path()));
            idx.load_cache();
            idx.discover(&home);
            idx.queue_all();
            idx.drain_jobs_blocking();
            assert!(idx.persist(true));
        }
        let cache = data.path().join("index-cache.json");
        let cached = || -> Vec<PathBuf> {
            let c: CacheFile = serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
            c.files.into_iter().map(|f| f.path).collect()
        };
        assert!(cached().contains(&main));
        // Claude Code prunes the transcript; the next run drops its
        // checkpoints on the first discovery and rewrites the cache.
        std::fs::remove_file(&main).unwrap();
        std::fs::remove_dir_all(&sdir).unwrap();
        let idx = TranscriptIndex::new(Some(data.path()));
        idx.load_cache();
        idx.discover(&home);
        assert!(idx.persist(true), "pruning marks the cache dirty");
        assert!(cached().is_empty());
        // So does one deleted in this very run.
        layout(tmp.path());
        idx.discover(&home);
        idx.queue_all();
        idx.drain_jobs_blocking();
        assert!(idx.persist(true));
        assert!(cached().contains(&main));
        std::fs::remove_file(&main).unwrap();
        std::fs::remove_dir_all(&sdir).unwrap();
        idx.discover(&home);
        assert!(idx.persist(true), "its last prompt does not stay there");
        assert!(cached().is_empty());
    }

    /// Two homes, the session in the first: (default, work, homes).
    fn two_homes(base: &Path) -> (PathBuf, PathBuf, Vec<(String, ClaudeHome)>) {
        let default = base.join("default");
        let work = base.join("work");
        std::fs::create_dir_all(work.join("projects")).unwrap();
        layout(&default);
        let homes = vec![
            ("default".to_string(), ClaudeHome::with_base(&default)),
            (
                "acc_0123456789ab".to_string(),
                ClaudeHome::for_account_dir(&work),
            ),
        ];
        (default, work, homes)
    }

    /// A move's rescan (or a lookup) runs discovery and nothing else: what it
    /// finds must still be indexed, or a moved session shows no title and no
    /// messages until the app restarts.
    #[test]
    fn a_discovery_queues_what_it_finds_and_follows_a_move() {
        let tmp = tempfile::tempdir().unwrap();
        let (default, work, homes) = two_homes(tmp.path());
        let idx = TranscriptIndex::new(None);
        idx.discover_homes(&homes);
        assert!(
            idx.pending_jobs() > 0,
            "queued without anyone calling ensure"
        );
        idx.drain_jobs_blocking();
        assert_eq!(idx.with_main(SID, |f| f.agg.usage.total().output), Some(10));

        // The session moves to Work (as a transfer renames it there).
        let from = default.join(format!("projects/-p-app/{SID}.jsonl"));
        let to = work.join(format!("projects/-p-app/{SID}.jsonl"));
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::rename(&from, &to).unwrap();
        idx.discover_homes(&homes);
        idx.drain_jobs_blocking();
        assert_eq!(idx.transcript_path(SID).as_deref(), Some(to.as_path()));
        assert_eq!(idx.account_of(SID).as_deref(), Some("acc_0123456789ab"));
        assert_eq!(
            idx.with_main(SID, |f| f.agg.usage.total().output),
            Some(10),
            "indexed where it is now"
        );

        // And back (an undo).
        std::fs::rename(&to, &from).unwrap();
        idx.discover_homes(&homes);
        idx.drain_jobs_blocking();
        assert_eq!(idx.transcript_path(SID).as_deref(), Some(from.as_path()));
        assert_eq!(idx.with_main(SID, |f| f.agg.usage.total().output), Some(10));
    }

    /// A job that ran while discovery dropped its file (moved away) installs
    /// nothing: the stale entry would shadow the file if it came back.
    #[test]
    fn a_job_for_a_file_that_moved_away_installs_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let (default, work, homes) = two_homes(tmp.path());
        let idx = TranscriptIndex::new(None);
        idx.discover_homes(&homes);
        let from = default.join(format!("projects/-p-app/{SID}.jsonl"));
        let job = std::iter::from_fn(|| idx.next_job())
            .find(|j| j.path == from)
            .expect("the main transcript's job");
        // It moves while the worker holds the job.
        let to = work.join(format!("projects/-p-app/{SID}.jsonl"));
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&from, &to).unwrap();
        let fi = run_job(&job);
        std::fs::remove_file(&from).unwrap();
        idx.discover_homes(&homes);
        idx.install(fi);
        assert!(idx.with_file(&from, |_| ()).is_none(), "no stale entry");
        idx.drain_jobs_blocking();
        assert_eq!(idx.transcript_path(SID).as_deref(), Some(to.as_path()));
        assert_eq!(idx.with_main(SID, |f| f.agg.usage.total().output), Some(10));
    }
}
