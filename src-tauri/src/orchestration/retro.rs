//! How a goal went (docs/TEAMS.md "How a goal went"): `GET
//! /api/teams/{id}/goals/{goal}/retrospective`, computed from the board's
//! histories, verdicts and gate runs and the scheduler's outcomes at each
//! read, never stored. Its counts are the board's facts; its dollars are
//! estimates ([`reports::ESTIMATE_NOTE`]). A role is flagged only on a
//! record long enough to say so: [`FLAG_MIN_TASKS`] reviewed tasks or more
//! on the team's board, and a send-back rate whose lowest likely value is
//! above the highest likely value of the rest of the team's (Wilson bounds,
//! one-sided 95 %), never two raw percentages.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;

use super::board::{self, Board, GateRun, GoalStatus, Task, TaskStatus, VerdictKind};
use super::reports::{self, Row};
use super::routes::team_of;
use super::teams::Team;
use crate::server::auth::Authed;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The fewest reviewed tasks a role, and the rest of its team, need before
/// the two are compared.
pub const FLAG_MIN_TASKS: u64 = 5;

/// The one-sided normal quantile of the bounds (95 %).
const Z: f64 = 1.645;

/// How a goal's tasks stand.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub total: u64,
    pub done: u64,
    pub failed: u64,
    pub cancelled: u64,
    pub open: u64,
}

/// The send-backs at one review stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StageCount {
    /// Its id in the template's review (empty: a review without stages).
    pub stage: String,
    pub count: u64,
}

/// What a goal asked of the user.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeededYou {
    /// Times its plan waited for the user's approval.
    pub plans: u64,
    /// The lead's questions on it.
    pub questions: u64,
    /// Its tasks' questions that went to the user.
    pub task_questions: u64,
    /// Verdicts the user gave: on its tasks and in its final review.
    pub verdicts: u64,
    /// Rulings the user gave on its tasks.
    pub rulings: u64,
    pub total: u64,
}

/// One role's part.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRetro {
    pub role: String,
    pub title: String,
    /// Its tasks in this goal, and how many of them were sent back.
    pub tasks: u64,
    pub sent_back: u64,
    /// On the team's whole board: its tasks a review read, and how many of
    /// them were sent back at least once.
    pub reviewed: u64,
    pub reviewed_sent_back: u64,
    /// How long it worked on its tasks here, and how long they waited: for a
    /// check, a review, an answer, or for the role itself.
    pub worked_ms: i64,
    pub waited_ms: i64,
    /// Why it is flagged, when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<String>,
}

/// How a goal went.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Retrospective {
    pub goal: u64,
    pub title: String,
    pub status: GoalStatus,
    pub created_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// From its creation to its end, or to now while it is open.
    pub minutes: f64,
    /// Its tasks (not the review tasks Mother Claude opens).
    pub tasks: Counts,
    /// Its tasks a review read, and those accepted at their first review.
    pub reviewed: u64,
    pub first_pass: u64,
    /// Its tasks' send-backs, by stage, in the template's order.
    pub sent_back: Vec<StageCount>,
    /// Failed runs of Mother Claude's checks on its tasks, and on its whole
    /// change.
    pub checks_failed: u64,
    pub whole_failed: u64,
    /// Times a new session of a role took one of its tasks over.
    pub fresh_sessions: u64,
    /// Rulings on its tasks, the lead's and the user's.
    pub rulings: u64,
    pub needed_you: NeededYou,
    /// What its work cost, every end of its tasks (estimates).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<Row>,
    pub roles: Vec<RoleRetro>,
    /// Where its tasks' time went, and the longest row of them.
    pub time: super::timing::GoalTime,
    pub estimate_note: &'static str,
}

/// A user's line in a history or a verdict (`user (…)`).
fn by_user(by: &str) -> bool {
    by.starts_with("user (")
}

/// The failed runs a gate run counts: those before it, and itself.
fn failed_runs(g: &GateRun) -> u64 {
    u64::from(g.failed_before) + u64::from(g.state.failed())
}

/// The send-backs of a task's work.
fn sent_backs(t: &Task) -> u64 {
    t.verdicts
        .iter()
        .filter(|v| v.verdict == VerdictKind::Changes)
        .count() as u64
}

/// A worker's task, not a review task.
fn work(t: &Task) -> bool {
    !t.is_review()
}

/// What `goal` asked of the user, on `board`.
pub fn needed_you(board: &Board, goal: u64) -> NeededYou {
    let mut n = NeededYou::default();
    if let Some(g) = board.goals.iter().find(|g| g.id == goal) {
        n.plans = g.history.iter().filter(|h| h.action == "asked").count() as u64;
        n.questions = g.questions.len() as u64;
        if let Some(r) = &g.review {
            n.verdicts += r.verdicts.iter().filter(|v| by_user(&v.by)).count() as u64;
        }
    }
    for t in board
        .tasks
        .iter()
        .filter(|t| t.goal_id == Some(goal) && work(t))
    {
        n.task_questions += t
            .history
            .iter()
            .filter(|h| h.action == "asked" && h.detail.as_deref() == Some("the user"))
            .count() as u64;
        n.verdicts += t.verdicts.iter().filter(|v| by_user(&v.by)).count() as u64;
        n.rulings += t
            .history
            .iter()
            .filter(|h| h.action == "ruling" && by_user(&h.by))
            .count() as u64;
    }
    n.total = n.plans + n.questions + n.task_questions + n.verdicts + n.rulings;
    n
}

/// A rate's Wilson bounds (low, high) of `s` in `n`, one-sided at [`Z`].
fn wilson(s: u64, n: u64) -> (f64, f64) {
    if n == 0 {
        return (0.0, 1.0);
    }
    let (s, n) = (s as f64, n as f64);
    let p = s / n;
    let z2 = Z * Z;
    let mid = (p + z2 / (2.0 * n)) / (1.0 + z2 / n);
    let half = Z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt() / (1.0 + z2 / n);
    ((mid - half).max(0.0), (mid + half).min(1.0))
}

/// Whether a role's record (`s` of `n` sent back) is clearly worse than
/// the rest of its team's (`so` of `no`): both long enough, and its lowest
/// likely rate above their highest.
pub fn clearly_above(s: u64, n: u64, so: u64, no: u64) -> bool {
    n >= FLAG_MIN_TASKS && no >= FLAG_MIN_TASKS && wilson(s, n).0 > wilson(so, no).1
}

/// How `goal` on `board` went, as of `now`; `None` when the board has no
/// such goal. Its cost is the caller's to add.
pub fn of(board: &Board, goal: u64, team: &Team, now: i64) -> Option<Retrospective> {
    let g = board.goals.iter().find(|g| g.id == goal)?;
    let tasks: Vec<&Task> = board
        .tasks
        .iter()
        .filter(|t| t.goal_id == Some(goal) && work(t))
        .collect();
    let mut counts = Counts::default();
    let mut stages: BTreeMap<String, u64> = BTreeMap::new();
    let (mut reviewed, mut first_pass, mut checks_failed) = (0, 0, 0);
    let (mut fresh, mut rulings) = (0, 0);
    for t in &tasks {
        counts.total += 1;
        match t.status {
            TaskStatus::Done => counts.done += 1,
            TaskStatus::Failed => counts.failed += 1,
            TaskStatus::Cancelled => counts.cancelled += 1,
            _ => counts.open += 1,
        }
        if !t.verdicts.is_empty() {
            reviewed += 1;
            first_pass += u64::from(t.status == TaskStatus::Done && sent_backs(t) == 0);
        }
        for v in t
            .verdicts
            .iter()
            .filter(|v| v.verdict == VerdictKind::Changes)
        {
            *stages.entry(v.stage.clone()).or_default() += 1;
        }
        checks_failed += t.gate.as_ref().map_or(0, failed_runs);
        fresh += t.history.iter().filter(|h| h.action == "fresh").count() as u64;
        rulings += t.history.iter().filter(|h| h.action == "ruling").count() as u64;
    }
    // The stages in the template's order, any other after.
    let order: Vec<String> = team
        .template
        .stages()
        .iter()
        .map(|s| s.id.clone())
        .collect();
    let at = |s: &str| order.iter().position(|o| o == s).unwrap_or(usize::MAX);
    let mut sent_back: Vec<StageCount> = stages
        .into_iter()
        .map(|(stage, count)| StageCount { stage, count })
        .collect();
    sent_back.sort_by_key(|s| (at(&s.stage), s.stage.clone()));
    // Each role's part here, and its record on the whole board.
    let mut record: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
    for t in board
        .tasks
        .iter()
        .filter(|t| work(t) && !t.verdicts.is_empty())
    {
        if let Some(r) = t.role.as_deref() {
            let e = record.entry(r).or_default();
            e.0 += 1;
            e.1 += u64::from(sent_backs(t) > 0);
        }
    }
    let (all_n, all_s) = record
        .values()
        .fold((0, 0), |(n, s), (rn, rs)| (n + rn, s + rs));
    let mut roles: BTreeMap<&str, RoleRetro> = BTreeMap::new();
    for t in &tasks {
        let Some(r) = t.role.as_deref() else {
            continue;
        };
        let e = roles.entry(r).or_insert_with(|| {
            let (n, s) = record.get(r).copied().unwrap_or_default();
            let (no, so) = (all_n - n, all_s - s);
            RoleRetro {
                role: r.to_string(),
                title: team.role(r).map_or(r, |d| d.title.as_str()).to_string(),
                reviewed: n,
                reviewed_sent_back: s,
                flag: clearly_above(s, n, so, no).then(|| {
                    format!(
                        "Sent back on {s} of its {n} reviewed tasks; the rest of the team on {so} \
                         of {no}."
                    )
                }),
                ..Default::default()
            }
        });
        e.tasks += 1;
        e.sent_back += u64::from(sent_backs(t) > 0);
    }
    let reviews: Vec<&Task> = board.tasks.iter().filter(|t| !work(t)).collect();
    let (time, spent) = super::timing::of(&tasks, &reviews, g.ended_at.unwrap_or(now));
    for (id, r) in &mut roles {
        if let Some(p) = spent.get(*id) {
            r.worked_ms = p.worked();
            r.waited_ms = p.waited();
        }
    }
    let end = g.ended_at.unwrap_or(now);
    Some(Retrospective {
        goal,
        title: g.title.clone(),
        status: g.status,
        created_at: g.created_at,
        ended_at: g.ended_at,
        minutes: ((end - g.created_at).max(0) as f64 / 6_000.0).round() / 10.0,
        tasks: counts,
        reviewed,
        first_pass,
        sent_back,
        checks_failed,
        whole_failed: g
            .review
            .as_ref()
            .and_then(|r| r.gate.as_ref())
            .map_or(0, failed_runs),
        fresh_sessions: fresh,
        rulings,
        needed_you: needed_you(board, goal),
        cost: None,
        roles: roles.into_values().collect(),
        time,
        estimate_note: reports::ESTIMATE_NOTE,
    })
}

/// `GET /api/teams/{id}/goals/{goal}/retrospective` → how the goal went.
pub async fn retrospective(
    _: Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
) -> ApiResult<Json<Retrospective>> {
    let team = team_of(&state, &id)?;
    let now = crate::claude::registry::now_ms();
    let (retro, goal_of) = state.teams.boards.read(&team.project, |b| {
        let goal_of: BTreeMap<u64, u64> = b
            .tasks
            .iter()
            .filter_map(|t| Some((t.id, t.goal_id?)))
            .collect();
        (of(b, goal, &team, now), goal_of)
    });
    let mut retro = retro.ok_or_else(|| ApiError::not_found("goal_not_found", "No such goal."))?;
    let records = state.scheduler.outcomes.all();
    let key = board::board_key(&team.project);
    let (costs, _, _) = reports::goals(&records, &key, |task| goal_of.get(&task).copied());
    retro.cost = costs
        .into_iter()
        .find(|c| c.goal == Some(goal))
        .map(|c| c.row);
    Ok(Json(retro))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{
        GateState, Goal, GoalReview, HistoryEntry, Question, Verdict,
    };
    use crate::orchestration::teams;
    use crate::orchestration::templates::{self, Review, Stage};

    fn team() -> Team {
        let mut template = templates::builtins().remove(0);
        let stage = |id: &str| Stage {
            id: id.into(),
            by: id.into(),
            ..Default::default()
        };
        template.review = Some(Review {
            stages: vec![stage("reviewer"), stage("lead")],
            ..Default::default()
        });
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

    fn verdict(stage: &str, kind: VerdictKind, by: &str) -> Verdict {
        Verdict {
            stage: stage.into(),
            verdict: kind,
            by: by.into(),
            ..Default::default()
        }
    }

    fn line(action: &str, by: &str, detail: Option<&str>) -> HistoryEntry {
        HistoryEntry {
            at: 1,
            by: by.into(),
            action: action.into(),
            detail: detail.map(str::to_string),
        }
    }

    fn task(id: u64, role: &str, goal: Option<u64>, status: TaskStatus) -> Task {
        Task {
            id,
            title: format!("Task {id}"),
            role: Some(role.into()),
            goal_id: goal,
            status,
            ..Default::default()
        }
    }

    const APPROVE: VerdictKind = VerdictKind::Approve;
    const CHANGES: VerdictKind = VerdictKind::Changes;

    #[test]
    fn how_a_goal_went_is_counted_from_its_board() {
        let team = team();
        let mut b = Board::new("/w/shop");
        b.goals.push(Goal {
            id: 1,
            title: "Checkout".into(),
            status: GoalStatus::Done,
            created_at: 60_000,
            ended_at: Some(60_000 + 90 * 60_000),
            history: vec![
                line("asked", "lead (lead)", None),
                line("asked", "lead (lead)", None),
            ],
            questions: vec![Question::default()],
            review: Some(GoalReview {
                verdicts: vec![verdict("lead", APPROVE, "user (phone)")],
                gate: Some(GateRun {
                    state: GateState::Passed,
                    failed_before: 1,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        // Accepted at its first review.
        let mut one = task(1, "frontend", Some(1), TaskStatus::Done);
        one.verdicts = vec![
            verdict("reviewer", APPROVE, "reviewer"),
            verdict("lead", APPROVE, "lead (lead)"),
        ];
        // Sent back twice at the reviewer's stage and once at yours, a new
        // session, a ruling of yours, two failed check runs.
        let mut two = task(2, "backend", Some(1), TaskStatus::Done);
        two.verdicts = vec![
            verdict("reviewer", CHANGES, "reviewer"),
            verdict("reviewer", CHANGES, "reviewer"),
            verdict("lead", CHANGES, "user (desktop)"),
            verdict("lead", APPROVE, "user (desktop)"),
        ];
        two.history = vec![
            line("fresh", "Mother Claude", Some("sent back in round 3")),
            line("ruling", "user (desktop)", Some("go on")),
            line("ruling", "lead (lead)", Some("go on")),
            line("asked", "backend", Some("the user")),
            line("asked", "backend", Some("the lead")),
        ];
        two.gate = Some(GateRun {
            state: GateState::Failed,
            failed_before: 1,
            ..Default::default()
        });
        // Open, never reviewed; a review task and another goal's task are
        // not this goal's work.
        let three = task(3, "frontend", Some(1), TaskStatus::Todo);
        let mut review = task(4, "reviewer", Some(1), TaskStatus::Done);
        review.review_of = Some(2);
        review.verdicts = vec![verdict("reviewer", CHANGES, "reviewer")];
        let other = task(5, "frontend", Some(2), TaskStatus::Done);
        b.tasks = vec![one, two, three, review, other];

        let r = of(&b, 1, &team, 0).unwrap();
        assert_eq!((r.title.as_str(), r.status), ("Checkout", GoalStatus::Done));
        assert_eq!(r.minutes, 90.0);
        assert_eq!(
            r.tasks,
            Counts {
                total: 3,
                done: 2,
                failed: 0,
                cancelled: 0,
                open: 1
            }
        );
        assert_eq!((r.reviewed, r.first_pass), (2, 1));
        assert_eq!(
            r.sent_back,
            vec![
                StageCount {
                    stage: "reviewer".into(),
                    count: 2
                },
                StageCount {
                    stage: "lead".into(),
                    count: 1
                },
            ]
        );
        assert_eq!((r.checks_failed, r.whole_failed), (2, 1));
        assert_eq!((r.fresh_sessions, r.rulings), (1, 2));
        assert_eq!(
            r.needed_you,
            NeededYou {
                plans: 2,
                questions: 1,
                task_questions: 1,
                verdicts: 3,
                rulings: 1,
                total: 8,
            }
        );
        let roles: Vec<(&str, &str, u64, u64)> = r
            .roles
            .iter()
            .map(|x| (x.role.as_str(), x.title.as_str(), x.tasks, x.sent_back))
            .collect();
        assert_eq!(
            roles,
            vec![
                ("backend", "Backend & API", 1, 1),
                ("frontend", "Frontend", 2, 0)
            ]
        );
        assert!(
            r.roles.iter().all(|x| x.flag.is_none()),
            "a record too short"
        );
        // An open goal runs to now; no such goal, nothing.
        b.goals[0].ended_at = None;
        assert_eq!(
            of(&b, 1, &team, 60_000 + 30 * 60_000).unwrap().minutes,
            30.0
        );
        assert!(of(&b, 7, &team, 0).is_none());
        let json = serde_json::to_value(of(&b, 1, &team, 0).unwrap()).unwrap();
        assert_eq!(json["neededYou"]["taskQuestions"], 1);
        assert_eq!(json["sentBack"][0]["stage"], "reviewer");
        assert!(json.get("cost").is_none() && json.get("endedAt").is_none());
    }

    #[test]
    fn a_role_is_flagged_only_on_a_record_clearly_worse_than_the_rest() {
        // Too short a record, either side.
        assert!(!clearly_above(4, 4, 0, 20));
        assert!(!clearly_above(5, 5, 0, 4));
        // Clearly worse, and only just not.
        assert!(clearly_above(5, 6, 1, 20));
        assert!(!clearly_above(3, 6, 2, 10));
        assert!(!clearly_above(2, 10, 2, 10), "the same rate");
        let (lo, hi) = wilson(0, 10);
        assert!(lo == 0.0 && hi > 0.0 && hi < 0.3, "{hi}");
        assert_eq!(wilson(0, 0), (0.0, 1.0));
        // On a board: the backend sent back on 5 of 6, the rest on 1 of 20.
        let team = team();
        let mut b = Board::new("/w/shop");
        b.goals.push(Goal {
            id: 1,
            ..Default::default()
        });
        let mut id = 0;
        let mut add = |role: &str, back: bool| {
            id += 1;
            let mut t = task(id, role, Some(1), TaskStatus::Done);
            t.verdicts = match back {
                true => vec![
                    verdict("reviewer", CHANGES, "reviewer"),
                    verdict("reviewer", APPROVE, "reviewer"),
                ],
                false => vec![verdict("reviewer", APPROVE, "reviewer")],
            };
            b.tasks.push(t);
        };
        for i in 0..6 {
            add("backend", i < 5);
        }
        for i in 0..20 {
            add("frontend", i < 1);
        }
        let r = of(&b, 1, &team, 0).unwrap();
        let backend = r.roles.iter().find(|x| x.role == "backend").unwrap();
        assert_eq!((backend.reviewed, backend.reviewed_sent_back), (6, 5));
        assert_eq!(
            backend.flag.as_deref(),
            Some("Sent back on 5 of its 6 reviewed tasks; the rest of the team on 1 of 20.")
        );
        assert!(r
            .roles
            .iter()
            .find(|x| x.role == "frontend")
            .unwrap()
            .flag
            .is_none());
    }
}
