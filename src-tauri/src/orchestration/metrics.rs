//! What tasks cost and how they ended (docs/PLAN-BROWSER-AND-TEAMS.md §7.2,
//! docs/ROUTING.md): the records the router's policy is tuned on.
//!
//! **Contract** (the teams side calls [`record_outcome`] whenever a task ends
//! in any way). The types are as fixed before the work began. A record:
//!
//! 1. teaches the router (failed gates escalate a task, with the reason;
//!    a class steps up and back down — [`super::outcomes::Learned`]);
//! 2. is stored at once (`outcomes.jsonl`, 0600) with the account it ran
//!    under and whether that account pays per token;
//! 3. a few seconds later, off the runtime, is joined with the session's
//!    token usage within the task's time (its transcripts, main and
//!    subagents, through the index — `claude::index::window`), priced as an
//!    estimate, given its share of the 5-hour window on plan accounts, and
//!    stored again; the task's budget is checked then.
//!
//! [`task_started`] (optional) lets a running task's budget alert at 80 %
//! and 100 % while it runs; without it the task budget is checked at its end.

use serde::{Deserialize, Serialize};

use super::outcomes::OutcomeRecord;
use super::router::{ModelChoice, TaskClass};
use super::scheduler::{lock, now_ms};
use crate::claude::model::Assistant;
use crate::state::AppState;

/// How a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskResult {
    Done,
    Failed,
    /// Handed to a more capable model or effort.
    Escalated,
    Cancelled,
}

/// One task's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutcome {
    pub task_id: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<TaskClass>,
    pub choice: ModelChoice,
    /// The session that worked on it (its token usage is in the index).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Epoch milliseconds.
    pub started_at: i64,
    pub ended_at: i64,
    /// When its session handed it in for a review: it may do other work
    /// since, so what it used for this one ends there. Absent: at its end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handed_in_at: Option<i64>,
    /// The times in between that its session spent on other tasks of its role,
    /// which it took while this one was set aside: what it used then is theirs
    /// (each from, until).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<(i64, i64)>,
    pub result: TaskResult,
    /// Whether the integration gate (tests) passed, when one ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_passed: Option<bool>,
    #[serde(default)]
    pub escalations: u8,
    /// The review round it ended in, when its team reviews in stages: 1
    /// for its first review, one more each time it was sent back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_round: Option<u8>,
    /// Who worked on it, when it was not Claude: ChatGPT's work is paid by
    /// its own plan, so it has no price here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
}

impl TaskOutcome {
    /// Until when its session worked on it.
    pub fn worked_until(&self) -> i64 {
        self.handed_in_at
            .unwrap_or(self.ended_at)
            .min(self.ended_at)
    }
}

/// How long after a task's end its usage is read (the transcript's last
/// message is flushed when it completes).
const JOIN_DELAY: std::time::Duration = std::time::Duration::from_secs(3);
/// Messages up to this long after the end still count (clock skew).
const END_GRACE_MS: i64 = 5_000;
/// Why work of ChatGPT's has no price.
pub const ON_CHATGPT: &str = "on the ChatGPT plan";
/// Longest task id, project path and role kept.
const ID_MAX: usize = 200;
const PATH_MAX: usize = 4096;

/// A task handed to a session ([`task_started`]), for its live budget.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTask {
    pub task_id: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    pub session_id: String,
    pub started_at: i64,
    /// The session's cost when the task started (`None` until the session's
    /// cost is known).
    #[serde(skip)]
    pub baseline_usd: Option<f64>,
    /// While its session is at another of its tasks: what it had cost as it
    /// left this one …
    #[serde(skip)]
    pub left_usd: Option<f64>,
    /// … and what it had cost for others by then, since this one started.
    #[serde(skip)]
    pub others_usd: f64,
}

impl LiveTask {
    /// What it has cost, once its session has cost `session` in all.
    pub fn spent(&self, session: Option<f64>) -> f64 {
        let until = self.left_usd.or(session).unwrap_or(0.0);
        until - self.baseline_usd.unwrap_or(0.0) - self.others_usd
    }
}

fn clip(s: &str, max: usize) -> String {
    let clean: String = s.chars().filter(|c| !c.is_control()).collect();
    if clean.len() <= max {
        return clean;
    }
    let mut end = max;
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    clean[..end].to_string()
}

/// An outcome made safe to keep: ids and paths bounded, times sane.
pub fn sanitize(o: &TaskOutcome, now: i64) -> TaskOutcome {
    let mut out = o.clone();
    out.task_id = clip(&o.task_id, ID_MAX);
    out.project = clip(&o.project, PATH_MAX);
    out.role = o.role.as_deref().map(|r| clip(r, ID_MAX));
    out.choice.model = clip(&o.choice.model, 100);
    out.choice.effort = o.choice.effort.as_deref().map(|e| clip(e, 20));
    out.session_id = o
        .session_id
        .clone()
        .filter(|id| crate::claude::ids::is_session_id(id));
    if out.ended_at <= 0 {
        out.ended_at = now;
    }
    if out.started_at <= 0 || out.started_at > out.ended_at {
        out.started_at = out.ended_at;
    }
    out
}

/// The account a task's session ran under (else the project's default).
fn account_of(state: &AppState, o: &TaskOutcome) -> String {
    match &o.session_id {
        Some(id) => crate::claude::summaries::acting_account(state, id),
        None => state.accounts.account_for_cwd(&o.project),
    }
}

/// Record how a task ended.
pub fn record_outcome(state: &AppState, outcome: &TaskOutcome) {
    let now = now_ms();
    let outcome = sanitize(outcome, now);
    tracing::info!(
        task = %outcome.task_id,
        result = ?outcome.result,
        model = %outcome.choice.model,
        "task ended"
    );
    if outcome.assistant.is_some() {
        // Not priced, and nothing learned from it: the policy is about
        // Claude's models.
        lock(&state.scheduler.tasks).remove(&outcome.task_id);
        return state.scheduler.outcomes.push(OutcomeRecord {
            outcome,
            recorded_at: now,
            account: None,
            pays_per_token: None,
            usage: None,
            cost_usd: None,
            window_pct: None,
            note: Some(ON_CHATGPT.into()),
            escalation: None,
            joined: true,
        });
    }
    let policy = state.scheduler.policy();
    let escalation = lock(&state.scheduler.learned).note(&outcome, &policy, now);
    lock(&state.scheduler.tasks).remove(&outcome.task_id);
    let account = account_of(state, &outcome);
    let pays = super::budget::pays_per_token_account(state, &account);
    let record = OutcomeRecord {
        outcome,
        recorded_at: now,
        account: Some(account),
        pays_per_token: Some(pays),
        usage: None,
        cost_usd: None,
        window_pct: None,
        note: None,
        escalation,
        joined: false,
    };
    state.scheduler.outcomes.push(record.clone());
    join_later(state, record);
}

/// Join the usage a few seconds from now, off the runtime (inline where
/// there is no runtime).
fn join_later(state: &AppState, record: OutcomeRecord) {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => {
            let st = state.clone();
            handle.spawn(async move {
                tokio::time::sleep(JOIN_DELAY).await;
                let files = transcript_files(&st, &record).await;
                let st2 = st.clone();
                if let Err(e) =
                    tokio::task::spawn_blocking(move || join(&st2, record, &files)).await
                {
                    tracing::warn!(error = %e, "could not join a task's usage");
                }
            });
        }
        Err(_) => {
            let files = record
                .outcome
                .session_id
                .as_deref()
                .map(|id| index_files(state, id))
                .unwrap_or_default();
            join(state, record, &files);
        }
    }
}

/// A session's transcripts as the index found them: the main one, then
/// every subagent's.
pub fn index_files(state: &AppState, session_id: &str) -> Vec<std::path::PathBuf> {
    let Some(files) = state.index.session_files(session_id) else {
        return Vec::new();
    };
    files
        .main
        .iter()
        .cloned()
        .chain(files.subagents.values().map(|a| a.path.clone()))
        .collect()
}

async fn transcript_files(state: &AppState, record: &OutcomeRecord) -> Vec<std::path::PathBuf> {
    let Some(id) = record.outcome.session_id.as_deref() else {
        return Vec::new();
    };
    let files = index_files(state, id);
    if !files.is_empty() {
        return files;
    }
    // Not indexed yet: where the session's transcript must be.
    state.transcript_path(id).await.into_iter().collect()
}

/// Read the task's usage from `files`, price it, place it in the window,
/// store the record again and check the task's budget. Blocking.
pub fn join(state: &AppState, mut record: OutcomeRecord, files: &[std::path::PathBuf]) {
    let o = &record.outcome;
    if o.session_id.is_none() {
        record.note = Some("no session named, so no usage".into());
    } else if files.is_empty() {
        record.note = Some("no transcript found for the session".into());
    } else {
        let within = (o.started_at, o.worked_until() + END_GRACE_MS);
        let usage = crate::claude::index::window::usage_between(files, within, &o.without);
        if usage.partial {
            record.note = Some("part of the transcript could not be read".into());
        } else if usage.unpriced > 0 {
            record.note = Some(format!(
                "{} message{} on a model without a known price",
                usage.unpriced,
                if usage.unpriced == 1 { "" } else { "s" }
            ));
        }
        record.cost_usd = Some(usage.cost_usd);
        record.usage = Some(usage);
    }
    record.window_pct = super::budget::window_share(state, &record);
    record.joined = true;
    super::budget::check_task_end(state, &record);
    state.scheduler.outcomes.update(record);
}

/// A task was handed to a session (optional): its budget then alerts while
/// it runs. `task_id` and `session_id` as in the task's outcome later.
pub fn task_started(
    state: &AppState,
    task_id: &str,
    project: &str,
    role: Option<&str>,
    session_id: &str,
) {
    if !crate::claude::ids::is_session_id(session_id) || task_id.trim().is_empty() {
        return;
    }
    let baseline = state.scheduler.spend().session_cost(session_id);
    let mut tasks = lock(&state.scheduler.tasks);
    tasks.insert(
        clip(task_id, ID_MAX),
        LiveTask {
            task_id: clip(task_id, ID_MAX),
            project: clip(project, PATH_MAX),
            role: role.map(|r| clip(r, ID_MAX)),
            session_id: session_id.to_string(),
            started_at: now_ms(),
            baseline_usd: baseline,
            left_usd: None,
            others_usd: 0.0,
        },
    );
    // A task never reported as ended is forgotten after a day.
    let cutoff = now_ms() - 24 * 60 * 60_000;
    tasks.retain(|_, t| t.started_at >= cutoff);
}

/// Session `session_id` is at `task_id` now, of the tasks it was handed: what it
/// costs from here on is that one's, and none of the others'.
pub fn at_task(state: &AppState, session_id: &str, task_id: &str) {
    let cost = state.scheduler.spend().session_cost(session_id);
    let id = clip(task_id, ID_MAX);
    let mut tasks = lock(&state.scheduler.tasks);
    for t in tasks.values_mut().filter(|t| t.session_id == session_id) {
        match t.left_usd {
            Some(left) if t.task_id == id => {
                t.others_usd += cost.unwrap_or(left) - left;
                t.left_usd = None;
            }
            None if t.task_id != id => t.left_usd = cost.or(t.baseline_usd).or(Some(0.0)),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session's cost counts for the task it is at, and for one alone.
    #[test]
    fn a_task_costs_nothing_while_its_session_is_at_another() {
        let mut t = LiveTask {
            task_id: "p#1".into(),
            project: "/p".into(),
            role: None,
            session_id: "s".into(),
            started_at: 0,
            baseline_usd: Some(2.0),
            left_usd: None,
            others_usd: 0.0,
        };
        assert_eq!(t.spent(Some(3.5)), 1.5);
        t.left_usd = Some(3.5);
        assert_eq!(t.spent(Some(9.0)), 1.5, "left at 3.5");
        (t.left_usd, t.others_usd) = (None, 9.0 - 3.5);
        assert_eq!(t.spent(Some(10.0)), 2.5);
    }

    #[test]
    fn an_outcome_is_made_safe_to_keep() {
        let o = TaskOutcome {
            task_id: format!("t\u{7}{}", "x".repeat(500)),
            project: "/p".into(),
            role: Some("r".into()),
            class: None,
            choice: ModelChoice::new("sonnet", None),
            session_id: Some("not-a-session".into()),
            started_at: 9_000,
            ended_at: 0,
            handed_in_at: None,
            without: Vec::new(),
            result: TaskResult::Done,
            gate_passed: None,
            escalations: 0,
            review_round: None,
            assistant: None,
        };
        let s = sanitize(&o, 5_000);
        assert_eq!(s.task_id.len(), ID_MAX);
        assert!(!s.task_id.contains('\u{7}'));
        assert_eq!(s.session_id, None);
        assert_eq!(s.ended_at, 5_000, "no end: now");
        assert_eq!(s.started_at, 5_000, "never after the end");
    }
}
