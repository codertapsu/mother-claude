//! One application read at once (docs/TEAMS.md "One application in view"):
//! the team that leads it and the ones that work for it, each with its
//! goals and whose move each is, what the leading team has for it and what
//! that waits for, who is at work there and what it cost, with one list of
//! what any of them needs from the user.
//!
//! It is computed at each read — from the boards, one at a time, from each
//! team's own view and from the scheduler's records — and never stored. A
//! team without a link is an application of one.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;

use super::board::{self, Board, Goal, GoalStatus, Shared, Task, TaskStatus, WaitKind};
use super::links::{led_teams, LedByView, TeamName};
use super::moves::{self, Move, MoveKind, Who};
use super::needs::TeamNeed;
use super::reports::{self, Row};
use super::routes::team_of;
use super::teams::{self, PauseView, RoleState, Team};
use crate::server::auth::Authed;
use crate::server::error::ApiResult;
use crate::state::AppState;

/// `GET /api/teams/{id}/application`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Application {
    /// The team that leads it: its id.
    pub lead: String,
    /// That team, then the ones that work for it, by when they were started.
    pub teams: Vec<Member>,
    /// What any of them waits for from the user, oldest first.
    pub needs: Vec<TeamNeed>,
    /// What their work cost, together.
    pub total: Row,
    /// The ends of tasks whose usage is still being read.
    pub pending: u64,
    pub estimate_note: &'static str,
}

/// One team of it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub label: String,
    pub project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    pub template_name: String,
    /// How it works for the leading team; absent: it is the one that leads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub led_by: Option<LedByView>,
    pub stopped: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<PauseView>,
    pub sessions: Sessions,
    /// Its goals that have not ended, in its board's order.
    pub goals: Vec<GoalAt>,
    pub goals_done: usize,
    /// What the leading team has for it, in that board's order: its tasks
    /// that have not ended.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Given>,
    pub cost: Row,
}

/// Who is at work in a team.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sessions {
    /// Its roles.
    pub roles: usize,
    /// In a turn, and up between turns.
    pub running: usize,
    pub idle: usize,
    /// Not started yet, as capacity said not now.
    pub waiting: usize,
}

/// A goal, and where it stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalAt {
    pub id: u64,
    pub title: String,
    pub status: GoalStatus,
    /// The task of the leading team it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    /// Its tasks that are done, of those nobody cancelled (no reviews).
    pub done: usize,
    pub tasks: usize,
    /// The move that says most: yours, else one somebody has to decide,
    /// else the work under way; the oldest of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<Next>,
    /// How many more moves it waits for.
    #[serde(skip_serializing_if = "is_zero")]
    pub more: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    /// The change to the shared files its team was told of last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<Shared>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// Whose move it is, as a page says it ([`Move`] without the sentence its
/// session reads).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Next {
    pub who: Who,
    pub kind: MoveKind,
    /// The role whose move it is (`who: role`), and its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    pub since: i64,
}

/// A task of the leading team for one of the others.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Given {
    pub id: u64,
    pub title: String,
    pub status: TaskStatus,
    /// The leading team's goal it is for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    /// The goal it is on that team's board, once it was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub their_goal: Option<u64>,
    /// What it waits for, and what of the leading team's board that is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<WaitKind>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<After>,
}

/// A task or a goal another task waits for, and who does it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct After {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    pub title: String,
    /// The team that does the task, or the role (its title too; none for a
    /// kind of role).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<TeamName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_title: Option<String>,
    /// It ended without being done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
}

/// The teams of the application `team` is in: the one that leads it, then
/// the ones that work for it.
pub fn teams_of(state: &AppState, team: &Team) -> Vec<Team> {
    let by = team.led_by.as_ref();
    let lead = by.and_then(|l| state.teams.get(&l.team));
    let lead = lead.unwrap_or_else(|| team.clone());
    let mut out = led_teams(state, &lead.id);
    out.insert(0, lead);
    out
}

/// How much a move says of where its goal stands: what waits for you before
/// what waits for another decision, before the work under way, before what
/// only waits for its time.
fn rank(m: &Move) -> u8 {
    match (m.who, m.kind) {
        (Who::User, _) => 0,
        (_, MoveKind::Work | MoveKind::HandOut | MoveKind::Checks) => 2,
        (_, MoveKind::Later) => 3,
        _ => 1,
    }
}

/// A role's title, by its id.
type Title<'a> = &'a dyn Fn(&str) -> Option<String>;

fn titles(team: &Team) -> impl Fn(&str) -> Option<String> + '_ {
    |id| team.role(id).map(|r| r.title.clone())
}

/// The goals of `board` that have not ended, each with whose move it is
/// (`moves`: the team's) and what it cost so far (`costs`).
fn goals_at(
    board: &Board,
    moves: &[Move],
    costs: &BTreeMap<u64, f64>,
    title: Title<'_>,
) -> Vec<GoalAt> {
    // (A move the leading lead makes for another team names its own task.)
    let goal_of = |m: &Move| {
        let its = m.task.and_then(|t| board.get(t)).and_then(|t| t.goal_id);
        m.goal.or(its)
    };
    let at = |g: &Goal| {
        let mut own: Vec<&Move> = moves.iter().filter(|m| goal_of(m) == Some(g.id)).collect();
        own.sort_by_key(|m| (rank(m), m.since));
        let counted = |t: &&Task| {
            t.goal_id == Some(g.id) && !t.is_review() && t.status != TaskStatus::Cancelled
        };
        let tasks: Vec<&Task> = board.tasks.iter().filter(counted).collect();
        GoalAt {
            id: g.id,
            title: g.title.clone(),
            status: g.status,
            task: g.from.as_ref().map(|f| f.task),
            done: tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Done)
                .count(),
            tasks: tasks.len(),
            next: own.first().map(|m| Next {
                who: m.who,
                kind: m.kind,
                role_title: m.role.as_deref().and_then(title),
                role: m.role.clone(),
                team: m.team.clone(),
                task: m.task,
                since: m.since,
            }),
            more: own.len().saturating_sub(1),
            cost_usd: costs.get(&g.id).copied(),
            shared: {
                let known = g.from.as_ref().and_then(|f| f.shared.clone());
                known.filter(|s| s.told_at.is_some())
            },
        }
    };
    let open = board.goals.iter().filter(|g| !g.status.ended());
    open.map(at).collect()
}

/// What `board`, the leading team's, has for team `team`: its tasks that
/// have not ended, each with what it waits for there.
fn given_to(board: &Board, team: &str, title: Title<'_>) -> Vec<Given> {
    let mut out = Vec::new();
    for t in board.team_tasks(team) {
        let wait = t.wait.as_ref();
        let ended = |id: &u64| wait.is_some_and(|w| w.ended.contains(id));
        let task = |id: &u64| {
            let on = board.get(*id)?;
            let team = on.team.as_ref().map(|x| TeamName {
                team: x.id.clone(),
                label: x.label.clone(),
            });
            Some(After {
                task: Some(*id),
                title: on.title.clone(),
                role_title: on
                    .role
                    .as_deref()
                    .and_then(title)
                    .filter(|_| team.is_none()),
                role: on
                    .role
                    .clone()
                    .or(on.kind.clone())
                    .filter(|_| team.is_none()),
                team,
                ended: ended(id),
                ..Default::default()
            })
        };
        let goal = |id: &u64| {
            let on = board.goal(*id)?;
            Some(After {
                goal: Some(*id),
                title: on.title.clone(),
                ended: ended(id),
                ..Default::default()
            })
        };
        let after = match wait.map(|w| (&w.kind, &w.on)) {
            Some((WaitKind::Deps | WaitKind::Merge, on)) => on.iter().filter_map(task).collect(),
            Some((WaitKind::Goal | WaitKind::After, on)) => on.iter().filter_map(goal).collect(),
            _ => Vec::new(),
        };
        out.push(Given {
            id: t.id,
            title: t.title.clone(),
            status: t.status,
            goal: t.goal_id,
            their_goal: t.team.as_ref().and_then(|x| x.goal),
            wait: wait.map(|w| w.kind.clone()),
            after,
        });
    }
    out
}

/// `GET /api/teams/{id}/application`: the whole application team `id` is in,
/// whichever of its teams that is.
pub async fn read(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Application>> {
    let team = team_of(&state, &id)?;
    Ok(Json(view(&state, &team).await))
}

/// The application `team` is in, as it is now.
pub async fn view(state: &AppState, team: &Team) -> Application {
    let teams = teams_of(state, team);
    let lead = teams[0].clone();
    let records = state.scheduler.outcomes.all();
    let boards = &state.teams.boards;
    let mut out = Application {
        lead: lead.id.clone(),
        teams: Vec::with_capacity(teams.len()),
        needs: Vec::new(),
        total: Row::default(),
        pending: 0,
        estimate_note: reports::ESTIMATE_NOTE,
    };
    let mut keys = Vec::new();
    for team in &teams {
        let view = teams::view(state, team).await;
        let moves = moves::all(state, team);
        let key = board::board_key(&team.project);
        let goal_of: BTreeMap<u64, u64> = boards.read(&team.project, |b| {
            let with_goal = |t: &Task| Some((t.id, t.goal_id?));
            b.tasks.iter().filter_map(with_goal).collect()
        });
        let (costs, cost, _) = reports::goals(&records, &key, |t| goal_of.get(&t).copied());
        let costs = costs.iter().filter(|c| c.row.with_usage > 0);
        let costs = costs
            .filter_map(|c| Some((c.goal?, c.row.cost_usd)))
            .collect();
        keys.push(key);
        let (goals, goals_done) = boards.read(&team.project, |b| {
            let done = b.goals.iter().filter(|g| g.status == GoalStatus::Done);
            (goals_at(b, &moves, &costs, &titles(team)), done.count())
        });
        let tasks = match team.id == lead.id {
            true => Vec::new(),
            false => boards.read(&lead.project, |b| given_to(b, &team.id, &titles(&lead))),
        };
        let count = |s: RoleState| view.roles.iter().filter(|r| r.state == s).count();
        let sessions = Sessions {
            roles: view.roles.len(),
            running: count(RoleState::Running) + count(RoleState::Starting),
            idle: count(RoleState::Idle),
            waiting: count(RoleState::Waiting),
        };
        out.needs
            .extend(view.needs.into_iter().map(|need| TeamNeed {
                team: team.id.clone(),
                label: team.label.clone(),
                need,
            }));
        out.teams.push(Member {
            id: view.id,
            label: view.label,
            project: view.project,
            copy_of: view.copy_of,
            template_name: view.template_name,
            led_by: view.led_by,
            stopped: view.stopped,
            paused: view.paused,
            sessions,
            goals,
            goals_done,
            tasks,
            cost,
        });
    }
    out.needs.sort_by_key(|n| n.need.since.unwrap_or(i64::MAX));
    (out.total, out.pending) = reports::boards(&records, &keys);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{ForTeam, GoalFrom, Wait};

    fn goal(id: u64, status: GoalStatus) -> Goal {
        Goal {
            id,
            title: format!("Goal {id}"),
            status,
            ..Default::default()
        }
    }

    fn task(id: u64, goal: u64, status: TaskStatus) -> Task {
        Task {
            id,
            title: format!("Task {id}"),
            goal_id: Some(goal),
            role: Some("dev".into()),
            status,
            ..Default::default()
        }
    }

    fn move_(who: Who, kind: MoveKind, goal: Option<u64>, task: Option<u64>, since: i64) -> Move {
        Move {
            who,
            kind,
            role: None,
            team: None,
            what: String::new(),
            goal,
            task,
            since,
        }
    }

    fn titled(id: &str) -> Option<String> {
        (id == "dev").then(|| "Developer".to_string())
    }

    #[test]
    fn a_goal_says_whose_move_it_is_and_how_far_it_is() {
        let mut board = Board {
            goals: vec![
                goal(1, GoalStatus::Active),
                goal(2, GoalStatus::Done),
                goal(3, GoalStatus::Planning),
            ],
            tasks: vec![
                task(1, 1, TaskStatus::Done),
                task(2, 1, TaskStatus::InProgress),
                task(3, 1, TaskStatus::Cancelled),
                task(4, 1, TaskStatus::Todo),
                task(5, 1, TaskStatus::Claimed),
            ],
            ..Default::default()
        };
        // A review is no part of the work.
        board.tasks[4].review_of = Some(1);
        board.goals[2].from = Some(GoalFrom {
            team: "tm_lead".into(),
            task: 7,
            ..Default::default()
        });
        let moves = [
            move_(Who::Role, MoveKind::Work, Some(1), Some(2), 10),
            // The leading lead's for another team: it names its own task.
            move_(Who::Lead, MoveKind::Approve, None, Some(4), 40),
            move_(Who::Lead, MoveKind::Merge, Some(1), Some(1), 30),
            move_(Who::MotherClaude, MoveKind::HandOut, Some(1), Some(4), 5),
            // Nothing of a goal: not shown with one.
            move_(Who::User, MoveKind::Review, None, None, 1),
        ];
        let costs = BTreeMap::from([(1, 1.5)]);
        let at = goals_at(&board, &moves, &costs, &titled);
        let ids: Vec<u64> = at.iter().map(|g| g.id).collect();
        assert_eq!(ids, [1, 3], "the done one is over");
        let one = &at[0];
        assert_eq!((one.done, one.tasks, one.more), (1, 3, 3));
        let next = one.next.as_ref().unwrap();
        assert_eq!((next.who, next.kind), (Who::Lead, MoveKind::Merge));
        assert_eq!((next.task, next.since), (Some(1), 30));
        assert_eq!(one.cost_usd, Some(1.5));
        let other = &at[1];
        assert_eq!((other.task, other.tasks, other.more), (Some(7), 0, 0));
        assert_eq!((&other.next, other.cost_usd), (&None, None));

        // What waits for you comes first, however new.
        let mut moves = moves.to_vec();
        moves.push(move_(Who::User, MoveKind::Answer, Some(1), None, 99));
        let at = goals_at(&board, &moves, &costs, &titled);
        assert_eq!(at[0].next.as_ref().map(|n| n.who), Some(Who::User));
        assert_eq!(at[0].more, 4);
    }

    #[test]
    fn a_teams_task_says_what_it_waits_for_and_who_does_that() {
        let for_team = |id: &str, goal: Option<u64>| {
            Some(ForTeam {
                id: id.into(),
                label: format!("shop-{id}"),
                goal,
                ..Default::default()
            })
        };
        let wait = |kind: WaitKind, on: &[u64], ended: &[u64]| {
            Some(Wait {
                kind,
                on: on.to_vec(),
                ended: ended.to_vec(),
                ..Default::default()
            })
        };
        let mut board = Board {
            goals: vec![goal(1, GoalStatus::Planning)],
            tasks: (1..=7).map(|n| task(n, 1, TaskStatus::Todo)).collect(),
            ..Default::default()
        };
        let t = &mut board.tasks;
        t[0].status = TaskStatus::InProgress;
        t[1].team = for_team("ride", Some(4));
        t[1].wait = wait(WaitKind::Team, &[4], &[]);
        t[2].team = for_team("pay", None);
        t[2].wait = wait(WaitKind::Deps, &[1, 2], &[2]);
        t[3].team = for_team("pay", None);
        t[3].wait = wait(WaitKind::Goal, &[1], &[]);
        t[4].team = for_team("pay", Some(9));
        t[4].status = TaskStatus::Review;
        t[5].team = for_team("pay", Some(8));
        t[5].status = TaskStatus::Done;

        let pay = given_to(&board, "pay", &titled);
        let ids: Vec<u64> = pay.iter().map(|g| g.id).collect();
        assert_eq!(ids, [3, 4, 5], "its own, and none that is over");
        assert_eq!(pay[0].wait, Some(WaitKind::Deps));
        assert_eq!(
            pay[0].after,
            [
                After {
                    task: Some(1),
                    title: "Task 1".into(),
                    role: Some("dev".into()),
                    role_title: Some("Developer".into()),
                    ..Default::default()
                },
                After {
                    task: Some(2),
                    title: "Task 2".into(),
                    team: Some(TeamName {
                        team: "ride".into(),
                        label: "shop-ride".into(),
                    }),
                    ended: true,
                    ..Default::default()
                },
            ]
        );
        let plan = After {
            goal: Some(1),
            title: "Goal 1".into(),
            ..Default::default()
        };
        assert_eq!(pay[1].after, [plan]);
        assert_eq!((pay[2].their_goal, &pay[2].wait), (Some(9), &None));
        let ride = given_to(&board, "ride", &titled);
        assert_eq!((ride[0].their_goal, ride[0].after.len()), (Some(4), 0));
    }
}
