//! Pausing one session by hand (its *Pause…*), resuming one session (its
//! *Resume*), and how a pause holds a session as its summary says it
//! (`SessionSummary::paused`).
//!
//! A pause by hand is a [`Pause`] of kind [`PauseKind::Manual`] covering one
//! session. It is taken at a **safe moment** ([`moment`]): Mother Claude's
//! own session stops between two steps — never while a tool call runs
//! (`OwnedLive::running_tools`; the stream's tool result pokes the guard,
//! [`poke`]); a session started elsewhere through the plugin's hooks, which
//! stop it at its next tool call (before or after one, never inside it), or
//! its tmux pane between two steps. *Now* cuts the step off, and the resume
//! says so. An answer it waits for (a permission, a question) is no step:
//! it stops at once, and Claude asks again after the resume.
//!
//! What runs in it first ([`preview`]): a step, an answer it waits for, its
//! background agents, workflows and shells. When any of that runs the
//! person is asked first (`confirm`; the pause answers `409 confirm_pause`
//! until they confirm).
//!
//! Nothing is lost: what stopped is kept with the pause (with how to
//! continue the session should its process end), every turn that starts by
//! itself meanwhile is stopped and noted, and the resume — or the first
//! message someone sends it instead ([`super::went_on_note`]) — tells Claude
//! what stopped.

use serde::{Deserialize, Serialize};

use super::{
    account_of, active_mut, entry_for, is_api_conversation, is_zero, keep_unreached, merge_stopped,
    new_id, now_ms, put_back, resume_intro, send_resume, session_name, stop_work, take_back_queued,
    told_what_stopped, would_hold, Background, Ended, Pause, PauseKind, PausedSession, Pausing,
};
use crate::claude::model::{
    ActivityKind, AgentKind, AgentStatus, ControlChannel, NoticeLevel, PausedSummary,
    SessionStatus, SessionSummary, WorkflowStatus,
};
use crate::orchestration::launcher::to_the_end;
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws;
use crate::state::AppState;

/// What a turn that starts by itself in a session paused by hand is called
/// once it is stopped (the resume names it).
pub const BY_ITSELF: &str = "a turn that started by itself while it was paused (a background \
                             task's result, a wakeup or a cron job)";

/// A wait for the safe moment this long or longer is told in a notice once
/// it is over.
const NOTICE_AFTER_MS: i64 = 5_000;

// ───────────────────────────────── asking ───────────────────────────────────

/// `POST /api/sessions/{id}/pause`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PauseRequest {
    /// Stop now, whatever runs: the step it runs is cut off.
    pub now: bool,
    /// What its background agents and workflows do (Mother Claude's own
    /// sessions; another app's go on with their work).
    pub background: Background,
    /// The person saw what runs ([`PausePreview::confirm`]) and pauses it.
    pub confirmed: bool,
}

/// A step a turn runs: a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    /// The tool: `Bash`, `Edit`, `Agent`, …
    pub tool: String,
    /// What it does, in a few words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// More tool calls running beside it.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: u32,
}

impl StepView {
    /// "Bash: Run the tests", "Read: lib.rs and 2 more".
    pub fn words(&self) -> String {
        let mut w = match &self.detail {
            Some(d) => format!("{}: {d}", self.tool),
            None => self.tool.clone(),
        };
        if self.more > 0 {
            w.push_str(&format!(" and {} more", self.more));
        }
        w
    }
}

/// A piece of background work.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkView {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
}

/// What runs in a session someone wants to pause (`GET
/// /api/sessions/{id}/pause`).
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PausePreview {
    pub session: String,
    pub name: String,
    /// It can be paused now (else `why`).
    pub can: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// How Mother Claude reaches it: `owned`, `hooks`, `tmux`, `none`.
    pub channel: String,
    /// It works on a turn.
    pub working: bool,
    /// It waits for an answer (a permission, a question).
    pub waiting: bool,
    /// The step its turn runs now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<StepView>,
    /// When it would stop: `now` (nothing runs, or only Claude's writing),
    /// `afterStep` (once the step is done), `nextTool` (through its hooks,
    /// at its next tool call).
    pub moment: String,
    /// Background agents and workflows (they spend usage), background shells
    /// and monitors (they keep running: they spend none).
    pub agents: Vec<WorkView>,
    pub workflows: Vec<WorkView>,
    pub shells: Vec<WorkView>,
    /// Its background agents and workflows can stop with it (Mother Claude
    /// runs it); else they finish their work.
    pub can_stop_background: bool,
    /// The run it waits on (a `/loop` wakeup, a cron job), when due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_at: Option<i64>,
    /// Mother Claude's scheduled prompts for it (they wait while paused).
    pub scheduled: u32,
    /// Messages queued behind its turn that the pause would hold (Mother
    /// Claude's own session; all of them or none, [`would_hold`]): handed
    /// over when it goes on.
    pub queued: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub todos: Option<(u32, u32)>,
    /// Something important runs: ask before pausing.
    pub confirm: bool,
    /// How a pause holds it already.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<PausedSummary>,
}

// ───────────────────────────── the safe moment ──────────────────────────────

/// What runs in a session, as a pause by hand decides on it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// How Mother Claude reaches it (`Owned`: it runs it).
    pub channel: ControlChannel,
    /// The plugin's hooks reach it (a session started elsewhere).
    pub hooks: bool,
    /// It works on a turn.
    pub working: bool,
    /// It waits for an answer (a permission, a question).
    pub waiting: bool,
    /// The step its turn runs now.
    pub step: Option<StepView>,
}

/// What a session someone pauses does now ([`moment`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moment {
    /// Nothing runs: it is paused as it is.
    Idle,
    /// Its turn is stopped now (`cut`: the step it cuts off).
    Stop { cut: Option<String> },
    /// A step runs: it stops once the step is done.
    Wait { step: String, since: Option<i64> },
    /// Through its hooks: ask it to stop at its next tool call.
    Ask,
    /// Asked through its hooks; its turn goes on until then.
    Asked,
}

/// The safe moment for a session paused by hand, as of `f`:
///
/// * nothing runs: paused as it is;
/// * one started elsewhere is stopped through its hooks (at its next tool
///   call: before or after one, never inside it) — through its tmux pane
///   (at once) only without hooks, or when the person chose *now*;
/// * *now*: stopped at once, the step it runs cut off;
/// * it waits for an answer: stopped at once (nothing runs);
/// * a step runs: it waits for the step; else (Claude writes) stopped now.
pub fn moment(f: &Facts, pausing: &Pausing) -> Moment {
    if !f.working && !f.waiting {
        return Moment::Idle;
    }
    if f.channel != ControlChannel::Owned {
        let escape = f.channel == ControlChannel::Tmux && (pausing.now || !f.hooks);
        if !escape {
            return if pausing.next_tool {
                Moment::Asked
            } else {
                Moment::Ask
            };
        }
    }
    if pausing.now {
        return Moment::Stop {
            cut: f.step.as_ref().map(StepView::words),
        };
    }
    if f.waiting {
        return Moment::Stop { cut: None };
    }
    match &f.step {
        Some(step) => Moment::Wait {
            step: step.words(),
            since: step.since,
        },
        None => Moment::Stop { cut: None },
    }
}

fn moment_word(m: &Moment) -> &'static str {
    match m {
        Moment::Idle | Moment::Stop { .. } => "now",
        Moment::Wait { .. } => "afterStep",
        Moment::Ask | Moment::Asked => "nextTool",
    }
}

/// What runs in `s` now.
fn facts(state: &AppState, s: &SessionSummary) -> Facts {
    let busy = matches!(s.status, SessionStatus::Working | SessionStatus::Starting);
    let waiting = s.status == SessionStatus::Waiting || s.pending.iter().any(|p| p.answerable);
    if let Some(l) = crate::claude::owned::live_state(state, &s.id) {
        let step = l.running_tools.first().map(|t| StepView {
            tool: t.name.clone(),
            detail: t.detail.clone(),
            since: Some(t.since),
            more: u32::try_from(l.running_tools.len().saturating_sub(1)).unwrap_or(u32::MAX),
        });
        return Facts {
            channel: ControlChannel::Owned,
            hooks: false,
            // A turn the CLI starts by itself (a task's result, a wakeup)
            // shows in the status only.
            working: l.turn_active || busy,
            waiting,
            step,
        };
    }
    let step = (busy && s.activity.kind == ActivityKind::Tool).then(|| StepView {
        tool: s
            .activity
            .tool
            .clone()
            .unwrap_or_else(|| s.activity.label.clone()),
        detail: s.activity.detail.clone(),
        since: s.activity.since,
        more: 0,
    });
    Facts {
        channel: s.control.channel,
        hooks: crate::server::hooks::is_active(state, &s.id),
        working: busy,
        waiting,
        step,
    }
}

fn channel_word(c: ControlChannel) -> &'static str {
    match c {
        ControlChannel::Owned => "owned",
        ControlChannel::Hooks => "hooks",
        ControlChannel::Tmux => "tmux",
        ControlChannel::Pty | ControlChannel::None => "none",
    }
}

/// Why `s` cannot be paused by hand now, if it cannot.
async fn refusal(state: &AppState, s: &SessionSummary, f: &Facts) -> Option<String> {
    if !s.is_claude() {
        return Some("It is a ChatGPT conversation: interrupt it instead.".into());
    }
    if let Some(l) = &s.lives_on {
        return Some(format!("It runs on {} now: pause it there.", l.name));
    }
    if !s.live {
        return Some("It isn't running: there is nothing to pause.".into());
    }
    if is_api_conversation(state, &s.id).await {
        return Some(
            "It is a conversation of the HTTP API: its client sends each turn, so stop that \
             client instead."
                .into(),
        );
    }
    if state.control.switches.is_restarting(&s.id) {
        return Some("It is restarting with other settings: pause it once it runs again.".into());
    }
    if state.control.switches.is_underway(&s.id) {
        return Some("It is changing accounts: pause it once it runs again.".into());
    }
    let reachable = f.channel == ControlChannel::Owned
        || f.hooks
        || matches!(f.channel, ControlChannel::Hooks | ControlChannel::Tmux);
    if !reachable {
        return Some(
            "Mother Claude can't reach this session to stop it: install Mother Claude's plugin \
             for Claude Code, run it in tmux, or continue it here."
                .into(),
        );
    }
    if state.usage_guard.manual_of(&s.id).is_some() {
        return Some("It is paused already.".into());
    }
    None
}

/// What runs in session `id`, and whether pausing it asks first.
pub async fn preview(state: &AppState, id: &str) -> ApiResult<PausePreview> {
    crate::claude::ids::require_session_id(id)?;
    let s = state
        .find_session(id)
        .await
        .ok_or_else(|| ApiError::no_such_session(id))?;
    Ok(preview_of(state, &s).await)
}

async fn preview_of(state: &AppState, s: &SessionSummary) -> PausePreview {
    let f = facts(state, s);
    let why = refusal(state, s, &f).await;
    let (agents, workflows) = state.agents.for_session(&s.id);
    let running = agents.iter().filter(|a| a.status == AgentStatus::Running);
    let work = |a: &crate::claude::model::AgentInfo| WorkView {
        label: a.label.trim().to_string(),
        since: a.started_at,
    };
    let bg_agents: Vec<WorkView> = running
        .clone()
        .filter(|a| {
            a.kind == AgentKind::Teammate || (a.kind == AgentKind::Subagent && a.background)
        })
        .map(work)
        .collect();
    let shells: Vec<WorkView> = running
        .filter(|a| matches!(a.kind, AgentKind::Bash | AgentKind::Monitor))
        .map(work)
        .collect();
    let wfs: Vec<WorkView> = workflows
        .iter()
        .filter(|w| w.status == WorkflowStatus::Running)
        .map(|w| WorkView {
            label: w.name.trim().to_string(),
            since: w.started_at,
        })
        .collect();
    let m = moment(&f, &Pausing::default());
    let scheduled = s.activity.kind == ActivityKind::Scheduled;
    let confirm = f.step.is_some()
        || f.waiting
        || !bg_agents.is_empty()
        || !wfs.is_empty()
        || !shells.is_empty();
    PausePreview {
        session: s.id.clone(),
        name: session_name(s),
        can: why.is_none(),
        why,
        channel: channel_word(f.channel).to_string(),
        working: f.working,
        waiting: f.waiting,
        moment: moment_word(&m).to_string(),
        step: f.step.clone(),
        can_stop_background: f.channel == ControlChannel::Owned
            && (!bg_agents.is_empty() || !wfs.is_empty()),
        agents: bg_agents,
        workflows: wfs,
        shells,
        run: scheduled
            .then(|| s.activity.detail.clone())
            .flatten()
            .filter(|d| !d.trim().is_empty()),
        run_at: scheduled.then_some(s.activity.resumes_at).flatten(),
        scheduled: s.scheduled.as_ref().map_or(0, |x| x.count),
        queued: if f.channel == ControlChannel::Owned {
            u32::try_from(would_hold(state, &s.id)).unwrap_or(u32::MAX)
        } else {
            0
        },
        todos: s.todos.as_ref().map(|t| (t.done, t.total)),
        confirm,
        paused: paused_summary(state, &s.id),
    }
}

/// Pause session `id` by hand (`by`: who, by name): at its safe moment, or
/// now. Asked again while it waits for its moment, it takes `now` and the
/// background choice from this one. How the pause holds it.
pub async fn pause_session(
    state: &AppState,
    by: &str,
    id: &str,
    req: &PauseRequest,
) -> ApiResult<PausedSummary> {
    crate::claude::ids::require_session_id(id)?;
    let s = state
        .find_session(id)
        .await
        .ok_or_else(|| ApiError::no_such_session(id))?;
    if let Some(p) = state.usage_guard.manual_of(id) {
        if p.pausing.is_none() {
            return Err(already_paused());
        }
        let owned = crate::claude::owned::has_handle(state, id);
        state.usage_guard.change(state, |saved| {
            if let Some(x) = active_mut(saved, &p.id) {
                if let Some(w) = x.pausing.as_mut() {
                    w.now |= req.now;
                }
                if owned {
                    x.background = req.background;
                }
            }
        });
        settle_one(state, &p.id).await;
        publish_paused(state, &[id.to_string()]).await;
        return Ok(paused_summary(state, id).unwrap_or_default());
    }
    let preview = preview_of(state, &s).await;
    if let Some(why) = preview.why.clone() {
        return Err(ApiError::conflict("cannot_pause", why));
    }
    if preview.confirm && !req.confirmed {
        return Err(ApiError::conflict(
            "confirm_pause",
            "Work runs in this session: confirm to pause it.",
        )
        .with(
            "preview",
            serde_json::to_value(&preview).unwrap_or_default(),
        ));
    }
    let now = now_ms();
    let owned = preview.channel == "owned";
    let account = account_of(&s).to_string();
    let pause = Pause {
        id: new_id(),
        kind: PauseKind::Manual,
        session: Some(id.to_string()),
        by: Some(by.to_string()).filter(|b| !b.trim().is_empty()),
        background: if owned {
            req.background
        } else {
            Background::Wait
        },
        pausing: Some(Pausing {
            since: now,
            now: req.now,
            ..Default::default()
        }),
        account_name: crate::claude::switch::account_name(state, &account),
        account,
        paused_at: now,
        // It waits for someone, always.
        hold: true,
        sessions: vec![entry_for(state, &s)],
        ..Default::default()
    };
    let pid = pause.id.clone();
    // One pause by hand per session (two asking at once: the first).
    let added = state.usage_guard.change(state, |saved| {
        if saved
            .pauses
            .iter()
            .any(|p| p.active() && p.manual() && p.session.as_deref() == Some(id))
        {
            return false;
        }
        saved.pauses.push(pause);
        true
    });
    if !added {
        return Err(already_paused());
    }
    // Messages queued behind its turn: at the end of its step the CLI would
    // take them into the turn, and once it stops they would start the next
    // one. Held from now on, handed over when it goes on.
    if owned {
        let held = take_back_queued(state, id).await;
        if !held.is_empty() {
            let mut kept = Some(held);
            state.usage_guard.change(state, |saved| {
                if let Some(e) =
                    active_mut(saved, &pid).and_then(|x| x.sessions.iter_mut().find(|e| e.id == id))
                {
                    e.messages.extend(kept.take().unwrap_or_default());
                }
            });
            // The pause ended meanwhile: they go back as they were.
            if let Some(back) = kept {
                put_back(state, id, back).await;
            }
        }
    }
    tracing::info!(session = %id, now = req.now, "paused by hand");
    settle_one(state, &pid).await;
    publish_paused(state, &[id.to_string()]).await;
    Ok(paused_summary(state, id).unwrap_or_default())
}

fn already_paused() -> ApiError {
    ApiError::conflict("already_paused", "It is paused already.")
}

/// Every pause by hand still waiting for its safe moment takes it, if it
/// came (each look of the guard; [`poke`] makes one at once).
pub(super) async fn settle(state: &AppState) {
    let waiting: Vec<String> = state
        .usage_guard
        .lock()
        .pauses
        .iter()
        .filter(|p| p.active() && p.manual() && p.pausing.is_some())
        .map(|p| p.id.clone())
        .collect();
    for pid in waiting {
        settle_one(state, &pid).await;
    }
}

/// What a turn a pause by hand stopped is called (`cut`: the step it cut
/// off, when the person chose *now*).
fn turn_words(cut: Option<&str>) -> String {
    match cut {
        Some(step) => format!(
            "the turn it was working on, cut off in the middle of its step “{step}” (check \
             whether that step finished)"
        ),
        None => "the turn it was working on".to_string(),
    }
}

/// Pause `pid` waits for its safe moment: take it if it came.
async fn settle_one(state: &AppState, pid: &str) {
    let found = state
        .usage_guard
        .lock()
        .pauses
        .iter()
        .find(|p| p.id == pid && p.active())
        .cloned();
    let Some(p) = found else {
        return;
    };
    let (Some(pausing), Some(sid)) = (p.pausing.clone(), p.session.clone()) else {
        return;
    };
    let now = now_ms();
    let Some(s) = state
        .find_session(&sid)
        .await
        .filter(|s| s.live && s.lives_on.is_none())
    else {
        // It ended meanwhile: nothing runs (the resume continues it).
        settled(state, &p, &pausing, None, now).await;
        return;
    };
    let f = facts(state, &s);
    let owned = f.channel == ControlChannel::Owned;
    let agents = owned && p.background == Background::Stop;
    match moment(&f, &pausing) {
        Moment::Idle => {
            // Its turn ended. Asked through its hooks: stopped by that, or
            // done by itself.
            let landed = pausing.next_tool
                && crate::server::hooks::interrupt_landed_since(state, &sid, pausing.since);
            let mut stopped = landed.then(|| PausedSession {
                stopped: true,
                doing: vec![turn_words(None)],
                ..entry_for(state, &s)
            });
            if agents {
                if let Some(bg) = stop_work(state, &s, false, None, true).await {
                    stopped = Some(match stopped {
                        Some(mut x) => {
                            for d in bg.doing {
                                if !x.doing.contains(&d) {
                                    x.doing.push(d);
                                }
                            }
                            x
                        }
                        None => bg,
                    });
                }
            }
            settled(state, &p, &pausing, stopped, now).await;
        }
        Moment::Stop { cut } => {
            // The guard's next look takes this stop for its own (a status
            // not yet idle is not stopped twice).
            state.usage_guard.ask_once(&sid, now, 0);
            match stop_work(state, &s, true, Some(turn_words(cut.as_deref())), agents).await {
                Some(ps) => settled(state, &p, &pausing, Some(ps), now).await,
                // Not stopped (the CLI said no): the next look tries again.
                None => tracing::debug!(session = %sid, "a pause by hand could not stop it yet"),
            }
        }
        Moment::Ask => match crate::server::hooks::request_interrupt(state, &sid).await {
            Ok(()) => {
                state.usage_guard.change(state, |saved| {
                    if let Some(w) = active_mut(saved, pid).and_then(|x| x.pausing.as_mut()) {
                        w.next_tool = true;
                    }
                });
                publish_paused(state, &[sid]).await;
            }
            Err(e) => {
                tracing::debug!(session = %sid, error = %e.message, "a pause by hand could not ask")
            }
        },
        Moment::Asked => {}
        Moment::Wait { step, since } => {
            if pausing.step.as_deref() != Some(step.as_str()) || pausing.step_since != since {
                state.usage_guard.change(state, |saved| {
                    if let Some(w) = active_mut(saved, pid).and_then(|x| x.pausing.as_mut()) {
                        w.step = Some(step);
                        w.step_since = since;
                    }
                });
                publish_paused(state, &[sid]).await;
            }
        }
    }
}

/// Pause `p` took its safe moment at `now`: it holds the session from now
/// on, with what stopped.
async fn settled(
    state: &AppState,
    p: &Pause,
    pausing: &Pausing,
    stopped: Option<PausedSession>,
    now: i64,
) {
    let sid = p.session.clone().unwrap_or_default();
    let cut = stopped.is_some();
    state.usage_guard.change(state, |saved| {
        if let Some(x) = active_mut(saved, &p.id) {
            x.pausing = None;
            x.paused_at = now;
            if let Some(ps) = stopped {
                merge_stopped(x, ps);
            }
        }
    });
    tracing::info!(session = %sid, stopped = cut, "a pause by hand took its moment");
    if now - pausing.since >= NOTICE_AFTER_MS {
        let name = p
            .sessions
            .iter()
            .find(|e| e.id == sid)
            .map(|e| e.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "the session".to_string());
        let text = match pausing.step.as_deref() {
            Some(step) => format!("Mother Claude paused “{name}” once its step “{step}” was done."),
            None => format!("Mother Claude paused “{name}”."),
        };
        ws::publish_notice(state, NoticeLevel::Info, text, Some(&sid));
    }
    publish_paused(state, &[sid]).await;
}

// ──────────────────────────────── resuming ──────────────────────────────────

/// What a resume of one session did (`POST /api/sessions/{id}/resume`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resumed {
    pub session: String,
    /// The pauses it was taken out of.
    pub pauses: Vec<String>,
    /// It was told what stopped (a message went to it, or it was continued
    /// with one).
    pub told: bool,
    /// Why that message could not go.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Nothing reached it, so the pauses hold it again with everything they
    /// held ([`hold_again`]): *Resume* or a message tries again.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

/// What [`take_out`] took a session out of.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TakenOut {
    pub pauses: Vec<String>,
    /// Everything they stopped of it, with how to continue it.
    pub entry: PausedSession,
    /// The first lines of its resume message.
    pub intro: String,
    /// Its pause by hand still waited for its moment.
    pub pausing: Option<Pausing>,
}

/// Take session `id` out of every active pause that holds it, as of `now`
/// (`summary`: what the session list knows of it — a limit's pause covering
/// it with nothing on its list holds its new work no longer either). A
/// pause by hand ends; a limit's keeps its other sessions. `None`: no pause
/// held it.
pub fn take_out(
    pauses: &mut [Pause],
    id: &str,
    summary: Option<&SessionSummary>,
    now: i64,
) -> Option<TakenOut> {
    let mut out = TakenOut::default();
    let mut manual_intro: Option<String> = None;
    let mut limit_intro: Option<String> = None;
    let mut entry: Option<PausedSession> = None;
    for p in pauses.iter_mut().filter(|p| p.active()) {
        if !p.holds(id) {
            let idle_covered = summary
                .filter(|s| !p.manual() && p.covers(s) && !p.sessions.iter().any(|e| e.id == id));
            if let Some(s) = idle_covered {
                p.sessions.push(PausedSession {
                    id: id.to_string(),
                    name: session_name(s),
                    owned: s.owned,
                    cwd: s.cwd.clone(),
                    resumed_at: Some(now),
                    ..Default::default()
                });
                out.pauses.push(p.id.clone());
            }
            continue;
        }
        if p.manual() {
            p.ended = Some(Ended::ResumedByHand);
            p.ended_at = Some(now);
            out.pausing = p.pausing.take();
            manual_intro = Some(resume_intro(p, true));
        } else if limit_intro.is_none() {
            limit_intro = Some(resume_intro(p, now < p.resets_at));
        }
        out.pauses.push(p.id.clone());
        for e in p.sessions.iter_mut().filter(|e| e.id == id) {
            e.resumed_at = Some(now);
            entry = Some(match entry.take() {
                None => e.clone(),
                Some(mut acc) => {
                    acc.stopped |= e.stopped;
                    for d in &e.doing {
                        if !acc.doing.contains(d) {
                            acc.doing.push(d.clone());
                        }
                    }
                    acc.messages.extend(e.messages.iter().cloned());
                    acc.todos = acc.todos.or(e.todos);
                    acc.permission_mode = acc.permission_mode.take().or(e.permission_mode.clone());
                    acc.model = acc.model.take().or(e.model.clone());
                    acc.effort = acc.effort.take().or(e.effort.clone());
                    acc.owned |= e.owned;
                    if acc.cwd.is_empty() {
                        acc.cwd = e.cwd.clone();
                    }
                    if acc.name.trim().is_empty() {
                        acc.name = e.name.clone();
                    }
                    acc
                }
            });
        }
    }
    if out.pauses.is_empty() {
        return None;
    }
    let mut entry = entry.unwrap_or_else(|| PausedSession {
        id: id.to_string(),
        ..Default::default()
    });
    entry.resumed_at = None;
    entry.resume_error = None;
    entry.held = false;
    entry.released = false;
    if entry.cwd.is_empty() {
        if let Some(s) = summary {
            entry.cwd = s.cwd.clone();
            entry.owned |= s.owned;
        }
    }
    out.entry = entry;
    out.intro = manual_intro.or(limit_intro).unwrap_or_default();
    Some(out)
}

/// *Resume* on one session: out of every pause that holds it (the others
/// stay paused), and told what stopped — its pause by hand still waiting
/// for its moment is called off. To the end, even when whoever asked goes
/// away meanwhile: what is taken out of a pause reaches the session, or goes
/// back to it.
pub async fn resume_session(state: &AppState, id: &str) -> ApiResult<Resumed> {
    crate::claude::ids::require_session_id(id)?;
    let (st, id) = (state.clone(), id.to_string());
    let done = to_the_end(async move { resume_one(&st, &id).await });
    done.await
        .unwrap_or_else(|| Err(ApiError::internal("Mother Claude is shutting down.")))
}

async fn resume_one(state: &AppState, id: &str) -> ApiResult<Resumed> {
    let summary = state.find_session(id).await;
    let now = now_ms();
    let taken = state.usage_guard.change(state, |saved| {
        // As they were, should nothing reach it ([`hold_again`]).
        let before: Vec<Pause> = saved
            .pauses
            .iter()
            .filter(|p| p.active())
            .cloned()
            .collect();
        take_out(&mut saved.pauses, id, summary.as_ref(), now).map(|t| (t, before))
    });
    let Some((mut taken, before)) = taken else {
        return Err(ApiError::conflict("not_paused", "It isn't paused."));
    };
    // Asked through its hooks to stop at its next tool call: called off —
    // unless that stopped its turn already (the message then says so).
    if let Some(w) = taken.pausing.as_ref().filter(|w| w.next_tool) {
        if crate::server::hooks::interrupt_landed_since(state, id, w.since) {
            taken.entry.stopped = true;
            let turn = turn_words(None);
            if !taken.entry.doing.contains(&turn) {
                taken.entry.doing.insert(0, turn);
            }
        } else {
            crate::server::hooks::cancel_interrupt(state, id);
        }
    }
    let mut out = Resumed {
        session: id.to_string(),
        pauses: taken.pauses.clone(),
        ..Default::default()
    };
    // What did not reach it is held again, with why.
    let mut unsent: Option<(usize, String)> = None;
    if taken.entry.stopped {
        let text = told_what_stopped(taken.intro.clone(), &taken.entry);
        match send_resume(state, &taken.entry, &text).await {
            Ok(()) => out.told = true,
            Err(e) => unsent = Some((0, e)),
        }
    } else {
        // Nothing stopped (its pause was called off before its moment): the
        // messages it held go back as they were sent, each on its own.
        for (i, m) in taken.entry.messages.iter().enumerate() {
            if let Err(e) = send_resume(state, &taken.entry, m).await {
                tracing::warn!(session = %id, error = %e, "a held message could not go back");
                unsent = Some((i, e));
                break;
            }
        }
    }
    if let Some((from, why)) = unsent {
        let messages = &taken.entry.messages[from..];
        out.kept = state.usage_guard.change(state, |saved| {
            if hold_again(&mut saved.pauses, &before, &taken, id, now, messages, &why) {
                return true;
            }
            // Those pauses ended meanwhile some other way: one of its own
            // keeps it ([`keep_unreached`]), as it was then.
            let Some(source) = before
                .iter()
                .filter(|b| taken.pauses.contains(&b.id))
                .find(|b| b.manual())
                .or_else(|| before.iter().find(|b| taken.pauses.contains(&b.id)))
            else {
                return false;
            };
            let entry = PausedSession {
                messages: messages.to_vec(),
                ..taken.entry.clone()
            };
            keep_unreached(&mut saved.pauses, source, entry, &why, now);
            true
        });
        out.error = Some(why);
    }
    tracing::info!(session = %id, pauses = out.pauses.len(), told = out.told, kept = out.kept, "resumed one session");
    publish_paused(state, &[id.to_string()]).await;
    Ok(out)
}

/// Nothing reached session `id` ([`resume_session`]): the pauses `taken`
/// took it out of at `at` hold it again as they did then (`before`), with
/// the messages still to go (`messages`, on one entry: a pause by hand's
/// first) and why — so *Resume*, or a message, tries again and nothing is
/// lost. A pause that ended meanwhile some other way stays ended. Whether
/// one holds it again.
pub fn hold_again(
    pauses: &mut [Pause],
    before: &[Pause],
    taken: &TakenOut,
    id: &str,
    at: i64,
    messages: &[String],
    why: &str,
) -> bool {
    let mut target: Option<usize> = None;
    for b in before.iter().filter(|b| taken.pauses.contains(&b.id)) {
        let Some(i) = pauses.iter().position(|p| p.id == b.id) else {
            continue;
        };
        let p = &mut pauses[i];
        let ended_here =
            p.manual() && p.ended == Some(Ended::ResumedByHand) && p.ended_at == Some(at);
        if !p.active() && !ended_here {
            continue;
        }
        if ended_here {
            p.ended = None;
            p.ended_at = None;
        }
        // Its entries as they were (none where the resume only added one).
        p.sessions.retain(|e| e.id != id);
        for e in b.sessions.iter().filter(|e| e.id == id) {
            p.sessions.push(PausedSession {
                messages: Vec::new(),
                resumed_at: None,
                resume_error: Some(why.to_string()),
                ..e.clone()
            });
        }
        if p.holds(id) && (target.is_none() || p.manual()) {
            target = Some(i);
        }
    }
    let Some(i) = target else {
        return false;
    };
    let p = &mut pauses[i];
    match p.sessions.iter_mut().find(|e| e.id == id) {
        Some(e) => {
            e.messages = messages.to_vec();
            e.stopped |= taken.entry.stopped;
            for d in &taken.entry.doing {
                if !e.doing.contains(d) {
                    e.doing.push(d.clone());
                }
            }
        }
        None => p.sessions.push(PausedSession {
            messages: messages.to_vec(),
            resume_error: Some(why.to_string()),
            ..taken.entry.clone()
        }),
    }
    true
}

/// End pause by hand `pid` without resuming its session or handing it
/// anything: a team's pause whose session ended meanwhile (the launcher
/// starts the role again: docs/TEAMS.md "Pausing a team"), or whose team
/// was stopped. The messages it held, for the caller to carry; `None`: no
/// such pause holds anything now.
pub fn end_quietly(state: &AppState, pid: &str) -> Option<Vec<String>> {
    let now = now_ms();
    let (session, asked, messages) = state.usage_guard.change(state, |saved| {
        let p = saved
            .pauses
            .iter_mut()
            .find(|p| p.id == pid && p.active() && p.manual())?;
        p.ended = Some(Ended::Dismissed);
        p.ended_at = Some(now);
        let asked = p.pausing.take().is_some_and(|w| w.next_tool);
        let mut messages = Vec::new();
        for e in &mut p.sessions {
            e.released = true;
            messages.append(&mut e.messages);
        }
        Some((p.session.clone(), asked, messages))
    })?;
    if let Some(sid) = session {
        if asked {
            crate::server::hooks::cancel_interrupt(state, &sid);
        }
        publish_paused_later(state, vec![sid]);
    }
    Some(messages)
}

// ─────────────────────────── what the summary says ──────────────────────────

/// How a pause holds session `id` now (`SessionSummary::paused`): one by
/// hand first, else a limit's — one waiting for someone, else the one that
/// resumes it last.
pub fn paused_summary(state: &AppState, id: &str) -> Option<PausedSummary> {
    let g = state.usage_guard.lock();
    let auto = g.settings.auto_resume;
    let holding: Vec<&Pause> = g.pauses.iter().filter(|p| p.holds(id)).collect();
    let pick = holding
        .iter()
        .find(|p| p.manual())
        .or_else(|| holding.iter().find(|p| p.hold || !auto))
        .or_else(|| holding.iter().max_by_key(|p| p.resume_at))?;
    Some(summary_of(pick, id, auto))
}

/// [`paused_summary`] for pause `p` (`auto_resume`: the settings').
pub fn summary_of(p: &Pause, id: &str, auto_resume: bool) -> PausedSummary {
    let e = p.sessions.iter().find(|e| e.id == id);
    let manual = p.manual();
    let state = if p.pausing.is_some() {
        "pausing"
    } else if e.is_some_and(|e| e.stopped) {
        "stopped"
    } else if e.is_some_and(|e| e.held) {
        "held"
    } else {
        "paused"
    };
    PausedSummary {
        pause: p.id.clone(),
        kind: if manual { "manual" } else { "limit" }.to_string(),
        state: state.to_string(),
        since: p.pausing.as_ref().map_or(p.paused_at, |w| w.since),
        resume_at: (!manual && !p.hold && auto_resume).then_some(p.resume_at),
        pct: (!manual).then_some(p.pct),
        window: (!manual).then(|| p.window.clone()),
        label: (!manual).then(|| p.label.clone()),
        by: p.by.clone(),
        step: p.pausing.as_ref().and_then(|w| w.step.clone()),
        step_since: p.pausing.as_ref().and_then(|w| w.step_since),
        next_tool: p.pausing.as_ref().is_some_and(|w| w.next_tool),
        doing: e.map(|e| e.doing.clone()).unwrap_or_default(),
        run: e.and_then(|e| e.run.clone()),
        run_at: e.and_then(|e| e.run_at),
        messages: e.map_or(0, |e| u32::try_from(e.messages.len()).unwrap_or(u32::MAX)),
        background: (manual && !p.kept).then(|| {
            match p.background {
                Background::Wait => "wait",
                Background::Stop => "stop",
            }
            .to_string()
        }),
        kept: p.kept,
        error: e.and_then(|e| e.resume_error.clone()),
    }
}

/// Every client hears at once how the pauses hold sessions `ids` now (the
/// next refresh of the list would say it too).
pub async fn publish_paused(state: &AppState, ids: &[String]) {
    for id in ids {
        let paused = paused_summary(state, id);
        ws::patch_session(state, id, |s| s.paused = paused).await;
    }
}

/// [`publish_paused`] from code that cannot wait (outside a runtime:
/// nothing; the next refresh says it).
pub fn publish_paused_later(state: &AppState, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    let Ok(rt) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let st = state.clone();
    rt.spawn(async move { publish_paused(&st, &ids).await });
}

/// Session `id`'s step is done or its turn ended: a pause by hand waiting
/// for that moment looks at once.
pub fn poke(state: &AppState, id: &str) {
    let waits = state.usage_guard.lock().pauses.iter().any(|p| {
        p.active() && p.manual() && p.pausing.is_some() && p.session.as_deref() == Some(id)
    });
    if waits {
        state.usage_guard.wake.notify_one();
    }
}
