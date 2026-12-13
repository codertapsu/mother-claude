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
//! **Who takes it.** A new conversation with those settings that begins on
//! that server (never a fork or a resume, which start from a transcript): it
//! gets the id the process was started with, and its process is the ready
//! one. A process the conversation could not use is let go and the
//! conversation starts as before. Each API server has a room of its own: one
//! server's clients never take, nor put out, another server's.
//!
//! **When it closes.** When nobody asked for its settings in [`IDLE`], when
//! the host stops, when its account's sign-in fails (none for that account
//! until a turn works again) and when its server stops.
//!
//! **Where it waits.** `<app data>/api-spares`, an empty folder of ours:
//! Claude Code moves to the conversation's folder when it takes it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state::AppState;

/// The folder under the app data dir ready processes wait in.
pub const PARK_DIR: &str = "api-spares";
/// How many are kept at most when `MOTHER_CLAUDE_API_SPARES` does not say.
pub const DEFAULT_LIMIT: usize = 2;
/// The variable that sets how many are kept (`0`: none).
pub const LIMIT_ENV: &str = "MOTHER_CLAUDE_API_SPARES";
/// How many requests with the same settings before one is kept for them.
pub const WANTED: u32 = 2;
/// One whose settings nobody asked for in this long is closed.
pub const IDLE: Duration = Duration::from_secs(60 * 60);
/// A start that failed is not tried again for these settings for this long.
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
    pub options: Value,
}

impl Want {
    /// None when `account` is not one.
    pub fn new(state: &AppState, server: &str, account: &str, options: Value) -> Option<Self> {
        Some(Self {
            key: key_for(state, server, account, &options)?,
            server: server.to_string(),
            account: account.to_string(),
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
    /// Settings whose process could not start, and when.
    failed: HashMap<String, Instant>,
    /// Accounts whose sign-in failed: none for them until a turn works.
    held: HashSet<String>,
    /// Bumped when every process went (the host stopped): a start asked
    /// before is not kept.
    epoch: u64,
}

/// The ready processes and what decides them.
#[derive(Debug)]
pub struct Spares {
    /// Where they wait; none, none kept.
    park: Option<PathBuf>,
    limit: AtomicUsize,
    inner: Mutex<Inner>,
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
        Self {
            park,
            limit: AtomicUsize::new(limit_from(std::env::var(LIMIT_ENV).ok().as_deref())),
            inner: Mutex::new(Inner::default()),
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
    /// its id, which the conversation takes.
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
    /// next new conversation with them, when they were asked for before.
    pub fn wanted(&self, state: &AppState, want: Want) {
        let limit = self.limit();
        let Some(park) = self.park.clone() else {
            return;
        };
        if limit == 0 {
            return;
        }
        let now = Instant::now();
        let (id, put_out, epoch) = {
            let mut inner = lock(&self.inner);
            let w = inner.wanted.entry(want.key.clone()).or_insert(Wanted {
                times: 0,
                last: now,
            });
            w.times = w.times.saturating_add(1);
            w.last = now;
            if w.times < WANTED
                || inner.parked.contains_key(&want.key)
                || inner.starting.contains_key(&want.key)
                || inner.held.contains(&want.account)
                || inner
                    .failed
                    .get(&want.key)
                    .is_some_and(|at| now.duration_since(*at) < RETRY_AFTER)
            {
                return;
            }
            let mut put_out = None;
            let kept = inner
                .parked
                .values()
                .filter(|p| p.server == want.server)
                .count()
                + inner
                    .starting
                    .values()
                    .filter(|s| s.server == want.server)
                    .count();
            if kept >= limit {
                // This server's one whose settings were asked for longest
                // ago goes; another server's are never touched.
                let oldest = inner
                    .parked
                    .iter()
                    .filter(|(_, p)| p.server == want.server)
                    .min_by_key(|(k, _)| inner.wanted.get(*k).map(|w| w.last))
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => put_out = inner.parked.remove(&k).map(|p| p.id),
                    // All of them are starting.
                    None => return,
                }
            }
            let id = uuid::Uuid::new_v4().to_string();
            inner.starting.insert(
                want.key.clone(),
                Starting {
                    id: id.clone(),
                    server: want.server.clone(),
                    account: want.account.clone(),
                },
            );
            (id, put_out, inner.epoch)
        };
        if let Some(old) = put_out {
            close(state, old);
        }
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
                // Let go meanwhile (its account failed, the host stopped).
                Ok(_) => close(&state, id),
                Err(e) => {
                    tracing::info!("could not start a ready Claude Code: {e}");
                    // It may still be starting in the host.
                    close(&state, id);
                }
            }
        });
    }

    /// A ready process died.
    pub fn exited(&self, id: &str) {
        let mut inner = lock(&self.inner);
        inner.parked.retain(|_, p| p.id != id);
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
    /// asked for in [`IDLE`] go, as do ones handed to a conversation that
    /// never opened; what is remembered of old settings is forgotten.
    pub fn sweep(&self, state: &AppState, now: Instant) {
        let ids: Vec<String> = {
            let mut inner = lock(&self.inner);
            let idle = |w: Option<&Wanted>| w.is_none_or(|w| now.duration_since(w.last) >= IDLE);
            let keys: Vec<String> = inner
                .parked
                .keys()
                .filter(|k| idle(inner.wanted.get(*k)))
                .cloned()
                .collect();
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
        s.clear();
        assert!(lock(&s.inner).taken.is_empty());
    }
}
