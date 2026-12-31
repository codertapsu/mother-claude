//! The team tools of Mother Claude's MCP server (docs/TEAMS.md "Tools"):
//! `task_create`, `task_list`, `task_get`, `task_claim`, `task_update`,
//! `task_done`, `task_diff`, `task_review`, `team_roles`, `team_status`,
//! `team_playbook`, `team_goal`, `team_request_role`, `team_propose_role`,
//! `team_propose_team`, `team_send` and `session_summary`.
//!
//! Who may call them is decided by the calling session
//! ([`crate::mcp::Caller`]): it must be the lead or one of the role
//! sessions of a team, and its working folder (when known) inside that
//! team's project; anything else gets a `denied` result that says why.
//! Writing tasks, setting goals, sending work back, `team_request_role`,
//! asking for a role the team lacks (`team_propose_role`) or a team to work
//! for it (`team_propose_team`), writing to every role at once and
//! `session_summary` (read-only) are the lead's.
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
    goals_named, it_them, questions_named, suggestions_of, tasks_named, AcceptanceResult,
    AcceptanceStatus, Actor, BoardError, Evidence, FinalState, GoalChangeKind, GoalDraft,
    GoalPatch, GoalStatus, Outcome, QuestionDraft, RemoteWork, Ruling, SuggestionDraft, Task,
    TaskDraft, TaskPatch, TaskReport, TaskStatus, Wait, WaitKind, ANSWER_MAX, BRIEF_MAX, FILES_MAX,
    FILE_REF_MAX, GOAL_MAX, ITEM_MAX, MAX_CANNOT_VERIFY, MAX_CONCERNS, MAX_CRITERIA,
    MAX_DELIVERABLES, MAX_EVIDENCE, MAX_FINDINGS, NEEDS, NOTE_MAX, OPTION_MAX, PLAN_REF_MAX,
    QUESTION_MAX, REPORT_MAX, SUMMARY_MAX, TITLE_MAX, WHY_MAX,
};
use super::teams::{Binding, Team};
use super::templates::{RoleDef, TASK_CLASSES};
use crate::machines::code;
use crate::mcp::{Registry, ToolAnnotations, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::state::AppState;

mod schema;

pub use schema::*;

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
        if !crate::claude::paths::is_within_here(cwd, &folder) {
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

/// Each answer in an `acceptance` argument must name its status (a stored
/// board reads an unknown one as `notRun`; a request must never).
pub fn strict_acceptance(args: &Value) -> Result<(), String> {
    let Some(answers) = args.get("acceptance").and_then(Value::as_array) else {
        return Ok(());
    };
    for a in answers {
        let which = match a.get("item") {
            Some(i) => format!("Criterion {i}"),
            None => "An acceptance answer".to_string(),
        };
        match a.get("status") {
            Some(Value::String(s)) if AcceptanceStatus::parse(s).is_some() => {}
            None | Some(Value::Null) => {
                return Err(format!(
                    "{which}: give its status (passed, failed, blocked or notRun)."
                ))
            }
            Some(other) => {
                return Err(format!(
                    "{which}: {other} is not a status (passed, failed, blocked, notRun)."
                ))
            }
        }
    }
    Ok(())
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
        team: Option<String>,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        priority: Option<u8>,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        deliverables: Vec<String>,
        #[serde(default)]
        constraints: Vec<String>,
        #[serde(default)]
        packet_only: bool,
        #[serde(default)]
        goal_id: Option<u64>,
        #[serde(default)]
        depends_on: Vec<u64>,
        #[serde(default)]
        parent: Option<u64>,
    }
    let a: Args = parse(args)?;
    let named = |x: &Option<String>| x.as_deref().is_some_and(|s| !s.trim().is_empty());
    if !named(&a.role) && !named(&a.kind) && !named(&a.team) {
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
        team: a.team.filter(|t| !t.trim().is_empty()),
        for_team: None,
        class: a.class,
        priority: a.priority,
        files: a.files,
        deliverables: a.deliverables,
        constraints: a.constraints,
        packet_only: a.packet_only,
        model: None,
        goal_id: a.goal_id,
        depends_on: a.depends_on,
        parent: a.parent,
    };
    super::links::resolve(state, &m.team, &mut draft).map_err(ToolError::invalid)?;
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
    let mut out = json!({ "task": task.row() });
    if let Some(w) = &task.wait {
        let who = match task.goal_id {
            Some(g) => approver_of(state, &m.team, g),
            None => by_user.then(|| "your user".to_string()),
        };
        let merges = super::links::merges(state, &m.team);
        out["waits"] = json!(waits_note(&task, w, who.as_deref(), merges));
    }
    if let Some(why) = role_waits(state, &m, &task).await {
        out["roleWaits"] = json!(why);
    }
    // Its plan's shape: a long row of tasks is what a goal waits for.
    if m.binding.lead {
        let row = |b: &super::board::Board| super::timing::row_note(&b.tasks, task.id);
        if let Some(note) = state.teams.boards.read(&m.team.project, row) {
            out["row"] = json!(note);
        }
    }
    Ok(ToolOutput::json(out))
}

/// That the role ChatGPT runs which `task` is for stands still now, and until
/// when: its lead, that just gave it the task, may plan otherwise.
async fn role_waits(state: &AppState, m: &Member, task: &Task) -> Option<String> {
    let role = m.team.role(task.role.as_deref()?)?;
    if !m.binding.lead || !role.is_chatgpt() || task.status.ended() {
        return None;
    }
    if let Some(until) = super::stand_in::due(state, &m.team, role).await {
        return Some(format!(
            "ChatGPT's plan is used up {}: Claude has the {} role until then, and takes this. It \
             makes no pictures as ChatGPT does.",
            crate::chatgpt::fallback::until_words(until),
            role.title
        ));
    }
    let why = super::launcher::held_back(state, &m.team, role).await?;
    let why = why.trim_end_matches('.');
    Some(format!(
        "The {} role stands still: {why}. It takes this once it goes on.",
        role.title
    ))
}

/// What the writer of a task that waits is told: the lead, of its goal's
/// plan or the tasks it depends on (`merges`: whose work it merges too); a
/// worker, that it proposed it.
fn waits_note(t: &Task, w: &Wait, approver: Option<&str>, merges: bool) -> String {
    match (&w.kind, w.on.first()) {
        (WaitKind::Proposal, _) => format!(
            "It is a proposal: it waits until the lead or your user accepts it, and starts only \
             then. Go on with task {}.",
            t.parent.unwrap_or_default()
        ),
        (WaitKind::Goal, Some(g)) => waits_for_plan(*g, approver),
        (WaitKind::After, _) if w.ended.is_empty() => format!(
            "It starts by itself once {} {} done, as its goal comes after {}: Mother Claude \
             hands it out then.",
            goals_named(&w.on),
            if w.on.len() == 1 { "is" } else { "are" },
            it_them(w.on.len())
        ),
        (WaitKind::Deps, _) if w.ended.is_empty() => format!(
            "It starts by itself once {} {} done (accepted{}): Mother Claude hands it out then.",
            tasks_named(&w.on),
            if w.on.len() == 1 { "is" } else { "are" },
            if merges { ", and merged" } else { "" }
        ),
        (WaitKind::Merge, _) => format!(
            "It starts by itself once the work of {} is merged: Mother Claude finds your merge, \
             and hands it out then.",
            tasks_named(&w.on)
        ),
        (WaitKind::Team, _) => format!(
            "The {} team takes it next, as a goal on its own board: it plans the work, does it \
             and reviews it, then hands it over to you. Mother Claude tells you when it needs \
             you.",
            w.team.as_deref().unwrap_or("other")
        ),
        _ => w.text(),
    }
}

/// Who approves the plan of goal `g` of `team`, when that is not its lead.
fn approver_of(state: &AppState, team: &Team, g: u64) -> Option<String> {
    let goal = |b: &super::board::Board| b.goal(g).cloned();
    let goal = state.teams.boards.read(&team.project, goal)?;
    super::links::approver(&super::links::led_now(state, team), &goal)
}

/// What the lead is told of a task that waits for its goal's plan
/// (`approver`: who approves it, when that is not the lead).
fn waits_for_plan(goal: u64, approver: Option<&str>) -> String {
    let ask = format!("team_goal {{\"id\": {goal}, \"status\": \"active\"}}");
    match approver {
        Some(who) => format!(
            "It starts once {who} approves the plan of goal {goal}: ask for that once the \
             goal's task packets are written ({ask})."
        ),
        None => format!(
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
    let (task, goal) = state
        .teams
        .boards
        .read(&m.team.project, |board| {
            let task = board.get(id)?;
            // (The lead reads its goals with team_goal.)
            let mine = task.claimed_by.as_deref() == Some(m.session.as_str());
            let goal = task.review_of_goal.or(task.goal_id);
            // (Nor does one whose role is to come to it cold tell of it.)
            let goal = goal.filter(|_| (mine || !m.binding.lead) && !task.packet_only);
            Some((task.clone(), goal.and_then(|g| goal_of(board, task, g))))
        })
        .ok_or_else(|| board_error(BoardError::NotFound(id)))?;
    let mut out = json!({ "task": task });
    if let Some(goal) = goal {
        out["goal"] = goal;
    }
    Ok(ToolOutput::json(out))
}

/// A goal of `team` as an answer that changed it says it: in short, with its
/// tasks counted (`team_goal` with its id alone has it whole, as `task_get`
/// has a task: whoever changed it knows what it wrote).
fn goal_in(state: &AppState, team: &Team, goal: &super::board::Goal) -> super::board::GoalRow {
    let row = |b: &super::board::Board| b.goal_row(goal);
    state.teams.boards.read(&team.project, row)
}

/// Goal `g` as `task_get` gives it with a task of it, whose packet quotes it
/// in short: its brief whole and, with the review of its whole change, the
/// verdicts that one has had.
fn goal_of(board: &super::board::Board, task: &Task, g: u64) -> Option<Value> {
    let g = board.goal(g)?;
    let mut out = json!({ "id": g.id, "title": g.title, "status": g.status, "brief": g.brief });
    if let Some(p) = &g.plan_ref {
        out["planRef"] = json!(p);
    }
    let verdicts = g.review.as_ref().map(|r| &r.verdicts);
    if let Some(v) = verdicts.filter(|v| task.review_of_goal.is_some() && !v.is_empty()) {
        out["verdicts"] = json!(v);
    }
    Some(out)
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
    // Where its work starts, should this be a new claim, and what brings
    // its worktree there: read in the role's checkout here, or there for a
    // role in place on another computer (the claim it relayed says).
    let open = state.teams.boards.read(&m.team.project, |b| {
        b.get(id).filter(|t| t.status == TaskStatus::Todo).cloned()
    });
    let role = m.team.role(&m.binding.role);
    let begin = match (&m.remote, role, &open) {
        (None, Some(role), Some(t)) => super::work::begin_of(state, &m.team, role, t)
            .await
            .map_err(|e| ToolError::new("not_now", format!("Not now: {e}.")))?,
        (Some(r), Some(role), _) => r.start.clone().map(|head| super::board::Begin {
            base: Some(head),
            shared: !role.worktree,
            start: None,
        }),
        _ => None,
    };
    let change = state
        .teams
        .boards
        .mutate(&m.team.project, |board| {
            let now = now_ms();
            let mut c = board.claim(id, &who, &roles, now)?;
            if let Some(begin) = begin.filter(|_| !c.kinds.is_empty()) {
                if let Some(t) = board.begin(id, &m.session, begin, now) {
                    c.task = t;
                }
            }
            Ok(c)
        })
        .map_err(board_error)?;
    audit(state, &m, "claim", id);
    let task = change.task.clone();
    if !change.kinds.is_empty() {
        super::delegation::on_change(state, &m.team.id, change).await;
    }
    let mut out = json!({ "task": task });
    if let Some(first) = super::launcher::first_words(&task) {
        out["first"] = json!(first);
    }
    Ok(ToolOutput::json(out))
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
    let accepted = change.is(super::board::ChangeKind::Done);
    let aside = change.is(super::board::ChangeKind::Aside);
    let moved = (change.before != task.status).then_some(task.status);
    if !change.kinds.is_empty() {
        super::delegation::on_change(state, &m.team.id, change).await;
    }
    super::delegation::on_changes(state, &m.team.id, settled).await;
    // As it is now: accepted, its work may have been found merged.
    let task = state
        .teams
        .boards
        .read(&m.team.project, |b| b.get(id).cloned())
        .unwrap_or(task);
    let mut out = json!({ "task": task.row() });
    if args.get("role").is_some_and(Value::is_string) {
        if let Some(why) = role_waits(state, &m, &task).await {
            out["roleWaits"] = json!(why);
        }
    }
    let holds = task.claimed_by.as_deref() == Some(m.session.as_str());
    if let Some(w) = task.aside().filter(|_| aside && holds) {
        let until = w.until.map(super::board::clock).unwrap_or_default();
        let sees = w.for_user.as_ref().map_or_else(String::new, |line| {
            format!(
                " Your user reads this under What needs you, and may have you look again sooner: \
                 «{line}». (Is it done already? Send forUser \"\".)"
            )
        });
        let now = match (others_of(state, &m, id), w.take_next) {
            (Some(others), _) => {
                format!("Go on with {others} now: Mother Claude hands this one")
            }
            (None, true) => "End your turn now: Mother Claude hands you your next task when there \
                             is one, and this one"
                .to_string(),
            (None, false) => "End your turn now: Mother Claude hands it".to_string(),
        };
        out["next"] = json!(format!(
            "Set aside until {until}.{sees} {now} back to you then, with your note, in this \
             conversation."
        ));
    }
    if let Some(merge) = to_merge_next(state, &m, id).filter(|_| accepted) {
        out["next"] = json!(merge);
    }
    // What follows on the board of the team it is for.
    let there = task.team.as_ref().and_then(|t| Some((&t.label, t.goal?)));
    if let Some((label, goal)) = there {
        let follows = match moved {
            Some(TaskStatus::Cancelled) => Some("is cancelled with it"),
            Some(TaskStatus::Todo) => Some("is open again, with your note"),
            _ => None,
        };
        if let Some(what) = follows {
            out["next"] = json!(format!("Goal {goal} of the {label} team {what}."));
        }
    }
    Ok(ToolOutput::json(out))
}

/// What the caller can work on besides task `id` (0: all it has), named: it
/// looked at that one in between, or took the other while that was set aside.
fn others_of(state: &AppState, m: &Member, id: u64) -> Option<String> {
    let read = |b: &super::board::Board| super::launcher::works_on_too(b, &m.session, id);
    state.teams.boards.read(&m.team.project, read)
}

/// What the caller does now that it is done with task `id`: the other one it
/// has, or else `alone`.
fn done_with(state: &AppState, m: &Member, id: u64, alone: &str) -> String {
    match others_of(state, m, id) {
        Some(others) => format!("Go on with {others} now."),
        None => alone.to_string(),
    }
}

/// What the lead that just accepted task `id` does with its work, when that
/// waits to be merged ([`super::merged::words`]).
fn to_merge_next(state: &AppState, m: &Member, id: u64) -> Option<String> {
    if !m.binding.lead {
        return None;
    }
    state.teams.boards.read(&m.team.project, |b| {
        b.get(id).and_then(|t| super::merged::words(&m.team, b, t))
    })
}

/// What a role with nothing else to do is told as it has done something.
const WAIT_FOR_NEXT: &str = "Wait for Mother Claude's next message.";
/// … and as it hands in a task.
const WAIT: &str = "Wait for Mother Claude's next message; do not start other work on your own.";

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
        #[serde(default)]
        acceptance: Vec<AcceptanceResult>,
    }
    strict_acceptance(&args).map_err(ToolError::invalid)?;
    let a: Args = parse({
        let mut a = args.clone();
        if let Some(o) = a.as_object_mut() {
            o.remove("id");
        }
        a
    })?;
    let who = actor(&m);
    let rule = m.team.review_rule();
    // `done` needs each acceptance criterion passed once the caller's
    // conversation was told so: never a rule a running role has not heard.
    let strict = super::charter::knows_acceptance(m.team.slot(&m.binding.role).charter_rev);
    // Where its work ended: the checkout here of the role it is for (a
    // role elsewhere brought its commit back: `set_remote`). The holder of
    // a task in its own worktree commits its work first: its review reads
    // commits.
    let held = state
        .teams
        .boards
        .read(&m.team.project, |b| b.get(id).cloned());
    let holder = held
        .as_ref()
        .is_some_and(|t| t.claimed_by.as_deref() == Some(m.session.as_str()));
    let of_role = held
        .as_ref()
        .and_then(|t| t.role.as_deref())
        .and_then(|r| m.team.role(r))
        .filter(|_| m.remote.is_none())
        // (Its role's checkout is at another task's work once it was handed
        // one, unless its session finishes this one itself: what this one's
        // was is on the board.)
        .filter(|r| {
            let shown = |b: &super::board::Board| b.shown_by(id, &r.id);
            r.lead || holder || state.teams.boards.read(&m.team.project, shown)
        });
    let end = match of_role {
        Some(role) => super::work::end_of(state, &m.team, role).await,
        None => None,
    };
    let finishes = holder && a.outcome != Outcome::Failed;
    if let Some(end) = end.as_ref().filter(|_| finishes) {
        if let Some(what) = end.under_way_own() {
            let text = super::lines::end_first(what);
            return Err(ToolError::new("under_way", text));
        }
        if let Some(s) = end.uncommitted_own() {
            return Err(ToolError::new("uncommitted", super::work::commit_first(s)));
        }
    }
    // Whether its work holds the code it was to start from, and where that
    // came in — what the task changed starts there; work that lacks it was
    // written, and checked, without what the team merged since — and what
    // other work it holds, which is no part of it, whatever way it came in.
    let mut began = None;
    let mut along = Vec::new();
    if let (
        Some(t),
        Some(role),
        Some(super::work::End::Read {
            state: s,
            own: true,
        }),
    ) = (&held, of_role.filter(|_| m.team.merges()), &end)
    {
        let head = s.head.as_deref();
        let holds = match head {
            Some(head) => super::work::holds(state, &m.team, role, t, head).await,
            None => None,
        };
        if let (Some(holds), Some(head)) = (holds, head) {
            use super::lines::{bring_in_first, move_off_first, CameIn};
            if finishes && !holds.carries.is_empty() {
                let text = move_off_first(&holds);
                let _ = state.teams.boards.mutate(&m.team.project, |b| {
                    Ok::<_, BoardError>(b.moves_off(id, head, holds.commands))
                });
                return Err(ToolError::new("carries", text));
            }
            match (&holds.came_in, &t.start) {
                (Some(CameIn::At(base)), _) => began = Some((base.clone(), false)),
                (Some(CameIn::Missing), Some(start)) if finishes => {
                    let text = bring_in_first(start, &holds);
                    let _ = state.teams.boards.mutate(&m.team.project, |b| {
                        Ok::<_, BoardError>(b.still_to_run(id, holds.commands))
                    });
                    return Err(ToolError::new("behind", text));
                }
                // Failed, or finished by somebody else, without it: all it
                // did since it was handed out.
                (Some(CameIn::Missing), Some(start)) => {
                    began = Some((start.from.clone(), true));
                }
                _ => {}
            }
            along = holds.along;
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
    // What its work changed, read by Mother Claude between the commits the
    // board keeps once this task_done recorded where it ended (the same
    // calls on a copy) — read before the board takes it, so its review's
    // packet and the lead's notice already say so.
    // …and the files it names to deliver, checked as its work ends.
    let (changed, delivered) = match &held {
        Some(t) => {
            let mut after = t.clone();
            if let Some(super::work::End::Read { state: s, own }) = &end {
                after.end_work_here(s.head.clone(), s.is_dirty(), !own);
            }
            if let Some((base, anyway)) = &began {
                after.began_at(base, *anyway);
            }
            if let Some(w) = &work {
                after.end_work_from(w);
                after.remote = Some(w.clone());
            }
            (
                super::work::changed_of(state, &m.team, &after).await,
                super::work::delivered_of(state, &m.team, &after, end.as_ref()).await,
            )
        }
        None => (None, Vec::new()),
    };
    let report = TaskReport {
        summary: a.summary,
        branch,
        changed_files: a.changed_files,
        gate_passed: a.gate_passed,
        concerns: a.concerns,
        evidence: a.evidence,
        acceptance: a.acceptance,
        changed,
        delivered,
    };
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&m.team.project, |board| {
            let mut c = board.finish_as(id, report, a.outcome, strict, &rule, &who, now_ms())?;
            if let Some(super::work::End::Read { state: s, own }) = &end {
                if let Some(t) = board.end_work(id, s.head.clone(), s.is_dirty(), !own) {
                    c.task = t;
                }
            }
            if let Some((base, anyway)) = &began {
                if let Some(t) = board.began_at(id, base, *anyway) {
                    c.task = t;
                }
            }
            if !along.is_empty() {
                if let Some(t) = board.keep_along(id, along) {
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
            let g = task.gate.as_ref();
            let place = match g.is_some_and(|g| g.split()) || task.remote.is_some() {
                true => "on your work",
                false => "in your worktree",
            };
            let alone = "Wait for Mother Claude's next message; do not start other work on your \
                         own, nor change your worktree.";
            format!(
                "Mother Claude runs {} {place} first: a failure comes back to you with its \
                 output; once it passes, {then}. {}",
                g.map(|g| g.named()).unwrap_or_default(),
                done_with(state, &m, id, alone)
            )
        }
        (TaskStatus::Review, Some(st)) => format!(
            "It goes to review: stage {}, by {}; sent back, it comes back to you with the \
             findings. {}",
            st.stage,
            st.who(),
            done_with(state, &m, id, WAIT)
        ),
        (TaskStatus::Review, None) => format!(
            "It waits for the lead's review. {}",
            done_with(state, &m, id, WAIT)
        ),
        _ => done_with(state, &m, id, WAIT_FOR_NEXT),
    };
    let mut out = json!({ "task": task.row(), "next": next });
    // What Mother Claude read of its work, which its reviewer hears too: how
    // much changed, what of it outside the files its packet names, and what it
    // delivers.
    if let Some(r) = &task.result {
        if let Some(c) = &r.changed {
            out["changed"] = json!(super::board::Changed {
                names: Vec::new(),
                from: Vec::new(),
                ..c.clone()
            });
        }
        if !r.delivered.is_empty() {
            out["delivered"] = json!(r.delivered);
        }
    }
    if let Some(w) = &task.remote {
        out["yourWork"] = json!(match (&w.branch, &w.note) {
            _ if w.in_place => stays_there(w),
            (Some(b), _) => format!(
                "Your work is the branch {b} on the lead's computer now (it is never checked \
                 out or merged there: the lead reviews it). Keep working in your worktree: \
                 finishing this task again moves the branch forward, and another task gets a \
                 branch of its own."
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
        #[serde(default)]
        team: Option<String>,
    }
    let a: Args = parse(args.clone())?;
    let team = match &a.team {
        Some(name) => led_team(state, &m, name)?,
        None => m.team.clone(),
    };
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
        (Some(_), None) => super::work::task_diff(state, &team, task_id(&args)?, &asked).await,
        (None, Some(g)) => {
            let g = goal_id(&json!({ "id": g }))?;
            super::work::goal_diff(state, &team, g, &asked).await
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
    let of_team = args.get("team").and_then(Value::as_str);
    let id = match (goal, of_team) {
        (Some(_), _) => 0,
        (None, None) => task_id(&args)?,
        (None, Some(_)) => {
            return Err(ToolError::invalid(
                "Of another team's work you review a goal's whole change: name it (goal).",
            ))
        }
    };
    let draft: super::board::VerdictDraft = parse({
        let mut a = args.clone();
        if let Some(o) = a.as_object_mut() {
            o.remove("id");
            o.remove("goal");
            o.remove("team");
        }
        a
    })?;
    if let (Some(name), Some(g)) = (of_team, goal) {
        let team = led_team(state, &m, name)?;
        let goal = super::links::review(state, &m.team, &team, g, draft)
            .await
            .map_err(ToolError::invalid)?;
        audit_goal(state, &m, "team_review", g);
        let approved = goal.review.as_ref().map(|r| r.state) == Some(FinalState::Approved);
        let next = match (approved, goal.from.as_ref().map(|f| f.task)) {
            (true, Some(task)) => {
                format!("Its lead finishes it there and closes it; then your task {task} is done.")
            }
            _ => "Its lead writes the fix tasks it needs, and Mother Claude asks you again once \
                  they have ended."
                .to_string(),
        };
        return Ok(ToolOutput::json(
            json!({ "team": team.label, "goal": goal_in(state, &team, &goal), "next": next }),
        ));
    }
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
        (TaskStatus::Done, _) => match to_merge_next(state, &m, task.id) {
            Some(merge) => format!("Task {} is done. {merge}", task.id),
            None => format!("Task {} is done.", task.id),
        },
        (TaskStatus::Todo, _) if task.wants_fresh() => format!(
            "Task {} was sent back {}: a new session of its role takes it over with your \
             findings; its review resumes at this stage when it is done again.",
            task.id,
            super::board::times(task.review.as_ref().map_or(0, |r| r.round))
        ),
        (TaskStatus::Todo, _) if task.team.is_some() => format!(
            "Task {} goes back to {} with your findings: its goal is open again there, and the \
             review resumes at this stage once that team hands its work over again.",
            task.id,
            task.for_whom().unwrap_or_default()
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
            "Task {} waits for the lead's ruling: {} did not get it through review in {} rounds.",
            task.id,
            match &task.team {
                Some(t) => t.named(),
                None => "its role's session and new sessions".into(),
            },
            st.round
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
        // (Its review task has ended with its verdict.)
        false => format!("{next} {}", done_with(state, &m, 0, WAIT_FOR_NEXT)),
    };
    Ok(ToolOutput::json(json!({
        "task": task.row(),
        "verdict": task.verdicts.last().map(super::board::verdict_line),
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
    let next = match m.binding.lead {
        true => next,
        // (Its review task has ended with its verdict.)
        false => format!("{next} {}", done_with(state, &m, 0, WAIT_FOR_NEXT)),
    };
    Ok(ToolOutput::json(json!({
        "goal": goal.id,
        "verdict": goal.review.as_ref().and_then(|r| r.verdicts.last()).map(super::board::verdict_line),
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
    let mut out = json!({
        "you": {
            "role": m.binding.role,
            "lead": m.binding.lead,
            "sessionName": m.team.session_name(&m.binding.role),
            "computer": m.remote.as_ref().map(|r| r.machine_name.clone()),
        },
        "project": m.team.project,
        "roles": roles,
        "integration": m.team.template.integration,
    });
    // The teams that work for this one, which its lead gives tasks to, and
    // the one it works for.
    let led = super::links::led_teams(state, &m.team.id);
    if m.binding.lead && !led.is_empty() {
        let rows = led.iter().map(|t| {
            json!({
                "team": t.label,
                "does": t.template.description,
                "owns": t.led_by.as_ref().map(|l| l.owns.clone()),
                "inACopyOfThisProject": super::links::in_a_copy(t),
                "stopped": t.stopped,
                "paused": t.paused.is_some(),
            })
        });
        out["teams"] = json!(rows.collect::<Vec<_>>());
    }
    // The ones its template names that nobody has started.
    let missing = view.team_slots.iter().filter(|s| s.started.is_none());
    let missing: Vec<&super::templates::TeamSlot> = missing.map(|s| &s.slot).collect();
    if m.binding.lead && !missing.is_empty() {
        out["teamsNotStarted"] = json!(missing);
    }
    if m.binding.lead && !m.team.template.shared.is_empty() {
        out["shared"] = json!(m.team.template.shared);
    }
    if let Some(by) = &view.led_by {
        // Whom its lead may write to there, and beside it.
        let beside = super::links::led_teams(state, &by.by.team).into_iter();
        let beside = beside.filter(|t| t.id != m.team.id).map(|t| t.label);
        out["worksFor"] = json!({
            "team": by.by.label,
            "owns": by.by.owns,
            "beside": beside.collect::<Vec<_>>(),
        });
    }
    Ok(ToolOutput::json(out))
}

/// The answers a role waits for, for its lead: whose, and since when (epoch ms);
/// nothing while it waits for none.
fn awaits_of(r: &super::teams::RoleView) -> Option<Vec<Value>> {
    let of = |a: &crate::mcp::sessions::later::Awaited| json!({ "session": a.name, "computer": a.computer, "since": a.since });
    (!r.awaits.is_empty()).then(|| r.awaits.iter().map(of).collect())
}

async fn team_status(state: &AppState, m: Member, args: Value) -> Result<ToolOutput, ToolError> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Args {
        team: Option<String>,
    }
    let a: Args = parse(if args.is_null() { json!({}) } else { args })?;
    if let Some(name) = a.team.filter(|t| !t.trim().is_empty()) {
        let team = led_team(state, &m, &name)?;
        return Ok(ToolOutput::json(led_status(state, &team).await));
    }
    // What the lead merged a moment ago is no move of its own any more.
    if m.binding.lead && !m.team.stopped {
        super::merged::follow(state, &m.team, now_ms()).await;
    }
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
                "awaits": awaits_of(r),
            })
        })
        .collect();
    // What is the caller's to do next (docs/TEAMS.md "Whose move it is").
    let yours: Vec<Value> = super::moves::all(state, &m.team)
        .into_iter()
        .filter(|mv| mv.is_for(&m.binding.role, m.binding.lead))
        .map(|mv| {
            let mut v = json!({ "what": mv.what, "since": mv.since });
            if let Some(g) = mv.goal {
                v["goal"] = json!(g);
            }
            if let Some(t) = mv.task {
                v["task"] = json!(t);
            }
            v
        })
        .collect();
    let mut out = json!({
        "yourMoves": yours,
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
    if m.binding.lead && !view.team_requests.is_empty() {
        let asked = view.team_requests.iter().map(|r| {
            json!({
                "request": r.id,
                "team": r.slot.id,
                "title": r.slot.title,
                "askedAt": r.created_at,
            })
        });
        out["teamRequests"] = json!(asked.collect::<Vec<_>>());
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

/// A team that works for the caller's, by its label (or id): its lead's
/// alone to look into.
fn led_team(state: &AppState, m: &Member, name: &str) -> Result<Team, ToolError> {
    lead_only(&m.binding, "Looking into a team that works for this one")?;
    let mut draft = TaskDraft {
        team: Some(name.trim().to_string()),
        ..Default::default()
    };
    super::links::resolve(state, &m.team, &mut draft).map_err(ToolError::invalid)?;
    draft
        .for_team
        .and_then(|t| state.teams.get(&t.id))
        .ok_or_else(|| ToolError::invalid(format!("No team {name:?} works for this one.")))
}

/// A team that works for the caller's, as it stands: what its goals and its
/// roles are at, and whose move each is.
async fn led_status(state: &AppState, team: &Team) -> Value {
    let view = super::teams::view(state, team).await;
    let goals: Vec<_> = state.teams.boards.read(&team.project, |b| b.goal_rows());
    let (mut shown, ended): (Vec<_>, Vec<_>) = goals.into_iter().partition(|g| !g.status.ended());
    shown.extend(ended.into_iter().take(ENDED_GOALS_SHOWN));
    let roles = view.roles.iter().map(|r| {
        json!({ "role": r.id, "state": r.state, "currentTask": r.current_task,
                "waitReasons": r.wait_reasons })
    });
    json!({
        "team": team.label,
        "stopped": team.stopped,
        "paused": team.paused.is_some(),
        "goals": shown,
        "board": view.counts,
        "roles": roles.collect::<Vec<_>>(),
        "moves": super::moves::all(state, team),
    })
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
        ask: Option<Vec<QuestionDraft>>,
        withdraw: Option<Vec<u64>>,
        after: Option<Vec<u64>>,
        suggestions: Option<Vec<SuggestionDraft>>,
    }
    let id = match args.get("id") {
        None | Some(Value::Null) => None,
        Some(_) => Some(goal_id(&args)?),
    };
    if let Some(name) = args.get("team").and_then(Value::as_str) {
        let team = led_team(state, &m, name)?;
        return led_goal(state, &m, &team, id, args).await;
    }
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
    if a.ask.is_some() || a.withdraw.is_some() {
        let Some(id) = id else {
            return Err(ToolError::invalid(
                "Questions are asked on a goal that is set: set the goal first (team_goal \
                 without id), then ask with its id.",
            ));
        };
        let other = a.title.is_some()
            || a.brief.is_some()
            || a.status.is_some()
            || a.plan_ref.is_some()
            || a.report.is_some()
            || a.ruling.is_some()
            || a.pull_request.is_some()
            || a.after.is_some()
            || a.suggestions.is_some();
        if other {
            return Err(ToolError::invalid(
                "Ask or withdraw questions in a call of their own (team_goal {\"id\": …, \
                 \"ask\": […]}), and change the goal in another.",
            ));
        }
        let change = state
            .teams
            .boards
            .mutate(&project, |b| {
                b.ask_questions(
                    id,
                    a.ask.unwrap_or_default(),
                    a.withdraw.unwrap_or_default(),
                    &who,
                    now_ms(),
                )
            })
            .map_err(board_error)?;
        let goal = change.goal.clone();
        let asked: Vec<u64> = change
            .questions
            .iter()
            .copied()
            .filter(|q| goal.questions.iter().any(|x| x.id == *q && x.is_open()))
            .collect();
        let withdrawn: Vec<u64> = change
            .questions
            .iter()
            .copied()
            .filter(|q| !asked.contains(q))
            .collect();
        let unasked = change.is(GoalChangeKind::Unasked);
        heard(id);
        audit_goal(state, &m, "questions", id);
        super::delegation::on_goal_change(state, &m.team.id, change).await;
        let mut said = Vec::new();
        if !asked.is_empty() {
            said.push(format!(
                "Your user is asked ({}) on their phone and their desktop; you hear each answer \
                 as it comes. Plan on meanwhile what does not depend on them.",
                questions_named(&asked)
            ));
        }
        if unasked {
            said.push(
                "The approval you asked for its plan waits for their answers: ask for it again \
                 once they are in."
                    .into(),
            );
        }
        if !withdrawn.is_empty() {
            said.push(format!("Withdrawn: {}.", questions_named(&withdrawn)));
        }
        return Ok(ToolOutput::json(
            json!({ "goal": goal_in(state, &m.team, &goal), "note": said.join(" ") }),
        ));
    }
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
        if a.suggestions.is_some() {
            return Err(ToolError::invalid(
                "Suggestions go with a goal's close (status done, with its report).",
            ));
        }
        let draft = GoalDraft {
            title: a.title.unwrap_or_default(),
            brief: a.brief.unwrap_or_default(),
            plan_ref: a.plan_ref,
            status: a.status,
            after: a.after.unwrap_or_default(),
            from: None,
        };
        let asked_active = a.status == Some(GoalStatus::Active);
        let rule = super::delegation::goal_rule(state, &m.team, None, a.status, false).await;
        let change = state
            .teams
            .boards
            .mutate(&project, |b| b.create_goal(draft, &who, &rule, now_ms()))
            .map_err(board_error)?;
        let goal = change.goal.clone();
        let order = state
            .teams
            .boards
            .read(&project, |b| b.order_words(&change));
        heard(goal.id);
        audit_goal(state, &m, "create", goal.id);
        super::delegation::on_goal_change(state, &m.team.id, change).await;
        let mut out = json!({ "goal": goal_in(state, &m.team, &goal) });
        let mut said = Vec::new();
        if asked_active && goal.status == GoalStatus::Planning {
            said.push(format!(
                "Your user approves this team's plans, so a new goal starts in planning: write \
                 its task packets (goalId {}), then ask for the plan's approval (team_goal \
                 {{\"id\": {}, \"status\": \"active\"}}).",
                goal.id, goal.id
            ));
        }
        said.extend(order);
        if !said.is_empty() {
            out["note"] = json!(said.join(" "));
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
        // The lead's own plan: it names no revision.
        plan_rev: None,
        after: a.after,
        suggestions: a.suggestions,
    };
    // What the lead would change in its team: only a change the team would
    // take waits for the user, so each is checked against its template
    // first (the board checks the rest as it takes the close).
    let suggested = patch.suggestions.as_deref().unwrap_or_default();
    if !suggested.is_empty() {
        if patch.status != Some(GoalStatus::Done) {
            return Err(ToolError::invalid(
                "Suggestions go with the goal's close (status done, with its report).",
            ));
        }
        let parsed = suggestions_of(suggested).map_err(board_error)?;
        for (k, s) in parsed.iter().enumerate() {
            super::suggestions::check(&m.team, s)
                .map_err(|e| ToolError::invalid(format!("Suggestion {}: {e}", k + 1)))?;
        }
    }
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
    let ordered = patch.after.is_some();
    let rule = super::delegation::goal_rule(state, &m.team, Some(id), patch.status, ordered).await;
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&project, |b| {
            b.update_goal(id, patch, &who, &rule, now_ms())
        })
        .map_err(board_error)?;
    let goal = change.goal.clone();
    let order = state
        .teams
        .boards
        .read(&project, |b| b.order_words(&change));
    let cancelled: Vec<u64> = change.tasks.iter().map(|c| c.task.id).collect();
    let approved = change.is(GoalChangeKind::Status)
        && change.before == GoalStatus::Planning
        && goal.status == GoalStatus::Active;
    let closed = change.is(GoalChangeKind::Status) && goal.status == GoalStatus::Done;
    let suggested = change.is(GoalChangeKind::Suggested);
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
    let mut out = json!({ "goal": goal_in(state, &m.team, &goal) });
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
    let mut said = Vec::new();
    // How Mother Claude found its finish step: that a push lacks the approved
    // commit is refused nowhere, so its lead hears it here.
    if let Some(f) = goal.finish.as_ref().filter(|_| closed) {
        said.push(format!("Closed: {}.", super::board::finish_line(f)));
    }
    if suggested {
        said.push(
            "Your suggestions wait for your user on the goal: they change the team only if your \
             user applies them, and you hear of nothing until then."
                .to_string(),
        );
    }
    if asked_active && goal.status == GoalStatus::Planning {
        let who = super::links::approver(&super::links::led_now(state, &m.team), &goal);
        let who = who.unwrap_or_else(|| "your user".into());
        let whose = match goal.from {
            Some(_) => "this goal's plan",
            None => "this team's plans",
        };
        let who_does = format!("{}{} approves {whose}", who[..1].to_uppercase(), &who[1..]);
        said.push(match goal.asked_at {
            Some(_) => format!(
                "{who_does}: the plan of goal {id} waits for their approval, and its tasks start \
                 once they give it. You hear of their answer: nothing to do meanwhile."
            ),
            None => format!(
                "{who_does}, so goal {id} is open again in planning: write the task packets it \
                 needs, then ask for the plan's approval (team_goal {{\"id\": {id}, \"status\": \
                 \"active\"}})."
            ),
        });
    }
    said.extend(order);
    if !said.is_empty() {
        out["note"] = json!(said.join(" "));
    }
    Ok(ToolOutput::json(out))
}

/// `team_goal {team, id}`: the leading lead reads a goal of a team that
/// works for its own, or answers what it waits for — its plan's approval,
/// its questions — or passes that on to the user (`links::answer`).
async fn led_goal(
    state: &AppState,
    m: &Member,
    team: &Team,
    id: Option<u64>,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    #[derive(Deserialize)]
    struct AnswerArg {
        question: u64,
        #[serde(default)]
        picked: Vec<u8>,
        #[serde(default)]
        text: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Args {
        #[serde(rename = "team")]
        _team: String,
        #[serde(rename = "id")]
        _id: Option<Value>,
        status: Option<GoalStatus>,
        plan_rev: Option<String>,
        note: Option<String>,
        answers: Option<Vec<AnswerArg>>,
        #[serde(default)]
        ask_user: bool,
    }
    use super::links::Answer;
    let Some(id) = id else {
        return Err(ToolError::invalid(format!(
            "Name the goal (id): team_status {{\"team\": \"{}\"}} lists them. That team's work \
             is given as a task (task_create with team), never as a goal set here.",
            team.label
        )));
    };
    let a: Args = parse(args).map_err(|e| {
        ToolError::invalid(format!(
            "{} Of another team's goal you only read it, approve its plan (status active, \
             planRev), send it back (note), answer its questions (answers) or pass what it waits \
             for on to your user (askUser). Change what it is to do on your own task for it.",
            e.message
        ))
    })?;
    let note = a.note.filter(|n| !n.trim().is_empty());
    let picked: Vec<Option<Answer>> = vec![
        a.status.map(|_| Answer::Approve {
            plan_rev: a.plan_rev,
        }),
        note.map(|note| Answer::SendBack { note }),
        a.answers.map(|all| {
            let one = |x: AnswerArg| {
                let draft = super::board::AnswerDraft {
                    picked: x.picked,
                    text: x.text,
                };
                (x.question, draft)
            };
            Answer::Questions(all.into_iter().map(one).collect())
        }),
        a.ask_user.then_some(Answer::PassOn),
    ];
    if a.status.is_some_and(|s| s != GoalStatus::Active) {
        return Err(ToolError::invalid(
            "status active approves its plan; note sends it back. To drop the work, cancel your \
             task for it.",
        ));
    }
    let mut given = picked.into_iter().flatten();
    let (answer, more) = (given.next(), given.next());
    if more.is_some() {
        return Err(ToolError::invalid(
            "One answer at a time: approve it (status), send it back (note), answer its \
             questions (answers) or pass it on (askUser).",
        ));
    }
    let Some(answer) = answer else {
        // Only read: its brief, its plan's revision, its tasks' packets.
        let goal = state.teams.boards.read(&team.project, |b| {
            let tasks = b.tasks.iter().filter(|t| t.goal_id == Some(id));
            let packets = tasks.map(|t| {
                json!({ "id": t.id, "title": t.title, "status": t.status, "for": t.for_whom(),
                        "class": t.class, "priority": t.priority,
                        "goal": t.goal, "acceptance": t.acceptance,
                        "files": t.files, "constraints": t.constraints,
                        "dependsOn": t.depends_on })
            });
            let packets: Vec<Value> = packets.collect();
            b.goal(id).map(|g| (b.shown_goal(g), packets))
        });
        let (goal, tasks) = goal.ok_or_else(|| board_error(BoardError::NoGoal(id)))?;
        let yours = super::links::asks_leader(team, &goal);
        return Ok(ToolOutput::json(json!({
            "team": team.label, "goal": goal, "tasks": tasks, "yoursToAnswer": yours,
        })));
    };
    let what = match &answer {
        Answer::Approve { .. } => "approve",
        Answer::SendBack { .. } => "send_back",
        Answer::Questions(_) => "answer",
        Answer::PassOn => "pass_on",
    };
    let goal = super::links::answer(state, &m.team, team, id, answer)
        .await
        .map_err(ToolError::invalid)?;
    audit_goal(state, m, &format!("team_{what}"), id);
    Ok(ToolOutput::json(
        json!({ "team": team.label, "goal": goal_in(state, team, &goal) }),
    ))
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
    if team.paused.is_some() {
        return Ok(ToolOutput::json(json!({
            "role": role.id,
            "state": "waiting",
            "reasons": ["The team is paused."],
            "note": "Mother Claude starts it once the team goes on.",
        })));
    }
    let running = super::launcher::running_workers(state).await;
    let next = super::launcher::due(state, team, &role);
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

/// `team_propose_team`: the lead asks for a team that works for its own
/// (docs/TEAMS.md "A team the lead asks for"). It starts nothing.
async fn team_propose_team(
    state: &AppState,
    m: Member,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    lead_only(&m.binding, "Asking for a team")?;
    for (key, what) in [
        ("machine", "The computer a team works on"),
        ("account", "The account a team runs under"),
        ("project", "The folder a team works in"),
        ("permissionMode", "Running without permission prompts"),
        ("budgetUsd", "A team's budget"),
    ] {
        if args.get(key).is_some() {
            return Err(ToolError::new(
                "denied",
                format!(
                    "{what} is your user's to choose as they start it: ask without it, and say \
                     in why what the team needs."
                ),
            ));
        }
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Args {
        id: String,
        why: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        template: Option<String>,
        #[serde(default)]
        owns: Option<Vec<String>>,
        #[serde(default)]
        mount: Option<String>,
    }
    let a: Args = parse(args)?;
    let why = a.why.trim();
    if why.is_empty() || why.chars().count() > super::requests::WHY_MAX {
        return Err(ToolError::invalid(format!(
            "Say why the work needs this team now (why, at most {} characters): your user reads \
             it before deciding.",
            super::requests::WHY_MAX
        )));
    }
    // One this team's template names has its words already.
    let id = a.id.trim();
    let named = m.team.template.teams.iter().find(|s| s.id == id).cloned();
    let known = named.is_some();
    let mut slot = named.unwrap_or_default();
    slot.id = id.to_string();
    let given = |x: Option<String>| x.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Some(t) = given(a.title) {
        slot.title = t;
    }
    if let Some(d) = given(a.description) {
        slot.description = d;
    }
    if let Some(t) = given(a.template) {
        slot.template = t;
    }
    if let Some(o) = a.owns {
        slot.owns = o;
    }
    if let Some(f) = given(a.mount) {
        slot.mount = Some(f);
    }
    if !known && (slot.title.is_empty() || slot.description.is_empty()) {
        return Err(ToolError::invalid(
            "Say what the team is called (title) and what its part of the work is (description, \
             one line).",
        ));
    }
    let asked = super::links::ask(state, &m.team, &m.binding.role, slot, why.to_string())
        .await
        .map_err(|e| ToolError::new(e.code, e.message))?;
    Ok(ToolOutput::json(json!({
        "request": asked.id,
        "team": asked.slot.id,
        "state": "asked",
        "note": "Your user decides, and starts it themselves: you hear of it in a message that \
                 starts with \"[Mother Claude · team]\", with the name to give it work by. Go on \
                 with what there is meanwhile; team_status lists what you asked for.",
    })))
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
    let refused = |e: SendError| match &e {
        SendError::Invalid(_) => ToolError::invalid(e.to_string()),
        SendError::TooMany(_) => ToolError::new("rate_limited", e.to_string()),
        SendError::Stopped | SendError::Denied(_) | SendError::Dangerous(_) => {
            ToolError::new("denied", e.to_string())
        }
    };
    // The lead of another team of its application ("shop-pay/lead").
    let other = super::delegation::addressed(state, &m.team, &a.to).map_err(refused)?;
    let (team, role, text) = (&m.team, &m.binding.role, &a.message);
    let sent = match &other {
        Some(t) => {
            super::delegation::to_a_lead(state, team, role, t, text, task, may_dangerous).await
        }
        None => {
            super::delegation::message(state, team, &from, &a.to, text, task, may_dangerous).await
        }
    }
    .map_err(refused)?;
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
                "toTeam": other.as_ref().map(|t| t.id.clone()),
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
        "team_propose_team" => team_propose_team(state, m, args).await,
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

/// What a role that is not the lead does with the board: the tools its
/// charter names (`charter::tool_list`), and the ones a role ChatGPT runs is
/// offered (`chatgpt::tools::offers_role`).
pub const WORKER_TOOLS: [&str; 12] = [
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
    "team_send",
];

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

/// How a session's model names a tool of Mother Claude's MCP server: the
/// plugin `mother-claude`, its server `mc` (docs/MCP.md).
pub use crate::mcp::plugin::TOOL_PREFIX;

/// The team tools by their full names, for a role session's
/// `--allowedTools`: Mother Claude decides who may do what on every call
/// ([`member`]), so a call needs no permission card. Exact names only,
/// never the server's name, which would allow every other tool of the
/// server too (the browser's among them). `asks`: its team may ask some of
/// the user's sessions, so the tools for that are too: which sessions, Mother
/// Claude decides on its own card (`mcp::sessions::approve`).
pub fn allowed_tools(asks: bool) -> Vec<String> {
    let to_ask = ["session_ask", "session_read"];
    definitions()
        .iter()
        .map(|d| d.name.as_str())
        .chain(to_ask.into_iter().filter(|_| asks))
        .map(|tool| format!("{TOOL_PREFIX}{tool}"))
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
            "team_propose_team" => "team_propose_team",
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
                "team_propose_team",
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
        assert_eq!(r.len(), 17);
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
                e.message
                    .ends_with("planning, task, review, finish, leading."),
                "{}",
                e.message
            );
        }
    }

    #[test]
    fn a_role_session_may_call_exactly_the_team_tools() {
        let allowed = allowed_tools(false);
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
    fn a_finished_task_answers_each_acceptance_criterion() {
        let defs = definitions();
        let done = defs.iter().find(|d| d.name == "task_done").unwrap();
        let a = &done.input_schema["properties"]["acceptance"];
        assert_eq!(a["maxItems"], MAX_CRITERIA);
        assert_eq!(a["items"]["required"], json!(["item", "status"]));
        assert_eq!(a["items"]["properties"]["item"]["minimum"], 1);
        assert_eq!(
            a["items"]["properties"]["status"]["enum"],
            json!(AcceptanceStatus::ALL.map(|s| s.as_str()))
        );
        assert!(
            done.description
                .contains("outcome \"done\" only when every criterion passed"),
            "{}",
            done.description
        );
        // A request names each status: a stored board reads an unknown
        // one as not run, a request never.
        assert_eq!(strict_acceptance(&json!({})), Ok(()));
        assert_eq!(
            strict_acceptance(&json!({ "acceptance": [
                { "item": 1, "status": "passed" },
                { "item": 2, "status": "notRun" }
            ] })),
            Ok(())
        );
        for (answer, said) in [
            (
                json!({ "item": 2, "status": "pass" }),
                "Criterion 2: \"pass\" is not a status (passed, failed, blocked, notRun).",
            ),
            (
                json!({ "item": 3 }),
                "Criterion 3: give its status (passed, failed, blocked or notRun).",
            ),
            (
                json!({ "status": 1 }),
                "An acceptance answer: 1 is not a status (passed, failed, blocked, notRun).",
            ),
        ] {
            assert_eq!(
                strict_acceptance(&json!({ "acceptance": [answer] })),
                Err(said.to_string())
            );
        }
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
