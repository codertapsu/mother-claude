//! The team tools of Mother Claude's MCP server (docs/TEAMS.md "Tools"):
//! `task_create`, `task_list`, `task_get`, `task_claim`, `task_update`,
//! `task_done`, `task_diff`, `task_review`, `team_roles`, `team_status`,
//! `team_playbook`, `team_goal`, `team_request_role`, `team_propose_role`,
//! `team_send` and `session_summary`.
//!
//! Who may call them is decided by the calling session
//! ([`crate::mcp::Caller`]): it must be the lead or one of the role
//! sessions of a team, and its working folder (when known) inside that
//! team's project; anything else gets a `denied` result that says why.
//! Writing tasks, setting goals, sending work back, `team_request_role`,
//! asking for a role the team lacks (`team_propose_role`), writing to every
//! role at once and `session_summary` (read-only) are the lead's.
//!
//! **A role on another computer** (docs/TEAMS.md "A role on another
//! computer"): its session there calls the same tools, and that computer
//! sends each call to the lead's computer with the role's binding
//! (`machines::work::roles::host::relay`); the lead's computer checks the
//! binding and runs it here on its board, under the same rules as for a
//! role session here ([`run_remote`]) — `team_send` too: what that role
//! writes goes into the team's thread here and on to the roles it is for.

use serde::Deserialize;
use serde_json::{json, Value};

use super::board::{
    tasks_named, Actor, BoardError, Evidence, GoalChangeKind, GoalDraft, GoalPatch, GoalStatus,
    Outcome, RemoteWork, Ruling, Task, TaskDraft, TaskPatch, TaskReport, TaskStatus, Wait,
    WaitKind, MAX_CANNOT_VERIFY, MAX_CONCERNS, MAX_EVIDENCE, MAX_FINDINGS, NEEDS,
};
use super::teams::{Binding, Team};
use super::templates::{RoleDef, TASK_CLASSES};
use crate::machines::code;
use crate::mcp::{Registry, ToolAnnotations, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::state::AppState;

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// Who calls a team tool: the team, its place in it, and its session.
pub struct Member {
    pub team: Team,
    pub binding: Binding,
    /// The calling session (on the computer it runs on).
    pub session: String,
    /// A role on another computer: the call came through the peer link.
    pub remote: Option<RemoteCall>,
}

/// A board call of a role session on another computer (its binding
/// checked by `machines::work::roles::lead::board_call`).
#[derive(Debug, Clone, Default)]
pub struct RemoteCall {
    /// That computer (its id) and its name.
    pub machine: String,
    pub machine_name: String,
    /// `task_done`: what its work became here (the role's branch).
    pub work: Option<RemoteWork>,
    /// `task_claim` of a role that works in place there: the commit its
    /// checkout is at, as that computer read it — where the task's work
    /// starts, should the claim hand it the task.
    pub start: Option<String>,
    /// This computer gave that one its `dangerous` grant on the path the
    /// call came over: what its role writes may go into a session here
    /// that runs without permission prompts (`team_send`).
    pub may_dangerous: bool,
}

/// The calling session's team and place in it (a session on this
/// computer).
fn member(ctx: &ToolCtx) -> Result<Member, ToolError> {
    let Some(session) = ctx.caller.session_id.as_deref() else {
        return Err(ToolError::new(
            "denied",
            "Mother Claude could not tell which Claude Code session is calling. The team tools \
             work in the sessions of a team Mother Claude runs.",
        ));
    };
    let Some(b) = ctx.state.teams.binding(session) else {
        return Err(ToolError::new(
            "denied",
            "This session has no role in a team. Start a team on the Teams page of Mother \
             Claude, or give this session a role there, to use the board.",
        ));
    };
    let team = ctx
        .state
        .teams
        .get(&b.team)
        .ok_or_else(|| ToolError::new("denied", "This session's team is gone."))?;
    if team.slot(&b.role).remote.is_some() {
        // That role's session runs on another computer: never one here.
        return Err(ToolError::new(
            "denied",
            "This session's role runs on another computer: its board calls come from there.",
        ));
    }
    if team.stopped {
        return Err(ToolError::new(
            "denied",
            "This session's team is stopped; resume it on the Teams page first.",
        ));
    }
    if let Some(cwd) = ctx.caller.cwd.as_deref().filter(|c| !c.is_empty()) {
        // Its role's folder: the team's project unless the role names
        // another one.
        let folder = team.project_of(&b.role);
        if !crate::claude::paths::is_within_recorded(cwd, &folder) {
            return Err(ToolError::new(
                "denied",
                format!("This session works in {cwd}, outside the team's project {folder}."),
            ));
        }
    }
    Ok(Member {
        team,
        binding: b,
        session: session.to_string(),
        remote: None,
    })
}

fn actor(m: &Member) -> Actor {
    Actor::Session {
        session: m.session.clone(),
        role: m.binding.role.clone(),
        lead: m.binding.lead,
    }
}

fn lead_only(b: &Binding, what: &str) -> Result<(), ToolError> {
    if b.lead {
        Ok(())
    } else {
        Err(ToolError::new(
            "denied",
            format!("{what} is the lead's: write to the lead instead (team_send, to: \"lead\")."),
        ))
    }
}

fn board_error(e: BoardError) -> ToolError {
    ToolError::new(e.code(), e.to_string())
}

/// A task id given as a number or as digits.
pub(crate) fn task_id(v: &Value) -> Result<u64, ToolError> {
    match v.get("id") {
        Some(Value::Number(n)) => n.as_u64(),
        Some(Value::String(s)) => s.trim().trim_start_matches('#').parse().ok(),
        _ => None,
    }
    .filter(|n| *n > 0)
    .ok_or_else(|| ToolError::invalid("`id` is the task's number (see task_list)."))
}

/// A goal id given as a number or as digits.
fn goal_id(v: &Value) -> Result<u64, ToolError> {
    task_id(v).map_err(|_| ToolError::invalid("`id` is the goal's number (see team_status)."))
}

fn parse<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolError> {
    serde_json::from_value(args).map_err(|e| ToolError::invalid(e.to_string()))
}

/// A `status` argument must name a status (a stored board reads an unknown
/// one as `todo`; a request must never).
pub fn strict_status(args: &Value) -> Result<(), String> {
    match args.get("status") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) if TaskStatus::parse(s).is_some() => Ok(()),
        Some(other) => Err(format!(
            "{other} is not a status (todo, claimed, in_progress, review, done, failed, \
             cancelled)."
        )),
    }
}

/// A goal's `status` argument must name a goal's status (a stored board
/// reads an unknown one as `planning`; a request must never).
pub fn strict_goal_status(args: &Value) -> Result<(), String> {
    match args.get("status") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) if GoalStatus::parse(s).is_some() => Ok(()),
        Some(other) => Err(format!(
            "{other} is not a goal's status (planning, active, done, cancelled)."
        )),
    }
}

fn audit_goal(state: &AppState, m: &Member, action: &str, goal: u64) {
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: format!("team.goal.{action}"),
            principal: Some("session".into()),
            detail: Some(json!({
                "team": m.binding.team,
                "role": m.binding.role,
                "session": m.session,
                "goal": goal,
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
}

fn audit(state: &AppState, m: &Member, action: &str, task: u64) {
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: format!("team.task.{action}"),
            principal: Some("session".into()),
            detail: Some(json!({
                "team": m.binding.team,
                "role": m.binding.role,
                "session": m.session,
                "task": task,
                "machine": m.remote.as_ref().map(|r| r.machine.clone()),
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
}

// ─────────────────────────────── handlers ───────────────────────────────

/// The lead writes a task packet; a worker proposes one (the board keeps
/// it waiting until the lead or the user accepts it).
async fn task_create(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        title: String,
        #[serde(default)]
        goal: String,
        #[serde(default)]
        acceptance: Vec<String>,
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        priority: Option<u8>,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        constraints: Vec<String>,
        #[serde(default)]
        goal_id: Option<u64>,
        #[serde(default)]
        depends_on: Vec<u64>,
        #[serde(default)]
        parent: Option<u64>,
    }
    let a: Args = parse(args)?;
    let named = |x: &Option<String>| x.as_deref().is_some_and(|s| !s.trim().is_empty());
    if !named(&a.role) && !named(&a.kind) {
        return Err(ToolError::invalid(
            "Name the role that does it (role), or a kind for any role of that kind (kind): \
             team_roles lists both.",
        ));
    }
    let by_user = m.team.template.plans_by_user();
    if m.binding.lead && by_user && a.goal_id.unwrap_or(0) == 0 {
        // A task outside every goal would start without the plan's approval.
        return Err(ToolError::invalid(
            "Your user approves this team's plans: name the goal this task is for (goalId; \
             team_status lists the open goals, and team_goal sets a new one).",
        ));
    }
    let mut draft = TaskDraft {
        title: a.title,
        goal: a.goal,
        acceptance: a.acceptance,
        role: a.role,
        kind: a.kind,
        class: a.class,
        priority: a.priority,
        files: a.files,
        constraints: a.constraints,
        model: None,
        goal_id: a.goal_id,
        depends_on: a.depends_on,
        parent: a.parent,
    };
    super::board::classify_draft(state, &mut draft).await;
    let who = actor(&m);
    let roles = m.team.roster();
    let change = state
        .teams
        .boards
        .mutate(&m.team.project, |board| {
            board.create(draft, &who, &roles, now_ms())
        })
        .map_err(board_error)?;
    audit(state, &m, "create", change.task.id);
    let task = change.task.clone();
    super::delegation::on_change(state, &m.team.id, change).await;
    let mut out = json!({ "task": task });
    if let Some(w) = &task.wait {
        out["waits"] = json!(waits_note(&task, w, by_user));
    }
    Ok(ToolOutput::json(out))
}

/// What the writer of a task that waits is told: the lead, of its goal's
/// plan or the tasks it depends on; a worker, that it proposed it.
fn waits_note(t: &Task, w: &Wait, by_user: bool) -> String {
    match (&w.kind, w.on.first()) {
        (WaitKind::Proposal, _) => format!(
            "It is a proposal: it waits until the lead or your user accepts it, and starts only \
             then. Go on with task {}.",
            t.parent.unwrap_or_default()
        ),
        (WaitKind::Goal, Some(g)) => waits_for_plan(*g, by_user),
        (WaitKind::Deps, _) if w.ended.is_empty() => format!(
            "It starts by itself once {} {} done (accepted): Mother Claude hands it out then.",
            tasks_named(&w.on),
            if w.on.len() == 1 { "is" } else { "are" }
        ),
        _ => w.text(),
    }
}

/// What the lead is told of a task that waits for its goal's plan.
fn waits_for_plan(goal: u64, by_user: bool) -> String {
    let ask = format!("team_goal {{\"id\": {goal}, \"status\": \"active\"}}");
    match by_user {
        true => format!(
            "It starts once your user approves the plan of goal {goal}: ask for that once the \
             goal's task packets are written ({ask})."
        ),
        false => format!(
            "It starts once goal {goal} is active: set it active once the goal's task packets \
             are written ({ask})."
        ),
    }
}

async fn task_list(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Args {
        status: Vec<String>,
        role: Option<String>,
        kind: Option<String>,
        mine: bool,
        goal: Option<u64>,
    }
    let a: Args = parse(if args.is_null() { json!({}) } else { args })?;
    let mut statuses = Vec::new();
    for s in &a.status {
        statuses.push(TaskStatus::parse(s).ok_or_else(|| {
            ToolError::invalid(format!(
                "{s:?} is not a status (todo, claimed, in_progress, review, done, failed, \
                 cancelled)."
            ))
        })?);
    }
    let me = m.session.clone();
    // A role's tasks: its own, and those for its kind that no role took.
    let role = a.role.as_deref().map(|r| {
        m.team
            .role(r)
            .map(RoleDef::role_ref)
            .unwrap_or_else(|| super::board::RoleRef::new(r, None))
    });
    let mut rows: Vec<_> = state.teams.boards.read(&m.team.project, |board| {
        board
            .tasks
            .iter()
            .filter(|t| statuses.is_empty() || statuses.contains(&t.status))
            .filter(|t| role.as_ref().is_none_or(|r| t.is_for(r)))
            .filter(|t| a.kind.as_ref().is_none_or(|k| t.kind.as_ref() == Some(k)))
            .filter(|t| !a.mine || t.claimed_by.as_deref() == Some(me.as_str()))
            .filter(|t| a.goal.is_none_or(|g| t.goal_id == Some(g)))
            .map(|t| t.row())
            .collect()
    });
    rows.sort_by_key(|r| (r.status.ended(), r.priority, r.id));
    let total = rows.len();
    rows.truncate(200);
    Ok(ToolOutput::json(json!({
        "you": { "role": m.binding.role, "lead": m.binding.lead },
        "tasks": rows,
        "total": total,
    })))
}

async fn task_get(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    let id = task_id(&args)?;
    let task = state
        .teams
        .boards
        .read(&m.team.project, |board| board.get(id).cloned())
        .ok_or_else(|| board_error(BoardError::NotFound(id)))?;
    Ok(ToolOutput::json(json!({ "task": task })))
}

async fn task_claim(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    let id = task_id(&args)?;
    // A paused team hands nothing out: what a role holds stays its own.
    if m.team.paused.is_some() {
        let holds = state.teams.boards.read(&m.team.project, |b| {
            b.get(id).is_some_and(|t| {
                t.status.held() && t.claimed_by.as_deref() == Some(m.session.as_str())
            })
        });
        if !holds {
            return Err(ToolError::new(
                "team_paused",
                "The team is paused: take no new task until Mother Claude tells you the team \
                 goes on.",
            ));
        }
    }
    let who = actor(&m);
    let roles = m.team.roster();
    let mut change = state
        .teams
        .boards
        .mutate(&m.team.project, |board| {
            board.claim(id, &who, &roles, now_ms())
        })
        .map_err(board_error)?;
    audit(state, &m, "claim", id);
    // Where its work starts, when it is a new claim: read in the role's
    // checkout here, or there for a role in place on another computer (the
    // claim it relayed says).
    let role = m.team.role(&m.binding.role);
    if let (false, Some(role)) = (change.kinds.is_empty(), role) {
        let start = match &m.remote {
            None => super::work::start_of(state, &m.team, role).await,
            Some(r) => r.start.clone().map(|head| (head, !role.worktree)),
        };
        if let Some((base, shared)) = start {
            let started = state.teams.boards.mutate(&m.team.project, |b| {
                Ok::<_, BoardError>(b.start_work(id, &m.session, Some(base), shared))
            });
            if let Ok(Some(t)) = started {
                change.task = t;
            }
        }
    }
    let task = change.task.clone();
    if !change.kinds.is_empty() {
        super::delegation::on_change(state, &m.team.id, change).await;
    }
    Ok(ToolOutput::json(json!({ "task": task })))
}

async fn task_update(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    let id = task_id(&args)?;
    strict_status(&args).map_err(ToolError::invalid)?;
    let mut patch: TaskPatch = {
        let mut a = args.clone();
        if let Some(o) = a.as_object_mut() {
            o.remove("id");
        }
        parse(a)?
    };
    // A session never picks a model: that is the user's (or the router's).
    patch.model = None;
    let by_user = m.binding.lead && m.team.template.plans_by_user();
    if by_user && patch.goal_id == Some(0) {
        return Err(ToolError::invalid(
            "Your user approves this team's plans: a task stays in a goal (give it another \
             goalId, or cancel it).",
        ));
    }
    let who = actor(&m);
    let roles = m.team.roster();
    let rule = m.team.review_rule();
    // A task done, ended or opened again may let others start, or stop them.
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&m.team.project, |board| {
            // A proposal the lead accepts outside every goal would start
            // without the plan's approval.
            let accepts = patch.unblocks() && patch.status.is_none_or(|s| s == TaskStatus::Todo);
            let outside = board
                .get(id)
                .filter(|t| t.is_proposal())
                .is_some_and(|t| patch.goal_id.or(t.goal_id).is_none());
            if by_user && accepts && outside {
                return Err(BoardError::Invalid(
                    "Your user approves this team's plans: name the goal this task is for \
                     (goalId) when you accept it."
                        .into(),
                ));
            }
            board.update_with(id, patch, &who, &roles, &rule, now_ms())
        })
        .map_err(board_error)?;
    audit(state, &m, "update", id);
    let task = change.task.clone();
    if !change.kinds.is_empty() {
        super::delegation::on_change(state, &m.team.id, change).await;
    }
    super::delegation::on_changes(state, &m.team.id, settled).await;
    Ok(ToolOutput::json(json!({ "task": task })))
}

async fn task_done(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    let id = task_id(&args)?;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        summary: String,
        #[serde(default)]
        outcome: Outcome,
        #[serde(default)]
        branch: Option<String>,
        #[serde(default)]
        changed_files: Vec<String>,
        #[serde(default)]
        gate_passed: Option<bool>,
        #[serde(default)]
        concerns: Vec<String>,
        #[serde(default)]
        evidence: Vec<Evidence>,
    }
    let a: Args = parse({
        let mut a = args.clone();
        if let Some(o) = a.as_object_mut() {
            o.remove("id");
        }
        a
    })?;
    let who = actor(&m);
    let rule = m.team.review_rule();
    // Where its work ended: the checkout here of the role it is for (a
    // role elsewhere brought its commit back: `set_remote`). The holder of
    // a task in its own worktree commits its work first: its review reads
    // commits.
    let held = state
        .teams
        .boards
        .read(&m.team.project, |b| b.get(id).cloned());
    let of_role = held
        .as_ref()
        .and_then(|t| t.role.as_deref())
        .and_then(|r| m.team.role(r))
        .filter(|_| m.remote.is_none());
    let end = match of_role {
        Some(role) => super::work::end_of(state, &m.team, role).await,
        None => None,
    };
    let holder = held
        .as_ref()
        .is_some_and(|t| t.claimed_by.as_deref() == Some(m.session.as_str()));
    if let Some(s) = end.as_ref().and_then(super::work::End::uncommitted_own) {
        if holder && a.outcome != Outcome::Failed {
            return Err(ToolError::new("uncommitted", super::work::commit_first(s)));
        }
    }
    // A role on another computer: the branch is the one its work became
    // here, never a name from there (in place none came: its work stays in
    // its folder on that computer, which the task records).
    let work = m.remote.as_ref().and_then(|r| r.work.clone());
    let branch = match &m.remote {
        Some(_) => work
            .as_ref()
            .filter(|w| !w.in_place)
            .and_then(|w| w.branch.clone()),
        None => a.branch,
    };
    let report = TaskReport {
        summary: a.summary,
        branch,
        changed_files: a.changed_files,
        gate_passed: a.gate_passed,
        concerns: a.concerns,
        evidence: a.evidence,
    };
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&m.team.project, |board| {
            let mut c = board.finish_with(id, report, a.outcome, &rule, &who, now_ms())?;
            if let Some(super::work::End::Read { state: s, own }) = &end {
                if let Some(t) = board.end_work(id, s.head.clone(), s.is_dirty(), !own) {
                    c.task = t;
                }
            }
            if let Some(w) = work {
                if let Some(t) = board.set_remote(id, w, now_ms()) {
                    c.task = t;
                }
            }
            Ok::<_, BoardError>(c)
        })
        .map_err(board_error)?;
    audit(state, &m, "done", id);
    let task = change.task.clone();
    super::delegation::on_change(state, &m.team.id, change).await;
    super::delegation::on_changes(state, &m.team.id, settled).await;
    let next = match (task.status, task.stage()) {
        (TaskStatus::Review, st) if task.gate_pending() => {
            let then = match (st, task.gate.as_ref().is_some_and(|g| g.then_done)) {
                (_, true) => "it is done".to_string(),
                (Some(st), _) => format!("it goes to review: stage {}, by {}", st.stage, st.who()),
                (None, _) => "it waits for the lead's review".to_string(),
            };
            format!(
                "Mother Claude runs the gate ({}) in your worktree first: a failure comes back to \
                 you with its output; once it passes, {then}. Wait for Mother Claude's next \
                 message; do not start other work on your own, nor change your worktree.",
                task.gate
                    .as_ref()
                    .map(|g| format!("`{}`", g.cmd))
                    .unwrap_or_default()
            )
        }
        (TaskStatus::Review, Some(st)) => format!(
            "It goes to review: stage {}, by {}; sent back, it comes back to you with the \
             findings. Wait for Mother Claude's next message; do not start other work on your \
             own.",
            st.stage,
            st.who()
        ),
        (TaskStatus::Review, None) => "It waits for the lead's review. Wait for Mother Claude's \
             next message; do not start other work on your own."
            .to_string(),
        _ => "Wait for Mother Claude's next message.".to_string(),
    };
    let mut out = json!({ "task": task, "next": next });
    if let Some(w) = &task.remote {
        out["yourWork"] = json!(match (&w.branch, &w.note) {
            _ if w.in_place => stays_there(w),
            (Some(b), _) => format!(
                "Your work is the branch {b} on the lead's computer now (it is never checked \
                 out or merged there: the lead reviews it). Keep working in your worktree; a \
                 later task_done moves the branch forward."
            ),
            (None, Some(n)) => n.clone(),
            (None, None) => "Your work stays in your worktree here.".to_string(),
        });
    }
    Ok(ToolOutput::json(out))
}

/// What a role that works in place is told of its finished work: it stays
/// where it is, and what the lead was told of it.
fn stays_there(w: &super::board::RemoteWork) -> String {
    let at = match (&w.branch, &w.tip) {
        (Some(b), Some(c)) => format!(
            " The lead was told it is on the branch {b}, at commit {}.",
            &c[..12.min(c.len())]
        ),
        (None, Some(c)) => format!(
            " The lead was told it is at commit {}, with no branch checked out.",
            &c[..12.min(c.len())]
        ),
        (_, None) => " The lead was told there is no commit to name in it.".to_string(),
    };
    let loose = match w.uncommitted {
        true => " Part of it is not committed, which the lead was told too.",
        false => "",
    };
    format!(
        "Your work stays in {} on this computer: nothing is copied to the lead's computer.{at}{loose}",
        w.folder.as_deref().unwrap_or("your folder"),
    )
}

/// What a task's work changed, or a goal's as a whole (read-only, any
/// member): `work::task_diff`, `work::goal_diff`.
async fn task_diff(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Args {
        #[serde(default)]
        id: Option<Value>,
        #[serde(default)]
        goal: Option<Value>,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        max: Option<usize>,
        #[serde(default)]
        from: Option<String>,
    }
    let a: Args = parse(args.clone())?;
    let since_review = match a.from.as_deref() {
        None | Some("base") => false,
        Some("lastReview") => true,
        Some(other) => {
            return Err(ToolError::invalid(format!(
                "{other:?} is not where a diff starts: base (where the task's work started) or \
                 lastReview (where its work was at its last verdict)."
            )))
        }
    };
    if since_review && a.goal.is_some() {
        return Err(ToolError::invalid(
            "lastReview is a task's: a goal's diff starts where its plan was approved.",
        ));
    }
    let asked = super::work::Asked {
        files: a.files,
        max: a.max,
        since_review,
    };
    let out = match (&a.id, &a.goal) {
        (Some(_), None) => super::work::task_diff(state, &m.team, task_id(&args)?, &asked).await,
        (None, Some(g)) => {
            let g = goal_id(&json!({ "id": g }))?;
            super::work::goal_diff(state, &m.team, g, &asked).await
        }
        _ => {
            return Err(ToolError::invalid(
                "Name the task (id) or the goal (goal) whose diff you want: one of them.",
            ))
        }
    }
    .map_err(|e| ToolError::new(e.tool_code(), e.to_string()))?;
    Ok(ToolOutput::json(out))
}

/// A verdict on a finished task's work at its review stage (docs/TEAMS.md
/// "Review stages"): the board decides who may give it (`Board::review`).
async fn task_review(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    let named = |k: &str| !matches!(args.get(k), None | Some(Value::Null));
    let goal =
        match args.get("goal") {
            Some(g) if named("goal") => Some(task_id(&json!({ "id": g })).map_err(|_| {
                ToolError::invalid("`goal` is the goal's number (see team_status).")
            })?),
            _ => None,
        };
    if goal.is_some() && named("id") {
        return Err(ToolError::invalid(
            "Name the task under review (id) or the goal whose whole change you review (goal): \
             one of them.",
        ));
    }
    let id = match goal {
        Some(_) => 0,
        None => task_id(&args)?,
    };
    let draft: super::board::VerdictDraft = parse({
        let mut a = args.clone();
        if let Some(o) = a.as_object_mut() {
            o.remove("id");
            o.remove("goal");
        }
        a
    })?;
    // A goal's final review task stands for its goal.
    let goal = goal.or_else(|| {
        state
            .teams
            .boards
            .read(&m.team.project, |b| b.reviewed_goal(id))
    });
    if let Some(g) = goal {
        return goal_review(state, m, g, draft).await;
    }
    let who = actor(&m);
    let rule = m.team.review_rule();
    let (changes, settled) = state
        .teams
        .boards
        .mutate_settled(&m.team.project, |board| {
            board.review(id, draft, &who, &rule, now_ms())
        })
        .map_err(board_error)?;
    let task = changes
        .last()
        .map(|c| c.task.clone())
        .ok_or_else(|| board_error(BoardError::NotFound(id)))?;
    audit(state, &m, "review", task.id);
    super::delegation::on_changes(state, &m.team.id, changes).await;
    super::delegation::on_changes(state, &m.team.id, settled).await;
    let next = match (task.status, task.stage()) {
        (TaskStatus::Done, _) => format!("Task {} is done.", task.id),
        (TaskStatus::Todo, _) if task.wants_fresh() => format!(
            "Task {} was sent back {}: a new session of its role takes it over, on a stronger \
             model, with your findings; its review resumes at this stage when it is done again.",
            task.id,
            super::board::times(task.review.as_ref().map_or(0, |r| r.round))
        ),
        (TaskStatus::Todo, _) if task.review.is_some() => format!(
            "Task {} goes back to its role with your findings; its review resumes at this stage \
             when it is done again.",
            task.id
        ),
        (TaskStatus::Todo, _) => {
            format!("Task {} goes back to its role with your findings.", task.id)
        }
        (_, Some(st)) if st.needs_ruling => format!(
            "Task {} waits for the lead's ruling: its role's session and new sessions on a \
             stronger model did not get it through review in {} rounds.",
            task.id, st.round
        ),
        (_, Some(st)) => format!(
            "Task {} goes on to stage {}, by {}.",
            task.id,
            st.stage,
            st.who()
        ),
        _ => String::new(),
    };
    let next = match m.binding.lead {
        true => next,
        false => format!("{next} Wait for Mother Claude's next message."),
    };
    Ok(ToolOutput::json(json!({
        "task": task,
        "verdict": task.verdicts.last(),
        "next": next.trim(),
    })))
}

/// `task_review` on a goal: a verdict on its whole change at the stage its
/// final review waits at (docs/TEAMS.md "Finishing a goal").
async fn goal_review(
    state: &AppState,
    m: Member,
    g: u64,
    draft: super::board::VerdictDraft,
) -> Result<ToolOutput, ToolError> {
    let who = actor(&m);
    let rule = m.team.review_rule();
    // What `task_diff {"goal": …}` showed: the change up to the branch as it is.
    let head = super::delegation::branch_tip(state, &m.team).await;
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&m.team.project, |b| {
            b.review_goal(g, draft, &who, &rule, head, now_ms())
        })
        .map_err(board_error)?;
    let goal = change.goal.clone();
    audit_goal(state, &m, "review", g);
    super::delegation::on_goal_change(state, &m.team.id, change).await;
    super::delegation::on_changes(state, &m.team.id, settled).await;
    let next = super::delegation::final_next(&m.team, &goal, m.binding.lead);
    Ok(ToolOutput::json(json!({
        "goal": goal.id,
        "verdict": goal.review.as_ref().and_then(|r| r.verdicts.last()),
        "next": next,
    })))
}

async fn team_roles(state: &AppState, m: Member, _args: Value) -> Result<ToolOutput, ToolError> {
    let view = super::teams::view(state, &m.team).await;
    // A team with several folders: where each role works.
    let several = !m.team.template.folders.is_empty();
    let roles: Vec<Value> = view
        .roles
        .iter()
        .map(|r| {
            let mut row = json!({
                "role": r.id,
                "title": r.title,
                "lead": r.lead,
                "kind": r.kind,
                "sessionName": r.session_name,
                "state": r.state,
                "description": r.description,
                "paths": r.paths,
                "readOnly": r.read_only,
                "worktree": r.worktree,
                "classes": r.classes,
                "computer": r.machine.as_ref().map(|x| x.name.clone().unwrap_or_else(|| x.spec.clone())),
            });
            if several {
                let folder = m
                    .team
                    .role(&r.id)
                    .and_then(|role| m.team.folder_of(role))
                    .map(|f| f.path);
                row["folder"] = json!(folder);
                if let Some(why) = &r.no_folder {
                    row["notInTeam"] = json!(why);
                }
            }
            row
        })
        .collect();
    Ok(ToolOutput::json(json!({
        "you": {
            "role": m.binding.role,
            "lead": m.binding.lead,
            "sessionName": m.team.session_name(&m.binding.role),
            "computer": m.remote.as_ref().map(|r| r.machine_name.clone()),
        },
        "project": m.team.project,
        "roles": roles,
        "integration": m.team.template.integration,
    })))
}

async fn team_status(state: &AppState, m: Member, _args: Value) -> Result<ToolOutput, ToolError> {
    let view = super::teams::view(state, &m.team).await;
    let roles: Vec<Value> = view
        .roles
        .iter()
        .map(|r| {
            json!({
                "role": r.id,
                "state": r.state,
                "sessionName": r.session_name,
                "model": r.model,
                "effort": r.effort,
                "currentTask": r.current_task,
                "queuedTasks": r.queued_tasks,
                "waitReasons": r.wait_reasons,
                "computer": r.machine.as_ref().map(|x| x.name.clone().unwrap_or_else(|| x.spec.clone())),
            })
        })
        .collect();
    let mut out = json!({
        "board": view.counts,
        "roles": roles,
    });
    // The roles the lead asked for that wait for the user.
    if m.binding.lead && !view.role_requests.is_empty() {
        let asked: Vec<Value> = view
            .role_requests
            .iter()
            .map(|r| {
                json!({
                    "request": r.id,
                    "role": r.role.id,
                    "title": r.role.title,
                    "askedAt": r.created_at,
                })
            })
            .collect();
        out["roleRequests"] = json!(asked);
    }
    // The open goals, then the last ones that ended.
    let goals: Vec<_> = state.teams.boards.read(&m.team.project, |b| b.goal_rows());
    let (mut shown, ended): (Vec<_>, Vec<_>) = goals.into_iter().partition(|g| !g.status.ended());
    shown.extend(ended.into_iter().take(ENDED_GOALS_SHOWN));
    if !shown.is_empty() {
        out["goals"] = json!(shown);
    }
    Ok(ToolOutput::json(out))
}

/// How many ended goals `team_status` lists (newest first).
const ENDED_GOALS_SHOWN: usize = 5;

/// `team_goal`: the lead sets a goal (no id), reads one with its tasks
/// (only an id) or changes one (an id and what changes). Whatever goal it
/// names, the lead's conversation has heard of now.
async fn team_goal(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    lead_only(&m.binding, "Setting goals")?;
    strict_goal_status(&args).map_err(ToolError::invalid)?;
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Args {
        id: Option<Value>,
        title: Option<String>,
        brief: Option<String>,
        status: Option<GoalStatus>,
        plan_ref: Option<String>,
        report: Option<String>,
        ruling: Option<Ruling>,
        pull_request: Option<String>,
    }
    let id = match args.get("id") {
        None | Some(Value::Null) => None,
        Some(_) => Some(goal_id(&args)?),
    };
    let a: Args = parse(if args.is_null() { json!({}) } else { args })?;
    let project = m.team.project.clone();
    let who = actor(&m);
    let heard = |id: u64| {
        state.teams.update(&m.team.id, |t| {
            t.roles
                .entry(m.binding.role.clone())
                .or_default()
                .told_goals(&[id], false);
        });
    };
    let Some(id) = id else {
        if a.report.is_some() {
            return Err(ToolError::invalid(
                "A new goal has no report yet: give it when you close the goal (status done).",
            ));
        }
        if a.ruling.is_some() {
            return Err(ToolError::invalid(
                "A ruling is given on a goal that is set: set the goal first, then give the \
                 ruling with its id.",
            ));
        }
        if a.pull_request.is_some() {
            return Err(ToolError::invalid(
                "A pull request is named when the goal is closed (status done).",
            ));
        }
        let draft = GoalDraft {
            title: a.title.unwrap_or_default(),
            brief: a.brief.unwrap_or_default(),
            plan_ref: a.plan_ref,
            status: a.status,
        };
        let asked_active = a.status == Some(GoalStatus::Active);
        let rule = super::delegation::goal_rule(state, &m.team, None, a.status).await;
        let change = state
            .teams
            .boards
            .mutate(&project, |b| b.create_goal(draft, &who, &rule, now_ms()))
            .map_err(board_error)?;
        let goal = change.goal.clone();
        heard(goal.id);
        audit_goal(state, &m, "create", goal.id);
        super::delegation::on_goal_change(state, &m.team.id, change).await;
        let mut out = json!({ "goal": goal });
        if asked_active && goal.status == GoalStatus::Planning {
            out["note"] = json!(format!(
                "Your user approves this team's plans, so a new goal starts in planning: write \
                 its task packets (goalId {}), then ask for the plan's approval (team_goal \
                 {{\"id\": {}, \"status\": \"active\"}}).",
                goal.id, goal.id
            ));
        }
        return Ok(ToolOutput::json(out));
    };
    let patch = GoalPatch {
        title: a.title,
        brief: a.brief,
        status: a.status,
        plan_ref: a.plan_ref,
        report: a.report,
        ruling: a.ruling,
        pull_request: a.pull_request,
    };
    if patch == GoalPatch::default() {
        // Only an id: the goal, its tasks and its rulings.
        let (goal, tasks, rulings) = state.teams.boards.read(&project, |b| {
            let tasks: Vec<_> = b
                .tasks
                .iter()
                .filter(|t| t.goal_id == Some(id))
                .map(|t| t.row())
                .collect();
            let rulings: Vec<_> = b
                .decisions_for(Some(id), None)
                .into_iter()
                .cloned()
                .collect();
            (b.goal(id).cloned(), tasks, rulings)
        });
        let goal = goal.ok_or_else(|| board_error(BoardError::NoGoal(id)))?;
        heard(id);
        let mut out = json!({ "goal": goal, "tasks": tasks });
        if !rulings.is_empty() {
            out["rulings"] = json!(rulings);
        }
        return Ok(ToolOutput::json(out));
    }
    let asked_active = patch.status == Some(GoalStatus::Active);
    let rule = super::delegation::goal_rule(state, &m.team, Some(id), patch.status).await;
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&project, |b| {
            b.update_goal(id, patch, &who, &rule, now_ms())
        })
        .map_err(board_error)?;
    let goal = change.goal.clone();
    let cancelled: Vec<u64> = change.tasks.iter().map(|c| c.task.id).collect();
    let approved = change.is(GoalChangeKind::Status)
        && change.before == GoalStatus::Planning
        && goal.status == GoalStatus::Active;
    let closed = change.is(GoalChangeKind::Status) && goal.status == GoalStatus::Done;
    heard(id);
    audit_goal(
        state,
        &m,
        if approved {
            "approve"
        } else if closed {
            "done"
        } else if change.is(GoalChangeKind::Asked) {
            "ask"
        } else {
            "update"
        },
        id,
    );
    super::delegation::on_goal_change(state, &m.team.id, change).await;
    super::delegation::on_changes(state, &m.team.id, settled).await;
    let mut out = json!({ "goal": goal });
    if !cancelled.is_empty() {
        out["cancelledTasks"] = json!(cancelled);
    }
    if closed {
        // Its report goes with the rulings given on it and its tasks.
        let rulings: Vec<_> = state.teams.boards.read(&project, |b| {
            b.decisions_for(Some(id), None)
                .into_iter()
                .cloned()
                .collect()
        });
        if !rulings.is_empty() {
            out["rulings"] = json!(rulings);
        }
    }
    if asked_active && goal.status == GoalStatus::Planning {
        out["note"] = json!(match goal.asked_at {
            Some(_) => format!(
                "Your user approves this team's plans: the plan of goal {id} waits for their \
                 approval, and its tasks start once they give it. You hear of their answer: \
                 nothing to do meanwhile."
            ),
            None => format!(
                "Your user approves this team's plans, so goal {id} is open again in planning: \
                 write the task packets it needs, then ask for the plan's approval (team_goal \
                 {{\"id\": {id}, \"status\": \"active\"}})."
            ),
        });
    }
    Ok(ToolOutput::json(out))
}

async fn team_request_role(
    state: &AppState,
    m: Member,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    lead_only(&m.binding, "Starting a role's session")?;
    #[derive(Deserialize)]
    struct Args {
        role: String,
    }
    let a: Args = parse(args)?;
    let team = &m.team;
    let Some(role) = team.role(&a.role).cloned() else {
        return Err(ToolError::invalid(format!(
            "No role {:?} in this team (roles: {}).",
            a.role,
            team.role_ids().join(", ")
        )));
    };
    if let Some(why) = team.no_folder(&role) {
        return Err(ToolError::new("unavailable", why));
    }
    let slot = team.slot(&role.id);
    if super::teams::liveness(state, &slot).await.0 {
        return Ok(ToolOutput::json(json!({
            "role": role.id,
            "state": "running",
            "sessionName": team.session_name(&role.id),
        })));
    }
    state.teams.update(&team.id, |t| {
        t.roles.entry(role.id.clone()).or_default().wanted = true;
    });
    let running = super::launcher::running_workers(state).await;
    let next = state.teams.boards.read(&team.project, |board| {
        board.next_for(&role.role_ref()).map(|t| t.id)
    });
    let out = match super::launcher::start_role(state, &team.id, &role.id, next, &running).await {
        Ok(_) => {
            json!({ "role": role.id, "state": "started", "sessionName": team.session_name(&role.id) })
        }
        Err(super::launcher::StartError::Waiting(reasons)) => json!({
            "role": role.id,
            "state": "waiting",
            "reasons": reasons,
            "note": "Mother Claude starts it as soon as capacity allows.",
        }),
        Err(e) => return Err(ToolError::new("unavailable", e.to_string())),
    };
    Ok(ToolOutput::json(out))
}

/// `team_propose_role`: the lead asks for a role the team lacks
/// (docs/TEAMS.md "A role the lead asks for"). The user grants or declines
/// it, or it joins the team at once where the team lets its lead add one.
/// What stays the user's to set — where it runs, its account, folders
/// beyond the team's, a budget, a mode without permission prompts — is
/// refused with the reason, never dropped.
async fn team_propose_role(
    state: &AppState,
    m: Member,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    lead_only(&m.binding, "Asking for a role")?;
    for (key, what) in [
        ("machine", "The computer a role runs on"),
        ("account", "The account a role runs under"),
        ("addDirs", "A folder beyond the team's"),
        ("budgetUsd", "A role's budget"),
    ] {
        if args.get(key).is_some() {
            return Err(ToolError::new(
                "denied",
                format!(
                    "{what} is your user's to set: ask without it, and say in why what the role \
                     needs."
                ),
            ));
        }
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Args {
        id: String,
        title: String,
        description: String,
        charter: String,
        why: String,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        paths: Vec<String>,
        #[serde(default)]
        read_only: bool,
        #[serde(default)]
        worktree: bool,
        #[serde(default)]
        folder: Option<String>,
        #[serde(default)]
        add_folders: Vec<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        effort: Option<String>,
        #[serde(default)]
        permission_mode: Option<String>,
        #[serde(default)]
        classes: Vec<String>,
    }
    let a: Args = parse(args)?;
    let why = a.why.trim();
    if why.is_empty() {
        return Err(ToolError::invalid(
            "Say why the team needs this role now (why): your user reads it before deciding.",
        ));
    }
    if why.chars().count() > super::requests::WHY_MAX {
        return Err(ToolError::invalid(format!(
            "why is at most {} characters: point to a file for more.",
            super::requests::WHY_MAX
        )));
    }
    if a.description.trim().is_empty() || a.charter.trim().is_empty() {
        return Err(ToolError::invalid(
            "Say what the role is for (description, one line) and how it works (charter).",
        ));
    }
    if a.paths.is_empty() && !a.read_only {
        return Err(ToolError::invalid(
            "Name the files it may change (paths: globs relative to its folder), or make it \
             read-only (readOnly: true).",
        ));
    }
    let role = RoleDef {
        id: a.id.trim().to_string(),
        title: a.title.trim().to_string(),
        kind: a
            .kind
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty()),
        description: a.description.trim().to_string(),
        charter: a.charter,
        model: a.model,
        effort: a.effort,
        permission_mode: a.permission_mode,
        worktree: a.worktree,
        paths: a.paths,
        read_only: a.read_only,
        classes: a.classes,
        folder: a.folder,
        add_folders: a.add_folders,
        ..Default::default()
    };
    let asked = super::requests::ask(state, &m.team, &m.binding.role, role, why.to_string())
        .await
        .map_err(|e| ToolError::new(e.code, e.message))?;
    let out = match asked {
        super::requests::Asked::Added(r) => json!({
            "request": r.id,
            "role": r.role.id,
            "state": "added",
            "note": format!(
                "It is part of the team now: hand it tasks on the board (task_create with role \
                 {:?}). Your instructions name it from your next start.",
                r.role.id
            ),
        }),
        super::requests::Asked::Waiting(r) => json!({
            "request": r.id,
            "role": r.role.id,
            "state": "asked",
            "note": "Your user decides whether the team gets this role: you hear of their answer \
                     in a message that starts with \"[Mother Claude · team]\". Go on with the \
                     roles the team has meanwhile; team_status lists what you asked for.",
        }),
    };
    Ok(ToolOutput::json(out))
}

async fn session_summary(
    state: &AppState,
    m: Member,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    lead_only(&m.binding, "Reading another session")?;
    #[derive(Deserialize)]
    struct Args {
        role: String,
    }
    let a: Args = parse(args)?;
    let team = &m.team;
    if team.role(&a.role).is_none() {
        return Err(ToolError::invalid(format!(
            "No role {:?} in this team (roles: {}).",
            a.role,
            team.role_ids().join(", ")
        )));
    }
    let slot = team.slot(&a.role);
    let Some(sid) = slot.session_id.clone() else {
        return Ok(ToolOutput::json(json!({
            "role": a.role,
            "state": "notStarted",
        })));
    };
    let summary = state.find_session(&sid).await;
    let (alive, busy) = super::teams::liveness(state, &slot).await;
    let held = state
        .teams
        .boards
        .read(&team.project, |board| board.held_by(&sid).map(|t| t.row()));
    let computer = slot.remote.as_ref().map(|r| r.machine_name.clone());
    let out = match summary {
        Some(s) => json!({
            "role": a.role,
            "sessionName": team.session_name(&a.role),
            "running": alive,
            "inTurn": busy,
            "status": s.status,
            "activity": s.activity.label,
            "model": s.model.map(|m| m.id),
            "lastPrompt": s.last_prompt,
            "lastMessage": s.last_message,
            "messages": s.message_count,
            "costUsd": s.cost_usd,
            "todos": s.todos,
            "currentTask": held,
            "computer": computer,
        }),
        None => json!({
            "role": a.role,
            "sessionName": team.session_name(&a.role),
            "running": alive,
            "inTurn": busy,
            "currentTask": held,
            "computer": computer,
        }),
    };
    Ok(ToolOutput::json(out))
}

/// `team_send`: a message to another role, to the lead or (the lead's) to
/// every role, through Mother Claude (`delegation::message`). No card: being
/// in the team is the consent; a role that runs without permission prompts
/// takes it only when whoever started the team may write to such a session
/// — and, from a role on another computer, when this computer gave that one
/// its `dangerous` grant.
async fn team_send(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    use super::delegation::{Author, SendError};
    #[derive(Deserialize)]
    struct Args {
        to: String,
        message: String,
        #[serde(default)]
        task: Option<Value>,
    }
    let a: Args = parse(args)?;
    let task = match a.task {
        None | Some(Value::Null) => None,
        Some(v) => Some(task_id(&json!({ "id": v })).map_err(|_| {
            ToolError::invalid("`task` is the number of the task it is about (see task_list).")
        })?),
    };
    let from = Author::Role {
        id: m.binding.role.clone(),
        computer: m.remote.as_ref().map(|r| r.machine_name.clone()),
    };
    let may_dangerous =
        m.team.starter.may_dangerous && m.remote.as_ref().is_none_or(|r| r.may_dangerous);
    let sent = super::delegation::message(
        state,
        &m.team,
        &from,
        &a.to,
        &a.message,
        task,
        may_dangerous,
    )
    .await
    .map_err(|e| match &e {
        SendError::Invalid(_) => ToolError::invalid(e.to_string()),
        SendError::TooMany(_) => ToolError::new("rate_limited", e.to_string()),
        SendError::Stopped | SendError::Denied(_) | SendError::Dangerous(_) => {
            ToolError::new("denied", e.to_string())
        }
    })?;
    // The text stays out of the audit: its SHA-256 only.
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "team.message".into(),
            principal: Some("session".into()),
            detail: Some(json!({
                "team": m.binding.team,
                "role": m.binding.role,
                "session": m.session,
                "machine": m.remote.as_ref().map(|r| r.machine.clone()),
                "to": sent.message.to,
                "task": sent.message.task,
                "message": sent.message.id,
                "textSha256": crate::claude::secrets::sha256_hex(sent.message.text.as_bytes()),
                "delivered": sent.delivered,
                "waiting": sent.waiting.iter().map(|w| w.role.clone()).collect::<Vec<_>>(),
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
    let mut out = json!({
        "sent": { "id": sent.message.id, "to": sent.message.to, "task": sent.message.task },
        "delivered": sent.delivered,
    });
    if !sent.waiting.is_empty() {
        out["waiting"] = json!(sent.waiting);
    }
    if !sent.skipped.is_empty() {
        out["notSent"] = json!(sent.skipped);
    }
    out["next"] = json!(
        "An answer comes as a message that starts with \"[Mother Claude · message]\". Go on \
         with your work meanwhile; a task you cannot go on with is marked blocked (task_update)."
    );
    Ok(ToolOutput::json(out))
}

/// `team_playbook`: a step's checklist (read-only, any member), as Mother
/// Claude ships it: the same text on every computer, read where the session
/// runs.
fn team_playbook(args: &Value) -> Result<ToolOutput, ToolError> {
    use super::playbook::Step;
    let asked = args.get("step").and_then(Value::as_str).unwrap_or_default();
    match Step::parse(asked) {
        Some(step) => Ok(ToolOutput::text(step.text())),
        None => {
            let steps: Vec<&str> = Step::ALL.iter().map(|s| s.as_str()).collect();
            Err(ToolError::invalid(format!(
                "{asked:?} is not a step with a playbook: {}.",
                steps.join(", ")
            )))
        }
    }
}

/// Runs team tool `tool` for `m` (its place in the team decided).
async fn dispatch(
    state: &AppState,
    m: Member,
    tool: &str,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    match tool {
        "task_create" => task_create(state, m, args).await,
        "task_list" => task_list(state, m, args).await,
        "task_get" => task_get(state, m, args).await,
        "task_claim" => task_claim(state, m, args).await,
        "task_update" => task_update(state, m, args).await,
        "task_done" => task_done(state, m, args).await,
        "task_diff" => task_diff(state, m, args).await,
        "task_review" => task_review(state, m, args).await,
        "team_roles" => team_roles(state, m, args).await,
        "team_status" => team_status(state, m, args).await,
        "team_goal" => team_goal(state, m, args).await,
        "team_request_role" => team_request_role(state, m, args).await,
        "team_propose_role" => team_propose_role(state, m, args).await,
        "team_send" => team_send(state, m, args).await,
        "team_playbook" => team_playbook(&args),
        "session_summary" => session_summary(state, m, args).await,
        other => Err(ToolError::new(
            "not_found",
            format!("No team tool {other}."),
        )),
    }
}

/// A team tool called by a session on this computer: done here when it is
/// a role session of a team here; done on the lead's board, through the
/// peer link, when it is a role this computer runs for another computer's
/// team (`machines::work::roles::host::relay`) — but a playbook, which
/// needs no board, is read here.
async fn run(tool: &'static str, ctx: ToolCtx, args: Value) -> Result<ToolOutput, ToolError> {
    if let Some(h) = ctx
        .caller
        .session_id
        .as_deref()
        .and_then(|s| ctx.state.machines.work.roles.of_session(s))
    {
        if tool == "team_playbook" {
            return team_playbook(&args);
        }
        return crate::machines::work::roles::host::relay(&ctx.state, &h, tool, args).await;
    }
    let m = member(&ctx)?;
    dispatch(&ctx.state, m, tool, args).await
}

/// A team tool a role on another computer called, its binding checked
/// (`machines::work::roles::lead::board_call`): the board's rules, as for a
/// role session here. The tool's JSON, or its refusal.
pub async fn run_remote(
    state: &AppState,
    team: &Team,
    role: &str,
    session: &str,
    call: RemoteCall,
    tool: &str,
    args: Value,
) -> Result<Value, ToolError> {
    if team.stopped {
        return Err(ToolError::new(
            "denied",
            "This session's team is stopped; resume it on the Teams page first.",
        ));
    }
    let m = Member {
        binding: Binding {
            team: team.id.clone(),
            project: team.project.clone(),
            role: role.to_string(),
            lead: team.role(role).is_some_and(|r| r.lead),
            foreign: false,
        },
        team: team.clone(),
        session: session.to_string(),
        remote: Some(call),
    };
    let out = dispatch(state, m, tool, args).await?;
    // A text answer (a playbook's) travels as a string.
    Ok(out.structured_content.unwrap_or_else(|| {
        let text: Vec<&str> = out
            .content
            .iter()
            .filter_map(|c| match c {
                crate::mcp::Content::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        Value::String(text.join("\n"))
    }))
}

/// Whether `name` is one of the team tools.
pub fn is_team_tool(name: &str) -> bool {
    definitions().iter().any(|d| d.name == name)
}

/// Whether the team tool `name` only reads (its calls are not audited).
pub fn is_read_only(name: &str) -> bool {
    definitions().iter().any(|d| {
        d.name == name
            && d.annotations
                .as_ref()
                .and_then(|a| a.read_only_hint)
                .unwrap_or(false)
    })
}

// ─────────────────────────────── definitions ───────────────────────────────

fn read_only() -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(true),
        idempotent_hint: Some(true),
        open_world_hint: Some(false),
        ..Default::default()
    })
}

fn writes() -> Option<ToolAnnotations> {
    Some(ToolAnnotations {
        read_only_hint: Some(false),
        destructive_hint: Some(false),
        open_world_hint: Some(false),
        ..Default::default()
    })
}

fn id_property() -> Value {
    json!({ "type": ["integer", "string"], "description": "The task's number (task_list shows it)." })
}

/// A ruling, as `task_update` and `team_goal` take it.
fn ruling_property() -> Value {
    json!({
        "type": "object",
        "description": "Lead: what you decided rather than let the work stall, recorded on the board for your user (a goal's rulings are listed with its report).",
        "properties": {
            "decided": { "type": "string", "description": "What you decided." },
            "why": { "type": "string", "description": "Why: what you weighed." },
            "costIfWrong": { "type": "string", "description": "What it costs if it is wrong, and how it would be undone." }
        },
        "required": ["decided", "why", "costIfWrong"],
        "additionalProperties": false
    })
}

/// The team tools, in the order `tools/list` shows them.
pub fn definitions() -> Vec<ToolDef> {
    let classes = json!(TASK_CLASSES);
    vec![
        ToolDef {
            name: "task_create".into(),
            title: Some("Write a task packet".into()),
            description: "Write a task packet on the team's board for ONE role, or for any \
                role of a kind (kind: the first of them that is free takes it, and keeps it). \
                Mother Claude starts (or wakes) that role's session as capacity allows and \
                hands it the packet, already claimed. The worker sees only the packet and the project, \
                so make it self-contained: a one-line title, the goal (what and why, and what \
                done looks like), acceptance criteria it can check, the files it should touch \
                (inside its role's paths, see team_roles), constraints, a priority (0 highest … \
                3, default 2), a class, the goal it is for (goalId: team_status lists the goals; \
                a goal still planning keeps its tasks waiting until its plan is approved) and \
                the tasks it builds on (dependsOn: Mother Claude hands it out once each of them \
                is done, so a goal's whole plan can be written at once). One task per role and \
                change; split work that spans roles. A worker's task is a proposal: work it \
                found beyond the task it holds (parent), which waits until the lead or the user \
                accepts it — propose such work rather than doing it on the side. A proposal is \
                for its task's goal unless it names another and never more urgent than that \
                task; a role has at most 5 waiting. Returns the task with its number."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "One line: what to do." },
                    "goal": { "type": "string", "description": "What and why, and what done looks like." },
                    "acceptance": { "type": "array", "items": { "type": "string" }, "description": "Checks the result must pass." },
                    "role": { "type": "string", "description": "The role that does it (a role id from team_roles)." },
                    "kind": { "type": "string", "description": "Instead of role: any role of this kind (team_roles lists each role's kind)." },
                    "class": { "type": "string", "enum": classes, "description": "What kind of work it is (picks the model)." },
                    "priority": { "type": "integer", "minimum": 0, "maximum": 3 },
                    "files": { "type": "array", "items": { "type": "string" }, "description": "Files to read or change, relative to the project." },
                    "constraints": { "type": "array", "items": { "type": "string" } },
                    "goalId": { "type": "integer", "minimum": 1, "description": "The goal it is for: an open goal's number (team_status lists them)." },
                    "dependsOn": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "maxItems": 16, "description": "The tasks it builds on (their numbers): it starts once each of them is done." },
                    "parent": { "type": "integer", "minimum": 1, "description": "A worker's proposal: the task you hold that it comes from (by default the one you hold)." }
                },
                "required": ["title", "goal"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_list".into(),
            title: Some("List the board's tasks".into()),
            description: "The tasks on the team's board, open ones first (by priority), with \
                their status (todo, claimed, in_progress, review, done, failed, cancelled), \
                role (or kind), priority, goal, what they depend on, what holds them back \
                (blocked) and who holds them. Filter by status, role (its own tasks and those \
                for its kind that no role took), kind, goal, or mine: true for the tasks this \
                session holds. Use task_get for a task's whole \
                packet and history."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "status": { "type": "array", "items": { "type": "string", "enum": ["todo", "claimed", "in_progress", "review", "done", "failed", "cancelled"] } },
                    "role": { "type": "string" },
                    "kind": { "type": "string" },
                    "mine": { "type": "boolean" },
                    "goal": { "type": "integer", "minimum": 1, "description": "Only the tasks of this goal." }
                },
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_get".into(),
            title: Some("Read a task".into()),
            description: "One task's whole packet (goal, acceptance criteria, files, \
                constraints), its progress notes, result and history."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "id": id_property() },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_claim".into(),
            title: Some("Claim a task".into()),
            description: "Take a todo task of your own role, or of your kind that no role \
                took. Rarely needed: a task Mother Claude hands you is already claimed for you. Claiming the task you hold \
                changes nothing."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "id": id_property() },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_update".into(),
            title: Some("Update a task".into()),
            description: "Report on the task you hold: a progress note (note), status \
                in_progress, blocked when you cannot go on (blocked: what you need; need: \
                context, decision or access — Mother Claude tells the lead, and asks your user \
                at once for access; an empty blocked clears it), or give it back (status todo). \
                The lead also answers what a task needs (blocked: \"\" with a note) or passes \
                the question on to your user when only they can answer it (askUser: true), \
                records what it decided rather than let the work stall (ruling: decided, why, \
                costIfWrong), reprioritises (priority), reassigns (role; or kind, for any role \
                of that kind), edits the packet (title, goal, acceptance, files, constraints, \
                class), moves it to another goal (goalId; 0 for none), changes what it builds on (dependsOn: the whole list, [] for \
                nothing), accepts a worker's proposal (blocked: \"\", after changing what it \
                needs) or declines it (status cancelled, with a note saying why), accepts a task \
                in review (status done: the tasks that depend on it may start then), sends one \
                back (status todo with a note; escalate: true for a stronger \
                model or more effort) and cancels (status cancelled). Finish your own task \
                with task_done, not here."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "status": { "type": "string", "enum": ["todo", "in_progress", "done", "failed", "cancelled"] },
                    "note": { "type": "string" },
                    "blocked": { "type": "string" },
                    "priority": { "type": "integer", "minimum": 0, "maximum": 3 },
                    "role": { "type": "string" },
                    "kind": { "type": "string", "description": "For any role of this kind instead of one role (nobody holds it then)." },
                    "title": { "type": "string" },
                    "goal": { "type": "string" },
                    "acceptance": { "type": "array", "items": { "type": "string" } },
                    "files": { "type": "array", "items": { "type": "string" } },
                    "constraints": { "type": "array", "items": { "type": "string" } },
                    "class": { "type": "string", "enum": classes },
                    "escalate": { "type": "boolean" },
                    "goalId": { "type": "integer", "minimum": 0, "description": "The goal it is for (0: none)." },
                    "dependsOn": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "maxItems": 16, "description": "What it builds on, the whole list ([] for nothing): it starts once each is done." },
                    "need": { "type": "string", "enum": NEEDS, "description": "With blocked: what you need to go on — context (something you do not know), a decision (a choice that is not yours to make) or access (to a system, an account or a secret, which only your user gives)." },
                    "askUser": { "type": "boolean", "description": "The lead: pass the task's question on to your user, who answers it on the board." },
                    "ruling": ruling_property()
                },
                "required": ["id"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_done".into(),
            title: Some("Finish a task".into()),
            description: "Finish the task you hold. Say what you did in summary (the lead \
                reads it before your diff), the branch it is on (a worktree role's \
                worktree-<role>) and the files you changed; evidence: the commands you ran to \
                check it, each with its exit code and the end of its output; gatePassed when \
                you ran the integration gate. outcome \"doneWithConcerns\" with your concerns \
                when something is not right or you are not sure of it (the task then goes to \
                review), \"failed\" when you could not do it — say why. A worker's finished \
                task goes to the lead's review when the team reviews; when Mother Claude runs \
                the team's gate, it runs it in your worktree first, and a failure comes back \
                to you with its output. Then wait for Mother Claude's next message."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "summary": { "type": "string" },
                    "outcome": { "type": "string", "enum": ["done", "doneWithConcerns", "failed"] },
                    "concerns": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_CONCERNS, "description": "What is not right, or what you are not sure of: a sentence each." },
                    "evidence": {
                        "type": "array",
                        "maxItems": MAX_EVIDENCE,
                        "items": {
                            "type": "object",
                            "properties": {
                                "cmd": { "type": "string" },
                                "exit": { "type": "integer" },
                                "tail": { "type": "string", "description": "The end of what it printed (at most 2,000 characters)." }
                            },
                            "required": ["cmd"],
                            "additionalProperties": false
                        },
                        "description": "The commands you ran to check the work."
                    },
                    "branch": { "type": "string" },
                    "changedFiles": { "type": "array", "items": { "type": "string" } },
                    "gatePassed": { "type": "boolean" }
                },
                "required": ["id", "summary"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "task_diff".into(),
            title: Some("What a task's work changed".into()),
            description: "What a task's work changed, read from git by Mother Claude (never \
                from a branch or commit anybody names): from the commit its role's checkout was \
                at when the task was first handed out to the one it was at when the task was \
                done — while the task is open, where that checkout is now. Every changed file \
                with its lines added and removed, then each file's patch (ten lines of \
                context) as far as max bytes allow (60,000 by default, at most 200,000; 0 for \
                the list alone); patches that did not fit are named in omitted: ask for them \
                with files (paths as the list gives them, at most 20). goal instead of id: the \
                goal's whole change, from where the team's branch was when its plan was \
                approved to where it is now (once the goal is done, to where its work ended \
                when it closed). A folder that is not a git repository has no \
                diff: you get the files its role said it changed. Read-only."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": id_property(),
                    "goal": { "type": ["integer", "string"], "description": "A goal's number instead of a task's (team_status lists them)." },
                    "files": { "type": "array", "items": { "type": "string" }, "maxItems": code::MAX_ASKED, "description": "Only these files' patches." },
                    "max": { "type": "integer", "minimum": 0, "maximum": code::MAX_BUDGET, "description": "The patches' byte budget." },
                    "from": { "type": "string", "enum": ["base", "lastReview"], "description": "Where a task's diff starts: base (where its work started, the default) or lastReview (where its work was at its last verdict: what changed since)." }
                },
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "task_review".into(),
            title: Some("Give a review's verdict".into()),
            description: "Give your verdict on a finished task's work at the review stage it \
                waits at: as the holder of its review task (Mother Claude hands you one: id is \
                the task under review, or your review task), as the lead at the lead's stage, \
                or as the lead of a team that reviews without stages. Read its packet \
                (task_get) and what its work changed (task_diff) first, and do not take its \
                report on trust. verdict approve: it does what its packet asks and is right — \
                it goes on to its next stage, or it is done. changes: it goes back to its role \
                with your findings, and its review resumes at this stage once it is done \
                again; changes needs a critical or important finding, or spec missing or \
                extra. Approve with a critical finding, or with spec missing or extra, is \
                refused. spec: does it do what its packet asks — ok, missing (something asked \
                is not done) or extra (it does more than asked). Each finding: severity \
                (critical: wrong or unsafe, must be fixed; important: to fix before it is \
                accepted; minor: worth knowing), the file and line when there is one, and what \
                is wrong. cannotVerify: what you could not check, and why. A role never reviews \
                its own work. A task sent back in its role's last round (the team's maxRounds, \
                three by default) goes to a new session of its role on a stronger model for two \
                rounds more; sent back after those, it waits for the lead's ruling, and the \
                lead's verdict then carries one. goal instead of id: your verdict on a goal's \
                whole change (task_diff {goal}) in its final review, which Mother Claude opens \
                once the goal's tasks have ended — as the holder of its review task, as the lead \
                at the lead's stage or when a ruling is due. approve: its next stage, or the \
                goal is approved and the lead does its finish step; changes: the lead writes \
                the fix tasks and the review reads the change again once they have ended — \
                asked a second time, it waits for the lead's ruling. Once changes were asked \
                for, the lead may rule that none is needed: approve, with a ruling."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": ["integer", "string"], "description": "The task under review (or the review task you hold)." },
                    "goal": { "type": ["integer", "string"], "description": "A goal's number instead: your verdict in its final review." },
                    "verdict": { "type": "string", "enum": ["approve", "changes"] },
                    "spec": { "type": "string", "enum": ["ok", "missing", "extra"], "description": "Does it do what its packet asks (ok when left out)." },
                    "summary": { "type": "string", "description": "Your verdict in a few sentences." },
                    "findings": {
                        "type": "array",
                        "maxItems": MAX_FINDINGS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "severity": { "type": "string", "enum": ["critical", "important", "minor"] },
                                "file": { "type": "string", "description": "The file, relative to its role's folder." },
                                "line": { "type": "integer", "minimum": 1 },
                                "text": { "type": "string", "description": "What is wrong, and what would fix it." }
                            },
                            "required": ["severity", "text"],
                            "additionalProperties": false
                        }
                    },
                    "cannotVerify": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_CANNOT_VERIFY, "description": "What you could not check, and why." },
                    "ruling": ruling_property()
                },
                "required": ["verdict"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_roles".into(),
            title: Some("Who is on the team".into()),
            description: "The team's roles: each one's id (the address for team_send), title, \
                session name, state (notStarted, waiting, starting, running, idle, stopped), \
                what it is for, the files it may change, whether it is read-only or works in \
                a worktree, its kind (the roles of one kind share the tasks written for the \
                kind), and which role you are."
                .into(),
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_status".into(),
            title: Some("The team now".into()),
            description: "The board's counts per status; per role: its state, model, the task \
                it holds, how many wait for it, and why it waits when capacity holds it back; \
                and the board's goals (the open ones, then the last that ended), each with its \
                status and how many of its tasks are open and done."
                .into(),
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_playbook".into(),
            title: Some("A step's checklist".into()),
            description: "The checklist for a step of a team's work, as Mother Claude's teams \
                do it: planning (the lead takes a goal from its brief to an approved plan), \
                task (doing a task you were handed, through to task_done), review (giving a \
                verdict on a task's work or a goal's whole change with task_review), finish \
                (the lead integrates a goal's approved work and closes it). Read it as you \
                start that step, and follow it."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "step": { "type": "string", "enum": ["planning", "task", "review", "finish"], "description": "The step you are starting." }
                },
                "required": ["step"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
        ToolDef {
            name: "team_goal".into(),
            title: Some("Set or change a goal".into()),
            description: "Lead only. The goals the board's work is for (the user's brief for \
                the team is one). Without id, set a new goal: title, brief (what it is for and \
                what done looks like), planRef (where its plan is written in the repository). \
                With only id, read a goal, its tasks and its rulings. With id and what \
                changes, change it: status active once its task packets are written (each names it with goalId; \
                its tasks wait until then, and when your user approves the team's plans this \
                asks them: they approve it or send it back), done once its tasks have ended \
                (report: what came of it, required) — when some are done, in a team that \
                reviews goals once its final review approved it, and after its finish step: a \
                merge into the target, which Mother Claude checks, or a pull request you name \
                (pullRequest) — cancelled when it is dropped (its open tasks are cancelled with it), planning \
                to rework its plan; ruling records what you decided about it (decided, why, \
                costIfWrong). team_status lists the goals."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": ["integer", "string"], "description": "The goal's number; leave it out to set a new goal." },
                    "title": { "type": "string", "description": "One line: what the goal is." },
                    "brief": { "type": "string", "description": "What it is for, and what done looks like." },
                    "status": { "type": "string", "enum": ["planning", "active", "done", "cancelled"] },
                    "planRef": { "type": "string", "description": "Where its plan is written: a path in the repository." },
                    "report": { "type": "string", "description": "What came of it: a goal is closed as done with one." },
                    "pullRequest": { "type": "string", "description": "With status done, when the team's work goes to a pull request: its address (https://…)." },
                    "ruling": ruling_property()
                },
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_request_role".into(),
            title: Some("Start a role's session".into()),
            description: "Lead only. Ask Mother Claude to start a role's session now, without \
                a task. It starts when capacity allows; the answer says whether it started or \
                waits, and why. Rarely needed: a role with a task on the board starts by \
                itself, and so does one you write to with team_send."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "role": { "type": "string" } },
                "required": ["role"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_propose_role".into(),
            title: Some("Ask for a role the team lacks".into()),
            description: "Lead only. Ask for a role the team lacks — a skill none of its roles \
                has, or more hands of a kind: its id, title, what it is for (description), its \
                charter, the files it may change (paths; or readOnly) and why the team needs it \
                now. Your user grants or declines it, and you hear of their answer, unless your \
                team lets you add roles: then it joins at once. Where it runs, its account, \
                folders beyond the team's, a budget and running without permission prompts stay \
                your user's to set. At most 3 of your requests wait at once, and a team has at \
                most 12 roles. Once it joins, hand it tasks as any role's."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Its id: lower-case letters, digits and -, as the team's roles' ids (team_roles lists them)." },
                    "title": { "type": "string", "description": "Its name, as people read it." },
                    "description": { "type": "string", "description": "One line: what it is for." },
                    "charter": { "type": "string", "description": "Its standing instructions: what it does and how, what it never does." },
                    "why": { "type": "string", "description": "Why the team needs it now: your user reads it before deciding." },
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "The files it may change: globs relative to its folder. Needed unless it is read-only." },
                    "readOnly": { "type": "boolean", "description": "It changes nothing (a reviewer, a researcher)." },
                    "worktree": { "type": "boolean", "description": "It works in a git worktree of its own: give one to each role that writes beside others." },
                    "kind": { "type": "string", "description": "A kind it shares tasks with (team_roles lists each role's kind)." },
                    "folder": { "type": "string", "description": "The team's folder it works in (a folder's id); absent: the home folder." },
                    "addFolders": { "type": "array", "items": { "type": "string" }, "description": "The team's other folders it may use as well." },
                    "model": { "type": "string", "description": "The model it usually runs on: opus, sonnet, haiku or fable." },
                    "effort": { "type": "string", "description": "Its usual effort: low, medium, high, xhigh or max." },
                    "permissionMode": { "type": "string", "enum": ["default", "acceptEdits", "plan"] },
                    "classes": { "type": "array", "items": { "type": "string", "enum": classes }, "description": "The kinds of task it usually takes." }
                },
                "required": ["id", "title", "description", "charter", "why"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "team_send".into(),
            title: Some("Write to another role".into()),
            description: "Write a message to another role of your team: a question, an \
                answer, a hand-over note. `to` is a role's id (team_roles lists them) or \
                \"lead\"; the lead may also write to \"all\". Mother Claude hands it to that \
                role's session at once when it runs (it reads it at its next step) and with \
                its next start when it does not: a message from the lead starts a stopped \
                role, anybody's starts the lead, and a worker's to a stopped worker waits \
                until that role next starts. Name the task it is about (task) when there is \
                one. At most 4,000 characters; point to a file or a task for more. Your user \
                reads the team's thread. The board stays the record of the work: progress and \
                results go there (task_update, task_done). The answer says who got it and who \
                gets it later, and why."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "to": { "type": "string", "description": "A role's id, \"lead\", or (the lead only) \"all\"." },
                    "message": { "type": "string", "description": "What you have to say, at most 4,000 characters." },
                    "task": { "type": ["integer", "string"], "description": "The number of the task it is about, when there is one." }
                },
                "required": ["to", "message"],
                "additionalProperties": false
            }),
            annotations: writes(),
        },
        ToolDef {
            name: "session_summary".into(),
            title: Some("What a role's session is doing".into()),
            description: "Lead only, read-only. What a role's session is doing now: running \
                or not, its activity, the task it holds, its last prompt and last message, \
                and its cost so far. It does not disturb the session; to write to it use \
                team_send."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "role": { "type": "string" } },
                "required": ["role"],
                "additionalProperties": false
            }),
            annotations: read_only(),
        },
    ]
}

/// How a session's model names a tool of Mother Claude's MCP server: the
/// plugin `mother-claude`, its server `mc` (docs/MCP.md).
pub use crate::mcp::plugin::TOOL_PREFIX;

/// The team tools by their full names, for a role session's
/// `--allowedTools`: Mother Claude decides who may do what on every call
/// ([`member`]), so a call needs no permission card. Exact names only,
/// never the server's name, which would allow every other tool of the
/// server too (the browser's among them).
pub fn allowed_tools() -> Vec<String> {
    definitions()
        .iter()
        .map(|d| format!("{TOOL_PREFIX}{}", d.name))
        .collect()
}

/// Register the team tools (`mcp::registry`, the "teams" line).
pub fn register(r: &mut Registry) {
    for def in definitions() {
        let tool: &'static str = match def.name.as_str() {
            "task_create" => "task_create",
            "task_list" => "task_list",
            "task_get" => "task_get",
            "task_claim" => "task_claim",
            "task_update" => "task_update",
            "task_done" => "task_done",
            "task_diff" => "task_diff",
            "task_review" => "task_review",
            "team_roles" => "team_roles",
            "team_status" => "team_status",
            "team_playbook" => "team_playbook",
            "team_goal" => "team_goal",
            "team_request_role" => "team_request_role",
            "team_propose_role" => "team_propose_role",
            "team_send" => "team_send",
            "session_summary" => "session_summary",
            other => {
                tracing::error!(tool = %other, "a team tool without a handler");
                continue;
            }
        };
        r.add(def, move |ctx: ToolCtx, args: Value| run(tool, ctx, args));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_defined_once_with_an_object_schema() {
        let defs = definitions();
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "task_create",
                "task_list",
                "task_get",
                "task_claim",
                "task_update",
                "task_done",
                "task_diff",
                "task_review",
                "team_roles",
                "team_status",
                "team_playbook",
                "team_goal",
                "team_request_role",
                "team_propose_role",
                "team_send",
                "session_summary"
            ]
        );
        for d in &defs {
            assert_eq!(d.input_schema["type"], "object", "{}", d.name);
            assert!(d.name.len() <= 64);
            assert!(d.description.len() > 60, "{}: say how to use it", d.name);
        }
        let mut r = Registry::default();
        register(&mut r);
        assert_eq!(r.len(), 16);
    }

    #[test]
    fn team_playbook_gives_a_steps_checklist() {
        use super::super::playbook::Step;
        let defs = definitions();
        let def = defs.iter().find(|d| d.name == "team_playbook").unwrap();
        assert_eq!(
            def.input_schema["properties"]["step"]["enum"],
            json!(Step::ALL.map(|s| s.as_str()))
        );
        assert_eq!(def.input_schema["required"], json!(["step"]));
        assert!(is_read_only("team_playbook"));
        // Text alone: a client may give the model only a structured answer.
        for step in Step::ALL {
            let out = team_playbook(&json!({ "step": step.as_str() })).unwrap();
            assert!(out.structured_content.is_none() && !out.is_error);
            assert_eq!(
                serde_json::to_value(&out.content).unwrap(),
                json!([{ "type": "text", "text": step.text() }])
            );
        }
        for asked in [json!({ "step": "deploy" }), json!({}), json!({ "step": 2 })] {
            let e = team_playbook(&asked).unwrap_err();
            assert_eq!(e.code, "invalid_arguments", "{asked}");
            assert!(
                e.message.ends_with("planning, task, review, finish."),
                "{}",
                e.message
            );
        }
    }

    #[test]
    fn a_role_session_may_call_exactly_the_team_tools() {
        let allowed = allowed_tools();
        assert_eq!(allowed.len(), definitions().len());
        assert!(allowed.contains(&"mcp__plugin_mother-claude_mc__task_list".to_string()));
        assert!(allowed.contains(&"mcp__plugin_mother-claude_mc__task_done".to_string()));
        for name in &allowed {
            let tool = name.strip_prefix(TOOL_PREFIX).unwrap_or_default();
            assert!(!tool.is_empty(), "{name}: never the whole server");
            assert!(
                tool.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{name}: an exact name, no pattern"
            );
            assert!(!tool.starts_with("browser_") && !tool.starts_with("mc_"));
        }
    }

    #[test]
    fn a_task_says_what_it_needs_and_finishes_with_concerns_and_evidence() {
        let defs = definitions();
        let schema = |n: &str| {
            defs.iter()
                .find(|d| d.name == n)
                .unwrap()
                .input_schema
                .clone()
        };
        let update = schema("task_update");
        assert_eq!(
            update["properties"]["need"]["enum"],
            json!(["context", "decision", "access"])
        );
        assert_eq!(update["properties"]["askUser"]["type"], "boolean");
        let patch: TaskPatch = serde_json::from_value(
            json!({ "blocked": "Which API?", "need": "decision", "askUser": true }),
        )
        .unwrap();
        assert_eq!(patch.need.as_deref(), Some("decision"));
        assert!(patch.ask_user);
        let done = schema("task_done");
        assert_eq!(
            done["properties"]["outcome"]["enum"],
            json!(["done", "doneWithConcerns", "failed"])
        );
        assert_eq!(done["properties"]["concerns"]["maxItems"], MAX_CONCERNS);
        let evidence = &done["properties"]["evidence"];
        assert_eq!(evidence["maxItems"], MAX_EVIDENCE);
        assert_eq!(evidence["items"]["required"], json!(["cmd"]));
        // The limit its description names.
        assert_eq!(super::super::board::EVIDENCE_TAIL_MAX, 2000);
        assert!(evidence["items"]["properties"]["tail"]["description"]
            .as_str()
            .unwrap()
            .contains("2,000 characters"));
    }

    #[test]
    fn the_lead_records_a_ruling_on_a_task_or_a_goal() {
        let defs = definitions();
        for name in ["task_update", "team_goal"] {
            let d = defs.iter().find(|d| d.name == name).unwrap();
            let r = &d.input_schema["properties"]["ruling"];
            assert_eq!(r["type"], "object", "{name}");
            assert_eq!(
                r["required"],
                json!(["decided", "why", "costIfWrong"]),
                "{name}"
            );
            assert!(d.description.contains("ruling"), "{name}: say when");
        }
        let patch: TaskPatch = serde_json::from_value(
            json!({ "ruling": { "decided": "REST", "why": "Fewer parts", "costIfWrong": "A day" } }),
        )
        .unwrap();
        let r = patch.ruling.unwrap();
        assert_eq!(
            (r.decided.as_str(), r.why.as_str(), r.cost_if_wrong.as_str()),
            ("REST", "Fewer parts", "A day")
        );
    }

    #[test]
    fn task_ids_read_as_numbers_or_digits() {
        assert_eq!(task_id(&json!({ "id": 12 })).unwrap(), 12);
        assert_eq!(task_id(&json!({ "id": "#7" })).unwrap(), 7);
        assert!(task_id(&json!({ "id": 0 })).is_err());
        assert!(task_id(&json!({ "id": "x" })).is_err());
        assert!(task_id(&json!({})).is_err());
    }
}
