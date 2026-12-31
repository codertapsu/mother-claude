//! Role sessions (docs/TEAMS.md "How a team runs"): Mother Claude starts,
//! wakes and stops them — owned sessions only (the hard invariant); a
//! foreign session that took a role is never started or stopped here.
//!
//! A role session is a Path B owned session (`claude/control.rs`) launched
//! with the team's block of [`SpawnOptions`]: `-n <label>/<role>`, the
//! team's role definitions (`--agents <file>`, the file in the app data
//! dir), the role's charter (`--append-system-prompt`: the spike showed
//! `--agent` replaces Claude Code's whole system prompt), `--settings` with
//! [`ROLE_SETTINGS`] and nothing else, `--add-dir` for the role's extra
//! folders, `-w <role>` for a worktree role (Claude Code makes and reuses
//! `<project>/.claude/worktrees/<role>`), `--max-budget-usd` when
//! the account pays per token, the write tools disallowed for a read-only
//! role, the team tools allowed by exact name (`--allowedTools`, no
//! permission card per call) and the guard's `PreToolUse` callback in
//! `initialize`. The account
//! environment comes from the team's account exactly as for any owned
//! session. Model and effort come from [`router::choose`], admission from
//! [`capacity::admit`] (with every running role session, the lead's
//! included); a role that may not start yet waits with the reasons.
//!
//! The loop ([`tick`], every few seconds and on every board change) starts
//! the lead (autostart), a role with work and no session, hands the next
//! task to an idle role session, resumes a stopped one (`--resume`, a fork
//! when another process holds the transcript — the existing rule) and stops
//! a role that sat idle with nothing to do for the template's minutes, or
//! whose place another team waits for ([`capacity::gives_back`]). The lead
//! stops the same way while nothing waits for it, and starts again at its
//! next move ([`super::moves`]). It never stops a session mid-turn. A worker that sits quiet holding a task
//! is asked for its result once, then its task goes to the lead; the lead
//! is reminded of its own moves ([`nudge_quiet`]), and the user of what
//! still needs them, once ([`remind_needs`]). A message of the team's
//! thread that waits for a role is work too: the loop hands it to a session
//! that runs and starts a role for one that wakes it (`delegation::wakes`).

use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use super::board::{
    self, delivered_line, verdict_line, AcceptanceStatus, Board, GateRun, Goal, GoalStatus,
    Reviewer, Task, TaskReport, TaskStatus, Verdict, VerdictKind,
};
use super::capacity::{self, Admission, RunningWorker, StartRequest};
use super::router::{self, ModelChoice, RoleChoice, TaskClass, TaskFacts};
use super::runner;
use super::teams::{liveness, RoleSlot, Team};
use super::templates::RoleDef;
use crate::claude::control::{SpawnOptions, StoppedAtStart};
use crate::claude::model::{ImageInput, NoticeLevel};
use crate::claude::owned::{self, Caller, EFFORT_LEVELS};
use crate::claude::usage_guard;
use crate::machines::choice::OnItsWay;
use crate::machines::work::roles::MAX_AGENTS_BYTES;
use crate::server::ws;
use crate::state::AppState;

pub(crate) mod chatgpt;
mod packet;
pub(crate) mod place;
mod quiet;
mod remind;
mod tick;
pub(crate) mod tune;
pub(crate) mod wake;

pub use super::charter::{charter, charter_for};
pub use packet::*;
pub use quiet::*;
pub use remind::*;
pub use tick::*;

/// A failed start is not tried again sooner.
const RETRY_AFTER_MS: i64 = 60_000;
/// A role whose session stopped as it started — Claude Code did not load
/// Mother Claude's plugin in it — is not started again sooner by Mother
/// Claude, here or on another computer: each try is a Claude Code start,
/// and what stopped it most likely still is so.
pub const PLUGIN_RETRY_MS: i64 = 30 * 60_000;
/// Why a role on this computer waits while Mother Claude's tools for Claude
/// Code are off (a role on another computer: that computer's `tools_off`).
pub const TOOLS_OFF: &str = "Claude Code tools are off: a role reaches its team's board through \
                             them. Turn them on in Settings › Claude Code tools.";
/// The per-run settings of every role session, and nothing else: it takes
/// other sessions' messages unattended, and a worktree Claude Code makes for
/// it starts at the commit its folder is at. Claude Code's own default
/// (`fresh`) starts one at the remote's default branch, which holds neither
/// the team's plan nor what its lead merged since (verified on CLI 2.1.354,
/// docs/TEAMS.md "Worktrees"). Claude Code merges them into the project's
/// own settings: its other `worktree` settings still count.
pub const ROLE_SETTINGS: &str = r#"{"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}"#;
/// What a read-only role may not use.
pub const READ_ONLY_DISALLOWED: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// The team's role definitions, as `--agents` takes them: each role usable
/// as a subagent of any role session. Not ChatGPT's: a subagent is Claude,
/// and one that took such a role's name would do its work in its place.
pub fn agents_json(team: &Team) -> Value {
    let claudes = team.template.roles.iter().filter(|r| !r.is_chatgpt());
    Value::Object(claudes.map(|r| (r.id.clone(), agent_json(r))).collect())
}

/// Role definitions a computer takes with a role of another one, whatever
/// its version: the most roles a team had before v0.30.0.
const AGENTS_ELSEWHERE: usize = 12;

/// [`agents_json`] for a role on another computer: the first of them, as
/// many as every version there takes. A role there only lacks the others as
/// its subagents.
pub fn agents_elsewhere(team: &Team) -> Value {
    let mut out = serde_json::Map::new();
    let mut bytes = 2;
    for role in team.template.roles.iter().filter(|r| !r.is_chatgpt()) {
        let def = agent_json(role);
        // (With its name in quotes, a colon and a comma.)
        bytes += def.to_string().len() + role.id.len() + 4;
        if out.len() == AGENTS_ELSEWHERE || bytes > MAX_AGENTS_BYTES {
            break;
        }
        out.insert(role.id.clone(), def);
    }
    Value::Object(out)
}

/// One role as `--agents` takes it.
fn agent_json(role: &RoleDef) -> Value {
    let mut def = serde_json::Map::new();
    let description = if role.description.trim().is_empty() {
        role.title.clone()
    } else {
        role.description.clone()
    };
    def.insert("description".into(), json!(description));
    let prompt = if role.charter.trim().is_empty() {
        format!("You are the {} role of this team.", role.title)
    } else {
        role.charter.clone()
    };
    def.insert("prompt".into(), json!(prompt));
    if let Some(m) = &role.model {
        def.insert("model".into(), json!(m));
    }
    if let Some(e) = &role.effort {
        def.insert("effort".into(), json!(e));
    }
    if !role.tools.is_empty() {
        def.insert("tools".into(), json!(role.tools));
    } else if role.read_only {
        def.insert("disallowedTools".into(), json!(READ_ONLY_DISALLOWED));
    }
    Value::Object(def)
}

/// Write the agents file of a team (`<app data dir>/teams/<team>/agents.json`,
/// 0600); `None` without a data dir.
fn write_agents_file(state: &AppState, team: &Team) -> Option<PathBuf> {
    let dir = state.teams.data_dir()?.join("teams").join(&team.id);
    let path = dir.join("agents.json");
    match crate::persist::write_json_private(&path, &agents_json(team)) {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(team = %team.id, error = %e, "could not write the role definitions");
            None
        }
    }
}

/// Who the team's launches run as.
pub(super) fn caller_of(team: &Team) -> Caller {
    Caller {
        may_dangerous: team.starter.may_dangerous,
        desktop: team.starter.desktop,
    }
}

/// A role's model and effort for a task (or none: the lead's own).
pub fn choose(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<&Task>,
) -> router::Decision {
    let yours = team.chosen_for(role);
    if role.is_chatgpt() {
        return chatgpt_choice(role, yours.as_ref(), effort_cap(team.quick));
    }
    // The lead does its own tasks with what it plans and reviews with, in the
    // same conversation, unless the user chose a model for one.
    let task = task.filter(|t| !role.lead || t.model_override.is_some());
    let class = task
        .and_then(|t| t.class.as_deref())
        .and_then(|c| serde_json::from_value::<TaskClass>(json!(c)).ok())
        .or(role.lead.then_some(TaskClass::Plan));
    let facts = TaskFacts {
        project: team.project_of(&role.id),
        class,
        user_override: task.and_then(|t| t.model_override.clone()),
        escalation: task.map(|t| escalation_of(state, team, t)).unwrap_or(0),
        priority: task
            .map(|t| t.priority)
            .unwrap_or(if role.lead { 0 } else { 2 }),
        account: Some(team.account_of(&role.id).to_string()),
        ..facts_of(role, yours, team.quick)
    };
    let d = router::choose(state, &facts);
    usable(state, role, &facts, d)
}

/// The most effort a team that aims for a first version soon works at.
fn effort_cap(quick: bool) -> Option<&'static str> {
    quick.then_some(super::teams::QUICK_EFFORT)
}

/// What the router is told of `role` itself: its default, and what the user
/// chose for it (`yours`).
fn facts_of(role: &RoleDef, yours: Option<RoleChoice>, quick: bool) -> TaskFacts {
    let default = role.model.as_deref();
    TaskFacts {
        role: Some(role.id.clone()),
        role_default: default.map(|m| ModelChoice::new(m, role.effort.as_deref())),
        role_choice: yours,
        effort_cap: effort_cap(quick).map(str::to_string),
        ..Default::default()
    }
}

/// What `role` would run a task of `class` with in a team nobody started yet
/// (docs/TEAMS.md "What a role runs with"): the choice of [`choose`], noted
/// nowhere, and whether something else than the rules decided it
/// ([`router::adjusted`]). `yours`: what the user chose for it on the sheet.
pub(super) fn would_choose(
    state: &AppState,
    role: &RoleDef,
    yours: Option<RoleChoice>,
    (project, account): (&str, &str),
    class: Option<TaskClass>,
    quick: bool,
) -> (router::Decision, bool) {
    if role.is_chatgpt() {
        let d = chatgpt_choice(role, yours.as_ref(), effort_cap(quick));
        return (d, false);
    }
    let facts = TaskFacts {
        project: project.to_string(),
        class,
        priority: 2,
        account: Some(account.to_string()),
        ..facts_of(role, yours, quick)
    };
    let d = router::would_choose(state, &facts);
    let adjusted = router::adjusted(&state.scheduler.policy(), &facts, &d);
    (usable(state, role, &facts, d), adjusted)
}

/// `d` as Claude Code takes it: whatever the policy says, only a valid model
/// and effort reach argv.
fn usable(
    state: &AppState,
    role: &RoleDef,
    facts: &TaskFacts,
    mut d: router::Decision,
) -> router::Decision {
    match owned::validate_model(&d.choice.model) {
        Ok(m) => d.choice.model = m,
        Err(_) => {
            d.choice = ModelChoice::new(role.model.as_deref().unwrap_or("sonnet"), None);
            d.reason = format!("{} (the router's model was not usable)", d.reason);
        }
    }
    if d.choice
        .effort
        .as_deref()
        .is_some_and(|e| !EFFORT_LEVELS.contains(&e))
    {
        d.choice.effort = None;
    }
    // The policy's effort goes with the policy's models: beside one the user
    // chose it is the nearest that model takes, once Claude Code named those.
    let open = |c: &RoleChoice| c.model.is_some() && c.effort.is_none();
    if facts.user_override.is_none() && facts.role_choice.as_ref().is_some_and(open) {
        let account = facts.account.as_deref().unwrap_or_default();
        let known = state.model_list.known(account);
        if let Some(m) = known.as_ref().and_then(|c| c.named(&d.choice.model)) {
            d.choice.effort = nearest(&m.efforts, d.choice.effort.as_deref());
        }
    }
    d
}

/// The effort of `takes` nearest to `wanted`: the highest up to it, else the
/// lowest there is; none for a model without effort levels.
fn nearest(takes: &[String], wanted: Option<&str>) -> Option<String> {
    use super::policy::effort_rank;
    let wanted = wanted?;
    let mut takes: Vec<&String> = takes.iter().collect();
    takes.sort_by_key(|e| effort_rank(Some(e)));
    let up_to = |e: &&&String| effort_rank(Some(e)) <= effort_rank(Some(wanted));
    let best = takes.iter().rev().find(up_to).or(takes.first());
    best.map(|e| e.to_string())
}

/// The model name a role of ChatGPT's runs with while nobody named one: the
/// one ChatGPT takes itself.
pub const CHATGPTS_OWN: &str = "chatgpt";

/// What a role ChatGPT runs takes: its own model and effort — `cap` at most,
/// unless the user chose it (`yours`) — or ChatGPT's. The policy is about
/// Claude's models.
fn chatgpt_choice(
    role: &RoleDef,
    yours: Option<&RoleChoice>,
    cap: Option<&str>,
) -> router::Decision {
    use super::policy::effort_rank;
    let (model, reason) = match (&role.model, yours) {
        (Some(m), Some(RoleChoice { model: Some(_), .. })) => {
            (m.as_str(), "chosen by you for this role")
        }
        (Some(m), _) => (m.as_str(), "the role's model"),
        (None, _) => (CHATGPTS_OWN, "the model ChatGPT takes itself"),
    };
    let effort = role.effort.as_deref();
    let cap = cap.filter(|_| yours.is_none_or(|y| y.effort.is_none()));
    let capped = cap.filter(|c| effort.is_some() && effort_rank(effort) > effort_rank(Some(c)));
    router::Decision {
        choice: ModelChoice::new(model, capped.or(effort)),
        reason: match capped {
            Some(c) => format!("{reason}; {c} at most, for a first version soon"),
            None => reason.into(),
        },
    }
}

/// `team`'s running sessions take what is chosen for them as the team is now:
/// its user changed how much effort it may take (`Team::quick`), which holds
/// for the work at hand too. Each on its own, so a slow one holds up none.
pub(crate) fn tune_running(state: &AppState, team: &Team) {
    for role in &team.template.roles {
        tune_role(state, &team.id, &role.id);
    }
}

/// A start of `role`, begun when its team was as in `seen`, ended: what was
/// chosen for it meanwhile found no session to change ([`tune_role`]), so the
/// one that runs now takes it.
pub(super) fn catch_up(state: &AppState, seen: &Team, role: &str) {
    let of = |t: &Team| {
        let r = t.role(role)?;
        Some((r.model.clone(), r.effort.clone(), t.chosen_for(r), t.quick))
    };
    let now = state.teams.get(&seen.id);
    if now.is_some_and(|now| of(&now) != of(seen)) {
        tune_role(state, &seen.id, role);
    }
}

/// [`tune_running`] of one role: its user chose another model or effort for it.
pub(super) fn tune_role(state: &AppState, team: &str, role: &str) {
    let (state, team, role) = (state.clone(), team.to_string(), role.to_string());
    tokio::spawn(async move {
        // As the team is now: it may have been changed back since.
        let Some(team) = state.teams.get(&team) else {
            return;
        };
        let Some(role) = team.role(&role).cloned() else {
            return;
        };
        let slot = team.slot(&role.id);
        let Some(session) = slot.session_id.clone() else {
            return;
        };
        if !liveness(&state, &slot).await.0 {
            return;
        }
        let held = |b: &super::board::Board| b.held_by(&session).cloned();
        let task = state.teams.boards.read(&team.project, held);
        let d = choose(&state, &team, &role, task.as_ref());
        let d = tune::tune(&state, &team, &role, &session, task.as_ref(), d).await;
        if let Some(t) = task {
            let _ = state.teams.boards.mutate(&team.project, |b| {
                b.set_model(t.id, d.choice, &d.reason, now_ms());
                Ok::<_, super::board::BoardError>(())
            });
        }
        super::delegation::publish_team(&state, &team.id).await;
    });
}

/// `role`'s session goes back to `task`, which it had set aside while it took
/// others ([`Task::takes_next`]): with the model and the effort of this one,
/// before it is told.
pub(crate) async fn tune_back(state: &AppState, team: &Team, role: &str, task: &Task) {
    let Some(role) = team.role(role).filter(|_| task.takes_next) else {
        return;
    };
    let slot = team.slot(&role.id);
    let Some(session) = slot.session_id.clone() else {
        return;
    };
    if !liveness(state, &slot).await.0 {
        // (Started again for it, it starts with them.)
        return;
    }
    let d = choose(state, team, role, Some(task));
    let d = tune::tune(state, team, role, &session, Some(task), d).await;
    let _ = state.teams.boards.mutate(&team.project, |b| {
        b.set_model(task.id, d.choice, &d.reason, now_ms());
        Ok::<_, super::board::BoardError>(())
    });
}

/// The escalation a task's next round runs at: its own or the steps its
/// failed gates earned, whichever is higher — one step more for a new
/// session of its role after repeated send-backs ([`Task::wants_fresh`]),
/// so that session runs on a stronger model than the role's conversation
/// would.
fn escalation_of(state: &AppState, team: &Team, task: &Task) -> u8 {
    let mut earned = task.escalations.max(router::escalation_for(
        state,
        &super::delegation::outcome_id(&team.project, task.id),
    ));
    // A goal's final review reads the whole change: one step up from a
    // task's review (docs/TEAMS.md "Finishing a goal").
    if task.review_of_goal.is_some() {
        earned = earned.max(FINAL_REVIEW_STEP);
    }
    match task.wants_fresh() {
        true => earned.saturating_add(1).min(super::outcomes::LEVEL_MAX),
        false => earned,
    }
}

/// The escalation a goal's final review runs at, at least: the policy's
/// next step above a task's review (opus at xhigh by default).
const FINAL_REVIEW_STEP: u8 = 1;

/// A new session of a role took `task` after it was sent back past the
/// role's rounds: the board keeps the escalation it runs at as the task's
/// own, and nothing waits for a new session any more.
pub(crate) async fn fresh_started(state: &AppState, team: &Team, task: &Task, session: &str) {
    let step = escalation_of(state, team, task);
    let changed = state.teams.boards.mutate(&team.project, |b| {
        Ok::<_, super::board::BoardError>(b.took_fresh(task.id, session, Some(step), now_ms()))
    });
    if let Ok(Some(c)) = changed {
        super::delegation::on_change(state, &team.id, c).await;
    }
}

/// What a role session is launched with, whichever computer runs it: the
/// team's computer for its own roles ([`role_options`]), another one for a
/// role whose template names it (`machines::work::roles::host`).
#[derive(Debug, Clone, Default)]
pub struct RoleLaunch {
    /// `-n`: `<project>/<role>`.
    pub name: String,
    /// `--append-system-prompt`.
    pub charter: String,
    pub mode: String,
    pub read_only: bool,
    /// `--add-dir`, absolute.
    pub add_dirs: Vec<String>,
    pub account: String,
    /// It may run without permission prompts (who started the team may).
    pub may_dangerous: bool,
    /// Its team may ask some of the user's sessions.
    pub asks: bool,
}

/// The [`SpawnOptions`] of a role session from what it is launched with
/// (everything but the account's environment and the fallback model, which
/// the caller adds): its name, charter, [`ROLE_SETTINGS`] and nothing else,
/// the team tools by exact name, the guard's callback.
#[allow(clippy::too_many_arguments)]
pub fn launch_options(
    l: &RoleLaunch,
    choice: &ModelChoice,
    cwd: String,
    resume: Option<(String, bool)>,
    session_id: Option<String>,
    worktree: Option<String>,
    agents_file: Option<PathBuf>,
    prompt: String,
    budget: Option<f64>,
) -> SpawnOptions {
    let (resume, fork) = match resume {
        Some((id, fork)) => (Some(id), fork),
        None => (None, false),
    };
    SpawnOptions {
        cwd,
        prompt,
        model: Some(choice.model.clone()),
        effort: choice.effort.clone(),
        permission_mode: Some(l.mode.clone()),
        resume,
        fork,
        session_id,
        allow_bypass: l.may_dangerous,
        caller_may_dangerous: l.may_dangerous,
        account: Some(l.account.clone()),
        name: Some(l.name.clone()),
        agents_file,
        append_system_prompt: Some(l.charter.clone()),
        settings_json: Some(ROLE_SETTINGS.to_string()),
        add_dirs: l.add_dirs.clone(),
        worktree,
        max_budget_usd: budget,
        disallowed_tools: if l.read_only {
            READ_ONLY_DISALLOWED.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        },
        // The board without a permission card per call: Mother Claude
        // decides who may do what on each one. (Tools of other apps are
        // never handed over so: each call is decided as it is made,
        // `super::outside`.)
        allowed_tools: super::mcp::allowed_tools(l.asks),
        guard_hooks: true,
        // Those tools come with Mother Claude's plugin: a session that
        // comes up without it is stopped.
        team_tools: true,
        quiet: true,
        ..Default::default()
    }
}

/// The [`SpawnOptions`] of a role session (everything but the account's
/// environment, which the caller adds).
#[allow(clippy::too_many_arguments)]
pub fn role_options(
    team: &Team,
    role: &RoleDef,
    choice: &ModelChoice,
    cwd: String,
    resume: Option<(String, bool)>,
    session_id: Option<String>,
    worktree: Option<String>,
    agents_file: Option<PathBuf>,
    prompt: String,
    budget: Option<f64>,
) -> SpawnOptions {
    let folder = team.project_of(&role.id);
    let launch = RoleLaunch {
        name: team.session_name(&role.id),
        charter: charter(team, role),
        mode: role.mode().to_string(),
        read_only: role.read_only,
        // Its own extra folders, then the team's other folders it may use.
        add_dirs: role
            .add_dirs
            .iter()
            .map(|d| {
                std::path::Path::new(&folder)
                    .join(d)
                    .to_string_lossy()
                    .into_owned()
            })
            .chain(team.added_folders(role))
            .collect(),
        account: team.account_of(&role.id).to_string(),
        may_dangerous: team.starter.may_dangerous,
        asks: !team.sources.is_empty(),
    };
    launch_options(
        &launch,
        choice,
        cwd,
        resume,
        session_id,
        worktree,
        agents_file,
        prompt,
        budget,
    )
}

/// Why a role session could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The team is stopped, the role unknown, a session runs already.
    Refused(String),
    /// Capacity said not now (the role waits; reasons in its runtime).
    Waiting(Vec<String>),
    /// The launch itself failed.
    Failed(String),
    /// It is being started on another computer, beside the loop's pass.
    UnderWay,
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(m) | Self::Failed(m) => f.write_str(m),
            Self::Waiting(r) => write!(f, "waiting for capacity: {}", r.join("; ")),
            Self::UnderWay => f.write_str("It is being started on another computer."),
        }
    }
}

/// The role sessions that run on this computer now, across every team (what
/// `capacity::admit` weighs): its teams' roles here, and the roles it runs
/// for other computers' teams. A role of a team here that runs on another
/// computer counts there, never here.
pub async fn running_workers(state: &AppState) -> Vec<RunningWorker> {
    let mut out = Vec::new();
    for team in state.teams.all() {
        for role in &team.template.roles {
            let slot = team.slot(&role.id);
            let Some(sid) = slot.session_id.clone() else {
                continue;
            };
            if slot.remote.is_some() || !liveness(state, &slot).await.0 {
                continue;
            }
            let model = runner::model(state, &sid)
                .or_else(|| slot.model.as_ref().map(|m| m.model.clone()))
                .or_else(|| role.model.clone())
                .unwrap_or_default();
            out.push(RunningWorker {
                session_id: sid,
                project: team.project_of(&role.id),
                role: role.id.clone(),
                model,
                lead: role.lead,
                for_machine: None,
                team: Some(team.id.clone()),
            });
        }
    }
    out.extend(crate::machines::work::roles::running(state));
    out
}

/// What `capacity::admit` is asked before a role's session starts on this
/// computer, for `task` when it starts for one.
pub(super) fn request(
    team: &Team,
    role: &RoleDef,
    decision: &router::Decision,
    task: Option<&Task>,
) -> StartRequest {
    StartRequest {
        project: team.project_of(&role.id),
        role: role.id.clone(),
        model: decision.choice.model.clone(),
        priority: task
            .map(|t| t.priority)
            .unwrap_or(if role.lead { 0 } else { 2 }),
        account: (!role.is_chatgpt()).then(|| team.account_of(&role.id).to_string()),
        lead: role.lead,
        team: Some(team.id.clone()),
        assistant: role.assistant,
    }
}

/// Start (or resume) a role's session now, for `task` when given: admitted
/// by `capacity::admit` against `running`, else the role waits.
pub async fn start_role(
    state: &AppState,
    team_id: &str,
    role_id: &str,
    task_id: Option<u64>,
    running: &[RunningWorker],
) -> Result<String, StartError> {
    start_as(state, team_id, role_id, task_id, running, false, None).await
}

/// [`start_role`]; `beside`: one that goes to another computer goes there
/// beside the caller, as its code may take minutes to get there
/// ([`StartError::UnderWay`]); `said`: what somebody wrote to its stopped
/// session, for its first message ([`wake`]).
async fn start_as(
    state: &AppState,
    team_id: &str,
    role_id: &str,
    task_id: Option<u64>,
    running: &[RunningWorker],
    beside: bool,
    said: Option<wake::Said>,
) -> Result<String, StartError> {
    // A role nobody named a computer for goes to the next one when one turns
    // it down. Each is asked once: from then on it is passed over, and once
    // all of them were a last look says what each of them said.
    let mut looks = 2 + state.machines.store_read(|f| f.peers.len());
    // (This one's own word holds for this start alone: the next pass looks
    // whether it has room again.)
    let mut full = None;
    loop {
        let tried = try_start(
            state,
            team_id,
            role_id,
            task_id,
            running,
            beside,
            full.as_deref(),
            said.clone(),
        );
        match Box::pin(tried).await {
            Ok(session) => return Ok(session),
            Err(Tried::Not(e)) => return Err(e),
            Err(Tried::TurnedDown(by, why)) => {
                match by.as_str() {
                    place::HERE => full = Some(why.clone()),
                    there => place::note_turned_down(state, team_id, role_id, there, &why),
                }
                looks -= 1;
                if looks == 0 {
                    return Err(StartError::Waiting(vec![why]));
                }
            }
        }
    }
}

/// Why a try did not start a role.
enum Tried {
    /// No other computer would: it is refused, waits, failed or is under way.
    Not(StartError),
    /// The computer Mother Claude gave it turned it down (its id, and why).
    TurnedDown(String, String),
}

impl From<StartError> for Tried {
    fn from(e: StartError) -> Self {
        Self::Not(e)
    }
}

/// One try of [`start_as`], on the computer the role is given now. `full`:
/// this one has no room for it, and why.
#[allow(clippy::too_many_arguments)]
async fn try_start(
    state: &AppState,
    team_id: &str,
    role_id: &str,
    task_id: Option<u64>,
    running: &[RunningWorker],
    beside: bool,
    full: Option<&str>,
    said: Option<wake::Said>,
) -> Result<String, Tried> {
    let mut team = state
        .teams
        .get(team_id)
        .ok_or_else(|| StartError::Refused("No such team.".into()))?;
    if let Some(why) = halted(&team) {
        return Err(StartError::Refused(why.into()).into());
    }
    let role = team
        .role(role_id)
        .cloned()
        .ok_or_else(|| StartError::Refused(format!("No role {role_id:?} in this team.")))?;
    if let Some(why) = team.no_folder(&role) {
        return Err(StartError::Refused(why).into());
    }
    // (As the role is now: its claim below holds it to that.)
    if let Some(why) = said.as_ref().and_then(|s| s.refused(&role)) {
        return Err(StartError::Refused(why).into());
    }
    let mut slot = team.slot(role_id);
    if liveness(state, &slot).await.0 {
        let why = format!("The {} role's session runs already.", role.title);
        return Err(StartError::Refused(why).into());
    }
    // Between its stop and its resume (`claude::switch`) nobody holds it.
    let holding = |s| state.control.switches.holding(s);
    if let Some(held) = its_session(&slot).and_then(holding) {
        return Err(StartError::Refused(held.message).into());
    }
    let rt = state.teams.runtime(team_id, role_id);
    if rt.starting {
        let why = format!("The {} role is starting.", role.title);
        return Err(StartError::Refused(why).into());
    }
    let on_board = |team: &Team| {
        let read = |id| {
            state
                .teams
                .boards
                .read(&team.project, |b| b.get(id).cloned())
        };
        task_id.and_then(read)
    };
    let mut task = on_board(&team);
    let decision = choose(state, &team, &role, task.as_ref());
    let placed = place::choose(state, &team, &role, &slot, full).await;
    let chosen = placed.as_ref().ok().and_then(|c| c.as_ref());
    if let Some(chosen) = chosen {
        slot = place::moved_to(state, &team, &role, &slot, chosen).await;
        team.roles.insert(role.id.clone(), slot.clone());
        // (What a session that is gone held is back on the board.)
        task = on_board(&team);
    }
    // (ChatGPT's here is where it always is: nothing to say.)
    let told = chosen.filter(|c| !role.is_chatgpt() || !c.place.is_here());
    let why = told.map(|c| c.why.clone()).filter(|why| !why.is_empty());
    let there = chosen.and_then(|c| c.place.machine()).map(str::to_string);
    let away = match chosen {
        Some(_) => there.is_some(),
        None => placed.is_ok() && team.runs_elsewhere(&role),
    };
    let req = request(&team, &role, &decision, task.as_ref());
    let left_over = its_session(&slot).is_some_and(|s| runner::left_over(state, s));
    let waits = |reasons: Vec<String>| {
        state.teams.with_runtime(team_id, role_id, |r| {
            r.waits_for(reasons.clone(), now_ms());
        });
        Err(StartError::Waiting(reasons).into())
    };
    if left_over {
        return waits(vec![runner::LEFT_OVER.to_string()]);
    }
    if away && said.is_some() {
        let why = format!(
            "The {} role goes on on another computer: write to it in its team's thread.",
            role.title
        );
        return Err(StartError::Refused(why).into());
    }
    if away {
        // That computer admits it itself (with every role session it runs),
        // but knows nothing of what is set for the project here.
        if chosen.is_some() {
            let held = capacity::project_holds(state, &req, running);
            if !held.is_empty() {
                return waits(held);
            }
        }
        // Claimed before it goes beside: the next pass knows of it.
        claim(state, &team, &role, task_id)?;
        let start = Away {
            team,
            role,
            slot,
            task,
            decision,
            on_its_way: there.as_deref().map(|to| OnItsWay::to(state, to)),
            chosen: there.zip(why),
        };
        if !beside {
            return start.start(state).await;
        }
        let (st, team_id, role_id) = (state.clone(), team_id.to_string(), role_id.to_string());
        let chatgpts = start.role.is_chatgpt();
        tokio::spawn(async move {
            match start.start(&st).await {
                Ok(_) => {}
                Err(Tried::TurnedDown(by, why)) => {
                    place::note_turned_down(&st, &team_id, &role_id, &by, &why);
                }
                // Where it has to run its ChatGPT has no room: Claude has it.
                Err(Tried::Not(StartError::Waiting(_))) if chatgpts => {
                    let team = st.teams.get(&team_id);
                    let role = team.as_ref().and_then(|t| t.role(&role_id));
                    if let (Some(team), Some(role)) = (&team, role) {
                        super::stand_in::begin(&st, team, role).await;
                    }
                    return;
                }
                // It waits, or failed, there: the loop tries again in its own
                // time.
                Err(Tried::Not(_)) => return,
            }
            // (The next pass gives it another one, or says why it waits.)
            st.teams.nudge();
        });
        return Err(StartError::UnderWay.into());
    }
    // One of the team's workers any computer may run goes to the next one
    // when this one has no room — not when a budget, a plan's or a project's
    // limit holds it back: those are its user's wherever it runs.
    let mut next = false;
    // Without Mother Claude's tools it could not reach the board: it waits
    // for them as for room.
    let wait = if !state.mcp.enabled() {
        Some(vec![TOOLS_OFF.to_string()])
    } else if let Err(why) = placed {
        Some(vec![why])
    } else if let Some(why) = no_chatgpt(state, &role, &slot).await {
        Some(vec![why])
    } else {
        let verdict = capacity::consider(state, &req, running);
        next = verdict.slot_bound && why.is_some() && team.open_to(&role).is_some();
        match verdict.admission {
            Admission::Wait { reasons } => Some(reasons),
            Admission::Admit => None,
        }
    };
    if let Some(reasons) = wait {
        if next {
            return Err(Tried::TurnedDown(place::HERE.into(), reasons.join("; ")));
        }
        return waits(reasons);
    }
    // Claimed under the lock: two callers never both launch it, and none
    // launches it as it was before an edit.
    claim(state, &team, &role, task_id)?;
    state.teams.with_runtime(team_id, role_id, |r| {
        r.waiting = None;
        r.turned_down.clear();
    });
    state.machines.sent.note(place::HERE);
    if why.is_some() {
        note_place(state, team_id, role_id, why);
    }
    let st = state.clone();
    let (team_id, role_id) = (team_id.to_string(), role_id.to_string());
    to_the_end(async move {
        let task = task.as_ref();
        let out = match role.is_chatgpt() {
            true => chatgpt::launch(&st, &team, &role, &slot, task, &decision).await,
            false => {
                let said = said.as_ref();
                launch(&st, &team, &role, &slot, task, &decision, false, said).await
            }
        };
        let repeated = st.teams.with_runtime(&team_id, &role_id, |r| {
            r.starting = false;
            r.handing = None;
            r.idle_since = None;
            match &out {
                Ok(_) => {
                    r.last_error = None;
                    r.retry_after = None;
                    r.pending_notices.clear();
                    false
                }
                Err(e) => {
                    let text = e.to_string();
                    let repeated = r.last_error.as_deref() == Some(text.as_str());
                    r.last_error = Some(text);
                    r.retry_after = Some(now_ms() + RETRY_AFTER_MS);
                    repeated
                }
            }
        });
        if out.is_ok() {
            catch_up(&st, &team, &role_id);
            let slot = st.teams.get(&team_id).map(|t| t.slot(&role_id));
            super::stand_in::say_where(&st, &slot.unwrap_or_default()).await;
        }
        if let Err(e) = &out {
            ws::publish_notice(
                &st,
                NoticeLevel::Error,
                format!(
                    "The {} role of {} could not start: {e}",
                    role.title, team.label
                ),
                None,
            );
            // The phone hears of it once, not at each try.
            if !repeated {
                super::delegation::push_failed(&st, &team, &role.id, &e.to_string());
            }
        }
        super::delegation::publish_team(&st, &team_id).await;
        out
    })
    .await
    .unwrap_or_else(|| Err(StartError::Failed("Mother Claude is shutting down.".into())))
    .map_err(Tried::Not)
}

/// A role that starts on another computer.
struct Away {
    team: Team,
    role: RoleDef,
    slot: RoleSlot,
    task: Option<Task>,
    decision: router::Decision,
    /// The computer Mother Claude chose for it (its id), and why.
    chosen: Option<(String, String)>,
    /// It counts there from the moment that was chosen.
    on_its_way: Option<OnItsWay>,
}

impl Away {
    /// Start it there; its start is claimed ([`claim`]). A computer Mother
    /// Claude chose turns it down by anything it says but yes: another one
    /// may take it.
    async fn start(mut self, state: &AppState) -> Result<String, Tried> {
        let (team_id, role_id) = (self.team.id.clone(), self.role.id.clone());
        let (chosen, on_its_way) = (self.chosen.clone(), self.on_its_way.take());
        let out = start_remote(state, self).await;
        let Some((there, why)) = chosen else {
            return out.map_err(Tried::Not);
        };
        match out {
            Ok(session) => {
                if let Some(on_its_way) = on_its_way {
                    on_its_way.arrived();
                }
                note_place(state, &team_id, &role_id, Some(why));
                super::delegation::publish_team(state, &team_id).await;
                Ok(session)
            }
            Err(e) => {
                // Not that computer's word: the team stopped or paused.
                let now = state.teams.get(&team_id);
                let ours = now.is_none_or(|t| halted(&t).is_some());
                Err(match e {
                    e if ours => Tried::Not(e),
                    StartError::Waiting(why) => Tried::TurnedDown(there, why.join("; ")),
                    e => Tried::TurnedDown(there, e.to_string()),
                })
            }
        }
    }
}

/// Why a role runs on the computer Mother Claude chose for it
/// ([`place::choose`]).
fn note_place(state: &AppState, team: &str, role: &str, why: Option<String>) {
    state.teams.update(team, |t| {
        t.roles.entry(role.to_string()).or_default().placed = why;
    });
}

/// Why a role ChatGPT runs waits: ChatGPT cannot be used here now, or not with
/// the model it runs with (`slot`). (Whether Claude has it meanwhile,
/// [`super::stand_in`] says.)
async fn no_chatgpt(state: &AppState, role: &RoleDef, slot: &RoleSlot) -> Option<String> {
    use crate::chatgpt::elsewhere;
    if !role.is_chatgpt() {
        return None;
    }
    let model = super::stand_in::model_of(state, role, slot);
    match elsewhere::why_not_here(state).await {
        None => elsewhere::used_up_here(state, model.as_deref()),
        why => why,
    }
}

/// Whether `role`, which nobody gave a computer, cannot leave this one: its template
/// says so, or what it works on does not travel.
pub async fn is_tied(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    role.stays || place::stays(state, team, role).await.is_some()
}

/// Why no ChatGPT can run `role` now, when that is what runs it: looked for as
/// its start looks, here and on every computer it may go to.
pub async fn chatgpt_waits(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    if !role.is_chatgpt() {
        return None;
    }
    let slot = team.slot(&role.id);
    match place::choose(state, team, role, &slot, None).await {
        Err(why) => Some(why),
        Ok(Some(chosen)) if !chosen.place.is_here() => None,
        Ok(None) if team.runs_elsewhere(role) => {
            let there = slot.remote?;
            state.teams.remote_status(&there.binding)?.waits
        }
        Ok(_) => no_chatgpt(state, role, &slot).await,
    }
}

/// What `role`, whose session does not run, waits for before it may start, as far
/// as that is known: a ChatGPT for one that needs it, or room.
pub async fn held_back(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    let chatgpt = chatgpt_waits(state, team, role).await;
    let waits = state.teams.runtime(&team.id, &role.id).waiting;
    chatgpt.or_else(|| {
        waits
            .map(|w| w.reasons.join("; "))
            .filter(|w| !w.is_empty())
    })
}

/// Start (or resume) a role that runs on another computer — its template
/// names one, its own folder is on one, or it was given one (`placed`) —
/// there (`machines::work::roles::lead::start`): that computer's own admission
/// decides, and a role it makes wait waits here with its reasons ("on
/// DESKTOP-PC: …"); a refusal (offline, no Run permission, …) is the
/// role's last error, tried again a minute later.
///
/// Its start is claimed already ([`claim`]).
async fn start_remote(state: &AppState, away: Away) -> Result<String, StartError> {
    let Away {
        team,
        role,
        slot,
        task,
        decision,
        chosen,
        ..
    } = away;
    let placed = chosen.map(|(machine, _)| machine);
    let (team_id, role_id) = (team.id.clone(), role.id.clone());
    let st = state.clone();
    to_the_end(async move {
        let out = crate::machines::work::roles::lead::start(
            &st,
            &team,
            &role,
            &slot,
            task.as_ref(),
            &decision,
            placed.as_deref(),
        )
        .await;
        // Its team was stopped while its code was on the way there: the stop
        // found no session of it, so it ends here.
        let ended = st.teams.get(&team_id).is_none_or(|t| t.stopped);
        if out.is_ok() && ended {
            stop_role_now(&st, &team_id, &role_id, "its team was stopped").await;
        }
        let now = now_ms();
        let repeated = st.teams.with_runtime(&team_id, &role_id, |r| {
            r.starting = false;
            r.handing = None;
            r.idle_since = None;
            match &out {
                Ok(_) => {
                    r.last_error = None;
                    r.retry_after = None;
                    r.waiting = None;
                    r.pending_notices.clear();
                    r.turned_down.clear();
                    false
                }
                // Another computer is tried before anybody is told.
                Err(_) if placed.is_some() => true,
                Err(StartError::Waiting(reasons)) => {
                    r.waits_for(reasons.clone(), now);
                    false
                }
                Err(e) => {
                    let text = e.to_string();
                    let repeated = r.last_error.as_deref() == Some(text.as_str());
                    r.waiting = None;
                    r.last_error = Some(text);
                    r.retry_after = Some(now + RETRY_AFTER_MS);
                    repeated
                }
            }
        });
        if out.is_ok() && !ended {
            catch_up(&st, &team, &role_id);
        }
        if let Err(e @ (StartError::Failed(_) | StartError::Refused(_))) = &out {
            if !repeated {
                ws::publish_notice(
                    &st,
                    NoticeLevel::Error,
                    format!(
                        "The {} role of {} could not start on another computer: {e}",
                        role.title, team.label
                    ),
                    None,
                );
                super::delegation::push_failed(&st, &team, &role.id, &e.to_string());
            }
        }
        super::delegation::publish_team(&st, &team_id).await;
        out
    })
    .await
    .unwrap_or_else(|| Err(StartError::Failed("Mother Claude is shutting down.".into())))
}

/// The session here that a role's next start goes on with, unless its
/// conversation is gone.
fn its_session(slot: &RoleSlot) -> Option<&str> {
    let here = slot.remote.is_none() && !slot.foreign;
    slot.session_id.as_deref().filter(|_| here)
}

/// Why nothing of `team` starts: it is stopped, or paused.
fn halted(team: &Team) -> Option<&'static str> {
    if team.stopped {
        return Some("The team is stopped.");
    }
    let paused = team.paused.is_some();
    paused.then_some("The team is paused: nothing of it starts until it goes on.")
}

/// Claim a role's start for `team` as the caller read it
/// ([`super::teams::Teams::claim_start`]): refused while it starts already,
/// or when its roles or settings changed since (the next pass starts it as
/// it is now). `task`: the one it starts for.
fn claim(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<u64>,
) -> Result<(), StartError> {
    use super::teams::StartClaim;
    match state.teams.claim_start(team, &role.id, task) {
        StartClaim::Claimed => Ok(()),
        StartClaim::Starting => Err(StartError::Refused(format!(
            "The {} role is starting.",
            role.title
        ))),
        StartClaim::Changed => {
            let now = state.teams.get(&team.id);
            Err(StartError::Refused(match now.as_ref().and_then(halted) {
                Some(why) => why.to_string(),
                None => format!(
                    "The team changed while the {} role was about to start: it starts as it \
                         is now.",
                    role.title
                ),
            }))
        }
    }
}

/// Run `work` to its end even when its caller goes away. An HTTP client
/// that disconnects, or an MCP call cancelled at its ceiling, drops the
/// handler's future; a launch or a stop cut short there would leave a role
/// "starting" for good, a session nobody bound, or a stopped team's
/// sessions running. `None` only when the runtime shuts down under it.
pub async fn to_the_end<T: Send + 'static>(
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> Option<T> {
    tokio::spawn(work).await.ok()
}

/// Launch a role session: the account's environment, the trust and mode
/// rules every owned launch follows, the task claimed for it first. `slot`
/// says which conversation it resumes: the role's last one, when it is
/// found — or, `taken`, the one of a session that takes the role now
/// (`take::owned`). That one is always resumed, in place: the take saw it
/// on disk before it stopped the session (the index may not know a young
/// conversation yet), stopped its process itself, and a new conversation —
/// or a fork — would not be that session. And it holds the role only once
/// Claude Code took its first message ([`owned::took_first_message`]):
/// until then the launch has failed, with the role bound to it — the
/// caller puts the slot back. `said`: what somebody wrote to its stopped
/// session, which counts as said on that same condition.
#[allow(clippy::too_many_arguments)]
pub(super) async fn launch(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    task: Option<&Task>,
    decision: &router::Decision,
    taken: bool,
    said: Option<&wake::Said>,
) -> Result<String, StartError> {
    let fail = |e: crate::server::error::ApiError| StartError::Failed(e.message);
    // Its own account's, else the team's.
    let account = team.account_of(&role.id).to_string();
    let account_env = state
        .accounts
        .env(&account)
        .map_err(|e| StartError::Failed(e.to_string()))?;
    let home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let caller = caller_of(team);
    owned::launch_mode(Some(role.mode()), caller).map_err(fail)?;
    // The folder it works in: its own, on this computer.
    let folder = match team.folder_of(role) {
        Some(f) if f.machine.is_none() => f.path,
        Some(_) => {
            return Err(StartError::Refused(format!(
                "The {} role's folder is on another computer.",
                role.title
            )))
        }
        None => {
            return Err(StartError::Refused(format!(
                "The {} role has no folder in this team ({}).",
                role.title,
                role.folder_slot().unwrap_or_default()
            )))
        }
    };
    let worktree_dir = super::teams::worktree_dir(&folder, &role.id);
    let worktree_exists = role.worktree && std::path::Path::new(&worktree_dir).is_dir();
    // Resume its last session when that is an owned one with a transcript,
    // under the same account: in place, or as a fork when another process
    // holds it. Under another account it starts a new conversation.
    let previous = slot
        .session_id
        .clone()
        .filter(|_| !slot.foreign)
        .filter(|id| owned::is_uuid(id));
    let same_account = slot.account.as_deref().unwrap_or(&team.account) == account;
    // Sent back past its role's rounds: a new session of the role takes it
    // (docs/TEAMS.md "Review stages"), in the same folder or worktree.
    let fresh = !taken && task.is_some_and(Task::wants_fresh);
    let resumable = match &previous {
        Some(_) if taken => true,
        Some(_) if fresh => false,
        Some(id) => same_account && state.transcript_path(id).await.is_some_and(|p| p.is_file()),
        None => false,
    };
    if taken && !resumable {
        return Err(StartError::Refused(
            "The session that takes the role is not one Mother Claude can resume.".into(),
        ));
    }
    let (cwd, resume, session_id, worktree) = if resumable {
        let id = previous.clone().unwrap_or_default();
        let fork = !taken && owned::live_elsewhere(state, &id).await;
        let cwd = if worktree_exists {
            worktree_dir.clone()
        } else {
            folder.clone()
        };
        let new_id = fork.then(|| uuid::Uuid::new_v4().to_string());
        // Somebody deleted its worktree: made again by its name, or its
        // conversation would go on in the project's own folder.
        let name = role.worktree && !worktree_exists;
        let name = name.then(|| role.id.clone());
        (cwd, Some((id, fork)), new_id, name)
    } else if worktree_exists {
        // Claude Code made it before: run in it.
        (
            worktree_dir.clone(),
            None,
            Some(uuid::Uuid::new_v4().to_string()),
            None,
        )
    } else {
        (
            folder.clone(),
            None,
            Some(uuid::Uuid::new_v4().to_string()),
            role.worktree.then(|| role.id.clone()),
        )
    };
    let cwd = owned::launch_cwd(&home, &cwd, caller).map_err(fail)?;
    // The id it will run under: a fresh or forked one is ours up front.
    let id = session_id
        .clone()
        .or_else(|| resume.as_ref().map(|(id, _)| id.clone()))
        .unwrap_or_default();
    let now = now_ms();
    // A worktree made again stands at the folder's own commit: what the role
    // had committed for its task is on none of its branches then.
    let goes_on = task.is_some_and(|t| t.status.held());
    let lost = match goes_on && worktree.is_some() {
        true => super::work::left_behind(state, &folder, &role.id).await,
        false => None,
    };
    // Where its work starts, and what brings its worktree there, read
    // before its session can change anything — of a task it holds already,
    // what is left of that.
    let mut begin = None;
    match task {
        Some(t) if t.status == TaskStatus::Todo => {
            begin = super::work::begin_of(state, team, role, t)
                .await
                .map_err(|e| StartError::Waiting(vec![e.to_string()]))?;
        }
        Some(t) => {
            if let Some(left) = super::work::still_to_run(state, team, role, t).await {
                let _ = state.teams.boards.mutate(&team.project, |b| {
                    Ok::<_, super::board::BoardError>(b.still_to_run(t.id, left))
                });
            }
        }
        None => {}
    }
    // The task is its before it starts, so its first task_get sees it.
    let assigned = claim_for(state, team, role, task, &id, decision, begin);
    let Opening {
        text: prompt,
        carried,
        goals_told,
        ..
    } = opening(state, team, role, &id, task, resume.is_some(), None);
    let written = said.is_some_and(|s| !s.is_empty());
    // A pause that ended could not hand its session what it held
    // (`Pause::kept`): it goes along, as what somebody writes to it does.
    let last = previous.as_deref().unwrap_or(&id);
    let kept = match written {
        true => None,
        false => usage_guard::kept_words(state, last, resume.is_none()),
    };
    let parts = [lost, Some(prompt), kept.clone()].into_iter().flatten();
    let parts: Vec<String> = parts.filter(|p| !p.trim().is_empty()).collect();
    let prompt = parts.join("\n\n");
    let prompt = said.map_or(prompt.clone(), |s| s.after(prompt));
    let ahead_since = super::charter::ahead_since(team, slot, resume.is_some(), now);
    let budget = session_budget(state, team, role);
    let mut opts = role_options(
        team,
        role,
        &decision.choice,
        cwd,
        resume,
        session_id,
        worktree,
        write_agents_file(state, team),
        prompt,
        budget,
    );
    opts.account_env = account_env;
    opts.fallback_model = fallback_models(state, &decision.choice);
    opts.images = said.map(|s| s.images.clone()).unwrap_or_default();
    // (Its turn is none that starts by itself.)
    let mark = kept
        .is_some()
        .then(|| usage_guard::mark_message(state, &id));
    let unmark = || usage_guard::unmark_message(state, &id, mark.flatten());
    // Its last start ended before it began: this one is waited for.
    let ended = state.teams.runtime(&team.id, &role.id).last_error;
    let must = taken || written || kept.is_some() || ended.is_some() || slot.tells();
    let must = must && (!opts.prompt.trim().is_empty() || !opts.images.is_empty());
    match state.control.spawn(state, opts).await {
        Ok(new_id) => {
            state.teams.bind(&team.id, &role.id, &new_id, false, now);
            // Started is not running: a Claude Code that ends before it
            // takes this message (a resume it refuses, a crash at startup)
            // read nothing of it. The thread's messages in it wait again
            // (`carried`, dropped here), and nothing below is recorded.
            if must {
                let took = owned::took_first_message(state, &new_id, owned::FIRST_MESSAGE_WAIT);
                if let Err(e) = took.await {
                    unmark();
                    give_back(state, team, &id, assigned.as_ref(), false, DID_NOT_START);
                    return Err(StartError::Failed(match taken {
                        true => format!(
                            "Claude Code ended before the session started as the {} role.",
                            role.title
                        ),
                        false => e.message,
                    }));
                }
            }
            let started = Started {
                session: new_id.clone(),
                carried,
                goals_told,
                assigned,
                account,
                worktree: role.worktree.then(|| worktree_dir.clone()),
                fresh,
                ahead_since,
                before: previous.clone().filter(|p| *p != new_id),
            };
            begin_work(state, team, role, task, decision, started).await;
            if kept.is_some() {
                usage_guard::note_started(state, &new_id, true);
                usage_guard::note_message(state, last).await;
            }
            Ok(new_id)
        }
        Err(e) => {
            unmark();
            let new = previous.as_deref() != Some(id.as_str());
            give_back(state, team, &id, assigned.as_ref(), new, DID_NOT_START);
            Err(StartError::Failed(owned::spawn_error(e).message))
        }
    }
}

/// A role's session that has just started, and what it started with.
struct Started<'a> {
    session: String,
    /// The thread's messages its first message carried.
    carried: super::thread::Claim<'a>,
    goals_told: Option<Vec<u64>>,
    /// The task claimed for it.
    assigned: Option<super::board::Change>,
    account: String,
    /// Its worktree, for a role that has one.
    worktree: Option<String>,
    /// A new session of the role, for a task sent back past its rounds.
    fresh: bool,
    /// Since when a lead's conversation knows what a task must name
    /// ([`RoleSlot::ahead_since`]).
    ahead_since: Option<i64>,
    /// The role's session until now, when this is another one.
    before: Option<String>,
}

/// What a start leaves behind once the role's session runs: what its first
/// message carried counts as told, its slot says what it runs with, and the
/// task it started for is its.
async fn begin_work(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<&Task>,
    decision: &router::Decision,
    started: Started<'_>,
) {
    let Started {
        session,
        carried,
        goals_told,
        assigned,
        account,
        worktree,
        fresh,
        ahead_since,
        before,
    } = started;
    if let Some(before) = &before {
        // What was scheduled for the role's session is for the one it has now.
        crate::claude::schedule::follow(state, before, &session);
    }
    // Its first message carried what waited for it in the thread.
    for m in carried.reached() {
        super::delegation::publish_message(state, &team.id, &m);
    }
    if let Some(change) = &assigned {
        task_started(state, team, role, &session, change.task.id);
    }
    let choice = decision.choice.clone();
    let reason = decision.reason.clone();
    state.teams.update(&team.id, |t| {
        if let Some(slot) = t.roles.get_mut(&role.id) {
            slot.model = Some(choice);
            slot.model_reason = Some(reason);
            slot.account = Some(account);
            slot.wanted = false;
            if worktree.is_some() {
                slot.worktree_path = worktree;
            }
            // A new conversation has today's charter; a resumed one was just
            // told what changed, or the whole of it.
            slot.charter_rev = Some(super::charter::CHARTER_REV);
            slot.charter_changed = false;
            slot.has_told();
            slot.ahead_since = ahead_since.filter(|_| role.lead);
            // And the lead heard of the goals.
            if let Some(ids) = &goals_told {
                slot.told_goals(ids, true);
            }
        }
    });
    if let Some(change) = assigned {
        super::delegation::on_change(state, &team.id, change).await;
    }
    if let Some(t) = task.filter(|_| fresh) {
        fresh_started(state, team, t, &session).await;
    }
    let effort = decision.choice.effort.as_deref();
    let effort = effort.map(|e| format!(" @ {e}")).unwrap_or_default();
    ws::publish_notice(
        state,
        NoticeLevel::Info,
        format!(
            "Started the {} role of {} ({}{effort})",
            role.title, team.label, decision.choice.model
        ),
        Some(&session),
    );
}

/// The task a role session starts for, claimed for session `id` of `role`
/// before it starts (so its first `task_get` sees it): a todo task assigned
/// to it (`Some`: the change, for the notices), or one its previous session
/// held moved to it (a fork, a new session on another computer) while that
/// one still holds it. `task` is a copy read before the start: what changed
/// since (the task given to another role or session, back on the board or
/// ended) leaves it where it is, and the session starts without it.
/// `begin`: where the task's work starts and the code it starts from, read
/// before ([`super::work::begin_of`]).
pub(crate) fn claim_for(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<&Task>,
    id: &str,
    decision: &router::Decision,
    begin: Option<super::board::Begin>,
) -> Option<super::board::Change> {
    let now = now_ms();
    match task {
        Some(t) if t.status == TaskStatus::Todo => {
            let tid = t.id;
            let me = role.role_ref();
            let choice = decision.choice.clone();
            let reason = decision.reason.clone();
            state
                .teams
                .boards
                .mutate(&team.project, |b| {
                    let mut c = b.assign(tid, id, &me, now)?;
                    b.set_model(tid, choice, &reason, now);
                    if let Some(t) = begin.and_then(|x| b.begin(tid, id, x, now)) {
                        c.task = t;
                    }
                    Ok::<_, super::board::BoardError>(c)
                })
                .ok()
        }
        Some(t) if t.status.held() => {
            // It goes on with the task it holds. A new session of the role
            // takes it over, unless its previous one no longer holds it;
            // and it runs on what this start chose, not on what it had.
            let tid = t.id;
            let from = t.claimed_by.clone().unwrap_or_default();
            let choice = decision.choice.clone();
            let went = state.teams.boards.mutate(&team.project, |b| {
                b.rehold(tid, &from, id, now)?;
                b.set_model(tid, choice, &decision.reason, now);
                Ok::<_, super::board::BoardError>(b.get(tid).cloned())
            });
            match went {
                Ok(Some(t)) => super::delegation::publish_task(state, &team.id, &t),
                Ok(None) => {}
                Err(e) => tracing::info!(
                    task = tid,
                    error = %e,
                    "a role's session does not hold its task any more"
                ),
            }
            None
        }
        _ => None,
    }
}

/// Why a task went back to the board: the session it was claimed for did not
/// start.
pub(crate) const DID_NOT_START: &str = "its session did not start";

/// `session` did not start: the task claimed for it (`assigned`) goes back to
/// the board, and with a `new` one what it took over from the role's last. What
/// the role's own conversation held before stays its own: the next start goes on
/// with it.
pub(crate) fn give_back(
    state: &AppState,
    team: &Team,
    session: &str,
    assigned: Option<&super::board::Change>,
    new: bool,
    why: &str,
) {
    let now = now_ms();
    let _ = state.teams.boards.mutate(&team.project, |b| {
        Ok::<_, super::board::BoardError>(match assigned {
            _ if new => b.release(session, why, now),
            Some(c) => b.release_one(c.task.id, session, why, now),
            None => Vec::new(),
        })
    });
}

/// How long after `stop` its role is started again: each try is a Claude Code
/// start, and what stopped the last one may still be so.
pub(crate) fn retry_ms(stop: &StoppedAtStart) -> i64 {
    match stop.by_itself {
        true => RETRY_AFTER_MS,
        false => PLUGIN_RETRY_MS,
    }
}

/// A role's last error once Mother Claude stopped its session as it
/// started, for `why` ([`StoppedAtStart`]).
pub fn plugin_missing(why: &str) -> String {
    format!(
        "Its session stopped as it started: {why}. Mother Claude tries again in {} min, or when \
         you start the role.",
        PLUGIN_RETRY_MS / 60_000
    )
}

/// How long a stop waits for a role's start, or a session's take of it,
/// to end: the session it stops is then the one that start left.
const STARTING_WAIT: Duration = Duration::from_secs(90);

/// Stop a role's owned session (between turns or not: the user asked). A
/// foreign session is never stopped: it is released from the role instead.
/// A start or a take under way ends first, so the session it brings up is
/// the one stopped, never left running behind the stop. It runs to its end
/// when the caller goes away ([`to_the_end`]).
pub async fn stop_role(state: &AppState, team_id: &str, role_id: &str, why: &str) {
    let st = state.clone();
    let (team_id, role_id, why) = (team_id.to_string(), role_id.to_string(), why.to_string());
    to_the_end(async move {
        let deadline = std::time::Instant::now() + STARTING_WAIT;
        while st.teams.runtime(&team_id, &role_id).starting && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        stop_role_now(&st, &team_id, &role_id, &why).await
    })
    .await;
}

async fn stop_role_now(state: &AppState, team_id: &str, role_id: &str, why: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let slot = team.slot(role_id);
    let Some(sid) = slot.session_id.clone() else {
        return;
    };
    if slot.foreign {
        release_role(state, team_id, role_id).await;
        return;
    }
    if slot.remote.is_some() {
        // It runs on another computer: stopped there.
        crate::machines::work::roles::lead::stop(state, &team, role_id, why).await;
    } else {
        runner::stop(state, &sid, why).await;
    }
    let now = now_ms();
    state.teams.update(team_id, |t| {
        if let Some(s) = t.roles.get_mut(role_id) {
            s.stopped_at = Some(now);
            s.wanted = false;
            s.rests = false;
        }
    });
    state.teams.with_runtime(team_id, role_id, |r| {
        r.idle_since = None;
        r.waiting = None;
    });
    super::delegation::publish_team(state, team_id).await;
}

/// A foreign session gives a role back: its tasks return to the board.
pub async fn release_role(state: &AppState, team_id: &str, role_id: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let Some(sid) = team.slot(role_id).session_id else {
        return;
    };
    let changes = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            Ok::<_, super::board::BoardError>(b.release(
                &sid,
                "its session left the role",
                now_ms(),
            ))
        })
        .unwrap_or_default();
    state.teams.update(team_id, |t| {
        if let Some(s) = t.roles.get_mut(role_id) {
            if let Some(old) = s.session_id.take() {
                s.previous.push(old);
            }
            s.foreign = false;
            s.stopped_at = Some(now_ms());
        }
    });
    for c in changes {
        super::delegation::on_change(state, team_id, c).await;
    }
    super::delegation::publish_team(state, team_id).await;
}

/// Hand a role's next task to its idle session: claimed for it, the packet
/// sent as a message.
/// The `--max-budget-usd` of a role session, when its account pays per token
/// (the scheduler decides, with your billing overrides): the role's own
/// budget in its template, else the scheduler's cap for role sessions ($5
/// unless you changed or switched it off on the Capacity page).
pub fn session_budget(state: &AppState, team: &Team, role: &RoleDef) -> Option<f64> {
    budget_with(state, team, role, team.account_of(&role.id))
}

/// [`session_budget`] of the role whose session `session` is, under `account`,
/// which it is switched to. None for a session that is no role's here.
pub fn budget_under(state: &AppState, session: &str, account: &str) -> Option<f64> {
    let (team, role) = state.teams.owned_role(session)?;
    budget_with(state, &team, team.role(&role)?, account)
}

fn budget_with(state: &AppState, team: &Team, role: &RoleDef, account: &str) -> Option<f64> {
    let project = team.project_of(&role.id);
    if !super::budget::pays_per_token(state, Some(account), &project) {
        return None;
    }
    role.budget_usd
        .or_else(|| super::budget::session_cap_usd(state, &project, &role.id))
}

/// The routing policy's fallbacks for `choice`, without the chosen model
/// itself: Claude Code refuses to start when a fallback is its main model.
pub fn fallback_models(state: &AppState, choice: &ModelChoice) -> Option<String> {
    let list = router::fallback_for(state, choice)?;
    let kept: Vec<&str> = list
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case(choice.model.trim()))
        .collect();
    (!kept.is_empty()).then(|| kept.join(","))
}

/// A task was handed to a role session: the scheduler then watches its
/// budget while it runs (`metrics::task_started`, the outcome's task id).
fn task_started(state: &AppState, team: &Team, role: &RoleDef, session: &str, task: u64) {
    super::metrics::task_started(
        state,
        &super::delegation::outcome_id(&team.project, task),
        &team.project_of(&role.id),
        Some(&role.id),
        session,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::model::Assistant;
    use crate::orchestration::teams::{label_of, Starter};
    use std::collections::BTreeMap;

    fn team() -> Team {
        let template = super::super::templates::builtins().remove(0);
        Team {
            id: "tm_0123456789ab".into(),
            project: "/w/app".into(),
            label: label_of("/w/app"),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: BTreeMap::new(),
            folders: BTreeMap::new(),
            created_at: 1,
            stopped: false,
            starter: Starter {
                desktop: true,
                may_dangerous: false,
                label: "desktop".into(),
            },
            roles: BTreeMap::new(),
            brief: Some("Add a login page.".into()),
            brief_goal: None,
            gate_sha256: None,
            check_machines: Default::default(),
            role_requests: Vec::new(),
            team_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
            led_by: None,
            sources: Vec::new(),
            allowed_tools: Vec::new(),
            spread: false,
            quick: false,
            unasked: false,
            extra: BTreeMap::new(),
        }
    }

    fn task() -> Task {
        Task {
            id: 12,
            title: "Login form".into(),
            goal: "A form that signs the user in".into(),
            acceptance: vec!["Shows errors".into()],
            files: vec!["src/app/login.ts".into()],
            constraints: vec!["No new dependencies".into()],
            priority: 1,
            class: Some("implement".into()),
            ..Default::default()
        }
    }

    fn test_state() -> AppState {
        crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-launcher-no-home")),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        )
    }

    #[tokio::test]
    async fn reminders_count_from_the_first_look_after_a_start_whatever_the_setting() {
        use super::super::needs::{Need, NeedKind};
        const MIN: i64 = 60_000;
        let st = test_state();
        let mut never = st.scheduler.limits();
        never.needs_reminder_minutes = 0;
        st.scheduler.set_limits(never);
        // Off at the start: the loop looks all the same, and sends nothing.
        assert!(remind_needs(&st, 0).await.is_empty());
        // Turned on later, a need that came due since that look is reminded
        // of: only what waited before it is let go.
        let plan = Need {
            kind: NeedKind::Plan,
            since: Some(MIN),
            title: "Login".into(),
            detail: "It waits.".into(),
            goal: Some(1),
            task: None,
            role: None,
            request: None,
            machine: None,
            machine_name: None,
            waits_for: None,
        };
        let due = st
            .teams
            .reminders(|r| r.due("t", std::slice::from_ref(&plan), 60, 90 * MIN).len());
        assert_eq!(due, 1);
    }

    /// Between its stop and its resume (another account, other settings) a
    /// role's session is left alone: the loop neither starts it nor counts it
    /// as stopped, nobody starts the role, and what is written to it is no
    /// message that wakes it.
    #[tokio::test]
    async fn a_role_whose_session_restarts_is_left_alone() {
        let st = test_state();
        // (No session starts here, whatever goes wrong.)
        st.mcp.set_enabled(false).unwrap();
        let session = "95e86453-08f9-4aa3-a712-2ee56e52b891";
        let mut t = team();
        let slot = RoleSlot {
            session_id: Some(session.into()),
            wanted: true,
            ..Default::default()
        };
        t.roles.insert("lead".into(), slot.clone());
        st.teams.insert(t.clone());
        assert!(st.control.switches.begin_restart(session).is_ok());

        tick(&st).await;
        let role = |t: &Team| t.slot("lead");
        assert_eq!(role(&st.teams.get(&t.id).unwrap()), slot);
        assert!(st.teams.runtime(&t.id, "lead").waiting.is_none());
        let refused = start_role(&st, &t.id, "lead", None, &[]).await;
        let why = owned::session_restarting().message;
        assert_eq!(refused, Err(StartError::Refused(why)));
        let caller = Caller {
            may_dangerous: true,
            desktop: true,
        };
        let said = || wake::Said::new("Go on.", &[]);
        let went = wake::go_on(&st, caller, session, said).await;
        assert!(went.is_ok_and(|w| w.is_none()));
    }

    #[test]
    fn a_role_that_starts_without_prompts_takes_nothing_from_a_sender_without_the_right() {
        use super::super::delegation::wanted_for_messages;
        use super::super::thread::{Message, USER};
        let st = test_state();
        let mut t = team();
        let at = t
            .template
            .roles
            .iter()
            .position(|r| r.id == "backend")
            .unwrap();
        let asking = t.template.roles[at].clone();
        t.template.roles[at].permission_mode = Some("bypassPermissions".into());
        let unprompted = t.template.roles[at].clone();
        let post = |text: &str, restricted: bool| {
            drop(st.teams.threads.post(
                &t.id,
                Message {
                    at: 1,
                    from: USER.into(),
                    to: "backend".into(),
                    text: text.into(),
                    waiting: vec!["backend".into()],
                    restricted,
                    ..Default::default()
                },
            ));
        };
        let told = |text: &str| {
            format!("[Mother Claude · message] From your user, in the team's thread:\n\n{text}")
        };
        // What a phone without the dangerous right wrote starts no session
        // that would run it unasked…
        post("From a phone.", true);
        assert!(!wanted_for_messages(&st, &t, &unprompted));
        assert!(wanted_for_messages(&st, &t, &asking));
        // …and is not in the first message of one the desktop's word starts.
        post("From the desk.", false);
        assert!(wanted_for_messages(&st, &t, &unprompted));
        let first = opening(&st, &t, &unprompted, "s-be", None, false, None);
        assert_eq!(first.text, told("From the desk."));
        assert_eq!(first.carried.reached().len(), 1);
        let left = st.teams.threads.messages(&t.id);
        assert!(left[0].waits_for("backend") && !left[1].waits_for("backend"));
        // The same role asking for approvals gets it with its next start.
        let first = opening(&st, &t, &asking, "s-be", None, false, None);
        assert_eq!(first.text, told("From a phone."));
        // Not started after all: it waits again.
        drop(first);
        assert_eq!(st.teams.threads.waiting_roles(&t.id), ["backend"]);
    }

    #[test]
    fn a_role_session_starts_with_the_task_it_really_holds() {
        use super::super::board::{Actor, BoardError, TaskDraft, TaskPatch};
        let st = test_state();
        let mut t = team();
        // Its conversation knows today's charter: nothing is said before
        // the task.
        t.roles.insert(
            "frontend".into(),
            RoleSlot {
                charter_rev: Some(super::super::charter::CHARTER_REV),
                ..Default::default()
            },
        );
        let fe = t.role("frontend").cloned().unwrap();
        let roles = t.roster();
        let decision = router::Decision {
            choice: ModelChoice::new("sonnet", None),
            reason: "test".into(),
        };
        let board = |f: &mut dyn FnMut(&mut super::super::board::Board)| {
            st.teams
                .boards
                .mutate(&t.project, |b| {
                    f(b);
                    Ok::<_, BoardError>(())
                })
                .unwrap()
        };
        let task = |id: u64| {
            st.teams
                .boards
                .read(&t.project, |b| b.get(id).cloned())
                .unwrap()
        };
        let write = |title: &str| {
            let mut id = 0;
            board(&mut |b| {
                id = b
                    .create(
                        TaskDraft {
                            title: title.into(),
                            goal: "Do it".into(),
                            role: Some("frontend".into()),
                            ..Default::default()
                        },
                        &Actor::System,
                        &roles,
                        1,
                    )
                    .unwrap()
                    .task
                    .id;
            });
            id
        };
        let first = |session: &str, copy: &Task| {
            opening(&st, &t, &fe, session, Some(copy), true, None).text
        };
        let on_board = |id: u64| {
            st.teams
                .boards
                .read(&t.project, |b| b.get(id).map(|x| packet(x, b)))
                .unwrap()
        };

        // A resumed conversation handed a new task: its packet, which it
        // never worked on.
        let new = write("Login form");
        let copy = task(new);
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-fe", &decision, None).is_some());
        assert_eq!(first("s-fe", &copy), on_board(new));

        // Its fork goes on with the task its last session held.
        let held = write("Logout");
        board(&mut |b| {
            b.assign(held, "s-fe", &fe.role_ref(), 2).unwrap();
        });
        let copy = task(held);
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-fork", &decision, None).is_none());
        assert_eq!(task(held).claimed_by.as_deref(), Some("s-fork"));
        assert_eq!(
            first("s-fork", &copy),
            format!(
                "[Mother Claude · resumed] You were working on this.\n\n{}",
                on_board(held)
            )
        );
        // The board says what it runs on now, also when the same
        // conversation is resumed with another effort.
        assert_eq!(task(held).model, Some(decision.choice.clone()));
        let harder = router::Decision {
            choice: ModelChoice::new("sonnet", Some("high")),
            reason: "chosen".into(),
        };
        let copy = task(held);
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-fork", &harder, None).is_none());
        let now = task(held);
        assert_eq!(now.model, Some(harder.choice));
        assert_eq!(now.model_reason.as_deref(), Some("chosen"));
        assert_eq!(now.claimed_by.as_deref(), Some("s-fork"));

        // Read before the lead gave it to another role, whose session took
        // it: it stays there, and the session starts without it.
        let moved = write("Sign-up");
        board(&mut |b| {
            b.assign(moved, "s-old", &fe.role_ref(), 3).unwrap();
        });
        let copy = task(moved);
        board(&mut |b| {
            b.update(
                moved,
                TaskPatch {
                    role: Some("backend".into()),
                    ..Default::default()
                },
                &Actor::User("desktop".into()),
                &roles,
                4,
            )
            .unwrap();
            let be = t.role("backend").unwrap().role_ref();
            b.assign(moved, "s-be", &be, 5).unwrap();
        });
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-new", &decision, None).is_none());
        assert_eq!(task(moved).claimed_by.as_deref(), Some("s-be"));
        assert_eq!(task(moved).model, None, "it is another role's");
        assert_eq!(first("s-new", &copy), "");

        // Read while it was to do, cancelled before the claim: nothing.
        let gone = write("Reset link");
        let copy = task(gone);
        board(&mut |b| {
            b.update(
                gone,
                TaskPatch {
                    status: Some(TaskStatus::Cancelled),
                    ..Default::default()
                },
                &Actor::User("desktop".into()),
                &roles,
                6,
            )
            .unwrap();
        });
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-new", &decision, None).is_none());
        assert_eq!(first("s-new", &copy), "");
    }

    #[test]
    fn a_role_sessions_budget_and_fallback_come_from_the_scheduler() {
        use super::super::limits::Billing;
        let st = test_state();
        let t = team();
        let mut frontend = t.role("frontend").unwrap().clone();
        frontend.budget_usd = None;
        // A plan account: no cap.
        let mut limits = st.scheduler.limits();
        limits.billing.insert(t.account.clone(), Billing::Plan);
        st.scheduler.set_limits(limits.clone());
        assert_eq!(session_budget(&st, &t, &frontend), None);
        // Per token: the scheduler's cap for role sessions…
        limits.billing.insert(t.account.clone(), Billing::PerToken);
        st.scheduler.set_limits(limits.clone());
        assert_eq!(
            session_budget(&st, &t, &frontend),
            Some(super::super::limits::DEFAULT_SESSION_USD)
        );
        // …or the role's own, from its template, which wins.
        let mut own = frontend.clone();
        own.budget_usd = Some(2.5);
        assert_eq!(session_budget(&st, &t, &own), Some(2.5));
        // Switched off on the Capacity page: only a template's own budget.
        limits.budgets.session_usd = None;
        st.scheduler.set_limits(limits);
        assert_eq!(session_budget(&st, &t, &frontend), None);
        assert_eq!(session_budget(&st, &t, &own), Some(2.5));
        // The routing policy's fallback for the family goes to the argv.
        let choice = ModelChoice::new("opus", Some("high"));
        let mut opts = role_options(
            &t,
            &frontend,
            &choice,
            "/w/app".into(),
            None,
            Some("11111111-2222-3333-4444-555555555555".into()),
            None,
            None,
            String::new(),
            None,
        );
        opts.fallback_model = router::fallback_for(&st, &choice);
        let a = crate::claude::control::headless_args(
            "11111111-2222-3333-4444-555555555555",
            &opts,
            "default",
        );
        let pos = a.iter().position(|x| x == "--fallback-model").unwrap();
        assert_eq!(a[pos + 1], "sonnet");
        assert!(!a.iter().any(|x| x == "--max-budget-usd"));
        // Sonnet has no fallback in the default policy: no flag.
        let sonnet = ModelChoice::new("sonnet", None);
        assert_eq!(router::fallback_for(&st, &sonnet), None);
        // The chosen model never falls back to itself (Claude Code refuses).
        let mut policy = st.scheduler.policy();
        policy
            .fallbacks
            .insert("opus".into(), "claude-opus-5-5,sonnet".into());
        st.scheduler.set_policy(Some(policy));
        let exact = ModelChoice::new("claude-opus-5-5", Some("high"));
        assert_eq!(fallback_models(&st, &exact).as_deref(), Some("sonnet"));
        assert_eq!(
            fallback_models(&st, &choice).as_deref(),
            Some("claude-opus-5-5,sonnet")
        );
    }

    #[test]
    fn a_task_climbs_the_ladder_with_the_gates_it_failed() {
        use super::super::board::{Actor, Board, Outcome, TaskDraft, TaskPatch, TaskReport};
        let st = test_state();
        let t = team();
        let frontend = t.role("frontend").unwrap().clone();
        let me = frontend.role_ref();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let worker = Actor::Session {
            session: "s-fe".into(),
            role: "frontend".into(),
            lead: false,
        };
        // A task of no class: no class's level ever moves, so only its own
        // failed gates can raise it.
        let mut b = Board::new(&t.project);
        b.create(
            TaskDraft {
                title: "Login".into(),
                role: Some("frontend".into()),
                ..Default::default()
            },
            &lead,
            &t.roster(),
            1,
        )
        .unwrap();
        let base = choose(&st, &t, &frontend, b.get(1));
        assert_eq!(base.reason, "the role's default");
        // A round sent back from review, recorded as the board's change
        // handler records it: a failed gate.
        let send_back = |b: &mut Board, at: i64| {
            b.assign(1, "s-fe", &me, at).unwrap();
            b.finish(
                1,
                TaskReport {
                    summary: "Done".into(),
                    ..Default::default()
                },
                Outcome::Done,
                true,
                &worker,
                at + 1,
            )
            .unwrap();
            let c = b
                .update(
                    1,
                    TaskPatch {
                        status: Some(TaskStatus::Todo),
                        ..Default::default()
                    },
                    &lead,
                    &t.roster(),
                    at + 2,
                )
                .unwrap();
            super::super::delegation::record(&st, &t, &c);
        };
        send_back(&mut b, 10);
        // One failed gate is no step yet (the policy's gatesPerStep is 2).
        assert_eq!(choose(&st, &t, &frontend, b.get(1)).choice, base.choice);
        send_back(&mut b, 20);
        let up = choose(&st, &t, &frontend, b.get(1));
        assert_ne!(up.choice, base.choice);
        assert!(
            up.reason.starts_with("escalated 1 step from"),
            "{}",
            up.reason
        );
        // Its own escalations count as well: the higher of the two, never
        // their sum.
        let mut task = b.get(1).unwrap().clone();
        task.escalations = 1;
        assert_eq!(choose(&st, &t, &frontend, Some(&task)).choice, up.choice);
        task.escalations = 2;
        let two = choose(&st, &t, &frontend, Some(&task));
        assert!(
            two.reason.starts_with("escalated 2 steps from"),
            "{}",
            two.reason
        );
        // Another task of the team earned nothing.
        task.id = 2;
        task.escalations = 0;
        assert_eq!(choose(&st, &t, &frontend, Some(&task)).choice, base.choice);
    }

    /// Beside a model the user chose, the policy's effort is the nearest one
    /// that model takes.
    #[test]
    fn an_effort_is_the_nearest_its_model_takes() {
        let of = |takes: &[&str], wanted: Option<&str>| {
            let takes: Vec<String> = takes.iter().map(|e| e.to_string()).collect();
            nearest(&takes, wanted)
        };
        let three = ["high", "low", "medium"];
        assert_eq!(of(&three, Some("medium")).as_deref(), Some("medium"));
        assert_eq!(of(&three, Some("max")).as_deref(), Some("high"));
        assert_eq!(of(&["high", "max"], Some("low")).as_deref(), Some("high"));
        assert_eq!(of(&[], Some("high")), None, "a model without effort levels");
        assert_eq!(of(&three, None), None);
    }

    /// … by its id, and by the name that always means the newest of its kind.
    #[tokio::test]
    async fn beside_a_model_you_chose_the_effort_is_one_it_takes() {
        let st = test_state();
        let answer = json!({ "models": [
            { "value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6",
              "supportedEffortLevels": ["low", "medium"] },
            { "value": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5" }
        ]});
        crate::claude::model_list::learn(&st, "default", &answer).await;
        assert!(st.model_list.known("default").is_some());
        let with = |model: &str| {
            let role = RoleDef {
                id: "dev".into(),
                model: Some(model.into()),
                ..Default::default()
            };
            let yours = RoleChoice {
                model: role.model.clone(),
                effort: None,
            };
            let at = ("/w/app", "default");
            let (d, _) = would_choose(&st, &role, Some(yours), at, Some(TaskClass::Review), false);
            d.choice
        };
        // (The policy's effort for a review is high.)
        assert_eq!(with("opus"), ModelChoice::new("opus", Some("medium")));
        for haiku in ["haiku", "claude-haiku-4-5-20251001"] {
            assert_eq!(with(haiku), ModelChoice::new(haiku, None));
        }
    }

    #[test]
    fn a_role_runs_under_its_own_account_else_the_teams() {
        use super::super::limits::Billing;
        use super::super::teams::RoleOverride;
        let st = test_state();
        let tmp = tempfile::tempdir().unwrap();
        let work = st
            .accounts
            .add_directory("Work", &tmp.path().join("work"), None)
            .unwrap();
        let mut t = team();
        t.overrides.insert(
            "frontend".into(),
            RoleOverride {
                account: Some(work.id.clone()),
                ..Default::default()
            },
        );
        let frontend = t.role("frontend").unwrap().clone();
        let backend = t.role("backend").unwrap().clone();
        // Admitted, launched and budgeted as its account.
        let decision = router::Decision {
            choice: ModelChoice::new("sonnet", None),
            reason: String::new(),
        };
        let asked = |role: &RoleDef| request(&t, role, &decision, None).account;
        assert_eq!(asked(&frontend), Some(work.id.clone()));
        assert_eq!(asked(&backend).as_deref(), Some("default"));
        let opts = |role: &RoleDef| {
            role_options(
                &t,
                role,
                &decision.choice,
                "/w/app".into(),
                None,
                Some("11111111-2222-3333-4444-555555555555".into()),
                None,
                None,
                String::new(),
                None,
            )
            .account
        };
        assert_eq!(opts(&frontend), Some(work.id.clone()));
        assert_eq!(opts(&backend).as_deref(), Some("default"));
        let mut limits = st.scheduler.limits();
        limits.billing.insert("default".into(), Billing::Plan);
        limits.billing.insert(work.id.clone(), Billing::PerToken);
        st.scheduler.set_limits(limits);
        assert!(session_budget(&st, &t, &frontend).is_some());
        assert_eq!(session_budget(&st, &t, &backend), None);
    }

    #[test]
    fn a_role_session_gets_its_name_definitions_charter_settings_and_worktree() {
        let t = team();
        let frontend = t.role("frontend").unwrap().clone();
        let opts = role_options(
            &t,
            &frontend,
            &ModelChoice::new("sonnet", Some("medium")),
            "/w/app".into(),
            None,
            Some("11111111-2222-3333-4444-555555555555".into()),
            Some("frontend".into()),
            Some(PathBuf::from("/data/teams/tm/agents.json")),
            packet(&task(), &Board::new("/w/app")),
            Some(5.0),
        );
        let a = crate::claude::control::headless_args(
            "11111111-2222-3333-4444-555555555555",
            &opts,
            "acceptEdits",
        );
        let s = a.join(" ");
        assert!(s.contains("--permission-mode acceptEdits"));
        assert!(s.contains("--model sonnet --effort medium"));
        let pos = |flag: &str| a.iter().position(|x| x == flag).unwrap();
        assert_eq!(a[pos("-n") + 1], "app/frontend");
        assert_eq!(a[pos("--agents") + 1], "/data/teams/tm/agents.json");
        // The settings, whole: its worktree starts at the team's code, not
        // at the remote's default branch.
        assert_eq!(
            a[pos("--settings") + 1],
            r#"{"crossSessionInbound":"accept","worktree":{"baseRef":"head"}}"#
        );
        assert_eq!(a[pos("-w") + 1], "frontend");
        assert_eq!(a[pos("--max-budget-usd") + 1], "5.00");
        assert!(a[pos("--append-system-prompt") + 1].starts_with("# Team role: Frontend"));
        assert!(
            !s.contains("--agent "),
            "--agent replaces the system prompt: never used"
        );
        assert!(!s.contains("--disallowed-tools"));
        assert!(!s.contains("--allow-dangerously-skip-permissions"));
        // The team tools by exact name, one comma-joined value.
        let allowed = &a[pos("--allowedTools") + 1];
        assert!(allowed.starts_with("mcp__plugin_mother-claude_mc__task_create,"));
        assert_eq!(allowed.split(',').count(), 17);
        assert!(!allowed
            .split(',')
            .any(|t| t == "mcp__plugin_mother-claude_mc"));
        assert!(opts.guard_hooks);
        assert!(opts.team_tools, "stopped if its plugin does not load");
        // The packet goes over stdin, never argv.
        assert!(!s.contains("Login form"));
        // A read-only role cannot use the write tools; no worktree, no
        // budget on a plan account.
        let scout = t.role("scout").unwrap().clone();
        let opts = role_options(
            &t,
            &scout,
            &ModelChoice::new("haiku", Some("low")),
            "/w/app".into(),
            Some(("old".into(), true)),
            Some("new".into()),
            None,
            None,
            String::new(),
            None,
        );
        let a = crate::claude::control::headless_args("new", &opts, "plan").join(" ");
        assert!(a.contains("--disallowed-tools Edit,Write,MultiEdit,NotebookEdit"));
        assert!(a.contains("--resume old --fork-session --session-id new"));
        assert!(!a.contains(" -w "));
        assert!(!a.contains("--max-budget-usd"));
        assert!(!a.contains("--agents"));
    }

    #[test]
    fn charters_tell_each_role_how_the_team_works() {
        let t = team();
        let lead = charter(&t, t.role("lead").unwrap());
        assert!(lead.contains("You lead:"));
        assert!(lead.contains("task_create"));
        assert!(lead.contains("Frontend (\"frontend\")"));
        assert!(lead.contains("team_send (to: its id, or \"all\" for every role)"));
        // Its tasks go to the reviewer, then to the lead, who runs the gate
        // and merges.
        assert!(lead.contains(
            "\"reviewer\" by \"reviewer\" (class implement, test, fix, other), then \"lead\" by \
             you"
        ));
        assert!(lead.contains(
            "Once a task is done, run the gate (`npm test`) on it and merge it into main."
        ));
        assert!(lead.contains("[Mother Claude · board]"));
        let fe = charter(&t, t.role("frontend").unwrap());
        assert!(fe.contains("Lead (\"lead\", the lead)"));
        assert!(fe.contains("team_send (to: its id, or \"lead\")"));
        assert!(fe.contains("Their sessions are named \"app/<id>\"."));
        assert!(fe.contains("You may change only src/app/**"));
        // Joined with the system's separator.
        assert!(fe.replace('\\', "/").contains(".claude/worktrees/frontend"));
        assert!(fe.contains("branch worktree-frontend"));
        assert!(fe.contains("already claimed for you"));
        // Its task_create proposes; the lead's writes the packets.
        assert!(fe.contains("you propose with task_create, never do on the side"));
        assert!(!fe.contains("You lead:"));
        let scout = charter(&t, t.role("scout").unwrap());
        assert!(scout.contains("You change no files"));
        // The template's flow: the whole of it to the lead, each worker's
        // own steps to the worker.
        assert!(lead.contains(
            "- How work usually moves on: scout → frontend (what the code already does); scout → \
             backend (what the code already does).\n"
        ));
        assert!(scout.contains(
            "- Your finished work usually goes on to Frontend \"app/frontend\" (what the code \
             already does), Backend & API \"app/backend\" (what the code already does)"
        ));
        assert!(!scout.contains("Your work usually builds on"));
        assert!(fe.contains("- Your work usually builds on what Scout \"app/scout\" finished."));
        assert!(!fe.contains("goes on to"));
        let mut no_flow = t.clone();
        no_flow.template.flow.clear();
        let quiet_lead = charter(&no_flow, no_flow.role("lead").unwrap());
        assert!(!quiet_lead.contains("moves on"));
        let p = packet(&task(), &Board::new("/w/app"));
        assert!(p.starts_with("[Mother Claude · assignment] Task 12: Login form"));
        assert!(
            p.contains("\nAcceptance criteria:\n1. Shows errors\n"),
            "{p}"
        );
        assert!(p.contains(
            "This packet is the approved plan for this task. Priority P1, class implement"
        ));
        assert!(lead_opening(None, &[]).is_none());
        assert_eq!(
            lead_opening(None, &["[Mother Claude · board] x".into()]).as_deref(),
            Some("[Mother Claude · board] x")
        );
        assert_eq!(
            lead_opening(Some("goals".into()), &["notice".into()]).as_deref(),
            Some("goals\n\nnotice")
        );
    }

    fn goal(id: u64, title: &str, brief: &str, status: GoalStatus, by: &str) -> Goal {
        Goal {
            id,
            title: title.into(),
            brief: brief.into(),
            status,
            plan_ref: None,
            report: None,
            asked_at: None,
            base: None,
            created_by: by.into(),
            created_at: 1,
            updated_at: 1,
            ended_at: None,
            history: Vec::new(),
            review: None,
            finish: None,
            questions: Vec::new(),
            suggestions: Vec::new(),
            packages: Vec::new(),
            after: Vec::new(),
            plan_rev: None,
            from: None,
            for_user: false,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn the_lead_hears_of_each_goal_whole_and_what_to_do_with_it() {
        let mut t = team();
        // A team whose lead goes ahead (the built-ins ask the user).
        t.template.approvals.plan = super::super::templates::Approver::Lead;
        t.brief = Some("Add a login page.\n\nWith a reset link.".into());
        t.brief_goal = Some(1);
        let brief = goal(
            1,
            "Add a login page.",
            "Add a login page.\n\nWith a reset link.",
            GoalStatus::Planning,
            "user (desktop)",
        );
        assert!(goals_text(&t, &[], &Default::default(), Told::TeamStart).is_none());
        // At the team's start: the brief whole, then what to do with it.
        assert_eq!(
            goals_text(
                &t,
                std::slice::from_ref(&brief),
                &Default::default(),
                Told::TeamStart
            )
            .unwrap(),
            "[Mother Claude · team started] The user's brief for this team, goal 1 on the \
             board:\n\nAdd a login page.\n\nWith a reset link.\n\nPlan the work, write its \
             task packets with task_create (each with goalId 1), and follow them on the board. \
             Its tasks wait until the goal is active: set it active once the packets are written \
             (team_goal {\"id\": 1, \"status\": \"active\"}); once its tasks are done, close it \
             with what came of it (team_goal {\"id\": 1, \"status\": \"done\", \"report\": \
             \"…\"})."
        );
        // A team whose plans the user approves: the lead asks for it.
        let mut asks = t.clone();
        asks.template.approvals.plan = super::super::templates::Approver::User;
        assert!(goals_text(
            &asks,
            std::slice::from_ref(&brief),
            &Default::default(),
            Told::TeamStart
        )
        .unwrap()
        .ends_with(
            "and follow them on the board. Its tasks wait until your user approves its \
                     plan: ask for that once the packets are written (team_goal {\"id\": 1, \
                     \"status\": \"active\"}), and your user approves it or sends it back with \
                     a note; once its tasks are done, close it with what came of it (team_goal \
                     {\"id\": 1, \"status\": \"done\", \"report\": \"…\"})."
        ));
        // One the user added while it ran: its brief only when it says more
        // than its title.
        let added = goal(
            2,
            "Dark mode",
            "Dark mode",
            GoalStatus::Active,
            "user (Pixel)",
        );
        let text = goals_text(
            &t,
            std::slice::from_ref(&added),
            &Default::default(),
            Told::Since,
        )
        .unwrap();
        assert!(text.starts_with(
            "[Mother Claude · goal] The user added goal 2 to the board: Dark mode\n\nWrite the \
             task packets it still needs with task_create (each with goalId 2)"
        ));
        // Every open goal, to a conversation new to the team.
        let own = goal(
            3,
            "Speed up the build",
            "Under a minute.",
            GoalStatus::Planning,
            "lead (lead)",
        );
        let all = [brief.clone(), added, own.clone()];
        let text = goals_text(&t, &all, &Default::default(), Told::NewConversation).unwrap();
        assert!(text.starts_with(
            "[Mother Claude · goals] This conversation is new to the team: the board has its \
             work so far (task_list), and these are the goals it works toward.\n\n"
        ));
        assert!(text.contains(
            "\n\nGoal 1 (planning), the user's brief for this team: Add a login page.\n\nAdd a \
             login page.\n\nWith a reset link.\n\n"
        ));
        assert!(text.contains("\n\nGoal 2 (active): Dark mode\n\nGoal 3 (planning): Speed up"));
        assert!(text.ends_with(
            "A goal's tasks wait for its plan: once its packets are written, set the goal active \
             (team_goal {\"id\": …, \"status\": \"active\"}); for each goal, once its tasks are \
             done, close it with what came of it (team_goal {\"id\": …, \"status\": \"done\", \
             \"report\": \"…\"})."
        ));
        // While it runs: one nobody told it of is not the user's own.
        assert!(goals_text(&t, &[own], &Default::default(), Told::Since)
            .unwrap()
            .starts_with(
                "[Mother Claude · goal] Goal 3 is on the board (planning): Speed up the build\n\n\
             Under a minute."
            ));
        // The brief of a team from before goals, once it is one.
        assert!(goals_text(&t, &[brief], &Default::default(), Told::Since)
            .unwrap()
            .starts_with(
                "[Mother Claude · goal] The user's brief for this team is goal 1 on the board \
             (planning): Add a login page.\n\nAdd a login page.\n\nWith a reset link.\n\n"
            ));
        // Past the budget, goals are named: the first always goes whole.
        let long = "x".repeat(GOALS_TEXT_BYTES);
        let big: Vec<Goal> = (4..7)
            .map(|i| {
                goal(
                    i,
                    &format!("Big {i}"),
                    &long,
                    GoalStatus::Active,
                    "user (desk)",
                )
            })
            .collect();
        let text = goals_text(&t, &big, &Default::default(), Told::Since).unwrap();
        assert_eq!(text.matches(&long).count(), 1);
        assert!(text.contains(
            "Also on the board, too long to give here (team_goal {\"id\": …} reads one): goal 5 \
             (active): Big 5; goal 6 (active): Big 6."
        ));
        assert!(text.ends_with(
            "for each goal, once its tasks are done, close it with what came of it (team_goal \
             {\"id\": …, \"status\": \"done\", \"report\": \"…\"})."
        ));
    }

    #[test]
    fn a_review_packet_gives_the_work_and_its_verdicts_and_a_sent_back_one_the_findings() {
        use super::super::board::{
            Actor, Evidence, FindingDraft, Outcome, ReviewRule, TaskDraft, TaskReport, VerdictDraft,
        };
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                focus: "error handling".into(),
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        b.create(
            TaskDraft {
                title: "The API".into(),
                goal: "POST /login".into(),
                role: Some("backend".into()),
                ..Default::default()
            },
            &lead,
            &roles,
            1,
        )
        .unwrap();
        let be = t.role("backend").unwrap().role_ref();
        b.assign(1, "s-be", &be, 2).unwrap();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let report = || TaskReport {
            summary: "The API is in".into(),
            concerns: vec!["No rate limit yet".into()],
            evidence: vec![Evidence {
                cmd: "cargo test".into(),
                exit: Some(0),
                ..Default::default()
            }],
            ..Default::default()
        };
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 3)
            .unwrap();
        let child = b.open_review(1, &rule, 4)[0].task.id;
        assert_eq!(
            packet(b.get(child).unwrap(), &b),
            "[Mother Claude · review] Task 2: Review task 1: The API\n\nReview the work of task \
             1 (backend) at stage check: does it do what its packet asks, and is it right? It \
             looks at: error handling. Give your verdict with task_review.\n\nThe work: task 1, \
             The API (backend). Its report: «The API is in». With concerns: «No rate limit \
             yet». It ran 1 command as evidence (task_get shows it): its claim.\n\nDo not trust \
             the report: read the packet it was given (task_get {\"id\": 1}) and what changed \
             (task_diff {\"id\": 1}), then check the code itself — first whether it does what \
             its packet asks, then whether it is right.\n\nGive your verdict with task_review \
             {\"id\": 1, \"verdict\": \"approve\" or \"changes\", \"spec\": \"ok\", \"missing\" \
             or \"extra\", \"summary\": …, \"findings\": [{\"severity\": \"critical\", \
             \"important\" or \"minor\", \"file\": …, \"line\": …, \"text\": …}], \
             \"cannotVerify\": […]}. Approve only when it does what its packet asks and nothing \
             critical is left; changes needs a critical or important finding, or a spec that is \
             not ok. Your verdict ends this review: no task_done. Priority P2, class review."
        );
        // Sent back: its next packet carries what was found.
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        b.claim(child, &scout, &roles, 5).unwrap();
        let found = VerdictDraft {
            verdict: "changes".into(),
            spec: Some("missing".into()),
            summary: "Needs a limit".into(),
            findings: vec![
                FindingDraft {
                    severity: "important".into(),
                    file: Some("src/login.rs".into()),
                    line: Some(40),
                    text: "No rate limit on POST /login".into(),
                },
                FindingDraft {
                    severity: "minor".into(),
                    text: "A typo in the log line".into(),
                    ..Default::default()
                },
            ],
            cannot_verify: vec!["The load test".into()],
            ..Default::default()
        };
        b.review(child, found, &scout, &rule, 6).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains(
                "\nSent back from review by scout (stage check): «Needs a limit». Something its \
                 packet asks is missing.\n1. [important] src/login.rs:40 — No rate limit on POST \
                 /login\n2. [minor] A typo in the log line\nIt could not check: The load test.\n\
                 Fix what it found (a minor finding at your judgement), commit, run what covers \
                 the change, and finish again with task_done: its review goes on from that \
                 stage.\n\nThis packet is the approved plan for this task."
            ),
            "{p}"
        );
        // Sent back past its role's rounds, a new session hears that it
        // takes the task over.
        let mut over = b.get(1).unwrap().clone();
        if let Some(r) = over.review.as_mut() {
            (r.fresh, r.round) = (true, 3);
        }
        let p = packet(&over, &b);
        assert!(
            p.contains(
                "its review goes on from that stage.\n\nYou take this task over: your role's \
                 work on it was sent back from review 3 times, so it goes on in a new session — \
                 this one — and you own it now. What was done is in your \
                 checkout (task_diff {\"id\": 1} shows all of it; task_get has every verdict): \
                 keep what is right, redo what is not.\n\nThis packet is the approved plan"
            ),
            "{p}"
        );
        assert!(!packet(b.get(1).unwrap(), &b).contains("You take this task over"));
        // The next review reads what was said before.
        b.assign(1, "s-be", &be, 7).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 8)
            .unwrap();
        let again = b.open_review(1, &rule, 9)[0].task.id;
        let p = packet(b.get(again).unwrap(), &b);
        assert!(
            p.contains("at stage check, round 2: does it do what"),
            "{p}"
        );
        assert!(
            p.contains(
                "\n\nVerdicts on it so far:\n- changes at stage check (2 findings, 1 important); \
                 something it asks is missing, by scout: «Needs a limit»\n1. [important] \
                 src/login.rs:40 — No rate limit on POST /login\n"
            ),
            "{p}"
        );
        // Done, it no longer says it was sent back.
        let mut done = b.get(1).unwrap().clone();
        done.status = TaskStatus::Done;
        assert!(!packet(&done, &b).contains("Sent back"));
    }

    #[test]
    fn a_review_packet_says_what_mother_claude_read_the_work_changed() {
        use super::super::board::{Actor, Changed, Outcome, ReviewRule, TaskDraft, TaskReport};
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        b.create(
            TaskDraft {
                title: "The API".into(),
                goal: "POST /login".into(),
                role: Some("backend".into()),
                files: vec!["src/login.rs".into()],
                ..Default::default()
            },
            &lead,
            &roles,
            1,
        )
        .unwrap();
        let be = t.role("backend").unwrap().role_ref();
        b.assign(1, "s-be", &be, 2).unwrap();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let changed = Changed {
            files: 3,
            added: 40,
            removed: 12,
            names: vec![
                "Cargo.lock".into(),
                "src/login.rs".into(),
                "src/x.rs".into(),
            ],
            outside: vec!["Cargo.lock".into(), "src/x.rs".into()],
            outside_total: 2,
            ..Default::default()
        };
        let report = TaskReport {
            summary: "The API is in".into(),
            changed: Some(changed.clone()),
            ..Default::default()
        };
        b.finish_with(1, report, Outcome::Done, &rule, &backend, 3)
            .unwrap();
        assert_eq!(
            b.get(1).unwrap().result.as_ref().unwrap().changed.as_ref(),
            Some(&changed),
            "the board keeps Mother Claude's read"
        );
        let child = b.open_review(1, &rule, 4)[0].task.id;
        let p = packet(b.get(child).unwrap(), &b);
        assert!(
            p.contains(
                "Its report: «The API is in». Mother Claude read its change: 3 files, +40 −12. \
                 2 of them are outside the files its packet names: Cargo.lock, src/x.rs — check \
                 why they changed.\n"
            ),
            "{p}"
        );
        // One outside, many outside, none changed, some left uncommitted.
        let work = b.get(1).unwrap().clone();
        let line = |c: Changed, dirty: bool| {
            let mut w = work.clone();
            w.work.get_or_insert_with(Default::default).dirty = dirty;
            let r = TaskReport {
                changed: Some(c),
                ..Default::default()
            };
            changed_line(&w, &r).unwrap()
        };
        let one = Changed {
            files: 1,
            added: 2,
            removed: 0,
            outside: vec!["Cargo.lock".into()],
            outside_total: 1,
            ..Default::default()
        };
        assert_eq!(
            line(one, false),
            " Mother Claude read its change: 1 file, +2 −0. 1 of them is outside the files its \
             packet names: Cargo.lock — check why it changed."
        );
        let many = Changed {
            files: 30,
            outside: (0..20).map(|i| format!("f{i}.rs")).collect(),
            outside_total: 25,
            ..Default::default()
        };
        assert!(line(many, false).contains(
            "25 of them are outside the files its packet names: f0.rs, f1.rs, f2.rs, f3.rs, \
             f4.rs and 20 more — check why they changed."
        ));
        assert_eq!(
            line(Changed::default(), true),
            " Mother Claude read its change: no file changed since its work started (what its \
             role left uncommitted is not in it)."
        );
        assert_eq!(
            changed_line(&work, &TaskReport::default()),
            None,
            "nothing read, nothing said"
        );
    }

    #[test]
    fn a_packet_says_what_the_gate_printed_when_it_sent_the_task_back() {
        use super::super::board::{
            Actor, FindingDraft, GateEnd, GateRule, GateState, Outcome, ReviewRule, TaskDraft,
            TaskReport, VerdictDraft,
        };
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            gate: Some(GateRule::gate("npm test", &["backend"])),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        let draft = TaskDraft {
            title: "The API".into(),
            goal: "POST /login".into(),
            role: Some("backend".into()),
            ..Default::default()
        };
        b.create(draft, &lead, &roles, 1).unwrap();
        let be = t.role("backend").unwrap().role_ref();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let report = || TaskReport {
            summary: "The API is in".into(),
            ..Default::default()
        };
        b.assign(1, "s-be", &be, 2).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 3)
            .unwrap();
        let oid = "89abcdef0123456789abcdef0123456789abcdef";
        b.gate_started(1, 1, Some(oid.into()), 4).unwrap();
        let end = GateEnd {
            state: GateState::Failed,
            exit: Some(1),
            tail: "FAIL login.test.ts\n  x rejects a bad password".into(),
            ..Default::default()
        };
        b.gate_ended(1, 1, end, &rule, 5).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains(
                "\nSent back by the gate: Mother Claude ran `npm test` in your worktree at commit \
                 89abcdef0123, and it failed with exit code 1. Its output ends:\n```\nFAIL \
                 login.test.ts\n  x rejects a bad password\n```\nFix what fails, commit, and \
                 finish again with task_done: Mother Claude runs the gate again before anything \
                 else.\n\nThis packet is the approved plan for this task."
            ),
            "{p}"
        );
        assert!(!p.contains("Sent back from review"), "{p}");
        let mut quiet = b.get(1).unwrap().clone();
        if let Some(g) = quiet.gate.as_mut() {
            (g.tail, g.commit) = (String::new(), None);
        }
        assert!(
            packet(&quiet, &b).contains(
                "in your worktree, and it failed with exit code 1. It printed nothing.\nFix"
            ),
            "{}",
            packet(&quiet, &b)
        );
        // The next run passes: its review says so, and counts no claim.
        b.assign(1, "s-be", &be, 6).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 7)
            .unwrap();
        b.gate_started(1, 2, None, 8).unwrap();
        let passed = GateEnd {
            state: GateState::Passed,
            exit: Some(0),
            ..Default::default()
        };
        b.gate_ended(1, 2, passed, &rule, 9).unwrap();
        let child = b.open_review(1, &rule, 10)[0].task.id;
        let rp = packet(b.get(child).unwrap(), &b);
        assert!(
            rp.contains(
                "Mother Claude ran the gate on it (`npm test`): it passed. Give your verdict with \
                 task_review."
            ),
            "{rp}"
        );
        assert!(!rp.contains("as evidence"), "{rp}");
        // Sent back by its reviewer: the packet says the verdict.
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        b.claim(child, &scout, &roles, 11).unwrap();
        let found = VerdictDraft {
            verdict: "changes".into(),
            summary: "Needs a limit".into(),
            findings: vec![FindingDraft {
                severity: "important".into(),
                text: "No rate limit".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        b.review(child, found, &scout, &rule, 12).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains("\nSent back from review by scout (stage check): «Needs a limit»."),
            "{p}"
        );
        assert!(!p.contains("Sent back by the gate"), "{p}");
    }

    #[test]
    fn a_packet_carries_its_goal_and_what_it_builds_on() {
        use super::super::board::{Actor, GoalDraft, Outcome, TaskDraft, TaskPatch, TaskReport};
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let mut b = Board::new(&t.project);
        let brief = format!(
            "Users sign in with email and password. {}",
            "More. ".repeat(200)
        );
        b.create_goal(
            GoalDraft {
                title: "The login page".into(),
                brief,
                plan_ref: Some("docs/plans/login.md".into()),
                status: Some(GoalStatus::Active),
                after: Vec::new(),
                from: None,
            },
            &lead,
            &super::super::board::GoalRule::default(),
            1,
        )
        .unwrap();
        let draft = |title: &str, role: &str, on: Vec<u64>| TaskDraft {
            title: title.into(),
            goal: format!("{title}, done."),
            role: Some(role.into()),
            goal_id: Some(1),
            depends_on: on,
            ..Default::default()
        };
        b.create(draft("The API", "backend", vec![]), &lead, &roles, 3)
            .unwrap();
        b.assign(1, "s-be", &t.role("backend").unwrap().role_ref(), 4)
            .unwrap();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        b.finish(
            1,
            TaskReport {
                summary: format!("The API is in: POST /login. {}", "Detail. ".repeat(100)),
                branch: Some("worktree-backend".into()),
                ..Default::default()
            },
            Outcome::Done,
            true,
            &backend,
            5,
        )
        .unwrap();
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            &lead,
            &roles,
            6,
        )
        .unwrap();
        b.create(draft("The form", "frontend", vec![1]), &lead, &roles, 7)
            .unwrap();
        let p = packet(b.get(2).unwrap(), &b);
        assert!(
            p.starts_with(
                "[Mother Claude · assignment] Task 2: The form\n\nGoal: The form, done.\n"
            ),
            "{p}"
        );
        // The goal it is for, its brief in short.
        assert!(
            p.contains(
                "\nPart of goal 1 on the board: The login page (its plan: docs/plans/login.md).\n\
                 «Users sign in with email and password. More. More."
            ),
            "{p}"
        );
        let quoted = p.split('«').nth(1).unwrap().split('»').next().unwrap();
        assert!(quoted.ends_with('…') && quoted.chars().count() <= PACKET_BRIEF_MAX + 1);
        // (Where it is cut, it says what reads the whole.)
        assert!(
            p.contains("…» (task_get {\"id\": 2} has the whole)\n"),
            "{p}"
        );
        // What it builds on, each result in short with its branch.
        assert!(
            p.contains("\nIt builds on:\n- Task 1, The API (backend, done): «The API is in: POST /login. Detail."),
            "{p}"
        );
        assert!(
            p.contains("…» (task_get {\"id\": 1} has the whole) Branch: worktree-backend.\n"),
            "{p}"
        );
        assert!(
            p.ends_with(
                "\nThis packet is the approved plan for this task. Priority P2. It is claimed for \
                 you: report with task_update {\"id\": 2} and finish with task_done {\"id\": 2, \
                 \"summary\": …}."
            ),
            "{p}"
        );
        // A cold reading: its reader hears neither, and is told why.
        let alone = |on: bool| TaskPatch {
            packet_only: Some(on),
            ..Default::default()
        };
        b.update(2, alone(true), &lead, &roles, 8).unwrap();
        let p = packet(b.get(2).unwrap(), &b);
        for told in ["The login page", "Users sign in", "It builds on", "The API"] {
            assert!(!p.contains(told), "{told}: {p}");
        }
        assert!(p.contains("\nGoal: The form, done.\n"), "{p}");
        assert!(p.contains("\nYou get this packet and nothing else, on purpose"));
        let frontend = Actor::Session {
            session: "s-fe".into(),
            role: "frontend".into(),
            lead: false,
        };
        b.assign(2, "s-fe", &t.role("frontend").unwrap().role_ref(), 9)
            .unwrap();
        let own = b.update(2, alone(false), &frontend, &roles, 10);
        assert!(own.is_err(), "a packet is the lead's to change");
        b.update(2, alone(false), &lead, &roles, 11).unwrap();
        assert!(packet(b.get(2).unwrap(), &b).contains("The login page"));

        // A task of no goal that builds on nothing says neither.
        b.create(
            TaskDraft {
                title: "Alone".into(),
                role: Some("frontend".into()),
                ..Default::default()
            },
            &lead,
            &roles,
            8,
        )
        .unwrap();
        let alone = packet(b.get(3).unwrap(), &b);
        assert!(
            !alone.contains("Part of goal") && !alone.contains("builds on"),
            "{alone}"
        );
    }

    #[test]
    fn a_role_that_cannot_review_where_it_runs_takes_a_review_last_and_only_to_wait() {
        let t = team();
        let fe = t.role("frontend").cloned().unwrap();
        let work = Task {
            id: 1,
            role: Some("frontend".into()),
            priority: 2,
            ..Default::default()
        };
        let review = Task {
            id: 2,
            role: Some("frontend".into()),
            priority: 1,
            class: Some("review".into()),
            review_of: Some(9),
            ..Default::default()
        };
        let both = [work, review.clone()];
        let only = [review];
        let none = HashSet::new();
        let next = |tasks: &[Task], no_reviews: bool, alive: bool, handed: &HashSet<u64>| {
            let own = OwnReviews::None;
            next_task(tasks, &fe, own, false, no_reviews, alive, handed).map(|t| t.id)
        };
        // A role that reviews takes the most urgent first: the review.
        assert_eq!(next(&both, false, true, &none), Some(2));
        // One on a computer whose team tools do not review yet: every
        // other task first, …
        assert_eq!(next(&both, true, false, &none), Some(1));
        assert_eq!(next(&both, true, true, &none), Some(1));
        // … then the review, only while stopped: its start waits for that
        // computer's update, and its running session is never handed it.
        assert_eq!(next(&only, true, false, &none), Some(2));
        assert_eq!(next(&only, true, true, &none), None);
        // Another role took it in this pass.
        assert_eq!(next(&only, false, true, &HashSet::from([2])), None);
        // While a task of its own is in review and it waits for the verdict
        // it takes only reviews; while the gate runs in its worktree, nothing.
        let own = |tasks: &[Task], own: OwnReviews| {
            next_task(tasks, &fe, own, false, false, true, &none).map(|t| t.id)
        };
        assert_eq!(own(&both, OwnReviews::Waits), Some(2));
        let gated = next_task(&both, &fe, OwnReviews::None, true, false, true, &none);
        assert_eq!(gated.map(|t| t.id), None);
        // One that goes on meanwhile takes what came back first, then a
        // review others wait for, then a new task — none of those once
        // enough of its work is in review.
        let new = Task {
            priority: 0,
            ..both[0].clone()
        };
        let back = Task {
            id: 7,
            work: Some(super::super::board::Work {
                head: Some("c".repeat(40)),
                ..Default::default()
            }),
            priority: 3,
            ..both[0].clone()
        };
        let ahead = OwnReviews::Ahead { since: 0 };
        let all = [new.clone(), both[1].clone(), back.clone()];
        assert_eq!(own(&all, OwnReviews::None), Some(1), "the most urgent");
        assert_eq!(own(&all, ahead), Some(7));
        assert_eq!(own(&all[..2], ahead), Some(2));
        assert_eq!(own(&all[..1], ahead), Some(1));
        assert_eq!(own(&all, OwnReviews::Enough), Some(7));
        assert_eq!(own(&all[..1], OwnReviews::Enough), None);
        assert_eq!(own(&[new.clone(), back.clone()], OwnReviews::Waits), None);
        // One its lead wrote before it heard that a task names all it builds
        // on waits for the verdict, until the lead goes over it.
        let told = OwnReviews::Ahead { since: 50 };
        let mut early = Task {
            created_at: 40,
            ..new.clone()
        };
        assert_eq!(own(std::slice::from_ref(&early), told), None);
        assert_eq!(own(&[early.clone(), back.clone()], told), Some(7));
        early.history.push(super::super::board::HistoryEntry {
            at: 60,
            action: "depends".into(),
            ..Default::default()
        });
        assert_eq!(own(&[early], told), Some(1));
        // So does one the role proposed at the work that is in review: it
        // follows it, whatever it says. Not one of another role's.
        let at_work = |id: u64, role: &str| Task {
            id,
            role: Some(role.into()),
            status: TaskStatus::Review,
            ..Default::default()
        };
        let mine = at_work(3, "frontend");
        let theirs = at_work(4, "backend");
        let of = |parent: u64| Task {
            parent: Some(parent),
            ..new.clone()
        };
        assert_eq!(own(&[mine.clone(), of(3)], ahead), None);
        assert_eq!(own(&[theirs, of(4)], ahead), Some(1));
        let done = Task {
            status: TaskStatus::Done,
            ..mine
        };
        assert_eq!(own(&[done, of(3)], ahead), Some(1));
    }

    #[test]
    fn the_idle_stop_rule_waits_the_minutes_and_zero_never_stops() {
        let minute = 60_000;
        assert!(!idle_stop_due(0, 29 * minute, 30));
        assert!(idle_stop_due(0, 30 * minute, 30));
        assert!(idle_stop_due(5, 5 + 31 * minute, 30));
        assert!(!idle_stop_due(0, 1_000 * minute, 0), "0: never");
    }

    #[test]
    fn agent_definitions_carry_each_role() {
        let t = team();
        let a = agents_json(&t);
        assert_eq!(a["frontend"]["model"], "sonnet");
        assert_eq!(a["frontend"]["effort"], "medium");
        assert!(a["frontend"]["prompt"]
            .as_str()
            .unwrap()
            .contains("user interface"));
        assert_eq!(a["scout"]["disallowedTools"][0], "Edit");
        assert!(
            a["lead"].get("permissionMode").is_none(),
            "subagents inherit the mode"
        );
        assert_eq!(a.as_object().unwrap().len(), 5);
        // A subagent is Claude: a role of ChatGPT's is none.
        let mut t = t;
        let scout = t.template.roles.iter_mut().find(|r| r.id == "scout");
        scout.unwrap().give_to(Some(Assistant::ChatGpt));
        let a = agents_json(&t);
        assert!(a.get("scout").is_none());
        assert_eq!(a.as_object().unwrap().len(), 4);
        assert_eq!(agents_elsewhere(&t), a);
        // A computer from before a team had sixteen roles refuses more than
        // twelve of them, and any computer more than it has room for.
        let worker = t.template.roles[1].clone();
        t.template.roles.truncate(1);
        for n in t.template.roles.len()..super::super::templates::MAX_ROLES {
            let id = format!("worker-{n:02}");
            t.template.roles.push(RoleDef {
                id,
                ..worker.clone()
            });
        }
        let ids = |a: &Value| -> Vec<String> { a.as_object().unwrap().keys().cloned().collect() };
        assert_eq!(ids(&agents_json(&t)).len(), 16);
        let sent = ids(&agents_elsewhere(&t));
        assert_eq!(sent.len(), 12);
        assert!(sent.contains(&"lead".to_string()) && sent.contains(&"worker-11".to_string()));
        for r in &mut t.template.roles {
            r.charter = "ă".repeat(super::super::templates::CHARTER_MAX);
        }
        let long = agents_elsewhere(&t);
        let bytes = serde_json::to_vec(&long).unwrap().len();
        assert!(bytes <= MAX_AGENTS_BYTES && bytes > MAX_AGENTS_BYTES - 41_000);
        assert_eq!(ids(&long).len(), 6);
    }

    /// What a role acts on reaches it whole: the verdict that sent its work
    /// back, and the brief a whole change is judged by. Past what a message
    /// can take, it says where the rest is.
    #[test]
    fn what_a_role_acts_on_reaches_it_whole() {
        use super::super::board::{Finding, Goal, Severity, Verdict, VerdictKind};
        let finding = |n: usize| Finding {
            severity: Severity::Important,
            text: format!("{n}: {}", "It waits. ".repeat(150).trim_end()),
            ..Default::default()
        };
        let verdict = |summary: usize, findings: usize| Verdict {
            verdict: VerdictKind::Changes,
            by: "checker".into(),
            summary: "Too slow. ".repeat(summary / 10).trim_end().into(),
            findings: (1..=findings).map(finding).collect(),
            ..Default::default()
        };
        let v = verdict(3_500, 12);
        let back = packet::sent_back(&v, 7);
        assert!(back.contains(&format!("by checker: «{}».\n", v.summary)));
        assert!(v.findings.iter().all(|f| back.contains(&f.text)));
        assert!(!back.contains("task_get"), "nothing is missing");

        let v = verdict(7_900, 20);
        let back = packet::sent_back(&v, 7);
        assert!(back.contains(&format!("«{}».", v.summary)));
        assert!(back.contains("… and 7 more (task_get has every finding)."));
        // Another team's lead reads no board but its own: every one.
        let all = packet::every_finding(&v);
        assert!(v.findings.iter().all(|f| all.contains(&f.text)));
        assert!(!all.contains("more"), "{all}");

        let mut b = Board::new("/p");
        let brief = format!("Pages:\n- {}The end.", "Users sign in. ".repeat(400));
        b.goals.push(Goal {
            id: 1,
            title: "Login".into(),
            brief: brief.clone(),
            ..Default::default()
        });
        let review = Task {
            id: 9,
            review_of_goal: Some(1),
            ..Default::default()
        };
        let p = packet(&review, &b);
        assert!(
            p.contains(&format!("\n«{brief}»\n")),
            "in its own lines: {p}"
        );
        b.goals[0].brief = "Users sign in. ".repeat(600);
        let p = packet(&review, &b);
        assert!(
            p.contains("…» (task_get {\"id\": 9} has the whole)\n"),
            "{p}"
        );
    }

    #[test]
    fn a_goals_final_review_reads_the_whole_change_one_step_up_the_ladder() {
        use super::super::board::{
            Actor, FindingDraft, GoalDraft, GoalRule, Outcome, ReviewRule, TaskDraft, TaskReport,
            VerdictDraft,
        };
        let st = test_state();
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                focus: "error handling".into(),
                classes: vec!["implement".into()],
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        let goal = GoalDraft {
            title: "Login".into(),
            brief: "Sign in and out.".into(),
            plan_ref: Some("docs/plans/login.md".into()),
            status: Some(GoalStatus::Active),
            after: Vec::new(),
            from: None,
        };
        b.create_goal(goal, &lead, &GoalRule::default(), 1).unwrap();
        let be = t.role("backend").unwrap().role_ref();
        let work = |b: &mut Board, title: &str, at: i64| {
            let id = b
                .create(
                    TaskDraft {
                        title: title.into(),
                        role: Some("backend".into()),
                        goal_id: Some(1),
                        ..Default::default()
                    },
                    &lead,
                    &roles,
                    at,
                )
                .unwrap()
                .task
                .id;
            b.assign(id, "s-be", &be, at).unwrap();
            let report = TaskReport {
                summary: format!("{title}: in"),
                ..Default::default()
            };
            b.finish(id, report, Outcome::Done, false, &backend, at + 1)
                .unwrap();
        };
        work(&mut b, "The API", 2);
        let child = b.open_final_review(1, &rule, None, 4).unwrap().tasks[0]
            .task
            .id;
        let task = b.get(child).unwrap().clone();
        assert_eq!(
            packet(&task, &b),
            "[Mother Claude · final review] Task 2: Final review of goal 1: Login\n\nReview the \
             whole change of goal 1 at stage check: does it do what the goal's brief asks, and is \
             it right as a whole? It looks at: error handling. Give your verdict with task_review \
             {\"goal\": 1}.\n\nGoal 1: Login. Its plan: docs/plans/login.md.\n«Sign in and \
             out.»\n\nIts tasks:\n- Task 1, The API (backend, done): «The API: in»\n\nDo not \
             trust the reports: read the goal's whole change (task_diff {\"goal\": 1}: from where \
             its work started to where the team's branch is now) and check the code itself — \
             first whether it does what the goal's brief and plan ask, then whether it is right \
             as a whole: how its parts fit together, and what each task's own review could not \
             see.\n\nGive your verdict with task_review {\"goal\": 1, \"verdict\": \"approve\" or \
             \"changes\", \"spec\": \"ok\", \"missing\" or \"extra\", \"summary\": …, \
             \"findings\": [{\"severity\": \"critical\", \"important\" or \"minor\", \"file\": …, \
             \"line\": …, \"text\": …}], \"cannotVerify\": […]}. Approve only when the goal is \
             done as its brief says and nothing critical is left; changes needs a critical or \
             important finding, or a spec that is not ok — the lead then writes the fix tasks. \
             Your verdict ends this review: no task_done. Priority P2, class review."
        );
        // One step above a task's review on the policy's ladder.
        let scout_role = t.role("scout").unwrap().clone();
        let of_a_task = Task {
            review_of: Some(1),
            review_of_goal: None,
            ..task.clone()
        };
        let a_task = choose(&st, &t, &scout_role, Some(&of_a_task));
        assert_eq!(a_task.reason, "the policy for review tasks");
        let whole = choose(&st, &t, &scout_role, Some(&task));
        assert_ne!(whole.choice, a_task.choice);
        assert!(
            whole.reason.starts_with("escalated 1 step from"),
            "{}",
            whole.reason
        );
        // Its next round's packet gives the verdicts before.
        b.claim(child, &scout, &roles, 5).unwrap();
        let changes = VerdictDraft {
            verdict: "changes".into(),
            summary: "Half done".into(),
            findings: vec![FindingDraft {
                severity: "important".into(),
                file: Some("src/login.rs".into()),
                line: Some(9),
                text: "No sign-out".into(),
            }],
            ..Default::default()
        };
        b.review_goal(1, changes, &scout, &rule, None, 6).unwrap();
        work(&mut b, "Sign-out", 7);
        let again = b.open_final_review(1, &rule, None, 9).unwrap().tasks[0]
            .task
            .clone();
        let p = packet(&again, &b);
        assert!(p.contains("at stage check, round 2:"), "{p}");
        assert!(
            p.contains("- Task 3, Sign-out (backend, done): «Sign-out: in»\n"),
            "{p}"
        );
        assert!(
            p.contains(
                "\nVerdicts in its final review so far:\n- changes at stage check (1 finding, 1 \
                 important), by scout: «Half done»\n1. [important] src/login.rs:9 — No \
                 sign-out\n"
            ),
            "{p}"
        );
        assert!(!p.contains("review task"), "reviews are not its tasks: {p}");
    }
}
