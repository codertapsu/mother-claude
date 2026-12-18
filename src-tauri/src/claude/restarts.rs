//! Sessions a restart stopped: the ones that were running when the computer
//! or Mother Claude restarted. They stay in the session list (its *Stopped
//! by a restart* group, `SessionSummary::restart`) until someone continues
//! or dismisses them, or — when the person chose a number of days in
//! Settings › Session list — until that many days have passed.
//!
//! Mother Claude remembers which sessions run (the monitor's every cycle,
//! [`note_cycle`]) in `<app data dir>/restarts.json` (0600, atomic, read
//! entry by entry), written only when that changes. Its first look after it
//! starts decides what the previous run left:
//!
//! * **The computer restarted** (its boot time moved): every session that
//!   was running when Mother Claude last wrote, or that stopped in the
//!   [`GRACE_MS`] before that (a shutdown ends the terminals first), and
//!   does not run now.
//! * **Only Mother Claude restarted** (quit, updated, crashed): only the
//!   sessions whose process was Mother Claude's (owned, or left over by an
//!   earlier run): the others ran on without it, and one that ended
//!   meanwhile ended by itself.
//!
//! While it runs, a process an earlier run left behind (it can only be taken
//! over, `ControlCaps::take_over`) that ends is marked at once: its pipes
//! went with that run, so it stopped because of it.
//!
//! Never marked: the HTTP API's conversations (their clients send each
//! turn), sessions a running team holds (its launcher starts them again),
//! sessions in our data folder (the usage helper, the API's ready processes,
//! another computer's runs, tasks and roles) and sessions that live on
//! another computer. A mark goes when its session runs again, when it is
//! dismissed (`routes::restarts`), when its days are up, or when its
//! transcript is gone.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::model::{RestartCause, RestartStop, SessionSummary};
use crate::claude::ids;
use crate::state::AppState;

/// A session that stopped this long before Mother Claude last wrote still
/// counts as running then: a shutdown quits the terminals and editors first.
pub const GRACE_MS: i64 = 2 * 60 * 1000;
/// At most this many marks: past it, the oldest go.
pub const MAX_MARKS: usize = 500;
/// The longest a mark may be kept for when the person chooses a number of
/// days (by default it is kept until continued or dismissed).
pub const MAX_KEEP_DAYS: u32 = 365;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The boot time moves a little with the clock; a restart moves it by far
/// more.
const BOOT_SLACK_MS: i64 = 60 * 1000;
const FILE: &str = "restarts.json";

/// A session that runs now, as the monitor sees it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Running {
    pub id: String,
    /// Its process is Mother Claude's: it stops when Mother Claude does.
    pub owned: bool,
    /// Its process outlived an earlier run of Mother Claude (it can only be
    /// taken over).
    pub left_over: bool,
    /// What it runs with, for a *Continue* as it ran.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
}

/// What the monitor saw in one cycle.
#[derive(Debug)]
pub struct Look<'a> {
    /// Every session that runs now.
    pub live: &'a HashSet<String>,
    /// The ones to remember (the person's own sessions that run now).
    pub running: Vec<Running>,
    /// Sessions a running team holds: never marked.
    pub held: &'a HashSet<String>,
    /// Every session the list knows, on a sweep: a mark of one it no longer
    /// knows goes.
    pub known: Option<&'a HashSet<String>>,
}

/// `GET /api/restarts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartsView {
    /// Days a mark is kept for; `null`: until continued or dismissed.
    pub keep_days: Option<u32>,
    pub max_keep_days: u32,
    /// The sessions marked now.
    pub count: usize,
}

/// One running session, as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    owned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    left_over: bool,
    /// When it stopped running (it is kept for [`GRACE_MS`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    permission_mode: Option<String>,
}

impl Entry {
    fn of(r: Running) -> Self {
        let (model, effort, permission_mode) = settings(r.model, r.effort, r.permission_mode);
        Entry {
            id: r.id,
            owned: r.owned,
            left_over: r.left_over,
            ended: None,
            model,
            effort,
            permission_mode,
        }
    }

    fn mark(&self, at: i64, cause: RestartCause) -> Mark {
        Mark {
            id: self.id.clone(),
            stop: RestartStop {
                at,
                cause,
                model: self.model.clone(),
                effort: self.effort.clone(),
                permission_mode: self.permission_mode.clone(),
            },
        }
    }
}

/// Only settings a *Continue* takes: a model the CLI accepts, a known
/// effort level and permission mode.
fn settings(
    model: Option<String>,
    effort: Option<String>,
    mode: Option<String>,
) -> (Option<String>, Option<String>, Option<String>) {
    use super::owned::{validate_model, EFFORT_LEVELS, PERMISSION_MODES};
    (
        model.filter(|m| validate_model(m).is_ok_and(|v| v == *m)),
        effort.filter(|e| EFFORT_LEVELS.contains(&e.as_str())),
        mode.filter(|m| PERMISSION_MODES.contains(&m.as_str())),
    )
}

/// A session a restart stopped, as kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    id: String,
    #[serde(flatten)]
    stop: RestartStop,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct OnDisk {
    alive_at: Option<i64>,
    boot_at: Option<i64>,
    running: Vec<Value>,
    stopped: Vec<Value>,
    keep_days: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Out<'a> {
    alive_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    boot_at: Option<i64>,
    running: &'a [Entry],
    stopped: &'a [Mark],
    #[serde(skip_serializing_if = "Option::is_none")]
    keep_days: Option<u32>,
}

/// What the previous run left, until the first look decides it.
#[derive(Debug)]
struct Previous {
    alive_at: i64,
    boot_at: Option<i64>,
    running: Vec<Entry>,
}

impl Previous {
    /// The computer restarted since: its boot time moved (or, from a file
    /// that did not keep it, came after that run's last write).
    fn rebooted(&self, boot_at: Option<i64>) -> bool {
        match (boot_at, self.boot_at) {
            (Some(now), Some(then)) => (now - then).abs() > BOOT_SLACK_MS,
            (Some(now), None) => now > self.alive_at,
            (None, _) => false,
        }
    }
}

#[derive(Debug)]
struct Inner {
    /// This boot's start (epoch ms), when the system says.
    boot_at: Option<i64>,
    previous: Option<Previous>,
    running: Vec<Entry>,
    stopped: Vec<Mark>,
    keep_days: Option<u32>,
}

impl Inner {
    fn expired(&self, m: &Mark, now: i64) -> bool {
        self.keep_days
            .is_some_and(|d| now - m.stop.at > i64::from(d) * DAY_MS)
    }

    /// Drop the marks whose days are up; their ids.
    fn prune_expired(&mut self, now: i64) -> Vec<String> {
        let Some(days) = self.keep_days else {
            return Vec::new();
        };
        let mut gone = Vec::new();
        self.stopped.retain(|m| {
            let keep = now - m.stop.at <= i64::from(days) * DAY_MS;
            if !keep {
                gone.push(m.id.clone());
            }
            keep
        });
        gone
    }

    fn add(&mut self, mark: Mark) -> bool {
        if self.stopped.iter().any(|m| m.id == mark.id) {
            return false;
        }
        self.stopped.push(mark);
        true
    }
}

/// The sessions a restart stopped (AppState: `state.restarts`).
#[derive(Debug)]
pub struct Restarts {
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
}

/// This boot's start (epoch ms), if the system says.
fn boot_now() -> Option<i64> {
    let secs = sysinfo::System::boot_time().ok()?;
    i64::try_from(secs).ok()?.checked_mul(1000)
}

fn valid_keep_days(d: u32) -> bool {
    (1..=MAX_KEEP_DAYS).contains(&d)
}

impl Restarts {
    /// Load from the app data dir (`None`: memory only, for tests).
    pub fn load(data_dir: Option<&Path>) -> Self {
        Self::load_with(data_dir, boot_now())
    }

    /// [`Restarts::load`] with this boot's start given (tests).
    pub fn load_with(data_dir: Option<&Path>, boot_at: Option<i64>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let saved = path
            .as_deref()
            .and_then(crate::persist::read_json::<OnDisk>);
        let mut inner = Inner {
            boot_at,
            previous: None,
            running: Vec::new(),
            stopped: Vec::new(),
            keep_days: None,
        };
        if let Some(saved) = saved {
            inner.keep_days = saved
                .keep_days
                .and_then(|v| v.as_u64())
                .and_then(|d| u32::try_from(d).ok())
                .filter(|d| valid_keep_days(*d));
            for v in saved.stopped {
                match serde_json::from_value::<Mark>(v) {
                    Ok(mut m) if ids::is_session_id(&m.id) => {
                        let (model, effort, mode) =
                            settings(m.stop.model, m.stop.effort, m.stop.permission_mode);
                        m.stop.model = model;
                        m.stop.effort = effort;
                        m.stop.permission_mode = mode;
                        inner.add(m);
                    }
                    _ => tracing::debug!("skipped a restart mark that is not valid"),
                }
            }
            inner.stopped.sort_by_key(|m| m.stop.at);
            let over = inner.stopped.len().saturating_sub(MAX_MARKS);
            inner.stopped.drain(..over);
            let mut running: Vec<Entry> = Vec::new();
            for v in saved.running {
                match serde_json::from_value::<Entry>(v) {
                    Ok(mut e) if ids::is_session_id(&e.id) => {
                        if !running.iter().any(|x| x.id == e.id) {
                            let (model, effort, mode) =
                                settings(e.model.take(), e.effort.take(), e.permission_mode.take());
                            e.model = model;
                            e.effort = effort;
                            e.permission_mode = mode;
                            running.push(e);
                        }
                    }
                    _ => tracing::debug!("skipped a running session that is not valid"),
                }
            }
            if let Some(alive_at) = saved.alive_at {
                inner.previous = Some(Previous {
                    alive_at,
                    boot_at: saved.boot_at,
                    running,
                });
            }
        }
        Self {
            path,
            inner: Mutex::new(inner),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, inner: &Inner, now: i64) {
        let Some(path) = &self.path else {
            return;
        };
        // Until the first look, the file keeps what the previous run left.
        let out = match &inner.previous {
            Some(p) => Out {
                alive_at: p.alive_at,
                boot_at: p.boot_at,
                running: &p.running,
                stopped: &inner.stopped,
                keep_days: inner.keep_days,
            },
            None => Out {
                alive_at: now,
                boot_at: inner.boot_at,
                running: &inner.running,
                stopped: &inner.stopped,
                keep_days: inner.keep_days,
            },
        };
        if let Err(e) = crate::persist::write_json_private(path, &out) {
            tracing::warn!(error = %e, "could not save the sessions a restart stopped");
        }
    }

    /// One look at what runs now; the ids whose mark came or went.
    pub fn observe(&self, now: i64, look: Look<'_>) -> HashSet<String> {
        let mut inner = self.lock();
        let mut changed: HashSet<String> = HashSet::new();
        let mut dirty = false;

        // The first look decides what the previous run left.
        if let Some(prev) = inner.previous.take() {
            dirty = true;
            let rebooted = prev.rebooted(inner.boot_at);
            let cause = if rebooted {
                RestartCause::Computer
            } else {
                RestartCause::App
            };
            for e in &prev.running {
                if look.live.contains(&e.id) || look.held.contains(&e.id) {
                    continue;
                }
                let stopped_then = if rebooted {
                    e.ended.is_none_or(|t| prev.alive_at - t <= GRACE_MS)
                } else {
                    (e.owned || e.left_over) && e.ended.is_none()
                };
                if stopped_then && inner.add(e.mark(now, cause)) {
                    changed.insert(e.id.clone());
                }
            }
            tracing::info!(
                rebooted,
                marked = changed.len(),
                "sessions the restart stopped"
            );
        }

        // A session that runs again is no longer stopped.
        inner.stopped.retain(|m| {
            let runs = look.live.contains(&m.id);
            if runs {
                changed.insert(m.id.clone());
            }
            !runs
        });

        // What runs now.
        let mut seen: HashSet<String> = HashSet::new();
        for r in look.running {
            if !seen.insert(r.id.clone()) {
                continue;
            }
            let fresh = Entry::of(r);
            match inner.running.iter_mut().find(|e| e.id == fresh.id) {
                Some(e) if *e == fresh => {}
                Some(e) => {
                    *e = fresh;
                    dirty = true;
                }
                None => {
                    inner.running.push(fresh);
                    dirty = true;
                }
            }
        }
        let mut gone: Vec<Mark> = Vec::new();
        let before = inner.running.len();
        inner.running.retain_mut(|e| {
            if seen.contains(&e.id) {
                return true;
            }
            match e.ended {
                Some(t) => now - t <= GRACE_MS,
                // It left the ones to remember but runs on (a team took
                // it): nothing to mark.
                None if look.live.contains(&e.id) || look.held.contains(&e.id) => false,
                // A process an earlier run left: its pipes went with that
                // run, and it has now stopped.
                None if e.left_over => {
                    gone.push(e.mark(now, RestartCause::App));
                    false
                }
                None => {
                    e.ended = Some(now);
                    dirty = true;
                    true
                }
            }
        });
        dirty |= inner.running.len() != before;
        for m in gone {
            let id = m.id.clone();
            if inner.add(m) {
                changed.insert(id);
            }
        }

        // Days up, transcripts gone, past the cap.
        changed.extend(inner.prune_expired(now));
        if let Some(known) = look.known {
            inner.stopped.retain(|m| {
                let keep = known.contains(&m.id);
                if !keep {
                    changed.insert(m.id.clone());
                }
                keep
            });
        }
        if inner.stopped.len() > MAX_MARKS {
            inner.stopped.sort_by_key(|m| m.stop.at);
            let over = inner.stopped.len() - MAX_MARKS;
            for m in inner.stopped.drain(..over) {
                changed.insert(m.id);
            }
        }

        if dirty || !changed.is_empty() {
            self.save(&inner, now);
        }
        changed
    }

    /// How a restart stopped session `id`, while it is marked.
    pub fn summary(&self, id: &str, now: i64) -> Option<RestartStop> {
        let inner = self.lock();
        inner
            .stopped
            .iter()
            .find(|m| m.id == id)
            .filter(|m| !inner.expired(m, now))
            .map(|m| m.stop.clone())
    }

    /// Forget the mark of session `id`; whether it had one.
    pub fn dismiss(&self, id: &str) -> bool {
        let mut inner = self.lock();
        let before = inner.stopped.len();
        inner.stopped.retain(|m| m.id != id);
        if inner.stopped.len() == before {
            return false;
        }
        self.save(&inner, now_ms());
        true
    }

    /// Forget every mark; their ids.
    pub fn dismiss_all(&self) -> Vec<String> {
        let mut inner = self.lock();
        let ids: Vec<String> = inner.stopped.drain(..).map(|m| m.id).collect();
        if !ids.is_empty() {
            self.save(&inner, now_ms());
        }
        ids
    }

    /// Days a mark is kept for; `None`: until continued or dismissed.
    pub fn keep_days(&self) -> Option<u32> {
        self.lock().keep_days
    }

    /// Keep marks for `days` (`None`: until continued or dismissed); the ids
    /// whose days are now up. `Err` for a number out of range.
    pub fn set_keep_days(&self, days: Option<u32>, now: i64) -> Result<Vec<String>, String> {
        if days.is_some_and(|d| !valid_keep_days(d)) {
            return Err(format!(
                "Choose between 1 and {MAX_KEEP_DAYS} days, or keep them until dismissed."
            ));
        }
        let mut inner = self.lock();
        if inner.keep_days == days {
            return Ok(Vec::new());
        }
        inner.keep_days = days;
        let gone = inner.prune_expired(now);
        self.save(&inner, now);
        Ok(gone)
    }

    pub fn view(&self, now: i64) -> RestartsView {
        let inner = self.lock();
        RestartsView {
            keep_days: inner.keep_days,
            max_keep_days: MAX_KEEP_DAYS,
            count: inner
                .stopped
                .iter()
                .filter(|m| !inner.expired(m, now))
                .count(),
        }
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The monitor's part, each cycle after the summaries are built: remember
/// what runs, mark what a restart stopped, and put the marks that came or
/// went on this cycle's summaries. `sweep`: the cycle knows every session
/// (marks of ones it no longer knows go).
pub fn note_cycle(
    state: &AppState,
    summaries: &mut [SessionSummary],
    bridge: &HashSet<String>,
    sweep: bool,
) {
    let now = now_ms();
    let held = state.teams.held_sessions();
    let data_dir = state.auth.config_dir.as_deref().and_then(Path::to_str);
    let live: HashSet<String> = summaries
        .iter()
        .filter(|s| s.live)
        .map(|s| s.id.clone())
        .collect();
    let running: Vec<Running> = summaries
        .iter()
        .filter(|s| {
            s.live
                && !bridge.contains(&s.id)
                && !held.contains(&s.id)
                && s.lives_on.is_none()
                && data_dir.is_none_or(|d| !super::paths::is_within_recorded(&s.cwd, d))
        })
        .map(|s| Running {
            id: s.id.clone(),
            owned: s.owned,
            left_over: s.control.take_over,
            model: s.model.as_ref().map(|m| m.id.clone()),
            effort: s.effort.clone(),
            permission_mode: s.permission_mode.clone(),
        })
        .collect();
    let known: Option<HashSet<String>> =
        sweep.then(|| summaries.iter().map(|s| s.id.clone()).collect());
    let changed = state.restarts.observe(
        now,
        Look {
            live: &live,
            running,
            held: &held,
            known: known.as_ref(),
        },
    );
    if changed.is_empty() {
        return;
    }
    for s in summaries.iter_mut().filter(|s| changed.contains(&s.id)) {
        s.restart = if s.live {
            None
        } else {
            state.restarts.summary(&s.id, now)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "0b9f3c1e-2d4a-4f6b-8c7d-9e0f1a2b3c4d";
    const B: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
    const C: &str = "2d3e4f5a-6b7c-4d8e-9f0a-1b2c3d4e5f6a";
    const T0: i64 = 1_800_000_000_000;
    const BOOT: i64 = T0 - 3_600_000;

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| s.to_string()).collect()
    }

    fn run(id: &str, owned: bool) -> Running {
        Running {
            id: id.into(),
            owned,
            model: Some("claude-opus-5-5".into()),
            effort: Some("high".into()),
            permission_mode: Some("acceptEdits".into()),
            ..Default::default()
        }
    }

    /// One look where `live` run and are all to be remembered.
    fn look_at(r: &Restarts, now: i64, live: &[(&str, bool)]) -> HashSet<String> {
        let ids: HashSet<String> = live.iter().map(|(id, _)| id.to_string()).collect();
        let none = HashSet::new();
        r.observe(
            now,
            Look {
                live: &ids,
                running: live.iter().map(|(id, owned)| run(id, *owned)).collect(),
                held: &none,
                known: None,
            },
        )
    }

    #[test]
    fn a_computer_restart_marks_every_session_that_ran() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        assert!(look_at(&r, T0, &[(A, true), (B, false), (C, false)]).is_empty());
        // C stops long before the computer goes down: by itself.
        look_at(&r, T0 + 1_000, &[(A, true), (B, false)]);
        look_at(&r, T0 + 1_000 + GRACE_MS + 1, &[(A, true), (B, false)]);

        // The computer restarts; nothing runs.
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 10 * 60_000));
        let changed = look_at(&again, T0 + 11 * 60_000, &[]);
        assert_eq!(changed, set(&[A, B]));
        let a = again.summary(A, T0 + 11 * 60_000).unwrap();
        assert_eq!(a.cause, RestartCause::Computer);
        assert_eq!(a.at, T0 + 11 * 60_000);
        assert_eq!(a.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(a.effort.as_deref(), Some("high"));
        assert_eq!(a.permission_mode.as_deref(), Some("acceptEdits"));
        assert!(again.summary(C, T0).is_none(), "C ended by itself");

        // The marks survive the next restart too, until dismissed.
        let third = Restarts::load_with(Some(dir.path()), Some(T0 + 10 * 60_000));
        assert!(look_at(&third, T0 + 20 * 60_000, &[]).is_empty());
        assert!(third.summary(A, T0 + 20 * 60_000).is_some());
        assert!(third.dismiss(A));
        assert!(!third.dismiss(A), "gone already");
        let fourth = Restarts::load_with(Some(dir.path()), Some(T0 + 10 * 60_000));
        assert!(fourth.summary(A, T0).is_none());
        assert!(fourth.summary(B, T0).is_some());
    }

    #[test]
    fn a_session_that_stopped_as_the_computer_went_down_counts() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, false), (B, true)]);
        // The terminal quits first: A stops a minute before Mother Claude.
        look_at(&r, T0 + 60_000, &[(B, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 5 * 60_000));
        assert_eq!(look_at(&again, T0 + 6 * 60_000, &[]), set(&[A, B]));
    }

    #[test]
    fn when_only_mother_claude_restarts_only_its_sessions_are_marked() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true), (B, false), (C, false)]);
        // B, a terminal's, ends while Mother Claude is closed; C runs on.
        let again = Restarts::load_with(Some(dir.path()), Some(BOOT + 2_000));
        let changed = look_at(&again, T0 + 60_000, &[(C, false)]);
        assert_eq!(changed, set(&[A]));
        let a = again.summary(A, T0 + 60_000).unwrap();
        assert_eq!(a.cause, RestartCause::App);
        assert!(again.summary(B, T0 + 60_000).is_none());
    }

    #[test]
    fn an_owned_session_stopped_before_mother_claude_quit_is_not_marked() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true), (B, true)]);
        // Someone stops B; Mother Claude quits half a minute later.
        look_at(&r, T0 + 1_000, &[(A, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(BOOT));
        assert_eq!(look_at(&again, T0 + 31_000, &[]), set(&[A]));
    }

    #[test]
    fn a_session_that_runs_again_loses_its_mark() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        look_at(&again, T0 + 120_000, &[]);
        assert!(again.summary(A, T0 + 120_000).is_some());
        assert_eq!(look_at(&again, T0 + 130_000, &[(A, true)]), set(&[A]));
        assert!(again.summary(A, T0 + 130_000).is_none());
    }

    #[test]
    fn a_left_over_process_that_ends_is_marked_at_once() {
        let r = Restarts::load_with(None, Some(BOOT));
        let live = set(&[A]);
        let none = HashSet::new();
        let left = Running {
            left_over: true,
            ..run(A, false)
        };
        r.observe(
            T0,
            Look {
                live: &live,
                running: vec![left],
                held: &none,
                known: None,
            },
        );
        assert_eq!(look_at(&r, T0 + 2_000, &[]), set(&[A]));
        assert_eq!(r.summary(A, T0 + 2_000).unwrap().cause, RestartCause::App);
    }

    #[test]
    fn a_team_held_session_is_never_marked() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true), (B, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        let held = set(&[B]);
        let live = HashSet::new();
        let changed = again.observe(
            T0 + 120_000,
            Look {
                live: &live,
                running: Vec::new(),
                held: &held,
                known: None,
            },
        );
        assert_eq!(changed, set(&[A]));
    }

    #[test]
    fn marks_expire_after_the_days_chosen_and_never_by_default() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        look_at(&again, T0 + 60_000, &[]);
        let year = T0 + 400 * DAY_MS;
        assert_eq!(again.keep_days(), None);
        assert!(again.summary(A, year).is_some(), "kept until dismissed");
        assert_eq!(again.view(year).count, 1);

        assert!(again.set_keep_days(Some(0), year).is_err());
        assert!(again.set_keep_days(Some(MAX_KEEP_DAYS + 1), year).is_err());
        assert_eq!(again.set_keep_days(Some(30), T0 + 10 * DAY_MS), Ok(vec![]));
        assert!(again.summary(A, T0 + 29 * DAY_MS).is_some());
        assert!(
            again.summary(A, T0 + 31 * DAY_MS).is_none(),
            "its days are up"
        );
        assert_eq!(again.view(T0 + 31 * DAY_MS).count, 0);
        // The next look drops it for good.
        assert_eq!(look_at(&again, T0 + 31 * DAY_MS, &[]), set(&[A]));
        let kept = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        assert_eq!(kept.keep_days(), Some(30));
        assert_eq!(kept.view(T0).count, 0);
        assert_eq!(kept.set_keep_days(None, T0), Ok(vec![]));
        assert_eq!(
            Restarts::load_with(Some(dir.path()), None).keep_days(),
            None
        );
    }

    #[test]
    fn fewer_days_drop_the_marks_past_them() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        look_at(&again, T0 + 60_000, &[]);
        assert_eq!(
            again.set_keep_days(Some(7), T0 + 10 * DAY_MS),
            Ok(vec![A.to_string()])
        );
        assert!(again.summary(A, T0 + 10 * DAY_MS).is_none());
    }

    #[test]
    fn dismiss_all_and_gone_transcripts() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true), (B, true), (C, true)]);
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        look_at(&again, T0 + 60_000, &[]);
        // C's transcript is gone: a sweep that no longer knows it drops it.
        let known = set(&[A, B]);
        let none = HashSet::new();
        let changed = again.observe(
            T0 + 70_000,
            Look {
                live: &none,
                running: Vec::new(),
                held: &none,
                known: Some(&known),
            },
        );
        assert_eq!(changed, set(&[C]));
        let all: HashSet<String> = again.dismiss_all().into_iter().collect();
        assert_eq!(all, set(&[A, B]));
        assert!(again.dismiss_all().is_empty());
        assert_eq!(
            Restarts::load_with(Some(dir.path()), None).view(T0).count,
            0
        );
    }

    #[test]
    fn a_bad_entry_is_skipped_and_odd_settings_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            format!(
                r#"{{"aliveAt":{T0},"bootAt":{BOOT},"keepDays":9999,
                  "running":[{{"id":"{A}","owned":true,"model":"--evil","effort":"huge","permissionMode":"bypassPermissions"}},7,{{"id":"nope"}}],
                  "stopped":[{{"id":"{B}","at":5,"cause":"computer","extra":1}},{{"id":"{C}","at":6,"cause":"other"}},"x"]}}"#
            ),
        )
        .unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        assert_eq!(r.keep_days(), None, "out of range: kept until dismissed");
        assert!(r.summary(B, T0).is_some());
        assert!(r.summary(C, T0).is_none(), "an unknown cause is skipped");
        assert_eq!(look_at(&r, T0 + 1_000, &[]), set(&[A]));
        let a = r.summary(A, T0 + 1_000).unwrap();
        assert_eq!(a.cause, RestartCause::App);
        assert_eq!(a.model, None);
        assert_eq!(a.effort, None);
        assert_eq!(a.permission_mode.as_deref(), Some("bypassPermissions"));
    }

    #[test]
    fn past_the_cap_the_oldest_marks_go() {
        let r = Restarts::load_with(None, Some(BOOT));
        let n = MAX_MARKS + 3;
        let ids: Vec<String> = (0..n)
            .map(|i| format!("00000000-0000-4000-8000-{i:012}"))
            .collect();
        let live: HashSet<String> = ids.iter().cloned().collect();
        let none = HashSet::new();
        r.observe(
            T0,
            Look {
                live: &live,
                running: ids
                    .iter()
                    .map(|id| Running {
                        left_over: true,
                        ..run(id, false)
                    })
                    .collect(),
                held: &none,
                known: None,
            },
        );
        let changed = look_at(&r, T0 + 1_000, &[]);
        assert_eq!(changed.len(), n);
        assert_eq!(r.view(T0 + 1_000).count, MAX_MARKS);
    }

    #[test]
    fn until_the_first_look_the_file_keeps_what_the_last_run_left() {
        let dir = tempfile::tempdir().unwrap();
        let r = Restarts::load_with(Some(dir.path()), Some(BOOT));
        look_at(&r, T0, &[(A, true)]);
        // The computer restarts; a dismiss comes before the monitor's
        // first look, and Mother Claude stops again.
        let again = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        assert!(!again.dismiss(B));
        assert!(again.set_keep_days(Some(3), T0 + 61_000).is_ok());
        let third = Restarts::load_with(Some(dir.path()), Some(T0 + 60_000));
        assert_eq!(look_at(&third, T0 + 62_000, &[]), set(&[A]));
        assert_eq!(
            third.summary(A, T0 + 62_000).unwrap().cause,
            RestartCause::Computer
        );
    }
}
