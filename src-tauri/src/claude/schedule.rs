//! Scheduled prompts (Help › Schedule a prompt): a prompt Mother Claude sends
//! a session at a time — once (at a moment, or after a while), every day,
//! every week on chosen days, or by a cron expression ([`cron`]) — with no
//! model and no tokens: the app's own timer, the composer's delivery.
//!
//! * **Kept by the computer the session runs on**: `<app data>/
//!   schedules.json` (0600, atomic, read entry by entry; the prompt's text is
//!   kept, to be sent). Daily, weekly and cron times are that computer's
//!   local time. Another computer's session is scheduled there, through its
//!   proxy (its `control` grant; reading needs `view`).
//! * **Firing** ([`tick`], every 15 s and when one changes): a due prompt
//!   goes through `routes::control::deliver_message` — an owned session's
//!   stream, an HTTP API conversation, tmux, the hooks relay — and an ended
//!   session is continued with it (`owned::continue_as`, with its last mode,
//!   model and effort). It acts with the right of whoever scheduled it
//!   (`dangerous`). Its next time is kept *before* it is sent, so a crash
//!   never sends it twice.
//! * **Waiting**: a session in the middle of a turn (working, starting or
//!   waiting for an answer) gets up to an hour to end it ([`BUSY_WAIT_MS`]),
//!   then the prompt goes anyway (taken at its next step); one the usage
//!   guard holds near a plan limit waits for the pause to end. A time missed
//!   while Mother Claude wasn't running, or the computer slept, still goes
//!   within a day for a one-time prompt and 15 minutes for a repeating one;
//!   later, it is recorded as missed and a repeating one waits for its next
//!   time.
//! * **Records**: each change and each run is an audit line with the
//!   prompt's SHA-256, never its text; `{t:"schedules", session}` tells every
//!   client, and the session's summary carries how many and the next time
//!   (`SessionSummary::scheduled`).

mod cron;
#[cfg(test)]
mod tests;

pub use cron::Cron;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Notify;

use crate::claude::model::{Delivery, ScheduledSummary, SessionStatus, SessionSummary};
use crate::orchestration::launcher::wake;
use crate::server::context::{ClientContext, Principal};
use crate::server::error::ApiError;
use crate::state::AppState;

/// The file, in the app data dir.
pub const FILE: &str = "schedules.json";
/// Its format.
pub const VERSION: u32 = 1;
/// Prompts one session may have.
pub const MAX_PER_SESSION: usize = 50;
/// Prompts kept in all.
pub const MAX_ALL: usize = 500;
/// The longest prompt (bytes), as the composer's.
pub const MAX_PROMPT: usize = 100_000;
/// How long a due prompt waits for a busy session's turn to end.
pub const BUSY_WAIT_MS: i64 = 60 * 60 * 1000;
/// A one-time prompt missed while nothing ran still goes this late.
pub const LATE_ONCE_MS: i64 = 24 * 3600 * 1000;
/// A repeating one, this late.
pub const LATE_REPEAT_MS: i64 = 15 * 60 * 1000;
/// A one-time prompt that ran is kept this long, then forgotten.
pub const KEEP_DONE_MS: i64 = 7 * 24 * 3600 * 1000;
/// How far ahead a one-time prompt may be set.
pub const MAX_AHEAD_MS: i64 = 5 * 366 * 24 * 3600 * 1000;
/// The timer's longest sleep.
pub const TICK: Duration = Duration::from_secs(15);

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

// ─── what a schedule is ──────────────────────────────────────────────────────

/// When it sends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Repeat {
    /// Once, at `at` (epoch ms).
    Once { at: i64 },
    /// Every day at `time` (`HH:MM`, this computer's local time).
    Daily { time: String },
    /// On `days` (0 is Sunday) at `time`.
    Weekly { days: Vec<u8>, time: String },
    /// By a five-field cron expression ([`Cron`]).
    Cron { expr: String },
}

/// `HH:MM` as hours and minutes, or why not.
fn hh_mm(time: &str) -> Result<(u32, u32), String> {
    let bad = || "A time is hours and minutes, such as 09:00.".to_string();
    let (h, m) = time.trim().split_once(':').ok_or_else(bad)?;
    let h: u32 = h.trim().parse().map_err(|_| bad())?;
    let m: u32 = m.trim().parse().map_err(|_| bad())?;
    if h > 23 || m > 59 {
        return Err(bad());
    }
    Ok((h, m))
}

impl Repeat {
    pub fn once(&self) -> bool {
        matches!(self, Repeat::Once { .. })
    }

    /// Its cron form (`None` for a one-time prompt), or why it has none.
    pub fn cron(&self) -> Result<Option<Cron>, String> {
        match self {
            Repeat::Once { .. } => Ok(None),
            Repeat::Daily { time } => {
                let (h, m) = hh_mm(time)?;
                Ok(Some(Cron::at(h, m, None)))
            }
            Repeat::Weekly { days, time } => {
                let (h, m) = hh_mm(time)?;
                if days.is_empty() || days.iter().any(|d| *d > 6) {
                    return Err("Choose at least one day of the week.".into());
                }
                Ok(Some(Cron::at(h, m, Some(days))))
            }
            Repeat::Cron { expr } => Cron::parse(expr).map(Some),
        }
    }

    /// The first time strictly after `after` (epoch ms), in this computer's
    /// local time (`None`: no more).
    pub fn next_after(&self, after: i64) -> Option<i64> {
        match self {
            Repeat::Once { at } => (*at > after).then_some(*at),
            _ => self
                .cron()
                .ok()
                .flatten()
                .and_then(|c| cron::next_local(&c, after)),
        }
    }

    /// As it is kept (a time written `09:00`, days in order, an expression's
    /// spaces folded), or why it can't be.
    pub fn checked(self, now: i64) -> Result<Repeat, String> {
        let r = match self {
            Repeat::Once { at } => {
                if at < now - 60_000 {
                    return Err("That time has passed: choose one ahead.".into());
                }
                if at > now + MAX_AHEAD_MS {
                    return Err("Choose a time within five years.".into());
                }
                Repeat::Once { at: at.max(now) }
            }
            Repeat::Daily { time } => {
                let (h, m) = hh_mm(&time)?;
                Repeat::Daily {
                    time: format!("{h:02}:{m:02}"),
                }
            }
            Repeat::Weekly { mut days, time } => {
                let (h, m) = hh_mm(&time)?;
                days.sort_unstable();
                days.dedup();
                if days.is_empty() || days.iter().any(|d| *d > 6) {
                    return Err("Choose at least one day of the week.".into());
                }
                Repeat::Weekly {
                    days,
                    time: format!("{h:02}:{m:02}"),
                }
            }
            Repeat::Cron { expr } => {
                let expr = expr.split_whitespace().collect::<Vec<_>>().join(" ");
                Cron::parse(&expr)?;
                Repeat::Cron { expr }
            }
        };
        if !r.once() && r.next_after(now).is_none() {
            return Err("It never runs in the next five years.".into());
        }
        Ok(r)
    }
}

/// The next `n` times of `repeat` after `now` (a one-time one has its one
/// time): what a form shows before it is saved.
pub fn next_times(repeat: &Repeat, now: i64, n: usize) -> Vec<i64> {
    let mut next = Vec::new();
    let mut after = now;
    while next.len() < n {
        let Some(t) = (match repeat {
            Repeat::Once { at } => next.is_empty().then_some(*at),
            r => r.next_after(after),
        }) else {
            break;
        };
        next.push(t);
        after = t;
    }
    next
}

/// How a run went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    /// Written to the session now.
    Sent,
    /// It was busy: taken at its next step (or tool call).
    Queued,
    /// Handed over through tmux or the hooks plugin.
    Relayed,
    /// It had ended: continued with the prompt.
    Continued,
    /// It could not be sent (`detail` says why).
    Failed,
    /// Its time passed while Mother Claude wasn't running.
    Missed,
}

/// Why a due prompt waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitReason {
    /// The session is in the middle of a turn.
    Busy,
    /// The usage guard holds it near a plan limit.
    Paused,
    /// Someone paused the session (its *Pause…*): it waits for the resume.
    Held,
    /// It is a role's stopped session, and the role cannot start now: its team
    /// is paused, or has no room for it.
    Team,
}

/// A due prompt waiting, since when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub since: i64,
    pub why: WaitReason,
}

/// Its last run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastRun {
    pub at: i64,
    /// When it was due (`at` minus this: how late).
    pub due: i64,
    pub outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

fn yes() -> bool {
    true
}

/// One scheduled prompt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    /// `sch_` and 12 hex characters.
    pub id: String,
    pub session: String,
    pub prompt: String,
    pub repeat: Repeat,
    /// Paused (`false`): it keeps its place but sends nothing.
    #[serde(default = "yes")]
    pub enabled: bool,
    pub created_at: i64,
    /// Who scheduled it (a name).
    #[serde(default)]
    pub created_by: String,
    /// They hold the dangerous right: its delivery acts with it.
    #[serde(default)]
    pub dangerous: bool,
    /// They are this computer's desktop app.
    #[serde(default)]
    pub desktop: bool,
    /// When it sends next (`None`: a one-time prompt that ran, or no more).
    #[serde(default)]
    pub next_at: Option<i64>,
    #[serde(default)]
    pub waiting: Option<Waiting>,
    #[serde(default)]
    pub last: Option<LastRun>,
    #[serde(default)]
    pub runs: u32,
}

pub fn is_schedule_id(s: &str) -> bool {
    s.strip_prefix("sch_")
        .is_some_and(|h| h.len() == 12 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn new_id() -> String {
    let hex: String = crate::server::auth::random_bytes(6)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sch_{hex}")
}

/// A prompt as it is kept, or why it can't be.
pub fn checked_prompt(prompt: &str) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Write the prompt to send.".into());
    }
    if prompt.len() > MAX_PROMPT {
        return Err("The prompt is too long.".into());
    }
    Ok(prompt.to_string())
}

impl Schedule {
    /// A new one, its next time counted from `now`.
    pub fn new(
        session: &str,
        prompt: &str,
        repeat: Repeat,
        by: &str,
        dangerous: bool,
        desktop: bool,
        now: i64,
    ) -> Result<Schedule, String> {
        let repeat = repeat.checked(now)?;
        let next_at = match &repeat {
            Repeat::Once { at } => Some(*at),
            r => r.next_after(now),
        };
        Ok(Schedule {
            id: new_id(),
            session: session.to_string(),
            prompt: checked_prompt(prompt)?,
            repeat,
            enabled: true,
            created_at: now,
            created_by: crate::server::devices::sanitize_label(by, 64),
            dangerous,
            desktop,
            next_at,
            waiting: None,
            last: None,
            runs: 0,
        })
    }

    /// What the dashboard shows (not who may act how).
    pub fn view(&self) -> Value {
        json!({
            "id": self.id,
            "session": self.session,
            "prompt": self.prompt,
            "repeat": self.repeat,
            "enabled": self.enabled,
            "createdAt": self.created_at,
            "createdBy": self.created_by,
            "nextAt": self.next_at,
            "waiting": self.waiting,
            "last": self.last,
            "runs": self.runs,
        })
    }
}

/// Whether one read from the file holds together.
fn readable(s: &Schedule) -> bool {
    is_schedule_id(&s.id)
        && crate::claude::ids::is_session_id(&s.session)
        && checked_prompt(&s.prompt).is_ok()
        && s.repeat.cron().is_ok()
}

// ─── the store ───────────────────────────────────────────────────────────────

#[derive(Default, Serialize, Deserialize)]
struct FileShape {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    schedules: Vec<Value>,
}

/// Why a change could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduleError {
    NotFound,
    /// It does not fit (422), in the user's words.
    Invalid(String),
}

/// The scheduled prompts (`AppState::schedules`).
pub struct Schedules {
    path: Option<PathBuf>,
    kept: Mutex<Vec<Schedule>>,
    /// Wakes the timer: one was added or changed.
    pub wake: Notify,
}

impl std::fmt::Debug for Schedules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Schedules").finish_non_exhaustive()
    }
}

impl Schedules {
    /// Reads them (`data_dir: None`: kept in memory only, for tests).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let list = path
            .as_deref()
            .and_then(crate::persist::read_json::<FileShape>)
            .map(|f| {
                f.schedules
                    .into_iter()
                    .filter_map(|v| serde_json::from_value::<Schedule>(v).ok())
                    .filter(readable)
                    .take(MAX_ALL)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            path,
            kept: Mutex::new(list),
            wake: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Schedule>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, list: &[Schedule]) {
        let Some(path) = &self.path else { return };
        let shape = FileShape {
            version: VERSION,
            schedules: list
                .iter()
                .filter_map(|s| serde_json::to_value(s).ok())
                .collect(),
        };
        if let Err(e) = crate::persist::write_json_private(path, &shape) {
            tracing::warn!(error = %e, "the scheduled prompts could not be saved");
        }
    }

    /// One session's, the next to send first, then the ones that ran.
    pub fn for_session(&self, session: &str) -> Vec<Schedule> {
        let mut out: Vec<Schedule> = self
            .lock()
            .iter()
            .filter(|s| s.session == session)
            .cloned()
            .collect();
        out.sort_by_key(|s| {
            (
                s.next_at.is_none(),
                s.next_at.unwrap_or(i64::MAX),
                s.created_at,
            )
        });
        out
    }

    /// Every one, the next to send first.
    pub fn all(&self) -> Vec<Schedule> {
        let mut out = self.lock().clone();
        out.sort_by_key(|s| {
            (
                s.next_at.is_none(),
                s.next_at.unwrap_or(i64::MAX),
                s.created_at,
            )
        });
        out
    }

    pub fn get(&self, id: &str) -> Option<Schedule> {
        self.lock().iter().find(|s| s.id == id).cloned()
    }

    /// Keeps a new one, within the limits.
    pub fn add(&self, s: Schedule) -> Result<Schedule, ScheduleError> {
        let mut list = self.lock();
        if list.len() >= MAX_ALL {
            return Err(ScheduleError::Invalid(format!(
                "Mother Claude keeps {MAX_ALL} scheduled prompts at most: remove some first."
            )));
        }
        if list.iter().filter(|x| x.session == s.session).count() >= MAX_PER_SESSION {
            return Err(ScheduleError::Invalid(format!(
                "A session has {MAX_PER_SESSION} scheduled prompts at most: remove some first."
            )));
        }
        list.push(s.clone());
        self.save(&list);
        drop(list);
        self.wake.notify_one();
        Ok(s)
    }

    /// Changes one of `session`'s.
    pub fn update(
        &self,
        session: &str,
        id: &str,
        f: impl FnOnce(&mut Schedule) -> Result<(), String>,
    ) -> Result<Schedule, ScheduleError> {
        let mut list = self.lock();
        let s = list
            .iter_mut()
            .find(|s| s.id == id && s.session == session)
            .ok_or(ScheduleError::NotFound)?;
        let mut next = s.clone();
        f(&mut next).map_err(ScheduleError::Invalid)?;
        *s = next.clone();
        self.save(&list);
        drop(list);
        self.wake.notify_one();
        Ok(next)
    }

    /// Removes one of `session`'s: it, when it was there.
    pub fn remove(&self, session: &str, id: &str) -> Option<Schedule> {
        let mut list = self.lock();
        let at = list
            .iter()
            .position(|s| s.id == id && s.session == session)?;
        let s = list.remove(at);
        self.save(&list);
        Some(s)
    }

    /// The ones due at `now`.
    pub fn due(&self, now: i64) -> Vec<Schedule> {
        self.lock()
            .iter()
            .filter(|s| s.enabled && s.next_at.is_some_and(|t| t <= now))
            .cloned()
            .collect()
    }

    /// The soonest next time of an enabled one.
    pub fn soonest(&self) -> Option<i64> {
        self.lock()
            .iter()
            .filter(|s| s.enabled)
            .filter_map(|s| s.next_at)
            .min()
    }

    /// What `session`'s summary says: how many will send, the soonest,
    /// whether one waits, and how many are paused (`None`: none keeps a
    /// time).
    pub fn summary(&self, session: &str) -> Option<ScheduledSummary> {
        let list = self.lock();
        let mut out = ScheduledSummary::default();
        for s in list.iter().filter(|s| s.session == session) {
            let Some(next) = s.next_at else { continue };
            if s.enabled {
                out.count += 1;
                out.next_at = Some(out.next_at.map_or(next, |n| n.min(next)));
                out.waiting |= s.waiting.is_some();
            } else {
                out.paused += 1;
            }
        }
        (out.count > 0 || out.paused > 0).then_some(out)
    }

    /// A due one waits (`why`); `true` when that is news.
    fn set_waiting(&self, id: &str, why: WaitReason, now: i64) -> bool {
        let mut list = self.lock();
        let Some(s) = list.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        match &s.waiting {
            Some(w) if w.why == why => false,
            _ => {
                s.waiting = Some(Waiting { since: now, why });
                self.save(&list);
                true
            }
        }
    }

    /// It is about to be sent: its next time is kept first, so a crash
    /// never sends it twice.
    fn claim(&self, id: &str, next: Option<i64>) {
        let mut list = self.lock();
        if let Some(s) = list.iter_mut().find(|s| s.id == id) {
            s.next_at = next;
            s.waiting = None;
            self.save(&list);
        }
    }

    /// What is scheduled for session `from` goes to `to` from now on. Whether
    /// anything was.
    fn follow(&self, from: &str, to: &str) -> bool {
        let mut list = self.lock();
        let mut any = false;
        for s in list.iter_mut().filter(|s| s.session == from) {
            s.session = to.to_string();
            any = true;
        }
        if any {
            self.save(&list);
        }
        any
    }

    /// It could not go now and goes later (`why`): due again at once, as it
    /// was (`was`) before it was claimed — unless somebody changed its time
    /// (`stands`) since.
    fn put_off(
        &self,
        was: &Schedule,
        stands: Option<i64>,
        due: i64,
        why: WaitReason,
        now: i64,
    ) -> Option<Schedule> {
        let mut list = self.lock();
        let s = list.iter_mut().find(|s| s.id == was.id)?;
        if s.next_at == stands {
            let before = was.waiting.as_ref().filter(|w| w.why == why);
            s.next_at = Some(due);
            s.waiting = Some(Waiting {
                since: before.map_or(now, |w| w.since),
                why,
            });
        }
        let out = s.clone();
        self.save(&list);
        Some(out)
    }

    /// How a run went (`next`: its next time, when this run decides it).
    fn finish(&self, id: &str, last: LastRun, next: Option<Option<i64>>) -> Option<Schedule> {
        let mut list = self.lock();
        let s = list.iter_mut().find(|s| s.id == id)?;
        if let Some(n) = next {
            s.next_at = n;
        }
        s.waiting = None;
        if matches!(
            last.outcome,
            Outcome::Sent | Outcome::Queued | Outcome::Relayed | Outcome::Continued
        ) {
            s.runs += 1;
        }
        s.last = Some(last);
        let out = s.clone();
        self.save(&list);
        Some(out)
    }

    /// Forgets the one-time prompts that ran more than a week ago.
    pub fn prune(&self, now: i64) {
        let mut list = self.lock();
        let before = list.len();
        list.retain(|s| {
            !(s.repeat.once()
                && s.next_at.is_none()
                && s.last.as_ref().is_some_and(|l| now - l.at > KEEP_DONE_MS))
        });
        if list.len() != before {
            self.save(&list);
        }
    }
}

// ─── firing ──────────────────────────────────────────────────────────────────

/// What a due prompt does now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Send,
    Wait(WaitReason),
    /// Its time passed while nothing ran.
    Missed,
    /// It can't be sent (why).
    Fail(String),
}

/// What `s`, due, does at `now`, its session as the list knows it and why
/// a pause holds it, if one does ([`WaitReason::Paused`] near a plan limit,
/// [`WaitReason::Held`] paused by hand).
pub fn decide(
    s: &Schedule,
    session: Option<&SessionSummary>,
    held: Option<WaitReason>,
    now: i64,
) -> Step {
    let due = s.next_at.unwrap_or(now);
    if s.waiting.is_none() {
        let limit = if s.repeat.once() {
            LATE_ONCE_MS
        } else {
            LATE_REPEAT_MS
        };
        if now - due > limit {
            return Step::Missed;
        }
    }
    let Some(sess) = session else {
        return Step::Fail("Mother Claude doesn't know this session here any more.".into());
    };
    if let Some(l) = &sess.lives_on {
        return Step::Fail(format!("It runs on {} now: schedule it there.", l.name));
    }
    if let Some(why) = held {
        return Step::Wait(why);
    }
    let busy = sess.live
        && matches!(
            sess.status,
            SessionStatus::Working | SessionStatus::Starting | SessionStatus::Waiting
        );
    if busy {
        let since = s
            .waiting
            .as_ref()
            .filter(|w| w.why == WaitReason::Busy)
            .map(|w| w.since)
            .unwrap_or(now);
        if now - since < BUSY_WAIT_MS {
            return Step::Wait(WaitReason::Busy);
        }
    }
    Step::Send
}

/// Why a prompt was not sent.
enum NotSent {
    /// It goes a little later.
    Later(WaitReason),
    Failed(String),
}

impl From<ApiError> for NotSent {
    fn from(e: ApiError) -> Self {
        match e.code.as_str() {
            c if wake::LATER.contains(&c) => Self::Later(WaitReason::Team),
            // Between its stop and its resume: over in seconds.
            "session_restarting" | "switching_account" => Self::Later(WaitReason::Busy),
            _ => Self::Failed(e.message),
        }
    }
}

/// Sends `s`'s prompt by whatever reaches its session; an ended one is
/// continued with it. How it went, with a note.
async fn deliver(
    state: &AppState,
    s: &Schedule,
    session: Option<&SessionSummary>,
) -> Result<(Outcome, Option<String>), NotSent> {
    let mut ctx = ClientContext::unknown();
    // A session never holds the dangerous right; whoever scheduled it may.
    ctx.principal = if s.dangerous {
        Principal::Desktop
    } else {
        Principal::Mcp
    };
    match crate::server::routes::control::deliver_message(state, &ctx, &s.session, &s.prompt).await
    {
        Ok(r) => Ok((
            match r.delivery {
                Delivery::Sent => Outcome::Sent,
                Delivery::Queued => Outcome::Queued,
                Delivery::Relayed => Outcome::Relayed,
            },
            None,
        )),
        Err(e) if e.code == "no_channel" => {
            let found = match session {
                Some(x) => Some(x.clone()),
                None => state.find_session(&s.session).await,
            };
            // (One of ChatGPT's is not Claude Code's to continue.)
            if found.as_ref().is_some_and(|x| !x.is_claude()) {
                return Err(e.into());
            }
            if found.as_ref().is_some_and(|x| x.live) {
                return Err(NotSent::Failed(
                    "It runs in another app and Mother Claude can't reach it: install Mother \
                     Claude's plugin for Claude Code, run it in tmux, or let it end — then it is \
                     continued with the prompt."
                        .into(),
                ));
            }
            let cwd = found.as_ref().map(|x| x.cwd.clone()).unwrap_or_default();
            let id = crate::claude::owned::continue_as(
                state,
                crate::claude::owned::Caller {
                    may_dangerous: s.dangerous,
                    desktop: s.desktop,
                },
                &s.session,
                &cwd,
                crate::claude::owned::ContinueRequest {
                    prompt: Some(s.prompt.clone()),
                    model: found
                        .as_ref()
                        .and_then(|x| x.model.as_ref().map(|m| m.id.clone())),
                    effort: found.as_ref().and_then(|x| x.effort.clone()),
                    permission_mode: found.as_ref().and_then(|x| x.permission_mode.clone()),
                    ..Default::default()
                },
            )
            .await?;
            Ok((
                Outcome::Continued,
                (id != s.session).then(|| format!("Continued as a new session, {id}.")),
            ))
        }
        Err(e) => Err(e.into()),
    }
}

/// The audit line of a run: the ids, how it went, the prompt's SHA-256.
fn audit_run(state: &AppState, s: &Schedule, last: &LastRun, by: &str) {
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "schedule.run".into(),
            principal: Some(by.into()),
            detail: Some(json!({
                "schedule": s.id,
                "session": s.session,
                "outcome": last.outcome,
                "lateMs": (last.at - last.due).max(0),
                "promptSha256": crate::claude::secrets::sha256_hex(s.prompt.as_bytes()),
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
}

/// A session's name for a notice.
fn session_name(s: Option<&SessionSummary>, id: &str) -> String {
    s.and_then(|s| {
        s.title
            .clone()
            .filter(|t| !t.trim().is_empty())
            .or_else(|| Some(s.name.clone()).filter(|n| !n.trim().is_empty()))
    })
    .unwrap_or_else(|| format!("session {}", id.chars().take(8).collect::<String>()))
}

/// Everyone hears of a prompt the timer could not send: `why`, and whether
/// it goes again at its next time.
fn tell_not_sent(state: &AppState, s: &Schedule, session: Option<&SessionSummary>, why: &str) {
    let name = session_name(session, &s.session);
    let then = if s.repeat.once() {
        ""
    } else {
        " It sends again at its next time."
    };
    crate::server::ws::publish_notice(
        state,
        crate::claude::model::NoticeLevel::Warning,
        format!("A scheduled prompt for {name} was not sent: {why}{then}"),
        Some(&s.session),
    );
}

/// A role of a team has a new session, `to`, in place of `from`: what was
/// scheduled for it goes there. The old one would go on as a session of no
/// team, with the role's own files.
pub fn follow(state: &AppState, from: &str, to: &str) {
    if state.schedules.follow(from, to) {
        publish(state, from);
        publish(state, to);
    }
}

/// Every client: `session`'s scheduled prompts changed.
pub fn publish(state: &AppState, session: &str) {
    state.broadcast(crate::server::ws::ServerEvent::Schedules {
        session: session.to_string(),
    });
}

/// Runs `s` now: delivers it and records how it went (`next`: the time it
/// keeps after, when this run decides it) — or it waits, due since `due`, when
/// it can only go a little later (`stands`: the time it has now).
#[allow(clippy::too_many_arguments)]
async fn run(
    state: &AppState,
    s: &Schedule,
    session: Option<&SessionSummary>,
    due: i64,
    next: Option<Option<i64>>,
    stands: Option<i64>,
    now: i64,
    by: &str,
) -> Option<Schedule> {
    let (outcome, detail) = match deliver(state, s, session).await {
        Ok(x) => x,
        Err(NotSent::Later(why)) => return state.schedules.put_off(s, stands, due, why, now),
        Err(NotSent::Failed(why)) => (Outcome::Failed, Some(why)),
    };
    let last = LastRun {
        at: now,
        due,
        outcome,
        detail,
    };
    audit_run(state, s, &last, by);
    state.schedules.finish(&s.id, last, next)
}

/// The Claude session that gets what is sent to session `id`, one of ChatGPT's whose
/// plan is used up: its pauses and its turn are what it waits for.
async fn who_gets_it(state: &AppState, id: &str) -> Option<SessionSummary> {
    let claudes = crate::chatgpt::fallback::claudes(state, id)?;
    let found = state.find_session(&claudes).await?;
    Some(found).filter(|s| s.lives_on.is_none())
}

/// One look at the due prompts (the timer's step; tests call it with their
/// own clock). How many were sent.
pub async fn tick(state: &AppState, now: i64) -> usize {
    state.schedules.prune(now);
    let mut changed: HashSet<String> = HashSet::new();
    let mut sent = 0;
    for s in state.schedules.due(now) {
        let due = s.next_at.unwrap_or(now);
        let session = state.find_session(&s.session).await;
        let gets_it = who_gets_it(state, &s.session).await;
        let gets_it = gets_it.as_ref().or(session.as_ref());
        let held = gets_it.and_then(|x| state.usage_guard.holding(x)).map(|p| {
            if p.manual() {
                WaitReason::Held
            } else {
                WaitReason::Paused
            }
        });
        // A repeating one goes on from now; a one-time one is done.
        let next = s.repeat.next_after(now.max(due));
        match decide(&s, gets_it, held, now) {
            Step::Wait(why) => {
                if state.schedules.set_waiting(&s.id, why, now) {
                    changed.insert(s.session.clone());
                }
            }
            Step::Missed => {
                state.schedules.finish(
                    &s.id,
                    LastRun {
                        at: now,
                        due,
                        outcome: Outcome::Missed,
                        detail: None,
                    },
                    Some(next),
                );
                tell_not_sent(
                    state,
                    &s,
                    session.as_ref(),
                    "its time passed while Mother Claude wasn't running.",
                );
                changed.insert(s.session.clone());
            }
            Step::Fail(why) => {
                tell_not_sent(state, &s, session.as_ref(), &why);
                let last = LastRun {
                    at: now,
                    due,
                    outcome: Outcome::Failed,
                    detail: Some(why),
                };
                audit_run(state, &s, &last, "schedule");
                state.schedules.finish(&s.id, last, Some(next));
                changed.insert(s.session.clone());
            }
            Step::Send => {
                state.schedules.claim(&s.id, next);
                let by = "schedule";
                let ran = run(state, &s, session.as_ref(), due, None, next, now, by).await;
                if let Some(done) = ran {
                    match done.last.as_ref() {
                        // It goes a little later.
                        _ if done.waiting.is_some() => {}
                        Some(l) if l.outcome == Outcome::Failed => tell_not_sent(
                            state,
                            &s,
                            session.as_ref(),
                            l.detail
                                .as_deref()
                                .unwrap_or("it could not reach the session."),
                        ),
                        _ => sent += 1,
                    }
                }
                changed.insert(s.session.clone());
            }
        }
    }
    for session in changed {
        publish(state, &session);
    }
    sent
}

/// *Send now*: delivers one at once, whatever its time (a one-time prompt
/// is then done; a repeating one keeps its next time) — or as soon as it can
/// go, when that is a little later.
pub async fn run_now(state: &AppState, session: &str, id: &str, by: &str) -> Option<Schedule> {
    let s = state.schedules.get(id).filter(|s| s.session == session)?;
    let now = now_ms();
    let found = state.find_session(session).await;
    let next = if s.repeat.once() { Some(None) } else { None };
    let out = run(state, &s, found.as_ref(), now, next, s.next_at, now, by).await;
    publish(state, session);
    out
}

/// The timer: a look every [`TICK`], sooner when one is due sooner, and at
/// once when one is added or changed.
pub fn start(state: &AppState) {
    let st = state.clone();
    tokio::spawn(async move {
        st.sessions_read().await;
        loop {
            tick(&st, now_ms()).await;
            let now = now_ms();
            let wait = st
                .schedules
                .soonest()
                .map(|t| {
                    Duration::from_millis((t - now).clamp(1_000, TICK.as_millis() as i64) as u64)
                })
                .unwrap_or(TICK);
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = st.schedules.wake.notified() => {}
            }
        }
    });
}
