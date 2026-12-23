//! A task's gate: the command Mother Claude runs between a task's end and its review.

use super::*;
use crate::orchestration::computers::CheckComputers;
use crate::orchestration::templates::{Check, GATE_CHECK};

/// What a run checks: a task's work, or a goal's whole change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GateOf {
    Task(u64),
    Goal(u64),
}

/// What a step of a run made of what it checks, for those it concerns.
#[derive(Debug, Clone)]
pub enum GateNews {
    Task(Box<Change>),
    Goal(Box<GoalChange>),
}

/// Mother Claude's run of its team's gate on a worker's finished task
/// (docs/TEAMS.md "The gate"): queued at `task_done`, run in the role's
/// worktree, and its end decides — a pass goes on to the review (or done),
/// a failure back to the role with the output.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GateRun {
    /// 1 for the task's first run, one more for each after it.
    pub run: u32,
    pub state: GateState,
    /// The command, as the team was started with it.
    pub cmd: String,
    pub queued_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// The commit the role's worktree was at when it started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// The end of what it printed, at most [`EVIDENCE_TAIL_MAX`]
    /// characters (the whole output is in its log).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tail: String,
    /// Why it did not run or finish (cancelled by whom, what kept it
    /// from starting).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A pass ends the task (done): its team does not review it, and the
    /// gate is all that stood between its `task_done` and done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub then_done: bool,
    /// The task's runs before this one that failed in a row (a run that
    /// was cancelled or could not run neither ends nor adds to them).
    /// Without review stages, the [`ReviewRule::rounds`]th failure in a row
    /// stays in review for the lead.
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub failed_before: u8,
    /// Its commands in order, each with how it went, when the run has more
    /// than one; none: the run is one command, [`Self::cmd`], as it always
    /// was. The run's own state, exit and tail are then the run's as a
    /// whole — the first step that did not pass, else the last — and its
    /// `cmd` the first step's, so an older build reads it as one command.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<GateStep>,
    /// A run on a goal's whole change of an application whose parts have
    /// repositories of their own: the versions it was put together from —
    /// the team's own first — as the commit it runs on ([`Self::commit`])
    /// is one of Mother Claude's own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub together: Vec<Version>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// One part of an application as a run has it ([`GateRun::together`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Version {
    /// The folder of the whole it is at; empty: the leading team's own code,
    /// the rest.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mount: String,
    /// Whose it is: a team's label, or the title of one nobody started.
    pub team: String,
    /// None: it is not in it, as nobody started that team.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The leading lead accepted that version; else it is as it was before
    /// that team's work.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub accepted: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Version {
    /// "apps/pay at 1a2b3c4d5e6f (shop-pay, as it was before its work)".
    fn words(&self) -> String {
        let at = self.commit.as_deref().map(short_commit).unwrap_or_default();
        match (self.mount.is_empty(), self.accepted) {
            (true, _) => format!("{} at {at}", self.team),
            (false, true) => format!("{} at {at} ({})", self.mount, self.team),
            (false, false) => format!(
                "{} at {at} ({}, as it was before its work)",
                self.mount, self.team
            ),
        }
    }
}

/// One command of a gate run that has several ([`GateRun::steps`]), run in
/// turn in the same worktree: the run stops at the first that does not
/// pass, and those after it are not run. Those for another computer run
/// there meanwhile, in turn too ([`GateRun::split`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GateStep {
    /// What it checks: the check's id in its template (`gate` for the
    /// template's gate).
    pub check: String,
    pub cmd: String,
    pub state: GateState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// The end of what it printed, at most [`EVIDENCE_TAIL_MAX`]
    /// characters (the run's log has all of it).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tail: String,
    /// Why it did not run or finish.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The paired computer it runs on (its id); absent: this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// That computer's name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub machine_name: String,
    /// Its run there (`run_…`), which goes on while Mother Claude starts
    /// again here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub there: Option<String>,
    /// Why it waits for that computer, and since when.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waits: Option<GateWait>,
    /// Who decided to go on without it (`user (desktop)`), its computer
    /// having kept it waiting: it never ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped_by: Option<String>,
    /// Its command passed there, and the files it brings back are on their
    /// way here (docs/TEAMS.md "Packages"): it ends once they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coming: Option<Coming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A step that waits for the computer it runs on: that computer is off, or
/// could not run it now. It is tried again by itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GateWait {
    pub why: String,
    pub since: i64,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl GateStep {
    /// Step `check` of a run, to run `cmd`.
    pub fn new(check: &str, cmd: &str) -> Self {
        Self {
            check: check.to_string(),
            cmd: cmd.to_string(),
            ..Default::default()
        }
    }

    /// Its command as a line names it: "`npm test`", "`npm test` on
    /// DESKTOP-PC".
    pub fn words(&self) -> String {
        match &self.machine {
            Some(_) => format!("`{}` on {}", self.cmd, self.machine_name),
            None => format!("`{}`", self.cmd),
        }
    }

    /// It waits for its turn again, or for its computer: nothing of the
    /// run before stays but its run there, and what is on its way here of
    /// it.
    fn requeue(&mut self) {
        *self = Self {
            there: self.there.take(),
            exit: self.exit.filter(|_| self.coming.is_some()),
            coming: self.coming.take(),
            machine: self.machine.take(),
            machine_name: std::mem::take(&mut self.machine_name),
            extra: std::mem::take(&mut self.extra),
            ..Self::new(&self.check, &self.cmd)
        };
    }
}

/// The SHA-256 a team keeps of the commands Mother Claude runs for it
/// ([`Team::gate_sha256`](super::super::teams::Team)): of the command
/// itself when there is one, as it always was, else of the list.
pub fn commands_sha256(cmds: &[&str]) -> String {
    match cmds {
        [one] => crate::claude::secrets::sha256_hex(one.as_bytes()),
        _ => crate::claude::secrets::sha256_hex(
            serde_json::to_string(cmds).unwrap_or_default().as_bytes(),
        ),
    }
}

/// Where a gate's run is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GateState {
    /// It waits for its turn (one at a time on a computer).
    #[default]
    Queued,
    Running,
    Passed,
    Failed,
    /// It ran past the team's minutes: a failure.
    TimedOut,
    /// Somebody stopped it, or its task went on without it.
    Cancelled,
    /// It could not run (the worktree is gone, the command was not the one
    /// confirmed, the shell would not start). A state a newer version
    /// writes reads as this.
    #[serde(other)]
    Error,
}

impl GateState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::TimedOut => "timedOut",
            Self::Cancelled => "cancelled",
            Self::Error => "error",
        }
    }

    /// It has yet to run, or runs.
    pub fn pending(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    /// It ran and the work did not pass it.
    pub fn failed(self) -> bool {
        matches!(self, Self::Failed | Self::TimedOut)
    }
}

impl GateRun {
    /// What it runs, in order: each step's check and command, or its one
    /// command (the template's gate).
    pub fn parts(&self) -> Vec<(&str, &str)> {
        match self.steps.is_empty() {
            true => vec![(GATE_CHECK, self.cmd.as_str())],
            false => self
                .steps
                .iter()
                .map(|s| (s.check.as_str(), s.cmd.as_str()))
                .collect(),
        }
    }

    /// The step that did not pass, when the run has steps and one did not.
    pub fn failing(&self) -> Option<&GateStep> {
        self.steps
            .iter()
            .find(|s| s.state.failed() || s.state == GateState::Error)
    }

    /// The command a line about how it ended names: the one that did not
    /// pass, else its first.
    pub fn shown_cmd(&self) -> &str {
        self.failing().map_or(self.cmd.as_str(), |s| s.cmd.as_str())
    }

    /// The same as a line writes it, with the computer it ran on when that
    /// is another one: "`npm test` on DESKTOP-PC".
    pub fn shown(&self) -> String {
        self.failing()
            .map_or_else(|| format!("`{}`", self.cmd), GateStep::words)
    }

    /// What it runs, in words: "`npm test`", or "`npm run lint`, then
    /// `npm test`" — and, once some of it runs elsewhere, by computer:
    /// "`npm test`, and `npm test` on DESKTOP-PC".
    pub fn commands_words(&self) -> String {
        match self.steps.is_empty() {
            true => format!("`{}`", self.cmd),
            false => self.words_of(|_| true),
        }
    }

    /// The commands of the steps that are `of`, by computer.
    fn words_of(&self, of: impl Fn(&GateStep) -> bool) -> String {
        let lanes = self.lanes();
        let lanes = lanes.iter().map(|on| {
            let its = self.steps.iter().filter(|s| s.machine == *on && of(s));
            its.map(GateStep::words).collect::<Vec<_>>().join(", then ")
        });
        let lanes: Vec<String> = lanes.filter(|w| !w.is_empty()).collect();
        lanes.join(", and ")
    }

    /// Some of it runs on another computer: its steps then go by computer,
    /// each computer's in turn and the computers side by side, and each
    /// step's state is its own while the run goes on.
    pub fn split(&self) -> bool {
        self.steps.iter().any(|s| s.machine.is_some())
    }

    /// The computers it runs on (`None`: this one), in the order of their
    /// first step.
    pub fn lanes(&self) -> Vec<Option<String>> {
        let mut out: Vec<Option<String>> = Vec::new();
        for s in &self.steps {
            if !out.contains(&s.machine) {
                out.push(s.machine.clone());
            }
        }
        if out.is_empty() {
            out.push(None);
        }
        out
    }

    /// The computers where something of it has yet to run and nothing of it
    /// does now, while it goes on.
    pub fn lanes_waiting(&self) -> Vec<Option<String>> {
        if !self.split() {
            return match self.state {
                GateState::Queued => vec![None],
                _ => Vec::new(),
            };
        }
        if !self.state.pending() {
            return Vec::new();
        }
        let of = |on: &Option<String>, st: GateState| {
            self.steps.iter().any(|s| s.machine == *on && s.state == st)
        };
        self.lanes()
            .into_iter()
            .filter(|on| of(on, GateState::Queued) && !of(on, GateState::Running))
            .collect()
    }

    /// The computers something of it runs on now.
    pub fn lanes_running(&self) -> Vec<Option<String>> {
        if !self.split() {
            return match self.state {
                GateState::Running => vec![None],
                _ => Vec::new(),
            };
        }
        let runs = |on: &Option<String>| {
            let mut of = self.steps.iter().filter(|s| s.machine == *on);
            of.any(|s| s.state == GateState::Running)
        };
        self.lanes().into_iter().filter(runs).collect()
    }

    /// Something of it runs on this computer now.
    pub fn runs_here(&self) -> bool {
        self.lanes_running().contains(&None)
    }

    /// What computer `on` has yet to run of it, in order.
    pub fn waiting_on(&self, on: Option<&str>) -> Vec<GateStep> {
        self.steps
            .iter()
            .filter(|s| s.machine.as_deref() == on && s.state == GateState::Queued)
            .cloned()
            .collect()
    }

    /// Where a split run stands by its steps: it runs while one does, else
    /// it waits.
    fn stand(&mut self) {
        let runs = self.steps.iter().any(|s| s.state == GateState::Running);
        self.state = match runs {
            true => GateState::Running,
            false => GateState::Queued,
        };
    }

    /// The steps somebody decided to go on without, each computer's named
    /// once: the computers, who decided and why it waited.
    fn skipped(&self) -> Vec<&GateStep> {
        let mut out: Vec<&GateStep> = Vec::new();
        for s in self.steps.iter().filter(|s| s.skipped_by.is_some()) {
            if !out.iter().any(|o| o.machine == s.machine) {
                out.push(s);
            }
        }
        out
    }

    /// Somebody decided that it goes on without what a computer was to run:
    /// it never counts as passed.
    pub fn went_without(&self) -> bool {
        !self.skipped().is_empty()
    }

    /// Without which computer it went on, who decided, and why it waited:
    /// "without DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is
    /// offline)".
    pub fn without_words(&self) -> String {
        let of = |s: &&GateStep| {
            let by = s.skipped_by.as_deref().unwrap_or_default();
            let why = match s.note.as_deref().map(|n| n.trim_end_matches('.')) {
                Some(n) if !n.is_empty() => format!(" ({n})"),
                _ => String::new(),
            };
            format!("without {}, as {by} decided{why}", s.machine_name)
        };
        let words: Vec<String> = self.skipped().iter().map(of).collect();
        words.join(", and ")
    }

    /// What a run that went on without a computer did run, and what never
    /// ran: "`npm test` passed; `npm test` on DESKTOP-PC never ran: it went
    /// on without DESKTOP-PC, as user (desktop) decided (DESKTOP-PC is
    /// offline)".
    pub fn told_without(&self) -> String {
        let passed = self.words_of(|s| s.state == GateState::Passed);
        let passed = match passed.is_empty() {
            true => passed,
            false => format!("{passed} passed; "),
        };
        format!(
            "{passed}{} never ran: it went on {}",
            self.words_of(|s| s.skipped_by.is_some()),
            self.without_words()
        )
    }

    /// How a split run ended, when its steps say it did: the first that did
    /// not pass ends it, as does the last one passing — or somebody going on
    /// without the ones that did not run, which is no pass.
    fn over(&self) -> Option<GateEnd> {
        let of = |f: &dyn Fn(&GateStep) -> bool| self.steps.iter().find(|s| f(s));
        let ended = of(&|s| s.state.failed())
            .or_else(|| of(&|s| s.state == GateState::Error))
            .or_else(|| of(&|s| s.state == GateState::Cancelled && s.skipped_by.is_none()));
        let last = match ended {
            Some(s) => s,
            None if self.steps.iter().any(|s| s.state.pending()) => return None,
            None => of(&|s| s.skipped_by.is_some()).or(self.steps.last())?,
        };
        Some(GateEnd {
            state: last.state,
            exit: last.exit,
            tail: last.tail.clone(),
            note: last.note.clone(),
            steps: self
                .steps
                .iter()
                .filter(|s| !s.state.pending())
                .cloned()
                .collect(),
        })
    }

    /// Which code it ran on: " at 1a2b3c4d5e6f", or, of an application put
    /// together, " put together from shop at …, apps/pay at … (shop-pay),
    /// without apps/map (nobody started its team)".
    pub fn on_words(&self) -> String {
        let commit = self.commit.as_deref();
        if self.together.is_empty() {
            return commit.map_or(String::new(), |c| format!(" at {}", short_commit(c)));
        }
        let (there, gone): (Vec<&Version>, Vec<&Version>) =
            self.together.iter().partition(|v| v.commit.is_some());
        let from: Vec<String> = there.iter().map(|v| v.words()).collect();
        let without: Vec<&str> = gone.iter().map(|v| v.mount.as_str()).collect();
        let without = match without.as_slice() {
            [] => String::new(),
            [one] => format!(", without {one} (nobody started its team)"),
            all => format!(", without {} (nobody started their teams)", all.join(", ")),
        };
        format!(" put together from {}{without}", from.join(", "))
    }

    /// What it runs, as a line names it: "the gate (`npm test`)", "the
    /// check (`cargo test`)", "the checks (`npm run lint`, then
    /// `npm test`)".
    pub fn named(&self) -> String {
        match self.steps.len() {
            0 => format!("the gate ({})", self.commands_words()),
            1 => format!("the check ({})", self.commands_words()),
            _ => format!("the checks ({})", self.commands_words()),
        }
    }

    /// The run of `steps` that follows `prev` (`None`: the task's first),
    /// queued now. The template's gate alone is one command, kept as it
    /// always was: its `cmd`, no steps.
    pub(super) fn queued(
        prev: Option<&GateRun>,
        steps: Vec<GateStep>,
        then_done: bool,
        now: i64,
    ) -> Self {
        let cmd = steps.first().map(|s| s.cmd.clone()).unwrap_or_default();
        let steps = match steps.as_slice() {
            [one] if one.check == GATE_CHECK => Vec::new(),
            _ => steps,
        };
        Self {
            steps,
            ..Self::after(prev, cmd, then_done, now)
        }
    }

    /// The run that follows `prev` (`None`: the task's first), queued now.
    pub(super) fn after(prev: Option<&GateRun>, cmd: String, then_done: bool, now: i64) -> Self {
        let (run, failed_before) = match prev {
            None => (1, 0),
            Some(p) => (
                p.run.saturating_add(1),
                match p.state {
                    GateState::Passed => 0,
                    s if s.failed() => p.failed_before.saturating_add(1),
                    _ => p.failed_before,
                },
            ),
        };
        Self {
            run,
            cmd,
            queued_at: now,
            then_done,
            failed_before,
            ..Default::default()
        }
    }

    /// Its end, as its job saw it ([`GateEnd`]): its state, exit and
    /// output, and each step's — a step the run never came to is "not
    /// run".
    pub(super) fn record(&mut self, end: GateEnd, now: i64) {
        self.state = match end.state {
            GateState::Queued | GateState::Running => GateState::Error,
            s => s,
        };
        self.ended_at = Some(now);
        self.exit = end.exit;
        self.tail = tail_of(&end.tail, EVIDENCE_TAIL_MAX);
        self.note = end
            .note
            .map(|n| clean(&n, NOTE_MAX))
            .filter(|n| !n.is_empty());
        for step in &mut self.steps {
            step.waits = None;
            if let Some(s) = end.steps.iter().find(|s| s.check == step.check) {
                step.state = s.state;
                step.exit = s.exit;
                step.tail = tail_of(&s.tail, EVIDENCE_TAIL_MAX);
                step.note = s
                    .note
                    .as_deref()
                    .map(|n| clean(n, NOTE_MAX))
                    .filter(|n| !n.is_empty());
            }
            if step.state.pending() {
                step.note = Some(match step.state {
                    GateState::Running => "stopped: the run was over".into(),
                    _ => "not run".into(),
                });
                step.state = GateState::Cancelled;
            }
        }
    }

    /// How it ended, as a notice and a packet say it ("passed", "failed
    /// with exit code 1", "ran past its 30 minutes").
    pub fn line(&self) -> String {
        let note = self
            .note
            .as_deref()
            .map(|n| format!(": {n}"))
            .unwrap_or_default();
        match self.state {
            GateState::Queued => "waits for its turn".into(),
            GateState::Running => "runs".into(),
            GateState::Passed => "passed".into(),
            GateState::Failed => match self.exit {
                Some(code) => format!("failed with exit code {code}"),
                None => "failed: a signal ended it".into(),
            },
            GateState::TimedOut => format!("did not finish{}", spaced(&self.note)),
            GateState::Cancelled if self.went_without() => {
                format!("went on {}", self.without_words())
            }
            GateState::Cancelled => format!("was cancelled{}", spaced(&self.note)),
            GateState::Error => format!("could not run{note}"),
        }
    }
}

impl GateRun {
    /// What of it waits for a computer, for a line that says it runs: "
    /// On DESKTOP-PC it waits: DESKTOP-PC is offline."
    pub(super) fn waits_words(&self) -> String {
        let mut out = String::new();
        let mut said: Vec<&str> = Vec::new();
        for s in self.steps.iter().filter(|s| s.state == GateState::Queued) {
            let Some(w) = s
                .waits
                .as_ref()
                .filter(|_| !said.contains(&s.machine_name.as_str()))
            else {
                continue;
            };
            said.push(&s.machine_name);
            out.push_str(&format!(
                " On {} it waits: {}",
                s.machine_name,
                sentence(&w.why)
            ));
        }
        out
    }
}

/// `s` as a sentence of its own: with its full stop.
fn sentence(s: &str) -> String {
    let s = s.trim();
    match s.ends_with(['.', '!', '?']) {
        true => s.to_string(),
        false => format!("{s}."),
    }
}

/// What a reviewer, the lead or the user is told while task `task`'s gate
/// runs (or waits to): its review opens once the gate passes.
pub(super) fn gate_runs(task: &Task, user: bool) -> String {
    let g = task.gate.as_ref();
    let what = match g.map(|g| g.state) {
        Some(GateState::Running) => "runs",
        _ => "waits for its turn",
    };
    let place = match g.is_some_and(GateRun::split) {
        true => "on its work",
        false => "in its role's worktree",
    };
    format!(
        "Task {}'s gate {what}: Mother Claude runs {} {place}, and its review opens once the \
         gate passes.{} {}",
        task.id,
        g.map(|g| g.commands_words()).unwrap_or_default(),
        g.map(GateRun::waits_words).unwrap_or_default(),
        match user {
            true =>
                "You can cancel the gate, accept the task outright (status done), send it \
                     back (status todo) or cancel the task.",
            false => "You can send it back (status todo) or cancel it meanwhile.",
        }
    )
}

/// How a gate's run ended, as its job saw it ([`Board::gate_ended`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GateEnd {
    pub state: GateState,
    pub exit: Option<i32>,
    /// The end of what it printed.
    pub tail: String,
    pub note: Option<String>,
    /// How each step went, for a run that has steps (by their checks).
    pub steps: Vec<GateStep>,
}

/// The gate and checks Mother Claude runs, and on whose tasks
/// ([`ReviewRule::gate`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GateRule {
    /// Its template's, in order: the gate first (`Template::checks`).
    pub checks: Vec<Check>,
    /// The roles whose finished tasks it runs on: the workers in a
    /// worktree of their own on this computer.
    pub roles: Vec<String>,
    /// The folder slot each of them works in, when it is not the home
    /// folder.
    pub folders: BTreeMap<String, String>,
    /// Where each check that names a computer runs.
    pub computers: CheckComputers,
}

impl GateRule {
    /// A rule with the template's gate (`cmd`) alone, on the tasks of
    /// `roles` in the home folder.
    pub fn gate(cmd: &str, roles: &[&str]) -> Self {
        Self {
            checks: vec![Check {
                id: GATE_CHECK.into(),
                cmd: cmd.into(),
                ..Default::default()
            }],
            roles: roles.iter().map(|r| r.to_string()).collect(),
            ..Default::default()
        }
    }

    /// The step that runs `check`, on its computer.
    fn step(&self, check: &Check) -> GateStep {
        let on = self
            .computers
            .get(&check.id)
            .filter(|c| c.machine.is_some());
        GateStep {
            machine: on.and_then(|c| c.machine.clone()),
            machine_name: on.map(|c| c.name.clone()).unwrap_or_default(),
            ..GateStep::new(&check.id, &check.cmd)
        }
    }

    /// What a run on `task`'s work runs, in order: the checks for its
    /// role's folder and its class, and — a check that names `paths` —
    /// only when `changed` (Mother Claude's read of its work) touches one
    /// of them or cannot tell, or there is no read. None apply: nothing
    /// runs.
    pub fn steps_for(&self, task: &Task, changed: Option<&Changed>) -> Vec<GateStep> {
        let slot = task
            .role
            .as_deref()
            .and_then(|r| self.folders.get(r))
            .map(String::as_str);
        self.checks
            .iter()
            .filter(|c| c.covers(slot, task.class.as_deref()) && touched(&c.paths, changed))
            .map(|c| self.step(c))
            .collect()
    }

    /// What a run on a goal's whole change runs, in order: the checks
    /// marked `whole` — one that names `paths` only when `changed` (Mother
    /// Claude's read of the goal's change) touches one of them or cannot
    /// tell, or there is no read. None: no run, and the final review opens
    /// as it always did.
    pub fn whole_steps(&self, changed: Option<&Changed>) -> Vec<GateStep> {
        self.checks
            .iter()
            .filter(|c| c.on_whole() && touched(&c.paths, changed))
            .map(|c| self.step(c))
            .collect()
    }

    /// Whether a check on the whole change names files: the goal's change
    /// is read before its final review opens.
    pub fn whole_reads_changes(&self) -> bool {
        self.checks
            .iter()
            .any(|c| c.on_whole() && !c.paths.is_empty())
    }
}

/// Each command of run `g` that passed is verified evidence of `r`: all of
/// them are kept, then the newest of the others.
fn keep_evidence(r: &mut TaskReport, g: &GateRun) {
    let ran: Vec<(&str, &str, Option<i32>, &str)> = match g.steps.is_empty() {
        true => vec![(g.cmd.as_str(), "", g.exit, g.tail.as_str())],
        false => g
            .steps
            .iter()
            .filter(|s| s.state == GateState::Passed)
            .map(|s| {
                let on = s.machine_name.as_str();
                (s.cmd.as_str(), on, s.exit, s.tail.as_str())
            })
            .collect(),
    };
    let keep = MAX_EVIDENCE.max(ran.len());
    for (cmd, on, exit, tail) in ran {
        r.evidence.push(Evidence {
            cmd: clean(cmd, CMD_MAX),
            on: on.to_string(),
            exit,
            tail: tail.to_string(),
            verified: true,
            extra: BTreeMap::new(),
        });
    }
    if r.evidence.len() > keep {
        let excess = r.evidence.len() - keep;
        r.evidence.drain(..excess);
    }
}

/// Whether a check that names `paths` runs on a change Mother Claude read
/// as `changed`: one that names none always does, and so does one whose
/// files Mother Claude cannot tell apart (or did not read).
fn touched(paths: &[String], changed: Option<&Changed>) -> bool {
    paths.is_empty() || changed.is_none_or(|ch| ch.touches(paths, cfg!(windows)) != Some(false))
}

impl Board {
    /// The runs that have yet to end, each with what it checks: the tasks'
    /// in review, then the goals' whose final review waits for theirs.
    pub fn gate_runs(&self) -> Vec<(GateOf, GateRun)> {
        let tasks = self.tasks.iter().filter(|t| t.gate_pending());
        let tasks = tasks.filter_map(|t| Some((GateOf::Task(t.id), t.gate.clone()?)));
        let goals = self
            .whole_pending()
            .map(|(g, run)| (GateOf::Goal(g.id), run.clone()));
        tasks.chain(goals).collect()
    }

    /// The run of `of` that has yet to end.
    pub fn gate_run(&self, of: GateOf) -> Option<&GateRun> {
        match of {
            GateOf::Task(t) => self
                .get(t)
                .filter(|t| t.gate_pending())
                .and_then(|t| t.gate.as_ref()),
            GateOf::Goal(g) => self.whole_run(g),
        }
    }

    /// Whether run `run` of `of` has yet to end, on whichever computer.
    pub fn gate_goes_on(&self, of: GateOf, run: u32) -> bool {
        self.gate_run(of).is_some_and(|g| g.run == run)
    }

    /// Run `run` of `of`, a split one that has yet to end, changed by `f`,
    /// which says what its history tells of it (`Some(None)`: a change its
    /// history leaves out). `None`: that run is over, or nothing changed.
    pub(super) fn split_run(
        &mut self,
        of: GateOf,
        run: u32,
        now: i64,
        f: impl FnOnce(&mut GateRun) -> Option<Option<String>>,
    ) -> Option<GateNews> {
        self.gate_run(of).filter(|g| g.run == run && g.split())?;
        match of {
            GateOf::Task(id) => {
                let task = self.get_mut(id).ok()?;
                let line = f(task.gate.as_mut()?)?;
                match line {
                    Some(line) => task.log(now, SYSTEM, "gate", Some(line)),
                    None => task.updated_at = now,
                }
                Some(GateNews::Task(Box::new(Change {
                    task: task.clone(),
                    kinds: Vec::new(),
                    actor: Actor::System,
                    before: task.status,
                    held_by: None,
                })))
            }
            GateOf::Goal(id) => {
                let goal = self.goal_mut(id).ok()?;
                let line = f(goal.review.as_mut()?.gate.as_mut()?)?;
                if let Some(line) = line {
                    goal.log(now, SYSTEM, "checks", Some(line));
                }
                goal.updated_at = now;
                Some(GateNews::Goal(Box::new(GoalChange {
                    goal: goal.clone(),
                    kinds: Vec::new(),
                    actor: Actor::System,
                    before: goal.status,
                    tasks: Vec::new(),
                    questions: Vec::new(),
                })))
            }
        }
    }

    /// Check `check` of the split run `run` of `of` starts on its computer,
    /// on `commit`: the run's own from its first step on. `None`: it waits
    /// for nothing any more.
    pub fn step_started(
        &mut self,
        of: GateOf,
        run: u32,
        check: &str,
        commit: Option<&str>,
        now: i64,
    ) -> Option<GateNews> {
        self.split_run(of, run, now, |g| {
            let first = g.started_at.is_none();
            let s = g
                .steps
                .iter_mut()
                .find(|s| s.check == check && s.state == GateState::Queued)?;
            s.state = GateState::Running;
            s.started_at = Some(now);
            if g.commit.is_none() {
                g.commit = commit.filter(|c| is_oid(c)).map(str::to_string);
            }
            g.started_at.get_or_insert(now);
            g.stand();
            Some(first.then(|| format!("run {run} started")))
        })
    }

    /// The run of check `check` on its computer (`there`: `run_…`): its
    /// code goes there, and then its command `runs` — only from then on it
    /// no longer waits for that computer.
    pub fn step_there(
        &mut self,
        of: GateOf,
        run: u32,
        check: &str,
        there: &str,
        runs: bool,
        now: i64,
    ) -> Option<GateNews> {
        self.split_run(of, run, now, |g| {
            let s = g
                .steps
                .iter_mut()
                .find(|s| s.check == check && s.state == GateState::Running)?;
            let known = s.there.as_deref() == Some(there);
            let waited = runs && s.waits.take().is_some();
            if !known {
                (s.exit, s.coming) = (None, None);
            }
            s.there = Some(there.to_string());
            (!known || waited).then_some(None)
        })
    }

    /// What the paired computer `machine` has yet to run of `run` waits for
    /// it, `why` — a step that ran there goes back to waiting too (that
    /// computer could not go on with it).
    pub fn lane_waits(
        &mut self,
        of: GateOf,
        run: u32,
        machine: &str,
        why: &str,
        now: i64,
    ) -> Option<GateNews> {
        let why = clean(why, NOTE_MAX);
        self.split_run(of, run, now, |g| {
            let mut news = None;
            for s in &mut g.steps {
                if s.machine.as_deref() != Some(machine) || !s.state.pending() {
                    continue;
                }
                if s.state == GateState::Running {
                    // Since when it waits stays, however often it is tried.
                    let waits = s.waits.take();
                    s.requeue();
                    // What it made is there still: only that comes yet.
                    if s.coming.is_none() {
                        s.there = None;
                    }
                    s.waits = waits;
                    news.get_or_insert(None);
                }
                match &mut s.waits {
                    Some(w) if w.why == why => {}
                    Some(w) => {
                        w.why.clone_from(&why);
                        news.get_or_insert(None);
                    }
                    none => {
                        *none = Some(GateWait {
                            why: why.clone(),
                            since: now,
                            ..Default::default()
                        });
                        let on = &s.machine_name;
                        news = Some(Some(format!("run {run} waits for {on}: {why}")));
                    }
                }
            }
            g.stand();
            news
        })
    }

    /// What runs of the split run `run` on computer `on` (`None`: this one)
    /// was cut before it ended (Mother Claude or its team stopped): that
    /// computer's steps run again from the first, unless all had passed. A
    /// step that goes on there by itself keeps its run (`there`), to be
    /// picked up; `drop` forgets it.
    pub fn lane_cut(
        &mut self,
        of: GateOf,
        run: u32,
        on: Option<&str>,
        why: &str,
        drop: bool,
        now: i64,
    ) -> Option<GateNews> {
        self.split_run(of, run, now, |g| {
            let of = |s: &&mut GateStep| s.machine.as_deref() == on;
            if !g
                .steps
                .iter_mut()
                .filter(of)
                .any(|s| s.state == GateState::Running)
            {
                return None;
            }
            for s in g.steps.iter_mut().filter(of) {
                // Here a step builds on the ones before it, in one folder.
                if s.state == GateState::Running || on.is_none() {
                    s.requeue();
                }
                if drop {
                    (s.there, s.exit, s.coming) = (None, None, None);
                }
            }
            g.stand();
            if g.steps
                .iter()
                .all(|s| s.state == GateState::Queued && s.there.is_none())
            {
                g.started_at = None;
                g.commit = None;
            }
            let on = match on {
                Some(m) => g
                    .steps
                    .iter()
                    .find(|s| s.machine.as_deref() == Some(m))
                    .map(|s| format!(" on {}", s.machine_name))
                    .unwrap_or_default(),
                None => String::new(),
            };
            Some(Some(format!(
                "run {run} was cut{on} ({why}): it runs again"
            )))
        })
    }

    /// `by` decides that the run of `of` goes on without what the paired
    /// computer `machine` has yet to run of it: those steps never run, and
    /// the run is no pass, whatever the others say. A step whose command
    /// passed there already passes without the files it brings back.
    pub fn go_on_without(
        &mut self,
        of: GateOf,
        machine: &str,
        by: &str,
        rule: &ReviewRule,
        now: i64,
    ) -> Result<GateNews, BoardError> {
        let what = match of {
            GateOf::Task(t) => format!("task {t}'s checks"),
            GateOf::Goal(g) => format!("the checks on goal {g}'s whole change"),
        };
        let on = |s: &&GateStep| s.machine.as_deref() == Some(machine);
        let found = self.gate_run(of).map(|g| {
            let runs = g.steps.iter().filter(on);
            let runs = runs.clone().any(|s| s.state == GateState::Running);
            let waits = g.waiting_on(Some(machine)).first().cloned();
            (g.run, runs, waits)
        });
        let (run, first) = match found {
            Some((_, true, _)) => {
                return Err(BoardError::Conflict(format!(
                    "Something of {what} runs on that computer now: stop the checks instead."
                )))
            }
            Some((run, false, Some(first))) => (run, first),
            _ => {
                return Err(BoardError::Conflict(format!(
                    "Nothing of {what} waits for that computer."
                )))
            }
        };
        let why = first.waits.map(|w| w.why);
        let mut over = None;
        let news = self
            .split_run(of, run, now, |g| {
                let mut stay = None;
                for s in &mut g.steps {
                    if s.machine.as_deref() != Some(machine) || s.state != GateState::Queued {
                        continue;
                    }
                    s.ended_at = Some(now);
                    s.waits = None;
                    if let Some(files) = s.coming.take() {
                        let because = match why.as_deref().map(|w| w.trim_end_matches('.')) {
                            Some(w) if !w.is_empty() => format!(" ({w})"),
                            _ => String::new(),
                        };
                        let left = format!(
                            "its files ({}) stay on {}, as {by} decided{because}",
                            files.words(),
                            s.machine_name
                        );
                        s.state = GateState::Passed;
                        s.note = Some(left.clone());
                        stay = Some(left);
                        continue;
                    }
                    s.state = GateState::Cancelled;
                    s.skipped_by = Some(by.to_string());
                    s.note.clone_from(&why);
                }
                over = g.over();
                if over.is_none() {
                    g.stand();
                }
                let without = match g.went_without() {
                    true => format!(" {}", g.without_words()),
                    false => String::new(),
                };
                let stay = stay.map(|s| format!(": {s}")).unwrap_or_default();
                Some(Some(format!("run {run} goes on{without}{stay}")))
            })
            .ok_or_else(|| BoardError::Conflict(format!("Nothing of {what} waits any more.")))?;
        Ok(match over {
            Some(end) => self.end_split(of, run, end, rule, now).unwrap_or(news),
            None => news,
        })
    }

    /// How a step of the split run `run` of `of` ended (`end`: its check,
    /// state, exit code, output's end and note). The run goes on with the
    /// others, or is over with it: the first step that does not pass ends
    /// it ([`Self::gate_ended`], [`Self::whole_ended`]), as does the last
    /// one passing. `None`: that step does not run any more.
    pub fn step_ended(
        &mut self,
        of: GateOf,
        run: u32,
        end: GateStep,
        rule: &ReviewRule,
        now: i64,
    ) -> Option<GateNews> {
        let mut over = None;
        let news = self.split_run(of, run, now, |g| {
            let s = g
                .steps
                .iter_mut()
                .find(|s| s.check == end.check && s.state == GateState::Running)?;
            s.state = end.state;
            s.exit = end.exit;
            s.coming = None;
            s.tail = tail_of(&end.tail, EVIDENCE_TAIL_MAX);
            s.note = end
                .note
                .as_deref()
                .map(|n| clean(n, NOTE_MAX))
                .filter(|n| !n.is_empty());
            s.ended_at = Some(now);
            s.waits = None;
            over = g.over();
            if over.is_none() {
                g.stand();
            }
            Some(None)
        })?;
        match over {
            Some(end) => self.end_split(of, run, end, rule, now),
            None => Some(news),
        }
    }

    /// The split run `run` of `of` is over, as its steps say (`end`).
    fn end_split(
        &mut self,
        of: GateOf,
        run: u32,
        end: GateEnd,
        rule: &ReviewRule,
        now: i64,
    ) -> Option<GateNews> {
        match of {
            GateOf::Task(id) => self
                .gate_ended(id, run, end, rule, now)
                .map(|c| GateNews::Task(Box::new(c))),
            GateOf::Goal(g) => self
                .whole_ended(g, run, end, rule, now)
                .map(|c| GateNews::Goal(Box::new(c))),
        }
    }
}

impl Board {
    /// The gates that wait for their turn, the longest waiting first: each
    /// task's id and its run.
    pub fn gates_queued(&self) -> Vec<(u64, u32, i64)> {
        let mut out: Vec<(u64, u32, i64)> = self
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Review)
            .filter_map(|t| {
                let g = t.gate.as_ref()?;
                (g.state == GateState::Queued).then_some((t.id, g.run, g.queued_at))
            })
            .collect();
        out.sort_by_key(|(id, _, at)| (*at, *id));
        out
    }

    /// The gates the board says run: each task's id and its run (after a
    /// restart, runs nobody runs any more).
    pub fn gates_running(&self) -> Vec<(u64, u32)> {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Review)
            .filter_map(|t| {
                let g = t.gate.as_ref()?;
                (g.state == GateState::Running).then_some((t.id, g.run))
            })
            .collect()
    }

    /// Run `run` of task `id`'s gate starts, its role's worktree at
    /// `commit`. `None`: that run waits for nothing any more.
    pub fn gate_started(
        &mut self,
        id: u64,
        run: u32,
        commit: Option<String>,
        now: i64,
    ) -> Option<Change> {
        let task = self
            .get_mut(id)
            .ok()
            .filter(|t| t.status == TaskStatus::Review)?;
        let g = task
            .gate
            .as_mut()
            .filter(|g| g.run == run && g.state == GateState::Queued)?;
        g.state = GateState::Running;
        g.started_at = Some(now);
        g.commit = commit.filter(|c| is_oid(c));
        task.log(now, SYSTEM, "gate", Some(format!("run {run} started")));
        Some(Change {
            task: task.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: TaskStatus::Review,
            held_by: None,
        })
    }

    /// Run `run` of task `id`'s gate was cut before it ended (Mother Claude
    /// stopped, or its team was stopped): it waits for its turn again.
    pub fn gate_cut(&mut self, id: u64, run: u32, why: &str, now: i64) -> Option<Change> {
        let task = self.get_mut(id).ok()?;
        let g = task
            .gate
            .as_mut()
            .filter(|g| g.run == run && g.state == GateState::Running)?;
        g.state = GateState::Queued;
        g.started_at = None;
        g.commit = None;
        task.log(
            now,
            SYSTEM,
            "gate",
            Some(format!("run {run} was cut ({why}): it runs again")),
        );
        Some(Change {
            task: task.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: task.status,
            held_by: None,
        })
    }

    /// How run `run` of task `id`'s gate ended ([`GateEnd`]). Passed: its
    /// result gets the run as verified evidence, and the task goes on to
    /// its review — whose task opens now — or is done
    /// ([`GateRun::then_done`]). Failed or out of time: back to its role
    /// with the output, as a reviewer's send-back ([`send_back`]: the
    /// review's rounds count it). Cancelled, or it could not run: its
    /// review goes on without it. Only the run's record changes when the
    /// task left review meanwhile; `None` when that run is not the task's
    /// pending one.
    pub fn gate_ended(
        &mut self,
        id: u64,
        run: u32,
        end: GateEnd,
        rule: &ReviewRule,
        now: i64,
    ) -> Option<Change> {
        let facts = self.wait_facts();
        let task = self.get_mut(id).ok()?;
        let g = task
            .gate
            .as_mut()
            .filter(|g| g.run == run && g.state.pending())?;
        g.record(end, now);
        let g = g.clone();
        let before = task.status;
        let held_by = task.claimed_by.clone();
        task.log(now, SYSTEM, "gate", Some(format!("run {run} {}", g.line())));
        let mut kinds = Vec::new();
        if task.status == TaskStatus::Review {
            match g.state {
                GateState::Passed => {
                    let r = task.result.get_or_insert_with(TaskReport::default);
                    r.gate_passed = Some(true);
                    keep_evidence(r, &g);
                    kinds.push(ChangeKind::GatePassed);
                    if g.then_done {
                        task.status = TaskStatus::Done;
                        task.ended_at = Some(now);
                        task.blocked = None;
                        task.log(now, SYSTEM, "status", Some("review → done".into()));
                        kinds.push(ChangeKind::Done);
                    } else {
                        kinds.push(ChangeKind::Review);
                    }
                }
                s if s.failed() => {
                    if let Some(r) = task.result.as_mut() {
                        r.gate_passed = Some(false);
                    }
                    kinds.push(ChangeKind::GateFailed);
                    let in_row = g.failed_before.saturating_add(1);
                    match task.review.as_ref().map(|s| s.round) {
                        // With stages, a failure is a round of its review.
                        Some(round) => {
                            let ruling = rule.ruling_after(round);
                            send_back(task, rule, ruling, SYSTEM, now, &mut kinds);
                        }
                        // Without them, its role gets as many runs as a
                        // review's rounds; then the lead decides.
                        None if in_row >= rule.rounds() => {
                            let row = match in_row {
                                1 => String::new(),
                                n => format!(" {} in a row", times(n)),
                            };
                            task.log(
                                now,
                                SYSTEM,
                                "gate",
                                Some(format!("failed{row}: it stays in review for the lead")),
                            );
                            kinds.push(ChangeKind::Review);
                        }
                        None => send_back(task, rule, false, SYSTEM, now, &mut kinds),
                    }
                }
                _ => {
                    if g.went_without() {
                        // What did run, and passed, is verified all the same.
                        keep_evidence(task.result.get_or_insert_with(TaskReport::default), &g);
                    }
                    kinds.push(ChangeKind::GateSkipped);
                    kinds.push(ChangeKind::Review);
                }
            }
            let want = facts.wanted(task);
            set_wait(task, want, now);
        }
        Some(Change {
            task: task.clone(),
            kinds,
            actor: Actor::System,
            before,
            held_by,
        })
    }

    /// Somebody asks for task `id`'s gate to run again (`steps`, as its
    /// team runs them now): a task in review whose gate does not run now. A
    /// pass leads where the last run's would have.
    pub fn gate_again(
        &mut self,
        id: u64,
        steps: Vec<GateStep>,
        actor: &Actor,
        now: i64,
    ) -> Result<Change, BoardError> {
        let task = self.get_mut(id)?;
        if task.status != TaskStatus::Review {
            return Err(BoardError::Conflict(format!(
                "Task {id} is {}: its gate runs again only while it is in review.",
                task.status.as_str()
            )));
        }
        if task.gate_pending() {
            return Err(BoardError::Conflict(gate_runs(task, true)));
        }
        let then_done = task.gate.as_ref().is_some_and(|g| g.then_done);
        let g = GateRun::queued(task.gate.as_ref(), steps, then_done, now);
        let run = g.run;
        task.gate = Some(g);
        let by = actor.label();
        task.log(
            now,
            &by,
            "gate",
            Some(format!("run {run} waits for its turn")),
        );
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::GateQueued],
            actor: actor.clone(),
            before: TaskStatus::Review,
            held_by: None,
        })
    }

    /// A gate that waits for a task no longer in review (sent back,
    /// accepted, cancelled meanwhile) is cancelled: nothing waits for it.
    pub(super) fn settle_gates(&mut self, now: i64) -> Vec<Change> {
        let mut out = Vec::new();
        for task in &mut self.tasks {
            if task.status == TaskStatus::Review {
                continue;
            }
            let Some(g) = task.gate.as_mut().filter(|g| g.state.pending()) else {
                continue;
            };
            g.state = GateState::Cancelled;
            g.ended_at = Some(now);
            g.note = Some(format!("as its task is {} now", task.status.as_str()));
            let line = format!("run {} {}", g.run, g.line());
            task.log(now, SYSTEM, "gate", Some(line));
            out.push(Change {
                task: task.clone(),
                kinds: Vec::new(),
                actor: Actor::System,
                before: task.status,
                held_by: None,
            });
        }
        out
    }
}
