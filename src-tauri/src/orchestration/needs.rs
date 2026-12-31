//! What needs you (docs/TEAMS.md "What needs you"): what a running team
//! waits for from the user — a goal's plan to approve, their verdict at a
//! review stage of theirs or on a goal's final review, a role the lead
//! asks for, a question only they can answer, a role that has waited long
//! to start or could not start, a gate Mother Claude cannot run, a budget
//! that is spent, a team stalled on a role that sits idle or silent.
//!
//! It is computed from the board's and the team's own states each time it
//! is read, and never stored: it survives a restart because they do, and
//! it is no approval card. A stopped team needs nothing: its work does not
//! go on. Each team's view carries its own ([`super::teams::TeamView`]'s
//! `needs`, on the `{t:"teams"}` frame), and `GET /api/teams/needs` lists
//! every team's. Each kind has its push, sent when the state begins
//! (`server::push::PushKind`), and one reminder once it has waited the
//! time the user chose ([`Reminders`]).

use std::collections::{BTreeSet, HashMap};

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use super::board::{
    GateRun, GateState, Goal, GoalStatus, Question, Reviewer, Task, WaitKind, LATER_MAX_MS,
};
use super::budget::BudgetState;
use super::capacity::span_label;
use super::moves::Move;
use super::teams::{self, RoleState, RoleView, Team};
use crate::claude::paths;
use crate::server::auth::Authed;
use crate::server::error::ApiResult;
use crate::state::AppState;

/// What waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NeedKind {
    /// A goal's plan waits for their approval ([`Goal::asked_at`]).
    Plan,
    /// A task's work waits for their verdict at a review stage of theirs.
    Review,
    /// A goal's final review waits for their verdict.
    FinalReview,
    /// The lead asks for a role the team lacks.
    RoleRequest,
    /// The lead asks for a team to work for this one.
    TeamRequest,
    /// A task's holder needs what only they can give: the lead passed its
    /// question on, or it needs access — or the lead asks them about a goal
    /// ([`Goal::questions`]; the need names the goal, no task).
    Question,
    /// A role has waited to start for long
    /// ([`super::launcher::WAIT_PUSH_AFTER_MS`]).
    RoleWaits,
    /// A role could not start.
    RoleFailed,
    /// The gate Mother Claude runs: its command is not the one confirmed,
    /// or it could not run on a task.
    Gate,
    /// Checks of a task or a goal have waited long
    /// ([`super::launcher::WAIT_PUSH_AFTER_MS`]) for the computer they run
    /// on: the user has it run them, or goes on without it.
    CheckWaits,
    /// A budget is spent: its project starts no more workers today, or a
    /// role session's ends.
    Budget,
    /// Its tasks wait for a team that works for it and is stopped
    /// ([`Need::waits_for`]).
    TeamStopped,
    /// The team is stalled on a role ([`stall`]): its session sat idle long
    /// after Mother Claude reminded it of what waits for it, or gave no sign
    /// of life in its turn for long.
    Stalled,
    /// A task is set aside until its user has done something elsewhere, such
    /// as a sign-off in another app: nothing to answer here.
    Outside,
}

/// A role session that sits quiet this long with moves of its own still
/// waiting stalls its team. Each of them was reminded on the way: a lead
/// is reminded of a move once it sat quiet
/// [`super::launcher::LEAD_REMIND_AFTER_MS`], and a reminder starts its
/// quiet afresh.
pub const STALL_QUIET_MS: i64 = 20 * 60_000;

/// A role session in a turn that gives no sign of life this long stalls its
/// team.
pub const STALL_SILENT_MS: i64 = 30 * 60_000;

/// One thing a team waits for from the user.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub kind: NeedKind,
    /// Since when it waits (epoch ms), where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// What it is about: a goal's, a task's or a role's title, the gate's
    /// command, a budget.
    pub title: String,
    /// What waits for the user, in a sentence.
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The role request it is ([`super::teams::RoleRequest::id`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request: Option<u64>,
    /// The paired computer it is about (its id), and its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    /// The other team it is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits_for: Option<super::links::TeamName>,
}

impl Need {
    pub(super) fn new(kind: NeedKind, since: Option<i64>, title: &str, detail: String) -> Self {
        Self {
            kind,
            since,
            title: title.to_string(),
            detail,
            goal: None,
            task: None,
            role: None,
            request: None,
            machine: None,
            machine_name: None,
            waits_for: None,
        }
    }
}

/// What the team's view says of a role, as far as what needs the user goes.
#[derive(Debug, Clone, Copy)]
pub struct RoleFacts<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub state: RoleState,
    pub wait_reasons: &'a [String],
    pub waiting_since: Option<i64>,
    pub last_error: Option<&'a str>,
    /// Since when its session has sat quiet with something of its own to do.
    pub quiet_since: Option<i64>,
    /// Since when its session, in a turn, has given no sign of life.
    pub silent_since: Option<i64>,
    /// The task its session holds.
    pub current_task: Option<u64>,
    /// Its own moves, oldest first ([`Move::is_for`]).
    pub moves: &'a [Move],
}

impl<'a> From<&'a RoleView> for RoleFacts<'a> {
    fn from(r: &'a RoleView) -> Self {
        Self {
            id: &r.id,
            title: &r.title,
            state: r.state,
            wait_reasons: &r.wait_reasons,
            waiting_since: r.waiting_since,
            last_error: r.last_error.as_deref(),
            quiet_since: r.quiet_since,
            silent_since: r.silent_since,
            current_task: r.current_task,
            moves: &[],
        }
    }
}

impl<'a> RoleFacts<'a> {
    /// With its own moves, oldest first.
    pub fn with_moves(self, moves: &'a [Move]) -> Self {
        Self { moves, ..self }
    }
}

/// Text from the board as a need quotes it: one line, at most 300
/// characters.
fn quoted(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(300) {
        Some((at, _)) => format!("«{}…»", &line[..at]),
        None => format!("«{line}»"),
    }
}

/// Whether role `r` stalls its team at `now`, and how: its session gave no
/// sign of life in its turn for [`STALL_SILENT_MS`], or sat quiet for
/// [`STALL_QUIET_MS`] with moves of its own still waiting (the oldest is
/// named). Since when: the last sign of life, the start of the quiet.
pub fn stall(r: &RoleFacts<'_>, now: i64) -> Option<Need> {
    if let Some(since) = r.silent_since.filter(|s| now - s >= STALL_SILENT_MS) {
        let mut n = Need::new(
            NeedKind::Stalled,
            Some(since),
            r.title,
            format!(
                "The {} role's session has given no sign of life in its turn for {}: look at \
                 it, then interrupt or stop it if it is stuck.",
                r.title,
                span_label(now - since)
            ),
        );
        n.role = Some(r.id.to_string());
        n.task = r.current_task;
        return Some(n);
    }
    let since = r.quiet_since.filter(|s| now - s >= STALL_QUIET_MS)?;
    let first = r.moves.first()?;
    let more = match r.moves.len() - 1 {
        0 => String::new(),
        n => format!(" (and {n} more)"),
    };
    let mut n = Need::new(
        NeedKind::Stalled,
        Some(since),
        r.title,
        format!(
            "The {} role has sat idle for {}, though Mother Claude reminded it of what waits \
             for it: {}{more}",
            r.title,
            span_label(now - since),
            clipped(&first.what)
        ),
    );
    n.role = Some(r.id.to_string());
    n.goal = first.goal;
    n.task = first.task;
    Some(n)
}

/// A move's words as a need quotes them: at most 300 characters.
fn clipped(text: &str) -> String {
    match text.char_indices().nth(300) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_string(),
    }
}

/// What run `g` has waited long for at `now`: a need for each computer that
/// keeps it waiting. `what` names what it checks ("Task 4's work"), `title`
/// what that is called.
fn checks_waiting(g: &GateRun, what: &str, title: &str, now: i64) -> Vec<Need> {
    let mut out: Vec<Need> = Vec::new();
    for s in g.steps.iter().filter(|s| s.state == GateState::Queued) {
        let (Some(w), Some(machine)) = (&s.waits, &s.machine) else {
            continue;
        };
        let long = now - w.since >= super::launcher::WAIT_PUSH_AFTER_MS;
        if !long || out.iter().any(|n| n.machine.as_ref() == Some(machine)) {
            continue;
        }
        let name = &s.machine_name;
        let mut n = Need::new(
            NeedKind::CheckWaits,
            Some(w.since),
            title,
            format!(
                "{what} has waited {} to be checked on {name}: {}. It runs by itself once {name} \
                 can; or go on without it.",
                span_label(now - w.since),
                w.why.trim().trim_end_matches('.')
            ),
        );
        n.machine = Some(machine.clone());
        n.machine_name = Some(name.clone());
        out.push(n);
    }
    out
}

/// What `team` needs from the user now, oldest first (those whose start is
/// not known after them): from its board (`goals`, `tasks`), its roles as
/// its view shows them, and the budgets in force (`budget::states`).
pub fn of(
    team: &Team,
    goals: &[Goal],
    tasks: &[Task],
    roles: &[RoleFacts<'_>],
    budgets: &[BudgetState],
    now: i64,
) -> Vec<Need> {
    if team.stopped {
        return Vec::new();
    }
    let mut out = Vec::new();

    // A goal's plan, and a goal's final review.
    for g in goals.iter().filter(|g| !g.status.ended()) {
        // (What the leading team's lead answers is no need of theirs.)
        let theirs = !super::links::asks_leader(team, g);
        let asked = g.asked_at.filter(|_| g.status == GoalStatus::Planning);
        if let Some(at) = asked.filter(|_| theirs) {
            let mut n = Need::new(
                NeedKind::Plan,
                Some(at),
                &g.title,
                format!("The lead asks you to approve the plan of goal {}.", g.id),
            );
            n.goal = Some(g.id);
            out.push(n);
        }
        let open: Vec<&Question> = g.open_questions().filter(|_| theirs).collect();
        if let Some(first) = open.first() {
            let more = match open.len() - 1 {
                0 => String::new(),
                n => format!(" (and {n} more)"),
            };
            let mut n = Need::new(
                NeedKind::Question,
                g.asking_since(),
                &g.title,
                format!(
                    "The lead asks you about goal {}: {}{more}.",
                    g.id,
                    quoted(&first.text)
                ),
            );
            n.goal = Some(g.id);
            out.push(n);
        }
        let mine = super::links::verdict_from(team, g) == Some(Reviewer::User);
        if let Some(r) = g.review.as_ref().filter(|_| mine) {
            let mut n = Need::new(
                NeedKind::FinalReview,
                Some(r.opened_at),
                &g.title,
                format!("Goal {}'s whole change waits for your final verdict.", g.id),
            );
            n.goal = Some(g.id);
            out.push(n);
        }
        let run = g.review.as_ref().filter(|r| r.checks_pending());
        if let Some(run) = run.and_then(|r| r.gate.as_ref()) {
            let what = format!("Goal {}'s whole change", g.id);
            for mut n in checks_waiting(run, &what, &g.title, now) {
                n.goal = Some(g.id);
                out.push(n);
            }
        }
    }

    // A task's work at a review stage of the user's; a question passed on.
    for t in tasks.iter().filter(|t| !t.status.ended()) {
        if let Some(run) = t.gate.as_ref().filter(|_| t.gate_pending()) {
            let what = format!("Task {}'s work", t.id);
            for mut n in checks_waiting(run, &what, &t.title, now) {
                n.task = Some(t.id);
                n.role = t.role.clone();
                out.push(n);
            }
        }
        let stage = t
            .stage()
            .filter(|s| s.reviewer == Reviewer::User && !t.gate_pending());
        if let Some(s) = stage {
            let mut n = Need::new(
                NeedKind::Review,
                Some(t.updated_at),
                &t.title,
                format!(
                    "Task {}'s work waits for your verdict at the {} stage (round {}).",
                    t.id, s.stage, s.round
                ),
            );
            n.task = Some(t.id);
            n.role = t.role.clone();
            out.push(n);
        }
        let doing =
            |r: &RoleFacts<'_>| Some(r.id) == t.role.as_deref() && r.state == RoleState::Running;
        // (At work on another one too, it may not have come to this yet.)
        let holder = t.claimed_by.as_deref();
        let alone = holder.is_some_and(|s| super::board::works_on(tasks, s).len() == 1);
        if let Some((line, since)) = t.for_user(alone && roles.iter().any(doing), now) {
            // (Its role's words, never Mother Claude's.)
            let who = t.role.as_deref().and_then(|r| team.role(r));
            let who = who.map_or("Its role".to_string(), |r| format!("The {} role", r.title));
            // (Whole, as it may end with an address, and in quotes it does
            // not end itself.)
            let line = line.replace(['«', '»'], "\"");
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            let asks = format!("{who} asks you: «{line}»");
            let mut n = Need::new(NeedKind::Outside, Some(since), &t.title, asks);
            n.task = Some(t.id);
            n.role = t.role.clone();
            out.push(n);
        }
        let asked = t
            .wait
            .as_ref()
            .filter(|w| w.kind == WaitKind::Need && w.ask_user);
        if let Some(w) = asked {
            let what = match w.need.as_deref() {
                Some(super::board::ACCESS) => "access",
                Some("context") => "context",
                _ => "a decision",
            };
            let question = t
                .blocked
                .as_deref()
                .map(|q| format!(": {}", quoted(q)))
                .unwrap_or_default();
            let mut n = Need::new(
                NeedKind::Question,
                Some(t.updated_at),
                &t.title,
                format!("Task {} needs {what} from you{question}.", t.id),
            );
            n.task = Some(t.id);
            n.role = t.role.clone();
            out.push(n);
        }
    }

    // The roles the lead asked for.
    for r in team.open_role_requests() {
        let mut n = Need::new(
            NeedKind::RoleRequest,
            Some(r.created_at),
            &r.role.title,
            format!(
                "The lead asks for a {} role ({}): grant or decline it.",
                r.role.title, r.role.id
            ),
        );
        n.role = Some(r.role.id.clone());
        n.request = Some(r.id);
        out.push(n);
    }

    // The teams it asked for.
    for r in team.open_team_requests() {
        let mut n = Need::new(
            NeedKind::TeamRequest,
            Some(r.created_at),
            &r.slot.title,
            format!(
                "The lead asks for a {} team ({}): start or decline it.",
                r.slot.title, r.slot.id
            ),
        );
        n.request = Some(r.id);
        out.push(n);
    }

    // Roles that stall the team.
    out.extend(roles.iter().filter_map(|r| stall(r, now)));

    // Roles that wait long to start, or could not start.
    for r in roles {
        let long = r
            .waiting_since
            .filter(|s| now - s >= super::launcher::WAIT_PUSH_AFTER_MS);
        match (r.state, long, r.last_error) {
            (RoleState::Waiting, Some(since), _) => {
                let mut n = Need::new(
                    NeedKind::RoleWaits,
                    Some(since),
                    r.title,
                    format!(
                        "The {} role has waited to start for {}: {}.",
                        r.title,
                        span_label(now - since),
                        r.wait_reasons.join("; ")
                    ),
                );
                n.role = Some(r.id.to_string());
                out.push(n);
            }
            (RoleState::Stopped | RoleState::NotStarted, _, Some(error)) => {
                let mut n = Need::new(
                    NeedKind::RoleFailed,
                    None,
                    r.title,
                    format!("The {} role could not start: {error}", r.title),
                );
                n.role = Some(r.id.to_string());
                out.push(n);
            }
            _ => {}
        }
    }

    // The gate Mother Claude runs: commands nobody confirmed, and the last
    // run that could not start on a task still open.
    if team.template.runs_unasked() && !gate_confirmed(team) {
        let checks = team.template.checks();
        let cmds: Vec<&str> = checks.iter().map(|c| c.cmd.as_str()).collect();
        let why = match cmds.len() {
            1 => {
                "Mother Claude runs this command on each finished task, and it is not the one \
                  confirmed for the team: confirm it, or give the gate back to the lead."
            }
            _ => {
                "Mother Claude runs these commands on each finished task, and they are not the \
                  ones confirmed for the team: confirm them, or give the gate back to the lead."
            }
        };
        out.push(Need::new(
            NeedKind::Gate,
            None,
            &cmds.join("\n"),
            why.into(),
        ));
    }
    let not_run = tasks
        .iter()
        .filter(|t| !t.status.ended())
        .filter_map(|t| {
            let g = t.gate.as_ref().filter(|g| g.state == GateState::Error)?;
            Some((t, g))
        })
        .max_by_key(|(_, g)| g.ended_at.unwrap_or_default());
    if let Some((t, g)) = not_run {
        let why = g
            .note
            .as_deref()
            .map(|n| format!(": {n}"))
            .unwrap_or_default();
        let mut n = Need::new(
            NeedKind::Gate,
            g.ended_at,
            &t.title,
            format!("The gate could not run on task {}{why}.", t.id),
        );
        n.task = Some(t.id);
        n.role = t.role.clone();
        out.push(n);
    }

    // Budgets that are spent: a project the team works in on this
    // computer, a role session of the team.
    let projects: Vec<String> = std::iter::once(team.project.clone())
        .chain(
            team.template
                .roles
                .iter()
                .filter(|r| !team.runs_elsewhere(r))
                .map(|r| team.project_of(&r.id)),
        )
        .collect();
    let sessions: Vec<(String, String)> = team
        .template
        .roles
        .iter()
        .filter_map(|r| Some((team.slot(&r.id).session_id?, r.id.clone())))
        .collect();
    for b in budgets.iter().filter(|b| b.level == "over" && b.applies) {
        let money = format!("${:.2} of ${:.2}, estimated", b.spent_usd, b.limit_usd);
        match b.scope {
            "project" => {
                let ours = b
                    .project
                    .as_deref()
                    .is_some_and(|p| projects.iter().any(|q| paths::same_path(p, q)));
                if ours {
                    out.push(Need::new(
                        NeedKind::Budget,
                        None,
                        &b.label,
                        format!(
                            "The project's daily budget is spent ({money}): no more workers \
                             start there today."
                        ),
                    ));
                }
            }
            "session" => {
                let role = b
                    .session_id
                    .as_deref()
                    .and_then(|s| sessions.iter().find(|(id, _)| id == s))
                    .map(|(_, role)| role.clone());
                if let Some(role) = role {
                    let mut n = Need::new(
                        NeedKind::Budget,
                        None,
                        &b.label,
                        format!(
                            "The {role} role's session spent its budget ({money}): Claude \
                             Code ends it."
                        ),
                    );
                    n.role = Some(role);
                    out.push(n);
                }
            }
            _ => {}
        }
    }

    // Oldest first; what has no known start, after them in this order.
    out.sort_by_key(|n| n.since.unwrap_or(i64::MAX));
    out
}

/// Whether the commands Mother Claude runs for `team` (its gate and
/// checks) are the ones confirmed when it started, was last resumed or
/// last changed ([`Team::gate_sha256`]).
pub fn gate_confirmed(team: &Team) -> bool {
    team.commands_confirmed()
}

/// How often the loop looks at what still needs the user, for its
/// reminders ([`Reminders`]).
pub const REMINDER_LOOK_MS: i64 = 60_000;

/// What still needs the user gets one more push once it has waited the time
/// they chose (`scheduler.json` `needsReminderMinutes`): each need once —
/// by what it is about, not since when, which a role on another computer
/// moves a little at each look — and never one that had waited that long
/// before Mother Claude first looked after its start (reminders on or
/// not), so a restart sends none again. What they do elsewhere comes and
/// goes as its role looks how that stands: once each time it was asked.
/// Kept while Mother Claude runs.
#[derive(Debug, Default)]
pub struct Reminders {
    /// The loop's first look.
    first: Option<i64>,
    /// Its last look.
    looked_at: Option<i64>,
    /// The needs reminded of (or let go, being older than the first look), by
    /// team, and when each was last there.
    done: HashMap<String, HashMap<String, i64>>,
}

impl Reminders {
    /// Whether the loop looks now: once a minute (and again when the clock
    /// went back).
    pub fn look(&mut self, now: i64) -> bool {
        if self
            .looked_at
            .is_some_and(|at| (at..at + REMINDER_LOOK_MS).contains(&now))
        {
            return false;
        }
        self.first.get_or_insert(now);
        self.looked_at = Some(now);
        true
    }

    /// Only the teams in `ids` are remembered.
    pub fn keep_teams<'a>(&mut self, ids: impl Iterator<Item = &'a str>) {
        let ids: BTreeSet<&str> = ids.collect();
        self.done.retain(|t, _| ids.contains(t.as_str()));
    }

    /// Which of team `team`'s `needs` to remind the user of now: each once,
    /// `minutes` after it began. A need that has ended is forgotten: back,
    /// it is news again.
    pub fn due<'a>(
        &mut self,
        team: &str,
        needs: &'a [Need],
        minutes: u32,
        now: i64,
    ) -> Vec<&'a Need> {
        let first = *self.first.get_or_insert(now);
        let done = self.done.entry(team.to_string()).or_default();
        let open: BTreeSet<String> = needs.iter().map(reminder_key).collect();
        done.retain(|k, seen| {
            if open.contains(k) {
                *seen = now;
            }
            open.contains(k) || k.starts_with(COMES_BACK) && now - *seen < LATER_MAX_MS
        });
        if minutes == 0 {
            return Vec::new();
        }
        let after = i64::from(minutes) * 60_000;
        let mut out = Vec::new();
        for n in needs {
            let Some(due_at) = n.since.map(|s| s.saturating_add(after)) else {
                continue;
            };
            if due_at > now || done.insert(reminder_key(n), now).is_some() {
                continue;
            }
            if due_at >= first {
                out.push(n);
            }
        }
        out
    }
}

/// How the key of a need begins that comes and goes, and stays the same one.
const COMES_BACK: &str = "Outside|";

/// What a need is about, for its one reminder.
fn reminder_key(n: &Need) -> String {
    let asked = n.since.filter(|_| n.kind == NeedKind::Outside);
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{asked:?}",
        n.kind, n.goal, n.task, n.role, n.request, n.machine
    )
}

/// A team's need, in the list of every team's.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamNeed {
    pub team: String,
    pub label: String,
    #[serde(flatten)]
    pub need: Need,
}

/// `GET /api/teams/needs` → `{needs}`: what every running team waits for
/// from the user, oldest first.
pub async fn list(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let mut all = Vec::new();
    for team in state.teams.all() {
        if team.stopped {
            continue;
        }
        let view = teams::view(&state, &team).await;
        all.extend(view.needs.into_iter().map(|need| TeamNeed {
            team: team.id.clone(),
            label: team.label.clone(),
            need,
        }));
    }
    all.sort_by_key(|n| n.need.since.unwrap_or(i64::MAX));
    Ok(Json(serde_json::json!({ "needs": all })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{
        FinalState, GateRun, GoalFrom, GoalReview, ReviewState, TaskStatus, Wait,
    };
    use crate::orchestration::links::LedBy;
    use crate::orchestration::moves::{MoveKind, Who};
    use crate::orchestration::teams::{Decided, RoleRequest, RoleSlot};
    use crate::orchestration::templates::{self, RoleDef};

    const MIN: i64 = 60_000;
    const NOW: i64 = 1_000 * MIN;

    fn team() -> Team {
        let template = templates::builtins().remove(0);
        Team {
            id: teams::new_team_id(),
            project: "/w/shop".into(),
            label: "shop".into(),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: Default::default(),
            folders: Default::default(),
            created_at: 0,
            stopped: false,
            starter: Default::default(),
            roles: Default::default(),
            brief: None,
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
            extra: Default::default(),
        }
    }

    fn kinds(needs: &[Need]) -> Vec<NeedKind> {
        needs.iter().map(|n| n.kind).collect()
    }

    fn task(id: u64, status: TaskStatus) -> Task {
        Task {
            id,
            title: format!("Task {id}"),
            role: Some("frontend".into()),
            status,
            updated_at: id as i64,
            ..Default::default()
        }
    }

    fn stage(reviewer: Reviewer) -> ReviewState {
        ReviewState {
            stage: "yours".into(),
            reviewer,
            round: 1,
            ..Default::default()
        }
    }

    fn budget(scope: &'static str, project: &str, level: &'static str) -> BudgetState {
        BudgetState {
            scope,
            key: project.into(),
            label: "shop today".into(),
            project: Some(project.into()),
            role: None,
            session_id: None,
            spent_usd: 12.5,
            limit_usd: 10.0,
            pct: 125.0,
            level,
            applies: true,
            note: None,
        }
    }

    #[test]
    fn the_leads_open_questions_on_a_goal_need_the_user() {
        use crate::orchestration::board::{Answer, Question};
        let t = team();
        let ask = |id: u64, text: &str, at: i64| Question {
            id,
            text: text.into(),
            asked_at: at,
            ..Default::default()
        };
        let mut g = Goal {
            id: 4,
            title: "Checkout".into(),
            questions: vec![
                ask(1, "Answered?", 1),
                ask(2, "Which   payment\nprovider?", 9),
                ask(3, "Taxes?", 6),
            ],
            ..Default::default()
        };
        g.questions[0].answer = Some(Answer::default());
        let needs = of(&t, std::slice::from_ref(&g), &[], &[], &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::Question]);
        let n = &needs[0];
        assert_eq!((n.goal, n.task, n.since), (Some(4), None, Some(6)));
        assert_eq!(n.title, "Checkout");
        assert_eq!(
            n.detail,
            "The lead asks you about goal 4: «Which payment provider?» (and 1 more)."
        );
        // None open, nothing needed; nor on a goal that ended.
        g.questions[1].withdrawn_at = Some(10);
        g.questions[2].answer = Some(Answer::default());
        assert!(of(&t, std::slice::from_ref(&g), &[], &[], &[], NOW).is_empty());
        g.questions[2].answer = None;
        g.status = GoalStatus::Cancelled;
        assert!(of(&t, &[g], &[], &[], &[], NOW).is_empty());
    }

    #[test]
    fn a_plan_and_a_final_review_wait_for_the_user_only_when_theirs() {
        let t = team();
        let asked = Goal {
            id: 1,
            title: "Checkout".into(),
            asked_at: Some(5),
            ..Default::default()
        };
        let planning = Goal {
            id: 2,
            title: "Search".into(),
            ..Default::default()
        };
        let mut yours = Goal {
            id: 3,
            title: "Login".into(),
            status: GoalStatus::Active,
            review: Some(GoalReview {
                at: stage(Reviewer::User),
                opened_at: 7,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut leads = yours.clone();
        leads.id = 4;
        leads.review.as_mut().unwrap().at = stage(Reviewer::Lead);
        let mut done = yours.clone();
        done.id = 5;
        done.status = GoalStatus::Done;
        let needs = of(
            &t,
            &[asked, planning, yours.clone(), leads, done],
            &[],
            &[],
            &[],
            NOW,
        );
        assert_eq!(kinds(&needs), [NeedKind::Plan, NeedKind::FinalReview]);
        assert_eq!(needs[0].goal, Some(1));
        assert_eq!(needs[0].since, Some(5));
        assert_eq!(
            needs[0].detail,
            "The lead asks you to approve the plan of goal 1."
        );
        assert_eq!(needs[1].goal, Some(3));
        assert_eq!(needs[1].title, "Login");
        // One for the lead of the team this one works for is theirs, and the
        // user's once that team is gone.
        let mut leading = yours.clone();
        leading.from = Some(GoalFrom {
            team: "tm_shop".into(),
            ..Default::default()
        });
        leading.review.as_mut().unwrap().at = stage(Reviewer::Leading);
        let mut led = team();
        led.led_by = Some(LedBy {
            team: "tm_shop".into(),
            ..Default::default()
        });
        assert!(of(&led, std::slice::from_ref(&leading), &[], &[], &[], NOW).is_empty());
        assert_eq!(
            kinds(&of(&t, &[leading], &[], &[], &[], NOW)),
            [NeedKind::FinalReview]
        );
        // An answered one is gone.
        yours.review.as_mut().unwrap().state = FinalState::Approved;
        assert!(of(&t, &[yours], &[], &[], &[], NOW).is_empty());
    }

    #[test]
    fn a_task_waits_for_the_users_verdict_or_answer() {
        let t = team();
        let mut review = task(1, TaskStatus::Review);
        review.review = Some(stage(Reviewer::User));
        let mut gating = review.clone();
        gating.id = 2;
        gating.gate = Some(GateRun {
            state: GateState::Running,
            ..Default::default()
        });
        let mut leads = task(3, TaskStatus::Review);
        leads.review = Some(stage(Reviewer::Lead));
        let mut asked = task(4, TaskStatus::InProgress);
        asked.blocked = Some("Which payment provider?\nStripe or Adyen.".into());
        asked.wait = Some(Wait {
            kind: WaitKind::Need,
            need: Some("decision".into()),
            ask_user: true,
            ..Default::default()
        });
        let mut lead_answers = asked.clone();
        lead_answers.id = 5;
        lead_answers.wait.as_mut().unwrap().ask_user = false;
        let mut access = asked.clone();
        access.id = 6;
        access.wait.as_mut().unwrap().need = Some(crate::orchestration::board::ACCESS.into());
        let needs = of(
            &t,
            &[],
            &[review, gating, leads, asked, lead_answers, access],
            &[],
            &[],
            NOW,
        );
        assert_eq!(
            kinds(&needs),
            [NeedKind::Review, NeedKind::Question, NeedKind::Question]
        );
        assert_eq!(
            needs[0].detail,
            "Task 1's work waits for your verdict at the yours stage (round 1)."
        );
        assert_eq!(needs[0].role.as_deref(), Some("frontend"));
        assert_eq!(
            needs[1].detail,
            "Task 4 needs a decision from you: «Which payment provider? Stripe or Adyen.»."
        );
        assert_eq!(needs[2].task, Some(6));
        assert!(needs[2].detail.starts_with("Task 6 needs access from you"));
    }

    #[test]
    fn a_role_request_waits_until_it_is_answered() {
        let mut t = team();
        let role = RoleDef {
            id: "docs".into(),
            title: "Docs writer".into(),
            ..Default::default()
        };
        t.keep_role_request(RoleRequest {
            id: 1,
            by_role: "lead".into(),
            role: role.clone(),
            why: "The plan needs it.".into(),
            created_at: 9,
            decided: None,
            extra: Default::default(),
        });
        let needs = of(&t, &[], &[], &[], &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::RoleRequest]);
        assert_eq!(needs[0].request, Some(1));
        assert_eq!(needs[0].role.as_deref(), Some("docs"));
        assert_eq!(
            needs[0].detail,
            "The lead asks for a Docs writer role (docs): grant or decline it."
        );
        t.decide_role_request(
            1,
            Decided {
                allow: false,
                by: "desktop".into(),
                at: 10,
                reason: None,
                extra: Default::default(),
            },
        )
        .unwrap();
        assert!(of(&t, &[], &[], &[], &[], NOW).is_empty());
    }

    #[test]
    fn a_role_that_waits_long_or_could_not_start() {
        let t = team();
        let reasons = vec!["3 role sessions run already (your limit)".to_string()];
        let role = |id, state, since: Option<i64>, error| RoleFacts {
            id,
            title: id,
            state,
            wait_reasons: &reasons,
            waiting_since: since,
            last_error: error,
            quiet_since: None,
            silent_since: None,
            current_task: None,
            moves: &[],
        };
        let roles = [
            role("frontend", RoleState::Waiting, Some(NOW - 11 * MIN), None),
            // Not long yet.
            role("backend", RoleState::Waiting, Some(NOW - MIN), None),
            role("scout", RoleState::Stopped, None, Some("claude exited (1)")),
            // It runs now: the error is history.
            role("lead", RoleState::Running, None, Some("claude exited (1)")),
        ];
        let needs = of(&t, &[], &[], &roles, &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::RoleWaits, NeedKind::RoleFailed]);
        assert_eq!(
            needs[0].detail,
            "The frontend role has waited to start for 11 min: 3 role sessions run already \
             (your limit)."
        );
        assert_eq!(needs[1].role.as_deref(), Some("scout"));
        assert_eq!(
            needs[1].detail,
            "The scout role could not start: claude exited (1)"
        );
        assert_eq!(needs[1].since, None);
    }

    #[test]
    fn a_team_stalls_on_a_role_silent_in_its_turn() {
        let t = team();
        let role = |id, silent: Option<i64>, task| RoleFacts {
            id,
            title: id,
            state: RoleState::Running,
            wait_reasons: &[],
            waiting_since: None,
            last_error: None,
            quiet_since: None,
            silent_since: silent,
            current_task: task,
            moves: &[],
        };
        let roles = [
            role("backend", Some(NOW - 31 * MIN), Some(4)),
            // Not that long yet.
            role("frontend", Some(NOW - 29 * MIN), Some(5)),
            // Between turns.
            role("scout", None, None),
        ];
        let needs = of(&t, &[], &[], &roles, &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::Stalled]);
        let n = &needs[0];
        assert_eq!(n.since, Some(NOW - 31 * MIN));
        assert_eq!(
            (n.title.as_str(), n.role.as_deref(), n.goal, n.task),
            ("backend", Some("backend"), None, Some(4))
        );
        assert_eq!(
            n.detail,
            "The backend role's session has given no sign of life in its turn for 31 min: \
             look at it, then interrupt or stop it if it is stuck."
        );
        assert_eq!(stall(&roles[0], NOW).as_ref(), Some(n));
    }

    #[test]
    fn a_team_stalls_on_a_lead_quiet_long_after_its_reminder_whatever_its_move() {
        let t = team();
        let move_ = |what: &str, goal, task, since| Move {
            who: Who::Lead,
            kind: MoveKind::Plan,
            role: None,
            team: None,
            what: what.into(),
            goal,
            task,
            since,
        };
        // One of each kind of move a lead makes, on a goal or on a task.
        let each = [
            move_(
                "Plan goal 1 «Checkout»: write its tasks (task_create), then set it active.",
                Some(1),
                None,
                5,
            ),
            move_(
                "Goal 2 «Search» has no tasks: write them (task_create), or close it with its \
                 report.",
                Some(2),
                None,
                6,
            ),
            move_(
                "Goal 3 «Cart»'s final review asked for changes: write the fix tasks \
                 (task_create), or rule that none is needed (task_review {\"goal\": 3}, approve \
                 with a ruling).",
                Some(3),
                None,
                7,
            ),
            move_(
                "Goal 4 «Wishlist» is approved. Merge it into main.",
                Some(4),
                None,
                8,
            ),
            move_(
                "Give your verdict on task 5's work (task_diff {\"id\": 5}, then task_review \
                 {\"id\": 5}).",
                Some(1),
                Some(6),
                9,
            ),
            move_(
                "Accept task 7 «Login form», which the frontend role proposes, or decline it \
                 (task_update).",
                Some(1),
                Some(7),
                10,
            ),
            move_(
                "Task 8 «Payments» needs a decision: «Stripe or Adyen?».",
                None,
                Some(8),
                11,
            ),
            move_(
                "Task 9 «Search» is blocked: «No index yet».",
                None,
                Some(9),
                12,
            ),
        ];
        let lead = |quiet: Option<i64>, moves| RoleFacts {
            id: "lead",
            title: "Lead",
            state: RoleState::Idle,
            wait_reasons: &[],
            waiting_since: None,
            last_error: None,
            quiet_since: quiet,
            silent_since: None,
            current_task: None,
            moves,
        };
        let quiet = Some(NOW - 21 * MIN);
        for m in &each {
            let roles = [lead(quiet, std::slice::from_ref(m))];
            let needs = of(&t, &[], &[], &roles, &[], NOW);
            assert_eq!(kinds(&needs), [NeedKind::Stalled], "{}", m.what);
            let n = &needs[0];
            assert_eq!((n.since, n.role.as_deref()), (quiet, Some("lead")));
            assert_eq!((n.goal, n.task), (m.goal, m.task), "{}", m.what);
            assert_eq!(
                n.detail,
                format!(
                    "The Lead role has sat idle for 21 min, though Mother Claude reminded it of \
                     what waits for it: {}",
                    m.what
                )
            );
        }
        // The oldest is named, the others counted.
        let n = stall(&lead(quiet, &each), NOW).unwrap();
        assert!(
            n.detail.ends_with("then set it active. (and 7 more)"),
            "{}",
            n.detail
        );
        assert_eq!((n.goal, n.task), (Some(1), None));
        // Not that long yet; nothing of its own waits; not quiet.
        assert_eq!(stall(&lead(Some(NOW - 19 * MIN), &each), NOW), None);
        assert_eq!(stall(&lead(Some(NOW - 60 * MIN), &[]), NOW), None);
        assert_eq!(stall(&lead(None, &each), NOW), None);
        // A long move is cut short.
        let long = [move_(&"x".repeat(400), None, Some(9), 1)];
        let n = stall(&lead(quiet, &long), NOW).unwrap();
        assert!(
            n.detail.ends_with(&format!(": {}…", "x".repeat(300))),
            "{}",
            n.detail
        );
    }

    #[test]
    fn a_computer_that_keeps_checks_waiting_long_is_one_need_for_each_run() {
        use crate::orchestration::board::{GateStep, GateWait};
        let step = |check: &str, on: Option<&str>, since: Option<i64>| GateStep {
            machine: on.map(|m| format!("id-{m}")),
            machine_name: on.unwrap_or_default().into(),
            waits: since.map(|since| GateWait {
                why: format!("{} is offline.", on.unwrap_or_default()),
                since,
                ..Default::default()
            }),
            ..GateStep::new(check, "npm test")
        };
        let mut t = task(4, TaskStatus::Review);
        t.gate = Some(GateRun {
            run: 1,
            steps: vec![
                step("here", None, None),
                step("a", Some("PC"), Some(NOW - 12 * MIN)),
                step("b", Some("PC"), Some(NOW - 12 * MIN)),
                step("c", Some("Server"), Some(NOW - 9 * MIN)),
            ],
            ..Default::default()
        });
        let t = [t];
        let needs = of(&team(), &[], &t, &[], &[], NOW);
        assert_eq!(
            kinds(&needs),
            [NeedKind::CheckWaits],
            "the server's is young"
        );
        let n = &needs[0];
        assert_eq!((n.task, n.since), (Some(4), Some(NOW - 12 * MIN)));
        assert_eq!(n.machine.as_deref(), Some("id-PC"));
        assert_eq!(
            n.detail,
            "Task 4's work has waited 12 min to be checked on PC: PC is offline. It runs by \
             itself once PC can; or go on without it."
        );
        let later = of(&team(), &[], &t, &[], &[], NOW + MIN);
        assert_eq!(kinds(&later), [NeedKind::CheckWaits; 2]);
        assert_ne!(reminder_key(&later[0]), reminder_key(&later[1]));
    }

    #[test]
    fn a_gate_nobody_confirmed_or_that_could_not_run() {
        let mut t = team();
        t.template.integration.gate = Some("npm test".into());
        t.template.integration.gate_runner = Some(templates::GateRunner::Auto);
        let needs = of(&t, &[], &[], &[], &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::Gate]);
        assert_eq!(needs[0].title, "npm test");
        t.gate_sha256 = Some(crate::claude::secrets::sha256_hex(b"npm test"));
        assert!(gate_confirmed(&t));
        assert!(of(&t, &[], &[], &[], &[], NOW).is_empty());
        // The last run that could not start, on a task still open.
        let mut old = task(1, TaskStatus::Review);
        old.gate = Some(GateRun {
            state: GateState::Error,
            ended_at: Some(5),
            note: Some("the frontend role's worktree is not there".into()),
            ..Default::default()
        });
        let mut newer = old.clone();
        newer.id = 2;
        newer.gate.as_mut().unwrap().ended_at = Some(6);
        let mut ended = newer.clone();
        ended.id = 3;
        ended.status = TaskStatus::Done;
        ended.gate.as_mut().unwrap().ended_at = Some(7);
        let needs = of(&t, &[], &[old, newer, ended], &[], &[], NOW);
        assert_eq!(kinds(&needs), [NeedKind::Gate]);
        assert_eq!(needs[0].task, Some(2));
        assert_eq!(
            needs[0].detail,
            "The gate could not run on task 2: the frontend role's worktree is not there."
        );
    }

    #[test]
    fn a_budget_spent_where_the_team_works() {
        let mut t = team();
        t.roles.insert(
            "frontend".into(),
            RoleSlot {
                session_id: Some("s-front".into()),
                ..Default::default()
            },
        );
        let mut session = budget("session", "/w/shop", "over");
        session.session_id = Some("s-front".into());
        session.label = "frontend in shop".into();
        let mut elsewhere = session.clone();
        elsewhere.session_id = Some("s-other".into());
        let mut shown_only = session.clone();
        shown_only.applies = false;
        let budgets = [
            budget("project", "/w/shop", "over"),
            budget("project", "/w/shop", "near"),
            budget("project", "/w/other", "over"),
            session,
            elsewhere,
            shown_only,
        ];
        let needs = of(&t, &[], &[], &[], &budgets, NOW);
        assert_eq!(kinds(&needs), [NeedKind::Budget, NeedKind::Budget]);
        assert_eq!(
            needs[0].detail,
            "The project's daily budget is spent ($12.50 of $10.00, estimated): no more \
             workers start there today."
        );
        assert_eq!(needs[1].role.as_deref(), Some("frontend"));
    }

    #[test]
    fn oldest_first_and_nothing_for_a_stopped_team() {
        let mut t = team();
        let late = Goal {
            id: 1,
            title: "Late".into(),
            asked_at: Some(50),
            ..Default::default()
        };
        let early = Goal {
            id: 2,
            title: "Early".into(),
            asked_at: Some(10),
            ..Default::default()
        };
        let goals = [late, early];
        let budgets = [budget("project", "/w/shop", "over")];
        let needs = of(&t, &goals, &[], &[], &budgets, NOW);
        assert_eq!(
            needs.iter().map(|n| n.title.as_str()).collect::<Vec<_>>(),
            ["Early", "Late", "shop today"]
        );
        t.stopped = true;
        assert!(of(&t, &goals, &[], &[], &budgets, NOW).is_empty());
    }

    fn waiting(kind: NeedKind, goal: Option<u64>, since: i64) -> Need {
        let mut n = Need::new(kind, Some(since), "Login", "It waits.".into());
        n.goal = goal;
        n
    }

    #[test]
    fn what_still_needs_the_user_is_reminded_of_once() {
        let mut r = Reminders::default();
        // The loop looks once a minute (again when the clock went back).
        assert!(r.look(0));
        assert!(!r.look(30_000));
        assert!(r.look(MIN));
        assert!(r.look(MIN / 2), "the clock went back");
        // A need that had waited an hour before the first look is never
        // reminded of: a restart sends none again.
        let old = waiting(NeedKind::Plan, Some(1), -61 * MIN);
        let plan = waiting(NeedKind::Plan, Some(2), 0);
        let needs = [old.clone(), plan.clone()];
        assert!(r.due("t", &needs, 60, MIN).is_empty());
        assert!(r.due("t", &needs, 60, 59 * MIN).is_empty());
        assert_eq!(r.due("t", &needs, 60, 60 * MIN), [&plan]);
        assert!(r.due("t", &needs, 60, 61 * MIN).is_empty(), "once");
        // What it is about makes it the same need, whenever it began (a
        // role on another computer moves that a little at each look).
        let moved = waiting(NeedKind::Plan, Some(2), 2_000);
        assert!(r.due("t", &[moved], 60, 62 * MIN).is_empty());
        // Ended, then back: news again, an hour after it came back.
        assert!(r.due("t", &[], 60, 63 * MIN).is_empty());
        let again = waiting(NeedKind::Plan, Some(2), 63 * MIN);
        assert!(r
            .due("t", std::slice::from_ref(&again), 60, 64 * MIN)
            .is_empty());
        assert_eq!(
            r.due("t", std::slice::from_ref(&again), 60, 123 * MIN),
            [&again]
        );
        // What they do elsewhere is gone while its role works on, and the
        // same when it is back: no second reminder. Asked anew, it is one.
        let mut elsewhere = waiting(NeedKind::Outside, None, 100 * MIN);
        elsewhere.task = Some(5);
        let there = std::slice::from_ref(&elsewhere);
        assert_eq!(r.due("t", there, 60, 160 * MIN), [&elsewhere]);
        assert!(r.due("t", &[], 60, 170 * MIN).is_empty());
        assert!(r.due("t", there, 60, 190 * MIN).is_empty(), "the same one");
        let anew = Need {
            since: Some(200 * MIN),
            ..elsewhere.clone()
        };
        let there = std::slice::from_ref(&anew);
        assert_eq!(r.due("t", there, 60, 260 * MIN), [&anew]);
        // Never when the user chose never; each team on its own.
        let review = waiting(NeedKind::Review, None, 0);
        assert!(r
            .due("u", std::slice::from_ref(&review), 0, 200 * MIN)
            .is_empty());
        assert_eq!(
            r.due("u", std::slice::from_ref(&review), 60, 200 * MIN),
            [&review]
        );
        assert_eq!(
            r.due("v", std::slice::from_ref(&review), 15, 200 * MIN),
            [&review]
        );
        // A need whose start is not known has nothing to count from.
        let budget = Need::new(NeedKind::Budget, None, "shop today", "Spent.".into());
        assert!(r.due("u", &[budget], 1, 300 * MIN).is_empty());
        // A team that is gone is forgotten.
        r.keep_teams(["t", "u"].into_iter());
        assert!(!r.done.contains_key("v"));
        assert!(r.done.contains_key("t"));
    }
}
