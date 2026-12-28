//! Deleting for good what a client deletes (docs/CLAUDE-API.md "Deleting a
//! conversation's files"). On a server started with `deleteFiles`, `DELETE
//! /v1/conversations/{id}` takes Claude Code's own files of the conversation
//! too — its transcript and its temporary files, the copies of the pictures
//! it was sent among them — and so goes one that never answered, which no
//! client can name. Without an undo copy ([`erase`]).
//!
//! Which ones are still to go is kept in [`FILE`] (0600, ids only) from
//! before the client hears of it until they are gone: a process that takes
//! its time to end, a backup that runs or a restart only delays it. A look
//! that finds nothing is not the end of it: Claude Code writes the whole
//! conversation again when it ends in the middle of it, and one closed in its
//! first second begins to write after that (verified on CLI 2.1.354). So it
//! is looked for again and again, and gone once nothing was found for
//! [`SURE`]. The ones whose first answer is awaited are kept there too:
//! Mother Claude stopping before it leaves files no record names.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::Notify;

use crate::claude::model::NoticeLevel;
use crate::claude::registry::now_ms;
use crate::claude::transfer::erase::{self, Look};
use crate::claude::transfer::ops;
use crate::server::devices::audit::AuditEntry;
use crate::state::AppState;

/// What is still to go, in the app data dir.
pub const FILE: &str = "api-deletions.json";
/// The variable that turns it on for the main server its environment starts.
pub const DELETE_ENV: &str = "MOTHER_CLAUDE_API_DELETE_FILES";
/// One that could not go yet is looked at again after this, then ever later.
const FIRST: Duration = Duration::from_millis(500);
const LAST: Duration = Duration::from_secs(5 * 60);
/// Nothing of it is left: it is looked for again after this, and counts as
/// gone once there was nothing for so long. The Agent SDK ends a closed
/// conversation's process within 7 s.
const AGAIN: Duration = Duration::from_secs(15);
pub const SURE: Duration = Duration::from_secs(60);

/// Whether this process's environment turns it on ([`DELETE_ENV`]): only a
/// plain yes does. A settings file for Docker keeps what follows a value (`0
/// # off`), and this cannot be undone.
pub fn from_env() -> bool {
    std::env::var(DELETE_ENV).is_ok_and(|v| says_yes(&v))
}

fn says_yes(value: &str) -> bool {
    ["1", "true", "on", "yes"].contains(&value.trim().to_ascii_lowercase().as_str())
}

/// One whose files are to go.
#[derive(Debug, Clone)]
struct Waiting {
    /// When its client deleted it.
    since: i64,
    /// The next look at it, and how long after that one the next is.
    due: Instant,
    pause: Duration,
    /// Nothing of it was left at a look, since then.
    gone: Option<Instant>,
}

impl Waiting {
    fn since(at: i64) -> Self {
        Self {
            since: at,
            due: Instant::now(),
            pause: FIRST,
            gone: None,
        }
    }
}

#[derive(Debug, Default)]
struct Lists {
    waiting: BTreeMap<String, Waiting>,
    /// Those whose first answer is awaited, since when.
    begun: BTreeMap<String, i64>,
    /// Those an earlier run awaited when it stopped.
    before: BTreeMap<String, i64>,
}

/// The conversations whose files are to go.
#[derive(Debug, Default)]
pub struct Purges {
    path: Option<PathBuf>,
    lists: Mutex<Lists>,
    /// A task goes through them.
    running: AtomicBool,
    more: Notify,
    /// [`SURE`], unless set (milliseconds).
    sure: AtomicU64,
    /// When this run read the list.
    started: i64,
}

fn read_list(kept: Option<&Value>, name: &str) -> BTreeMap<String, i64> {
    kept.and_then(|v| v.get(name)?.as_object())
        .into_iter()
        .flatten()
        .filter(|(id, _)| crate::claude::ids::is_session_id(id))
        .map(|(id, at)| (id.clone(), at.as_i64().unwrap_or_default()))
        .collect()
}

impl Purges {
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let kept: Option<Value> = path.as_deref().and_then(crate::persist::read_json);
        let waiting = read_list(kept.as_ref(), "conversations");
        Self {
            path,
            lists: Mutex::new(Lists {
                waiting: (waiting.into_iter())
                    .map(|(id, at)| (id, Waiting::since(at)))
                    .collect(),
                before: read_list(kept.as_ref(), "begun"),
                begun: BTreeMap::new(),
            }),
            started: now_ms(),
            ..Self::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Lists> {
        self.lists.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Those still to go.
    pub fn waiting(&self) -> Vec<String> {
        self.lock().waiting.keys().cloned().collect()
    }

    /// How many are still to go, and since when the oldest is — in this run:
    /// none could go while Mother Claude did not run.
    pub fn left(&self) -> Option<(usize, i64)> {
        let lists = self.lock();
        let oldest = lists.waiting.values().map(|w| w.since).min()?;
        Some((lists.waiting.len(), oldest.max(self.started)))
    }

    fn sure(&self) -> Duration {
        match self.sure.load(Ordering::Relaxed) {
            0 => SURE,
            ms => Duration::from_millis(ms),
        }
    }

    /// Counts one as gone after `sure` instead of [`SURE`] (a test's).
    pub fn set_sure(&self, sure: Duration) {
        let ms = u64::try_from(sure.as_millis()).unwrap_or(u64::MAX);
        self.sure.store(ms.max(1), Ordering::Relaxed);
    }

    /// Writes them down; `surely`: on the disk before it returns.
    fn save(&self, lists: &Lists, surely: bool) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let waiting: BTreeMap<&String, i64> =
            lists.waiting.iter().map(|(id, w)| (id, w.since)).collect();
        let begun: BTreeMap<&String, &i64> = lists.before.iter().chain(&lists.begun).collect();
        if waiting.is_empty() && begun.is_empty() {
            return match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let mut kept = json!({ "conversations": waiting });
        if !begun.is_empty() {
            kept["begun"] = json!(begun);
        }
        match surely {
            true => crate::persist::write_json_private(path, &kept),
            false => super::store::write_private(path, kept.to_string().as_bytes()),
        }
    }

    /// Changes them; what cannot be written down is only known to this run.
    fn change(&self, f: impl FnOnce(&mut Lists) -> bool) {
        let mut lists = self.lock();
        if !f(&mut lists) {
            return;
        }
        if let Err(e) = self.save(&lists, false) {
            tracing::warn!(error = %e, "could not save which API conversations are still to be deleted");
        }
    }

    /// `id`'s files are to go: known from now on, also after a restart.
    /// `Err`: that could not be written down, and they stay.
    pub fn add(&self, id: &str) -> std::io::Result<()> {
        let mut lists = self.lock();
        let at = Waiting::since(now_ms());
        let had = lists.waiting.insert(id.to_string(), at).is_some();
        let begun = lists.begun.remove(id);
        let saved = self.save(&lists, true);
        if saved.is_err() {
            if !had {
                lists.waiting.remove(id);
            }
            lists.begun.extend(begun.map(|at| (id.to_string(), at)));
        }
        saved
    }

    /// `id` begins: should this run end before it answered, its files go.
    pub fn begin(&self, id: &str) {
        self.change(|l| l.begun.insert(id.to_string(), now_ms()).is_none());
    }

    /// `id` has an answer, and its record is kept: its client can name it.
    pub fn answered(&self, id: &str) {
        self.change(|l| l.begun.remove(id).is_some());
    }

    /// The ones an earlier run began and never answered are to go; the ones
    /// `known` names were answered after all.
    fn settle_before(&self, known: impl Fn(&str) -> bool) {
        self.change(|l| {
            let before = std::mem::take(&mut l.before);
            let any = !before.is_empty();
            for (id, at) in before {
                if !known(&id) {
                    l.waiting.entry(id).or_insert_with(|| Waiting::since(at));
                }
            }
            any
        });
    }

    /// The ones to look at now.
    fn due(&self) -> Vec<String> {
        let now = Instant::now();
        let lists = self.lock();
        let due = lists.waiting.iter().filter(|(_, w)| w.due <= now);
        due.map(|(id, _)| id.clone()).collect()
    }

    /// When the next look is due (`None`: nothing waits).
    fn next(&self) -> Option<Instant> {
        self.lock().waiting.values().map(|w| w.due).min()
    }

    /// Nothing of `id` is left now (`removed`: this look took the last of
    /// it). Whether that has been so for long enough: it is off the list.
    fn is_gone(&self, id: &str, removed: bool) -> bool {
        let sure = self.sure();
        let mut done = false;
        self.change(|l| {
            let Some(w) = l.waiting.get_mut(id) else {
                return false;
            };
            let now = Instant::now();
            let since = match w.gone {
                Some(at) if !removed => at,
                _ => now,
            };
            done = now.duration_since(since) >= sure;
            w.gone = Some(since);
            w.due = (since + sure).min(now + AGAIN);
            done && l.waiting.remove(id).is_some()
        });
        done
    }

    /// `id` could not go yet: later, and ever later.
    fn later(&self, id: &str) {
        if let Some(w) = self.lock().waiting.get_mut(id) {
            w.gone = None;
            w.due = Instant::now() + w.pause;
            w.pause = (w.pause * 2).min(LAST);
        }
    }

    /// `id` stays after all.
    fn keep(&self, id: &str) {
        self.change(|l| l.waiting.remove(id).is_some());
    }
}

/// What an earlier run left: the ones still to go, and those it stopped in
/// before their first answer, which no record names.
pub async fn resume(state: &AppState) {
    let st = state.clone();
    let settled = tokio::task::spawn_blocking(move || {
        let api = &st.bridge.api;
        let known = |id: &str| super::admin::find(&st, id).is_some();
        // Its client was told, or was about to be: the record goes with it.
        for id in api.purges.waiting().iter().filter(|id| known(id)) {
            api.forget(id);
        }
        api.purges.settle_before(known);
    });
    let _ = settled.await;
    kick(state);
}

/// Goes through what waits, in a task of its own: each at once, and again
/// until it is surely gone.
pub fn kick(state: &AppState) {
    let purges = &state.bridge.api.purges;
    purges.more.notify_one();
    if purges.next().is_none() || purges.running.swap(true, Ordering::SeqCst) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let purges = &state.bridge.api.purges;
        loop {
            let mut gone = Vec::new();
            for id in purges.due() {
                if look(&state, &id).await {
                    gone.push(id);
                }
            }
            if !gone.is_empty() {
                crate::bridge::forget_deleted(&state, &gone).await;
                ops::rediscover(&state).await;
            }
            let Some(next) = purges.next() else {
                purges.running.store(false, Ordering::SeqCst);
                // One that came just now found this task still running.
                if purges.next().is_none() || purges.running.swap(true, Ordering::SeqCst) {
                    return;
                }
                continue;
            };
            tokio::select! {
                () = tokio::time::sleep_until(next.into()) => {}
                () = purges.more.notified() => {}
            }
        }
    });
}

/// One look at one of them; whether something of it went.
async fn look(state: &AppState, id: &str) -> bool {
    let purges = &state.bridge.api.purges;
    let look = match erase::erase(state, id).await {
        Ok(look) => look,
        Err(e) => {
            tracing::warn!(conversation = %id, error = %e, "a deleted API conversation's files stay for now");
            purges.later(id);
            return false;
        }
    };
    match look {
        Look::Removed | Look::Nothing => {
            if purges.is_gone(id, look == Look::Removed) {
                state.devices.audit.record(AuditEntry {
                    action: "data.delete".into(),
                    detail: Some(json!({ "sessions": 1, "undo": false, "apiConversation": id })),
                    ..AuditEntry::now()
                });
            }
        }
        Look::Runs => {
            tracing::debug!(conversation = %id, "a deleted API conversation still runs");
            purges.later(id);
        }
        Look::Theirs => {
            tracing::warn!(conversation = %id, "a deleted API conversation stays: somebody else went on with it");
            crate::server::ws::publish_notice(
                state,
                NoticeLevel::Info,
                "An app deleted a conversation of its API server, but somebody went on with it \
                 since: it stays, with the work in it.",
                Some(id),
            );
            purges.keep(id);
        }
    }
    look == Look::Removed
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-4333-8444-555555555555";
    const OTHER: &str = "22222222-2222-4333-8444-555555555555";

    #[test]
    fn what_is_to_go_outlives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let load = || Purges::load(Some(dir.path()));
        let purges = load();
        assert!(purges.waiting().is_empty() && !file.exists());
        purges.add(ID).unwrap();
        assert_eq!(load().waiting(), [ID]);
        assert_eq!(load().left().map(|(n, _)| n), Some(1));
        purges.keep(ID);
        assert!(!file.exists(), "nothing waits, nothing is kept");

        // One that waited while Mother Claude was off is late only by what it
        // takes from here on.
        let before = now_ms();
        let old = json!({ "conversations": { ID: 1_000 } });
        std::fs::write(&file, old.to_string()).unwrap();
        let (n, since) = load().left().unwrap();
        assert!(n == 1 && since >= before, "{since}");

        // Entries that name no conversation are left out, never followed.
        let odd = json!({ "conversations": { "../x": 1, ID: "soon" }, "more": 1 });
        std::fs::write(&file, odd.to_string()).unwrap();
        assert_eq!(load().waiting(), [ID]);
        std::fs::write(&file, "not json").unwrap();
        assert!(load().waiting().is_empty());
    }

    /// Mother Claude stopping before a first answer: nothing else names that
    /// conversation. One that was answered has its record.
    #[test]
    fn one_that_was_never_answered_goes_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        let load = || Purges::load(Some(dir.path()));
        let purges = load();
        purges.begin(ID);
        purges.answered(ID);
        assert!(!file.exists());
        purges.begin(ID);
        purges.begin(OTHER);
        assert!(purges.waiting().is_empty(), "it may still answer");

        let next = load();
        assert!(next.waiting().is_empty());
        // Another one that begins meanwhile loses none of them.
        next.begin("33333333-2222-4333-8444-555555555555");
        assert_eq!(load().lock().before.len(), 3);
        next.settle_before(|id| id == OTHER);
        assert_eq!(next.waiting(), [ID]);
        assert_eq!(load().waiting(), [ID]);
        // One that failed is to go, and no longer awaited.
        purges.add(OTHER).unwrap();
        assert_eq!(purges.lock().begun.len(), 1);
    }

    /// Gone is what stays gone: a process writes its last lines as it ends.
    #[test]
    fn a_look_that_finds_nothing_is_repeated() {
        let purges = Purges::default();
        purges.add(ID).unwrap();
        assert_eq!(purges.due(), [ID]);
        purges.later(ID);
        assert!(purges.due().is_empty());
        assert!(!purges.is_gone(ID, true), "just now");
        let next = purges.next().unwrap() - Instant::now();
        assert!(next > AGAIN / 2 && next <= AGAIN, "{next:?}");
        assert!(!purges.is_gone(ID, false), "nor a moment later");
        purges.set_sure(Duration::from_millis(40));
        std::thread::sleep(Duration::from_millis(50));
        assert!(!purges.is_gone(ID, true), "something was there again");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(purges.due(), [ID]);
        assert!(purges.is_gone(ID, false));
        assert!(purges.waiting().is_empty() && purges.next().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_written_down_is_no_promise() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        std::fs::create_dir(&data).unwrap();
        let purges = Purges::load(Some(&data));
        let mode = |m| std::fs::set_permissions(&data, PermissionsExt::from_mode(m)).unwrap();
        mode(0o500);
        let refused = purges.add(ID);
        mode(0o700);
        assert!(refused.is_err());
        assert!(purges.waiting().is_empty());
        purges.add(ID).unwrap();
        assert_eq!(purges.waiting(), [ID]);
    }

    /// Docker's settings file keeps what follows a value.
    #[test]
    fn only_a_plain_yes_turns_it_on() {
        for yes in ["1", " true ", "ON", "yes"] {
            assert!(says_yes(yes), "{yes}");
        }
        for no in ["", "0", "0      # 1 = for good", "1 # on", "false", "2"] {
            assert!(!says_yes(no), "{no}");
        }
    }
}
