//! What a run has to run on another computer (docs/TEAMS.md "Checks on
//! other computers"): its steps for that computer in turn, each a run there
//! (`machines::work::source`: the commit sent, a work folder of the team's
//! own set to it, the command in that computer's shell), at the commit the
//! rest of the run is on. Nobody is asked: the person who started the team
//! confirmed the command for that computer, which decides for itself all the
//! same (its Run permission for this one, its own look at the command).
//!
//! **Only the command itself passes or fails.** That computer off, its
//! permission missing, the project not there, its work folder in use, a
//! lost connection: the step waits, says why, and is tried again
//! ([`RETRY_MS`]) — never a failed test, nor a passed one. A run there goes
//! on while Mother Claude starts again here, and is picked up. The files a
//! check brings back come before its step ends ([`packages::from_there`]),
//! while its work folder there is as that run left it.

use super::*;
use crate::machines::work::output::Page;
use crate::machines::work::source::{self, Order};
use crate::machines::work::{CheckRun, Direction, Run, RunRecord, RunState, MAX_TIMEOUT_SECS};
use crate::orchestration::computers;

/// A computer that could not run a team's checks is asked again after this.
const RETRY_MS: i64 = 60_000;
/// What a run there gets besides its command's own time: for its code to
/// arrive, and its work folder's turn.
const SPARE_SECS: u64 = 15 * 60;
/// The most of a run's output that is brought here for its log.
const LOG_MAX: u64 = 8 << 20;
/// A page of it.
const LOG_PAGE: u64 = 256 * 1024;

/// Start what the paired computer `machine` has to run of run `run` of
/// `subject`, when it can; else it waits for it, saying why.
pub(super) async fn start(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    machine: &str,
) {
    let lane: Lane = Some(machine.to_string());
    let gates = &state.teams.gates;
    if gates.held_back(&team.id, machine, now_ms()) {
        return;
    }
    let Some(g) = ready(state, team, subject, run, &lane).await else {
        return;
    };
    let steps = g.waiting_on(Some(machine));
    let Some(first) = steps.first().cloned() else {
        return;
    };
    let files = |s: &GateStep| brings(team, subject, &s.check).is_some();
    let why = computers::why_not(state, machine, &first.machine_name).or_else(|| {
        match steps.iter().any(files) {
            true => computers::no_files_from(state, machine),
            false => None,
        }
    });
    if let Some(why) = why {
        waits(state, team, subject, run, machine, &why).await;
        return;
    }
    let place = match place_of(state, team, subject, &g).await {
        Ok(Some(p)) => p,
        Ok(None) => return,
        Err(why) => return not_run(state, team, subject, run, why).await,
    };
    let Some(commit) = place.commit.clone() else {
        let why = "its worktree is at no commit yet".to_string();
        return not_run(state, team, subject, run, why).await;
    };
    let Some(cancel) = gates.begin(&team.id, subject, run, &lane) else {
        return;
    };
    let started = on_board(state, team, |b, _| {
        b.step_started(subject, run, &first.check, Some(&commit), now_ms())
    });
    if !started.await {
        gates.end(&lane);
        return;
    }
    let lane = There {
        subject,
        run,
        machine: machine.to_string(),
        place,
        commit,
    };
    let (st, team) = (state.clone(), team.clone());
    tokio::spawn(async move { lane.run_all(&st, &team, first, cancel).await });
}

impl Gates {
    /// Whether the paired computer `machine` could not run a check of
    /// `team` a moment ago, and is not asked again yet.
    fn held_back(&self, team: &str, machine: &str, now: i64) -> bool {
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        held.retain(|_, until| *until > now);
        held.contains_key(&(team.to_string(), machine.to_string()))
    }

    /// Ask it again only at `until`.
    fn hold_back(&self, team: &str, machine: &str, until: i64) {
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        held.insert((team.to_string(), machine.to_string()), until);
    }

    /// Ask every computer that could not run `team`'s checks again now.
    pub fn ask_again(&self, team: &str) {
        let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
        held.retain(|(t, _), _| t != team);
    }
}

/// What `machine` has to run of a run waits for it, `why`.
async fn waits(
    state: &AppState,
    team: &Team,
    subject: Subject,
    run: u32,
    machine: &str,
    why: &str,
) {
    // The board is written only when that is news.
    let known = state.teams.boards.read(&team.project, |b| {
        b.gate_run(subject).is_some_and(|g| {
            let of = g.steps.iter().filter(|s| s.state.pending());
            let mut of = of.filter(|s| s.machine.as_deref() == Some(machine));
            of.all(|s| {
                s.state == GateState::Queued && s.waits.as_ref().is_some_and(|w| w.why == why)
            })
        })
    });
    if known {
        return;
    }
    on_board(state, team, |b, _| {
        b.lane_waits(subject, run, machine, why, now_ms())
    })
    .await;
}

/// How one step there ended.
enum End {
    /// Its command ran to its end, was out of time, or was cancelled.
    Step(Box<GateStep>),
    /// That computer could not run it now.
    Later(String),
    /// Its team was stopped: it runs again later.
    Cut(String),
}

/// What a paired computer runs of a run.
struct There {
    subject: Subject,
    run: u32,
    machine: String,
    place: Place,
    commit: String,
}

impl There {
    fn lane(&self) -> Lane {
        Some(self.machine.clone())
    }

    /// Its steps in turn, from `step`, which the board has as running.
    async fn run_all(
        self,
        state: &AppState,
        team: &Team,
        mut step: GateStep,
        mut cancel: watch::Receiver<bool>,
    ) {
        let (subject, run) = (self.subject, self.run);
        loop {
            let began = std::time::Instant::now();
            let (outcome, exit) = match self.one(state, team, &step, &mut cancel).await {
                End::Step(end) => {
                    let told = (Some(end.state), end.exit);
                    on_board(state, team, |b, rule| {
                        b.step_ended(subject, run, *end, rule, now_ms())
                    })
                    .await;
                    told
                }
                End::Later(why) => {
                    let until = now_ms() + RETRY_MS;
                    state.teams.gates.hold_back(&team.id, &self.machine, until);
                    waits(state, team, subject, run, &self.machine, &why).await;
                    (None, None)
                }
                End::Cut(why) => {
                    cut(state, team, subject, run, &self.lane(), &why, true).await;
                    (None, None)
                }
            };
            let on = Some(self.machine.as_str());
            let cmds = [step.cmd.as_str()];
            note(state, team, subject, run, on, outcome, exit, began, &cmds);
            if outcome != Some(GateState::Passed) {
                break;
            }
            // The next one there, while the run goes on.
            let next = state.teams.boards.read(&team.project, |b| {
                let g = b.gate_run(subject).filter(|g| g.run == run)?;
                g.waiting_on(on).into_iter().next()
            });
            let Some(next) = next else {
                break;
            };
            let started = on_board(state, team, |b, _| {
                b.step_started(subject, run, &next.check, Some(&self.commit), now_ms())
            });
            if !started.await {
                break;
            }
            step = next;
        }
        done(state, &self.lane());
    }

    /// One step there: its run started (or picked up again), followed to its
    /// end, its output brought here.
    async fn one(
        &self,
        state: &AppState,
        team: &Team,
        step: &GateStep,
        cancel: &mut watch::Receiver<bool>,
    ) -> End {
        let part = parts_of(state, team, std::slice::from_ref(step)).remove(0);
        let run = match self.picked_up(state, step) {
            Some(r) => r,
            None => match self.begin(state, team, step, &part).await {
                Ok(r) => r,
                Err(why) => return End::Later(why),
            },
        };
        self.tell_there(state, team, step, &run, false).await;
        let mut news = run.watch();
        // Its time counts from when it runs, not while its code goes there
        // or another run there ends first.
        let mut until: Option<tokio::time::Instant> = None;
        let mut late = false;
        while !run.state().ended() {
            if until.is_none() && run.state() == RunState::Running {
                until = Some(tokio::time::Instant::now() + part.timeout);
                self.tell_there(state, team, step, &run, true).await;
            }
            let out_of_time = async {
                match until {
                    Some(t) => tokio::time::sleep_until(t).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                changed = news.changed() => {
                    if changed.is_err() {
                        break;
                    }
                }
                _ = cancelled(cancel) => {
                    let _ = source::cancel_run(state, &run).await;
                    return self.stopped(state, step);
                }
                _ = out_of_time => {
                    late = true;
                    if source::cancel_run(state, &run).await.is_err() {
                        // Out of reach: that computer stops it by itself.
                        break;
                    }
                    until = Some(tokio::time::Instant::now() + Duration::from_secs(5));
                }
            }
        }
        let r = run.record();
        let end = self.read(step, &r, late, part.timeout);
        let End::Step(ended) = &end else {
            return end;
        };
        let log = prepare_log(state, &team.id, self.subject, self.run, Some(&step.check));
        keep_log(state, &r, log).await;
        let brings = brings(team, self.subject, &step.check);
        if let (GateState::Passed, Some((goal, check))) = (ended.state, brings) {
            let of = packages::Of {
                team,
                goal,
                run: self.run,
                check: &check,
                commit: Some(&self.commit),
            };
            tokio::select! {
                came = packages::from_there(state, &of, &r) => {
                    if let Err(why) = came {
                        return End::Later(why);
                    }
                }
                _ = cancelled(cancel) => return self.stopped(state, step),
            }
        }
        end
    }

    /// How the step ends when what runs in its lane is stopped.
    fn stopped(&self, state: &AppState, step: &GateStep) -> End {
        let why = match state.teams.gates.stop_of(&self.lane()) {
            Some(Stop::Cut(why)) => return End::Cut(why),
            Some(Stop::Cancel(why)) => Some(why),
            None => None,
        };
        End::Step(Box::new(self.ended(step, GateState::Cancelled, why)))
    }

    /// The board has the step's run there, and — once its command runs —
    /// that it no longer waits.
    async fn tell_there(
        &self,
        state: &AppState,
        team: &Team,
        step: &GateStep,
        there: &Run,
        runs: bool,
    ) {
        on_board(state, team, |b, _| {
            b.step_there(
                self.subject,
                self.run,
                &step.check,
                &there.id,
                runs,
                now_ms(),
            )
        })
        .await;
    }

    fn ended(&self, step: &GateStep, state: GateState, note: Option<String>) -> GateStep {
        GateStep {
            state,
            note,
            ..GateStep::new(&step.check, &step.cmd)
        }
    }

    /// The run of `step` that went on there while Mother Claude started
    /// again here.
    fn picked_up(&self, state: &AppState, step: &GateStep) -> Option<Arc<Run>> {
        let run = state.machines.work.get(step.there.as_deref()?)?;
        let same = run.peek(|r| {
            r.direction == Direction::Out && r.machine == self.machine && r.command == step.cmd
        });
        same.then_some(run)
    }

    /// Its run there, started: `Err`, why that computer cannot take it now.
    async fn begin(
        &self,
        state: &AppState,
        team: &Team,
        step: &GateStep,
        part: &Part,
    ) -> Result<Arc<Run>, String> {
        let peer = state
            .machines
            .store_read(|f| f.peer(&self.machine).cloned())
            .ok_or_else(|| {
                format!(
                    "{} is no longer paired with this computer.",
                    step.machine_name
                )
            })?;
        let name = peer.display_name().to_string();
        // What it runs in there is the project's checkout, wherever its
        // commit is here.
        let of = self.place.project.clone();
        let (git, repo) = (state.machines.moves.git(), self.place.repo.clone());
        let home = of.clone().unwrap_or_else(|| repo.clone());
        let (top, project) = tokio::task::spawn_blocking(move || code::checkouts(&git, &home))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let top = if of.is_some() { repo } else { top };
        let project = project.display().to_string();
        let there = source::ask_where(state, &peer, &project, &step.cmd, Some(&team.id))
            .await
            .map_err(|e| e.message)?;
        if let Some(why) = &there.dangerous {
            return Err(format!("{name} never runs it unasked: the command {why}."));
        }
        let check = team
            .template
            .checks()
            .into_iter()
            .find(|c| c.id == step.check)
            .unwrap_or_default();
        let secs = (part.timeout.as_secs().max(1) + SPARE_SECS).min(MAX_TIMEOUT_SECS);
        let order = Order {
            top,
            at: Some(self.commit.clone()),
            project,
            cwd: self.place.rel.clone(),
            command: step.cmd.clone(),
            hold: None,
            wanted: match brings(team, self.subject, &step.check) {
                Some((_, c)) => c.artifacts,
                None => Vec::new(),
            },
            timeout_secs: secs,
            // How a computer from before checks lists it.
            session_title: Some(format!("The checks of the {} team", team.label)),
            check: Some(CheckRun {
                team: team.id.clone(),
                label: team.label.clone(),
                check: step.check.clone(),
                title: check.title,
                task: match self.subject {
                    Subject::Task(t) => Some(t),
                    Subject::Goal(_) => None,
                },
                goal: match self.subject {
                    Subject::Goal(g) => Some(g),
                    Subject::Task(_) => None,
                },
            }),
            approved_by: Some("confirmed for the team".into()),
            ..Default::default()
        };
        source::begin_soon(state, &peer, there, order).map_err(|e| e.message)
    }

    /// What the end of a run there is for its step: only its command passes
    /// or fails.
    fn read(&self, step: &GateStep, r: &RunRecord, late: bool, timeout: Duration) -> End {
        let ended = |state: GateState, note: Option<String>| {
            End::Step(Box::new(GateStep {
                exit: r.exit_code,
                tail: r.tail.clone(),
                ..self.ended(step, state, note)
            }))
        };
        let name = &r.machine_name;
        let why = r.error.clone().filter(|e| !e.trim().is_empty());
        match r.state {
            RunState::Done => ended(GateState::Passed, None),
            RunState::Failed => ended(GateState::Failed, None),
            _ if late => ended(
                GateState::TimedOut,
                Some(format!("within {}", spoken(timeout))),
            ),
            RunState::TimedOut if r.started_at.is_some() => ended(
                GateState::TimedOut,
                Some(format!("within {}", spoken(timeout))),
            ),
            RunState::Cancelled if why.is_none() => {
                ended(GateState::Cancelled, Some(format!("on {name}")))
            }
            _ => End::Later(why.unwrap_or_else(|| format!("{name} did not run it."))),
        }
    }
}

/// Waits until `rx` says so.
async fn cancelled(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// The end of what a step that runs there has printed so far.
pub(super) fn live(state: &AppState, step: &GateStep) -> Option<Page> {
    let r = state.machines.work.get(step.there.as_deref()?)?.record();
    let size = r.output_size.max(r.tail.len() as u64);
    Some(Page {
        from: size - r.tail.len() as u64,
        to: size,
        size,
        text: r.tail,
        more: false,
    })
}

/// Keep what a run there printed in `log`: all of it, or its last
/// [`LOG_MAX`] bytes — else what its record has, when that computer cannot
/// be asked.
async fn keep_log(state: &AppState, r: &RunRecord, log: Option<PathBuf>) {
    let Some(log) = log else {
        return;
    };
    let mut text = String::new();
    let mut at = r.output_size.saturating_sub(LOG_MAX);
    if r.output_size > r.tail.len() as u64 {
        if at > 0 {
            text = format!(
                "(the first {at} bytes stay on {} for a day)\n",
                r.machine_name
            );
        }
        while at < r.output_size {
            match source::output_there(state, r, at as i64, LOG_PAGE).await {
                Ok(p) if p.to > at => {
                    text.push_str(&p.text);
                    at = p.to;
                }
                _ => break,
            }
        }
    }
    if at < r.output_size || text.is_empty() {
        text.clone_from(&r.tail);
    }
    if let Err(e) = crate::persist::write_private(&log, text.as_bytes()) {
        tracing::warn!(error = %e, "a check's log could not be kept");
    }
}

/// `team` is gone: the computers its checks ran on are told to let its work
/// folders go (one that cannot be told lets them go once nobody used them
/// for a while).
pub(super) fn forget(state: &AppState, team: &Team) {
    let on: std::collections::BTreeSet<String> = team
        .check_machines
        .values()
        .filter_map(|c| c.machine.clone())
        .collect();
    if on.is_empty() {
        return;
    }
    let here = team.folders.values().filter(|f| f.machine.is_none());
    let folders: Vec<PathBuf> = std::iter::once(&team.project)
        .chain(here.map(|f| &f.path))
        .map(PathBuf::from)
        .collect();
    let (st, id) = (state.clone(), team.id.clone());
    tokio::spawn(async move {
        let git = st.machines.moves.git();
        // Each folder's project, as its runs named it.
        let projects = tokio::task::spawn_blocking(move || {
            let of = |f: &PathBuf| Some(code::checkouts(&git, f).ok()?.1.display().to_string());
            folders.iter().filter_map(of).collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        for machine in &on {
            for project in &projects {
                source::forget_work(&st, machine, project, &id).await;
            }
        }
    });
}
