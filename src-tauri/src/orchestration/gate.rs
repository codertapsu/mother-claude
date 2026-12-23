//! Mother Claude runs a team's gate and checks (docs/TEAMS.md "The gate",
//! "Checks"): with `integration.gateRunner: auto`, a worker's `task_done`
//! queues a run of those for its folder and class (`Board::finish_with`),
//! and this runs them in turn in the role's own worktree on this computer —
//! one at a time on a computer, each command with the time the template
//! gives it — through what runs another computer's commands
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
//! A check that names another computer runs there ([`there`], docs/TEAMS.md
//! "Checks on other computers"): a run then has a lane for each computer,
//! its steps in turn in each, the computers side by side, all on one
//! commit; the first step that does not pass ends the run. A team with such
//! a check has the tasks of its roles on other computers checked too, on
//! the commit each brought back: here in a work folder of the team's own
//! (`<app data>/gates/<team>/tasks`), as a goal's whole change is.
//!
//! Its whole output is kept in `<app data>/gates/<team>/<task>-<run>.log`
//! (`goal-<goal>-<run>.log` for a goal's, `…-<run>-<check>.log` for a check
//! on another computer; 0600; the last [`LOGS_KEPT`] runs of each, gone
//! with the team, the work folders too). The board keeps its state, so a
//! run Mother Claude's restart (or its team's stop) cut waits for its turn
//! again. It runs only the commands the person who started, last resumed or
//! last changed the team confirmed, each on the computer they confirmed it
//! for (`Team::gate_sha256`), and never one the classifier flags
//! (`pending::sensitive_command`). The files a check on a whole change
//! names are kept on its goal once its command passed ([`packages`]).

mod packages;
mod there;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::json;
use tokio::sync::watch;

use super::board::{
    Board, BoardError, GateEnd, GateNews, GateRun, GateState, GateStep, ReviewRule,
};
use super::teams::Team;
use crate::machines::code;
use crate::machines::work::files;
use crate::machines::work::output::Output;
use crate::machines::work::shell::{self, Ending, Shell, Sink};
use crate::state::AppState;

/// What a run checks: a task's work, or a goal's whole change.
pub use super::board::GateOf as Subject;
pub use packages::file as package_file;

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
/// The same of an application put together from several repositories, and
/// the repository of Mother Claude's own it is a worktree of.
const TOGETHER: &str = "app";
const TOGETHER_GIT: &str = "app.git";
/// The one of its runs on the tasks of roles on other computers (with the
/// folder slot they work in, when that is not the home folder).
const TASKS: &str = "tasks";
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

impl Subject {
    /// The name of its logs: the task's id, or `goal-<id>`.
    fn key(self) -> String {
        match self {
            Self::Task(t) => t.to_string(),
            Self::Goal(g) => format!("goal-{g}"),
        }
    }
}

/// The computer commands run on, one at a time on each: this one (`None`),
/// or a paired one by its id.
type Lane = Option<String>;

/// What runs in a lane.
#[derive(Debug)]
struct Running {
    team: String,
    subject: Subject,
    run: u32,
    lane: Lane,
    cancel: watch::Sender<bool>,
    stop: Option<Stop>,
}

impl Running {
    fn is(&self, team: &str, subject: Subject, run: u32) -> bool {
        (self.team.as_str(), self.subject, self.run) == (team, subject, run)
    }
}

/// The gates Mother Claude runs (`state.teams.gates`): at most one on each
/// computer.
#[derive(Debug, Default)]
pub struct Gates {
    running: Mutex<Vec<Running>>,
    /// Signalled whenever a lane's part of a run ends.
    ended: tokio::sync::Notify,
    /// The time each command gets, in place of its template's minutes
    /// (tests shorten it).
    timeout: Mutex<Option<Duration>>,
    /// Until when a computer that could not run a team's checks is not
    /// asked again (epoch ms), by the team and the computer.
    held: Mutex<HashMap<(String, String), i64>>,
    /// The computers a team's checks have waited long for, that its user
    /// was told of ([`tell_waits`]).
    told: Mutex<Told>,
    /// When the packages of goals long ended were last looked for (epoch
    /// ms, [`packages::sweep`]).
    swept: Mutex<i64>,
    /// Held while an application is put together: one at a time.
    together: tokio::sync::Mutex<()>,
}

/// The waits for a computer the user was told of: each once, and none that
/// had waited that long before the first look after a start.
#[derive(Debug, Default)]
struct Told {
    first: Option<i64>,
    /// By the team and the computer.
    done: std::collections::HashSet<(String, String)>,
}

impl Told {
    /// Which of `waits` — a team, a computer and since when — the user is
    /// told of at `now`, once they have waited `long`. One that is over is
    /// forgotten: back, it is news again.
    fn due(
        &mut self,
        waits: &[(String, String, i64)],
        long: i64,
        now: i64,
    ) -> Vec<(String, String)> {
        let first = *self.first.get_or_insert(now);
        let key = |(t, m, _): &(String, String, i64)| (t.clone(), m.clone());
        self.done.retain(|d| waits.iter().any(|w| key(w) == *d));
        let mut out = Vec::new();
        for w in waits.iter().filter(|(_, _, since)| now - since >= long) {
            if self.done.insert(key(w)) && w.2 + long > first {
                out.push(key(w));
            }
        }
        out
    }
}

impl Gates {
    fn lock(&self) -> MutexGuard<'_, Vec<Running>> {
        self.running.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What runs: its team, what it checks, its run and its lane.
    fn jobs(&self) -> Vec<(String, Subject, u32, Lane)> {
        self.lock()
            .iter()
            .map(|r| (r.team.clone(), r.subject, r.run, r.lane.clone()))
            .collect()
    }

    /// What runs, on whichever computer: its team, what it checks and its
    /// run (the first of them).
    pub fn current(&self) -> Option<(String, Subject, u32)> {
        let first = self.jobs().into_iter().next();
        first.map(|(team, subject, run, _)| (team, subject, run))
    }

    /// Take `lane` for run `run` of `subject`: what its cancel reaches.
    /// `None`: something runs there.
    fn begin(
        &self,
        team: &str,
        subject: Subject,
        run: u32,
        lane: &Lane,
    ) -> Option<watch::Receiver<bool>> {
        let mut g = self.lock();
        if g.iter().any(|r| r.lane == *lane) {
            return None;
        }
        let (cancel, rx) = watch::channel(false);
        g.push(Running {
            team: team.to_string(),
            subject,
            run,
            lane: lane.clone(),
            cancel,
            stop: None,
        });
        Some(rx)
    }

    /// `lane` is free again.
    fn end(&self, lane: &Lane) {
        self.lock().retain(|r| r.lane != *lane);
    }

    /// Why what runs in `lane` is being stopped.
    fn stop_of(&self, lane: &Lane) -> Option<Stop> {
        self.lock()
            .iter()
            .find(|r| r.lane == *lane)
            .and_then(|r| r.stop.clone())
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

    /// Stop run `run` of `subject` of `team`, on every computer it runs on.
    /// Whether it ran on any.
    fn stop(&self, team: &str, subject: Subject, run: u32, why: Stop) -> bool {
        let mut any = false;
        for r in self.lock().iter_mut().filter(|r| r.is(team, subject, run)) {
            r.stop.get_or_insert(why.clone());
            let _ = r.cancel.send(true);
            any = true;
        }
        any
    }

    /// Whether run `run` of `subject` of `team` runs on a computer.
    fn runs(&self, team: &str, subject: Subject, run: u32) -> bool {
        self.lock().iter().any(|r| r.is(team, subject, run))
    }

    /// Stop it, and wait for it to end (at most [`CANCEL_WAIT`]). Whether it
    /// ran.
    async fn stop_and_wait(&self, team: &str, subject: Subject, run: u32, why: Stop) -> bool {
        if !self.stop(team, subject, run, why) {
            return false;
        }
        let _ = tokio::time::timeout(CANCEL_WAIT, async {
            loop {
                let ended = self.ended.notified();
                tokio::pin!(ended);
                ended.as_mut().enable();
                if !self.runs(team, subject, run) {
                    break;
                }
                ended.await;
            }
        })
        .await;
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
    log_of(state, team, Subject::Task(task), run, None)
}

/// Where run `run` on goal `goal`'s whole change keeps its output.
pub fn whole_log_path(state: &AppState, team: &str, goal: u64, run: u32) -> Option<PathBuf> {
    log_of(state, team, Subject::Goal(goal), run, None)
}

/// Where run `run` of `subject` keeps its output here, or that of `check`
/// on another computer.
fn log_of(
    state: &AppState,
    team: &str,
    subject: Subject,
    run: u32,
    check: Option<&str>,
) -> Option<PathBuf> {
    let key = subject.key();
    let name = match check {
        Some(c) => format!("{key}-{run}-{c}.log"),
        None => format!("{key}-{run}.log"),
    };
    team_dir(state, team).map(|d| d.join(name))
}

/// A page of the log of `subject`'s run `g`, or of its check `check` on
/// another computer (while that runs, the end of what it printed).
pub fn log_page(
    state: &AppState,
    team: &str,
    subject: Subject,
    g: &GateRun,
    check: Option<&str>,
    from: i64,
    max: usize,
) -> Option<crate::machines::work::output::Page> {
    let step = check.and_then(|c| {
        let mut of = g.steps.iter().filter(|s| s.machine.is_some());
        of.find(|s| s.check == c)
    });
    let path = log_of(state, team, subject, g.run, step.map(|s| s.check.as_str()))?;
    let page = |p: &Path| crate::machines::work::output::read_page(p, from, max).ok();
    match step {
        Some(s) if s.state.pending() => there::live(state, s).or_else(|| page(&path)),
        _ => page(&path),
    }
}

/// The folder for a run's log ([`log_of`]), made private, with the older
/// logs of what it checks gone but the last [`LOGS_KEPT`] (this one
/// counted).
fn prepare_log(
    state: &AppState,
    team: &str,
    subject: Subject,
    run: u32,
    check: Option<&str>,
) -> Option<PathBuf> {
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
    drop_logs(&dir, &subject.key(), run.saturating_sub(LOGS_KEPT));
    log_of(state, team, subject, run, check)
}

/// The logs of the runs of `key` up to run `last` in `dir`, removed.
fn drop_logs(dir: &Path, key: &str, last: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if log_run(&name, key).is_some_and(|run| run <= last) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The run of `key` whose log a file called `name` is.
fn log_run(name: &str, key: &str) -> Option<u32> {
    let of = name.strip_prefix(key)?.strip_prefix('-')?;
    of.strip_suffix(".log")?.split('-').next()?.parse().ok()
}

/// A team's gate logs go with it, and its work folders, here — unregistered
/// from their repositories first (what runs is stopped and waited for) —
/// and on the computers its checks ran on.
pub async fn forget_team(state: &AppState, team: &Team) {
    for (id, subject, run, _) in state.teams.gates.jobs() {
        if id == team.id {
            let why = Stop::Cancel("as its team was removed".into());
            state
                .teams
                .gates
                .stop_and_wait(&team.id, subject, run, why)
                .await;
        }
    }
    there::forget(state, team);
    let Some(dir) = team_dir(state, &team.id) else {
        return;
    };
    let git = state.machines.moves.git();
    let home = PathBuf::from(&team.project);
    let mut made = vec![(home.clone(), dir.join(WHOLE)), (home, dir.join(TASKS))];
    for (slot, f) in team.folders.iter().filter(|(_, f)| f.machine.is_none()) {
        made.push((PathBuf::from(&f.path), dir.join(format!("{TASKS}-{slot}"))));
    }
    let _ = tokio::task::spawn_blocking(move || {
        for (repo, folder) in made.iter().filter(|(_, folder)| folder.exists()) {
            if let Err(e) = code::remove_work_tree(&git, repo, folder) {
                tracing::warn!(error = %e, "a team's work folder could not be removed from its repository");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    })
    .await;
}

/// One step of the gates, from the launcher's loop: what runs is stopped
/// when nothing waits for it any more (cut when its team was stopped, to
/// run again); what the board says runs and nothing here does is what a
/// restart cut (it waits again); and on each computer where nothing runs,
/// what waited longest among the teams that run starts.
pub async fn pump(state: &AppState) {
    stop_unwanted(state);
    let teams = state.teams.all();
    for team in &teams {
        cut_lost(state, team).await;
    }
    // A paused team's wait for it to go on (what runs finishes, as a step
    // does).
    let mut waiting: Vec<(i64, &Team, Subject, GateRun)> = teams
        .iter()
        .filter(|t| !t.stopped && t.paused.is_none())
        .flat_map(|t| {
            let runs = state.teams.boards.read(&t.project, Board::gate_runs);
            runs.into_iter().map(move |(of, g)| (g.queued_at, t, of, g))
        })
        .collect();
    waiting.sort_by(|a, b| (a.0, &a.1.id, a.2).cmp(&(b.0, &b.1.id, b.2)));
    tell_waits(state, &waiting);
    packages::sweep(state, &teams).await;
    for (_, team, subject, g) in &waiting {
        for lane in g.lanes_waiting() {
            if state.teams.gates.jobs().iter().any(|(.., l)| *l == lane) {
                continue;
            }
            match &lane {
                None => here(state, team, *subject, g.run).await,
                Some(machine) => there::start(state, team, *subject, g.run, machine).await,
            }
        }
    }
}

/// Tell the phone of each computer that has kept a team's checks waiting
/// for long, once: it is one of the team's needs from then on
/// (`needs::NeedKind::CheckWaits`).
fn tell_waits(state: &AppState, waiting: &[(i64, &Team, Subject, GateRun)]) {
    let long = super::launcher::WAIT_PUSH_AFTER_MS;
    let mut waits: Vec<(String, String, i64)> = Vec::new();
    for (_, team, _, g) in waiting {
        for s in g.steps.iter().filter(|s| s.state == GateState::Queued) {
            let (Some(w), Some(m)) = (&s.waits, &s.machine) else {
                continue;
            };
            match waits.iter_mut().find(|(t, x, _)| *t == team.id && x == m) {
                Some(known) => known.2 = known.2.min(w.since),
                None => waits.push((team.id.clone(), m.clone(), w.since)),
            }
        }
    }
    let mut told = state.teams.gates.told.lock();
    let told = told.as_mut().map(|t| t.due(&waits, long, now_ms()));
    for (id, machine) in told.unwrap_or_default() {
        let of = waiting.iter().filter(|(_, t, ..)| t.id == id);
        let mut steps = of.flat_map(|(_, t, _, g)| g.steps.iter().map(move |s| (*t, s)));
        let kept = steps.find_map(|(t, s)| {
            let w = s.waits.as_ref()?;
            (s.machine.as_ref() == Some(&machine)).then_some((t, s, w))
        });
        if let Some((team, s, w)) = kept {
            super::delegation::push_check_waits(state, team, &s.machine_name, &w.why);
            state.teams.view_changed(&team.id);
        }
    }
}

/// `by` has run `subject` of `team` go on without what the paired computer
/// `machine` has yet to run of it (`Board::go_on_without`).
pub async fn go_on_without(
    state: &AppState,
    team: &Team,
    subject: Subject,
    machine: &str,
    by: &str,
) -> Result<(), BoardError> {
    let rule = team.review_rule();
    let applied = state.teams.boards.mutate_settled(&team.project, |b| {
        b.go_on_without(subject, machine, by, &rule, now_ms())
    });
    let (news, settled) = applied?;
    tell(state, team, Some(news)).await;
    super::delegation::on_changes(state, &team.id, settled).await;
    state.teams.nudge();
    Ok(())
}

/// Stop what runs for a run that is over, or whose team was stopped.
fn stop_unwanted(state: &AppState) {
    for (team_id, subject, run, _) in state.teams.gates.jobs() {
        let team = state.teams.get(&team_id);
        // Whatever each computer does at this moment: one that is between
        // two steps, or done with its own, is no reason to stop the others.
        let wanted = team.as_ref().is_some_and(|t| {
            let boards = &state.teams.boards;
            boards.read(&t.project, |b| b.gate_goes_on(subject, run))
        });
        let why = match team {
            Some(t) if t.stopped && wanted => Stop::Cut("its team was stopped".into()),
            _ if !wanted => Stop::Cancel(match subject {
                Subject::Task(_) => "as its task went on without it".into(),
                Subject::Goal(_) => "as its goal went on without it".into(),
            }),
            _ => continue,
        };
        state.teams.gates.stop(&team_id, subject, run, why);
    }
}

/// What `team`'s board says runs and nothing here does waits for its turn
/// again: a restart cut it.
async fn cut_lost(state: &AppState, team: &Team) {
    let jobs = state.teams.gates.jobs();
    // Read first: a board is written only when it has one to cut.
    let lost: Vec<(Subject, u32, Lane)> = state.teams.boards.read(&team.project, |b| {
        b.gate_runs()
            .into_iter()
            .flat_map(|(of, g)| {
                let lanes = g.lanes_running().into_iter();
                lanes.map(move |lane| (of, g.run, lane)).collect::<Vec<_>>()
            })
            .filter(|(of, run, lane)| {
                !jobs
                    .iter()
                    .any(|(t, o, r, l)| (t, o, r, l) == (&team.id, of, run, lane))
            })
            .collect()
    });
    for (subject, run, lane) in lost {
        cut(
            state,
            team,
            subject,
            run,
            &lane,
            "Mother Claude stopped",
            false,
        )
        .await;
    }
}

/// What runs of a run in `lane` was cut, `why`: it waits for its turn
/// again. `drop`: what goes on of it on another computer is let go of too.
async fn cut(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    lane: &Lane,
    why: &str,
    drop: bool,
) {
    on_board(state, team, |b, _| {
        let split = b.gate_run(subject).is_some_and(GateRun::split);
        let now = now_ms();
        match subject {
            _ if split => b.lane_cut(subject, run, lane.as_deref(), why, drop, now),
            Subject::Task(t) => b
                .gate_cut(t, run, why, now)
                .map(|c| GateNews::Task(Box::new(c))),
            Subject::Goal(g) => b
                .whole_cut(g, run, why, now)
                .map(|c| GateNews::Goal(Box::new(c))),
        }
    })
    .await;
}

/// Change `team`'s board, settled, and tell those it concerns what `f` made
/// of it. Whether it changed anything.
async fn on_board(
    state: &AppState,
    team: &Team,
    f: impl FnOnce(&mut Board, &ReviewRule) -> Option<GateNews>,
) -> bool {
    let rule = state
        .teams
        .get(&team.id)
        .unwrap_or_else(|| team.clone())
        .review_rule();
    let applied = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| Ok::<_, BoardError>(f(b, &rule)));
    let Ok((news, settled)) = applied else {
        return false;
    };
    let any = news.is_some();
    tell(state, team, news).await;
    super::delegation::on_changes(state, &team.id, settled).await;
    any
}

/// Tell those a step of a run concerns what it made of the board.
async fn tell(state: &AppState, team: &Team, news: Option<GateNews>) {
    match news {
        Some(GateNews::Task(c)) => super::delegation::on_change(state, &team.id, *c).await,
        Some(GateNews::Goal(c)) => super::delegation::on_goal_change(state, &team.id, *c).await,
        None => {}
    }
}

/// Run `run` of `subject` ended as `end`, on the board.
fn end_run(
    b: &mut Board,
    subject: Subject,
    run: u32,
    end: GateEnd,
    rule: &ReviewRule,
) -> Option<GateNews> {
    match subject {
        Subject::Task(t) => b
            .gate_ended(t, run, end, rule, now_ms())
            .map(|c| GateNews::Task(Box::new(c))),
        Subject::Goal(g) => b
            .whole_ended(g, run, end, rule, now_ms())
            .map(|c| GateNews::Goal(Box::new(c))),
    }
}

/// End run `run` of `subject` before it ran (`note`: why it could not).
async fn not_run(state: &AppState, team: &Team, subject: Subject, run: u32, note: String) {
    let end = GateEnd {
        state: GateState::Error,
        note: Some(note),
        ..Default::default()
    };
    on_board(state, team, |b, rule| end_run(b, subject, run, end, rule)).await;
}

/// The run of `subject` that has something to run in `lane`, when it is
/// still run `run`; ended, saying why, when what it runs is not what the
/// team's checks are now, on the computers they are confirmed for, or when
/// Mother Claude never runs it unasked.
async fn ready(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    lane: &Lane,
) -> Option<GateRun> {
    let g = state
        .teams
        .boards
        .read(&team.project, |b| b.gate_run(subject).cloned())
        .filter(|g| g.run == run && g.lanes_waiting().contains(lane))?;
    let checks = team.template.checks();
    let known = |check: &str, cmd: &str, on: Option<&str>| {
        let machine = team.check_machines.get(check);
        checks.iter().any(|c| {
            c.id == check && c.cmd == cmd && (c.on_whole() || matches!(subject, Subject::Task(_)))
        }) && machine.and_then(|m| m.machine.as_deref()) == on
    };
    let all = match g.steps.is_empty() {
        true => g.parts().iter().all(|(check, cmd)| known(check, cmd, None)),
        false => g
            .steps
            .iter()
            .all(|s| known(&s.check, &s.cmd, s.machine.as_deref())),
    };
    let parts = g.parts();
    if !all || !team.commands_confirmed() {
        let why = match (subject, parts.len()) {
            (Subject::Task(_), 1) => {
                "its command is not the one confirmed when the team was started or last \
                 resumed: resume the team to confirm it"
            }
            _ => {
                "its commands are not the ones confirmed when the team was started or last \
                 resumed: resume the team to confirm them"
            }
        };
        not_run(state, team, subject, run, why.to_string()).await;
        return None;
    }
    let env = crate::pending::DangerEnv::current(Some(&team.project));
    let flagged = parts
        .iter()
        .find_map(|(_, cmd)| crate::pending::sensitive_command(cmd, &env));
    if let Some(why) = flagged {
        let why = format!("the command {why}, which Mother Claude never runs unasked");
        not_run(state, team, subject, run, why).await;
        return None;
    }
    Some(g)
}

/// Where what a run checks is.
#[derive(Debug, Clone)]
struct Place {
    /// The folder of the repository that holds its commit: the role's own
    /// worktree, or the folder the team works in.
    repo: PathBuf,
    /// Where its commands run on this computer.
    dir: PathBuf,
    /// The same below its repository's top (`""`: the top).
    rel: String,
    /// The commit it is; `None`: whatever the worktree is at.
    commit: Option<String>,
    /// The work folder of Mother Claude's own that is set to it before a
    /// command runs here: a worktree of `repo`'s.
    own: Option<PathBuf>,
    /// The project it is the code of, when `repo` is a repository of Mother
    /// Claude's own: another computer runs it in its checkout of that one.
    project: Option<PathBuf>,
}

/// Where the work that `g` checks is: a task's in its role's own worktree
/// here, or on the commit its role brought back from another computer; a
/// goal's where its final review reads it, on the team's branch. Once the
/// run has started anywhere, at the commit it started on. `Ok(None)`: it is
/// still on its way here.
async fn place_of(
    state: &AppState,
    team: &Team,
    subject: Subject,
    g: &GateRun,
) -> Result<Option<Place>, String> {
    let git = state.machines.moves.git();
    let own_folder = |name: String| {
        team_dir(state, &team.id)
            .map(|d| d.join(name))
            .ok_or_else(|| "Mother Claude has no data folder to run it in".to_string())
    };
    let (repo, commit, own) = match subject {
        Subject::Goal(id) => {
            if let Some(p) = together(state, team, id, g).await? {
                return Ok(Some(p));
            }
            // What its review reads, however long a computer kept the run
            // waiting: the team's branch goes on meanwhile.
            let read = state.teams.boards.read(&team.project, |b| {
                b.goal(id)
                    .and_then(|x| x.review.as_ref())
                    .and_then(|r| r.head.clone())
            });
            let head = match g.commit.clone().or(read) {
                Some(c) => Some(c),
                None => super::delegation::branch_tip(state, team).await,
            };
            let Some(head) = head else {
                return Err(
                    "the team's branch could not be read in the home folder (is it a git \
                            repository?)"
                        .into(),
                );
            };
            let own = own_folder(WHOLE.into())?;
            (PathBuf::from(&team.project), head, own)
        }
        Subject::Task(id) => {
            let task = state
                .teams
                .boards
                .read(&team.project, |b| b.get(id).cloned())
                .ok_or("its task is gone")?;
            if task.team.is_some() {
                // What another team handed over is here: checked at its
                // commit, in a folder of Mother Claude's own.
                let handed = task.work.as_ref().and_then(|w| w.head.clone());
                let Some(commit) = g.commit.clone().or(handed) else {
                    return Err("that team handed no commit over".into());
                };
                return in_own(
                    state,
                    PathBuf::from(&team.project),
                    commit,
                    own_folder(TASKS.into())?,
                )
                .await;
            }
            let role = task
                .role
                .as_deref()
                .and_then(|r| team.role(r))
                .ok_or("its task has no role of this team")?;
            if team.gate_rule().is_none_or(|x| !x.roles.contains(&role.id)) {
                return Err(format!(
                    "the team does not have Mother Claude run its gate for the {} role",
                    role.id
                ));
            }
            if !team.runs_elsewhere(role) {
                return match super::work::checkout_of(team, role) {
                    Some(c) if c.own => {
                        let at = c.path.clone();
                        let head = tokio::task::spawn_blocking(move || code::head_of(&git, &at))
                            .await
                            .ok()
                            .and_then(Result::ok)
                            .flatten();
                        // The worktree goes on: to a review of another's
                        // work, or to its role's next task. What it holds
                        // then says nothing of this one.
                        let ended = task.work.as_ref().and_then(|w| w.head.clone());
                        let commit = g.commit.clone().or(ended);
                        if let (Some(of), Some(head)) = (&commit, &head) {
                            if of != head {
                                return Err(format!(
                                    "the {} role's worktree holds other work now (at {}): this \
                                     task's ended at {}",
                                    role.id,
                                    super::board::short_commit(head),
                                    super::board::short_commit(of)
                                ));
                            }
                        }
                        let commit = commit.or(head);
                        Ok(Some(Place {
                            repo: c.path.clone(),
                            dir: c.path,
                            rel: String::new(),
                            commit,
                            own: None,
                            project: None,
                        }))
                    }
                    _ => Err(format!(
                        "the {} role's worktree is not there ({})",
                        role.id,
                        team.base_of(role)
                    )),
                };
            }
            // A role on another computer: what it brought back is here, or
            // comes yet.
            let back = task.remote.as_ref();
            let coming = back
                .is_some_and(|r| r.pending && now_ms() - r.at < super::launcher::LANDING_GRACE_MS);
            // Never what an earlier round brought, while this one's is on
            // its way or did not come: a pass on it would say nothing.
            let brought = task.brought_back().map(str::to_string);
            let Some(commit) = g.commit.clone().or(brought) else {
                if coming {
                    return Ok(None);
                }
                let note = back.and_then(|r| r.note.clone()).unwrap_or_default();
                return Err(format!(
                    "its work did not come here{}",
                    match note.as_str() {
                        "" => String::new(),
                        n => format!(" ({})", n.trim_end_matches('.')),
                    }
                ));
            };
            let name = match role.folder_slot() {
                Some(slot) => format!("{TASKS}-{slot}"),
                None => TASKS.to_string(),
            };
            let own = own_folder(name)?;
            (PathBuf::from(team.project_of(&role.id)), commit, own)
        }
    };
    in_own(state, repo, commit, own).await
}

/// The folder `own` of Mother Claude's, at `commit` of `repo`.
async fn in_own(
    state: &AppState,
    repo: PathBuf,
    commit: String,
    own: PathBuf,
) -> Result<Option<Place>, String> {
    let rel = super::work::prefix_in(state, &repo)
        .await
        .unwrap_or_default();
    Ok(Some(Place {
        dir: match rel.is_empty() {
            true => own.clone(),
            false => own.join(&rel),
        },
        repo,
        rel,
        commit: Some(commit),
        own: Some(own),
        project: None,
    }))
}

/// Where run `g` on goal `id`'s whole change is, when the application
/// `team` leads is put together from several repositories: the versions it
/// takes them at are the run's from its first step on. `None`: it is one
/// repository, or was as this run started.
async fn together(
    state: &AppState,
    team: &Team,
    id: u64,
    g: &GateRun,
) -> Result<Option<Place>, String> {
    if g.commit.is_some() && g.together.is_empty() {
        return Ok(None);
    }
    let Some(dir) = team_dir(state, &team.id) else {
        return Ok(None);
    };
    let (ours, folder) = (dir.join(TOGETHER_GIT), dir.join(TOGETHER));
    let commit = match &g.commit {
        Some(c) => c.clone(),
        None => {
            let read = state.teams.boards.read(&team.project, |b| {
                let review = b.goal(id).and_then(|x| x.review.as_ref());
                review.and_then(|r| r.head.clone())
            });
            let tip = match read {
                Some(c) => Some(c),
                None => super::delegation::branch_tip(state, team).await,
            };
            let Some(tip) = tip else {
                return Ok(None);
            };
            let Some((pieces, versions)) = super::links::parts_of(state, team, &tip).await? else {
                return Ok(None);
            };
            let _one = state.teams.gates.together.lock().await;
            let (git, shell) = (state.machines.moves.git(), PathBuf::from(&team.project));
            let (o, f) = (ours.clone(), folder.clone());
            let made = tokio::task::spawn_blocking(move || {
                code::compose(&git, &shell, &tip, &pieces, &o, &f)
            });
            let made = made.await.map_err(|e| e.to_string())?;
            let made =
                made.map_err(|e| format!("the application could not be put together: {e}"))?;
            on_board(state, team, |b, _| {
                b.whole_together(id, g.run, &versions, now_ms())
                    .map(|c| GateNews::Goal(Box::new(c)))
            })
            .await;
            made
        }
    };
    let home = PathBuf::from(&team.project);
    let place = in_own(state, home.clone(), commit, folder.clone()).await?;
    Ok(place.map(|p| Place {
        repo: folder,
        project: Some(home),
        ..p
    }))
}

/// Start what this computer has to run of run `run` of `subject`, when
/// everything it needs is there; else the run ends at once, saying why.
async fn here(state: &AppState, team: &Team, subject: Subject, run: u32) {
    let Some(g) = ready(state, team, subject, run, &None).await else {
        return;
    };
    if let Some(why) = files::no_room(state, 0) {
        let why = format!("{why}: make room there");
        return not_run(state, team, subject, run, why).await;
    }
    let place = match place_of(state, team, subject, &g).await {
        Ok(Some(p)) => p,
        Ok(None) => return,
        Err(why) => return not_run(state, team, subject, run, why).await,
    };
    let split = g.split();
    let parts = match split {
        true => g.waiting_on(None),
        false => g
            .parts()
            .into_iter()
            .map(|(check, cmd)| GateStep::new(check, cmd))
            .collect(),
    };
    let parts = parts_of(state, team, &parts);
    let Some(cancel) = state.teams.gates.begin(&team.id, subject, run, &None) else {
        return;
    };
    let commit = place.commit.clone();
    let first = parts.first().map(|p| p.check.clone()).unwrap_or_default();
    let started = on_board(state, team, |b, _| {
        let now = now_ms();
        match subject {
            _ if split => b.step_started(subject, run, &first, commit.as_deref(), now),
            Subject::Task(t) => b
                .gate_started(t, run, commit, now)
                .map(|c| GateNews::Task(Box::new(c))),
            Subject::Goal(g) => b
                .whole_started(g, run, commit, now)
                .map(|c| GateNews::Goal(Box::new(c))),
        }
    })
    .await;
    if !started {
        state.teams.gates.end(&None);
        return;
    }
    let job = Job {
        subject,
        run,
        parts,
        split,
        // A run of the gate alone is one command, written as it always was.
        stepped: !g.steps.is_empty(),
        place,
        log: prepare_log(state, &team.id, subject, run, None),
    };
    let (st, team) = (state.clone(), team.clone());
    tokio::spawn(async move { run_here(&st, &team, job, cancel).await });
}

/// A run's commands, each with the time its check gives it.
fn parts_of(state: &AppState, team: &Team, steps: &[GateStep]) -> Vec<Part> {
    let checks = team.template.checks();
    steps
        .iter()
        .map(|s| {
            let minutes = checks.iter().find(|c| c.id == s.check).map_or_else(
                || team.template.gate_minutes(),
                |c| team.template.check_minutes(c),
            );
            Part {
                check: s.check.clone(),
                cmd: s.cmd.clone(),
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

/// What this computer runs of a run.
struct Job {
    subject: Subject,
    run: u32,
    parts: Vec<Part>,
    /// Other computers run the rest of it: each of these steps is told to
    /// the board as it ends.
    split: bool,
    /// Its commands are steps (not the gate alone).
    stepped: bool,
    place: Place,
    log: Option<PathBuf>,
}

/// Set the work folder of a run's own to its commit, for the commands that
/// run here in it.
async fn set_place(state: &AppState, p: &Place) -> Result<(), String> {
    let (Some(own), Some(commit)) = (p.own.clone(), p.commit.clone()) else {
        return Ok(());
    };
    let (git, repo) = (state.machines.moves.git(), p.repo.clone());
    tokio::task::spawn_blocking(move || code::reset_work_tree(&git, &repo, &own, &commit))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r.map(|_| ()).map_err(|e| e.to_string()))
        .map_err(|e| format!("its work folder could not be set to the code ({e})"))
}

/// Run a run's commands here in turn, each into its log, and tell the board
/// how it ended: the first that does not pass ends it.
async fn run_here(state: &AppState, team: &Team, job: Job, cancel: watch::Receiver<bool>) {
    let began = std::time::Instant::now();
    let (subject, run) = (job.subject, job.run);
    let mut steps: Vec<GateStep> = Vec::new();
    let mut end: Option<GateEnd> = None;
    let mut was_cut = None;
    let mut exit = None;
    let ready = set_place(state, &job.place).await;
    for (i, part) in job.parts.iter().enumerate() {
        if job.split && i > 0 {
            let next = on_board(state, team, |b, _| {
                b.step_started(subject, run, &part.check, None, now_ms())
            });
            if !next.await {
                // Another computer's step ended the run.
                break;
            }
        }
        let this = match &ready {
            Err(why) => Some(GateEnd {
                state: GateState::Error,
                note: Some(why.clone()),
                ..Default::default()
            }),
            Ok(()) => {
                let since = std::time::SystemTime::now();
                let (ending, tail) = execute(&job, part, &cancel).await;
                if let Ok(Ending::Exited(code)) = &ending {
                    exit = *code;
                }
                if let (Ok(Ending::Exited(Some(0))), Some((goal, check))) =
                    (&ending, brings(team, subject, &part.check))
                {
                    let of = packages::Of {
                        team,
                        goal,
                        run,
                        check: &check,
                        commit: job.place.commit.as_deref(),
                    };
                    packages::from_here(state, &of, &job.place.dir, since).await;
                }
                let stop = state.teams.gates.stop_of(&None);
                let this = ended_as(&ending, tail, &stop, part.timeout);
                if this.is_none() {
                    was_cut = Some(match stop {
                        Some(Stop::Cut(why)) => why,
                        _ => "it was stopped".into(),
                    });
                }
                this
            }
        };
        let Some(this) = this else {
            break;
        };
        let step = GateStep {
            state: this.state,
            exit: this.exit,
            tail: this.tail.clone(),
            note: this.note.clone(),
            ..GateStep::new(&part.check, &part.cmd)
        };
        let passed = this.state == GateState::Passed;
        end = Some(this);
        if job.split {
            on_board(state, team, |b, rule| {
                b.step_ended(subject, run, step, rule, now_ms())
            })
            .await;
        } else {
            steps.push(step);
        }
        if !passed {
            break;
        }
    }
    let outcome = match &was_cut {
        Some(_) => None,
        None => end.as_ref().map(|e| e.state),
    };
    if let Some(why) = &was_cut {
        cut(state, team, subject, run, &None, why, false).await;
    } else if let Some(mut e) = end.filter(|_| !job.split) {
        if job.stepped {
            e.steps = steps;
        }
        on_board(state, team, |b, rule| end_run(b, subject, run, e, rule)).await;
    }
    let cmds: Vec<&str> = job.parts.iter().map(|p| p.cmd.as_str()).collect();
    note(state, team, subject, run, None, outcome, exit, began, &cmds);
    done(state, &None);
}

/// The goal and the check `id` of a run of `subject`, when that check
/// brings files back: only one on a goal's whole change does.
fn brings(team: &Team, subject: Subject, id: &str) -> Option<(u64, super::templates::Check)> {
    let Subject::Goal(goal) = subject else {
        return None;
    };
    let check = team.template.checks().into_iter().find(|c| c.id == id)?;
    (!check.artifacts.is_empty()).then_some((goal, check))
}

/// One command of a run, in its place here: how it ended, and the end of
/// what it printed.
async fn execute(
    job: &Job,
    part: &Part,
    cancel: &watch::Receiver<bool>,
) -> (Result<Ending, String>, String) {
    let out = Arc::new(Mutex::new(Output::new(job.log.as_deref(), TAIL_KEEP)));
    if job.stepped {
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
            let dir = &job.place.dir;
            shell::execute(
                Shell::here(),
                &part.cmd,
                dir,
                sink,
                cancel.clone(),
                deadline,
            )
            .await
            .map_err(|e| e.to_string())
        }
    };
    let mut o = out.lock().unwrap_or_else(|p| p.into_inner());
    o.flush();
    let tail = o.tail(TAIL_BYTES);
    drop(o);
    (ending, tail)
}

/// The audit's line on what a computer (`on`: a paired one's id) ran of a
/// run.
#[allow(clippy::too_many_arguments)]
fn note(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    on: Option<&str>,
    outcome: Option<GateState>,
    exit: Option<i32>,
    began: std::time::Instant,
    cmds: &[&str],
) {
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
                "machine": on,
                "state": outcome.map_or("cut", GateState::as_str),
                "exit": exit,
                "ms": began.elapsed().as_millis() as u64,
                "commandSha256": super::board::commands_sha256(cmds),
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
}

/// What ran in `lane` is over: the next may start there.
fn done(state: &AppState, lane: &Lane) {
    state.teams.gates.end(lane);
    state.teams.gates.ended.notify_waiters();
    state.teams.nudge();
}

/// Cancel task `task`'s gate on `team` (`by`: who, for its note): one that
/// waits ends at once, one that runs has its process trees ended, on every
/// computer. Whether there was one to cancel.
pub async fn cancel(state: &AppState, team: &Team, task: u64, by: &str) -> bool {
    cancel_run(state, team, Subject::Task(task), by).await
}

/// Cancel the run on goal `g`'s whole change (`by`: who, for its note), as
/// [`cancel`]: its final review goes on without it. Whether there was one to
/// cancel.
pub async fn cancel_whole(state: &AppState, team: &Team, g: u64, by: &str) -> bool {
    cancel_run(state, team, Subject::Goal(g), by).await
}

async fn cancel_run(state: &AppState, team: &Team, subject: Subject, by: &str) -> bool {
    let pending = |b: &Board| b.gate_run(subject).map(|g| g.run);
    let Some(run) = state.teams.boards.read(&team.project, pending) else {
        return false;
    };
    let why = format!("by {by}");
    let stop = Stop::Cancel(why.clone());
    let ran = state
        .teams
        .gates
        .stop_and_wait(&team.id, subject, run, stop)
        .await;
    // One that only waits, or that nothing here runs (a restart cut it, and
    // the loop has yet to see it): as the board says when it changes, so a
    // run that starts meanwhile finds nothing to start.
    let end = GateEnd {
        state: GateState::Cancelled,
        note: Some(why),
        ..Default::default()
    };
    let ended = on_board(state, team, |b, rule| {
        b.gate_run(subject).filter(|g| g.run == run)?;
        end_run(b, subject, run, end, rule)
    });
    ended.await || ran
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

    #[test]
    fn the_logs_of_older_runs_are_told_from_the_others() {
        assert_eq!(log_run("4-2.log", "4"), Some(2));
        assert_eq!(log_run("4-2-windows.log", "4"), Some(2));
        assert_eq!(log_run("4-2-on-2.log", "4"), Some(2));
        assert_eq!(log_run("goal-4-12.log", "goal-4"), Some(12));
        // Another task's, a goal's, no log.
        assert_eq!(log_run("41-2.log", "4"), None);
        assert_eq!(log_run("goal-4-2.log", "4"), None);
        assert_eq!(log_run("goal-41-2.log", "goal-4"), None);
        assert_eq!(log_run("4-2", "4"), None);
        assert_eq!(log_run("whole", "4"), None);
        let dir = tempfile::tempdir().unwrap();
        for f in ["4-1.log", "4-1-windows.log", "4-2.log", "5-1.log"] {
            std::fs::write(dir.path().join(f), "").unwrap();
        }
        drop_logs(dir.path(), "4", 1);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["4-2.log", "5-1.log"]);
    }

    #[test]
    fn the_user_is_told_once_of_a_computer_that_keeps_checks_waiting() {
        let mut told = Told::default();
        let wait = |m: &str, since: i64| ("tm_1".to_string(), m.to_string(), since);
        let who = |m: &str| ("tm_1".to_string(), m.to_string());
        // It had waited that long before Mother Claude looked first: known.
        let waits = [wait("old", 0), wait("pc", 95)];
        assert!(told.due(&waits[..1], 10, 100).is_empty());
        assert!(told.due(&waits, 10, 104).is_empty());
        assert_eq!(told.due(&waits, 10, 105), [who("pc")]);
        assert!(told.due(&waits, 10, 200).is_empty(), "once");
        // Over, then again: news again.
        assert!(told.due(&waits[..1], 10, 201).is_empty());
        assert_eq!(told.due(&[wait("pc", 300)], 10, 311), [who("pc")]);
    }

    #[test]
    fn one_run_is_under_way_on_a_computer_and_all_its_parts_stop_together() {
        let gates = Gates::default();
        let (task, goal) = (Subject::Task(4), Subject::Goal(1));
        let pc: Lane = Some("m1".into());
        let here = gates.begin("tm_1", task, 1, &None).unwrap();
        assert!(
            gates.begin("tm_2", goal, 1, &None).is_none(),
            "one at a time"
        );
        let there = gates.begin("tm_1", task, 1, &pc).unwrap();
        assert!(gates.runs("tm_1", task, 1) && !gates.runs("tm_1", task, 2));
        assert!(!gates.stop("tm_1", goal, 1, Stop::Cancel("x".into())));
        assert!(gates.stop("tm_1", task, 1, Stop::Cut("its team was stopped".into())));
        assert!(*here.borrow() && *there.borrow());
        // The first reason stands.
        gates.stop("tm_1", task, 1, Stop::Cancel("by desktop".into()));
        assert_eq!(
            gates.stop_of(&pc),
            Some(Stop::Cut("its team was stopped".into()))
        );
        gates.end(&None);
        assert!(gates.begin("tm_2", goal, 1, &None).is_some());
        assert!(gates.runs("tm_1", task, 1), "the other computer goes on");
        gates.end(&pc);
        assert!(!gates.runs("tm_1", task, 1));
    }
}
