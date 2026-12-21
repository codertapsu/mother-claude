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
//! Its whole output is kept in `<app data>/gates/<team>/<task>-<run>.log`
//! (0600; the last [`LOGS_KEPT`] runs of a task, gone with the team). The
//! board keeps its state, so a run Mother Claude's restart (or its team's
//! stop) cut waits for its turn again. It runs only the commands the
//! person who started, last resumed or last changed the team confirmed
//! (`Team::gate_sha256`), and never one the classifier flags
//! (`pending::sensitive_command`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::json;

use super::board::{BoardError, GateEnd, GateState, GateStep, Task, TaskStatus};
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

/// The gate that runs on this computer.
#[derive(Debug)]
struct Running {
    team: String,
    task: u64,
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

    /// The gate that runs: its team, task and run.
    pub fn current(&self) -> Option<(String, u64, u32)> {
        self.lock()
            .as_ref()
            .map(|r| (r.team.clone(), r.task, r.run))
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

    /// Stop the gate that runs, when it is run `run` of task `task` of
    /// `team` (any run of anything: `None`).
    fn stop(&self, which: Option<(&str, u64, u32)>, why: Stop) -> bool {
        let mut g = self.lock();
        let Some(r) = g.as_mut() else {
            return false;
        };
        if which.is_some_and(|(team, task, run)| (team, task, run) != (&r.team, r.task, r.run)) {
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
    team_dir(state, team).map(|d| d.join(format!("{task}-{run}.log")))
}

/// The folder for a run's log, made private, with the task's older logs
/// gone but the last [`LOGS_KEPT`] (this one counted).
fn prepare_log(state: &AppState, team: &str, task: u64, run: u32) -> Option<PathBuf> {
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
    for old in 1..=run.saturating_sub(LOGS_KEPT) {
        let _ = std::fs::remove_file(dir.join(format!("{task}-{old}.log")));
    }
    Some(dir.join(format!("{task}-{run}.log")))
}

/// A team's gate logs go with it.
pub fn forget_team(state: &AppState, team: &str) {
    if let Some(dir) = team_dir(state, team) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// One step of the gates, from the launcher's loop: the gate that runs is
/// stopped when nothing waits for it any more (cut when its team was
/// stopped, to run again); with none running, a run the board says runs
/// is one a restart cut (it waits again), and the gate that waited longest
/// among the teams that run starts.
pub async fn pump(state: &AppState) {
    if let Some((team_id, task, run)) = state.teams.gates.current() {
        let team = state.teams.get(&team_id);
        let wanted = team.as_ref().is_some_and(|t| {
            state.teams.boards.read(&t.project, |b| {
                b.get(task).is_some_and(|x| {
                    x.status == TaskStatus::Review
                        && x.gate
                            .as_ref()
                            .is_some_and(|g| g.run == run && g.state == GateState::Running)
                })
            })
        });
        let which = Some((team_id.as_str(), task, run));
        match team {
            Some(t) if t.stopped && wanted => {
                state
                    .teams
                    .gates
                    .stop(which, Stop::Cut("its team was stopped".into()));
            }
            _ if !wanted => {
                state
                    .teams
                    .gates
                    .stop(which, Stop::Cancel("as its task went on without it".into()));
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
    // A paused team's wait for it to go on (one that runs finishes, as a
    // step does).
    let next = teams
        .iter()
        .filter(|t| !t.stopped && t.paused.is_none())
        .flat_map(|t| {
            state
                .teams
                .boards
                .read(&t.project, |b| b.gates_queued())
                .into_iter()
                .map(move |(id, run, at)| (at, t.id.clone(), id, run))
        })
        .min();
    if let Some((_, team, task, run)) = next {
        start(state, &team, task, run).await;
    }
}

/// End run `run` of `task` before it ran (`note`: why it could not).
async fn not_run(state: &AppState, team: &Team, task: u64, run: u32, note: String) {
    let rule = team.review_rule();
    let end = GateEnd {
        state: GateState::Error,
        note: Some(note),
        ..Default::default()
    };
    let change = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            Ok::<_, BoardError>(b.gate_ended(task, run, end, &rule, now_ms()))
        })
        .ok();
    if let Some((change, settled)) = change {
        if let Some(c) = change {
            super::delegation::on_change(state, &team.id, c).await;
        }
        super::delegation::on_changes(state, &team.id, settled).await;
    }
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
        Err(why) => return not_run(state, &team, task_id, run, why).await,
    };
    // Each a check of its template as it is now, whose commands were
    // confirmed when the team was started, last resumed or last changed.
    let checks = team.template.checks();
    let known = parts
        .iter()
        .all(|(check, cmd)| checks.iter().any(|c| &c.id == check && &c.cmd == cmd));
    if !known || team.gate_sha256.is_none() || team.gate_sha256 != team.template.checks_sha256() {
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
        return not_run(state, &team, task_id, run, why.to_string()).await;
    }
    let env = crate::pending::DangerEnv::current(Some(&dir.to_string_lossy()));
    for (_, cmd) in &parts {
        if let Some(why) = crate::pending::sensitive_command(cmd, &env) {
            let why = format!("the command {why}, which Mother Claude never runs unasked");
            return not_run(state, &team, task_id, run, why).await;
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
        task: task_id,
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
    let log = prepare_log(state, &team.id, task_id, run);
    let parts: Vec<Part> = parts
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
        .collect();
    let st = state.clone();
    tokio::spawn(async move {
        job(&st, &team, task_id, run, &parts, stepped, &dir, log, rx).await;
    });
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
    task: u64,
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
            .filter(|r| r.team == team.id && r.task == task && r.run == run)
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
        .filter(|r| r.team == team.id && r.task == task && r.run == run)
        .and_then(|r| r.stop.clone());
    let cmds: Vec<&str> = parts.iter().map(|p| p.cmd.as_str()).collect();
    let now = now_ms();
    let rule = state
        .teams
        .get(&team.id)
        .unwrap_or_else(|| team.clone())
        .review_rule();
    let outcome = end.as_ref().map(|e| e.state);
    let applied = state.teams.boards.mutate_settled(&team.project, |b| {
        Ok::<_, BoardError>(match end {
            Some(end) => b.gate_ended(task, run, end, &rule, now),
            None => {
                let why = match &stop {
                    Some(Stop::Cut(w)) => w.as_str(),
                    _ => "it was stopped",
                };
                b.gate_cut(task, run, why, now)
            }
        })
    });
    *state.teams.gates.lock() = None;
    if let Ok((change, settled)) = applied {
        if let Some(c) = change {
            super::delegation::on_change(state, &team.id, c).await;
        }
        super::delegation::on_changes(state, &team.id, settled).await;
    }
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "team.gate".into(),
            principal: Some("system".into()),
            detail: Some(json!({
                "team": team.id,
                "task": task,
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
    if state
        .teams
        .gates
        .stop(Some((&team.id, task, run)), Stop::Cancel(why.clone()))
    {
        let _ = tokio::time::timeout(CANCEL_WAIT, ended).await;
        return true;
    }
    // The board says it runs, and nothing here runs it (a restart cut it,
    // and the loop has yet to see it).
    end_on_board(state, team, task, GateState::Running, &why).await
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
