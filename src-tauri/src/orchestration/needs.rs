//! What needs you (docs/TEAMS.md "What needs you"): what a running team
//! waits for from the user — a goal's plan to approve, their verdict at a
//! review stage of theirs or on a goal's final review, a role the lead
//! asks for, a question only they can answer, a role that has waited long
//! to start or could not start, a gate Mother Claude cannot run, a budget
//! that is spent.
//!
//! It is computed from the board's and the team's own states each time it
//! is read, and never stored: it survives a restart because they do, and
//! it is no approval card. A stopped team needs nothing: its work does not
//! go on. Each team's view carries its own ([`super::teams::TeamView`]'s
//! `needs`, on the `{t:"teams"}` frame), and `GET /api/teams/needs` lists
//! every team's. Each kind has its push, sent when the state begins
//! (`server::push::PushKind`).

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use super::board::{FinalState, GateState, Goal, GoalStatus, Reviewer, Task, WaitKind};
use super::budget::BudgetState;
use super::capacity::span_label;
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
    /// A task's holder needs what only they can give: the lead passed its
    /// question on, or it needs access.
    Question,
    /// A role has waited to start for long
    /// ([`super::launcher::WAIT_PUSH_AFTER_MS`]).
    RoleWaits,
    /// A role could not start.
    RoleFailed,
    /// The gate Mother Claude runs: its command is not the one confirmed,
    /// or it could not run on a task.
    Gate,
    /// A budget is spent: its project starts no more workers today, or a
    /// role session's ends.
    Budget,
}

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
}

impl Need {
    fn new(kind: NeedKind, since: Option<i64>, title: &str, detail: String) -> Self {
        Self {
            kind,
            since,
            title: title.to_string(),
            detail,
            goal: None,
            task: None,
            role: None,
            request: None,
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
        }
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
        if let Some(at) = g.asked_at.filter(|_| g.status == GoalStatus::Planning) {
            let mut n = Need::new(
                NeedKind::Plan,
                Some(at),
                &g.title,
                format!("The lead asks you to approve the plan of goal {}.", g.id),
            );
            n.goal = Some(g.id);
            out.push(n);
        }
        let review = g
            .review
            .as_ref()
            .filter(|r| r.state == FinalState::Open && r.at.reviewer == Reviewer::User);
        if let Some(r) = review {
            let mut n = Need::new(
                NeedKind::FinalReview,
                Some(r.opened_at),
                &g.title,
                format!("Goal {}'s whole change waits for your final verdict.", g.id),
            );
            n.goal = Some(g.id);
            out.push(n);
        }
    }

    // A task's work at a review stage of the user's; a question passed on.
    for t in tasks.iter().filter(|t| !t.status.ended()) {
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

    // The gate Mother Claude runs: a command nobody confirmed, and the last
    // run that could not start on a task still open.
    if let Some(cmd) = team
        .template
        .gate_command()
        .filter(|_| team.template.runs_unasked() && !gate_confirmed(team))
    {
        out.push(Need::new(
            NeedKind::Gate,
            None,
            cmd,
            "Mother Claude runs this command on each finished task, and it is not the one \
             confirmed for the team: confirm it, or give the gate back to the lead."
                .into(),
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

/// Whether the gate Mother Claude runs for `team` is the command confirmed
/// when it started, was last resumed or last changed
/// ([`Team::gate_sha256`]).
pub fn gate_confirmed(team: &Team) -> bool {
    team.template.gate_command().is_some_and(|cmd| {
        team.gate_sha256.as_deref()
            == Some(crate::claude::secrets::sha256_hex(cmd.as_bytes()).as_str())
    })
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
    use crate::orchestration::board::{GateRun, GoalReview, ReviewState, TaskStatus, Wait};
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
            role_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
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
}
