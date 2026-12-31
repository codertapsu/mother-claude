//! Pausing work near a plan limit (Settings › Usage limits).
//!
//! When one of an account's plan windows (`claude::usage`) reaches the
//! threshold — 90 % by default, set in Settings — Mother Claude pauses that
//! account's work before the limit cuts it off mid-step:
//!
//! * a session working on a turn is interrupted: Mother Claude's own through
//!   its control channel, one started elsewhere through the plugin's hooks
//!   (it stops at its next tool call) or its tmux pane, as the Interrupt
//!   button does; an owned session's background agents and workflows are
//!   stopped too (background shells keep running: they spend no usage);
//! * what each was doing — the agents and workflows that stopped, its todos,
//!   how to continue it — is saved with the pause in
//!   `<app data>/usage-guard.json` (0600, atomic), so a restart of Mother
//!   Claude loses nothing;
//! * a timer in Mother Claude, not in Claude, fires the buffer (one minute
//!   by default) after the window resets, checks the window again, and sends
//!   every session it stopped a message to go on exactly where it left off;
//!   an owned session whose process ended meanwhile is continued with it;
//! * while paused, a session waiting on a scheduled run (a `/loop` wakeup,
//!   a cron job) is *held*: when the run starts a turn, the turn is stopped
//!   at once (the guard looks at every change to the session list) — in a
//!   session started elsewhere too, through its hooks or tmux; an owned
//!   session that starts a turn by itself (also a finished background task)
//!   is stopped again; and teams start no role session of that account
//!   (`capacity::admit`). A session someone starts or continues from Mother
//!   Claude meanwhile is left alone, as is a turn typed in a held session
//!   elsewhere well before its run.
//!
//! A message someone sends a paused session goes through, and that session
//! is left alone until the resume: they chose to go on. *Resume now* resumes
//! by hand and keeps that window from pausing again until it resets; *Don't
//! resume* keeps the pause until someone resumes it. A window pauses once per
//! reset. The 5-hour (`five_hour`) and weekly (`seven_day`) windows pause the
//! whole account; a per-model weekly window (`seven_day_<model>`) only the
//! sessions on that model. An account without a window (no plan usage, a
//! plan without a 5-hour limit) is never paused.
//!
//! Usage comes from `claude::usage`: while the guard is on and a session
//! works it reads even with no dashboard open, and every minute once a
//! window is within [`NEAR_POINTS`] of the threshold.
//!
//! **Pausing one session by hand** ([`pause_session`], the session's
//! *Pause…*) is a pause of its own ([`PauseKind::Manual`]): it covers that
//! session only and waits for someone to resume it. It takes a safe
//! moment — a session Mother Claude runs is stopped only between steps
//! (never while a tool call runs: `OwnedLive::running_tools`), one started
//! elsewhere through its hooks (at its next tool call) or, between steps,
//! its tmux pane — unless the person chose *now*. Its background agents
//! and workflows finish their work, or stop with it when the person chose
//! so ([`Background`]); background shells keep running (they spend no
//! usage). From then on it is held as above: a scheduled run, a finished
//! background task or a message from another session starts no work, and
//! Mother Claude's scheduled prompts wait. *Resume* (or a message someone
//! sends it) ends it; the session is told what stopped.
//!
//! **Resuming one session** ([`resume_session`]: its page's *Resume*)
//! takes it out of every pause that holds it — the others stay paused —
//! and tells it what stopped. Each session's summary carries how it is
//! held ([`paused_summary`], `SessionSummary::paused`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::Notify;

use super::accounts::DEFAULT_ID;
use super::model::{
    ActivityKind, AgentStatus, ControlChannel, ModelInfo, NoticeLevel, PlanWindow, SessionStatus,
    SessionSummary, WorkflowStatus,
};
use crate::orchestration::launcher::wake;
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws::{self, ServerEvent};
use crate::state::AppState;

/// The threshold until someone sets another (percent of a window).
pub const DEFAULT_THRESHOLD: u8 = 90;
/// The lowest and highest threshold the settings take.
pub const MIN_THRESHOLD: u8 = 50;
pub const MAX_THRESHOLD: u8 = 99;
/// How long after a window's reset the resume waits (seconds).
pub const DEFAULT_BUFFER_SECS: u32 = 60;
pub const MAX_BUFFER_SECS: u32 = 3_600;
/// Within this many points of the threshold, usage is read every minute.
pub const NEAR_POINTS: f64 = 10.0;
/// How often the guard looks.
const TICK: Duration = Duration::from_secs(15);
/// The shortest wait between two looks; also how long a burst of session
/// changes settles before the guard looks at it.
const MIN_WAIT: Duration = Duration::from_secs(1);
/// A scheduled run can start a little before its time (the CLI's own
/// slack): a held session that starts working from this long before its
/// run on is taken for that run.
pub const RUN_EARLY_MS: i64 = 3 * 60_000;
/// A session asked to stop is not asked again for this long (through the
/// hooks the interrupt lands at its next tool call).
const ASK_AGAIN_MS: i64 = 60_000;
/// Mother Claude's own session stops at once: a turn that starts again
/// (a second background task's result) is stopped again this soon.
const ASK_AGAIN_OWNED_MS: i64 = 10_000;
/// Sessions someone started or continued are remembered this long.
const STARTED_TTL_MS: i64 = 8 * 24 * 3_600_000;
/// A resume that found the window still full looks again this much later
/// when the window names no later reset.
const RETRY_MS: i64 = 5 * 60_000;
/// Ended pauses kept for the page.
const HISTORY: usize = 10;
const FILE: &str = "usage-guard.json";

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ───────────────────────────────── settings ─────────────────────────────────

/// What the Settings page sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardSettings {
    /// Pause sessions near a limit.
    pub enabled: bool,
    /// The percentage of a window that pauses.
    pub threshold_pct: u8,
    /// Resume by itself after the reset (else a pause waits for someone).
    pub auto_resume: bool,
    /// Seconds after the reset before resuming.
    pub buffer_secs: u32,
    /// Also sessions started elsewhere (VS Code, a terminal), through the
    /// plugin's hooks or their tmux pane.
    pub include_elsewhere: bool,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_pct: DEFAULT_THRESHOLD,
            auto_resume: true,
            buffer_secs: DEFAULT_BUFFER_SECS,
            include_elsewhere: true,
        }
    }
}

/// A change to the settings (`PUT /api/usage-guard/settings`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsPatch {
    pub enabled: Option<bool>,
    pub threshold_pct: Option<u8>,
    pub auto_resume: Option<bool>,
    pub buffer_secs: Option<u32>,
    pub include_elsewhere: Option<bool>,
}

impl GuardSettings {
    /// The settings with `patch` applied, or why not.
    pub fn with(&self, patch: &SettingsPatch) -> Result<Self, String> {
        let mut next = self.clone();
        if let Some(v) = patch.enabled {
            next.enabled = v;
        }
        if let Some(v) = patch.threshold_pct {
            if !(MIN_THRESHOLD..=MAX_THRESHOLD).contains(&v) {
                return Err(format!(
                    "The threshold is a percentage from {MIN_THRESHOLD} to {MAX_THRESHOLD}."
                ));
            }
            next.threshold_pct = v;
        }
        if let Some(v) = patch.auto_resume {
            next.auto_resume = v;
        }
        if let Some(v) = patch.buffer_secs {
            if v > MAX_BUFFER_SECS {
                return Err(format!(
                    "The wait after the reset is at most {} minutes.",
                    MAX_BUFFER_SECS / 60
                ));
            }
            next.buffer_secs = v;
        }
        if let Some(v) = patch.include_elsewhere {
            next.include_elsewhere = v;
        }
        Ok(next)
    }
}

// ─────────────────────────────── pauses ─────────────────────────────────────

/// A session a pause stopped, holds or left alone.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PausedSession {
    pub id: String,
    pub name: String,
    pub owned: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cwd: String,
    /// A turn or background agents were stopped: it gets the resume message.
    pub stopped: bool,
    /// It waits on a scheduled run (a `/loop` wakeup, a cron job) that the
    /// pause holds: when that run starts a turn, the turn is stopped too.
    pub held: bool,
    /// When that run is due (epoch ms; absent: unknown, a recurring job).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_at: Option<i64>,
    /// What runs then: the wakeup's reason or the job's schedule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// What stopped (the turn in progress, agents, workflows), for the
    /// resume message.
    pub doing: Vec<String>,
    /// Messages queued behind its turn when it paused, taken back so they
    /// would not start its next turn ([`take_back_queued`]): handed over
    /// when it goes on. Never in the view ([`UsageGuard::view`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub messages: Vec<String>,
    /// How many [`Self::messages`] there are: the view's only (never saved).
    #[serde(skip_serializing_if = "is_zero")]
    pub message_count: u32,
    /// Its todos then: done of total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub todos: Option<(u32, u32)>,
    /// To continue an owned session whose process ended meanwhile as it ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Someone sent it a message while paused: it is not stopped again, and
    /// gets no resume message.
    pub released: bool,
    /// When the resume message went out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumed_at: Option<i64>,
    /// Why it could not be resumed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_error: Option<String>,
}

/// How a pause ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Ended {
    /// The timer resumed it after the reset.
    Resumed,
    /// Someone pressed *Resume now*.
    ResumedByHand,
    /// Someone dismissed it without resuming.
    Dismissed,
}

/// What paused: a plan window near its limit, or someone, one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PauseKind {
    /// A window of the account reached the threshold: its sessions.
    #[default]
    Limit,
    /// Someone paused one session (`Pause::session`).
    Manual,
}

/// What a manual pause does with the session's background agents and
/// workflows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Background {
    /// They finish their work; their results wait for the resume.
    #[default]
    Wait,
    /// They stop with it; the resume tells Claude to start them again.
    Stop,
}

/// A manual pause waiting for a safe moment: the step its turn runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pausing {
    /// When it was asked.
    pub since: i64,
    /// The step it waits for ("Bash: Run the tests"), while one runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_since: Option<i64>,
    /// Through the plugin's hooks: asked to stop at its next tool call.
    pub next_tool: bool,
    /// The person chose *now*: the step is cut off (the resume says so).
    pub now: bool,
}

/// One window of one account paused, or one session paused by hand.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pause {
    /// `up_<12 hex>`.
    pub id: String,
    pub kind: PauseKind,
    /// Manual: the session it pauses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Manual: who paused it (a name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Manual: what its background agents and workflows do.
    pub background: Background,
    /// Manual: it waits for a safe moment (the step its turn runs).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pausing: Option<Pausing>,
    /// Manual: Mother Claude made it to keep what a pause that ended could
    /// not hand this session — its resume, or the messages it held,
    /// reached nothing ([`keep_unreached`]). It waits until someone resumes
    /// the session or sends it a message, which carries it all. A limit's
    /// window it came from stays in `window`, `label` and `pct`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    pub account: String,
    pub account_name: String,
    /// The window's key (`five_hour`, `seven_day`, `seven_day_<model>`).
    pub window: String,
    pub label: String,
    /// The window's use when it paused, and the threshold then.
    pub pct: f64,
    pub threshold_pct: u8,
    pub paused_at: i64,
    pub resets_at: i64,
    /// When the timer resumes it (`resets_at` + the buffer).
    pub resume_at: i64,
    /// A per-model window: only sessions on this model (a slug: `opus`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub sessions: Vec<PausedSession>,
    /// No resuming by itself.
    pub hold: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<Ended>,
}

impl Pause {
    pub fn active(&self) -> bool {
        self.ended.is_none()
    }

    /// Whether the pause covers `s` (its account; for a per-model window,
    /// its model; a manual pause, its one session).
    pub fn covers(&self, s: &SessionSummary) -> bool {
        match self.kind {
            PauseKind::Manual => self.session.as_deref() == Some(s.id.as_str()),
            // A limit of Claude's plan says nothing about ChatGPT's.
            PauseKind::Limit => {
                s.is_claude()
                    && account_of(s) == self.account
                    && model_matches(self.model.as_deref(), s.model.as_ref())
            }
        }
    }

    pub fn manual(&self) -> bool {
        self.kind == PauseKind::Manual
    }

    /// Whether it holds session `id` now: a manual pause its session; a
    /// limit's, one it stopped or holds (not one someone went on with).
    pub fn holds(&self, id: &str) -> bool {
        if !self.active() {
            return false;
        }
        let entry = self.sessions.iter().find(|s| s.id == id);
        match self.kind {
            PauseKind::Manual => {
                self.session.as_deref() == Some(id)
                    && !entry.is_some_and(|e| e.released || e.resumed_at.is_some())
            }
            PauseKind::Limit => entry
                .is_some_and(|e| (e.stopped || e.held) && !e.released && e.resumed_at.is_none()),
        }
    }
}

/// A window someone resumed by hand: not paused again until it resets.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HeldOff {
    account: String,
    window: String,
    until: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    settings: GuardSettings,
    pauses: Vec<Pause>,
    held_off: Vec<HeldOff>,
}

/// What `GET /api/usage-guard` answers.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardView {
    pub settings: GuardSettings,
    /// Active pauses first, then the last few that ended.
    pub pauses: Vec<Pause>,
}

// ─────────────────────────────── the rules ──────────────────────────────────

/// Which sessions a window's pause covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// The whole account (the 5-hour and weekly windows).
    Account,
    /// Sessions on one model (`seven_day_<model>`).
    Model(String),
}

/// The scope of a window the guard watches, `None` for one it leaves alone
/// (extra usage, a scope it cannot tie to sessions).
pub fn scope_of(key: &str) -> Option<Scope> {
    match key {
        "five_hour" | "seven_day" => Some(Scope::Account),
        "seven_day_overage_included" | "seven_day_scoped" => None,
        k => k
            .strip_prefix("seven_day_")
            .filter(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
            .map(|m| Scope::Model(m.to_string())),
    }
}

/// `Fable 5` → `fable_5`, `claude-opus-4-7` → `claude_opus_4_7`.
fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Whether a session on `model` is one a per-model window (`wanted`, a slug
/// such as `opus`) covers. No model asked: every session.
pub fn model_matches(wanted: Option<&str>, model: Option<&ModelInfo>) -> bool {
    let Some(w) = wanted else {
        return true;
    };
    let Some(m) = model else {
        return false;
    };
    let word = |hay: &str| {
        let hay = format!("_{}_", slug(hay));
        // The slug's first word is the family: `opus`, `fable` (a version
        // after it, `fable_5`, is the label's).
        let family = w.split('_').next().unwrap_or(w);
        hay.contains(&format!("_{w}_")) || hay.contains(&format!("_{family}_"))
    };
    word(&m.id) || word(&m.label)
}

fn account_of(s: &SessionSummary) -> &str {
    s.account.as_ref().map_or(DEFAULT_ID, |a| a.id.as_str())
}

/// A window's use as of `now` (nothing once its reset has passed).
pub fn pct_now(w: &PlanWindow, now: i64) -> f64 {
    match w.resets_at {
        Some(r) if r <= now => 0.0,
        _ => w.pct,
    }
}

/// Whether window `w` of `account` pauses now.
pub fn should_pause(
    settings: &GuardSettings,
    w: &PlanWindow,
    account: &str,
    pauses: &[Pause],
    held_off: &[(String, String, i64)],
    now: i64,
) -> bool {
    if !settings.enabled || scope_of(&w.key).is_none() {
        return false;
    }
    let Some(resets_at) = w.resets_at.filter(|r| *r > now) else {
        return false;
    };
    if pct_now(w, now) < f64::from(settings.threshold_pct) {
        return false;
    }
    // Once per reset: an active pause, or one of this very window that
    // ended (it was resumed already), keeps it from pausing again.
    let seen = pauses.iter().any(|p| {
        !p.manual()
            && p.account == account
            && p.window == w.key
            && (p.active() || p.resets_at >= resets_at)
    });
    let held = held_off
        .iter()
        .any(|(a, k, until)| a == account && k == &w.key && *until >= resets_at);
    !seen && !held
}

/// Whether a window is within [`NEAR_POINTS`] of the threshold (usage is
/// then read every minute while a session works).
pub fn near(settings: &GuardSettings, windows: &[PlanWindow], now: i64) -> bool {
    settings.enabled
        && windows.iter().any(|w| {
            scope_of(&w.key).is_some()
                && w.resets_at.is_some_and(|r| r > now)
                && pct_now(w, now) >= f64::from(settings.threshold_pct) - NEAR_POINTS
        })
}

/// "in 1 h 16 min", "in 4 min", "in under a minute".
pub fn span_text(ms: i64) -> String {
    let mins = (ms.max(0) + 59_999) / 60_000;
    match mins {
        0 | 1 if ms < 60_000 => "in under a minute".to_string(),
        m if m < 60 => format!("in {m} min"),
        m => {
            let (h, rest) = (m / 60, m % 60);
            if h >= 48 {
                format!("in {} days", (h + 12) / 24)
            } else if rest == 0 {
                format!("in {h} h")
            } else {
                format!("in {h} h {rest} min")
            }
        }
    }
}

/// The window as people say it: "the 5-hour limit", "the weekly Opus limit".
pub fn window_words(key: &str, label: &str) -> String {
    match key {
        "five_hour" => "the 5-hour limit".to_string(),
        "seven_day" => "the weekly limit".to_string(),
        _ => match label.split_once('·') {
            Some((_, model)) if !model.trim().is_empty() => {
                format!("the weekly {} limit", model.trim())
            }
            _ => format!("the {} limit", label.trim().to_lowercase()),
        },
    }
}

/// What a resumed session is told (the first line names Mother Claude, as
/// every message from it does).
pub fn resume_message(p: &Pause, s: &PausedSession) -> String {
    told_what_stopped(resume_intro(p, false), s)
}

/// The first lines of a resume: why it was paused and why it goes on
/// (`early`: someone resumed it before its limit reset).
pub fn resume_intro(p: &Pause, early: bool) -> String {
    match p.kind {
        // Kept from a limit's pause whose resume reached nothing.
        PauseKind::Manual if p.kept && !p.window.is_empty() => format!(
            "Mother Claude paused this session at {:.0} % of {} and could not reach it to resume \
             it then: it goes on now. Continue exactly where you left off.",
            p.pct,
            window_words(&p.window, &p.label)
        ),
        PauseKind::Manual => "The user paused this session in Mother Claude and resumes it now. \
                              Continue exactly where you left off."
            .to_string(),
        PauseKind::Limit if early => format!(
            "Mother Claude paused this session at {:.0} % of {}; the user resumes it now, before \
             the limit resets. Continue exactly where you left off.",
            p.pct,
            window_words(&p.window, &p.label)
        ),
        PauseKind::Limit => format!(
            "Mother Claude paused this session at {:.0} % of {} and resumes it now that the \
             limit has reset. Continue exactly where you left off.",
            p.pct,
            window_words(&p.window, &p.label)
        ),
    }
}

/// A message that goes on with what a pause had stopped ([`goes_on`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoesOn {
    /// A resume, with nothing besides.
    Resumed,
    /// With messages, too: ones the pause held, the one somebody ended it with, or
    /// what a role is told as its session starts again.
    WithMessages,
}

/// Whether a message goes on with what a pause had stopped, by what a paragraph
/// of it opens with: a resume ([`resume_intro`]), or the note before somebody's
/// message ([`went_on_note`]).
pub fn goes_on(text: &str) -> Option<GoesOn> {
    const RESUMES: [&str; 2] = [
        "Mother Claude paused this session at ",
        "The user paused this session in Mother Claude and resumes it now.",
    ];
    const NOTE: &str = "(Mother Claude had paused this session. When it paused, this was stopped:";
    const HELD: [&str; 2] = [
        "This message was sent to you while you worked, before the session paused;",
        "These messages were sent to you while you worked, before the session paused;",
    ];
    let opens = |p: &str, with: &[&str]| with.iter().any(|w| p.trim_start().starts_with(w));
    let has = |with: &[&str]| text.split("\n\n").any(|p| opens(p, with));
    if opens(text, &RESUMES) && !has(&HELD) {
        return Some(GoesOn::Resumed);
    }
    (has(&RESUMES) || has(&[NOTE])).then_some(GoesOn::WithMessages)
}

/// `intro`, then what stopped and the todos of `s`.
pub fn told_what_stopped(intro: String, s: &PausedSession) -> String {
    let mut text = intro;
    if !s.doing.is_empty() {
        text.push_str("\n\nWhen it paused, this was stopped:");
        for d in &s.doing {
            text.push_str("\n- ");
            text.push_str(d);
        }
        text.push_str("\n\nStart again what did not finish, then go on with the task.");
    }
    if let Some((done, total)) = s.todos.filter(|(_, t)| *t > 0) {
        text.push_str(&format!(
            "\n\nYour todo list was at {done} of {total} done."
        ));
    }
    if !s.messages.is_empty() {
        text.push_str("\n\n");
        text.push_str(&held_messages(&s.messages));
    }
    text
}

/// The messages a pause held ([`PausedSession::messages`]), for Claude to
/// read now.
pub fn held_messages(messages: &[String]) -> String {
    let mut text = if messages.len() == 1 {
        "This message was sent to you while you worked, before the session paused; Mother Claude \
         held it meanwhile. Read it now:"
            .to_string()
    } else {
        "These messages were sent to you while you worked, before the session paused; Mother \
         Claude held them meanwhile. Read them now:"
            .to_string()
    };
    for m in messages {
        text.push_str("\n\n");
        text.push_str(m);
    }
    text
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What the guard does with a session pause `p` covers while it holds work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Watch {
    /// Nothing.
    Leave,
    /// Note that it waits on a scheduled run due `at` (`run`: what runs).
    Hold {
        at: Option<i64>,
        run: Option<String>,
    },
    /// It works again by itself: stop it (`fired`: the held run started it).
    Stop { fired: bool },
    /// A turn someone typed in a session that waited on a held run (well
    /// before the run): it goes on, and is left alone from then on.
    Release,
}

/// [`Watch`] for session `s` as of `now`. `started`: when someone started or
/// continued it from Mother Claude, if they did; `typed`: for one started
/// elsewhere whose hooks are heard, when someone last typed a prompt in it
/// (`server::hooks::typed_at`).
///
/// * Someone sent it a message, or started it since the pause began: left
///   alone.
/// * It waits on a scheduled run due before the resume (any, while the pause
///   waits for someone): held, so the run is known when it fires.
/// * It works: Mother Claude's own session is stopped again (only a wakeup,
///   a cron job or a finished background task starts one by itself — every
///   person's message goes through Mother Claude). One started elsewhere is
///   stopped when the run the pause holds has come, and — paused by hand,
///   its hooks heard — when nobody typed since the pause (a background
///   task's result, a relay that woke it); else the turn was typed there:
///   it is someone's, and goes on (a pause by hand is over).
pub fn watch_one(
    p: &Pause,
    s: &SessionSummary,
    now: i64,
    started: Option<i64>,
    typed: Option<i64>,
) -> Watch {
    let entry = p.sessions.iter().find(|ps| ps.id == s.id);
    // Someone went on with it, or resumed it by itself.
    if entry.is_some_and(|e| e.released || e.resumed_at.is_some())
        || started.is_some_and(|t| t >= p.paused_at)
    {
        return Watch::Leave;
    }
    // A manual pause still waiting for its safe moment: that turn goes on
    // until then ([`settle`]).
    if p.pausing.is_some() {
        return Watch::Leave;
    }
    // Nothing reaches it (no hooks, no tmux pane): it cannot be stopped, so
    // it is not shown as held either.
    if !s.owned
        && !matches!(
            s.control.channel,
            ControlChannel::Hooks | ControlChannel::Tmux
        )
    {
        return Watch::Leave;
    }
    if s.activity.kind == ActivityKind::Scheduled {
        let at = s.activity.resumes_at;
        if !p.hold && at.is_some_and(|at| at > p.resume_at) {
            return Watch::Leave;
        }
        let run = s
            .activity
            .detail
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(|d| d.chars().take(160).collect::<String>());
        if entry.is_some_and(|e| e.held && e.run_at == at && e.run == run) {
            return Watch::Leave;
        }
        return Watch::Hold { at, run };
    }
    if !matches!(s.status, SessionStatus::Working | SessionStatus::Starting) {
        return Watch::Leave;
    }
    let held = entry.filter(|e| e.held);
    let fired = held.is_some_and(|e| e.run_at.is_none_or(|at| now >= at - RUN_EARLY_MS));
    let untyped = p.manual() && typed.is_some_and(|t| t < p.paused_at);
    if s.owned || fired || untyped {
        Watch::Stop { fired }
    } else if held.is_some() || p.manual() {
        // Typed there (a session paused by hand: someone went on with it).
        Watch::Release
    } else {
        Watch::Leave
    }
}

/// What a stopped scheduled run is called in the resume message.
fn run_words(run: Option<&str>) -> String {
    match run {
        Some(r) => format!("the turn its scheduled run “{r}” started while it was paused"),
        None => "the turn a scheduled run (a wakeup or a cron job) started while it was paused"
            .to_string(),
    }
}

// ───────────────────────────────── the store ────────────────────────────────

/// The guard's settings, pauses and timer. AppState: `state.usage_guard`.
#[derive(Debug)]
pub struct UsageGuard {
    path: Option<PathBuf>,
    saved: Mutex<Saved>,
    /// Something changed: look now (and re-arm the timer).
    pub wake: Notify,
    /// Sessions asked to stop, and when (not asked again for a minute).
    asked: Mutex<HashMap<String, i64>>,
    /// Sessions someone started or continued from Mother Claude: when, and
    /// whether with a message ([`note_started`]).
    started: Mutex<HashMap<String, (i64, bool)>>,
}

impl UsageGuard {
    /// Load from the app data dir (`None`: memory only, for tests).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let saved = path
            .as_deref()
            .and_then(crate::persist::read_json::<Saved>)
            .map(|mut s| {
                // A hand-edited file never takes a threshold outside the range.
                s.settings.threshold_pct =
                    s.settings.threshold_pct.clamp(MIN_THRESHOLD, MAX_THRESHOLD);
                s.settings.buffer_secs = s.settings.buffer_secs.min(MAX_BUFFER_SECS);
                s
            })
            .unwrap_or_default();
        Self {
            path,
            saved: Mutex::new(saved),
            wake: Notify::new(),
            asked: Mutex::new(HashMap::new()),
            started: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Saved> {
        self.saved.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Whether session `id` may be asked to stop now: not when it was asked
    /// within `again_ms` (its interrupt may still be landing: through the
    /// hooks [`ASK_AGAIN_MS`], Mother Claude's own [`ASK_AGAIN_OWNED_MS`]);
    /// else it is noted as asked now.
    fn ask_once(&self, id: &str, now: i64, again_ms: i64) -> bool {
        let mut asked = self.asked.lock().unwrap_or_else(|p| p.into_inner());
        asked.retain(|_, at| now - *at < ASK_AGAIN_MS.max(again_ms));
        if asked.get(id).is_some_and(|at| now - *at < again_ms) {
            return false;
        }
        asked.insert(id.to_string(), now);
        true
    }

    /// When someone started or continued session `id`, if they did — for a
    /// pause by hand only with a message (`manual`; [`note_started`]).
    pub fn started_at(&self, id: &str, manual: bool) -> Option<i64> {
        self.started
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .filter(|(_, message)| *message || !manual)
            .map(|(at, _)| *at)
    }

    fn save(&self, s: &Saved) {
        if let Some(path) = &self.path {
            if let Err(e) = crate::persist::write_json_private(path, s) {
                tracing::warn!(error = %e, "could not save the usage guard's state");
            }
        }
    }

    /// Change the saved state, write it, and say so to everyone.
    fn change<R>(&self, state: &AppState, f: impl FnOnce(&mut Saved) -> R) -> R {
        let r = {
            let mut s = self.lock();
            let r = f(&mut s);
            prune(&mut s, now_ms());
            self.save(&s);
            r
        };
        state.broadcast(ServerEvent::UsageGuard);
        self.wake.notify_one();
        r
    }

    pub fn settings(&self) -> GuardSettings {
        self.lock().settings.clone()
    }

    pub fn view(&self) -> GuardView {
        let s = self.lock();
        let mut pauses: Vec<Pause> = s.pauses.iter().filter(|p| p.active()).cloned().collect();
        for kind in [PauseKind::Limit, PauseKind::Manual] {
            pauses.extend(
                s.pauses
                    .iter()
                    .filter(|p| !p.active() && p.kind == kind)
                    .rev()
                    .take(HISTORY)
                    .cloned(),
            );
        }
        // The text of the messages a pause holds stays here: clients get
        // how many.
        for e in pauses.iter_mut().flat_map(|p| p.sessions.iter_mut()) {
            e.message_count = u32::try_from(e.messages.len()).unwrap_or(u32::MAX);
            e.messages.clear();
        }
        GuardView {
            settings: s.settings.clone(),
            pauses,
        }
    }

    /// The active pauses.
    pub fn active(&self) -> Vec<Pause> {
        self.lock()
            .pauses
            .iter()
            .filter(|p| p.active())
            .cloned()
            .collect()
    }

    /// The active pause that holds `s` now, a manual one first: its new
    /// work waits (Mother Claude's scheduled prompts too). A limit's covers
    /// every session of its account (and model) but one someone went on
    /// with since.
    pub fn holding(&self, s: &SessionSummary) -> Option<Pause> {
        let g = self.lock();
        let held = |p: &&Pause| p.active() && p.covers(s) && !gone_on(p, &s.id);
        g.pauses
            .iter()
            .filter(held)
            .find(|p| p.manual())
            .or_else(|| g.pauses.iter().find(held))
            .cloned()
    }

    /// The active manual pause of session `id`, if any.
    pub fn manual_of(&self, id: &str) -> Option<Pause> {
        self.lock()
            .pauses
            .iter()
            .find(|p| p.active() && p.manual() && p.session.as_deref() == Some(id))
            .cloned()
    }

    /// An active pause of a whole account (for teams' admission).
    pub fn account_pause(&self, account: &str) -> Option<Pause> {
        self.lock()
            .pauses
            .iter()
            .find(|p| p.active() && !p.manual() && p.account == account && p.model.is_none())
            .cloned()
    }

    /// An active pause of `account`'s weekly window for `model` (an alias
    /// such as `opus` or a full id).
    pub fn model_pause(&self, account: &str, model: &str) -> Option<Pause> {
        if model.trim().is_empty() {
            return None;
        }
        let info = ModelInfo {
            id: model.to_string(),
            label: String::new(),
            context_window: None,
        };
        self.lock()
            .pauses
            .iter()
            .find(|p| {
                p.active()
                    && !p.manual()
                    && p.account == account
                    && p.model.is_some()
                    && model_matches(p.model.as_deref(), Some(&info))
            })
            .cloned()
    }
}

/// Whether someone went on with session `id` in pause `p` (a message, a
/// resume of that session alone): `p` holds it no longer.
fn gone_on(p: &Pause, id: &str) -> bool {
    p.sessions
        .iter()
        .any(|e| e.id == id && (e.released || e.resumed_at.is_some()))
}

/// Keep the active pauses, the last [`HISTORY`] ended ones of each kind,
/// and hold-offs whose window has not reset yet.
fn prune(s: &mut Saved, now: i64) {
    for kind in [PauseKind::Limit, PauseKind::Manual] {
        let ended = s
            .pauses
            .iter()
            .filter(|p| !p.active() && p.kind == kind)
            .count();
        if ended > HISTORY {
            let mut drop = ended - HISTORY;
            s.pauses.retain(|p| {
                if drop > 0 && !p.active() && p.kind == kind {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }
    s.held_off.retain(|h| h.until > now);
}

// ──────────────────────────────── the API ───────────────────────────────────

pub fn view(state: &AppState) -> GuardView {
    state.usage_guard.view()
}

/// Whether a pause began to hold session `id` at `since` or later, also one that
/// is over.
pub fn paused_since(state: &AppState, id: &str, since: i64) -> bool {
    let s = state.usage_guard.lock();
    s.pauses.iter().any(|p| {
        let of = p.session.as_deref() == Some(id) || p.sessions.iter().any(|e| e.id == id);
        of && p.paused_at >= since
    })
}

/// How many pauses are active.
pub fn active_count(state: &AppState) -> usize {
    state.usage_guard.active().len()
}

/// Apply a settings change.
pub fn set_settings(state: &AppState, patch: &SettingsPatch) -> Result<GuardView, String> {
    let next = state.usage_guard.settings().with(patch)?;
    let ids = state.usage_guard.change(state, |s| {
        s.settings = next;
        // When they resume by itself can change.
        s.pauses
            .iter()
            .filter(|p| p.active())
            .flat_map(held_ids)
            .collect::<Vec<String>>()
    });
    publish_paused_later(state, ids);
    Ok(view(state))
}

/// `Don't resume` (`hold`), or let the timer resume it again.
pub fn set_hold(state: &AppState, id: &str, hold: bool) -> Result<GuardView, String> {
    let found = state.usage_guard.change(state, |s| {
        match s.pauses.iter_mut().find(|p| p.id == id && p.active()) {
            // A pause by hand waits for someone, always.
            Some(p) if p.manual() => Some(Vec::new()),
            Some(p) => {
                p.hold = hold;
                Some(held_ids(p))
            }
            None => None,
        }
    });
    let Some(ids) = found else {
        return Err("No such pause.".into());
    };
    publish_paused_later(state, ids);
    Ok(view(state))
}

/// Forget a pause without resuming its sessions.
pub fn dismiss(state: &AppState, id: &str) -> Result<GuardView, String> {
    let found = state.usage_guard.change(state, |s| {
        match s.pauses.iter_mut().find(|p| p.id == id && p.active()) {
            Some(p) => {
                p.ended = Some(Ended::Dismissed);
                p.ended_at = Some(now_ms());
                let asked = p.pausing.take().is_some_and(|x| x.next_tool);
                // Not paused again before its reset: someone saw it.
                if !p.manual() {
                    s.held_off.push(HeldOff {
                        account: p.account.clone(),
                        window: p.window.clone(),
                        until: p.resets_at,
                    });
                }
                // The messages it held are not left behind (only them: its
                // work is not resumed).
                let held: Vec<PausedSession> = p
                    .sessions
                    .iter()
                    .filter(|e| !e.messages.is_empty() && !e.released && e.resumed_at.is_none())
                    .map(|e| PausedSession {
                        doing: Vec::new(),
                        ..e.clone()
                    })
                    .collect();
                Some((
                    held_ids(p),
                    asked.then(|| p.session.clone()).flatten(),
                    held,
                    p.clone(),
                ))
            }
            None => None,
        }
    });
    let Some((ids, asked, held, from)) = found else {
        return Err("No such pause.".into());
    };
    if let Some(session) = asked {
        crate::server::hooks::cancel_interrupt(state, &session);
    }
    publish_paused_later(state, ids);
    hand_over_held_later(state, from, held);
    Ok(view(state))
}

/// *Dismiss pause* (`DELETE /api/usage-guard/pauses/{id}`). One Mother
/// Claude kept for a session ([`Pause::kept`]) hands the messages it holds
/// over first, and while nothing reaches the session it stays unless
/// `drop` (`409 confirm_drop`, with how many): dropping them is the
/// person's choice, never ours. Any other: [`dismiss`].
pub async fn dismiss_pause(state: &AppState, id: &str, drop: bool) -> ApiResult<GuardView> {
    let now = now_ms();
    // Claimed first, as a resume is, so nothing else takes it meanwhile.
    let claimed = state.usage_guard.change(state, |s| {
        let p = s
            .pauses
            .iter_mut()
            .find(|p| p.id == id && p.active() && p.kept)?;
        p.ended = Some(Ended::Dismissed);
        p.ended_at = Some(now);
        Some(p.clone())
    });
    let Some(p) = claimed else {
        return dismiss(state, id)
            .map_err(|_| ApiError::not_found("pause_not_found", "No such pause."));
    };
    let session = p.session.clone().unwrap_or_default();
    // Only its messages: what it kept of the work is not resumed.
    let held = p
        .sessions
        .iter()
        .find(|e| e.id == session && !e.messages.is_empty() && !e.released)
        .map(|e| PausedSession {
            doing: Vec::new(),
            ..e.clone()
        });
    if let Some(ps) = held {
        let n = ps.messages.len();
        if let Err(why) = hand_over_held(state, &ps).await {
            if !drop {
                // As it was: nothing changed but why.
                state.usage_guard.change(state, |s| {
                    if let Some(x) = s.pauses.iter_mut().find(|x| {
                        x.id == id && x.ended == Some(Ended::Dismissed) && x.ended_at == Some(now)
                    }) {
                        x.ended = None;
                        x.ended_at = None;
                        if let Some(e) = x.sessions.iter_mut().find(|e| e.id == session) {
                            e.resume_error = Some(why.clone());
                        }
                    }
                });
                publish_paused(state, std::slice::from_ref(&session)).await;
                let what = if n == 1 {
                    "the message".to_string()
                } else {
                    format!("the {n} messages")
                };
                return Err(ApiError::conflict(
                    "confirm_drop",
                    format!(
                        "Mother Claude can't reach this session to hand it {what} the pause \
                         holds ({why}). Dismiss it anyway only to drop {}.",
                        if n == 1 { "it" } else { "them" }
                    ),
                )
                .with("messages", n));
            }
            tracing::warn!(session = %session, messages = n, error = %why, "dropped the messages a kept pause held, as asked");
        }
    }
    publish_paused(state, std::slice::from_ref(&session)).await;
    Ok(view(state))
}

/// Hand session `ps.id` the messages a pause that ends held (they were sent
/// before it paused): to another pause that still holds the session (it
/// resumes with them), else at once.
async fn hand_over_held(state: &AppState, ps: &PausedSession) -> Result<(), String> {
    let holder = match state.find_session(&ps.id).await {
        Some(sum) => state
            .usage_guard
            .active()
            .into_iter()
            .find(|q| q.covers(&sum) && !gone_on(q, &ps.id))
            .map(|q| q.id),
        None => None,
    };
    if let Some(q) = holder {
        state
            .usage_guard
            .change(state, |s| hand_over(&mut s.pauses, &q, ps));
        publish_paused(state, std::slice::from_ref(&ps.id)).await;
        return Ok(());
    }
    send_resume(state, ps, &held_messages(&ps.messages)).await
}

/// [`hand_over_held`] for the sessions a dismissed pause (`from`) held
/// messages of, from code that cannot wait. What reaches nothing stays
/// paused ([`keep_all`]) — but a kept pause's own: dismissing that one
/// without reaching the session was the person's choice to drop them.
fn hand_over_held_later(state: &AppState, from: Pause, entries: Vec<PausedSession>) {
    if entries.is_empty() {
        return;
    }
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let st = state.clone();
    rt.spawn(async move {
        let mut unreached: Vec<(PausedSession, String)> = Vec::new();
        let mut going: Vec<String> = Vec::new();
        for ps in entries {
            let working = st.find_session(&ps.id).await.is_some_and(|s| {
                s.live && matches!(s.status, SessionStatus::Working | SessionStatus::Starting)
            });
            if let Err(why) = hand_over_held(&st, &ps).await {
                tracing::warn!(session = %ps.id, error = %why, "held messages could not be handed over");
                if working {
                    going.push(ps.id.clone());
                }
                // Only the messages are still to go.
                let only_messages = PausedSession {
                    stopped: false,
                    todos: None,
                    ..ps
                };
                unreached.push((only_messages, why));
            }
        }
        if !from.kept {
            keep_all(&st, &from, unreached, &going).await;
        }
    });
}

/// The sessions pause `p` names: its own (paused by hand) and its list's.
fn held_ids(p: &Pause) -> Vec<String> {
    let mut ids: Vec<String> = p.session.iter().cloned().collect();
    for e in &p.sessions {
        if !ids.contains(&e.id) {
            ids.push(e.id.clone());
        }
    }
    ids
}

/// Someone sent session `id` a message: a pause leaves it alone from now on
/// (also one that was idle when it paused, so not on its list yet), and
/// one they paused by hand is over. What the pauses had stopped of it, for
/// that message to say ([`went_on_note`]): it takes the resume's place.
pub async fn note_message(state: &AppState, id: &str) -> Option<String> {
    if state.usage_guard.active().is_empty() {
        return None;
    }
    let summary = state.find_session(id).await;
    let (touched, doing, messages, cancel) = {
        let mut s = state.usage_guard.lock();
        let doing = stopped_of(&s.pauses, id);
        let messages = messages_of(&s.pauses, id);
        // A pause by hand still waiting for its moment through the hooks:
        // its interrupt is called off.
        let cancel = s.pauses.iter().any(|p| {
            p.active()
                && p.manual()
                && p.session.as_deref() == Some(id)
                && p.pausing.as_ref().is_some_and(|x| x.next_tool)
        });
        let touched = release(&mut s.pauses, id, summary.as_ref());
        if touched {
            state.usage_guard.save(&s);
        }
        (touched, doing, messages, cancel)
    };
    if cancel {
        crate::server::hooks::cancel_interrupt(state, id);
    }
    if touched {
        state.broadcast(ServerEvent::UsageGuard);
        publish_paused(state, &[id.to_string()]).await;
    }
    (!doing.is_empty() || !messages.is_empty()).then(|| went_on_note(&doing, &messages))
}

/// Nobody goes on with session `id`: another one has its work, and no pause resumes
/// it. The messages they held for it, for that one.
pub async fn let_go(state: &AppState, id: &str) -> Vec<String> {
    let held = messages_of(&state.usage_guard.lock().pauses, id);
    let _ = note_message(state, id).await;
    held
}

/// What a message that goes on with session `id` would start with
/// ([`note_message`]), releasing nothing: for a caller that must know
/// before it sends (how long it gets, a continue's prompt).
pub fn went_on(state: &AppState, id: &str) -> Option<String> {
    let s = state.usage_guard.lock();
    let doing = stopped_of(&s.pauses, id);
    let messages = messages_of(&s.pauses, id);
    (!doing.is_empty() || !messages.is_empty()).then(|| went_on_note(&doing, &messages))
}

/// What Mother Claude kept for session `id` of a pause that ended without
/// reaching it ([`Pause::kept`]), for the first message of its role's next
/// start: what its *Resume* would say — and to a new conversation in its place
/// (`anew`), which knows nothing of what stopped, the messages it held alone.
/// Releases nothing. `None`: nothing is kept, or a person's own pause holds the
/// session, which waits for them.
pub fn kept_words(state: &AppState, id: &str, anew: bool) -> Option<String> {
    let mut pauses = state.usage_guard.active();
    let mut holding = pauses.iter().filter(|p| p.holds(id)).peekable();
    holding.peek()?;
    if !holding.all(|p| p.kept) {
        return None;
    }
    let taken = take_out(&mut pauses, id, None, now_ms())?;
    Some(
        match (anew || !taken.entry.stopped, &taken.entry.messages) {
            (false, _) => told_what_stopped(taken.intro, &taken.entry),
            (true, held) if held.is_empty() => String::new(),
            (true, held) => held_messages(held),
        },
    )
}

/// What the active pauses that hold session `id` stopped of it (each named
/// once).
pub fn stopped_of(pauses: &[Pause], id: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in pauses.iter().filter(|p| p.holds(id)) {
        for e in p.sessions.iter().filter(|e| e.id == id && e.stopped) {
            for d in &e.doing {
                if !out.contains(d) {
                    out.push(d.clone());
                }
            }
        }
    }
    out
}

/// The messages the active pauses that hold session `id` took back from
/// its queue, in order.
pub fn messages_of(pauses: &[Pause], id: &str) -> Vec<String> {
    pauses
        .iter()
        .filter(|p| p.holds(id))
        .flat_map(|p| p.sessions.iter().filter(|e| e.id == id))
        .flat_map(|e| e.messages.iter().cloned())
        .collect()
}

/// The note before a message someone sends a session a pause had stopped
/// work of, or held messages of: it goes on with their message instead of
/// the resume.
pub fn went_on_note(doing: &[String], messages: &[String]) -> String {
    let mut text = String::new();
    if !doing.is_empty() {
        text.push_str("(Mother Claude had paused this session. When it paused, this was stopped:");
        for d in doing {
            text.push_str("\n- ");
            text.push_str(d);
        }
        text.push_str("\nStart that again if it is still needed.)");
    }
    if !messages.is_empty() {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&held_messages(messages));
        text.push_str("\n\nThen this new message:");
    }
    text
}

/// Someone started or continued session `id` from Mother Claude (New
/// session, Continue, a session tool's start; `message`: with a prompt): a
/// limit's pause that began before leaves it alone ([`watch_one`]). A pause
/// by hand only when it came with a message — that message ended it
/// ([`note_message`]); a Continue without one leaves it holding the session
/// until its *Resume* or a message, nothing it holds lost.
pub fn note_started(state: &AppState, id: &str, message: bool) {
    let now = now_ms();
    let mut started = state
        .usage_guard
        .started
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    started.retain(|_, (at, _)| now - *at < STARTED_TTL_MS);
    started.insert(id.to_string(), (now, message));
}

/// What [`mark_message`] replaced, for [`unmark_message`] (`None`: nothing
/// was marked).
pub type MessageMark = Option<Option<(i64, bool)>>;

/// A message is about to go to session `id`, the pauses letting go of it
/// only once it is in ([`note_message`]): meanwhile the turn it starts is
/// left alone ([`watch_one`]), as one someone started.
pub fn mark_message(state: &AppState, id: &str) -> MessageMark {
    if state.usage_guard.active().is_empty() {
        return None;
    }
    let mut started = state
        .usage_guard
        .started
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    Some(started.insert(id.to_string(), (now_ms(), true)))
}

/// The message [`mark_message`] marked was refused: as before it, so the
/// pauses go on holding the session.
pub fn unmark_message(state: &AppState, id: &str, mark: MessageMark) {
    let Some(before) = mark else {
        return;
    };
    let mut started = state
        .usage_guard
        .started
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    match before {
        Some(was) => started.insert(id.to_string(), was),
        None => started.remove(id),
    };
}

/// End session `id`'s manual pause: someone went on with it (a message, a
/// start). Whether there was one.
pub fn end_manual(pauses: &mut [Pause], id: &str, now: i64) -> bool {
    let mut ended = false;
    for p in pauses
        .iter_mut()
        .filter(|p| p.active() && p.manual() && p.session.as_deref() == Some(id))
    {
        p.ended = Some(Ended::ResumedByHand);
        p.ended_at = Some(now);
        p.pausing = None;
        for e in p.sessions.iter_mut().filter(|e| e.id == id) {
            e.released = true;
        }
        ended = true;
    }
    ended
}

/// Mark session `id` (`summary`: what the session list knows of it) left
/// alone in every active pause that has it or covers it. Whether anything
/// changed.
pub fn release(pauses: &mut [Pause], id: &str, summary: Option<&SessionSummary>) -> bool {
    // A manual pause is over: they chose to go on.
    let mut touched = end_manual(pauses, id, now_ms());
    for p in pauses.iter_mut().filter(|p| p.active() && !p.manual()) {
        match p.sessions.iter_mut().find(|ps| ps.id == id) {
            Some(ps) => {
                if !ps.released {
                    ps.released = true;
                    touched = true;
                }
            }
            None => {
                if let Some(sum) = summary.filter(|sum| p.covers(sum)) {
                    p.sessions.push(PausedSession {
                        id: id.to_string(),
                        name: session_name(sum),
                        owned: sum.owned,
                        cwd: sum.cwd.clone(),
                        released: true,
                        ..Default::default()
                    });
                    touched = true;
                }
            }
        }
    }
    touched
}

/// What the plan-usage reader needs: whether the guard watches `account`'s
/// windows, and whether one is near the threshold.
pub fn read_wants(state: &AppState, windows: &[PlanWindow]) -> (bool, bool) {
    let settings = state.usage_guard.settings();
    (settings.enabled, near(&settings, windows, now_ms()))
}

/// Why teams start nothing on `account` with `model` now: a pause of the
/// whole account, or of that model's weekly window.
pub fn admission_reason(state: &AppState, account: &str, model: &str, now: i64) -> Option<String> {
    let p = state
        .usage_guard
        .account_pause(account)
        .or_else(|| state.usage_guard.model_pause(account, model))?;
    Some(pause_reason(&p, now))
}

/// [`admission_reason`] in words.
pub fn pause_reason(p: &Pause, now: i64) -> String {
    let when = if p.hold {
        "until someone resumes it".to_string()
    } else {
        format!("it resumes {}", span_text(p.resume_at - now))
    };
    let whose = if p.model.is_some() {
        "this account's sessions on that model"
    } else {
        "this account's sessions"
    };
    format!(
        "Mother Claude paused {whose} at {:.0} % of {} ({when})",
        p.pct,
        window_words(&p.window, &p.label)
    )
}

// ─────────────────────────────── the loop ───────────────────────────────────

pub fn start(state: &AppState) {
    let st = state.clone();
    tokio::spawn(async move { run(st).await });
}

async fn run(state: AppState) {
    state.sessions_read().await;
    // While a pause holds work, every change to the session list is looked
    // at within a second: a scheduled run that starts a turn is stopped at
    // once, not at the next tick.
    let mut bus = Some(state.bus.subscribe());
    loop {
        step(&state).await;
        let until = tokio::time::Instant::now() + next_wait(&state, now_ms());
        loop {
            let changed = async {
                match bus.as_mut() {
                    Some(rx) => rx.recv().await.map(Some),
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = tokio::time::sleep_until(until) => break,
                _ = state.usage_guard.wake.notified() => break,
                ev = changed => match ev {
                    Ok(Some(ev))
                        if matches!(*ev, ServerEvent::Sessions { .. })
                            && active_count(&state) > 0 =>
                    {
                        tokio::time::sleep(MIN_WAIT).await;
                        break;
                    }
                    Err(RecvError::Closed) => bus = None,
                    // Other events, or a lag (the next change catches up).
                    _ => {}
                },
            }
        }
    }
}

/// Until the next look: the tick, or a pause's resume time if sooner (the
/// timer); never less than [`MIN_WAIT`], so a pause that stays due (a resume
/// that could not run) never spins the loop.
fn next_wait(state: &AppState, now: i64) -> Duration {
    wait_until_next(
        &state.usage_guard.settings(),
        &state.usage_guard.active(),
        now,
    )
}

/// [`next_wait`] over the settings and the active pauses.
pub fn wait_until_next(settings: &GuardSettings, active: &[Pause], now: i64) -> Duration {
    if !settings.auto_resume {
        return TICK;
    }
    let next_resume = active
        .iter()
        .filter(|p| p.active() && !p.hold)
        .map(|p| p.resume_at)
        .min();
    match next_resume {
        Some(at) if at - now < TICK.as_millis() as i64 => {
            Duration::from_millis((at - now).max(MIN_WAIT.as_millis() as i64) as u64)
        }
        _ => TICK,
    }
}

/// One look, as the loop takes it (tests drive it).
pub async fn tick(state: &AppState) {
    step(state).await;
}

/// One look: pause what reached the threshold, hold scheduled runs and stop
/// again what started by itself, resume what is due.
async fn step(state: &AppState) {
    let settings = state.usage_guard.settings();
    let now = now_ms();
    if settings.enabled {
        for (account, windows) in accounts_windows(state) {
            for w in windows {
                let (pauses, held) = {
                    let s = state.usage_guard.lock();
                    let held: Vec<(String, String, i64)> = s
                        .held_off
                        .iter()
                        .map(|h| (h.account.clone(), h.window.clone(), h.until))
                        .collect();
                    (s.pauses.clone(), held)
                };
                if should_pause(&settings, &w, &account, &pauses, &held, now) {
                    pause(state, &settings, &account, &w).await;
                }
            }
        }
    }
    // Sessions paused by hand, whatever the settings: the safe moment of
    // one still pausing, then what every pause holds.
    manual::settle(state).await;
    watch_sessions(state, &settings).await;
    for p in state.usage_guard.active() {
        if p.manual() || p.hold || p.resume_at > now_ms() {
            continue;
        }
        if !settings.auto_resume {
            continue;
        }
        due(state, &settings, p).await;
    }
}

/// Every account's windows (those with plan usage).
fn accounts_windows(state: &AppState) -> Vec<(String, Vec<PlanWindow>)> {
    let mut out = Vec::new();
    let default = crate::claude::usage::current(state);
    if default.available {
        out.push((DEFAULT_ID.to_string(), default.windows));
    }
    for (id, u) in crate::claude::usage::others(state) {
        if u.available {
            out.push((id, u.windows));
        }
    }
    out
}

fn new_id() -> String {
    format!("up_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}

fn session_name(s: &SessionSummary) -> String {
    s.title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| Some(s.name.clone()).filter(|n| !n.trim().is_empty()))
        .unwrap_or_else(|| s.project_name.clone())
}

/// Pause window `w` of `account`.
async fn pause(state: &AppState, settings: &GuardSettings, account: &str, w: &PlanWindow) {
    let now = now_ms();
    let Some(resets_at) = w.resets_at else {
        return;
    };
    let model = match scope_of(&w.key) {
        Some(Scope::Model(m)) => Some(m),
        _ => None,
    };
    let mut pause = Pause {
        id: new_id(),
        account: account.to_string(),
        account_name: crate::claude::switch::account_name(state, account),
        window: w.key.clone(),
        label: w.label.clone(),
        pct: w.pct,
        threshold_pct: settings.threshold_pct,
        paused_at: now,
        resets_at,
        resume_at: resets_at + i64::from(settings.buffer_secs) * 1000,
        model,
        ..Default::default()
    };
    let sessions: Vec<SessionSummary> = {
        let snap = state.snapshot.read().await;
        snap.sessions
            .iter()
            .filter(|s| s.is_claude() && s.live && s.lives_on.is_none() && pause.covers(s))
            .filter(|s| s.owned || settings.include_elsewhere)
            .cloned()
            .collect()
    };
    // Recorded first, so a turn that ends meanwhile is not taken for one
    // that started by itself. A session waiting on a scheduled run is held:
    // when the run starts a turn, it is stopped too.
    for s in &sessions {
        if is_api_conversation(state, &s.id).await {
            continue;
        }
        if let Some(ps) = stop_session(state, s, None, true).await {
            pause.sessions.push(ps);
        } else if let Watch::Hold { at, run } = watch_one(
            &pause,
            s,
            now,
            state.usage_guard.started_at(&s.id, false),
            None,
        ) {
            pause.sessions.push(held_entry(s, at, run));
        }
    }
    let stopped = pause.sessions.iter().filter(|s| s.stopped).count();
    let held = pause.sessions.iter().filter(|s| s.held).count();
    let words = window_words(&pause.window, &pause.label);
    let when = span_text(pause.resume_at - now);
    let mut text = match stopped {
        0 => format!(
            "{} reached {:.0} % of {words}: Mother Claude holds its work until the limit resets \
             ({when}).",
            pause.account_name, pause.pct
        ),
        n => format!(
            "{} reached {:.0} % of {words}: Mother Claude paused {n} session{} and resumes {} \
             after the reset ({when}).",
            pause.account_name,
            pause.pct,
            if n == 1 { "" } else { "s" },
            if n == 1 { "it" } else { "them" },
        ),
    };
    if held > 0 {
        text.push_str(&format!(
            " The scheduled runs of {held} more session{} wait until then.",
            if held == 1 { "" } else { "s" }
        ));
    }
    tracing::info!(account, window = %pause.window, pct = pause.pct, stopped, "usage guard paused");
    ws::publish_notice(state, NoticeLevel::Warning, text.clone(), None);
    crate::server::push::on_budget_alert(
        state,
        &format!("usage:{}", pause.id),
        &format!("Paused at {:.0} % of {words}", pause.pct),
        &text,
    );
    let ids: Vec<String> = pause.sessions.iter().map(|s| s.id.clone()).collect();
    state.usage_guard.change(state, |s| s.pauses.push(pause));
    publish_paused(state, &ids).await;
}

/// A conversation of the HTTP API (`crate::bridge`): its client sends each
/// turn and reads the answer, so the guard never cuts one off; the client
/// sees the limit's own error, as it would without Mother Claude.
async fn is_api_conversation(state: &AppState, id: &str) -> bool {
    state.bridge.thread(id).await.is_some()
}

/// A held entry for `s`, which waits on a scheduled run due `at`.
fn held_entry(s: &SessionSummary, at: Option<i64>, run: Option<String>) -> PausedSession {
    PausedSession {
        id: s.id.clone(),
        name: session_name(s),
        owned: s.owned,
        cwd: s.cwd.clone(),
        held: true,
        run_at: at,
        run,
        ..Default::default()
    }
}

/// Stop what `s` is doing; what to remember of it (`None`: nothing ran).
/// `turn`: what its turn is called (default: the turn it was working on).
async fn stop_session(
    state: &AppState,
    s: &SessionSummary,
    turn: Option<String>,
    agents: bool,
) -> Option<PausedSession> {
    let working = matches!(s.status, SessionStatus::Working | SessionStatus::Starting);
    stop_work(state, s, working, turn, agents).await
}

/// [`stop_session`]: `interrupt` its turn (it runs one), and with `agents`
/// an owned session's background agents and workflows.
async fn stop_work(
    state: &AppState,
    s: &SessionSummary,
    interrupt: bool,
    turn: Option<String>,
    agents: bool,
) -> Option<PausedSession> {
    let mut doing: Vec<String> = Vec::new();
    let mut stopped = false;
    // Messages queued behind an owned session's turn would start the next
    // one as soon as it stops: taken back first, handed over when it goes
    // on.
    let mut messages = if interrupt && s.owned {
        take_back_queued(state, &s.id).await
    } else {
        Vec::new()
    };
    if interrupt {
        match crate::server::routes::control::interrupt_session(state, &s.id).await {
            Ok(()) => {
                stopped = true;
                doing.push(turn.unwrap_or_else(|| "the turn it was working on".to_string()));
            }
            Err(e) => {
                tracing::debug!(session = %s.id, error = %e.message, "usage guard could not interrupt");
                // Its turn goes on: what was taken back is queued again.
                put_back(state, &s.id, std::mem::take(&mut messages)).await;
            }
        }
    }
    // An owned session's background agents and workflows spend usage too
    // (`agents`: they stop with it).
    if s.owned && agents {
        let tasks = crate::claude::owned::live_state(state, &s.id)
            .map(|l| l.tasks.clone())
            .unwrap_or_default();
        for t in tasks.iter().filter(|t| {
            matches!(t.status.as_str(), "running" | "pending")
                && !t.ambient
                && t.task_type
                    .as_deref()
                    .is_some_and(|k| k.contains("agent") || k.contains("workflow"))
        }) {
            if crate::claude::owned::stop_task(state, &s.id, &t.id)
                .await
                .is_ok()
            {
                stopped = true;
                let what = if t
                    .task_type
                    .as_deref()
                    .is_some_and(|k| k.contains("workflow"))
                {
                    "Workflow"
                } else {
                    "Agent"
                };
                doing.push(format!("{what} “{}”", t.description.trim()));
            }
        }
    } else if !s.owned && agents {
        // Started elsewhere: what was running is said, even if only the
        // main turn could be stopped.
        let (agents, workflows) = state.agents.for_session(&s.id);
        if stopped {
            for a in agents
                .iter()
                .filter(|a| a.status == AgentStatus::Running)
                .take(8)
            {
                doing.push(format!("Agent “{}”", a.label.trim()));
            }
            for w in workflows
                .iter()
                .filter(|w| w.status == WorkflowStatus::Running)
                .take(4)
            {
                doing.push(format!("Workflow “{}”", w.name.trim()));
            }
        }
    }
    if !stopped {
        return None;
    }
    Some(PausedSession {
        stopped,
        doing,
        messages,
        ..entry_for(state, s)
    })
}

/// Take back the messages queued behind owned session `id`'s turn (they
/// would start its next turn as soon as it stops): their text, held for
/// when it goes on. All of them or none, so they keep their order: one
/// with images, one a caller without the dangerous right sent, or more
/// than [`HELD_BUDGET`] in all (with what is held already) leaves the queue
/// as it is — the turn the CLI starts on it is stopped as one that started
/// by itself, its text in the conversation. One the CLI took meanwhile
/// stays with that turn.
pub(super) async fn take_back_queued(state: &AppState, id: &str) -> Vec<String> {
    let queued = state.control.queued_messages(id);
    if queued.is_empty() {
        return Vec::new();
    }
    if !may_hold(&queued, held_bytes(state, id)) {
        tracing::info!(session = %id, queued = queued.len(), "a pause leaves the messages queued behind its turn as they are");
        return Vec::new();
    }
    let mut out = Vec::new();
    for (mid, content, _) in queued {
        match crate::claude::owned::hold_queued(state, id, &mid).await {
            Ok(()) => out.push(content.text),
            Err(e) => {
                tracing::debug!(session = %id, error = %e.message, "a queued message stays queued")
            }
        }
    }
    if !out.is_empty() {
        tracing::info!(session = %id, held = out.len(), "a pause holds the messages queued behind its turn");
    }
    out
}

/// The most text a pause holds for one session: with the resume message, or
/// a message someone sends instead, it still fits one message
/// ([`crate::claude::owned::MAX_TEXT_BYTES`]).
pub const HELD_BUDGET: usize = crate::claude::owned::MAX_TEXT_BYTES / 4;
// With the resume, or with a message much longer than people send, it fits.
const _: () = assert!(HELD_BUDGET * 2 < crate::claude::owned::MAX_TEXT_BYTES);

/// Whether a pause takes back the messages `queued` behind a turn (`held`:
/// the bytes it holds for that session already): every one of them, text
/// only, from callers with the dangerous right, within [`HELD_BUDGET`].
pub fn may_hold(
    queued: &[(String, crate::claude::control::QueuedContent, bool)],
    held: usize,
) -> bool {
    let size: usize = queued.iter().map(|(_, c, _)| c.text.len()).sum();
    queued
        .iter()
        .all(|(_, c, restricted)| !restricted && c.images.is_empty() && !c.text.trim().is_empty())
        && held + size <= HELD_BUDGET
}

/// The bytes the active pauses hold for session `id` already.
fn held_bytes(state: &AppState, id: &str) -> usize {
    messages_of(&state.usage_guard.lock().pauses, id)
        .iter()
        .map(String::len)
        .sum()
}

/// How many of the messages queued behind owned session `id`'s turn a pause
/// would hold now ([`take_back_queued`]): all of them, or none.
pub(super) fn would_hold(state: &AppState, id: &str) -> usize {
    let queued = state.control.queued_messages(id);
    if may_hold(&queued, held_bytes(state, id)) {
        queued.len()
    } else {
        0
    }
}

/// Messages [`take_back_queued`] took that are not held after all: queued
/// again (or sent), in order, as they were.
pub(super) async fn put_back(state: &AppState, id: &str, messages: Vec<String>) {
    for m in messages {
        if let Err(e) = crate::claude::owned::send(state, id, &m, &[]).await {
            tracing::warn!(session = %id, error = %e.message, "a held message could not be queued again");
        }
    }
}

/// What a pause keeps of `s` (nothing stopped yet): how to continue it as
/// it ran, should its process end meanwhile.
fn entry_for(state: &AppState, s: &SessionSummary) -> PausedSession {
    let live = crate::claude::owned::live_state(state, &s.id);
    PausedSession {
        id: s.id.clone(),
        name: session_name(s),
        owned: s.owned,
        cwd: s.cwd.clone(),
        todos: s.todos.as_ref().map(|t| (t.done, t.total)),
        permission_mode: s.permission_mode.clone(),
        model: live
            .as_ref()
            .and_then(crate::claude::switch::carried_model)
            .or_else(|| s.model.as_ref().map(|m| m.id.clone())),
        effort: live
            .as_ref()
            .and_then(crate::claude::switch::carried_effort)
            .or_else(|| s.effort.clone()),
        ..Default::default()
    }
}

/// While pauses hold work, every session they cover ([`watch_one`]): one
/// waiting on a scheduled run is held; one that works again by itself is
/// stopped again — Mother Claude's own on any turn nobody sent it, one
/// started elsewhere when the run its pause holds starts a turn; a turn
/// someone typed in a held session elsewhere releases it.
async fn watch_sessions(state: &AppState, settings: &GuardSettings) {
    // A limit's pause while the guard is on (and a session started
    // elsewhere only when it reaches those); one paused by hand, always.
    let watched = |p: &Pause, s: &SessionSummary| {
        p.covers(s) && (p.manual() || (settings.enabled && (s.owned || settings.include_elsewhere)))
    };
    let active = state.usage_guard.active();
    if active.is_empty() {
        return;
    }
    let now = now_ms();
    let sessions: Vec<SessionSummary> = {
        let snap = state.snapshot.read().await;
        snap.sessions
            .iter()
            .filter(|s| s.is_claude() && s.live && s.lives_on.is_none())
            .filter(|s| active.iter().any(|p| watched(p, s)))
            .cloned()
            .collect()
    };
    for s in sessions {
        if is_api_conversation(state, &s.id).await {
            continue;
        }
        let typed = if s.owned {
            None
        } else {
            crate::server::hooks::typed_at(state, &s.id)
        };
        for p in active.iter().filter(|p| watched(p, &s)) {
            let pid = p.id.clone();
            let started = state.usage_guard.started_at(&s.id, p.manual());
            match watch_one(p, &s, now, started, typed) {
                Watch::Leave => {}
                Watch::Hold { at, run } => {
                    let entry = held_entry(&s, at, run);
                    state.usage_guard.change(state, |saved| {
                        if let Some(p) = active_mut(saved, &pid) {
                            match p.sessions.iter_mut().find(|x| x.id == entry.id) {
                                Some(old) => {
                                    old.held = true;
                                    old.run_at = entry.run_at;
                                    old.run = entry.run;
                                }
                                None => p.sessions.push(entry),
                            }
                        }
                    });
                    publish_paused(state, std::slice::from_ref(&s.id)).await;
                }
                Watch::Release => {
                    // A turn typed there: someone went on with it (a pause
                    // they made by hand is over).
                    state.usage_guard.change(state, |saved| {
                        if let Some(p) = active_mut(saved, &pid) {
                            if p.manual() {
                                p.ended = Some(Ended::ResumedByHand);
                                p.ended_at = Some(now);
                            }
                            if let Some(e) = p.sessions.iter_mut().find(|x| x.id == s.id) {
                                e.released = true;
                            }
                        }
                    });
                    publish_paused(state, std::slice::from_ref(&s.id)).await;
                }
                Watch::Stop { fired } => {
                    let again = if s.owned {
                        ASK_AGAIN_OWNED_MS
                    } else {
                        ASK_AGAIN_MS
                    };
                    if !state.usage_guard.ask_once(&s.id, now, again) {
                        continue;
                    }
                    let run = p
                        .sessions
                        .iter()
                        .find(|x| x.id == s.id)
                        .and_then(|x| x.run.clone());
                    let turn = if fired {
                        Some(run_words(run.as_deref()))
                    } else if p.manual() {
                        Some(manual::BY_ITSELF.to_string())
                    } else {
                        None
                    };
                    let agents = !p.manual() || p.background == Background::Stop;
                    if let Some(ps) = stop_session(state, &s, turn, agents).await {
                        tracing::info!(session = %s.id, fired, "usage guard stopped a turn while paused");
                        state.usage_guard.change(state, |saved| {
                            if let Some(p) = active_mut(saved, &pid) {
                                merge_stopped(p, ps);
                            }
                        });
                        publish_paused(state, std::slice::from_ref(&s.id)).await;
                    }
                }
            }
        }
    }
}

/// The active pause `id` in the saved state.
fn active_mut<'a>(saved: &'a mut Saved, id: &str) -> Option<&'a mut Pause> {
    saved.pauses.iter_mut().find(|p| p.id == id && p.active())
}

/// Record `ps`, just stopped, in pause `p`: stopped, everything that stopped
/// named once, no longer held (the run fired; held again when it waits on
/// another).
pub fn merge_stopped(p: &mut Pause, ps: PausedSession) {
    match p.sessions.iter_mut().find(|x| x.id == ps.id) {
        Some(old) => {
            old.stopped = true;
            old.held = false;
            for d in ps.doing {
                if !old.doing.contains(&d) {
                    old.doing.push(d);
                }
            }
            // Each one was taken back once: none is dropped as a twin.
            old.messages.extend(ps.messages);
            old.todos = old.todos.or(ps.todos);
            old.permission_mode = old.permission_mode.take().or(ps.permission_mode);
            old.model = old.model.take().or(ps.model);
            old.effort = old.effort.take().or(ps.effort);
            if old.cwd.is_empty() {
                old.cwd = ps.cwd;
            }
        }
        None => p.sessions.push(ps),
    }
}

/// A pause's resume time came: resume it if its window has room again,
/// else wait for the window's next reset.
async fn due(state: &AppState, settings: &GuardSettings, p: Pause) {
    let now = now_ms();
    let window = accounts_windows(state)
        .into_iter()
        .find(|(a, _)| *a == p.account)
        .and_then(|(_, ws)| ws.into_iter().find(|w| w.key == p.window));
    if let Some(w) = window {
        if pct_now(&w, now) >= f64::from(settings.threshold_pct) {
            let later = w
                .resets_at
                .filter(|r| *r > now)
                .map(|r| r + i64::from(settings.buffer_secs) * 1000)
                .unwrap_or(now + RETRY_MS);
            let id = p.id.clone();
            state.usage_guard.change(state, |s| {
                if let Some(p) = s.pauses.iter_mut().find(|x| x.id == id) {
                    p.resume_at = later;
                    if let Some(r) = w.resets_at.filter(|r| *r > now) {
                        p.resets_at = r;
                    }
                }
            });
            // A read for the next look.
            let _ = crate::claude::usage::request_refresh_for(state, &p.account);
            return;
        }
    }
    resume(state, &p.id, Ended::Resumed).await;
}

/// *Resume now* (one pause, or every active limit's): resumes by hand. A
/// manual pause resumes its session ([`resume_session`]).
pub async fn resume_now(state: &AppState, id: Option<&str>) -> Result<GuardView, String> {
    let pauses: Vec<Pause> = state
        .usage_guard
        .active()
        .into_iter()
        .filter(|p| match id {
            Some(want) => p.id == want,
            None => !p.manual(),
        })
        .collect();
    if pauses.is_empty() {
        return Err("No such pause.".into());
    }
    for p in pauses {
        match (p.manual(), p.session.as_deref()) {
            (true, Some(session)) => {
                let _ = resume_session(state, session).await;
            }
            _ => {
                resume(state, &p.id, Ended::ResumedByHand).await;
            }
        }
    }
    Ok(view(state))
}

/// Resume pause `id` now (`by` says who). `false`: no such active pause
/// (it ended meanwhile).
pub async fn resume(state: &AppState, id: &str, by: Ended) -> bool {
    // Ended first, in one step with the check, so a look meanwhile neither
    // stops its sessions again nor resumes it twice.
    let claimed = state.usage_guard.change(state, |s| {
        let x = s.pauses.iter_mut().find(|x| x.id == id && x.active())?;
        x.ended = Some(by);
        x.ended_at = Some(now_ms());
        x.pausing = None;
        let p = x.clone();
        if by == Ended::ResumedByHand && !p.manual() {
            s.held_off.push(HeldOff {
                account: p.account.clone(),
                window: p.window.clone(),
                until: p.resets_at,
            });
        }
        Some(p)
    });
    let Some(p) = claimed else {
        return false;
    };
    // Before its reset: someone resumed it early (the message says so).
    let early = by == Ended::ResumedByHand && now_ms() < p.resets_at;
    // A session another pause still holds (the weekly limit, a model's, one
    // someone paused by hand) is handed over to it: that one resumes it.
    let others = state.usage_guard.active();
    let mut handed: Vec<(String, PausedSession)> = Vec::new();
    let mut to_send: Vec<&PausedSession> = Vec::new();
    for ps in p
        .sessions
        .iter()
        .filter(|s| (s.stopped || !s.messages.is_empty()) && !s.released && s.resumed_at.is_none())
    {
        let holder = match state.find_session(&ps.id).await {
            Some(sum) => others
                .iter()
                .find(|q| q.covers(&sum) && !gone_on(q, &ps.id))
                .map(|q| q.id.clone()),
            None => None,
        };
        match holder {
            Some(q) => handed.push((q, ps.clone())),
            None => to_send.push(ps),
        }
    }
    if !handed.is_empty() {
        state.usage_guard.change(state, |s| {
            for (q, ps) in &handed {
                hand_over(&mut s.pauses, q, ps);
            }
        });
    }
    let mut results: Vec<(String, Result<(), String>)> = Vec::new();
    // What reached nothing stays paused with it ([`keep_all`]).
    let mut unreached: Vec<(PausedSession, String)> = Vec::new();
    let mut going_ids: Vec<String> = Vec::new();
    for ps in to_send {
        // Working again already (someone went on with it): nothing to say.
        let going = state.find_session(&ps.id).await.is_some_and(|s| {
            s.live && matches!(s.status, SessionStatus::Working | SessionStatus::Starting)
        });
        if going {
            // Only the messages it held still go (behind that turn).
            let sent = if ps.messages.is_empty() {
                Ok(())
            } else {
                send_resume(state, ps, &held_messages(&ps.messages)).await
            };
            if let Err(why) = &sent {
                let only_messages = PausedSession {
                    stopped: false,
                    doing: Vec::new(),
                    todos: None,
                    ..ps.clone()
                };
                unreached.push((only_messages, why.clone()));
                going_ids.push(ps.id.clone());
            }
            results.push((ps.id.clone(), sent));
            continue;
        }
        let text = told_what_stopped(resume_intro(&p, early), ps);
        let sent = send_resume(state, ps, &text).await;
        if let Err(why) = &sent {
            unreached.push((ps.clone(), why.clone()));
        }
        results.push((ps.id.clone(), sent));
    }
    keep_all(state, &p, unreached, &going_ids).await;
    let resumed = results.iter().filter(|(_, r)| r.is_ok()).count();
    let failed = results.len() - resumed;
    let kept = handed.len();
    let at = now_ms();
    state.usage_guard.change(state, |s| {
        if let Some(x) = s.pauses.iter_mut().find(|x| x.id == id) {
            for (sid, r) in &results {
                if let Some(ps) = x.sessions.iter_mut().find(|ps| &ps.id == sid) {
                    match r {
                        Ok(()) => ps.resumed_at = Some(at),
                        Err(e) => ps.resume_error = Some(e.clone()),
                    }
                }
            }
        }
    });
    let words = window_words(&p.window, &p.label);
    let mut text = match (resumed, failed) {
        (0, 0) if kept > 0 => format!("{} has room again on {words}.", p.account_name),
        (0, 0) => format!(
            "{} has room again on {words}: its work goes on.",
            p.account_name
        ),
        (n, 0) => format!(
            "{} has room again on {words}: Mother Claude resumed {n} session{}.",
            p.account_name,
            if n == 1 { "" } else { "s" }
        ),
        (0, 1) => format!(
            "{} has room again on {words}, but Mother Claude could not reach the session it \
             paused to resume it. It stays paused and nothing is lost: resume it once it can be \
             reached (Settings › Usage limits).",
            p.account_name
        ),
        (0, f) => format!(
            "{} has room again on {words}, but Mother Claude could not reach the {f} sessions it \
             paused to resume them. They stay paused and nothing is lost: resume them once they \
             can be reached (Settings › Usage limits).",
            p.account_name
        ),
        (n, f) => format!(
            "{} has room again on {words}: Mother Claude resumed {n} session{} but could not \
             reach {f} more. {} paused and nothing is lost: resume {} once {} can be reached \
             (Settings › Usage limits).",
            p.account_name,
            if n == 1 { "" } else { "s" },
            if f == 1 { "It stays" } else { "They stay" },
            if f == 1 { "it" } else { "them" },
            if f == 1 { "it" } else { "they" },
        ),
    };
    if kept > 0 {
        text.push_str(&format!(
            " {kept} session{} stay{} paused for another limit.",
            if kept == 1 { "" } else { "s" },
            if kept == 1 { "s" } else { "" },
        ));
    }
    let ids: Vec<String> = p.sessions.iter().map(|s| s.id.clone()).collect();
    publish_paused(state, &ids).await;
    tracing::info!(account = %p.account, window = %p.window, resumed, failed, kept, "usage guard resumed");
    ws::publish_notice(
        state,
        if failed > 0 {
            NoticeLevel::Warning
        } else {
            NoticeLevel::Info
        },
        text.clone(),
        None,
    );
    crate::server::push::on_budget_alert(
        state,
        &format!("usage:{}:resumed", p.id),
        &format!("Resumed after {words} reset"),
        &text,
    );
    true
}

/// Give `ps`, stopped by a pause that resumes now, to pause `to`, which
/// still holds it: it resumes with that one, told everything that stopped.
pub fn hand_over(pauses: &mut [Pause], to: &str, ps: &PausedSession) {
    let Some(q) = pauses.iter_mut().find(|q| q.id == to && q.active()) else {
        return;
    };
    match q.sessions.iter_mut().find(|x| x.id == ps.id) {
        Some(old) => {
            old.stopped = true;
            for d in &ps.doing {
                if !old.doing.contains(d) {
                    old.doing.push(d.clone());
                }
            }
            old.messages.extend(ps.messages.iter().cloned());
            old.todos = old.todos.or(ps.todos);
            old.permission_mode = old.permission_mode.take().or(ps.permission_mode.clone());
            old.model = old.model.take().or(ps.model.clone());
            old.effort = old.effort.take().or(ps.effort.clone());
            if old.cwd.is_empty() {
                old.cwd = ps.cwd.clone();
            }
        }
        // Held by it from now on, also with only messages to go.
        None => q.sessions.push(PausedSession {
            stopped: true,
            resumed_at: None,
            resume_error: None,
            ..ps.clone()
        }),
    }
}

/// What pause `from`, ending, could not hand session `ps.id` (its resume,
/// or the messages it held, reached nothing: `why`), kept as of `now` so
/// nothing is lost: by a pause that holds the session already (one by hand
/// first), else by a pause of that session alone that Mother Claude makes
/// ([`Pause::kept`]; a limit's window it came from goes with it, for the
/// resume's words). *Resume*, or a message, then carries it all. Whether
/// a pause was made.
pub fn keep_unreached(
    pauses: &mut Vec<Pause>,
    from: &Pause,
    ps: PausedSession,
    why: &str,
    now: i64,
) -> bool {
    let entry = PausedSession {
        held: false,
        run_at: None,
        run: None,
        message_count: 0,
        released: false,
        resumed_at: None,
        resume_error: Some(why.to_string()),
        ..ps
    };
    let id = entry.id.clone();
    let holder = pauses
        .iter()
        .position(|p| p.manual() && p.holds(&id))
        .or_else(|| pauses.iter().position(|p| p.holds(&id)));
    if let Some(i) = holder {
        let p = &mut pauses[i];
        match p.sessions.iter_mut().find(|e| e.id == id) {
            Some(old) => {
                old.stopped |= entry.stopped;
                for d in entry.doing {
                    if !old.doing.contains(&d) {
                        old.doing.push(d);
                    }
                }
                old.messages.extend(entry.messages);
                old.todos = old.todos.or(entry.todos);
                old.permission_mode = old.permission_mode.take().or(entry.permission_mode);
                old.model = old.model.take().or(entry.model);
                old.effort = old.effort.take().or(entry.effort);
                if old.cwd.is_empty() {
                    old.cwd = entry.cwd;
                }
                old.resume_error = entry.resume_error;
            }
            None => p.sessions.push(entry),
        }
        return false;
    }
    let limit = !from.manual() || from.kept;
    pauses.push(Pause {
        id: new_id(),
        kind: PauseKind::Manual,
        session: Some(id),
        kept: true,
        account: from.account.clone(),
        account_name: from.account_name.clone(),
        window: if limit {
            from.window.clone()
        } else {
            String::new()
        },
        label: if limit {
            from.label.clone()
        } else {
            String::new()
        },
        pct: if limit { from.pct } else { 0.0 },
        threshold_pct: if limit { from.threshold_pct } else { 0 },
        resets_at: if limit { from.resets_at } else { 0 },
        paused_at: now,
        // It waits for someone, always.
        hold: true,
        sessions: vec![entry],
        ..Default::default()
    });
    true
}

/// [`keep_unreached`] for each of `entries` (session, why), from pause
/// `from`, and the clients told. `going`: sessions whose own turn runs (only
/// their messages were still to go): a pause made for one leaves that turn
/// alone, as one someone started.
async fn keep_all(
    state: &AppState,
    from: &Pause,
    entries: Vec<(PausedSession, String)>,
    going: &[String],
) {
    if entries.is_empty() {
        return;
    }
    let ids: Vec<String> = entries.iter().map(|(ps, _)| ps.id.clone()).collect();
    let now = now_ms();
    let made: Vec<String> = state.usage_guard.change(state, |s| {
        entries
            .into_iter()
            .filter_map(|(ps, why)| {
                let id = ps.id.clone();
                keep_unreached(&mut s.pauses, from, ps, &why, now).then_some(id)
            })
            .collect()
    });
    for id in made.iter().filter(|id| going.contains(id)) {
        note_started(state, id, true);
    }
    tracing::info!(
        kept = ids.len(),
        made = made.len(),
        "kept what a resume could not hand over"
    );
    publish_paused(state, &ids).await;
}

/// Send the resume message by whatever reaches the session; an owned one
/// whose process ended is continued with it.
async fn send_resume(state: &AppState, ps: &PausedSession, text: &str) -> Result<(), String> {
    // Mother Claude itself: it only goes on with what the session was doing.
    let mut ctx = crate::server::context::ClientContext::unknown();
    ctx.principal = crate::server::context::Principal::Desktop;
    match crate::server::routes::control::deliver_message(state, &ctx, &ps.id, text).await {
        Ok(_) => Ok(()),
        Err(e) if e.code == "no_channel" && ps.owned => {
            let live = state.find_session(&ps.id).await.is_some_and(|s| s.live);
            if live {
                return Err(e.message);
            }
            let new_id = crate::claude::owned::continue_as(
                state,
                crate::claude::owned::Caller {
                    may_dangerous: true,
                    desktop: true,
                },
                &ps.id,
                &ps.cwd,
                crate::claude::owned::ContinueRequest {
                    prompt: Some(text.to_string()),
                    model: ps.model.clone(),
                    effort: ps.effort.clone(),
                    permission_mode: ps.permission_mode.clone(),
                    ..Default::default()
                },
            )
            .await
            .map_err(|e| e.message)?;
            // In only once Claude Code took it: a process that ends first
            // (a resume it refused) reached nothing.
            crate::claude::owned::took_first_message(
                state,
                &new_id,
                crate::claude::owned::FIRST_MESSAGE_WAIT,
            )
            .await
            .map_err(|e| e.message)
        }
        // Its team starts it later: what was to reach it is kept until then
        // and goes in (`launcher::launch`).
        Err(e) if wake::LATER.contains(&e.code.as_str()) => {
            let why = e.extra.get("why").and_then(|w| w.as_str());
            let why = why.unwrap_or(&e.message);
            Err(format!("{why} This goes to it once it runs again."))
        }
        Err(e) => Err(e.message),
    }
}

mod manual;
pub use manual::{
    end_quietly, hold_again, moment, pause_session, paused_summary, poke, preview, publish_paused,
    publish_paused_later, resume_session, summary_of, take_out, Facts, Moment, PausePreview,
    PauseRequest, Resumed, StepView, TakenOut, WorkView,
};

#[cfg(test)]
mod tests;
