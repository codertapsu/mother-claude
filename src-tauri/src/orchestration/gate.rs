//! Mother Claude runs a team's gate and checks (docs/TEAMS.md "The gate",
//! "Checks"): with `integration.gateRunner: auto`, a worker's `task_done`
//! queues a run of those for its folder and class (`Board::finish_with`),
//! and this runs them in turn in the role's own worktree on this computer —
//! one run at a time on a computer, each command with the time the
//! template gives it — through what runs another computer's commands
//! (`machines::work::shell`: a scrubbed environment, the whole process tree
//! ended on a cancel or a timeout). Its end goes back to the board
//! (`Board::gate_ended`): a pass is verified evidence and opens the review,
//! a failure sends the task back with the output.
//!
//! The checks marked `whole` run on a goal's whole change instead, in the
//! same lane: once the goal's work has ended, before its final review
//! (`Board::open_final_review_with`), in `<app data>/gates/<team>/whole` —
//! a detached worktree of the home repository set to the team's branch
//! (`machines::code::reset_work_tree`: the files git ignores stay between
//! runs, so dependencies install once; the user's checkout is never
//! touched). Its end goes to `Board::whole_ended`: a pass opens the review,
//! a failure asks the lead for the fix tasks.
//!
//! Its whole output is kept in `<app data>/gates/<team>/<task>-<run>.log`
//! (`goal-<goal>-<run>.log` for a goal's; 0600; the last [`LOGS_KEPT`]
//! runs of each, gone with the team, the work folder too). The
//! board keeps its state, so a run Mother Claude's restart (or its team's
//! stop) cut waits for its turn again. It runs only the commands the
//! person who started, last resumed or last changed the team confirmed
//! (`Team::gate_sha256`), and never one the classifier flags
//! (`pending::sensitive_command`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::json;

use super::board::{
    BoardError, Change, GateEnd, GateState, GateStep, GoalChange, Task, TaskStatus,
};
use super::teams::Team;
use crate::machines::work::output::Output;
use crate::machines::work::shell::{self, Ending, Shell, Sink};
use crate::state::AppState;

/// The runs of one task whose logs are kept (the last ones).
pub const LOGS_KEPT: u32 = 3;
/// What of a run's output stays in memory for its tail.
const TAIL_KEEP: usize = 64 * 1024;
/// What of it the board's tail is taken from.
const TAIL_BYTES: usize = 16 * 1024;
/// The folder of the logs, in the app data dir.
const DIR: &str = "gates";
/// The work folder of a team's runs on goals' whole changes, in its
/// folder there.
const WHOLE: &str = "whole";
/// How long a cancel waits for its run to end.
const CANCEL_WAIT: Duration = Duration::from_secs(15);

/// Why a running gate is being stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Stop {
    /// Cancelled (`by desktop`, `as its task went on without it`): it ends.
    Cancel(String),
    /// Cut (its team was stopped): it waits for its turn again.
    Cut(String),
}

/// What a run checks: a task's work, or a goal's whole change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Task(u64),
    Goal(u64),
}

impl Subject {
    /// The name of its logs: the task's id, or `goal-<id>`.
    fn key(self) -> String {
        match self {
            Self::Task(t) => t.to_string(),
            Self::Goal(g) => format!("goal-{g}"),
        }
    }
}

/// The gate that runs on this computer.
#[derive(Debug)]
struct Running {
    team: String,
    subject: Subject,
    run: u32,
    cancel: tokio::sync::watch::Sender<bool>,
    stop: Option<Stop>,
}

/// The gates of this computer (`state.teams.gates`): at most one runs.
#[derive(Debug, Default)]
pub struct Gates {
    running: Mutex<Option<Running>>,
    /// Signalled whenever a run ends.
    ended: tokio::sync::Notify,
    /// The time each command gets, in place of its template's minutes
    /// (tests shorten it).
    timeout: Mutex<Option<Duration>>,
}

impl Gates {
    fn lock(&self) -> MutexGuard<'_, Option<Running>> {
        self.running.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The gate that runs: its team, what it checks and its run.
    pub fn current(&self) -> Option<(String, Subject, u32)> {
        self.lock()
            .as_ref()
            .map(|r| (r.team.clone(), r.subject, r.run))
    }

    /// Give every command `d` instead of its template's minutes (`None`:
    /// the template's again). For tests.
    pub fn set_timeout(&self, d: Option<Duration>) {
        *self.timeout.lock().unwrap_or_else(|p| p.into_inner()) = d;
    }

    /// The time a command its template gives `minutes` gets.
    fn timeout_for(&self, minutes: u32) -> Duration {
        self.timeout
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .unwrap_or_else(|| Duration::from_secs(u64::from(minutes) * 60))
    }

    /// Stop the gate that runs, when it is run `run` of `subject` of
    /// `team` (any run of anything: `None`).
    fn stop(&self, which: Option<(&str, Subject, u32)>, why: Stop) -> bool {
        let mut g = self.lock();
        let Some(r) = g.as_mut() else {
            return false;
        };
        if which.is_some_and(|(team, subject, run)| {
            (team, subject, run) != (r.team.as_str(), r.subject, r.run)
        }) {
            return false;
        }
        r.stop.get_or_insert(why);
        let _ = r.cancel.send(true);
        true
    }
}

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// How long `d` is, as a note says it ("30 min", "2 s").
fn spoken(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        s if s >= 60 && s % 60 == 0 => format!("{} min", s / 60),
        s => format!("{s} s"),
    }
}

/// The folder of a team's gate logs.
fn team_dir(state: &AppState, team: &str) -> Option<PathBuf> {
    state.teams.data_dir().map(|d| d.join(DIR).join(team))
}

/// Where run `run` of task `task`'s gate keeps its output.
pub fn log_path(state: &AppState, team: &str, task: u64, run: u32) -> Option<PathBuf> {
    log_of(state, team, Subject::Task(task), run)
}

/// Where run `run` on goal `goal`'s whole change keeps its output.
pub fn whole_log_path(state: &AppState, team: &str, goal: u64, run: u32) -> Option<PathBuf> {
    log_of(state, team, Subject::Goal(goal), run)
}

fn log_of(state: &AppState, team: &str, subject: Subject, run: u32) -> Option<PathBuf> {
    team_dir(state, team).map(|d| d.join(format!("{}-{run}.log", subject.key())))
}

/// The work folder of a team's runs on goals' whole changes.
fn whole_dir(state: &AppState, team: &str) -> Option<PathBuf> {
    team_dir(state, team).map(|d| d.join(WHOLE))
}

/// The folder for a run's log, made private, with the older logs of what
/// it checks gone but the last [`LOGS_KEPT`] (this one counted).
fn prepare_log(state: &AppState, team: &str, subject: Subject, run: u32) -> Option<PathBuf> {
    let dir = team_dir(state, team)?;
    if let Err(e) = std::fs::create_dir_all(&dir) {
        tracing::warn!(error = %e, "the gate's log folder could not be made");
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for d in [dir.parent(), Some(dir.as_path())].into_iter().flatten() {
            let _ = std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700));
        }
    }
    let key = subject.key();
    for old in 1..=run.saturating_sub(LOGS_KEPT) {
        let _ = std::fs::remove_file(dir.join(format!("{key}-{old}.log")));
    }
    Some(dir.join(format!("{key}-{run}.log")))
}

/// A team's gate logs go with it, and its work folder for goals' whole
/// changes, unregistered from the home repository first (a run there is
/// stopped and waited for).
pub async fn forget_team(state: &AppState, team: &Team) {
    let running = state
        .teams
        .gates
        .current()
        .filter(|(t, _, _)| *t == team.id);
    if let Some((_, subject, run)) = running {
        let ended = state.teams.gates.ended.notified();
        tokio::pin!(ended);
        ended.as_mut().enable();
        let which = Some((team.id.as_str(), subject, run));
        if state
            .teams
            .gates
            .stop(which, Stop::Cancel("as its team was removed".into()))
        {
            let _ = tokio::time::timeout(CANCEL_WAIT, ended).await;
        }
    }
    let Some(dir) = team_dir(state, &team.id) else {
        return;
    };
    let git = state.machines.moves.git();
    let home = PathBuf::from(&team.project);
    let _ = tokio::task::spawn_blocking(move || {
        let whole = dir.join(WHOLE);
        if whole.exists() {
            if let Err(e) = crate::machines::code::remove_work_tree(&git, &home, &whole) {
                tracing::warn!(error = %e, "a team's work folder could not be removed from its repository");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    })
    .await;
}

/// One step of the gates, from the launcher's loop: the gate that runs is
/// stopped when nothing waits for it any more (cut when its team was
/// stopped, to run again); with none running, a run the board says runs
/// is one a restart cut (it waits again), and the gate that waited longest
/// among the teams that run starts.
pub async fn pump(state: &AppState) {
    if let Some((team_id, subject, run)) = state.teams.gates.current() {
        let team = state.teams.get(&team_id);
        let wanted = team.as_ref().is_some_and(|t| {
            state.teams.boards.read(&t.project, |b| match subject {
                Subject::Task(task) => b.get(task).is_some_and(|x| {
                    x.status == TaskStatus::Review
                        && x.gate
                            .as_ref()
                            .is_some_and(|g| g.run == run && g.state == GateState::Running)
                }),
                Subject::Goal(g) => b
                    .whole_run(g)
                    .is_some_and(|x| x.run == run && x.state == GateState::Running),
            })
        });
        let which = Some((team_id.as_str(), subject, run));
        match team {
            Some(t) if t.stopped && wanted => {
                state
                    .teams
                    .gates
                    .stop(which, Stop::Cut("its team was stopped".into()));
            }
            _ if !wanted => {
                let why = match subject {
                    Subject::Task(_) => "as its task went on without it",
                    Subject::Goal(_) => "as its goal went on without it",
                };
                state.teams.gates.stop(which, Stop::Cancel(why.into()));
            }
            _ => {}
        }
        return;
    }
    let teams = state.teams.all();
    let now = now_ms();
    for team in &teams {
        // Read first: a board is written only when it has one to cut.
        if state
            .teams
            .boards
            .read(&team.project, |b| b.gates_running().is_empty())
        {
            continue;
        }
        let cut = state
            .teams
            .boards
            .mutate(&team.project, |b| {
                Ok::<_, BoardError>(
                    b.gates_running()
                        .into_iter()
                        .filter_map(|(id, run)| b.gate_cut(id, run, "Mother Claude stopped", now))
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        super::delegation::on_changes(state, &team.id, cut).await;
    }
    for team in &teams {
        if state
            .teams
            .boards
            .read(&team.project, |b| b.whole_running().is_empty())
        {
            continue;
        }
        let cut = state
            .teams
            .boards
            .mutate(&team.project, |b| {
                Ok::<_, BoardError>(
                    b.whole_running()
                        .into_iter()
                        .filter_map(|(g, run)| b.whole_cut(g, run, "Mother Claude stopped", now))
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        for c in cut {
            super::delegation::on_goal_change(state, &team.id, c).await;
        }
    }
    // A paused team's wait for it to go on (one that runs finishes, as a
    // step does).
    let next = teams
        .iter()
        .filter(|t| !t.stopped && t.paused.is_none())
        .flat_map(|t| {
            let (tasks, goals) = state
                .teams
                .boards
                .read(&t.project, |b| (b.gates_queued(), b.whole_queued()));
            let tasks = tasks
                .into_iter()
                .map(|(id, run, at)| (at, t.id.clone(), Subject::Task(id), run));
            let goals = goals
                .into_iter()
                .map(|(id, run, at)| (at, t.id.clone(), Subject::Goal(id), run));
            tasks.chain(goals).collect::<Vec<_>>()
        })
        .min();
    match next {
        Some((_, team, Subject::Task(task), run)) => start(state, &team, task, run).await,
        Some((_, team, Subject::Goal(g), run)) => start_whole(state, &team, g, run).await,
        None => {}
    }
}

/// What the board made of a run's end, for those it concerns.
enum Ended {
    Task(Box<Option<Change>>),
    Goal(Box<Option<GoalChange>>),
}

/// Apply how run `run` of `subject` ended on the board (`None`: it was cut,
/// `why`, and waits for its turn again), settled.
fn apply_end(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    end: Option<GateEnd>,
    why: &str,
) -> Option<(Ended, Vec<Change>)> {
    let rule = state
        .teams
        .get(&team.id)
        .unwrap_or_else(|| team.clone())
        .review_rule();
    let now = now_ms();
    state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            Ok::<_, BoardError>(match (subject, end) {
                (Subject::Task(t), Some(end)) => {
                    Ended::Task(Box::new(b.gate_ended(t, run, end, &rule, now)))
                }
                (Subject::Task(t), None) => Ended::Task(Box::new(b.gate_cut(t, run, why, now))),
                (Subject::Goal(g), Some(end)) => {
                    Ended::Goal(Box::new(b.whole_ended(g, run, end, &rule, now)))
                }
                (Subject::Goal(g), None) => Ended::Goal(Box::new(b.whole_cut(g, run, why, now))),
            })
        })
        .ok()
}

/// Tell those a run's end concerns ([`apply_end`]).
async fn tell(state: &AppState, team: &str, ended: Option<(Ended, Vec<Change>)>) {
    let Some((ended, settled)) = ended else {
        return;
    };
    match ended {
        Ended::Task(c) => {
            if let Some(c) = *c {
                super::delegation::on_change(state, team, c).await;
            }
        }
        Ended::Goal(c) => {
            if let Some(c) = *c {
                super::delegation::on_goal_change(state, team, c).await;
            }
        }
    }
    super::delegation::on_changes(state, team, settled).await;
}

/// End run `run` of `subject` before it ran (`note`: why it could not).
async fn not_run(state: &AppState, team: &Team, subject: Subject, run: u32, note: String) {
    let end = GateEnd {
        state: GateState::Error,
        note: Some(note),
        ..Default::default()
    };
    let ended = apply_end(state, team, subject, run, Some(end), "");
    tell(state, &team.id, ended).await;
}

/// Where task `task`'s gate runs: its role's own worktree on this computer.
fn worktree_of(team: &Team, task: &Task) -> Result<PathBuf, String> {
    let role = task
        .role
        .as_deref()
        .and_then(|r| team.role(r))
        .ok_or_else(|| "its task has no role of this team".to_string())?;
    if team.gate_rule().is_none_or(|g| !g.roles.contains(&role.id)) {
        return Err(format!(
            "the team does not have Mother Claude run its gate for the {} role",
            role.id
        ));
    }
    match super::work::checkout_of(team, role) {
        Some(c) if c.own => Ok(c.path),
        _ => Err(format!(
            "the {} role's worktree is not there ({})",
            role.id,
            team.base_of(role)
        )),
    }
}

/// Start run `run` of task `task_id`'s gate in its role's worktree, when
/// everything it needs is there; else it ends at once, saying why.
async fn start(state: &AppState, team_id: &str, task_id: u64, run: u32) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let Some(task) = state
        .teams
        .boards
        .read(&team.project, |b| b.get(task_id).cloned())
    else {
        return;
    };
    let Some(g) = task.gate.as_ref() else {
        return;
    };
    let parts: Vec<(String, String)> = g
        .parts()
        .into_iter()
        .map(|(check, cmd)| (check.to_string(), cmd.to_string()))
        .collect();
    let stepped = !g.steps.is_empty();
    let dir = match worktree_of(&team, &task) {
        Ok(d) => d,
        Err(why) => return not_run(state, &team, Subject::Task(task_id), run, why).await,
    };
    // Each a check of its template as it is now, whose commands were
    // confirmed when the team was started, last resumed or last changed.
    let checks = team.template.checks();
    let known = parts
        .iter()
        .all(|(check, cmd)| checks.iter().any(|c| &c.id == check && &c.cmd == cmd));
    if !known || !team.commands_confirmed() {
        let why = match parts.len() {
            1 => {
                "its command is not the one confirmed when the team was started or last \
                  resumed: resume the team to confirm it"
            }
            _ => {
                "its commands are not the ones confirmed when the team was started or last \
                  resumed: resume the team to confirm them"
            }
        };
        return not_run(state, &team, Subject::Task(task_id), run, why.to_string()).await;
    }
    if let Some(why) = elsewhere(&team, &parts) {
        return not_run(state, &team, Subject::Task(task_id), run, why).await;
    }
    let env = crate::pending::DangerEnv::current(Some(&dir.to_string_lossy()));
    for (_, cmd) in &parts {
        if let Some(why) = crate::pending::sensitive_command(cmd, &env) {
            let why = format!("the command {why}, which Mother Claude never runs unasked");
            return not_run(state, &team, Subject::Task(task_id), run, why).await;
        }
    }
    let git = state.machines.moves.git();
    let at = dir.clone();
    let commit = tokio::task::spawn_blocking(move || crate::machines::code::head_of(&git, &at))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
    let (cancel, rx) = tokio::sync::watch::channel(false);
    *state.teams.gates.lock() = Some(Running {
        team: team.id.clone(),
        subject: Subject::Task(task_id),
        run,
        cancel,
        stop: None,
    });
    let started = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            Ok::<_, BoardError>(b.gate_started(task_id, run, commit, now_ms()))
        })
        .ok()
        .flatten();
    let Some(change) = started else {
        *state.teams.gates.lock() = None;
        return;
    };
    super::delegation::on_change(state, &team.id, change).await;
    let log = prepare_log(state, &team.id, Subject::Task(task_id), run);
    let parts = parts_of(state, &team, parts);
    let st = state.clone();
    tokio::spawn(async move {
        let subject = Subject::Task(task_id);
        job(&st, &team, subject, run, &parts, stepped, &dir, log, rx).await;
    });
}

/// Start run `run` on goal `g`'s whole change, when everything it needs
/// is there: its commands the team's checks on the whole change as
/// confirmed, the team's branch read — then its work folder is set to it,
/// and the commands run there, at the home folder's place in it. Else it
/// ends at once, saying why.
async fn start_whole(state: &AppState, team_id: &str, g: u64, run: u32) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let Some(x) = state
        .teams
        .boards
        .read(&team.project, |b| b.whole_run(g).cloned())
    else {
        return;
    };
    if x.run != run || x.state != GateState::Queued {
        return;
    }
    let subject = Subject::Goal(g);
    let parts: Vec<(String, String)> = x
        .parts()
        .into_iter()
        .map(|(check, cmd)| (check.to_string(), cmd.to_string()))
        .collect();
    let checks = team.template.checks();
    let known = parts.iter().all(|(check, cmd)| {
        checks
            .iter()
            .any(|c| &c.id == check && &c.cmd == cmd && c.on_whole())
    });
    if !known || !team.commands_confirmed() {
        let why = "its commands are not the ones confirmed when the team was started or last \
                   resumed: resume the team to confirm them";
        return not_run(state, &team, subject, run, why.to_string()).await;
    }
    if let Some(why) = elsewhere(&team, &parts) {
        return not_run(state, &team, subject, run, why).await;
    }
    let Some(folder) = whole_dir(state, &team.id) else {
        let why = "Mother Claude has no data folder to run it in".to_string();
        return not_run(state, &team, subject, run, why).await;
    };
    let home = PathBuf::from(&team.project);
    let Some(head) = super::delegation::branch_tip(state, &team).await else {
        let why = "the team's branch could not be read in the home folder (is it a git \
                   repository?)"
            .to_string();
        return not_run(state, &team, subject, run, why).await;
    };
    let dir = match super::work::prefix_in(state, &home).await {
        Some(p) => folder.join(p),
        None => folder.clone(),
    };
    let env = crate::pending::DangerEnv::current(Some(&dir.to_string_lossy()));
    for (_, cmd) in &parts {
        if let Some(why) = crate::pending::sensitive_command(cmd, &env) {
            let why = format!("the command {why}, which Mother Claude never runs unasked");
            return not_run(state, &team, subject, run, why).await;
        }
    }
    let (cancel, rx) = tokio::sync::watch::channel(false);
    *state.teams.gates.lock() = Some(Running {
        team: team.id.clone(),
        subject,
        run,
        cancel,
        stop: None,
    });
    let started = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            Ok::<_, BoardError>(b.whole_started(g, run, Some(head.clone()), now_ms()))
        })
        .ok()
        .flatten();
    let Some(change) = started else {
        *state.teams.gates.lock() = None;
        return;
    };
    super::delegation::on_goal_change(state, &team.id, change).await;
    let log = prepare_log(state, &team.id, subject, run);
    let parts = parts_of(state, &team, parts);
    let st = state.clone();
    tokio::spawn(async move {
        let git = st.machines.moves.git();
        let (repo, at, commit) = (home.clone(), folder.clone(), head.clone());
        let reset = tokio::task::spawn_blocking(move || {
            crate::machines::code::reset_work_tree(&git, &repo, &at, &commit)
        })
        .await;
        let why = match reset {
            Ok(Ok(_)) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(e) => Some(e.to_string()),
        };
        match why {
            None => job(&st, &team, subject, run, &parts, true, &dir, log, rx).await,
            Some(e) => {
                let end = GateEnd {
                    state: GateState::Error,
                    note: Some(format!(
                        "its work folder could not be set to the team's branch ({e})"
                    )),
                    ..Default::default()
                };
                let ended = apply_end(&st, &team, subject, run, Some(end), "");
                *st.teams.gates.lock() = None;
                tell(&st, &team.id, ended).await;
                st.teams.gates.ended.notify_waiters();
                st.teams.nudge();
            }
        }
    });
}

/// Why a run does not start here: one of its checks (`parts`: their ids and
/// commands) is for another computer.
fn elsewhere(team: &Team, parts: &[(String, String)]) -> Option<String> {
    let on = |check: &String| team.check_machines.get(check)?.machine.as_ref();
    let (check, _) = parts.iter().find(|(check, _)| on(check).is_some())?;
    let name = &team.check_machines[check].name;
    Some(format!(
        "the check {check} is for {name}, and Mother Claude does not run checks on another \
         computer yet"
    ))
}

/// A run's commands, each with the time its check gives it.
fn parts_of(state: &AppState, team: &Team, parts: Vec<(String, String)>) -> Vec<Part> {
    let checks = team.template.checks();
    parts
        .into_iter()
        .map(|(check, cmd)| {
            let minutes = checks.iter().find(|c| c.id == check).map_or_else(
                || team.template.gate_minutes(),
                |c| team.template.check_minutes(c),
            );
            Part {
                check,
                cmd,
                timeout: state.teams.gates.timeout_for(minutes),
            }
        })
        .collect()
}

/// One command of a run, with the time it gets.
#[derive(Debug, Clone)]
struct Part {
    check: String,
    cmd: String,
    timeout: Duration,
}

/// How one command ended, as the run's end and its step say it: `None`
/// when the run was cut, to run again.
fn ended_as(
    ending: &Result<Ending, String>,
    tail: String,
    stop: &Option<Stop>,
    timeout: Duration,
) -> Option<GateEnd> {
    Some(match ending {
        Ok(Ending::Exited(Some(0))) => GateEnd {
            state: GateState::Passed,
            exit: Some(0),
            tail,
            ..Default::default()
        },
        Ok(Ending::Exited(code)) => GateEnd {
            state: GateState::Failed,
            exit: *code,
            tail,
            ..Default::default()
        },
        Ok(Ending::TimedOut) => GateEnd {
            state: GateState::TimedOut,
            tail,
            note: Some(format!("within {}", spoken(timeout))),
            ..Default::default()
        },
        Ok(Ending::Cancelled) => match stop {
            Some(Stop::Cut(_)) => return None,
            Some(Stop::Cancel(why)) => GateEnd {
                state: GateState::Cancelled,
                tail,
                note: Some(why.clone()),
                ..Default::default()
            },
            None => GateEnd {
                state: GateState::Cancelled,
                tail,
                ..Default::default()
            },
        },
        Err(e) => GateEnd {
            state: GateState::Error,
            tail,
            note: Some(format!(
                "{} would not start ({e})",
                Shell::here().kind.label()
            )),
            ..Default::default()
        },
    })
}

/// Run the gate's commands in turn, each into the run's log, and apply how
/// the run ended: the first that does not pass ends it.
#[allow(clippy::too_many_arguments)]
async fn job(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    parts: &[Part],
    stepped: bool,
    dir: &Path,
    log: Option<PathBuf>,
    cancel: tokio::sync::watch::Receiver<bool>,
) {
    let began = std::time::Instant::now();
    let mut steps: Vec<GateStep> = Vec::new();
    let mut end: Option<GateEnd> = None;
    let mut cut = false;
    let mut exit = None;
    for part in parts {
        let out = Arc::new(Mutex::new(Output::new(log.as_deref(), TAIL_KEEP)));
        if stepped {
            let head = format!("── {}: {} ──\n", part.check, part.cmd);
            out.lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(head.as_bytes());
        }
        let into = out.clone();
        let sink: Sink = Arc::new(move |b: &[u8]| {
            into.lock().unwrap_or_else(|p| p.into_inner()).push(b);
        });
        let deadline = tokio::time::Instant::now() + part.timeout;
        let cancelled = *cancel.borrow();
        let ending = match cancelled {
            // Cancelled between two commands: the next does not start.
            true => Ok(Ending::Cancelled),
            false => {
                shell::execute(
                    Shell::here(),
                    &part.cmd,
                    dir,
                    sink,
                    cancel.clone(),
                    deadline,
                )
                .await
            }
        };
        if let Ok(Ending::Exited(code)) = &ending {
            exit = *code;
        }
        let tail = {
            let mut o = out.lock().unwrap_or_else(|p| p.into_inner());
            o.flush();
            o.tail(TAIL_BYTES)
        };
        let stop = state
            .teams
            .gates
            .lock()
            .as_ref()
            .filter(|r| r.team == team.id && r.subject == subject && r.run == run)
            .and_then(|r| r.stop.clone());
        let Some(this) = ended_as(
            &ending.map_err(|e| e.to_string()),
            tail,
            &stop,
            part.timeout,
        ) else {
            cut = true;
            break;
        };
        steps.push(GateStep {
            check: part.check.clone(),
            cmd: part.cmd.clone(),
            state: this.state,
            exit: this.exit,
            tail: this.tail.clone(),
            note: this.note.clone(),
            ..Default::default()
        });
        let passed = this.state == GateState::Passed;
        end = Some(this);
        if !passed {
            break;
        }
    }
    let end = match cut {
        true => None,
        false => end.map(|mut e| {
            if stepped {
                e.steps = steps;
            }
            e
        }),
    };
    let stop = state
        .teams
        .gates
        .lock()
        .as_ref()
        .filter(|r| r.team == team.id && r.subject == subject && r.run == run)
        .and_then(|r| r.stop.clone());
    let cmds: Vec<&str> = parts.iter().map(|p| p.cmd.as_str()).collect();
    let outcome = end.as_ref().map(|e| e.state);
    let why = match &stop {
        Some(Stop::Cut(w)) => w.as_str(),
        _ => "it was stopped",
    };
    let ended = apply_end(state, team, subject, run, end, why);
    *state.teams.gates.lock() = None;
    tell(state, &team.id, ended).await;
    let (what, id) = match subject {
        Subject::Task(t) => ("task", t),
        Subject::Goal(g) => ("goal", g),
    };
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "team.gate".into(),
            principal: Some("system".into()),
            detail: Some(json!({
                "team": team.id,
                what: id,
                "run": run,
                "state": outcome.map_or("cut", GateState::as_str),
                "exit": exit,
                "ms": began.elapsed().as_millis() as u64,
                "commandSha256": super::board::commands_sha256(&cmds),
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
    state.teams.gates.ended.notify_waiters();
    state.teams.nudge();
}

/// Cancel task `task`'s gate on `team` (`by`: who, for its note): one that
/// waits ends at once, one that runs has its process tree ended. Whether
/// there was one to cancel.
pub async fn cancel(state: &AppState, team: &Team, task: u64, by: &str) -> bool {
    let why = format!("by {by}");
    // One that waits, as the board says when it changes: a run that starts
    // meanwhile finds nothing to start.
    if end_on_board(state, team, task, GateState::Queued, &why).await {
        return true;
    }
    let Some(run) = state.teams.boards.read(&team.project, |b| {
        b.get(task)
            .filter(|t| t.gate_pending())
            .and_then(|t| t.gate.as_ref())
            .filter(|g| g.state == GateState::Running)
            .map(|g| g.run)
    }) else {
        return false;
    };
    let ended = state.teams.gates.ended.notified();
    tokio::pin!(ended);
    ended.as_mut().enable();
    if state.teams.gates.stop(
        Some((&team.id, Subject::Task(task), run)),
        Stop::Cancel(why.clone()),
    ) {
        let _ = tokio::time::timeout(CANCEL_WAIT, ended).await;
        return true;
    }
    // The board says it runs, and nothing here runs it (a restart cut it,
    // and the loop has yet to see it).
    end_on_board(state, team, task, GateState::Running, &why).await
}

/// Cancel the run on goal `g`'s whole change (`by`: who, for its note): one
/// that waits ends at once, one that runs has its process tree ended; its
/// final review goes on without it. Whether there was one to cancel.
pub async fn cancel_whole(state: &AppState, team: &Team, g: u64, by: &str) -> bool {
    let why = format!("by {by}");
    if end_whole_on_board(state, team, g, GateState::Queued, &why).await {
        return true;
    }
    let Some(run) = state.teams.boards.read(&team.project, |b| {
        b.whole_run(g)
            .filter(|x| x.state == GateState::Running)
            .map(|x| x.run)
    }) else {
        return false;
    };
    let ended = state.teams.gates.ended.notified();
    tokio::pin!(ended);
    ended.as_mut().enable();
    if state.teams.gates.stop(
        Some((&team.id, Subject::Goal(g), run)),
        Stop::Cancel(why.clone()),
    ) {
        let _ = tokio::time::timeout(CANCEL_WAIT, ended).await;
        return true;
    }
    end_whole_on_board(state, team, g, GateState::Running, &why).await
}

/// End goal `g`'s run on its whole change on the board as cancelled
/// (`why`), when it is in `state` there as the board changes. Whether it
/// was.
async fn end_whole_on_board(
    state: &AppState,
    team: &Team,
    g: u64,
    at: GateState,
    why: &str,
) -> bool {
    let rule = team.review_rule();
    let applied = state.teams.boards.mutate_settled(&team.project, |b| {
        let run = b.whole_run(g).filter(|x| x.state == at).map(|x| x.run);
        let end = GateEnd {
            state: GateState::Cancelled,
            note: Some(why.to_string()),
            ..Default::default()
        };
        Ok::<_, BoardError>(run.and_then(|run| b.whole_ended(g, run, end, &rule, now_ms())))
    });
    match applied {
        Ok((Some(c), settled)) => {
            super::delegation::on_goal_change(state, &team.id, c).await;
            super::delegation::on_changes(state, &team.id, settled).await;
            true
        }
        _ => false,
    }
}

/// End task `task`'s gate on the board as cancelled (`why`), when it is in
/// `state` there as the board changes. Whether it was.
async fn end_on_board(state: &AppState, team: &Team, task: u64, at: GateState, why: &str) -> bool {
    let rule = team.review_rule();
    let applied = state.teams.boards.mutate_settled(&team.project, |b| {
        let run = b
            .get(task)
            .filter(|t| t.gate_pending())
            .and_then(|t| t.gate.as_ref())
            .filter(|g| g.state == at)
            .map(|g| g.run);
        let end = GateEnd {
            state: GateState::Cancelled,
            note: Some(why.to_string()),
            ..Default::default()
        };
        Ok::<_, BoardError>(run.and_then(|run| b.gate_ended(task, run, end, &rule, now_ms())))
    });
    match applied {
        Ok((Some(c), settled)) => {
            super::delegation::on_change(state, &team.id, c).await;
            super::delegation::on_changes(state, &team.id, settled).await;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_reads_in_minutes_when_it_is_whole_ones() {
        assert_eq!(spoken(Duration::from_secs(30 * 60)), "30 min");
        assert_eq!(spoken(Duration::from_secs(2)), "2 s");
        assert_eq!(spoken(Duration::from_secs(90)), "90 s");
    }
}
