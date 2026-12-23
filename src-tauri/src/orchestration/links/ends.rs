//! What ends while another team waits for it (docs/TEAMS.md "Teams that work
//! for a team"): a team that is stopped or removed, a task for a team or a
//! goal of the leading team that is cancelled. The person is told first
//! what waits (`409 confirm_links`), and what is left of a link once one of
//! its teams is gone is settled at the next pass ([`settle_gone`]).

use std::borrow::Cow;

use super::*;
use crate::orchestration::needs::{Need, NeedKind};

/// Something of another team that waits for what is about to end, or that
/// ends with it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Linked {
    #[serde(flatten)]
    pub team: TeamName,
    /// It leads: its task waits here. Else it works for this team: its goal
    /// is the work.
    pub leads: bool,
    /// The leading team's task.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    /// The goal that task is on the board of the team that works on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    /// What it is called (empty: no goal of it is open).
    pub title: String,
    /// The tasks of that goal that have not ended.
    pub open_tasks: usize,
}

impl Linked {
    /// "task 7 «Pay» of the shop team", "shop-pay (its goal 3 «Pay»)".
    fn words(&self) -> String {
        let (label, title) = (&self.team.label, &self.title);
        match (self.leads, self.task, self.goal) {
            (true, Some(task), _) => format!("task {task} «{title}» of the {label} team"),
            (false, _, Some(goal)) => format!("{label} (its goal {goal} «{title}»)"),
            _ => label.clone(),
        }
    }
}

fn listed(links: &[Linked]) -> String {
    let all: Vec<String> = links.iter().map(Linked::words).collect();
    all.join(", ")
}

/// How a team ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Stop,
    Remove,
}

/// The tasks of the team `team` works for that wait for it — also while
/// that team is stopped, when `for_good`: they fail then all the same.
fn asked_of_it(state: &AppState, team: &Team, for_good: bool) -> Vec<Linked> {
    let leader = team.led_by.as_ref().and_then(|l| state.teams.get(&l.team));
    let Some(leader) = leader.filter(|l| for_good || !l.stopped) else {
        return Vec::new();
    };
    let tasks = state
        .teams
        .boards
        .read(&leader.project, |b| b.team_tasks(&team.id));
    let link = |t: Task| Linked {
        team: TeamName::of(&leader),
        leads: true,
        task: Some(t.id),
        goal: t.team.and_then(|x| x.goal),
        title: t.title,
        open_tasks: 0,
    };
    // (What it has handed over is that team's to review.)
    let waits = tasks.into_iter().filter(|t| t.status == TaskStatus::Todo);
    waits.map(link).collect()
}

/// The goals `leader` gave that are open on the boards of the teams that
/// work for it; a team without one is named alone when `every`.
fn given_by_it(state: &AppState, leader: &Team, every: bool) -> Vec<Linked> {
    let mut out = Vec::new();
    for team in led_teams(state, &leader.id) {
        let goals = open_goals(state, leader, &team);
        if goals.is_empty() && every {
            out.push(Linked {
                team: TeamName::of(&team),
                leads: false,
                task: None,
                goal: None,
                title: String::new(),
                open_tasks: 0,
            });
        }
        out.extend(goals);
    }
    out
}

/// The goals `leader` gave `team` that are open there.
fn open_goals(state: &AppState, leader: &Team, team: &Team) -> Vec<Linked> {
    state.teams.boards.read(&team.project, |b| {
        let link = |g: Goal| Linked {
            team: TeamName::of(team),
            leads: false,
            task: g.from.as_ref().map(|f| f.task),
            goal: Some(g.id),
            open_tasks: b.open_tasks_of(g.id),
            title: g.title,
        };
        b.goals_from(&leader.id).into_iter().map(link).collect()
    })
}

/// `409 confirm_links` (with `links`: what of other teams waits, or ends
/// with it) until the person said so.
fn confirm(links: Vec<Linked>, message: String) -> ApiError {
    ApiError::conflict("confirm_links", message).with("links", json!(links))
}

/// Whether `team` may end so: what other teams have open with it is
/// confirmed first.
pub fn check_end(state: &AppState, team: &Team, end: End, confirmed: bool) -> ApiResult<()> {
    if confirmed {
        return Ok(());
    }
    let asked = asked_of_it(state, team, end == End::Remove);
    if let Some(first) = asked.first() {
        let (label, list) = (&first.team.label, listed(&asked));
        let then = match end {
            End::Stop => "It stays open until this team runs again.".to_string(),
            End::Remove => format!(
                "Without this team it fails, and the lead of the {label} team decides what \
                 becomes of it. This team's goal for it is cancelled, and what it made so far \
                 stays in its folder."
            ),
        };
        let what = format!("Another team waits for this one: {list}. {then}");
        return Err(confirm(asked, what));
    }
    let running = |l: &Linked| state.teams.get(&l.team.team).is_some_and(|t| !t.stopped);
    let given: Vec<Linked> = match end {
        End::Stop => given_by_it(state, team, false)
            .into_iter()
            .filter(running)
            .collect(),
        End::Remove => given_by_it(state, team, true),
    };
    if given.is_empty() {
        return Ok(());
    }
    let list = listed(&given);
    let then = match end {
        End::Stop => {
            "They go on with what they have. Until this team runs again nothing more is handed to \
             them or taken over from them, and what they ask its lead is yours to answer."
        }
        End::Remove => {
            "Each becomes a team of its own: what it asks is yours to answer, and its work stays \
             in its own folder."
        }
    };
    let what = format!("Other teams work for this one: {list}. {then}");
    Err(confirm(given, what))
}

/// Whether task `id` of `leader` may be cancelled: the goal it is on another
/// team's board goes with it.
pub fn check_task(state: &AppState, leader: &Team, id: u64, confirmed: bool) -> ApiResult<()> {
    let links = match confirmed {
        true => Vec::new(),
        false => goals_of_tasks(state, leader, |t| t.id == id),
    };
    let Some(l) = links.first() else {
        return Ok(());
    };
    let what = format!(
        "The {} team works on this task, as its goal {} «{}»{}. That goal is cancelled with it.",
        l.team.label,
        l.goal.unwrap_or_default(),
        l.title,
        match l.open_tasks {
            0 => String::new(),
            1 => " (1 open task)".into(),
            n => format!(" ({n} open tasks)"),
        }
    );
    Err(confirm(links, what))
}

/// Whether goal `id` of `team` may be cancelled: the leading team's task it
/// is fails, and the goals its own tasks are on other teams' boards go with
/// it.
pub fn check_goal(state: &AppState, team: &Team, id: u64, confirmed: bool) -> ApiResult<()> {
    if confirmed {
        return Ok(());
    }
    let mine = |l: &Linked| l.goal == Some(id);
    let asked = asked_of_it(state, team, true).into_iter();
    let asked: Vec<Linked> = asked.filter(mine).collect();
    if !asked.is_empty() {
        let what = format!(
            "Another team waits for this goal: it is {}. Cancelled, it fails that task.",
            listed(&asked)
        );
        return Err(confirm(asked, what));
    }
    let links = goals_of_tasks(state, team, |t| t.goal_id == Some(id));
    if links.is_empty() {
        return Ok(());
    }
    let what = format!(
        "Other teams work on tasks of this goal: {}. Their goals are cancelled with it.",
        listed(&links)
    );
    Err(confirm(links, what))
}

/// The open goals on other teams' boards that the tasks of `leader` are
/// that `of` takes.
fn goals_of_tasks(state: &AppState, leader: &Team, of: impl Fn(&Task) -> bool) -> Vec<Linked> {
    let mut out = Vec::new();
    for team in led_teams(state, &leader.id) {
        let tasks = state
            .teams
            .boards
            .read(&leader.project, |b| b.team_tasks(&team.id));
        let ids: Vec<u64> = tasks.iter().filter(|t| of(t)).map(|t| t.id).collect();
        let goals = open_goals(state, leader, &team).into_iter();
        out.extend(goals.filter(|l| l.task.is_some_and(|t| ids.contains(&t))));
    }
    out
}

// ─────────────────────── while a team is stopped, or gone ───────────────────────

/// `team` as far as who answers for its goals goes: while the team it works
/// for is stopped, nobody's but the user's.
pub fn led_now<'a>(state: &AppState, team: &'a Team) -> Cow<'a, Team> {
    let stopped = |l: &LedBy| state.teams.get(&l.team).is_none_or(|t| t.stopped);
    match team.led_by.as_ref().is_some_and(stopped) {
        true => Cow::Owned(Team {
            led_by: None,
            ..team.clone()
        }),
        false => Cow::Borrowed(team),
    }
}

/// What `leader` needs from the user as teams it leads are stopped: its
/// tasks wait for them. (They stopped them: since when is no news.)
pub fn needs_of(state: &AppState, leader: &Team) -> Vec<Need> {
    let boards = &state.teams.boards;
    let mut out = Vec::new();
    for team in led_teams(state, &leader.id) {
        if !team.stopped {
            continue;
        }
        let tasks = boards.read(&leader.project, |b| b.team_tasks(&team.id));
        let waits = |t: &&Task| t.wait.as_ref().is_some_and(|w| w.kind == WaitKind::Team);
        let tasks: Vec<&Task> = tasks.iter().filter(waits).collect();
        let Some(first) = tasks.first() else {
            continue;
        };
        let more = match tasks.len() - 1 {
            0 => String::new(),
            n => format!(" (and {n} more)"),
        };
        let mut need = Need::new(
            NeedKind::TeamStopped,
            None,
            &first.title,
            format!(
                "Task {} waits for the {} team{more}, which is stopped: resume that team, or \
                 cancel the task.",
                first.id, team.label
            ),
        );
        need.task = Some(first.id);
        need.waits_for = Some(TeamName::of(&team));
        out.push(need);
    }
    out
}

/// `team` was stopped, or runs again: who answers for the goals of the teams
/// linked to it, and what needs the user there, may be another's now.
fn views_changed(state: &AppState, team: &Team) {
    if let Some(l) = &team.led_by {
        state.teams.view_changed(&l.team);
    }
    for led in led_teams(state, &team.id) {
        state.teams.view_changed(&led.id);
    }
}

/// The leading lead hears that the user stopped `team`, or lets it go on:
/// what of its board that is. Only while its session runs.
pub async fn tell_leader(state: &AppState, team: &Team, stopped: bool) {
    views_changed(state, team);
    let asked = asked_of_it(state, team, false);
    let leader = team.led_by.as_ref().and_then(|l| state.teams.get(&l.team));
    let (Some(leader), false) = (leader, asked.is_empty()) else {
        return;
    };
    let Some(lead) = leader.lead().map(|l| l.id.clone()) else {
        return;
    };
    let ids: Vec<u64> = asked.iter().filter_map(|l| l.task).collect();
    let (tasks, wait) = (
        super::super::board::tasks_named(&ids),
        if ids.len() == 1 { "waits" } else { "wait" },
    );
    let what = match stopped {
        true => format!(
            "The user stopped the {} team: your {tasks} {wait} until it runs again.",
            team.label
        ),
        false => format!(
            "The {} team runs again, and goes on with your {tasks}.",
            team.label
        ),
    };
    let text = format!("[Mother Claude · team] {what}");
    super::super::delegation::tell_live(state, &leader, &lead, &text).await;
}

/// What is left of a link once a team is gone: one that worked for it is a
/// team of its own from here on, and the tasks for one that is gone fail.
pub async fn settle_gone(state: &AppState) {
    let teams = state.teams.all();
    let there = |id: &str| teams.iter().any(|t| t.id == id);
    for team in &teams {
        let gone = team.led_by.as_ref().filter(|l| !there(&l.team));
        if gone.is_some() {
            on_its_own(state, team).await;
        }
    }
    for leader in teams.iter().filter(|t| !t.stopped) {
        let boards = &state.teams.boards;
        let named = boards.read(&leader.project, |b| b.teams_waited_for());
        let works = |id: &str| {
            let team = teams.iter().find(|t| t.id == id);
            team.is_some_and(|t| t.led_by.as_ref().is_some_and(|l| l.team == leader.id))
        };
        for id in named.iter().filter(|id| !works(id)) {
            let failed = boards.mutate_settled(&leader.project, |b| {
                Ok::<_, BoardError>(b.team_gone(id, now_ms()))
            });
            if let Ok((changes, settled)) = failed {
                super::super::delegation::on_changes(state, &leader.id, changes).await;
                super::super::delegation::on_changes(state, &leader.id, settled).await;
            }
        }
    }
}

/// `team` is being removed: what the team it works for gave it to do is
/// nobody's any more. A team started in its folder later would do it, and
/// hand it to nobody.
pub fn leave(state: &AppState, team: &Team) {
    let leader = team.led_by.as_ref().and_then(|l| state.teams.get(&l.team));
    let Some(leader) = leader else {
        return;
    };
    let why = format!("The {} team was removed before it was done.", team.label);
    let _ = state.teams.boards.mutate(&team.project, |b| {
        b.link_gone(&leader.id, Some(&why), now_ms());
        Ok::<_, BoardError>(())
    });
}

/// The team `team` worked for is gone.
async fn on_its_own(state: &AppState, team: &Team) {
    let from = team.led_by.as_ref().map(|l| l.team.clone());
    let from = from.unwrap_or_default();
    let boards = &state.teams.boards;
    let goals = boards.read(&team.project, |b| b.goals_from(&from));
    let _ = boards.mutate(&team.project, |b| {
        b.link_gone(&from, None, now_ms());
        Ok::<_, BoardError>(())
    });
    set(state, team, None);
    let label = goals
        .iter()
        .find_map(|g| g.from.as_ref())
        .map_or("leading".to_string(), |f| f.label.clone());
    let ids: Vec<u64> = goals.iter().map(|g| g.id).collect();
    let open = match ids.is_empty() {
        true => String::new(),
        false => format!(
            " What it asked for goes on here ({}): your user answers what waits for an answer, \
             and the work stays in this team's code.",
            super::super::board::goals_named(&ids)
        ),
    };
    if let Some(lead) = team.lead() {
        let text = format!(
            "[Mother Claude · team] The user removed the {label} team, which this one worked for: \
             this team is one of its own now, and may change every file its roles may.{open}"
        );
        super::super::delegation::tell_live(state, team, &lead.id, &text).await;
    }
    super::super::delegation::publish_team(state, &team.id).await;
}
