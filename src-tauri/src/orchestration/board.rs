//! The task board of a project (docs/TEAMS.md "The board"; plan §6.2): task
//! packets, claims, progress, results and history — the one truth the lead,
//! the role sessions and the user share.
//!
//! One board per project, in `<app data dir>/boards/<key>.json` (0600,
//! written atomically through [`crate::persist`]; `key` is a hash of the
//! folder), never in the project or an account's config directory.
//!
//! The operations are pure functions of a [`Board`] and an [`Actor`], so
//! who may do what is decided (and tested) here:
//!
//! * the **user** (desktop, a paired device, a local script) and the **lead**
//!   create, edit, reprioritise, reassign, cancel, accept and reopen tasks;
//! * a **worker** (a role session) claims a task of its own role, reports
//!   progress on the task it holds, marks it blocked, and finishes it —
//!   into `review` when the template reviews, else `done` — or fails it.
//!
//! **Goals** (docs/TEAMS.md "Goals") are what a set of tasks is for: the
//! team's brief is its first, the lead and the user set more, and a task
//! names its goal (`goalId`). A goal is done once its tasks have ended and
//! its report says what came of it; cancelled, its open tasks are cancelled
//! with it; no task is written into, moved into or opened again in a goal
//! that ended. In a team that reviews, Mother Claude opens a goal's **final
//! review** once its tasks have ended (docs/TEAMS.md "Finishing a goal"),
//! and the lead closes it only once that review approved it and its finish
//! step is done.
//!
//! A task that nobody holds **waits** while its goal's plan is not approved
//! (the goal still planning) or while a task it depends on (`dependsOn`)
//! is not done: Mother Claude keeps that [`Wait`] in line with the board
//! ([`Board::settle`]) and writes it as the task's `blocked` text too, which
//! keeps it from being handed out here and in an older version alike. Who
//! approves a plan is the team's setting: the lead, by setting the goal
//! active, or the user, whom the lead's `active` then asks. A task starts by
//! itself once what it depends on is done; one of those that ends otherwise
//! leaves it waiting, and the lead is told.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::router::ModelChoice;
use super::templates::FinishStep;
use crate::machines::code::is_oid;

/// Tasks kept per board; the oldest ended ones go first beyond it.
pub const MAX_TASKS: usize = 2000;
/// Progress notes kept per task (the newest).
pub const MAX_NOTES: usize = 50;
/// History entries kept per task (the newest).
pub const MAX_HISTORY: usize = 100;
const TITLE_MAX: usize = 200;
const GOAL_MAX: usize = 8000;
const ITEM_MAX: usize = 500;
const ITEMS_MAX: usize = 50;
const FILES_MAX: usize = 500;
const NOTE_MAX: usize = 2000;
const SUMMARY_MAX: usize = 8000;
/// The longest brief of a goal (the team's brief is its first).
pub const BRIEF_MAX: usize = 20_000;
/// Goals kept per board; beyond it the oldest ended ones that no task names
/// go first.
pub const MAX_GOALS: usize = 200;
/// Goals open at once on a board: a lead that sets goals in a loop stops
/// there.
pub const MAX_OPEN_GOALS: usize = 50;
/// The longest title a goal made from a brief gets (its first line).
const GOAL_TITLE_FROM_BRIEF: usize = 120;
const REPORT_MAX: usize = 8000;
const PLAN_REF_MAX: usize = 500;
/// The longest pull request address a goal keeps.
const PULL_REQUEST_MAX: usize = 500;
/// The most tasks one task may depend on.
pub const MAX_DEPENDS: usize = 16;
/// A finished task's concerns, at most.
pub const MAX_CONCERNS: usize = 5;
/// The commands a finished task's evidence keeps: the last ones given.
pub const MAX_EVIDENCE: usize = 5;
/// The end of a command's output its evidence keeps, at most (characters).
pub const EVIDENCE_TAIL_MAX: usize = 2000;
/// The rulings a board keeps: the oldest go first beyond it.
pub const MAX_DECISIONS: usize = 200;
/// The verdicts a task keeps: the last ones given.
pub const MAX_VERDICTS: usize = 8;
/// The findings one verdict may give.
pub const MAX_FINDINGS: usize = 30;
/// What a reviewer could not verify, at most (items).
pub const MAX_CANNOT_VERIFY: usize = 10;
/// The longest file a finding names.
const FILE_REF_MAX: usize = 300;
const CMD_MAX: usize = 500;
/// What a task's holder may say it needs to go on ([`Wait::need`]): context
/// it lacks, a decision that is not its own, or access (to a system, an
/// account, a secret), which only the user can give.
pub const NEEDS: [&str; 3] = ["context", "decision", ACCESS];
/// The need that goes to the user at once.
pub const ACCESS: &str = "access";

/// Where a task is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Claimed,
    InProgress,
    /// Finished by its worker; waits for the lead's review.
    Review,
    Done,
    Failed,
    Cancelled,
    /// Written, nobody holds it. (An unknown status read from a newer
    /// version's board reads as this.)
    #[default]
    #[serde(other)]
    Todo,
}

impl TaskStatus {
    pub fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }

    /// Someone holds it and works on it.
    pub fn held(self) -> bool {
        matches!(self, Self::Claimed | Self::InProgress)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Claimed => "claimed",
            Self::InProgress => "in_progress",
            Self::Review => "review",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "todo" => Self::Todo,
            "claimed" => Self::Claimed,
            "in_progress" => Self::InProgress,
            "review" => Self::Review,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }

    pub const ALL: [TaskStatus; 7] = [
        Self::Todo,
        Self::Claimed,
        Self::InProgress,
        Self::Review,
        Self::Done,
        Self::Failed,
        Self::Cancelled,
    ];
}

/// Where a goal is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// Its tasks are written and under way.
    Active,
    /// Its tasks have ended, and its report says what came of it.
    Done,
    Cancelled,
    /// Being planned: the lead writes its tasks. (An unknown status read
    /// from a newer version's board reads as this.)
    #[default]
    #[serde(other)]
    Planning,
}

impl GoalStatus {
    pub fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Active => "active",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "planning" => Self::Planning,
            "active" => Self::Active,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

/// A progress note.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Note {
    pub at: i64,
    pub by: String,
    pub text: String,
}

/// One line of a task's history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryEntry {
    pub at: i64,
    pub by: String,
    /// `created`, `claimed`, `status`, `priority`, `role`, `kind`, `edited`,
    /// `goal`, `depends`, `blocked`, `unblocked`, `waits`, `ready`,
    /// `escalated`, `model`, `assigned`, `taken over` (a role's new session
    /// holds it), `released`, `branch` (the work of a role on another
    /// computer arrived), `proposed`, `accepted`, `needs` (what its holder
    /// needs to go on), `asked` (its question went to the user), `ruling`
    /// (what the lead or the user decided, why, and its cost if wrong),
    /// `stage` (where its review is), `verdict` (a review's), `fresh` (a new
    /// session of its role takes it), `gate` (Mother Claude's run of its
    /// gate).
    pub action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a finished task produced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskReport {
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub changed_files: Vec<String>,
    /// Whether the integration gate passed, when one ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_passed: Option<bool>,
    /// What its holder is not sure of, or found wrong
    /// ([`Outcome::DoneWithConcerns`]): the task goes to review with them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub concerns: Vec<String>,
    /// The commands its holder ran to check the work, as it reported them:
    /// its claim, never a run of Mother Claude's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<Evidence>,
}

/// A command a role ran to check its work, as it reported it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Evidence {
    /// The command line.
    pub cmd: String,
    /// Its exit code, when the role gave one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<i32>,
    /// The end of what it printed, at most [`EVIDENCE_TAIL_MAX`] characters.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tail: String,
    /// Mother Claude ran it itself (the team's gate, [`GateRun`]): no
    /// role's claim. Never taken from what a role sent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub verified: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Evidence {
    /// As the board keeps it: the command, its exit code and the end of its
    /// output, nothing else a caller sent. `None` without a command.
    fn cleaned(&self) -> Option<Self> {
        let cmd = clean(&self.cmd, CMD_MAX);
        (!cmd.is_empty()).then(|| Self {
            cmd,
            exit: self.exit,
            tail: tail_of(&self.tail, EVIDENCE_TAIL_MAX),
            verified: false,
            extra: BTreeMap::new(),
        })
    }
}

/// The last `max` characters of `s`, cleaned as the board keeps text
/// ([`clean`] keeps the first ones).
fn tail_of(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let kept = kept.trim();
    let n = kept.chars().count();
    kept.chars().skip(n.saturating_sub(max)).collect()
}

/// What a role on another computer brought back when it finished the task
/// (docs/TEAMS.md "A role on another computer"): the branch its work
/// became in the project here. A role that works **in place** there brings
/// nothing back: `in_place`, the `folder` its work is in, and the branch
/// and commit that folder was at — on that computer, never names here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteWork {
    /// The computer the role ran on (its id) and its name.
    pub machine: String,
    pub machine_name: String,
    /// `mother-claude/<computer>/<team>/<role>`, once its work is here. In
    /// place: the branch checked out in its folder there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit the branch got for this task. In place: the commit its
    /// folder there was at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The commit this work began on here: the role's branch before it,
    /// when it went on from there, else the code the role got. Never in
    /// place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Its work stays in a folder of that computer (`folder`): no branch
    /// here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_place: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// In place: that folder is no git repository, so its work has no
    /// commit to name and no diff.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_git: bool,
    /// What it changed since the code the role got: its commits, the files,
    /// and whether some of it was left uncommitted.
    pub commits: u32,
    pub files: u32,
    pub uncommitted: bool,
    /// Why the branch was not made or moved (still on its way, checked out
    /// here, changed here).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Its work is still on its way here: the task records it once it
    /// lands (its review waits for it a while).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
    pub at: i64,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Where a task's work starts and ends in its role's repository
/// (docs/TEAMS.md "A task's diff"): commits Mother Claude read there itself,
/// never ones a session named. The diff between them is what the task's
/// work changed (`task_diff`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Work {
    /// Where its role's checkout was when the task was first handed out
    /// (its worktree, else its folder), kept for every later round — read
    /// on the computer it is on, for a role that works in place on another
    /// one; for a role on another computer at the lead's code, the commit
    /// its work there began on. None: the task was first handed out before
    /// Mother Claude kept this, or the read failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Where the checkout was at its last `task_done`. A role in place:
    /// in its folder on that computer, whose repository alone holds both.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// Tracked files were changed and not committed at that `task_done`:
    /// the diff does not hold them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dirty: bool,
    /// Its role works in a checkout other roles share (no worktree of its
    /// own): the range may hold their commits too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Who reviews a task at its stage (docs/TEAMS.md "Review stages").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reviewer {
    /// A role ([`ReviewState::by`]) holds a review task of it.
    Role,
    /// Any role of a kind ([`ReviewState::by`]) but the one that did the
    /// work holds a review task of it.
    Kind,
    /// The lead gives the verdict itself.
    Lead,
    /// The user does. (A reviewer a newer version writes reads as this: it
    /// asks rather than goes ahead.)
    #[default]
    #[serde(other)]
    User,
}

/// Where a worker's finished task stands in its team's review stages
/// (docs/TEAMS.md "Review stages"). Kept for the task's life: sent back, it
/// resumes at the stage that sent it, its round one higher.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewState {
    /// The stage it is at (its id in the template's review).
    pub stage: String,
    pub reviewer: Reviewer,
    /// The role or the kind that reviews there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// 1 for its first review; one more each time it comes back to review
    /// after it was sent back.
    pub round: u8,
    /// The review task open for this stage (a role's or a kind's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<u64>,
    /// Sent back in its role's last round (the template's `maxRounds`) or
    /// the one after: a new session of the role takes it — never its
    /// conversation resumed — on a stronger model. Cleared once one does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    /// Sent back after the new sessions' rounds too: it waits at this stage
    /// for the lead's ruling ([`Reviewer::Lead`]), and the lead's verdict
    /// carries one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_ruling: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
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
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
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
    /// The run that follows `prev` (`None`: the task's first), queued now.
    fn after(prev: Option<&GateRun>, cmd: String, then_done: bool, now: i64) -> Self {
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
            GateState::Cancelled => format!("was cancelled{}", spaced(&self.note)),
            GateState::Error => format!("could not run{note}"),
        }
    }
}

/// `note` after a space ("within 30 min", "by desktop"), or nothing.
fn spaced(note: &Option<String>) -> String {
    note.as_deref().map(|n| format!(" {n}")).unwrap_or_default()
}

/// What a reviewer, the lead or the user is told while task `task`'s gate
/// runs (or waits to): its review opens once the gate passes.
fn gate_runs(task: &Task, user: bool) -> String {
    let g = task.gate.as_ref();
    let what = match g.map(|g| g.state) {
        Some(GateState::Running) => "runs",
        _ => "waits for its turn",
    };
    format!(
        "Task {}'s gate {what}: Mother Claude runs `{}` in its role's worktree, and its review \
         opens once the gate passes. {}",
        task.id,
        g.map(|g| g.cmd.as_str()).unwrap_or_default(),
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
}

impl ReviewState {
    /// Who reviews, as a notice names them ("the checker role", "any
    /// implementer", "the lead", "the user").
    pub fn who(&self) -> String {
        let by = self.by.as_deref().unwrap_or_default();
        match self.reviewer {
            Reviewer::Role => format!("the {by} role"),
            Reviewer::Kind => format!("any {by}"),
            Reviewer::Lead => "the lead".into(),
            Reviewer::User => "the user".into(),
        }
    }
}

/// A verdict on a task's work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VerdictKind {
    Approve,
    /// It goes back to its role with the findings. (A verdict a newer
    /// version writes reads as this.)
    #[default]
    #[serde(other)]
    Changes,
}

/// Whether the work does what its packet asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Spec {
    #[default]
    Ok,
    /// It does more than the packet asks.
    Extra,
    /// Something the packet asks is not done. (A value a newer version
    /// writes reads as this.)
    #[serde(other)]
    Missing,
}

/// How much a finding matters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Wrong or unsafe: it must be fixed.
    Critical,
    /// Worth knowing.
    Minor,
    /// It should be fixed before the work is accepted. (A value a newer
    /// version writes reads as this.)
    #[default]
    #[serde(other)]
    Important,
}

/// What a reviewer found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Finding {
    pub severity: Severity,
    /// The file, as the reviewer named it (shown, never read).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub text: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A reviewer's verdict on a task's work at one stage.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Verdict {
    pub at: i64,
    /// Who gave it, as the history names them.
    pub by: String,
    /// The stage (empty: the lead's review of a team without stages).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stage: String,
    /// Its round (0: a team without stages).
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub round: u8,
    pub verdict: VerdictKind,
    pub spec: Spec,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    /// What the reviewer could not check.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cannot_verify: Vec<String>,
    /// Where its work ended as the board kept it when the verdict was given
    /// ([`Work::head`]; a goal's: where the team's branch was, the commit
    /// that stage read): where `task_diff`'s `from: lastReview` starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Verdict {
    /// Its findings that are critical, and those that are important.
    pub fn weight(&self) -> (usize, usize) {
        let n = |s: Severity| self.findings.iter().filter(|f| f.severity == s).count();
        (n(Severity::Critical), n(Severity::Important))
    }
}

fn is_zero_u8(n: &u8) -> bool {
    *n == 0
}

/// A verdict as a reviewer gives it (`task_review`, the review route):
/// every value is checked before anything changes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VerdictDraft {
    /// `approve` or `changes`.
    pub verdict: String,
    /// `ok` (the default), `missing` or `extra`.
    pub spec: Option<String>,
    pub summary: String,
    pub findings: Vec<FindingDraft>,
    pub cannot_verify: Vec<String>,
    /// What the lead or the user decided with it ([`Decision`]).
    pub ruling: Option<Ruling>,
}

/// A finding as a reviewer gives it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindingDraft {
    /// `critical`, `important` or `minor`.
    pub severity: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub text: String,
}

impl VerdictDraft {
    /// The verdict it gives, checked: refused when a value is not one the
    /// tool names, when changes asks for nothing (no critical or important
    /// finding, the spec met), or when an approval comes with a critical
    /// finding or an unmet spec.
    fn checked(&self) -> Result<(VerdictKind, Spec, Vec<Finding>, Vec<String>), BoardError> {
        let verdict = match self.verdict.trim() {
            "approve" => VerdictKind::Approve,
            "changes" => VerdictKind::Changes,
            v => {
                return Err(BoardError::Invalid(format!(
                    "{v:?} is not a verdict: approve or changes."
                )))
            }
        };
        let spec = match self.spec.as_deref().map(str::trim) {
            None | Some("ok") => Spec::Ok,
            Some("missing") => Spec::Missing,
            Some("extra") => Spec::Extra,
            Some(s) => {
                return Err(BoardError::Invalid(format!(
                    "{s:?} is not a spec verdict: ok, missing or extra."
                )))
            }
        };
        if self.findings.len() > MAX_FINDINGS {
            return Err(BoardError::Invalid(format!(
                "At most {MAX_FINDINGS} findings: give the ones that matter most."
            )));
        }
        let mut findings = Vec::new();
        for f in &self.findings {
            let severity = match f.severity.trim() {
                "critical" => Severity::Critical,
                "important" => Severity::Important,
                "minor" => Severity::Minor,
                s => {
                    return Err(BoardError::Invalid(format!(
                        "{s:?} is not a finding's severity: critical, important or minor."
                    )))
                }
            };
            let text = clean(&f.text, ITEM_MAX);
            if text.is_empty() {
                return Err(BoardError::Invalid(
                    "Say what is wrong in each finding (text).".into(),
                ));
            }
            if f.line == Some(0) {
                return Err(BoardError::Invalid(
                    "A finding's line counts from 1.".into(),
                ));
            }
            let file = f
                .file
                .as_deref()
                .map(|p| clean(p, FILE_REF_MAX).replace(['\n', '\t'], " "))
                .filter(|p| !p.is_empty());
            findings.push(Finding {
                severity,
                line: f.line.filter(|_| file.is_some()),
                file,
                text,
                extra: BTreeMap::new(),
            });
        }
        if self.cannot_verify.len() > MAX_CANNOT_VERIFY {
            return Err(BoardError::Invalid(format!(
                "Say what you could not check in at most {MAX_CANNOT_VERIFY} items."
            )));
        }
        let cannot_verify = clean_list(&self.cannot_verify, MAX_CANNOT_VERIFY, ITEM_MAX);
        let critical = findings.iter().any(|f| f.severity == Severity::Critical);
        let important = findings.iter().any(|f| f.severity == Severity::Important);
        match verdict {
            VerdictKind::Changes if !critical && !important && spec == Spec::Ok => {
                return Err(BoardError::Invalid(
                    "Changes needs a finding that is critical or important, or a spec that is \
                     not met (spec: missing or extra): say what must change. Minor findings \
                     alone go with approve."
                        .into(),
                ))
            }
            VerdictKind::Approve if critical => {
                return Err(BoardError::Invalid(
                    "A critical finding must be fixed: send the work back (verdict: changes)."
                        .into(),
                ))
            }
            VerdictKind::Approve if spec != Spec::Ok => {
                return Err(BoardError::Invalid(
                    "Approve says the work does what its packet asks: with spec missing or \
                     extra, send it back (verdict: changes)."
                        .into(),
                ))
            }
            _ => {}
        }
        Ok((verdict, spec, findings, cannot_verify))
    }
}

/// How the board's team reviews a worker's finished task (docs/TEAMS.md
/// "Review stages"): its template's stages, `integration.review` for a task
/// no stage takes, and the roles that can run (`Team::roster`) with the
/// lead's id — a stage is never given to the role that did the work.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReviewRule {
    /// A task no stage takes waits for the lead's review.
    pub reviews: bool,
    pub stages: Vec<super::templates::Stage>,
    pub roles: Vec<RoleRef>,
    pub lead: Option<String>,
    /// The template's `maxRounds` (0: the default).
    pub max_rounds: u8,
    /// The gate Mother Claude runs on a worker's finished task
    /// (`Team::gate_rule`); `None`: the lead runs the team's gate, if any.
    pub gate: Option<GateRule>,
    /// The user gives a goal's final review its last verdict
    /// (`approvals.finish`).
    pub finish_by_user: bool,
}

/// The gate Mother Claude runs, and on whose tasks ([`ReviewRule::gate`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GateRule {
    pub cmd: String,
    /// The roles whose finished tasks it runs on: the workers in a
    /// worktree of their own on this computer.
    pub roles: Vec<String>,
}

impl ReviewRule {
    /// The gate Mother Claude runs on `task`'s work when it is finished:
    /// a task of a role [`GateRule::roles`] names, never a review task or
    /// the lead's own.
    pub fn gates(&self, task: &Task) -> Option<&GateRule> {
        let gate = self.gate.as_ref()?;
        let role = task.role.as_deref()?;
        let ok = !task.is_review()
            && Some(role) != self.lead.as_deref()
            && gate.roles.iter().any(|r| r == role);
        ok.then_some(gate)
    }

    /// A team without stages: the lead reviews when `reviews`.
    pub fn plain(reviews: bool) -> Self {
        Self {
            reviews,
            ..Default::default()
        }
    }

    /// The rounds of review a task's work gets from its role's
    /// conversation before a new session takes it.
    pub fn rounds(&self) -> u8 {
        match self.max_rounds {
            0 => super::templates::DEFAULT_MAX_ROUNDS,
            n => n,
        }
    }

    /// Whether a send-back in `round` hands the task to a new session of
    /// its role: in its role's last round, or the new sessions' rounds
    /// but the last.
    fn fresh_after(&self, round: u8) -> bool {
        round >= self.rounds() && !self.ruling_after(round)
    }

    /// Whether a send-back in `round` is past the new sessions' rounds as
    /// well: the lead rules.
    fn ruling_after(&self, round: u8) -> bool {
        round >= self.rounds().saturating_add(super::templates::FRESH_ROUNDS)
    }

    /// The stages that take `task`, in order: none for a review task, or
    /// the lead's own.
    pub fn stages_for(&self, task: &Task) -> Vec<&super::templates::Stage> {
        if task.is_review() || task.role.is_some() && task.role == self.lead {
            return Vec::new();
        }
        self.stages
            .iter()
            .filter(|s| s.covers(task.class.as_deref()))
            .collect()
    }

    /// The stages of a goal's final review (docs/TEAMS.md "Finishing a
    /// goal"), in order: the team's review stages, each on the whole change
    /// whatever classes it takes — else the lead's, when the team reviews
    /// — then the user's last when the team asks them (`approvals.finish`),
    /// in place of a stage of theirs among the team's. None: a goal closes
    /// without one, as before.
    pub fn final_stages(&self) -> Vec<super::templates::Stage> {
        use super::templates::{Stage, BY_LEAD, BY_USER};
        let stage = |id: &str, by: &str| Stage {
            id: id.to_string(),
            by: by.to_string(),
            ..Default::default()
        };
        let mut out: Vec<Stage> = self
            .stages
            .iter()
            .filter(|s| !(self.finish_by_user && s.by.trim() == BY_USER))
            .map(|s| Stage {
                classes: Vec::new(),
                ..s.clone()
            })
            .collect();
        if self.stages.is_empty() && self.reviews {
            out.push(stage(BY_LEAD, BY_LEAD));
        }
        if self.finish_by_user {
            // Its id is one no other stage has.
            let id = (1..)
                .map(|n| match n {
                    1 => BY_USER.to_string(),
                    n => format!("{BY_USER}-{n}"),
                })
                .find(|id| !out.iter().any(|s| s.id == *id))
                .unwrap_or_default();
            out.push(stage(&id, BY_USER));
        }
        out
    }

    /// Whether a goal's final review asking for changes in `round` is the
    /// second time or later: the lead rules.
    fn final_ruling_after(&self, round: u8) -> bool {
        round > FINAL_FIX_ROUNDS
    }

    /// Who reviews at `stage` the work of the roles `did` names: the
    /// stage's role, or any role of its kind — never a role that did the
    /// work: a stage that would be one of them (or a kind with no other role
    /// that can run, or a role that cannot run) is the lead's.
    fn reviewer(
        &self,
        stage: &super::templates::Stage,
        did: &[&str],
    ) -> (Reviewer, Option<String>) {
        use super::templates::{BY_LEAD, BY_USER};
        let by = stage.by.trim();
        match by {
            BY_USER => (Reviewer::User, None),
            BY_LEAD => (Reviewer::Lead, None),
            _ if Some(by) == self.lead.as_deref() => (Reviewer::Lead, None),
            _ if self.roles.iter().any(|r| r.id == by) => match did.contains(&by) {
                true => (Reviewer::Lead, None),
                false => (Reviewer::Role, Some(by.to_string())),
            },
            _ if self
                .roles
                .iter()
                .any(|r| r.kind.as_deref() == Some(by) && !did.contains(&r.id.as_str())) =>
            {
                (Reviewer::Kind, Some(by.to_string()))
            }
            _ => (Reviewer::Lead, None),
        }
    }

    /// The review state `task` takes at `stage`, in `round`.
    fn state(&self, stage: &super::templates::Stage, task: &Task, round: u8) -> ReviewState {
        let did: Vec<&str> = task.role.as_deref().into_iter().collect();
        self.state_of(stage, &did, round)
    }

    /// The review state at `stage`, in `round`, of work the roles `did`
    /// names did.
    fn state_of(&self, stage: &super::templates::Stage, did: &[&str], round: u8) -> ReviewState {
        let (reviewer, by) = self.reviewer(stage, did);
        ReviewState {
            stage: stage.id.clone(),
            reviewer,
            by,
            round,
            ..Default::default()
        }
    }
}

/// The rounds of fix tasks a goal's final review asks for before the lead
/// rules: its second request for changes waits for the lead's ruling.
pub const FINAL_FIX_ROUNDS: u8 = 1;

/// Why a task that nobody holds must not start yet, or why the session that
/// holds it cannot go on ([`WaitKind::Need`]). Mother Claude sets and
/// clears it ([`Board::settle`]) and writes it as the task's `blocked` text
/// too, which an older version honours as well — but for a need, whose
/// text is the question its holder wrote.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Wait {
    pub kind: WaitKind,
    /// What it waits for: the goal whose plan is not approved yet, or the
    /// tasks it depends on that are not done.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<u64>,
    /// Of those tasks, the ones that ended without being done (failed or
    /// cancelled): it starts only once they are done after all, or no
    /// longer named.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<u64>,
    /// What its holder needs to go on ([`NEEDS`]; [`WaitKind::Need`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    /// The need is the user's to answer: the lead passed it on, or it is
    /// for access.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ask_user: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What a task waits for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitKind {
    /// Its goal is still planning: it starts once the goal's plan is
    /// approved.
    Goal,
    /// Tasks it depends on are not done: it starts once they are.
    Deps,
    /// A worker proposed it: it starts once the lead or the user accepts it
    /// (unblocks it), and never when they decline it (cancel it).
    Proposal,
    /// Its holder cannot go on without an answer: what it needs
    /// ([`Wait::need`]) and its question (the task's `blocked` text), for
    /// the lead or the user ([`Wait::ask_user`]). The one wait a task that
    /// somebody holds may have: it lasts while its question stands, and the
    /// answer (unblocking the task) ends it.
    Need,
    /// A kind a newer version wrote: kept as it came, and the wait with it
    /// (that version clears it).
    #[serde(untagged)]
    Other(String),
}

impl Default for WaitKind {
    fn default() -> Self {
        Self::Other(String::new())
    }
}

impl Wait {
    fn goal(id: u64) -> Self {
        Self {
            kind: WaitKind::Goal,
            on: vec![id],
            ..Default::default()
        }
    }

    fn deps(on: Vec<u64>, ended: Vec<u64>) -> Self {
        Self {
            kind: WaitKind::Deps,
            on,
            ended,
            ..Default::default()
        }
    }

    fn proposal() -> Self {
        Self {
            kind: WaitKind::Proposal,
            ..Default::default()
        }
    }

    fn need(need: Option<&str>, ask_user: bool) -> Self {
        Self {
            kind: WaitKind::Need,
            need: need.map(str::to_string),
            ask_user,
            ..Default::default()
        }
    }

    /// The same wait, whatever else a newer version added to it.
    fn same(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.on == other.on
            && self.ended == other.ended
            && self.need == other.need
            && self.ask_user == other.ask_user
    }

    /// The tasks it waits for that have not ended.
    fn open(&self) -> Vec<u64> {
        self.on
            .iter()
            .filter(|d| !self.ended.contains(d))
            .copied()
            .collect()
    }

    /// How the task's `blocked` text says it.
    pub fn text(&self) -> String {
        match (&self.kind, self.on.first()) {
            (WaitKind::Goal, Some(g)) => format!("Waits for the plan of goal {g} to be approved."),
            (WaitKind::Goal, None) => "Waits for its goal's plan to be approved.".into(),
            (WaitKind::Deps, _) if !self.ended.is_empty() => {
                let open = self.open();
                let also = match open.is_empty() {
                    true => String::new(),
                    false => format!(" It waits for {} too.", tasks_named(&open)),
                };
                format!(
                    "Cannot start: {} ended without being done (reopen {}, or change \
                     dependsOn).{also}",
                    tasks_named(&self.ended),
                    it_them(self.ended.len())
                )
            }
            (WaitKind::Deps, _) => format!("Waits for {} to be done.", tasks_named(&self.on)),
            (WaitKind::Proposal, _) => {
                "Proposed: waits for the lead or the user to accept it.".into()
            }
            (WaitKind::Need, _) => format!(
                "Needs {}{} to go on.",
                need_words(self.need.as_deref()),
                if self.ask_user { " from the user" } else { "" }
            ),
            (WaitKind::Other(_), _) => "Waits.".into(),
        }
    }
}

/// What a task's holder needs, in words ("a decision").
pub fn need_words(need: Option<&str>) -> &'static str {
    match need {
        Some("context") => "context",
        Some("decision") => "a decision",
        Some(ACCESS) => "access",
        _ => "an answer",
    }
}

/// Tasks as the board's texts name them: "task 3", "tasks 3, 4".
pub fn tasks_named(ids: &[u64]) -> String {
    let list: Vec<String> = ids.iter().map(u64::to_string).collect();
    match list.as_slice() {
        [one] => format!("task {one}"),
        _ => format!("tasks {}", list.join(", ")),
    }
}

/// "it" for one, "them" for more.
pub fn it_them(n: usize) -> &'static str {
    if n == 1 {
        "it"
    } else {
        "them"
    }
}

/// Why task `id` cannot be unblocked by hand while it waits (`w`), and what
/// lets it start.
fn still_waits(id: u64, w: &Wait) -> String {
    match &w.kind {
        WaitKind::Goal => format!(
            "Task {id} waits for the plan of goal {} to be approved, and starts once it is; or \
             give it another goal (goalId).",
            w.on.first().copied().unwrap_or_default()
        ),
        _ if !w.ended.is_empty() => format!(
            "Task {id} cannot start: {} ended without being done. Reopen {}, or change what it \
             depends on (dependsOn).",
            tasks_named(&w.ended),
            it_them(w.ended.len())
        ),
        _ => format!(
            "Task {id} waits for {} to be done, and starts once {}; or change what it depends \
             on (dependsOn).",
            tasks_named(&w.on),
            if w.on.len() == 1 { "it is" } else { "they are" }
        ),
    }
}

/// What a task's wait depends on: the goals still planning, and where every
/// task of the board is.
struct WaitFacts {
    planning: HashSet<u64>,
    status: HashMap<u64, TaskStatus>,
}

impl WaitFacts {
    /// The wait task `t` should have. A need lasts while its question
    /// stands (the task's `blocked` text) and the task is open: the answer
    /// ends it, also one an older version gave.
    fn wanted(&self, t: &Task) -> Option<Wait> {
        if let Some(w) = t.wait.as_ref().filter(|w| w.kind == WaitKind::Need) {
            if t.blocked.is_some() && !t.status.ended() {
                return Some(w.clone());
            }
        }
        self.wanted_for(t.status, t.is_proposal(), t.goal_id, &t.depends_on)
    }

    /// The wait a task in `status` (a `proposal` nobody accepted yet), for
    /// `goal`, depending on `deps` should have: one that nobody holds waits
    /// to be accepted, then for its goal's plan, then for what it depends
    /// on. A task done lets it start — and so does one no longer on the
    /// board, which keeps every task an open one depends on.
    fn wanted_for(
        &self,
        status: TaskStatus,
        proposal: bool,
        goal: Option<u64>,
        deps: &[u64],
    ) -> Option<Wait> {
        if status != TaskStatus::Todo {
            return None;
        }
        if proposal {
            return Some(Wait::proposal());
        }
        if let Some(g) = goal.filter(|g| self.planning.contains(g)) {
            return Some(Wait::goal(g));
        }
        let mut on = Vec::new();
        let mut ended = Vec::new();
        for d in deps {
            match self.status.get(d) {
                None | Some(TaskStatus::Done) => {}
                Some(s) => {
                    on.push(*d);
                    if s.ended() {
                        ended.push(*d);
                    }
                }
            }
        }
        (!on.is_empty()).then(|| Wait::deps(on, ended))
    }
}

/// Give a task the wait it should have, its `blocked` text with it — unless
/// that text says something somebody wrote, which stays. Whether anything
/// changed.
fn set_wait(task: &mut Task, want: Option<Wait>, now: i64) -> bool {
    let have = task.wait.clone();
    if have
        .as_ref()
        .is_some_and(|h| matches!(h.kind, WaitKind::Other(_)))
    {
        return false;
    }
    let ours = |w: &Wait, blocked: &Option<String>| blocked.as_deref() == Some(w.text().as_str());
    match (have, want) {
        (None, None) => false,
        (Some(h), Some(w)) if h.same(&w) => {
            // Its text went (an older version cleared it): it waits all the
            // same.
            if task.blocked.is_some() {
                return false;
            }
            let text = w.text();
            task.log(now, SYSTEM, "waits", Some(text.clone()));
            task.blocked = Some(text);
            true
        }
        (have, Some(w)) => {
            let text = w.text();
            if task.blocked.is_none() || have.is_some_and(|h| ours(&h, &task.blocked)) {
                task.blocked = Some(text.clone());
            }
            task.wait = Some(w);
            task.log(now, SYSTEM, "waits", Some(text));
            true
        }
        (Some(h), None) => {
            if ours(&h, &task.blocked) {
                task.blocked = None;
            }
            task.wait = None;
            if task.status == TaskStatus::Todo {
                task.log(now, SYSTEM, "ready", None);
            } else {
                task.updated_at = now;
            }
            true
        }
    }
}

/// How the board's history names Mother Claude.
const SYSTEM: &str = "Mother Claude";

/// How many times, in words: "once", "twice", "3 times".
pub fn times(n: u8) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// How a history line names a review stage and who reviews there.
pub fn stage_line(s: &ReviewState) -> String {
    match (s.needs_ruling, s.round) {
        (true, r) => format!("{}, a ruling by the lead (round {r})", s.stage),
        (false, 0 | 1) => format!("{}, by {}", s.stage, s.who()),
        (false, r) => format!("{}, by {} (round {r})", s.stage, s.who()),
    }
}

/// How a history line (and a notice) says a verdict.
pub fn verdict_line(v: &Verdict) -> String {
    let what = match v.verdict {
        VerdictKind::Approve => "approve",
        VerdictKind::Changes => "changes",
    };
    let at = match v.stage.as_str() {
        "" => String::new(),
        s => format!(" at stage {s}"),
    };
    let (critical, important) = v.weight();
    let found = match v.findings.len() {
        0 => String::new(),
        n => format!(
            " ({n} finding{}{})",
            if n == 1 { "" } else { "s" },
            match (critical, important) {
                (0, 0) => String::new(),
                (0, i) => format!(", {i} important"),
                (c, 0) => format!(", {c} critical"),
                (c, i) => format!(", {c} critical, {i} important"),
            }
        ),
    };
    let spec = match v.spec {
        Spec::Ok => "",
        Spec::Missing => "; something it asks is missing",
        Spec::Extra => "; it does more than it asks",
    };
    format!("{what}{at}{found}{spec}")
}

/// A review task's result: its verdict in a sentence.
fn verdict_summary(v: &Verdict) -> String {
    let said = match v.summary.as_str() {
        "" => String::new(),
        s => format!(": {s}"),
    };
    format!("Verdict: {}{said}", verdict_line(v))
}

/// Keep a verdict on its task, the last [`MAX_VERDICTS`].
fn keep_verdict(task: &mut Task, v: Verdict) {
    task.verdicts.push(v);
    if task.verdicts.len() > MAX_VERDICTS {
        let excess = task.verdicts.len() - MAX_VERDICTS;
        task.verdicts.drain(..excess);
    }
}

/// Task `task`'s work goes back from review — a reviewer's changes, or its
/// gate's failure (`by` says who) — to its role, one round more when it
/// comes back: in its role's last round and the new sessions' but the
/// last, to a new session ([`ReviewState::fresh`]). Past those (`ruling`:
/// a reviewer's or the gate's send-back) it stays at its stage for the
/// lead's ruling instead ([`ReviewState::needs_ruling`]). What happened
/// goes into `kinds`.
fn send_back(
    task: &mut Task,
    rule: &ReviewRule,
    ruling: bool,
    by: &str,
    now: i64,
    kinds: &mut Vec<ChangeKind>,
) {
    if ruling {
        // Its role's session and the new sessions did not get it through:
        // it waits here for the lead's ruling.
        if let Some(s) = task.review.as_mut() {
            s.reviewer = Reviewer::Lead;
            s.by = None;
            s.child = None;
            s.needs_ruling = true;
            let line = stage_line(s);
            task.log(now, SYSTEM, "stage", Some(line));
        }
        kinds.push(ChangeKind::Review);
        kinds.push(ChangeKind::RulingDue);
        return;
    }
    let round = task.review.as_ref().map_or(0, |s| s.round);
    task.status = TaskStatus::Todo;
    task.claimed_by = None;
    task.ended_at = None;
    // Sent back in its role's last round (or a new session's but the
    // last): a new session of the role takes it.
    let fresh = task.review.is_some() && rule.fresh_after(round);
    if let Some(s) = task.review.as_mut() {
        s.child = None;
        s.needs_ruling = false;
        s.fresh = fresh;
    }
    task.log(now, by, "status", Some("review → todo".into()));
    kinds.push(ChangeKind::Reopened);
    if fresh {
        task.log(
            now,
            SYSTEM,
            "fresh",
            Some(format!(
                "sent back in round {round}: a new session of its role takes it, on a stronger \
                 model"
            )),
        );
        kinds.push(ChangeKind::Fresh);
    }
}

/// What a review task says its stage looks at (its `focus`), as a
/// sentence after the rest.
fn looks_at(stage: Option<&super::templates::Stage>) -> String {
    stage
        .map(|s| clean(&s.focus, super::templates::STAGE_FOCUS_MAX))
        .filter(|f| !f.is_empty())
        .map(|f| match f.ends_with(['.', '!', '?']) {
            true => format!(" It looks at: {f}"),
            false => format!(" It looks at: {f}."),
        })
        .unwrap_or_default()
}

/// A commit as a line names it: its first 12 characters.
pub fn short_commit(commit: &str) -> &str {
    &commit[..12.min(commit.len())]
}

/// What a goal's final review takes next ([`Board::open_final_review`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FinalStep {
    /// A round at the stage `at` (its place in
    /// [`ReviewRule::final_stages`]), in `round`.
    Round { at: usize, round: u8 },
    /// Its stage's review task again: the last one ended without its
    /// verdict.
    Child,
}

/// A role's proposals waiting for the lead or the user at once, at most.
pub const MAX_OPEN_PROPOSALS: usize = 5;

/// Where a worker's proposal comes from ([`Board::proposer`]).
struct Proposer {
    role: String,
    /// The task the worker holds.
    parent: u64,
    /// That task's priority: the proposal's is never higher.
    priority: u8,
    /// That task's goal, while open: the proposal's unless it names one.
    goal: Option<u64>,
}

/// A role of the team as the board checks a task against it: its id, and
/// its kind when it has one (the roles of one kind share the tasks written
/// for the kind).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleRef {
    pub id: String,
    pub kind: Option<String>,
}

impl RoleRef {
    pub fn new(id: &str, kind: Option<&str>) -> Self {
        Self {
            id: id.to_string(),
            kind: kind.map(str::to_string),
        }
    }
}

/// The ids of `roles`, for a refusal that lists them.
fn role_names(roles: &[RoleRef]) -> String {
    roles
        .iter()
        .map(|r| r.id.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A task is for one role or for a kind of role: refused when it names
/// both, an unknown role or a kind no role of the team has.
fn check_for_whom(
    roles: &[RoleRef],
    role: Option<&str>,
    kind: Option<&str>,
) -> Result<(), BoardError> {
    if role.is_some() && kind.is_some() {
        return Err(BoardError::Invalid(
            "A task is for one role (role) or for any role of a kind (kind), not both.".into(),
        ));
    }
    if let Some(r) = role.filter(|r| !roles.iter().any(|x| x.id == *r)) {
        return Err(BoardError::Invalid(format!(
            "No role {r:?} in this team (roles: {}).",
            role_names(roles)
        )));
    }
    if let Some(k) = kind.filter(|k| !roles.iter().any(|x| x.kind.as_deref() == Some(*k))) {
        let mut kinds: Vec<&str> = roles.iter().filter_map(|x| x.kind.as_deref()).collect();
        kinds.sort_unstable();
        kinds.dedup();
        return Err(BoardError::Invalid(match kinds.is_empty() {
            true => format!("No role of kind {k:?} in this team: none of its roles has a kind."),
            false => format!(
                "No role of kind {k:?} in this team (kinds: {}).",
                kinds.join(", ")
            ),
        }));
    }
    Ok(())
}

/// Whether a task may go from `from` to `to` through an update: the holder
/// works on it or gives it back (and finishes it through `finish`); the
/// rest is the lead's or the user's (`manages`).
fn may_move(from: TaskStatus, to: TaskStatus, manages: bool) -> bool {
    match (from, to) {
        (TaskStatus::Claimed, TaskStatus::InProgress) => true,
        (TaskStatus::Claimed | TaskStatus::InProgress, TaskStatus::Todo) => true,
        (_, TaskStatus::Cancelled) => manages && !from.ended(),
        (TaskStatus::Review, TaskStatus::Done) => manages,
        (TaskStatus::Review | TaskStatus::Done | TaskStatus::Failed, TaskStatus::Todo)
        | (TaskStatus::Cancelled, TaskStatus::Todo) => manages,
        (s, TaskStatus::Failed) => manages && !s.ended(),
        (s, TaskStatus::Done) => manages && s.held(),
        _ => false,
    }
}

/// One task: a packet and everything that happened to it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub goal: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acceptance: Vec<String>,
    /// The role it is for (a template's role id): the one it names, or the
    /// first role of its kind that took it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The kind of role it is for (docs/TEAMS.md "Several roles of one
    /// kind"): while it names no role, any role of that kind may take it,
    /// and the one that does keeps it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A task class (`router::TaskClass`, camelCase).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    /// The goal it is for ([`Board::goals`]; `goal` above is its packet's
    /// own text).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<u64>,
    /// The tasks it builds on: it starts once each of them is done
    /// (accepted), at most [`MAX_DEPENDS`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<u64>,
    /// The task it came from: a worker proposes follow-up work from the task
    /// it holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
    /// The role whose session proposed it: a worker's task waits until the
    /// lead or the user accepts it ([`WaitKind::Proposal`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    /// 0 (highest) … 3.
    pub priority: u8,
    pub status: TaskStatus,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    /// The session that holds it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_by: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub progress: Vec<Note>,
    /// Why it waits (a question for the lead or the user, or its
    /// [`Wait`]'s text).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    /// What it waits for before it may start: Mother Claude's ([`Wait`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<Wait>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
    /// The model and effort it was handed to a session with, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_reason: Option<String>,
    /// Set by the user: always wins (`router::TaskFacts::user_override`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_override: Option<ModelChoice>,
    /// Times it was sent back for a stronger model or more effort.
    pub escalations: u8,
    pub created_at: i64,
    pub updated_at: i64,
    pub created_by: String,
    /// When it was first claimed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// When its current round began: its last assignment or claim. A
    /// round's outcome counts from here, so a task sent back and done again
    /// never counts the rounds before it twice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round_started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// A role on another computer finished it: the branch its work became.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteWork>,
    /// Where its work starts and ends in its role's repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
    /// Where it stands in its team's review stages, once a worker finished
    /// it in a team that reviews in stages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewState>,
    /// A review task: the task whose work it reviews (Mother Claude's; its
    /// verdict is given with `task_review`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_of: Option<u64>,
    /// A goal's final review task: the goal whose whole change it reviews
    /// (Mother Claude's; its verdict is given with `task_review {goal}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_of_goal: Option<u64>,
    /// The verdicts its work got, the last [`MAX_VERDICTS`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub verdicts: Vec<Verdict>,
    /// Mother Claude's last run of its team's gate on its work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateRun>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Add a line to a history, keeping the newest [`MAX_HISTORY`].
fn log_to(
    history: &mut Vec<HistoryEntry>,
    at: i64,
    by: &str,
    action: &str,
    detail: Option<String>,
) {
    history.push(HistoryEntry {
        at,
        by: by.to_string(),
        action: action.to_string(),
        detail,
    });
    if history.len() > MAX_HISTORY {
        let excess = history.len() - MAX_HISTORY;
        history.drain(..excess);
    }
}

impl Task {
    fn log(&mut self, at: i64, by: &str, action: &str, detail: Option<String>) {
        log_to(&mut self.history, at, by, action, detail);
        self.updated_at = at;
    }

    /// A review task, of a task's work or of a goal's whole change: Mother
    /// Claude's, ended by its verdict.
    pub fn is_review(&self) -> bool {
        self.review_of.is_some() || self.review_of_goal.is_some()
    }

    /// It may not be handed out: blocked, or waiting for something.
    pub fn waits(&self) -> bool {
        self.blocked.is_some() || self.wait.is_some()
    }

    /// A worker's proposal that the lead or the user has not accepted (or
    /// declined) yet.
    pub fn is_proposal(&self) -> bool {
        self.wait
            .as_ref()
            .is_some_and(|w| w.kind == WaitKind::Proposal)
    }

    /// The review stage it waits at, while it is in review in stages.
    pub fn stage(&self) -> Option<&ReviewState> {
        self.review
            .as_ref()
            .filter(|_| self.status == TaskStatus::Review)
    }

    /// Sent back past its role's rounds and nobody took it since: a new
    /// session of its role takes it ([`ReviewState::fresh`]).
    pub fn wants_fresh(&self) -> bool {
        self.status == TaskStatus::Todo && self.review.as_ref().is_some_and(|r| r.fresh)
    }

    /// Mother Claude's gate runs on its work, or waits to ([`GateRun`]):
    /// its review waits for it, and its role takes nothing meanwhile.
    pub fn gate_pending(&self) -> bool {
        self.status == TaskStatus::Review && self.gate.as_ref().is_some_and(|g| g.state.pending())
    }

    /// Its gate's failure sent it back after its last verdict did (or with
    /// none): what its packet tells its role to fix.
    pub fn gate_sent_back(&self) -> Option<&GateRun> {
        let g = self.gate.as_ref().filter(|g| g.state.failed())?;
        let at = g.ended_at.unwrap_or_default();
        let later = self
            .verdicts
            .last()
            .is_none_or(|v| v.verdict != VerdictKind::Changes || v.at <= at);
        (later && !self.status.ended()).then_some(g)
    }

    /// Whether Mother Claude may hand it to `role`: it is for that role, or
    /// for that role's kind and no role took it yet.
    pub fn is_for(&self, role: &RoleRef) -> bool {
        match (&self.role, &self.kind) {
            (Some(r), _) => *r == role.id,
            (None, Some(k)) => role.kind.as_deref() == Some(k.as_str()),
            (None, None) => false,
        }
    }

    /// Who it is for, as a notice names it: its role, else any role of its
    /// kind.
    pub fn for_whom(&self) -> Option<String> {
        match (&self.role, &self.kind) {
            (Some(r), _) => Some(r.clone()),
            (None, Some(k)) => Some(format!("any {k}")),
            (None, None) => None,
        }
    }

    /// The row `task_list` and the board columns show.
    pub fn row(&self) -> TaskRow {
        TaskRow {
            id: self.id,
            title: self.title.clone(),
            role: self.role.clone(),
            kind: self.kind.clone(),
            status: self.status,
            priority: self.priority,
            class: self.class.clone(),
            goal_id: self.goal_id,
            depends_on: self.depends_on.clone(),
            proposed_by: self.proposed_by.clone(),
            claimed_by: self.claimed_by.clone(),
            blocked: self.blocked.clone(),
            escalations: self.escalations,
            review_of: self.review_of,
            review_of_goal: self.review_of_goal,
            stage: self.stage().map(|s| s.stage.clone()),
            updated_at: self.updated_at,
        }
    }
}

/// Whether `role` may take `task`: never a review of the work its own role
/// did (`tasks`: the board's, the work task among them) — for a goal's
/// final review, a task of the goal that its role did.
pub fn may_take(tasks: &[Task], task: &Task, role: &str) -> bool {
    match (task.review_of, task.review_of_goal) {
        (Some(of), _) => !tasks
            .iter()
            .any(|w| w.id == of && w.role.as_deref() == Some(role)),
        (None, Some(g)) => !did_work(tasks, g).contains(&role),
        (None, None) => true,
    }
}

/// The roles that did goal `goal`'s work: those of its tasks done, but
/// reviews.
fn did_work(tasks: &[Task], goal: u64) -> Vec<&str> {
    let mut roles: Vec<&str> = tasks
        .iter()
        .filter(|t| t.goal_id == Some(goal) && !t.is_review() && t.status == TaskStatus::Done)
        .filter_map(|t| t.role.as_deref())
        .collect();
    roles.sort_unstable();
    roles.dedup();
    roles
}

/// A task in a list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRow {
    pub id: u64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub status: TaskStatus,
    pub priority: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claimed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    pub escalations: u8,
    /// A review task: the task whose work it reviews.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_of: Option<u64>,
    /// A goal's final review task: the goal it reviews.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_of_goal: Option<u64>,
    /// In review in stages: the stage it waits at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub updated_at: i64,
}

/// A goal: what a set of tasks is for. The team's brief is its first; the
/// lead and the user set more.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Goal {
    pub id: u64,
    pub title: String,
    /// What it is for, and what done looks like.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub brief: String,
    pub status: GoalStatus,
    /// Where its plan is written: a path in the repository, which Mother
    /// Claude shows and never reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_ref: Option<String>,
    /// What came of it: a goal is done with one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    /// Since when its plan waits for the user's approval (the lead asked:
    /// the team's plans are the user's to approve).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
    /// Where its work starts: the tip of the team's branch when its plan was
    /// first approved (what a review of the whole goal compares with).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Its final review, once Mother Claude opened it (docs/TEAMS.md
    /// "Finishing a goal").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<GoalReview>,
    /// How it was closed as done: its finish step, as Mother Claude found
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finished>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Goal {
    /// A user set it (the dashboard, a phone, a team's start), not a
    /// session or Mother Claude.
    pub fn by_user(&self) -> bool {
        self.created_by.starts_with("user (")
    }

    fn log(&mut self, at: i64, by: &str, action: &str, detail: Option<String>) {
        log_to(&mut self.history, at, by, action, detail);
        self.updated_at = at;
    }
}

/// A goal's final review (docs/TEAMS.md "Finishing a goal"): opened by
/// Mother Claude once the goal's tasks have ended, one of them done, in the
/// stages its team reviews a goal in ([`ReviewRule::final_stages`]), on the
/// whole change — from where the goal's work started to the tip of the
/// team's branch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalReview {
    /// The stage it is at, as a task's review keeps one: its reviewer, its
    /// round (1, and one more each time it opens again after the changes
    /// it asked for), its review task, a ruling due. Once it asked for
    /// changes it keeps the stage that asked; approved, its last.
    pub at: ReviewState,
    pub state: FinalState,
    /// Where the goal's work started ([`Goal::base`]), and the tip of the
    /// team's branch when this round opened — then where it was at the
    /// latest verdict, the commit that stage read: the change it reviews,
    /// and once approved, the commit the review approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// When this round opened: work of the goal that ends later opens
    /// another.
    pub opened_at: i64,
    /// When its last stage approved it: the finish step may begin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<i64>,
    /// The verdicts it got, the last [`MAX_VERDICTS`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub verdicts: Vec<Verdict>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Where a goal's final review stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FinalState {
    /// A verdict asked for changes: the lead writes the fix tasks, and the
    /// review opens again at the stage that asked once they have ended.
    Changes,
    /// Every stage approved it: the lead does the finish step and closes
    /// the goal.
    Approved,
    /// It waits at its stage for a verdict. (A state a newer version
    /// writes reads as this: it asks rather than goes ahead.)
    #[default]
    #[serde(other)]
    Open,
}

impl FinalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Changes => "changes",
            Self::Approved => "approved",
        }
    }
}

/// How a goal was closed as done: its finish step, as Mother Claude found
/// it (docs/TEAMS.md "Finishing a goal").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Finished {
    pub step: FinishStep,
    /// Where its work ended: the commit its final review approved, else
    /// the tip of the team's branch when it closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The branch its work was merged into, or its pull request opened
    /// against.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// A merge Mother Claude found: that branch's tip, which holds
    /// `commit`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_tip: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
    /// Its pull request, as the lead gave it: Mother Claude does not check
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<String>,
    pub at: i64,
    pub by: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What Mother Claude read for a goal of a team that merges when it is
/// closed ([`GoalRule::merged`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeCheck {
    /// The commit the target must hold: the one the goal's final review
    /// approved, else the tip of the team's branch.
    pub commit: String,
    /// The target branch's tip here; none when it does not exist.
    pub target_tip: Option<String>,
    /// The target holds `commit` (`code::contains`).
    pub holds: bool,
}

/// A ruling: what the lead or the user decided rather than let the work
/// stall, why, and what it costs if it is wrong (docs/TEAMS.md
/// "Rulings"). The board keeps the last [`MAX_DECISIONS`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Decision {
    pub at: i64,
    /// Who ruled, as the history names them.
    pub by: String,
    /// The task it was given on, and that task's goal then; or the goal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    pub decided: String,
    pub why: String,
    pub cost_if_wrong: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Decision {
    fn of(r: Ruling, at: i64, by: &str, task: Option<u64>, goal: Option<u64>) -> Self {
        Self {
            at,
            by: by.to_string(),
            task,
            goal,
            decided: r.decided,
            why: r.why,
            cost_if_wrong: r.cost_if_wrong,
            extra: BTreeMap::new(),
        }
    }
}

/// A goal in a list (`team_status`), its tasks counted.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalRow {
    pub id: u64,
    pub title: String,
    pub status: GoalStatus,
    /// Its plan waits for the user's approval since then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
    /// Its tasks, reviews left out: all of them, the ones that have not
    /// ended, the done ones.
    pub tasks: usize,
    pub open: usize,
    pub done: usize,
    /// Where its final review stands, and the stage it waits at while it is
    /// open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<FinalState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
}

/// The title of a goal made from a brief: its first line that says
/// something, cut short.
pub fn title_of(brief: &str) -> String {
    let line = brief
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    let title = clean(line, GOAL_TITLE_FROM_BRIEF);
    if line.chars().count() > GOAL_TITLE_FROM_BRIEF {
        format!("{}…", title.trim_end())
    } else {
        title
    }
}

/// A plan's place as a goal keeps it: one line, at most [`PLAN_REF_MAX`]
/// characters; empty: none.
fn plan_ref(raw: &str) -> Result<Option<String>, BoardError> {
    let p = clean(raw, PLAN_REF_MAX);
    if p.contains(['\n', '\t']) {
        return Err(BoardError::Invalid(
            "planRef is where the plan is written in the repository: a path, on one line.".into(),
        ));
    }
    Ok((!p.is_empty()).then_some(p))
}

/// A pull request's address as a goal keeps it: an `https` address on one
/// line, at most [`PULL_REQUEST_MAX`] characters.
fn pull_request_of(raw: &str) -> Result<String, BoardError> {
    let p = raw.trim();
    let ok = p.len() <= PULL_REQUEST_MAX
        && p.len() > "https://".len()
        && p.starts_with("https://")
        && !p.chars().any(|c| c.is_whitespace() || c.is_control());
    match ok {
        true => Ok(p.to_string()),
        false => Err(BoardError::Invalid(
            "pullRequest is the pull request's address: https://…, on one line.".into(),
        )),
    }
}

/// How goal `goal` closes (done): its finish step as `rule` found it.
fn finished(
    goal: &Goal,
    rule: &GoalRule,
    pull_request: Option<String>,
    now: i64,
    by: &str,
) -> Finished {
    let approved = goal
        .review
        .as_ref()
        .filter(|r| r.state == FinalState::Approved)
        .and_then(|r| r.head.clone());
    let merged = rule
        .merged
        .as_ref()
        .filter(|m| m.holds && approved.as_ref().is_none_or(|a| *a == m.commit));
    Finished {
        step: rule.finish,
        commit: approved.or_else(|| rule.merged.as_ref().map(|m| m.commit.clone())),
        target: rule
            .target
            .clone()
            .filter(|_| rule.finish != FinishStep::Keep),
        target_tip: merged.and_then(|m| m.target_tip.clone()),
        merged: merged.is_some(),
        pull_request,
        at: now,
        by: by.to_string(),
        extra: BTreeMap::new(),
    }
}

/// How a goal's history says it closed.
fn finish_line(f: &Finished) -> String {
    let target = f.target.as_deref().unwrap_or("its target");
    let at = f
        .commit
        .as_deref()
        .map(|c| format!(" at {}", short_commit(c)))
        .unwrap_or_default();
    match (f.step, f.merged, &f.pull_request) {
        (_, true, _) => format!("merged into {target}{at}, which Mother Claude checked"),
        (_, false, Some(p)) => {
            format!("pull request {p}, as named (Mother Claude does not check it)")
        }
        (FinishStep::Merge, false, None) => format!("closed without a merge into {target} found"),
        (FinishStep::Pr, false, None) => "closed without a pull request named".to_string(),
        (FinishStep::Keep, false, None) => format!("its work stays on the team's branch{at}"),
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// A project's board.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Board {
    pub project: String,
    pub next_id: u64,
    pub tasks: Vec<Task>,
    /// What the tasks are for ([`Task::goal_id`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub goals: Vec<Goal>,
    #[serde(skip_serializing_if = "is_zero")]
    pub next_goal_id: u64,
    /// The rulings the lead and the user recorded, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Who acts on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// The dashboard (desktop, a paired device, a local script).
    User(String),
    /// A role session of the team; `lead` for the team's lead.
    Session {
        session: String,
        role: String,
        lead: bool,
    },
    /// Mother Claude itself (handing a task to a session it starts).
    System,
}

impl Actor {
    /// How the history names it.
    pub fn label(&self) -> String {
        match self {
            Self::User(who) => format!("user ({who})"),
            Self::Session { role, lead, .. } if *lead => format!("{role} (lead)"),
            Self::Session { role, .. } => role.clone(),
            Self::System => "Mother Claude".to_string(),
        }
    }

    fn manages(&self) -> bool {
        matches!(self, Self::User(_) | Self::Session { lead: true, .. })
    }

    fn session(&self) -> Option<&str> {
        match self {
            Self::Session { session, .. } => Some(session),
            _ => None,
        }
    }
}

/// Why a board operation was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BoardError {
    #[error("No task {0} on this board.")]
    NotFound(u64),
    #[error("No goal {0} on this board.")]
    NoGoal(u64),
    #[error("{0}")]
    Denied(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
}

impl BoardError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) | Self::NoGoal(_) => "not_found",
            Self::Denied(_) => "denied",
            Self::Invalid(_) => "invalid_arguments",
            Self::Conflict(_) => "conflict",
        }
    }
}

/// What happened to a task (one operation can do several things).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Created,
    Claimed,
    Started,
    Note,
    Blocked,
    Unblocked,
    /// A task it depends on ended without being done: it cannot start
    /// (Mother Claude's; the lead hears of it, once).
    Stuck,
    /// A worker's proposal, accepted by the lead or the user.
    Accepted,
    /// A worker's proposal, declined (ended) before it was accepted.
    Declined,
    /// Its holder (or the lead) said what it needs to go on
    /// ([`WaitKind::Need`]).
    Needs,
    /// Its question went to the user: the lead passed it on, or it is for
    /// access.
    AskedUser,
    /// What it needed was answered: its question unblocked by the lead,
    /// the user or its holder.
    Answered,
    /// The lead or the user recorded a ruling on it (its history's last
    /// `ruling` line).
    Ruled,
    /// A reviewer gave a verdict on its work (its last [`Verdict`]): with
    /// [`ChangeKind::Review`] it went on to the next stage, with
    /// [`ChangeKind::Done`] it is done, with [`ChangeKind::Reopened`] it
    /// went back to its role.
    Reviewed,
    /// Sent back in its role's last round (or a new session's but the
    /// last): a new session of the role takes it, on a stronger model.
    Fresh,
    /// Sent back after the new sessions' rounds too: it waits for the
    /// lead's ruling.
    RulingDue,
    /// Mother Claude queued its gate's run (at `task_done`, or run again).
    GateQueued,
    /// Its gate passed: with [`ChangeKind::Review`] its review goes on,
    /// with [`ChangeKind::Done`] it is done.
    GatePassed,
    /// Its gate failed or ran out of time: with [`ChangeKind::Reopened`]
    /// it went back to its role with the output, with
    /// [`ChangeKind::RulingDue`] it waits for the lead's ruling.
    GateFailed,
    /// Its gate was cancelled or could not run: its review goes on without
    /// it ([`ChangeKind::Review`]).
    GateSkipped,
    Review,
    Done,
    Failed,
    Cancelled,
    Reopened,
    Escalated,
    Edited,
    Reprioritised,
    Reassigned,
}

/// A task after an operation, and what the operation did.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub task: Task,
    pub kinds: Vec<ChangeKind>,
    pub actor: Actor,
    /// Its status before.
    pub before: TaskStatus,
    /// The session that held it before (a reassignment or cancel tells it).
    pub held_by: Option<String>,
}

impl Change {
    pub fn is(&self, k: ChangeKind) -> bool {
        self.kinds.contains(&k)
    }

    /// It ended with this operation.
    pub fn ended(&self) -> bool {
        self.task.status.ended() && !self.before.ended()
    }
}

/// What happened to a goal (one operation can do several things).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalChangeKind {
    Created,
    /// Its title, brief or plan changed.
    Edited,
    /// Its report changed.
    Reported,
    /// Its status changed ([`GoalChange::before`] → its status now):
    /// planning → active is its plan approved.
    Status,
    /// The lead asked the user to approve its plan.
    Asked,
    /// The user sent its plan back, with what to change (its history's
    /// last line).
    SentBack,
    /// The lead or the user recorded a ruling on it (its history's last
    /// `ruling` line).
    Ruled,
    /// Its final review opened a round, or went on to its next stage
    /// ([`GoalReview::at`]).
    FinalReview,
    /// Its final review got a verdict (its last).
    Verdict,
    /// Its final review approved it: the finish step is the lead's.
    Approved,
    /// Its final review asked for changes: the lead writes the fix tasks.
    FixesAsked,
    /// Its final review asked for changes again: it waits for the lead's
    /// ruling.
    RulingDue,
}

/// What a goal's changes take on the board's team (`delegation::goal_rule`):
/// who approves its plan (its template's `approvals.plan`) and what an
/// approval records; whether a final review stands before the lead closes
/// it, and its finish step (docs/TEAMS.md "Finishing a goal").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalRule {
    /// The user approves plans: the lead's `active` asks them.
    pub by_user: bool,
    /// The tip of the team's branch: a goal's base once its plan is
    /// approved.
    pub base: Option<String>,
    /// The team reviews a goal as a whole ([`ReviewRule::final_stages`]):
    /// the lead closes one only once its final review approved it.
    pub final_review: bool,
    /// What the lead does with its work then, the team's branch and the
    /// branch that takes the work (`integration.finish`, `branch`,
    /// `target`).
    pub finish: FinishStep,
    pub branch: Option<String>,
    pub target: Option<String>,
    /// For a merge, read when a goal is closed (done).
    pub merged: Option<MergeCheck>,
}

/// A goal after an operation, and what the operation did.
#[derive(Debug, Clone, PartialEq)]
pub struct GoalChange {
    pub goal: Goal,
    pub kinds: Vec<GoalChangeKind>,
    pub actor: Actor,
    /// Its status before.
    pub before: GoalStatus,
    /// What it did to tasks: a cancelled goal's open tasks are cancelled.
    pub tasks: Vec<Change>,
}

impl GoalChange {
    pub fn is(&self, k: GoalChangeKind) -> bool {
        self.kinds.contains(&k)
    }
}

/// Text as the board keeps it: control characters out (line breaks and
/// tabs stay), trimmed, at most `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    kept.trim().chars().take(max).collect()
}

fn clean_list(items: &[String], max_items: usize, max_len: usize) -> Vec<String> {
    items
        .iter()
        .map(|s| clean(s, max_len))
        .filter(|s| !s.is_empty())
        .take(max_items)
        .collect()
}

fn valid_class(c: &str) -> bool {
    super::templates::TASK_CLASSES.contains(&c)
}

/// A new task.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskDraft {
    pub title: String,
    pub goal: String,
    pub acceptance: Vec<String>,
    pub role: Option<String>,
    /// A kind of role instead of a role: the first of that kind to take it
    /// keeps it.
    pub kind: Option<String>,
    pub class: Option<String>,
    pub priority: Option<u8>,
    pub files: Vec<String>,
    pub constraints: Vec<String>,
    /// The user's model choice for it.
    pub model: Option<ModelChoice>,
    /// The goal it is for (an open one of this board).
    pub goal_id: Option<u64>,
    /// The tasks it builds on: it starts once each of them is done.
    pub depends_on: Vec<u64>,
    /// The task it comes from: a worker's proposal comes from one it holds
    /// (by default the one it holds).
    pub parent: Option<u64>,
}

/// A draft without a class gets one from the scheduler's classifier (its
/// keyword rules, or Claude Haiku when you switched that on), when it finds
/// one: the router then gives the task its class's model (docs/ROUTING.md).
pub async fn classify_draft(state: &crate::state::AppState, draft: &mut TaskDraft) {
    if draft.class.as_deref().is_some_and(|c| !c.trim().is_empty()) {
        return;
    }
    let c = super::classify::classify_task(state, &draft.title, &draft.goal).await;
    if c.class == super::router::TaskClass::Other {
        return;
    }
    draft.class = serde_json::to_value(c.class)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string));
}

/// A change to a task. Absent fields are left alone.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskPatch {
    pub status: Option<TaskStatus>,
    /// A progress note (or, from the lead or the user, a note to the worker).
    pub note: Option<String>,
    /// Non-empty: blocked, with the reason; empty: no longer blocked.
    pub blocked: Option<String>,
    pub priority: Option<u8>,
    pub role: Option<String>,
    /// For any role of this kind instead of the one it names (nobody holds
    /// it then).
    pub kind: Option<String>,
    pub title: Option<String>,
    pub goal: Option<String>,
    pub acceptance: Option<Vec<String>>,
    pub files: Option<Vec<String>>,
    pub constraints: Option<Vec<String>>,
    pub class: Option<String>,
    /// With `status: todo`: the next run gets a stronger model or more
    /// effort (the escalation count rises).
    pub escalate: bool,
    /// The user's model choice (`{"model": null}`-like clearing is not
    /// offered: set another).
    pub model: Option<ModelChoice>,
    /// Another goal for it (an open one); 0 takes it out of its goal.
    pub goal_id: Option<u64>,
    /// What it builds on: the whole list (`[]` for nothing).
    pub depends_on: Option<Vec<u64>>,
    /// With `blocked`: what its holder (or the lead) needs to go on
    /// ([`NEEDS`]).
    pub need: Option<String>,
    /// The lead passes the task's question on to the user.
    pub ask_user: bool,
    /// What the lead or the user decided about it ([`Decision`]).
    pub ruling: Option<Ruling>,
}

impl TaskPatch {
    /// It clears the task's blocked text (`blocked: ""`): from the lead or
    /// the user, a worker's proposal accepted.
    pub fn unblocks(&self) -> bool {
        self.blocked
            .as_deref()
            .is_some_and(|b| clean(b, NOTE_MAX).is_empty())
    }
}

/// A new goal.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalDraft {
    pub title: String,
    pub brief: String,
    pub plan_ref: Option<String>,
    /// `planning` (the default) or `active`.
    pub status: Option<GoalStatus>,
}

/// A change to a goal. Absent fields are left alone; an empty `planRef` or
/// `report` takes it away.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalPatch {
    pub title: Option<String>,
    pub brief: Option<String>,
    pub status: Option<GoalStatus>,
    pub plan_ref: Option<String>,
    pub report: Option<String>,
    /// What the lead or the user decided about it ([`Decision`]).
    pub ruling: Option<Ruling>,
    /// The pull request its work went to, given when it is closed (done):
    /// an `https` address.
    pub pull_request: Option<String>,
}

/// A ruling as the lead or the user gives it, on a task or a goal: each
/// part is needed.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ruling {
    pub decided: String,
    pub why: String,
    pub cost_if_wrong: String,
}

impl Ruling {
    /// As the board keeps it; refused when a part is missing.
    fn cleaned(&self) -> Result<Self, BoardError> {
        let r = Self {
            decided: clean(&self.decided, ITEM_MAX),
            why: clean(&self.why, NOTE_MAX),
            cost_if_wrong: clean(&self.cost_if_wrong, ITEM_MAX),
        };
        if r.decided.is_empty() || r.why.is_empty() || r.cost_if_wrong.is_empty() {
            return Err(BoardError::Invalid(
                "A ruling says what was decided (decided), why (why) and what it costs if it \
                 is wrong (costIfWrong)."
                    .into(),
            ));
        }
        Ok(r)
    }

    /// How a history line says it.
    fn line(&self) -> String {
        format!(
            "{} (why: {}; if it is wrong: {})",
            self.decided, self.why, self.cost_if_wrong
        )
    }
}

/// Who may give a ruling: the lead or the user.
fn may_rule(actor: &Actor) -> Result<(), BoardError> {
    match actor.manages() {
        true => Ok(()),
        false => Err(BoardError::Denied(
            "Only the lead or the user records a ruling (ruling): say what you need with \
             task_update (blocked, need) instead."
                .into(),
        )),
    }
}

/// How a worker finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    #[default]
    Done,
    /// Done, with what its holder is not sure of: reviewed, whether or not
    /// the team reviews.
    DoneWithConcerns,
    Failed,
}

impl Board {
    pub fn new(project: &str) -> Self {
        Self {
            project: project.to_string(),
            next_id: 1,
            ..Default::default()
        }
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Result<&mut Task, BoardError> {
        self.tasks
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or(BoardError::NotFound(id))
    }

    /// Counts per status, of the work: a review task is part of the review
    /// of the task (or the goal) it reads, never counted on its own.
    pub fn counts(&self) -> BTreeMap<&'static str, usize> {
        let mut out: BTreeMap<&'static str, usize> =
            TaskStatus::ALL.iter().map(|s| (s.as_str(), 0)).collect();
        for t in self.tasks.iter().filter(|t| !t.is_review()) {
            *out.entry(t.status.as_str()).or_default() += 1;
        }
        out
    }

    /// The task a role should take next: `todo`, for that role or for its
    /// kind ([`Task::is_for`]), neither blocked nor waiting, never a review
    /// of its own work ([`may_take`]), highest priority first, then oldest.
    pub fn next_for(&self, role: &RoleRef) -> Option<&Task> {
        if self.gating(&role.id).is_some() {
            return None;
        }
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Todo && t.is_for(role))
            .filter(|t| !t.waits() && may_take(&self.tasks, t, &role.id))
            .min_by_key(|t| (t.priority, t.id))
    }

    /// The task of `role` whose gate runs (or waits to): its role takes no
    /// task meanwhile.
    pub fn gating(&self, role: &str) -> Option<u64> {
        self.tasks
            .iter()
            .find(|t| t.gate_pending() && t.role.as_deref() == Some(role))
            .map(|t| t.id)
    }

    /// What the tasks' waits depend on now.
    fn wait_facts(&self) -> WaitFacts {
        WaitFacts {
            planning: self.planning_goals(),
            status: self.tasks.iter().map(|t| (t.id, t.status)).collect(),
        }
    }

    /// The goals still planning.
    fn planning_goals(&self) -> HashSet<u64> {
        self.goals
            .iter()
            .filter(|g| g.status == GoalStatus::Planning)
            .map(|g| g.id)
            .collect()
    }

    /// Bring every task's wait in line with the board, after a change that
    /// may have set or cleared others' (a goal's plan approved or put back
    /// to planning, a task done, failed, cancelled or opened again): the
    /// tasks that changed, as Mother Claude's changes — `blocked` when one
    /// waits now (and `stuck` when a task it depends on ended without being
    /// done since), `unblocked` when one nobody holds may start.
    pub fn settle(&mut self, now: i64) -> Vec<Change> {
        let mut out = self.settle_gates(now);
        out.extend(self.settle_reviews(now));
        out.extend(self.settle_final_reviews(now));
        let facts = self.wait_facts();
        for task in &mut self.tasks {
            let had: Vec<u64> = task
                .wait
                .as_ref()
                .map(|w| w.ended.clone())
                .unwrap_or_default();
            let want = facts.wanted(task);
            if !set_wait(task, want, now) {
                continue;
            }
            let mut kinds = if task.wait.is_some() {
                vec![ChangeKind::Blocked]
            } else if task.status == TaskStatus::Todo {
                vec![ChangeKind::Unblocked]
            } else {
                Vec::new()
            };
            if task
                .wait
                .as_ref()
                .is_some_and(|w| w.ended.iter().any(|d| !had.contains(d)))
            {
                kinds.push(ChangeKind::Stuck);
            }
            out.push(Change {
                task: task.clone(),
                kinds,
                actor: Actor::System,
                before: task.status,
                held_by: None,
            });
        }
        out
    }

    /// The task a session holds (claimed or in progress), if any.
    pub fn held_by(&self, session: &str) -> Option<&Task> {
        self.tasks
            .iter()
            .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(session))
            .min_by_key(|t| (t.priority, t.id))
    }

    /// Create a task. A worker's is a proposal ([`WaitKind::Proposal`]): it
    /// comes from the task the worker holds, is never more urgent than that
    /// one, names no model, and waits until the lead or the user accepts it;
    /// a role has at most [`MAX_OPEN_PROPOSALS`] waiting.
    pub fn create(
        &mut self,
        draft: TaskDraft,
        actor: &Actor,
        roles: &[RoleRef],
        now: i64,
    ) -> Result<Change, BoardError> {
        let proposer = match actor {
            Actor::Session {
                session,
                role,
                lead: false,
            } => Some(self.proposer(session, role, &draft)?),
            _ => None,
        };
        let title = clean(&draft.title, TITLE_MAX);
        if title.is_empty() {
            return Err(BoardError::Invalid("A task needs a title.".into()));
        }
        let role = draft
            .role
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let kind = draft
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty());
        check_for_whom(roles, role, kind)?;
        if let Some(c) = &draft.class {
            if !valid_class(c) {
                return Err(BoardError::Invalid(format!(
                    "{c:?} is not a task class ({}).",
                    super::templates::TASK_CLASSES.join(", ")
                )));
            }
        }
        let priority = draft.priority.unwrap_or(2);
        if priority > 3 {
            return Err(BoardError::Invalid("Priority is 0 (highest) to 3.".into()));
        }
        // A proposal is never more urgent than the task it comes from.
        let priority = proposer
            .as_ref()
            .map_or(priority, |p| priority.max(p.priority));
        let goal_id = draft.goal_id.filter(|g| *g > 0);
        if let Some(g) = goal_id {
            self.open_goal(g)?;
        }
        // …and is for that task's goal, unless it names another.
        let goal_id = goal_id.or_else(|| proposer.as_ref().and_then(|p| p.goal));
        let parent = match (&proposer, draft.parent) {
            (Some(p), _) => Some(p.parent),
            (None, Some(p)) if self.get(p).is_none() => {
                return Err(BoardError::Invalid(format!(
                    "No task {p} on this board: a task comes from one already written (parent)."
                )))
            }
            (None, p) => p,
        };
        let id = self.next_id.max(1);
        let depends_on = self.check_depends(id, &draft.depends_on)?;
        self.next_id = id + 1;
        let by = actor.label();
        let mut task = Task {
            id,
            title,
            goal: clean(&draft.goal, GOAL_MAX),
            acceptance: clean_list(&draft.acceptance, ITEMS_MAX, ITEM_MAX),
            role: role.map(str::to_string),
            kind: kind.map(str::to_string),
            class: draft.class,
            goal_id,
            depends_on,
            parent,
            proposed_by: proposer.as_ref().map(|p| p.role.clone()),
            priority,
            status: TaskStatus::Todo,
            files: clean_list(&draft.files, FILES_MAX, ITEM_MAX),
            constraints: clean_list(&draft.constraints, ITEMS_MAX, ITEM_MAX),
            model_override: draft.model,
            created_at: now,
            updated_at: now,
            created_by: by.clone(),
            ..Default::default()
        };
        let created = match (&proposer, task.for_whom()) {
            (Some(p), Some(w)) => ("proposed", Some(format!("for {w}, from task {}", p.parent))),
            (Some(p), None) => ("proposed", Some(format!("from task {}", p.parent))),
            (None, w) => ("created", w.map(|w| format!("for {w}"))),
        };
        task.log(now, &by, created.0, created.1);
        let want = match proposer {
            Some(_) => Some(Wait::proposal()),
            None => self.wait_facts().wanted(&task),
        };
        set_wait(&mut task, want, now);
        self.tasks.push(task.clone());
        self.prune();
        Ok(Change {
            task,
            kinds: vec![ChangeKind::Created],
            actor: actor.clone(),
            before: TaskStatus::Todo,
            held_by: None,
        })
    }

    /// A routine's task (`super::routines`): created as Mother Claude's,
    /// tagged with the routine that filed it (`extra.routine`).
    pub fn create_for_routine(
        &mut self,
        draft: TaskDraft,
        routine: &str,
        roles: &[RoleRef],
        now: i64,
    ) -> Result<Change, BoardError> {
        let mut change = self.create(draft, &Actor::System, roles, now)?;
        let task = self.get_mut(change.task.id)?;
        task.extra
            .insert("routine".into(), Value::String(routine.to_string()));
        change.task = task.clone();
        Ok(change)
    }

    /// Where a worker's proposal comes from: the task `session` holds (the
    /// one `draft.parent` names, when it holds several), and whether its
    /// role may propose one more.
    fn proposer(
        &self,
        session: &str,
        role: &str,
        draft: &TaskDraft,
    ) -> Result<Proposer, BoardError> {
        let held: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(session))
            .collect();
        let parent =
            match (draft.parent, held.as_slice()) {
                (Some(p), held) => held.iter().copied().find(|t| t.id == p).ok_or_else(|| {
                    BoardError::Denied(format!(
                        "You do not hold task {p}: a worker proposes a task from the one it holds."
                    ))
                })?,
                (None, []) => return Err(BoardError::Denied(
                    "Only the lead writes tasks. A worker proposes one from the task it holds, \
                     and you hold none: write to the lead instead (team_send, to: \"lead\")."
                        .into(),
                )),
                (None, [one]) => *one,
                (None, several) => {
                    let ids: Vec<u64> = several.iter().map(|t| t.id).collect();
                    return Err(BoardError::Invalid(format!(
                        "You hold {}: name the one this comes from (parent).",
                        tasks_named(&ids)
                    )));
                }
            };
        let open = self
            .tasks
            .iter()
            .filter(|t| t.proposed_by.as_deref() == Some(role) && t.is_proposal())
            .count();
        if open >= MAX_OPEN_PROPOSALS {
            return Err(BoardError::Conflict(format!(
                "The {role} role has {open} proposals waiting for the lead: wait until it accepts \
                 or declines one."
            )));
        }
        if draft.model.is_some() {
            return Err(BoardError::Invalid(
                "A proposal names no model: the lead or the user chooses one when they accept it."
                    .into(),
            ));
        }
        Ok(Proposer {
            role: role.to_string(),
            parent: parent.id,
            priority: parent.priority,
            goal: parent.goal_id.filter(|g| self.open_goal(*g).is_ok()),
        })
    }

    /// A session takes a task of its role. Claiming the task it already
    /// holds is a no-op.
    pub fn claim(
        &mut self,
        id: u64,
        actor: &Actor,
        roles: &[RoleRef],
        now: i64,
    ) -> Result<Change, BoardError> {
        let (session, role) = match actor {
            Actor::Session { session, role, .. } => (session.clone(), role.clone()),
            _ => {
                return Err(BoardError::Denied(
                    "Only a role session claims tasks (assign the role instead).".into(),
                ))
            }
        };
        let own_work = self
            .get(id)
            .is_some_and(|t| !may_take(&self.tasks, t, &role));
        // While its gate runs, a role takes nothing: its worktree stays as
        // the gate reads it.
        let gating = self.gating(&role);
        // While a task of its role is in review, a role takes only reviews.
        let in_review = match self.get(id).is_some_and(Task::is_review) {
            true => None,
            false => self
                .tasks
                .iter()
                .find(|t| t.id != id && t.stage().is_some() && t.role.as_deref() == Some(&role))
                .map(|t| t.id),
        };
        let task = self.get_mut(id)?;
        if task.status.held() && task.claimed_by.as_deref() == Some(session.as_str()) {
            return Ok(Change {
                task: task.clone(),
                kinds: Vec::new(),
                actor: actor.clone(),
                before: task.status,
                held_by: Some(session),
            });
        }
        if task.status != TaskStatus::Todo {
            return Err(BoardError::Conflict(format!(
                "Task {id} is {}, not todo: it cannot be claimed.",
                task.status.as_str()
            )));
        }
        match (&task.role, &task.kind) {
            (Some(r), _) if *r != role => {
                return Err(BoardError::Denied(format!(
                    "Task {id} is for the {r} role, not {role}."
                )));
            }
            (None, Some(k))
                if roles
                    .iter()
                    .find(|x| x.id == role)
                    .and_then(|x| x.kind.as_deref())
                    != Some(k.as_str()) =>
            {
                return Err(BoardError::Denied(format!(
                    "Task {id} is for a role of kind {k}, which the {role} role is not."
                )));
            }
            _ => {}
        }
        if own_work {
            return Err(BoardError::Denied(format!(
                "Task {id} reviews work your role did: a role never reviews its own work."
            )));
        }
        if let Some(w) = gating {
            return Err(BoardError::Conflict(format!(
                "Task {w}'s gate runs in your worktree: you take no task until it ends (a \
                 failure comes back to you with its output)."
            )));
        }
        if let Some(w) = in_review {
            return Err(BoardError::Conflict(format!(
                "Task {w} of your role is in review: you take no new task until its verdict \
                 (your next commits would land in its diff), only a review."
            )));
        }
        if task.wants_fresh() {
            return Err(BoardError::Conflict(format!(
                "Task {id} was sent back {}: a new session of its role takes it over, on a \
                 stronger model. Mother Claude starts it.",
                times(task.review.as_ref().map_or(0, |r| r.round))
            )));
        }
        if task.waits() {
            return Err(BoardError::Conflict(format!(
                "Task {id} is blocked: {}",
                task.blocked
                    .clone()
                    .or_else(|| task.wait.as_ref().map(Wait::text))
                    .unwrap_or_default()
            )));
        }
        let before = task.status;
        task.status = TaskStatus::Claimed;
        task.claimed_by = Some(session.clone());
        task.started_at.get_or_insert(now);
        task.round_started_at = Some(now);
        if task.role.is_none() {
            // As an assignment: its kind's role that took it keeps it.
            task.role = Some(role.clone());
            task.log(now, SYSTEM, "role", Some(role.clone()));
        }
        let by = actor.label();
        task.log(now, &by, "claimed", None);
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::Claimed],
            actor: actor.clone(),
            before,
            held_by: None,
        })
    }

    /// Mother Claude hands a task to the session of `role` it starts (or
    /// wakes) for it: claimed for that session. A task for a kind keeps the
    /// role that takes it. A task given to another role since it was read
    /// is not handed out.
    pub fn assign(
        &mut self,
        id: u64,
        session: &str,
        role: &RoleRef,
        now: i64,
    ) -> Result<Change, BoardError> {
        let own_work = self
            .get(id)
            .is_some_and(|t| !may_take(&self.tasks, t, &role.id));
        let task = self.get_mut(id)?;
        if task.status != TaskStatus::Todo {
            return Err(BoardError::Conflict(format!(
                "Task {id} is {}, not todo.",
                task.status.as_str()
            )));
        }
        if own_work {
            return Err(BoardError::Conflict(format!(
                "Task {id} reviews the {} role's own work: never handed to it.",
                role.id
            )));
        }
        let anyone = task.role.is_none() && task.kind.is_none();
        if !anyone && !task.is_for(role) {
            return Err(BoardError::Conflict(format!(
                "Task {id} is for {}, not the {} role.",
                task.for_whom().unwrap_or_default(),
                role.id
            )));
        }
        if task.waits() {
            return Err(BoardError::Conflict(format!(
                "Task {id} waits: {}",
                task.blocked
                    .clone()
                    .or_else(|| task.wait.as_ref().map(Wait::text))
                    .unwrap_or_default()
            )));
        }
        let before = task.status;
        task.status = TaskStatus::Claimed;
        task.claimed_by = Some(session.to_string());
        task.started_at.get_or_insert(now);
        task.round_started_at = Some(now);
        if task.role.is_none() {
            // Its kind's role that took it keeps it, for every later round.
            task.role = Some(role.id.clone());
            task.log(now, SYSTEM, "role", Some(role.id.clone()));
        }
        task.log(now, "Mother Claude", "assigned", Some(short_id(session)));
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::Claimed],
            actor: Actor::System,
            before,
            held_by: None,
        })
    }

    /// A role's new session takes over the task its last one held (a fork,
    /// a new conversation, a session on another computer) — only while that
    /// one still holds it: compare and swap. A copy read before the task
    /// went to another role or session, back to the board or to its end
    /// takes nothing back.
    pub fn rehold(&mut self, id: u64, from: &str, to: &str, now: i64) -> Result<(), BoardError> {
        let task = self.get_mut(id)?;
        if !task.status.held() || task.claimed_by.as_deref() != Some(from) {
            return Err(BoardError::Conflict(format!(
                "Task {id} is no longer held by session {}.",
                short_id(from)
            )));
        }
        if from != to {
            task.claimed_by = Some(to.to_string());
            task.log(now, SYSTEM, "taken over", Some(short_id(to)));
        }
        Ok(())
    }

    /// Record the model a task was handed over with.
    pub fn set_model(&mut self, id: u64, choice: ModelChoice, reason: &str, now: i64) {
        if let Ok(task) = self.get_mut(id) {
            let detail = match &choice.effort {
                Some(e) => format!("{} @ {e} ({reason})", choice.model),
                None => format!("{} ({reason})", choice.model),
            };
            if task.model.as_ref() != Some(&choice) {
                task.log(now, "Mother Claude", "model", Some(detail));
            }
            task.model = Some(choice);
            task.model_reason = Some(reason.chars().take(200).collect());
        }
    }

    /// Record what a role on another computer brought back for a task (its
    /// work as a branch here): the task's result names the branch once it
    /// is here. A role in place brought nothing: the task records where its
    /// work stands there, and its result names no branch (a branch of that
    /// computer is none here). The task as it is now, `None` when there is
    /// no such task.
    pub fn set_remote(&mut self, id: u64, work: RemoteWork, now: i64) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        let detail = match (&work.branch, &work.note) {
            (Some(b), _) if work.in_place => {
                format!("{b} on {}, where it stays", work.machine_name)
            }
            (Some(b), _) => format!("{b} from {}", work.machine_name),
            (None, Some(n)) => n.chars().take(200).collect(),
            (None, None) if work.in_place => format!("on {}, where it stays", work.machine_name),
            (None, None) => format!("from {}", work.machine_name),
        };
        if let (Some(b), Some(r), false) = (&work.branch, task.result.as_mut(), work.in_place) {
            r.branch = Some(b.clone());
        }
        // Its range here: from where its work began, as its first result
        // for this task said (a later round goes on from the same base;
        // one still on its way when the task was done brought no commit),
        // to the commit it brought back. That commit holds what the role
        // left uncommitted too. In place nothing came here.
        let tip = work.tip.clone().filter(|t| is_oid(t));
        match tip {
            Some(tip) if !work.in_place => {
                let first = task.remote.as_ref().is_none_or(|r| r.tip.is_none());
                let w = task.work.get_or_insert_with(Work::default);
                if first && w.base.is_none() {
                    w.base = work.base.clone().filter(|b| is_oid(b));
                }
                w.head = Some(tip);
                w.dirty = false;
                w.shared = false;
            }
            // In place it ends where that computer read its folder at the
            // task_done (what it left uncommitted there is not in the
            // commit); it started where that computer read it as the task
            // was handed out (`start_work`).
            Some(tip) => {
                let w = task.work.get_or_insert_with(Work::default);
                w.head = Some(tip);
                w.dirty = work.uncommitted;
            }
            None => {}
        }
        if task.remote.as_ref() != Some(&work) {
            task.log(now, "Mother Claude", "branch", Some(detail));
        }
        task.remote = Some(work);
        Some(task.clone())
    }

    /// Where the work of task `id` starts: `base`, read in its role's
    /// checkout for `session` as the task was handed to it (`shared`: a
    /// checkout other roles work in too). Kept only in the task's first
    /// round and only for the session that holds it: a later round goes
    /// on from the same base, and a task first handed out before Mother
    /// Claude kept one gets none rather than one that leaves its first
    /// rounds out. The task as it is now, `None` when nothing was kept.
    pub fn start_work(
        &mut self,
        id: u64,
        session: &str,
        base: Option<String>,
        shared: bool,
    ) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        let first = task.started_at.is_some() && task.started_at == task.round_started_at;
        let holds = task.status.held() && task.claimed_by.as_deref() == Some(session);
        // A review reads another task's work and makes none.
        if !first || !holds || task.work.is_some() || task.is_review() {
            return None;
        }
        let base = base.filter(|b| is_oid(b))?;
        task.work = Some(Work {
            base: Some(base),
            shared,
            ..Default::default()
        });
        Some(task.clone())
    }

    /// Where the work of task `id` ended, read in its role's checkout as it
    /// was finished: `head` (`None`: it could not be read), whether
    /// tracked files were left uncommitted there, and whether that
    /// checkout is shared. Where it started stays as it was. The task as
    /// it is now.
    pub fn end_work(
        &mut self,
        id: u64,
        head: Option<String>,
        dirty: bool,
        shared: bool,
    ) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        let w = task.work.get_or_insert_with(Work::default);
        w.head = head.filter(|h| is_oid(h));
        w.dirty = dirty;
        w.shared = shared;
        Some(task.clone())
    }

    /// Change a task in a team without review stages ([`Self::update_with`]).
    pub fn update(
        &mut self,
        id: u64,
        patch: TaskPatch,
        actor: &Actor,
        roles: &[RoleRef],
        now: i64,
    ) -> Result<Change, BoardError> {
        self.update_with(id, patch, actor, roles, &ReviewRule::plain(true), now)
    }

    /// Change a task. Everything that may refuse is asked first: a change
    /// that is refused changes nothing. With review stages (`rule`), a
    /// worker's task is done through them: the lead's own `done` only at
    /// the lead's stage when it is the last one, which is its approval; a
    /// review task ends only with its verdict (or cancelled).
    pub fn update_with(
        &mut self,
        id: u64,
        patch: TaskPatch,
        actor: &Actor,
        roles: &[RoleRef],
        rule: &ReviewRule,
        now: i64,
    ) -> Result<Change, BoardError> {
        let manages = actor.manages();
        let unblock = patch.unblocks();
        // A worker's proposal: the lead's or the user's unblock accepts it.
        let proposal = self.get(id).is_some_and(Task::is_proposal);
        // Its goal after this, checked before anything changes: a task moves
        // only into a goal that is open, and opens again only in one.
        let goal_refused = match (patch.goal_id, self.get(id)) {
            (Some(g), _) if g > 0 => self.open_goal(g).err(),
            (None, Some(t)) if t.status.ended() && patch.status.is_some_and(|s| !s.ended()) => t
                .goal_id
                .and_then(|g| self.goal(g))
                .filter(|g| g.status.ended())
                .map(|g| {
                    BoardError::Conflict(format!(
                        "Task {id} is for goal {}, which is {}: open the goal again first, or \
                         give the task another goal (goalId).",
                        g.id,
                        g.status.as_str()
                    ))
                }),
            _ => None,
        };
        // What it depends on after this, checked before anything changes.
        let depends = patch
            .depends_on
            .as_deref()
            .map(|d| self.check_depends(id, d));
        let facts = self.wait_facts();
        // A wait is Mother Claude's: unblocking clears only a reason somebody
        // gave, never the wait itself (approving the goal's plan does, the
        // tasks it depends on being done, or a change to either) — but for
        // a proposal's, which the unblock accepts.
        let wait_refused = self.get(id).and_then(|t| {
            let w = t
                .wait
                .as_ref()
                .filter(|w| matches!(w.kind, WaitKind::Goal | WaitKind::Deps))?;
            if !unblock || t.blocked.as_deref() != Some(w.text().as_str()) {
                return None;
            }
            let goal = match patch.goal_id {
                Some(0) => None,
                Some(g) => Some(g),
                None => t.goal_id,
            };
            let deps = match &depends {
                Some(Ok(d)) => d.as_slice(),
                _ => t.depends_on.as_slice(),
            };
            let status = patch.status.unwrap_or(t.status);
            let after = facts.wanted_for(status, false, goal, deps)?;
            Some(BoardError::Conflict(still_waits(id, &after)))
        });
        let task = self.get_mut(id)?;
        let before = task.status;
        let held_by = task.claimed_by.clone();
        let holder = actor.session().is_some() && actor.session() == task.claimed_by.as_deref();
        if !manages && !holder {
            return Err(BoardError::Denied(format!(
                "Task {id} is not yours: only the session that holds it, the lead or the user \
                 can change it."
            )));
        }
        // A review task is Mother Claude's: it follows its task's stage.
        if let Some(of) = task.review_of {
            if patch.role.is_some()
                || patch.kind.is_some()
                || patch.class.is_some()
                || patch.goal_id.is_some()
                || patch.depends_on.is_some()
            {
                return Err(BoardError::Denied(format!(
                    "Task {id} reviews task {of}: Mother Claude keeps who reviews it and for what. \
                     Change task {of}, or cancel this one (its stage then gets a new review task)."
                )));
            }
            if task.status != TaskStatus::Done
                && matches!(patch.status, Some(TaskStatus::Done | TaskStatus::Failed))
            {
                return Err(BoardError::Conflict(format!(
                    "Task {id} is a review of task {of}: it ends with its verdict (task_review \
                     {{\"id\": {of}, \"verdict\": …}}), or cancel it."
                )));
            }
        }
        // So is a goal's final review task: it follows its goal's review.
        if let Some(g) = task.review_of_goal {
            if patch.role.is_some()
                || patch.kind.is_some()
                || patch.class.is_some()
                || patch.goal_id.is_some()
                || patch.depends_on.is_some()
            {
                return Err(BoardError::Denied(format!(
                    "Task {id} is goal {g}'s final review: Mother Claude keeps who reviews it and \
                     for what. Cancel it, and its stage gets a new review task."
                )));
            }
            if task.status != TaskStatus::Done
                && matches!(patch.status, Some(TaskStatus::Done | TaskStatus::Failed))
            {
                return Err(BoardError::Conflict(format!(
                    "Task {id} is goal {g}'s final review: it ends with its verdict (task_review \
                     {{\"goal\": {g}, \"verdict\": …}}), or cancel it."
                )));
            }
        }
        let by = actor.label();
        let mut kinds = Vec::new();
        // What only the lead or the user may change.
        let managed = patch.priority.is_some()
            || patch.role.is_some()
            || patch.kind.is_some()
            || patch.title.is_some()
            || patch.goal.is_some()
            || patch.acceptance.is_some()
            || patch.constraints.is_some()
            || patch.class.is_some()
            || patch.model.is_some()
            || patch.goal_id.is_some()
            || patch.depends_on.is_some()
            || patch.escalate;
        if managed && !manages {
            return Err(BoardError::Denied(
                "Only the lead or the user changes a task's packet, priority, role or kind, \
                 goal, what it depends on or model."
                    .into(),
            ));
        }
        let ruling = match &patch.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        let depends = depends.transpose()?;
        if let Some(e) = goal_refused.or(wait_refused) {
            return Err(e);
        }
        // What it needs to go on: said by its holder or the lead, with its
        // question (blocked); passing a question on to the user is the
        // lead's.
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let asks = |b: &str| !clean(b, NOTE_MAX).is_empty();
        let need =
            match patch.need.as_deref().map(str::trim) {
                None => None,
                Some(_) if !holder && !lead => return Err(BoardError::Denied(
                    "Only the session that holds a task, or the lead, says what it needs (need)."
                        .into(),
                )),
                Some(n) if !NEEDS.contains(&n) => {
                    return Err(BoardError::Invalid(format!(
                        "{n:?} is not a need: context, decision or access."
                    )))
                }
                Some(_) if !patch.blocked.as_deref().is_some_and(asks) => {
                    return Err(BoardError::Invalid(
                        "Say what you need in blocked, with need.".into(),
                    ))
                }
                Some(n) => Some(n.to_string()),
            };
        if patch.ask_user {
            if !lead {
                return Err(BoardError::Denied(
                    "Only the lead passes a task's question on to the user (askUser).".into(),
                ));
            }
            // A question stands after this change: its holder's or the
            // lead's own, never a wait of Mother Claude's.
            let question = match patch.blocked.as_deref() {
                Some(b) => asks(b),
                None => {
                    task.blocked.is_some()
                        && task.wait.as_ref().is_none_or(|w| w.kind == WaitKind::Need)
                }
            };
            if !question {
                return Err(BoardError::Conflict(format!(
                    "Task {id} has no question to pass on to the user: a worker says what it \
                     needs with task_update (blocked, need)."
                )));
            }
        }
        if patch.priority.is_some_and(|p| p > 3) {
            return Err(BoardError::Invalid("Priority is 0 (highest) to 3.".into()));
        }
        let role = patch.role.as_deref().map(str::trim);
        let kind = patch.kind.as_deref().map(str::trim);
        check_for_whom(roles, role, kind)?;
        if let Some(c) = patch.class.as_ref().filter(|c| !valid_class(c)) {
            return Err(BoardError::Invalid(format!("{c:?} is not a task class.")));
        }
        let title = patch.title.as_deref().map(|t| clean(t, TITLE_MAX));
        if title.as_deref() == Some("") {
            return Err(BoardError::Invalid("A task needs a title.".into()));
        }
        // The move it makes: from todo when a new role takes it from whoever
        // held it, or it goes to any role of a kind.
        let reassigned = role.filter(|r| task.role.as_deref() != Some(*r));
        let to_kind = kind.filter(|k| task.role.is_some() || task.kind.as_deref() != Some(*k));
        let from = match reassigned.or(to_kind) {
            Some(_) if task.status.held() => TaskStatus::Todo,
            _ => task.status,
        };
        let to = patch.status.filter(|to| *to != from);
        if let Some(to) = to.filter(|to| !may_move(from, *to, manages)) {
            return Err(BoardError::Conflict(format!(
                "Task {id} cannot go from {} to {}{}.",
                from.as_str(),
                to.as_str(),
                if manages {
                    ""
                } else {
                    " (finish it with task_done)"
                }
            )));
        }
        if patch.escalate && patch.status.is_none() {
            return Err(BoardError::Invalid(
                "Escalate goes with sending the task back (status todo).".into(),
            ));
        }
        // While Mother Claude's gate runs on it, the lead accepts nothing:
        // its review opens once the gate passes (the user may).
        if lead && to == Some(TaskStatus::Done) && task.gate_pending() {
            return Err(BoardError::Conflict(gate_runs(task, false)));
        }
        // With stages, the lead accepts a worker's task only as the last of
        // them: its own `done` is then its approval.
        let lead_approves = lead
            && to == Some(TaskStatus::Done)
            && task.review_of.is_none()
            && match (rule.stages_for(task).last(), task.stage()) {
                (None, _) => false,
                (Some(last), Some(st)) if st.reviewer == Reviewer::Lead && last.id == st.stage => {
                    if st.needs_ruling && ruling.is_none() {
                        return Err(BoardError::Invalid(format!(
                            "A ruling is due on task {id}: it was sent back {}. Say what you \
                             decided, why, and what it costs if that is wrong (ruling) with it.",
                            times(st.round)
                        )));
                    }
                    true
                }
                (Some(_), Some(st)) => {
                    let how = match st.reviewer {
                        Reviewer::Lead if st.needs_ruling => format!(
                            "a ruling is due: give your verdict with one — task_review {{\"id\": \
                             {id}, \"verdict\": \"approve\" or \"changes\", \"ruling\": {{…}}}}"
                        ),
                        Reviewer::Lead => format!(
                            "approve it with task_review {{\"id\": {id}, \"verdict\": \"approve\"}}: \
                             it goes on to its next stage"
                        ),
                        _ => "its verdict decides. You can send it back (status todo) or cancel it"
                            .to_string(),
                    };
                    return Err(BoardError::Denied(format!(
                        "Task {id} is in review at stage {} ({}): {how}.",
                        st.stage,
                        st.who()
                    )));
                }
                (Some(_), None) => {
                    return Err(BoardError::Denied(format!(
                        "Task {id} is reviewed in stages: its holder finishes it with task_done, \
                         and it goes through them. You can send it back (status todo) or cancel \
                         it."
                    )))
                }
            };
        // Nothing is refused from here on. A proposal unblocked is accepted;
        // one that ends is declined.
        let accepting = proposal && manages && unblock && to.is_none();
        let declining = proposal && to.is_some_and(|s| s.ended());
        if let Some(p) = patch.priority.filter(|p| *p != task.priority) {
            task.log(
                now,
                &by,
                "priority",
                Some(format!("P{} → P{p}", task.priority)),
            );
            task.priority = p;
            kinds.push(ChangeKind::Reprioritised);
        }
        // Given to another role, a task sent back past its rounds goes to
        // that role's session as any task does.
        if reassigned.is_some() || to_kind.is_some() {
            if let Some(s) = task.review.as_mut() {
                s.fresh = false;
            }
        }
        if let Some(r) = reassigned {
            task.log(now, &by, "role", Some(r.to_string()));
            task.role = Some(r.to_string());
            // A role of another kind takes it for itself alone.
            let of_kind = roles
                .iter()
                .find(|x| x.id == r)
                .and_then(|x| x.kind.as_deref());
            if task.kind.is_some() && task.kind.as_deref() != of_kind {
                task.kind = None;
            }
            // Whoever held it no longer does.
            if task.status.held() {
                task.status = TaskStatus::Todo;
                task.claimed_by = None;
            }
            kinds.push(ChangeKind::Reassigned);
        }
        if let Some(k) = to_kind {
            task.log(now, &by, "kind", Some(k.to_string()));
            task.kind = Some(k.to_string());
            task.role = None;
            if task.status.held() {
                task.status = TaskStatus::Todo;
                task.claimed_by = None;
            }
            kinds.push(ChangeKind::Reassigned);
        }
        if let Some(c) = &patch.class {
            task.class = Some(c.clone());
            kinds.push(ChangeKind::Edited);
        }
        if let Some(g) = patch.goal_id {
            let g = (g > 0).then_some(g);
            if g != task.goal_id {
                task.log(
                    now,
                    &by,
                    "goal",
                    Some(g.map_or_else(|| "none".to_string(), |g| format!("goal {g}"))),
                );
                task.goal_id = g;
                kinds.push(ChangeKind::Edited);
            }
        }
        if let Some(d) = depends.filter(|d| *d != task.depends_on) {
            let what = match d.is_empty() {
                true => "nothing".to_string(),
                false => format!("on {}", tasks_named(&d)),
            };
            task.log(now, &by, "depends", Some(what));
            task.depends_on = d;
            kinds.push(ChangeKind::Edited);
        }
        let mut edited = false;
        if let Some(t) = title {
            task.title = t;
            edited = true;
        }
        if let Some(g) = &patch.goal {
            task.goal = clean(g, GOAL_MAX);
            edited = true;
        }
        if let Some(a) = &patch.acceptance {
            task.acceptance = clean_list(a, ITEMS_MAX, ITEM_MAX);
            edited = true;
        }
        if let Some(c) = &patch.constraints {
            task.constraints = clean_list(c, ITEMS_MAX, ITEM_MAX);
            edited = true;
        }
        if let Some(f) = &patch.files {
            task.files = clean_list(f, FILES_MAX, ITEM_MAX);
            edited = true;
        }
        if let Some(m) = &patch.model {
            task.model_override = Some(m.clone());
            task.log(
                now,
                &by,
                "model",
                Some(format!("{} (set by {by})", m.model)),
            );
            edited = true;
        }
        if edited {
            task.log(now, &by, "edited", None);
            kinds.push(ChangeKind::Edited);
        }
        if accepting {
            // What it waits for now follows (below): its goal's plan, or the
            // tasks it depends on.
            task.blocked = None;
            task.wait = None;
            task.log(now, &by, "accepted", None);
            kinds.push(ChangeKind::Accepted);
        } else if let Some(b) = &patch.blocked {
            let b = clean(b, NOTE_MAX);
            if b.is_empty() {
                if task.blocked.take().is_some() {
                    task.log(now, &by, "unblocked", None);
                    kinds.push(ChangeKind::Unblocked);
                    // The answer to what it needed ends the need.
                    if task.wait.as_ref().is_some_and(|w| w.kind == WaitKind::Need) {
                        task.wait = None;
                        kinds.push(ChangeKind::Answered);
                    }
                }
            } else {
                task.log(now, &by, "blocked", Some(b.clone()));
                task.blocked = Some(b);
                kinds.push(ChangeKind::Blocked);
            }
        }
        // What it needs, and whether the user answers it: a new need is a
        // new question; access only the user gives.
        if need.is_some() || patch.ask_user {
            let mut w = match &need {
                Some(n) => Wait::need(Some(n), n == ACCESS),
                None => task
                    .wait
                    .clone()
                    .filter(|w| w.kind == WaitKind::Need)
                    .unwrap_or_else(|| Wait::need(None, false)),
            };
            let asked_before = need.is_none() && w.ask_user;
            if let Some(n) = &need {
                task.log(now, &by, "needs", Some(n.clone()));
                kinds.push(ChangeKind::Needs);
            }
            w.ask_user |= patch.ask_user;
            if w.ask_user && !asked_before {
                task.log(now, &by, "asked", Some("the user".into()));
                kinds.push(ChangeKind::AskedUser);
            }
            task.wait = Some(w);
        }
        if let Some(n) = &patch.note {
            let n = clean(n, NOTE_MAX);
            if !n.is_empty() {
                task.progress.push(Note {
                    at: now,
                    by: by.clone(),
                    text: n,
                });
                if task.progress.len() > MAX_NOTES {
                    let excess = task.progress.len() - MAX_NOTES;
                    task.progress.drain(..excess);
                }
                task.updated_at = now;
                kinds.push(ChangeKind::Note);
            }
        }
        if let Some(to) = to {
            task.status = to;
            task.log(
                now,
                &by,
                "status",
                Some(format!("{} → {}", from.as_str(), to.as_str())),
            );
            match to {
                TaskStatus::InProgress => kinds.push(ChangeKind::Started),
                TaskStatus::Todo => {
                    task.claimed_by = None;
                    task.ended_at = None;
                    if from.ended() || from == TaskStatus::Review {
                        kinds.push(ChangeKind::Reopened);
                    }
                    // Sent back from its review, done again it resumes at
                    // the stage that sent it (a round on); reopened once it
                    // ended, it goes through every stage again.
                    if let Some(st) = task.review.as_mut() {
                        if from == TaskStatus::Review || from.ended() {
                            st.child = None;
                            st.needs_ruling = false;
                        }
                        if from.ended() {
                            st.stage.clear();
                            st.fresh = false;
                        }
                    }
                    if patch.escalate {
                        task.escalations = task.escalations.saturating_add(1);
                        task.log(
                            now,
                            &by,
                            "escalated",
                            Some(format!("step {}", task.escalations)),
                        );
                        kinds.push(ChangeKind::Escalated);
                    }
                }
                TaskStatus::Done => {
                    task.ended_at = Some(now);
                    task.blocked = None;
                    kinds.push(ChangeKind::Done);
                    if lead_approves {
                        let st = task.review.clone().unwrap_or_default();
                        let v = Verdict {
                            at: now,
                            by: by.clone(),
                            stage: st.stage,
                            round: st.round,
                            verdict: VerdictKind::Approve,
                            summary: patch
                                .note
                                .as_deref()
                                .map(|n| clean(n, NOTE_MAX))
                                .unwrap_or_default(),
                            head: task.work.as_ref().and_then(|w| w.head.clone()),
                            ..Default::default()
                        };
                        task.log(now, &by, "verdict", Some(verdict_line(&v)));
                        keep_verdict(task, v);
                        kinds.push(ChangeKind::Reviewed);
                    }
                }
                TaskStatus::Failed => {
                    task.ended_at = Some(now);
                    kinds.push(ChangeKind::Failed);
                }
                TaskStatus::Cancelled => {
                    task.ended_at = Some(now);
                    task.claimed_by = None;
                    kinds.push(ChangeKind::Cancelled);
                }
                _ => {}
            }
            if declining {
                kinds.push(ChangeKind::Declined);
            }
        }
        let decision = ruling.map(|r| {
            task.log(now, &by, "ruling", Some(r.line()));
            kinds.push(ChangeKind::Ruled);
            Decision::of(r, now, &by, Some(id), task.goal_id)
        });
        // What it waits for now: its goal, what it depends on, its status,
        // its blocked text may have changed.
        let want = facts.wanted(task);
        set_wait(task, want, now);
        let change = Change {
            task: task.clone(),
            kinds,
            actor: actor.clone(),
            before,
            held_by,
        };
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(change)
    }

    /// Keep a ruling, and only the last [`MAX_DECISIONS`].
    fn record(&mut self, d: Decision) {
        self.decisions.push(d);
        if self.decisions.len() > MAX_DECISIONS {
            let excess = self.decisions.len() - MAX_DECISIONS;
            self.decisions.drain(..excess);
        }
    }

    /// The rulings, oldest first: those on `goal` (given on it or on a task
    /// of it then) and on `task`, when named.
    pub fn decisions_for(&self, goal: Option<u64>, task: Option<u64>) -> Vec<&Decision> {
        self.decisions
            .iter()
            .filter(|d| goal.is_none_or(|g| d.goal == Some(g)))
            .filter(|d| task.is_none_or(|t| d.task == Some(t)))
            .collect()
    }

    /// The holder (or the lead) finishes a task in a team without review
    /// stages ([`Self::finish_with`]): `review` when the team reviews and a
    /// worker finished it, else `done`; or `failed`.
    pub fn finish(
        &mut self,
        id: u64,
        report: TaskReport,
        outcome: Outcome,
        review: bool,
        actor: &Actor,
        now: i64,
    ) -> Result<Change, BoardError> {
        self.finish_with(id, report, outcome, &ReviewRule::plain(review), actor, now)
    }

    /// The holder (or the lead) finishes a task: `failed`, or `review` —
    /// in the first stage that takes it (`rule`), or back in the stage that
    /// sent it back; a worker's done with concerns, or done in a team that
    /// reviews without stages, waits for the lead — else `done`. A review
    /// task is never finished: its verdict ends it ([`Self::review`]).
    pub fn finish_with(
        &mut self,
        id: u64,
        report: TaskReport,
        outcome: Outcome,
        rule: &ReviewRule,
        actor: &Actor,
        now: i64,
    ) -> Result<Change, BoardError> {
        let task = self.get_mut(id)?;
        if let Some(of) = task.review_of {
            return Err(BoardError::Conflict(format!(
                "Task {id} is a review of task {of}: give your verdict with task_review \
                 {{\"id\": {of}, \"verdict\": \"approve\"}} — or \"changes\", with your \
                 findings — instead."
            )));
        }
        if let Some(g) = task.review_of_goal {
            return Err(BoardError::Conflict(format!(
                "Task {id} is goal {g}'s final review: give your verdict with task_review \
                 {{\"goal\": {g}, \"verdict\": \"approve\"}} — or \"changes\", with your \
                 findings — instead."
            )));
        }
        let before = task.status;
        let held_by = task.claimed_by.clone();
        let holder = actor.session().is_some() && actor.session() == task.claimed_by.as_deref();
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        if !holder && !lead {
            return Err(BoardError::Denied(format!(
                "Task {id} is held by another session (or nobody): claim it first."
            )));
        }
        if !(task.status.held() || (lead && task.status == TaskStatus::Todo)) {
            return Err(BoardError::Conflict(format!(
                "Task {id} is {}: there is nothing to finish.",
                task.status.as_str()
            )));
        }
        let summary = clean(&report.summary, SUMMARY_MAX);
        if summary.is_empty() {
            return Err(BoardError::Invalid(
                "Say what was done (or why it failed) in the summary.".into(),
            ));
        }
        let concerns = clean_list(&report.concerns, MAX_CONCERNS, ITEM_MAX);
        // Concerns said are concerns reviewed.
        let outcome = match outcome {
            Outcome::Done if !concerns.is_empty() => Outcome::DoneWithConcerns,
            o => o,
        };
        if outcome == Outcome::DoneWithConcerns && concerns.is_empty() {
            return Err(BoardError::Invalid(
                "Say what concerns you (concerns) when you finish with concerns.".into(),
            ));
        }
        let mut evidence: Vec<Evidence> = report
            .evidence
            .iter()
            .filter_map(Evidence::cleaned)
            .collect();
        if evidence.len() > MAX_EVIDENCE {
            evidence.drain(..evidence.len() - MAX_EVIDENCE);
        }
        // The stages that take it: none for the lead's own task.
        let stages = rule.stages_for(task);
        let to = match outcome {
            Outcome::Failed => TaskStatus::Failed,
            // A worker's task goes through the stages, also when the lead
            // finishes it.
            _ if !stages.is_empty() => TaskStatus::Review,
            // A worker's concerns are reviewed, whether or not the team
            // reviews.
            Outcome::DoneWithConcerns if !lead => TaskStatus::Review,
            Outcome::Done if rule.reviews && !lead => TaskStatus::Review,
            Outcome::Done | Outcome::DoneWithConcerns => TaskStatus::Done,
        };
        // Mother Claude's gate comes first: its pass leads on to where the
        // task was going (`then_done`).
        let gate = match outcome {
            Outcome::Failed => None,
            _ => rule.gates(task).map(|g| g.cmd.clone()),
        };
        let then_done = gate.is_some() && to == TaskStatus::Done;
        let to = match then_done {
            true => TaskStatus::Review,
            false => to,
        };
        let with = match outcome {
            Outcome::DoneWithConcerns => " (with concerns)",
            _ => "",
        };
        task.result = Some(TaskReport {
            summary,
            branch: report
                .branch
                .map(|b| clean(&b, 200))
                .filter(|b| !b.is_empty()),
            changed_files: clean_list(&report.changed_files, FILES_MAX, ITEM_MAX),
            // Its own claim, unless Mother Claude's run decides.
            gate_passed: report.gate_passed.filter(|_| gate.is_none()),
            concerns,
            evidence,
        });
        let by = actor.label();
        task.log(
            now,
            &by,
            "status",
            Some(format!("{} → {}{with}", task.status.as_str(), to.as_str())),
        );
        task.status = to;
        task.blocked = None;
        set_wait(task, None, now);
        if to == TaskStatus::Review && !stages.is_empty() {
            // Sent back before, it resumes at the stage that sent it.
            let at = task
                .review
                .as_ref()
                .and_then(|st| stages.iter().position(|s| s.id == st.stage))
                .unwrap_or(0);
            let round = task
                .review
                .as_ref()
                .map_or(1, |st| st.round.saturating_add(1));
            let state = rule.state(stages[at], task, round);
            task.log(now, SYSTEM, "stage", Some(stage_line(&state)));
            task.review = Some(state);
        }
        let kind = match to {
            TaskStatus::Review => ChangeKind::Review,
            TaskStatus::Failed => {
                task.ended_at = Some(now);
                ChangeKind::Failed
            }
            _ => {
                task.ended_at = Some(now);
                ChangeKind::Done
            }
        };
        let mut kinds = vec![kind];
        if let Some(cmd) = gate {
            let g = GateRun::after(task.gate.as_ref(), cmd, then_done, now);
            let line = format!("run {} waits for its turn", g.run);
            task.gate = Some(g);
            task.log(now, SYSTEM, "gate", Some(line));
            kinds.push(ChangeKind::GateQueued);
        }
        Ok(Change {
            task: task.clone(),
            kinds,
            actor: actor.clone(),
            before,
            held_by,
        })
    }

    /// Mother Claude opens the review task of task `id`'s stage, when a
    /// role or a kind reviews there and none is open (docs/TEAMS.md "Review
    /// stages"): a task of class `review` for that role or kind, in the
    /// task's goal and at its priority, saying what the stage looks at. The
    /// changes: the review task, then the task that names it — none when
    /// there is nothing to open.
    pub fn open_review(&mut self, id: u64, rule: &ReviewRule, now: i64) -> Vec<Change> {
        let Some(work) = self.get(id) else {
            return Vec::new();
        };
        // Its gate first: the review opens once the gate let it through.
        if work.gate_pending() {
            return Vec::new();
        }
        let Some(st) = work
            .stage()
            .filter(|s| matches!(s.reviewer, Reviewer::Role | Reviewer::Kind) && s.child.is_none())
            .cloned()
        else {
            return Vec::new();
        };
        let Some(by) = st.by.clone() else {
            return Vec::new();
        };
        let focus = looks_at(rule.stages.iter().find(|s| s.id == st.stage));
        let whose = work
            .for_whom()
            .map(|w| format!(" ({w})"))
            .unwrap_or_default();
        let round = match st.round {
            0 | 1 => String::new(),
            r => format!(", round {r}"),
        };
        let gate = match work.gate.as_ref() {
            Some(g) if g.state == GateState::Passed => {
                format!(
                    " Mother Claude ran the gate on it (`{}`): it passed.",
                    g.cmd
                )
            }
            Some(g) => format!(
                " Mother Claude's run of the gate (`{}`) {}.",
                g.cmd,
                g.line()
            ),
            None => String::new(),
        };
        let child_id = self.next_id.max(1);
        let mut child = Task {
            id: child_id,
            title: clean(&format!("Review task {id}: {}", work.title), TITLE_MAX),
            goal: format!(
                "Review the work of task {id}{whose} at stage {}{round}: does it do what its \
                 packet asks, and is it right?{focus}{gate} Give your verdict with task_review.",
                st.stage
            ),
            role: (st.reviewer == Reviewer::Role).then(|| by.clone()),
            kind: (st.reviewer == Reviewer::Kind).then(|| by.clone()),
            class: Some("review".into()),
            goal_id: work.goal_id,
            priority: work.priority,
            status: TaskStatus::Todo,
            review_of: Some(id),
            created_at: now,
            updated_at: now,
            created_by: SYSTEM.to_string(),
            ..Default::default()
        };
        child.log(
            now,
            SYSTEM,
            "created",
            Some(format!(
                "for {}, to review task {id} at stage {}",
                child.for_whom().unwrap_or_default(),
                st.stage
            )),
        );
        let want = self.wait_facts().wanted(&child);
        set_wait(&mut child, want, now);
        self.next_id = child_id + 1;
        self.tasks.push(child.clone());
        let Ok(work) = self.get_mut(id) else {
            return Vec::new();
        };
        if let Some(s) = work.review.as_mut() {
            s.child = Some(child_id);
        }
        work.updated_at = now;
        let work = Change {
            task: work.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: TaskStatus::Review,
            held_by: None,
        };
        self.prune();
        vec![
            Change {
                task: child,
                kinds: vec![ChangeKind::Created],
                actor: Actor::System,
                before: TaskStatus::Todo,
                held_by: None,
            },
            work,
        ]
    }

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
        g.state = match end.state {
            GateState::Queued | GateState::Running => GateState::Error,
            s => s,
        };
        g.ended_at = Some(now);
        g.exit = end.exit;
        g.tail = tail_of(&end.tail, EVIDENCE_TAIL_MAX);
        g.note = end
            .note
            .map(|n| clean(&n, NOTE_MAX))
            .filter(|n| !n.is_empty());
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
                    r.evidence.push(Evidence {
                        cmd: clean(&g.cmd, CMD_MAX),
                        exit: g.exit,
                        tail: g.tail.clone(),
                        verified: true,
                        extra: BTreeMap::new(),
                    });
                    if r.evidence.len() > MAX_EVIDENCE {
                        let excess = r.evidence.len() - MAX_EVIDENCE;
                        r.evidence.drain(..excess);
                    }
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

    /// Somebody asks for task `id`'s gate to run again (`cmd`, as its team
    /// runs it): a task in review whose gate does not run now. A pass leads
    /// where the last run's would have.
    pub fn gate_again(
        &mut self,
        id: u64,
        cmd: &str,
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
        let g = GateRun::after(task.gate.as_ref(), cmd.to_string(), then_done, now);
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
    fn settle_gates(&mut self, now: i64) -> Vec<Change> {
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

    /// A session took task `id` after it was sent back past its role's
    /// rounds ([`ReviewState::fresh`]): `step` when it is a new session of
    /// the role, the escalation it runs at (one above what the role's
    /// conversation would run at: kept as the task's own); `None` when the
    /// role's session is one Mother Claude does not start, which goes on
    /// with it. `None` back: not such a task, or `session` does not hold
    /// it.
    pub fn took_fresh(
        &mut self,
        id: u64,
        session: &str,
        step: Option<u8>,
        now: i64,
    ) -> Option<Change> {
        let task = self.get_mut(id).ok()?;
        if !task.status.held() || task.claimed_by.as_deref() != Some(session) {
            return None;
        }
        task.review.as_mut().filter(|s| s.fresh)?.fresh = false;
        match step {
            Some(step) => {
                task.escalations = task.escalations.max(step);
                let line = format!(
                    "step {}: a new session of its role took it",
                    task.escalations
                );
                task.log(now, SYSTEM, "escalated", Some(line));
            }
            None => task.log(
                now,
                SYSTEM,
                "fresh",
                Some("its role's session is one Mother Claude does not start: it goes on".into()),
            ),
        }
        task.updated_at = now;
        Some(Change {
            task: task.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: task.status,
            held_by: Some(session.to_string()),
        })
    }

    /// A verdict on the work of task `id` (the task, or a review task of
    /// it) at the stage it waits at (docs/TEAMS.md "Review stages"): from
    /// the session that holds its open review task, from the lead at the
    /// lead's stage, from the user at the lead's or the user's — and, in a
    /// team without stages, from the lead or the user. Approve: the next
    /// stage that takes it, or done. Changes: back to its role with the
    /// findings, one round more; done again, it resumes at this stage. In
    /// the role's last round (`rule.rounds()`) and the new sessions' but
    /// the last, a new session of the role takes it ([`ReviewState::fresh`]);
    /// after those a reviewer's changes leave it here for the lead's ruling
    /// ([`ReviewState::needs_ruling`]), and the lead's verdict then — or its
    /// changes past those rounds — carries a ruling. Each verdict is kept
    /// with where its work ended ([`Verdict::head`]). The changes: the
    /// review task its holder closed, then the task.
    pub fn review(
        &mut self,
        id: u64,
        draft: VerdictDraft,
        actor: &Actor,
        rule: &ReviewRule,
        now: i64,
    ) -> Result<Vec<Change>, BoardError> {
        let named = self.get(id).ok_or(BoardError::NotFound(id))?;
        if let Some(g) = named.review_of_goal {
            return Err(BoardError::Conflict(format!(
                "Task {id} is goal {g}'s final review: give the verdict on the goal (task_review \
                 {{\"goal\": {g}, …}})."
            )));
        }
        let wid = named.review_of.unwrap_or(id);
        let work = self.get(wid).ok_or(BoardError::NotFound(wid))?.clone();
        if work.status != TaskStatus::Review {
            return Err(BoardError::Conflict(format!(
                "Task {wid} is {}: it does not wait for a review.",
                work.status.as_str()
            )));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let user = matches!(actor, Actor::User(_));
        if work.gate_pending() {
            return Err(BoardError::Conflict(gate_runs(&work, user)));
        }
        let state = work.review.clone();
        let child = state
            .as_ref()
            .and_then(|s| s.child)
            .and_then(|c| self.get(c))
            .filter(|c| !c.status.ended())
            .cloned();
        // Who may give it.
        let mut closes = None;
        match &state {
            Some(st) if matches!(st.reviewer, Reviewer::Role | Reviewer::Kind) => {
                let holds = child.as_ref().is_some_and(|c| {
                    c.status.held()
                        && actor.session().is_some()
                        && c.claimed_by.as_deref() == actor.session()
                });
                if !holds {
                    return Err(BoardError::Denied(match &child {
                        Some(c) if lead || user => format!(
                            "Task {wid} is at review stage {} with {} (review task {}): its \
                             verdict decides. You can send the task back (status todo){} or \
                             cancel it.",
                            st.stage,
                            st.who(),
                            c.id,
                            if user {
                                ", accept it outright (status done)"
                            } else {
                                ""
                            }
                        ),
                        Some(c) => format!(
                            "Task {wid}'s review at stage {} is task {}, which you do not hold.",
                            st.stage, c.id
                        ),
                        None => format!(
                            "Task {wid} waits for its review task at stage {} ({}): Mother \
                             Claude opens it.",
                            st.stage,
                            st.who()
                        ),
                    }));
                }
                closes = child;
            }
            Some(st) if st.reviewer == Reviewer::Lead => {
                if !lead && !user {
                    return Err(BoardError::Denied(match st.needs_ruling {
                        true => format!(
                            "Task {wid} waits for the lead's ruling at stage {}: it was sent back \
                             {}.",
                            st.stage,
                            times(st.round)
                        ),
                        false => format!(
                            "Task {wid} waits for the lead's review at stage {}.",
                            st.stage
                        ),
                    }));
                }
            }
            Some(st) => {
                if !user {
                    return Err(BoardError::Denied(format!(
                        "Task {wid} waits for your user's review at stage {}: they give the \
                         verdict on the board.",
                        st.stage
                    )));
                }
            }
            None => {
                if !lead && !user {
                    return Err(BoardError::Denied(format!(
                        "Task {wid} waits for the lead's review."
                    )));
                }
            }
        }
        let (verdict, spec, findings, cannot_verify) = draft.checked()?;
        let ruling = match &draft.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        // Past its role's rounds and the new sessions', the work goes back
        // only on a ruling: the lead's verdict carries one (yours may).
        let round = state.as_ref().map_or(0, |s| s.round);
        let past = state.is_some() && rule.ruling_after(round);
        let ruling_due = state.as_ref().is_some_and(|s| s.needs_ruling)
            || past && verdict == VerdictKind::Changes;
        if lead && ruling_due && ruling.is_none() {
            return Err(BoardError::Invalid(format!(
                "A ruling is due on task {wid}: its review is in round {round}, after {} rounds \
                 with its role's session and {} with new sessions. Give your verdict with a \
                 ruling — what you decided, why, and what it costs if that is wrong (\"ruling\": \
                 {{\"decided\": …, \"why\": …, \"costIfWrong\": …}}).",
                rule.rounds(),
                super::templates::FRESH_ROUNDS
            )));
        }
        let by_reviewer = closes.is_some();
        // Nothing is refused from here on.
        let by = actor.label();
        let stages = rule.stages_for(&work);
        let next = state.as_ref().and_then(|st| {
            let at = stages.iter().position(|s| s.id == st.stage)?;
            stages.get(at + 1).map(|s| rule.state(s, &work, st.round))
        });
        let v = Verdict {
            at: now,
            by: by.clone(),
            stage: state.as_ref().map(|s| s.stage.clone()).unwrap_or_default(),
            round: state.as_ref().map_or(0, |s| s.round),
            verdict,
            spec,
            summary: clean(&draft.summary, NOTE_MAX),
            findings,
            cannot_verify,
            head: work.work.as_ref().and_then(|w| w.head.clone()),
            extra: BTreeMap::new(),
        };
        let mut out = Vec::new();
        if let Some(c) = closes {
            let ct = self.get_mut(c.id)?;
            let before = ct.status;
            ct.status = TaskStatus::Done;
            ct.ended_at = Some(now);
            ct.blocked = None;
            ct.result = Some(TaskReport {
                summary: verdict_summary(&v),
                ..Default::default()
            });
            ct.log(
                now,
                &by,
                "status",
                Some(format!("{} → done", before.as_str())),
            );
            set_wait(ct, None, now);
            out.push(Change {
                task: ct.clone(),
                kinds: vec![ChangeKind::Done],
                actor: actor.clone(),
                before,
                held_by: c.claimed_by.clone(),
            });
        }
        let facts = self.wait_facts();
        let task = self.get_mut(wid)?;
        let before = task.status;
        let held_by = task.claimed_by.clone();
        task.log(now, &by, "verdict", Some(verdict_line(&v)));
        keep_verdict(task, v);
        let mut kinds = vec![ChangeKind::Reviewed];
        match (verdict, next) {
            (VerdictKind::Approve, Some(st)) => {
                task.log(now, SYSTEM, "stage", Some(stage_line(&st)));
                task.review = Some(st);
                kinds.push(ChangeKind::Review);
            }
            (VerdictKind::Approve, None) => {
                task.status = TaskStatus::Done;
                task.ended_at = Some(now);
                task.blocked = None;
                if let Some(s) = task.review.as_mut() {
                    s.child = None;
                    s.needs_ruling = false;
                }
                task.log(now, &by, "status", Some("review → done".into()));
                kinds.push(ChangeKind::Done);
            }
            (VerdictKind::Changes, _) => {
                send_back(task, rule, past && by_reviewer, &by, now, &mut kinds);
            }
        }
        let want = facts.wanted(task);
        set_wait(task, want, now);
        let decision = ruling.map(|r| {
            task.log(now, &by, "ruling", Some(r.line()));
            kinds.push(ChangeKind::Ruled);
            Decision::of(r, now, &by, Some(wid), task.goal_id)
        });
        out.push(Change {
            task: task.clone(),
            kinds,
            actor: actor.clone(),
            before,
            held_by,
        });
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(out)
    }

    /// The review tasks in line with the tasks they review: an open one its
    /// task no longer names (the task was sent back, accepted, cancelled or
    /// given to another role meanwhile) is cancelled, and a task whose
    /// review task ended without its verdict (cancelled, pruned) forgets it,
    /// so that Mother Claude opens another.
    fn settle_reviews(&mut self, now: i64) -> Vec<Change> {
        let named: HashMap<u64, Option<u64>> = self
            .tasks
            .iter()
            .filter_map(|t| t.stage().map(|s| (t.id, s.child)))
            .collect();
        let open: HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| t.review_of.is_some() && !t.status.ended())
            .map(|t| t.id)
            .collect();
        let mut out = Vec::new();
        for task in &mut self.tasks {
            if let Some(of) = task.review_of {
                if task.status.ended() || named.get(&of).copied().flatten() == Some(task.id) {
                    continue;
                }
                let before = task.status;
                let held_by = task.claimed_by.take();
                task.status = TaskStatus::Cancelled;
                task.ended_at = Some(now);
                task.log(
                    now,
                    SYSTEM,
                    "status",
                    Some(format!(
                        "{} → cancelled (task {of} no longer waits for this review)",
                        before.as_str()
                    )),
                );
                set_wait(task, None, now);
                out.push(Change {
                    task: task.clone(),
                    kinds: vec![ChangeKind::Cancelled],
                    actor: Actor::System,
                    before,
                    held_by,
                });
                continue;
            }
            if task.status != TaskStatus::Review {
                continue;
            }
            let Some(st) = task.review.as_mut() else {
                continue;
            };
            if st.child.is_some_and(|c| !open.contains(&c)) {
                st.child = None;
                task.updated_at = now;
                out.push(Change {
                    task: task.clone(),
                    kinds: Vec::new(),
                    actor: Actor::System,
                    before: TaskStatus::Review,
                    held_by: None,
                });
            }
        }
        out
    }

    /// Tasks a session held go back to `todo` (its process ended without
    /// finishing them, or its role was taken away).
    pub fn release(&mut self, session: &str, why: &str, now: i64) -> Vec<Change> {
        let facts = self.wait_facts();
        let mut out = Vec::new();
        for task in self
            .tasks
            .iter_mut()
            .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(session))
        {
            let before = task.status;
            task.status = TaskStatus::Todo;
            task.claimed_by = None;
            task.log(now, "Mother Claude", "released", Some(why.to_string()));
            // Its goal went back to planning while it was held, or what it
            // depends on was opened again.
            let want = facts.wanted(task);
            set_wait(task, want, now);
            out.push(Change {
                task: task.clone(),
                kinds: vec![ChangeKind::Reopened],
                actor: Actor::System,
                before,
                held_by: Some(session.to_string()),
            });
        }
        out
    }

    // ─────────────────────── a goal's final review ───────────────────────

    /// Goal `g`'s work: its tasks but reviews.
    fn work_of(&self, g: u64) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(move |t| t.goal_id == Some(g) && !t.is_review())
    }

    /// The goal a final review task reviews.
    pub fn reviewed_goal(&self, id: u64) -> Option<u64> {
        self.get(id).and_then(|t| t.review_of_goal)
    }

    /// What goal `g`'s final review takes next (docs/TEAMS.md "Finishing a
    /// goal"), if anything: nothing while the goal is not active, its team
    /// reviews no goal, a task of its work is open or none of them is
    /// done.
    fn final_step(&self, g: u64, rule: &ReviewRule) -> Option<FinalStep> {
        let goal = self.goal(g).filter(|x| x.status == GoalStatus::Active)?;
        let stages = rule.final_stages();
        if stages.is_empty() {
            return None;
        }
        let mut done = false;
        let mut last = 0;
        for t in self.work_of(g) {
            if !t.status.ended() {
                return None;
            }
            done |= t.status == TaskStatus::Done;
            last = last.max(t.ended_at.unwrap_or(t.updated_at));
        }
        if !done {
            return None;
        }
        let at = |id: &str| stages.iter().position(|s| s.id == id).unwrap_or(0);
        let Some(r) = &goal.review else {
            return Some(FinalStep::Round { at: 0, round: 1 });
        };
        let round = r.at.round.max(1);
        match r.state {
            // Work ended since this round opened: its stage reads the change
            // as it is now.
            FinalState::Open if last > r.opened_at => Some(FinalStep::Round {
                at: at(&r.at.stage),
                round,
            }),
            FinalState::Open => {
                let open =
                    r.at.child
                        .and_then(|c| self.get(c))
                        .is_some_and(|c| !c.status.ended());
                let by_role = matches!(r.at.reviewer, Reviewer::Role | Reviewer::Kind);
                (by_role && !open).then_some(FinalStep::Child)
            }
            // The fixes it asked for have ended: the stage that asked reads
            // them, a round on.
            FinalState::Changes => {
                let asked = r.verdicts.last().map_or(r.opened_at, |v| v.at);
                (last > asked).then(|| FinalStep::Round {
                    at: at(&r.at.stage),
                    round: round.saturating_add(1),
                })
            }
            // Work ended after it was approved: every stage reads it again.
            FinalState::Approved => (last > r.approved_at.unwrap_or(r.opened_at))
                .then_some(FinalStep::Round { at: 0, round }),
        }
    }

    /// The goals whose final review has a step to take: the loop reads
    /// where the team's branch is for each, then takes it
    /// ([`Self::open_final_review`]).
    pub fn final_reviews_due(&self, rule: &ReviewRule) -> Vec<u64> {
        self.goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .filter(|g| self.final_step(g.id, rule).is_some())
            .map(|g| g.id)
            .collect()
    }

    /// Mother Claude takes the next step of goal `g`'s final review, when it
    /// has one (docs/TEAMS.md "Finishing a goal"): a round opens — at the
    /// first stage, at the one whose changes were fixed, or at the one it
    /// was at when more of its work ended — on the change from the goal's
    /// base to `head` (the tip of the team's branch now), with a review
    /// task when a role or a kind reviews there; or the stage's review task
    /// opens again after one ended without its verdict. The change names
    /// the review task it opened.
    pub fn open_final_review(
        &mut self,
        g: u64,
        rule: &ReviewRule,
        head: Option<String>,
        now: i64,
    ) -> Option<GoalChange> {
        let step = self.final_step(g, rule)?;
        let stages = rule.final_stages();
        let goal = self.goal(g)?.clone();
        let mut review = goal.review.clone().unwrap_or_default();
        let mut kinds = Vec::new();
        if let FinalStep::Round { at, round } = step {
            let did = did_work(&self.tasks, g);
            review.at = rule.state_of(&stages[at], &did, round);
            review.state = FinalState::Open;
            review.base = goal.base.clone();
            review.head = head;
            review.opened_at = now;
            review.approved_at = None;
            kinds.push(GoalChangeKind::FinalReview);
        }
        let mut tasks = Vec::new();
        if matches!(review.at.reviewer, Reviewer::Role | Reviewer::Kind) {
            let stage = stages.iter().find(|s| s.id == review.at.stage);
            let child = self.final_child(&goal, &review.at, stage, now);
            review.at.child = Some(child.id);
            tasks.push(Change {
                task: child,
                kinds: vec![ChangeKind::Created],
                actor: Actor::System,
                before: TaskStatus::Todo,
                held_by: None,
            });
        }
        let line = stage_line(&review.at);
        let goal = self.goal_mut(g).ok()?;
        if !kinds.is_empty() {
            goal.log(now, SYSTEM, "final review", Some(line));
        }
        goal.review = Some(review);
        goal.updated_at = now;
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: Actor::System,
            before: GoalStatus::Active,
            tasks,
        };
        self.prune();
        Some(change)
    }

    /// The review task of goal `goal`'s final review at `st`: a task of
    /// class `review` for the stage's role or kind, in the goal and at its
    /// most urgent task's priority, saying what the stage looks at.
    fn final_child(
        &mut self,
        goal: &Goal,
        st: &ReviewState,
        stage: Option<&super::templates::Stage>,
        now: i64,
    ) -> Task {
        let g = goal.id;
        let by = st.by.clone().unwrap_or_default();
        let round = match st.round {
            0 | 1 => String::new(),
            r => format!(", round {r}"),
        };
        let priority = self.work_of(g).map(|t| t.priority).min().unwrap_or(1);
        let id = self.next_id.max(1);
        let mut child = Task {
            id,
            title: clean(
                &format!("Final review of goal {g}: {}", goal.title),
                TITLE_MAX,
            ),
            goal: format!(
                "Review the whole change of goal {g} at stage {}{round}: does it do what the \
                 goal's brief asks, and is it right as a whole?{} Give your verdict with \
                 task_review {{\"goal\": {g}}}.",
                st.stage,
                looks_at(stage)
            ),
            role: (st.reviewer == Reviewer::Role).then(|| by.clone()),
            kind: (st.reviewer == Reviewer::Kind).then(|| by.clone()),
            class: Some("review".into()),
            goal_id: Some(g),
            priority,
            status: TaskStatus::Todo,
            review_of_goal: Some(g),
            created_at: now,
            updated_at: now,
            created_by: SYSTEM.to_string(),
            ..Default::default()
        };
        child.log(
            now,
            SYSTEM,
            "created",
            Some(format!(
                "for {}, to review goal {g} at stage {}",
                child.for_whom().unwrap_or_default(),
                st.stage
            )),
        );
        let want = self.wait_facts().wanted(&child);
        set_wait(&mut child, want, now);
        self.next_id = id + 1;
        self.tasks.push(child.clone());
        child
    }

    /// A verdict on goal `g`'s whole change at the stage its final review
    /// waits at (docs/TEAMS.md "Finishing a goal"): from the session that
    /// holds the stage's review task, from the lead at the lead's stage or
    /// when a ruling is due, from the user at any stage. Approve: the next
    /// stage, or approved — the finish step is the lead's. Changes: the lead
    /// writes the fix tasks, and the review opens again at this stage once
    /// they have ended; past [`FINAL_FIX_ROUNDS`] a reviewer's changes wait
    /// here for the lead's ruling instead, and the lead's verdict then — or
    /// its own changes — carries one. Once changes were asked for, the lead
    /// may rule that none is needed — its approval, with a ruling — unless
    /// the user asked for them; the user may approve the change as it is.
    /// `head` is where the team's branch is as the verdict is given — what
    /// the stage read, since the goal's diff reads the branch as it is: the
    /// verdict keeps it, and so does the review, so the commit the review
    /// approved is the one its last stage read (none: the round's own).
    /// The change names the review task its holder closed.
    pub fn review_goal(
        &mut self,
        g: u64,
        draft: VerdictDraft,
        actor: &Actor,
        rule: &ReviewRule,
        head: Option<String>,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        let goal = self.goal(g).ok_or(BoardError::NoGoal(g))?;
        if goal.status != GoalStatus::Active {
            return Err(BoardError::Conflict(format!(
                "Goal {g} is {}: it has no final review to give a verdict in.",
                goal.status.as_str()
            )));
        }
        let Some(review) = goal.review.clone() else {
            return Err(BoardError::Conflict(format!(
                "Goal {g}'s final review has not opened: Mother Claude opens it once the goal's \
                 tasks have ended, one of them done."
            )));
        };
        let busy: Vec<u64> = self
            .work_of(g)
            .filter(|t| !t.status.ended())
            .map(|t| t.id)
            .collect();
        if !busy.is_empty() {
            return Err(BoardError::Conflict(format!(
                "Goal {g} has work under way ({}): its final review goes on once it has ended.",
                tasks_named(&busy)
            )));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let user = matches!(actor, Actor::User(_));
        let st = review.at.clone();
        let child = st
            .child
            .and_then(|c| self.get(c))
            .filter(|c| !c.status.ended())
            .cloned();
        // Who may give it.
        let mut closes = None;
        match review.state {
            FinalState::Approved => {
                return Err(BoardError::Conflict(format!(
                    "Goal {g}'s final review approved it already: its finish step is the \
                     lead's, then team_goal {{\"id\": {g}, \"status\": \"done\", \"report\": …}}."
                )))
            }
            FinalState::Changes if !lead && !user => {
                return Err(BoardError::Denied(format!(
                    "Goal {g}'s final review asked for changes: the lead writes the fix tasks, and \
                     the review opens again at stage {} once they have ended.",
                    st.stage
                )))
            }
            // What the user asked for is not the lead's to overrule.
            FinalState::Changes if lead && st.reviewer == Reviewer::User => {
                return Err(BoardError::Denied(format!(
                    "Your user asked for changes in goal {g}'s final review: write the fix tasks \
                     it needs (task_create with goalId {g}); its review reads the change again at \
                     stage {} once they have ended.",
                    st.stage
                )))
            }
            FinalState::Changes if user => {
                if draft.verdict.trim() != "approve" {
                    return Err(BoardError::Invalid(format!(
                        "Goal {g}'s final review asked for changes: the lead writes the fix tasks, \
                         and the review reads the change again at stage {} once they have ended. \
                         To accept the change as it is, approve it.",
                        st.stage
                    )));
                }
            }
            FinalState::Changes => {
                if draft.verdict.trim() != "approve" || draft.ruling.is_none() {
                    return Err(BoardError::Invalid(format!(
                        "Goal {g}'s final review asked for changes: write the fix tasks it needs \
                         (task_create with goalId {g}), and its review opens again once they have \
                         ended. Or rule that none is needed: task_review {{\"goal\": {g}, \
                         \"verdict\": \"approve\", \"ruling\": {{\"decided\": …, \"why\": …, \
                         \"costIfWrong\": …}}}}."
                    )));
                }
            }
            FinalState::Open => match st.reviewer {
                Reviewer::Role | Reviewer::Kind => {
                    let holds = child.as_ref().is_some_and(|c| {
                        c.status.held()
                            && actor.session().is_some()
                            && c.claimed_by.as_deref() == actor.session()
                    });
                    if holds {
                        closes = child;
                    } else if !user {
                        return Err(BoardError::Denied(match &child {
                            Some(c) if lead => format!(
                                "Goal {g}'s final review is at stage {} with {} (review task {}): \
                                 its verdict decides.",
                                st.stage,
                                st.who(),
                                c.id
                            ),
                            Some(c) => format!(
                                "Goal {g}'s final review at stage {} is task {}, which you do not \
                                 hold.",
                                st.stage, c.id
                            ),
                            None => format!(
                                "Goal {g}'s final review waits for its review task at stage {} \
                                 ({}): Mother Claude opens it.",
                                st.stage,
                                st.who()
                            ),
                        }));
                    }
                }
                Reviewer::Lead if !lead && !user => {
                    return Err(BoardError::Denied(match st.needs_ruling {
                        true => format!(
                            "Goal {g}'s final review waits for the lead's ruling at stage {}.",
                            st.stage
                        ),
                        false => format!(
                            "Goal {g}'s final review waits for the lead's verdict at stage {}.",
                            st.stage
                        ),
                    }))
                }
                Reviewer::User if !user => {
                    return Err(BoardError::Denied(format!(
                        "Goal {g}'s final review waits for your user's verdict at stage {}: they \
                         give it on the board.",
                        st.stage
                    )))
                }
                _ => {}
            },
        }
        let (verdict, spec, findings, cannot_verify) = draft.checked()?;
        let ruling = match &draft.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        // Changes asked for again: the work goes on only on the lead's
        // ruling.
        let past = rule.final_ruling_after(st.round.max(1));
        let ruling_due = st.needs_ruling || past && verdict == VerdictKind::Changes;
        if lead && ruling_due && ruling.is_none() {
            return Err(BoardError::Invalid(format!(
                "A ruling is due on goal {g}: its final review asked for changes again (round \
                 {}). Give your verdict with a ruling — what you decided, why, and what it costs \
                 if that is wrong (\"ruling\": {{\"decided\": …, \"why\": …, \"costIfWrong\": \
                 …}}).",
                st.round
            )));
        }
        let by_reviewer = closes.is_some();
        // Nothing is refused from here on.
        let by = actor.label();
        let stages = rule.final_stages();
        let next = {
            let did = did_work(&self.tasks, g);
            stages
                .iter()
                .position(|s| s.id == st.stage)
                .and_then(|i| stages.get(i + 1))
                .map(|s| rule.state_of(s, &did, st.round))
        };
        // What this stage read: the branch as it is now (a commit can land
        // after the round opened, e.g. the lead committing a role's accepted
        // work from a shared checkout), else the round's own head.
        let read = head.filter(|h| is_oid(h)).or_else(|| review.head.clone());
        let v = Verdict {
            at: now,
            by: by.clone(),
            stage: st.stage.clone(),
            round: st.round,
            verdict,
            spec,
            summary: clean(&draft.summary, NOTE_MAX),
            findings,
            cannot_verify,
            head: read.clone(),
            extra: BTreeMap::new(),
        };
        let mut tasks = Vec::new();
        if let Some(c) = closes {
            let ct = self.get_mut(c.id)?;
            let before = ct.status;
            ct.status = TaskStatus::Done;
            ct.ended_at = Some(now);
            ct.blocked = None;
            ct.result = Some(TaskReport {
                summary: verdict_summary(&v),
                ..Default::default()
            });
            ct.log(
                now,
                &by,
                "status",
                Some(format!("{} → done", before.as_str())),
            );
            set_wait(ct, None, now);
            tasks.push(Change {
                task: ct.clone(),
                kinds: vec![ChangeKind::Done],
                actor: actor.clone(),
                before,
                held_by: c.claimed_by.clone(),
            });
        }
        let goal = self.goal_mut(g)?;
        goal.log(now, &by, "verdict", Some(verdict_line(&v)));
        let mut kinds = vec![GoalChangeKind::Verdict];
        let mut r = review;
        r.head = read;
        r.verdicts.push(v);
        if r.verdicts.len() > MAX_VERDICTS {
            let excess = r.verdicts.len() - MAX_VERDICTS;
            r.verdicts.drain(..excess);
        }
        let line = match (verdict, next) {
            (VerdictKind::Approve, Some(next)) => {
                r.at = next;
                r.state = FinalState::Open;
                kinds.push(GoalChangeKind::FinalReview);
                stage_line(&r.at)
            }
            (VerdictKind::Approve, None) => {
                r.state = FinalState::Approved;
                r.approved_at = Some(now);
                r.at.child = None;
                r.at.needs_ruling = false;
                kinds.push(GoalChangeKind::Approved);
                "approved: the finish step is the lead's".to_string()
            }
            (VerdictKind::Changes, _) if past && by_reviewer => {
                // Asked for again: it waits here for the lead's ruling.
                r.at.reviewer = Reviewer::Lead;
                r.at.by = None;
                r.at.child = None;
                r.at.needs_ruling = true;
                kinds.push(GoalChangeKind::RulingDue);
                stage_line(&r.at)
            }
            (VerdictKind::Changes, _) => {
                r.state = FinalState::Changes;
                r.at.child = None;
                r.at.needs_ruling = false;
                kinds.push(GoalChangeKind::FixesAsked);
                format!(
                    "changes asked for at stage {}: the lead writes the fix tasks",
                    r.at.stage
                )
            }
        };
        goal.log(now, SYSTEM, "final review", Some(line));
        goal.review = Some(r);
        let decision = ruling.map(|r| {
            goal.log(now, &by, "ruling", Some(r.line()));
            kinds.push(GoalChangeKind::Ruled);
            Decision::of(r, now, &by, None, Some(g))
        });
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: actor.clone(),
            before: GoalStatus::Active,
            tasks,
        };
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(change)
    }

    /// The final review tasks in line with their goals: an open one its
    /// goal no longer names — the goal is not active, its review went on
    /// or ended — or whose goal has work under way again is cancelled.
    fn settle_final_reviews(&mut self, now: i64) -> Vec<Change> {
        let named: HashMap<u64, u64> = self
            .goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .filter_map(|g| {
                let r = g.review.as_ref().filter(|r| r.state == FinalState::Open)?;
                Some((g.id, r.at.child?))
            })
            .collect();
        let busy: HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| !t.is_review() && !t.status.ended())
            .filter_map(|t| t.goal_id)
            .collect();
        let mut out = Vec::new();
        for task in &mut self.tasks {
            let Some(g) = task.review_of_goal.filter(|_| !task.status.ended()) else {
                continue;
            };
            let wanted = named.get(&g) == Some(&task.id);
            if wanted && !busy.contains(&g) {
                continue;
            }
            let why = match wanted {
                true => {
                    format!("work of goal {g} is under way again: its final review waits for it")
                }
                false => format!("goal {g} no longer waits for this review"),
            };
            let before = task.status;
            let held_by = task.claimed_by.take();
            task.status = TaskStatus::Cancelled;
            task.ended_at = Some(now);
            task.log(
                now,
                SYSTEM,
                "status",
                Some(format!("{} → cancelled ({why})", before.as_str())),
            );
            set_wait(task, None, now);
            out.push(Change {
                task: task.clone(),
                kinds: vec![ChangeKind::Cancelled],
                actor: Actor::System,
                before,
                held_by,
            });
        }
        out
    }

    /// Whether the lead may close goal `goal`, some of whose work is done,
    /// as done (docs/TEAMS.md "Finishing a goal"): its final review approved
    /// it, when its team reviews goals, and its finish step is done — the
    /// target holds the approved commit (a merge), or the pull request is
    /// named.
    fn may_close(
        &self,
        goal: &Goal,
        rule: &GoalRule,
        pull_request: bool,
    ) -> Result<(), BoardError> {
        let id = goal.id;
        if rule.final_review {
            let Some(r) = &goal.review else {
                return Err(BoardError::Conflict(format!(
                    "Goal {id}'s final review has not opened yet: Mother Claude opens it in a \
                     moment, now that its tasks have ended. You hear when it needs you."
                )));
            };
            match r.state {
                FinalState::Open => {
                    return Err(BoardError::Conflict(format!(
                        "Goal {id} is in its final review, at stage {}: it closes once that \
                         review approved it. You hear when it needs you.",
                        stage_line(&r.at)
                    )))
                }
                FinalState::Changes => {
                    return Err(BoardError::Conflict(format!(
                        "Goal {id}'s final review asked for changes: write the fix tasks it needs \
                         (task_create with goalId {id}), and its review opens again once they \
                         have ended — or rule that none is needed (task_review {{\"goal\": {id}, \
                         \"verdict\": \"approve\", \"ruling\": …}})."
                    )))
                }
                FinalState::Approved => {
                    let since = r.approved_at.unwrap_or(r.opened_at);
                    if self
                        .work_of(id)
                        .any(|t| t.ended_at.unwrap_or(t.updated_at) > since)
                    {
                        return Err(BoardError::Conflict(format!(
                            "Work of goal {id} ended after its final review approved it: the \
                             review opens again on it."
                        )));
                    }
                }
            }
        }
        let branch = rule.branch.as_deref().unwrap_or("the team's branch");
        let target = rule.target.as_deref().unwrap_or("its target");
        match rule.finish {
            FinishStep::Keep => Ok(()),
            FinishStep::Pr if pull_request => Ok(()),
            FinishStep::Pr => Err(BoardError::Invalid(format!(
                "This team's work goes to a pull request: push {branch} and open one against \
                 {target} — git push, then gh pr create, each its own Bash call — then close the \
                 goal with its address (pullRequest)."
            ))),
            FinishStep::Merge => {
                let approved = goal
                    .review
                    .as_ref()
                    .filter(|r| r.state == FinalState::Approved)
                    .and_then(|r| r.head.as_deref());
                match &rule.merged {
                    Some(m) if m.holds && approved.is_none_or(|a| a == m.commit) => Ok(()),
                    Some(m) if m.holds => Err(BoardError::Conflict(format!(
                        "Goal {id}'s approved commit changed meanwhile: close it again."
                    ))),
                    Some(m) => Err(BoardError::Conflict(match &m.target_tip {
                        None => format!(
                            "There is no branch {target} here: merge {branch} into {target} — git \
                             merge, each git command its own Bash call — then close the goal \
                             again."
                        ),
                        Some(tip) => format!(
                            "{target} (at {}) does not hold the approved commit ({}) yet: merge \
                             {branch} into it — git merge, each git command its own Bash call — \
                             then close the goal again.",
                            short_commit(tip),
                            short_commit(&m.commit)
                        ),
                    })),
                    None => Err(BoardError::Conflict(format!(
                        "Mother Claude could not check that {target} holds goal {id}'s work in the \
                         team's home folder; your user can close the goal."
                    ))),
                }
            }
        }
    }

    pub fn goal(&self, id: u64) -> Option<&Goal> {
        self.goals.iter().find(|g| g.id == id)
    }

    fn goal_mut(&mut self, id: u64) -> Result<&mut Goal, BoardError> {
        self.goals
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(BoardError::NoGoal(id))
    }

    /// The goals that have not ended, oldest first.
    pub fn open_goals(&self) -> impl Iterator<Item = &Goal> {
        self.goals.iter().filter(|g| !g.status.ended())
    }

    /// Goal `id` when a task may be for it: on this board and open.
    fn open_goal(&self, id: u64) -> Result<&Goal, BoardError> {
        match self.goal(id) {
            Some(g) if g.status.ended() => Err(BoardError::Conflict(format!(
                "Goal {id} is {}: open it again first, or name another goal.",
                g.status.as_str()
            ))),
            Some(g) => Ok(g),
            None => {
                let open: Vec<String> = self.open_goals().map(|g| g.id.to_string()).collect();
                Err(BoardError::Invalid(if open.is_empty() {
                    format!("No goal {id} on this board, and no goal is open (team_goal sets one).")
                } else {
                    format!(
                        "No goal {id} on this board (open goals: {}).",
                        open.join(", ")
                    )
                }))
            }
        }
    }

    /// What task `id` may depend on, from what was asked: each task once, at
    /// most [`MAX_DEPENDS`], every one on this board and not itself, and
    /// none that already depends on it, through others or not (a cycle
    /// would never start).
    fn check_depends(&self, id: u64, asked: &[u64]) -> Result<Vec<u64>, BoardError> {
        let mut deps: Vec<u64> = Vec::new();
        for d in asked {
            if !deps.contains(d) {
                deps.push(*d);
            }
        }
        if deps.len() > MAX_DEPENDS {
            return Err(BoardError::Invalid(format!(
                "A task depends on at most {MAX_DEPENDS} others."
            )));
        }
        for d in &deps {
            if *d == id {
                return Err(BoardError::Invalid(format!(
                    "Task {id} cannot depend on itself."
                )));
            }
            if self.get(*d).is_none() {
                return Err(BoardError::Invalid(format!(
                    "No task {d} on this board: a task depends on tasks already written."
                )));
            }
        }
        if let Some(cycle) = self.cycle_through(id, &deps) {
            let path: Vec<String> = cycle.iter().map(|t| format!("task {t}")).collect();
            return Err(BoardError::Invalid(format!(
                "That would be a cycle, which never starts: {} (each waits for the next).",
                path.join(" → ")
            )));
        }
        Ok(deps)
    }

    /// How one of `deps` already depends on task `id`, if one does: the
    /// tasks from `id` back to itself.
    fn cycle_through(&self, id: u64, deps: &[u64]) -> Option<Vec<u64>> {
        let by_id: HashMap<u64, &Task> = self.tasks.iter().map(|t| (t.id, t)).collect();
        let mut seen = HashSet::new();
        let mut stack: Vec<Vec<u64>> = deps.iter().rev().map(|d| vec![id, *d]).collect();
        while let Some(path) = stack.pop() {
            let at = *path.last()?;
            if at == id {
                return Some(path);
            }
            if !seen.insert(at) {
                continue;
            }
            for next in by_id
                .get(&at)
                .map(|t| t.depends_on.as_slice())
                .unwrap_or_default()
                .iter()
                .rev()
            {
                let mut p = path.clone();
                p.push(*next);
                stack.push(p);
            }
        }
        None
    }

    /// Every goal: the open ones oldest first, then the ended ones newest
    /// first.
    pub fn goals_in_order(&self) -> Vec<&Goal> {
        let mut goals: Vec<&Goal> = self.goals.iter().collect();
        goals.sort_by_key(|g| {
            let ended = g.status.ended();
            (ended, if ended { u64::MAX - g.id } else { g.id })
        });
        goals
    }

    /// [`Self::goals_in_order`], each with its tasks counted.
    pub fn goal_rows(&self) -> Vec<GoalRow> {
        self.goals_in_order()
            .into_iter()
            .map(|g| {
                let of = || self.work_of(g.id);
                let open = g.review.as_ref().filter(|r| r.state == FinalState::Open);
                GoalRow {
                    id: g.id,
                    title: g.title.clone(),
                    status: g.status,
                    asked_at: g.asked_at,
                    tasks: of().count(),
                    open: of().filter(|t| !t.status.ended()).count(),
                    done: of().filter(|t| t.status == TaskStatus::Done).count(),
                    review: g.review.as_ref().map(|r| r.state),
                    stage: open.map(|r| r.at.stage.clone()),
                }
            })
            .collect()
    }

    /// Set a goal: the lead or the user (Mother Claude for a team's brief).
    /// It starts in planning unless the draft says active — and the lead's
    /// always does when the user approves the team's plans (`rule`): its
    /// plan is asked for once its tasks are written.
    pub fn create_goal(
        &mut self,
        draft: GoalDraft,
        actor: &Actor,
        rule: &GoalRule,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !actor.manages() && *actor != Actor::System {
            return Err(BoardError::Denied(
                "Only the lead (or the user) sets goals; write to the lead instead (team_send, \
                 to: \"lead\")."
                    .into(),
            ));
        }
        let title = clean(&draft.title, TITLE_MAX);
        if title.is_empty() {
            return Err(BoardError::Invalid("A goal needs a title.".into()));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let status = match draft.status {
            None | Some(GoalStatus::Planning) => GoalStatus::Planning,
            Some(GoalStatus::Active) if lead && rule.by_user => GoalStatus::Planning,
            Some(GoalStatus::Active) => GoalStatus::Active,
            Some(_) => {
                return Err(BoardError::Invalid(
                    "A new goal is planning or active.".into(),
                ))
            }
        };
        let plan_ref = plan_ref(draft.plan_ref.as_deref().unwrap_or_default())?;
        self.room_for_a_goal()?;
        // Past every goal kept, should the counter have been lost.
        let id = self
            .goals
            .iter()
            .map(|g| g.id + 1)
            .fold(self.next_goal_id.max(1), u64::max);
        self.next_goal_id = id + 1;
        let by = actor.label();
        let mut goal = Goal {
            id,
            title,
            brief: clean(&draft.brief, BRIEF_MAX),
            status,
            plan_ref,
            base: (status == GoalStatus::Active)
                .then(|| rule.base.clone())
                .flatten(),
            created_by: by.clone(),
            created_at: now,
            updated_at: now,
            ..Default::default()
        };
        goal.log(
            now,
            &by,
            "created",
            (status != GoalStatus::Planning).then(|| status.as_str().to_string()),
        );
        self.goals.push(goal.clone());
        self.prune_goals();
        Ok(GoalChange {
            goal,
            kinds: vec![GoalChangeKind::Created],
            actor: actor.clone(),
            before: GoalStatus::Planning,
            tasks: Vec::new(),
        })
    }

    /// Change a goal: the lead or the user (Mother Claude for a team's
    /// brief). Done needs a report and no task of the goal's work that has
    /// not ended — and from the lead, in a team that reviews goals, its
    /// final review's approval and its finish step done (`rule`,
    /// [`Self::may_close`]); how it closed is kept ([`Goal::finish`]).
    /// Cancelled cancels its open tasks; an ended goal opens again as
    /// planning or active. Planning → active approves its plan (its base is
    /// kept then) — unless the user approves the team's plans (`rule`) and
    /// the lead set it: that asks the user, and an ended goal the lead opens
    /// again is planning. Everything is checked before anything changes.
    pub fn update_goal(
        &mut self,
        id: u64,
        patch: GoalPatch,
        actor: &Actor,
        rule: &GoalRule,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !actor.manages() && *actor != Actor::System {
            return Err(BoardError::Denied(
                "Only the lead (or the user) changes a goal; write to the lead instead \
                 (team_send, to: \"lead\")."
                    .into(),
            ));
        }
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        let before = goal.status;
        let title = match &patch.title {
            Some(t) => {
                let t = clean(t, TITLE_MAX);
                if t.is_empty() {
                    return Err(BoardError::Invalid("A goal needs a title.".into()));
                }
                Some(t)
            }
            None => None,
        };
        let plan = match &patch.plan_ref {
            Some(p) => Some(plan_ref(p)?),
            None => None,
        };
        let report = patch.report.as_deref().map(|r| clean(r, REPORT_MAX));
        let pull_request = match patch.pull_request.as_deref() {
            Some(p) => Some(pull_request_of(p)?),
            None => None,
        };
        let ruling = match &patch.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        let mut to = patch.status.filter(|s| *s != before);
        // The user approves this team's plans: the lead's `active` asks them.
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let mut ask = false;
        if lead && rule.by_user && to == Some(GoalStatus::Active) {
            if before == GoalStatus::Planning {
                to = None;
                ask = true;
            } else if before.ended() {
                to = Some(GoalStatus::Planning);
            }
        }
        let open_tasks: Vec<u64> = self
            .tasks
            .iter()
            .filter(|t| t.goal_id == Some(id) && !t.status.ended())
            .map(|t| t.id)
            .collect();
        // Its work: reviews are Mother Claude's, and end with the goal.
        let open_work: Vec<u64> = self
            .work_of(id)
            .filter(|t| !t.status.ended())
            .map(|t| t.id)
            .collect();
        // None of it done, nothing changed: such a goal closes with its
        // report alone, with nothing to review or finish.
        let worked = self.work_of(id).any(|t| t.status == TaskStatus::Done);
        if pull_request.is_some() && to != Some(GoalStatus::Done) {
            return Err(BoardError::Invalid(
                "A pull request is named when the goal is closed (status done).".into(),
            ));
        }
        if pull_request.is_some() && !worked {
            return Err(BoardError::Invalid(format!(
                "Goal {id} has no task done: nothing of it changed, so it closes with its report \
                 alone, no pull request."
            )));
        }
        if let Some(to) = to {
            if before.ended() && to.ended() {
                return Err(BoardError::Conflict(format!(
                    "Goal {id} is {}: open it again first (status planning or active).",
                    before.as_str()
                )));
            }
            if before.ended() {
                self.room_for_a_goal()?;
            }
            if to == GoalStatus::Done {
                if !open_work.is_empty() {
                    let ids: Vec<String> = open_work.iter().map(u64::to_string).collect();
                    return Err(BoardError::Conflict(format!(
                        "Goal {id} has tasks that have not ended ({}): finish or cancel them \
                         first.",
                        ids.join(", ")
                    )));
                }
                let reported = match &report {
                    Some(r) => !r.is_empty(),
                    None => goal.report.as_deref().is_some_and(|r| !r.is_empty()),
                };
                if !reported {
                    return Err(BoardError::Invalid(
                        "A goal is done with its report: say what came of it (report).".into(),
                    ));
                }
                if lead && worked {
                    self.may_close(goal, rule, pull_request.is_some())?;
                }
            }
        }
        let by = actor.label();
        let mut tasks = Vec::new();
        if to == Some(GoalStatus::Cancelled) {
            for tid in &open_tasks {
                let task = self.get_mut(*tid)?;
                let from = task.status;
                let held_by = task.claimed_by.take();
                task.status = TaskStatus::Cancelled;
                task.ended_at = Some(now);
                task.log(
                    now,
                    &by,
                    "status",
                    Some(format!(
                        "{} → cancelled (goal {id} was cancelled)",
                        from.as_str()
                    )),
                );
                tasks.push(Change {
                    task: task.clone(),
                    kinds: vec![ChangeKind::Cancelled],
                    actor: actor.clone(),
                    before: from,
                    held_by,
                });
            }
        }
        let goal = self.goal_mut(id)?;
        let mut kinds = Vec::new();
        let mut edited = false;
        if let Some(t) = title.filter(|t| *t != goal.title) {
            goal.title = t;
            edited = true;
        }
        if let Some(b) = patch.brief.as_deref().map(|b| clean(b, BRIEF_MAX)) {
            if b != goal.brief {
                goal.brief = b;
                edited = true;
            }
        }
        if let Some(p) = plan.filter(|p| *p != goal.plan_ref) {
            goal.plan_ref = p;
            edited = true;
        }
        if edited {
            goal.log(now, &by, "edited", None);
            kinds.push(GoalChangeKind::Edited);
        }
        if let Some(r) = report.map(|r| (!r.is_empty()).then_some(r)) {
            if r != goal.report {
                goal.report = r;
                goal.log(now, &by, "report", None);
                kinds.push(GoalChangeKind::Reported);
            }
        }
        if ask && goal.asked_at.is_none() {
            goal.asked_at = Some(now);
            goal.log(now, &by, "asked", None);
            kinds.push(GoalChangeKind::Asked);
        }
        if let Some(to) = to {
            goal.status = to;
            goal.ended_at = to.ended().then_some(now);
            if to != GoalStatus::Planning {
                // Approved, or it ended: nothing waits for an answer.
                goal.asked_at = None;
            }
            if to == GoalStatus::Active && goal.base.is_none() {
                goal.base = rule.base.clone();
            }
            goal.log(
                now,
                &by,
                "status",
                Some(format!("{} → {}", before.as_str(), to.as_str())),
            );
            kinds.push(GoalChangeKind::Status);
            if to == GoalStatus::Done && worked {
                let finish = finished(goal, rule, pull_request, now, &by);
                goal.log(now, SYSTEM, "finish", Some(finish_line(&finish)));
                goal.finish = Some(finish);
            } else if before.ended() || to == GoalStatus::Done {
                // Open again: it has not ended.
                goal.finish = None;
            }
        }
        let decision = ruling.map(|r| {
            goal.log(now, &by, "ruling", Some(r.line()));
            kinds.push(GoalChangeKind::Ruled);
            Decision::of(r, now, &by, None, Some(id))
        });
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: actor.clone(),
            before,
            tasks,
        };
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(change)
    }

    /// The user sends a goal's plan back to the lead, with what to change
    /// (`note`): it stays in planning, and the lead asks again once the plan
    /// is changed.
    pub fn send_back(
        &mut self,
        id: u64,
        note: &str,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !matches!(actor, Actor::User(_)) {
            return Err(BoardError::Denied(
                "Only the user sends a plan back.".into(),
            ));
        }
        let note = clean(note, NOTE_MAX);
        let goal = self.goal_mut(id)?;
        if goal.asked_at.is_none() {
            return Err(BoardError::Conflict(format!(
                "The plan of goal {id} does not wait for approval: there is nothing to send back."
            )));
        }
        if note.is_empty() {
            return Err(BoardError::Invalid(
                "Say what to change in the plan (note).".into(),
            ));
        }
        goal.asked_at = None;
        goal.log(now, &actor.label(), "sent back", Some(note));
        Ok(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::SentBack],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
        })
    }

    /// Whether one more goal may be open.
    fn room_for_a_goal(&self) -> Result<(), BoardError> {
        if self.open_goals().count() >= MAX_OPEN_GOALS {
            return Err(BoardError::Conflict(format!(
                "This board has {MAX_OPEN_GOALS} goals open: close or cancel one first."
            )));
        }
        Ok(())
    }

    /// Keep the goals bounded: beyond [`MAX_GOALS`], the oldest ended ones
    /// that no task names go first.
    fn prune_goals(&mut self) {
        if self.goals.len() <= MAX_GOALS {
            return;
        }
        let named: std::collections::HashSet<u64> =
            self.tasks.iter().filter_map(|t| t.goal_id).collect();
        let mut ended: Vec<(i64, u64)> = self
            .goals
            .iter()
            .filter(|g| g.status.ended() && !named.contains(&g.id))
            .map(|g| (g.ended_at.unwrap_or(g.updated_at), g.id))
            .collect();
        ended.sort();
        let excess = self.goals.len() - MAX_GOALS;
        let drop: Vec<u64> = ended.into_iter().take(excess).map(|(_, id)| id).collect();
        self.goals.retain(|g| !drop.contains(&g.id));
    }

    /// Keep the board bounded: drop the oldest ended tasks beyond
    /// [`MAX_TASKS`].
    fn prune(&mut self) {
        if self.tasks.len() <= MAX_TASKS {
            return;
        }
        // What an open task depends on stays: it decides when that one
        // starts.
        let needed: HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| !t.status.ended())
            .flat_map(|t| t.depends_on.iter().copied())
            .collect();
        let mut ended: Vec<(i64, u64)> = self
            .tasks
            .iter()
            .filter(|t| t.status.ended() && !needed.contains(&t.id))
            .map(|t| (t.ended_at.unwrap_or(t.updated_at), t.id))
            .collect();
        ended.sort();
        let excess = self.tasks.len() - MAX_TASKS;
        let drop: Vec<u64> = ended.into_iter().take(excess).map(|(_, id)| id).collect();
        self.tasks.retain(|t| !drop.contains(&t.id));
    }
}

/// The first eight characters of a session id.
pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

// ─────────────────────────────── the store ───────────────────────────────

/// The boards, one per project, cached in memory and written on every
/// change.
#[derive(Debug, Default)]
pub struct BoardStore {
    dir: Option<PathBuf>,
    boards: Mutex<HashMap<String, Board>>,
}

/// The file name of a project's board: a hash of the folder as Claude Code
/// compares it (a Windows folder in any case, with either separator).
pub fn board_key(project: &str) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(crate::claude::paths::path_key(project).as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

impl BoardStore {
    pub fn new(data_dir: Option<&Path>) -> Self {
        Self {
            dir: data_dir.map(|d| d.join("boards")),
            boards: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, Board>> {
        self.boards.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(format!("{key}.json")))
    }

    fn load<'a>(&self, map: &'a mut HashMap<String, Board>, project: &str) -> &'a mut Board {
        let key = board_key(project);
        map.entry(key.clone()).or_insert_with(|| {
            self.path(&key)
                .and_then(|p| crate::persist::read_json::<Board>(&p))
                .filter(|b| crate::claude::paths::same_path(&b.project, project))
                .unwrap_or_else(|| Board::new(project))
        })
    }

    /// Read a project's board.
    pub fn read<R>(&self, project: &str, f: impl FnOnce(&Board) -> R) -> R {
        let mut map = self.lock();
        f(self.load(&mut map, project))
    }

    /// Change a project's board; written when `f` succeeds. A failed write
    /// is logged (the change stays in memory and goes out with the next).
    pub fn mutate<R, E>(
        &self,
        project: &str,
        f: impl FnOnce(&mut Board) -> Result<R, E>,
    ) -> Result<R, E> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let out = f(board)?;
        self.save(project, board);
        Ok(out)
    }

    /// [`Self::mutate`] for a change that may set or clear other tasks'
    /// waits (a goal's plan approved, or put back to planning): the board is
    /// settled in the same write ([`Board::settle`]), and the tasks that
    /// changed come back with `f`'s answer, for `delegation::on_change`.
    pub fn mutate_settled<R, E>(
        &self,
        project: &str,
        f: impl FnOnce(&mut Board) -> Result<R, E>,
    ) -> Result<(R, Vec<Change>), E> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let out = f(board)?;
        let settled = board.settle(crate::claude::registry::now_ms());
        self.save(project, board);
        Ok((out, settled))
    }

    /// Settle a project's board ([`Board::settle`]: the loop does, every
    /// pass), written only when a wait changed: the tasks that did.
    pub fn settle(&self, project: &str) -> Vec<Change> {
        let mut map = self.lock();
        let board = self.load(&mut map, project);
        let settled = board.settle(crate::claude::registry::now_ms());
        if !settled.is_empty() {
            self.save(project, board);
        }
        settled
    }

    fn save(&self, project: &str, board: &Board) {
        if let Some(path) = self.path(&board_key(project)) {
            if let Err(e) = crate::persist::write_json_private(&path, board) {
                tracing::warn!(error = %e, "could not save the task board");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_draft_without_a_class_is_classified_by_the_scheduler() {
        let st = crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-board-no-home")),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        );
        let mut fix = TaskDraft {
            title: "Fix the crash on login".into(),
            goal: "The app crashes with an error when the password is empty.".into(),
            ..Default::default()
        };
        classify_draft(&st, &mut fix).await;
        assert_eq!(fix.class.as_deref(), Some("fix"));
        // A class given stays.
        let mut given = TaskDraft {
            title: "Fix the crash on login".into(),
            class: Some("review".into()),
            ..Default::default()
        };
        classify_draft(&st, &mut given).await;
        assert_eq!(given.class.as_deref(), Some("review"));
        // Nothing matched: no class (the role's default model applies).
        let mut vague = TaskDraft {
            title: "Something about the thing".into(),
            ..Default::default()
        };
        classify_draft(&st, &mut vague).await;
        assert_eq!(vague.class, None);
    }

    fn roles() -> Vec<RoleRef> {
        ["lead", "frontend", "backend"]
            .iter()
            .map(|s| role_ref(s))
            .collect()
    }

    fn role_ref(id: &str) -> RoleRef {
        RoleRef::new(id, None)
    }

    fn lead() -> Actor {
        Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        }
    }

    fn worker(session: &str, role: &str) -> Actor {
        Actor::Session {
            session: session.into(),
            role: role.into(),
            lead: false,
        }
    }

    fn draft(title: &str, role: &str) -> TaskDraft {
        TaskDraft {
            title: title.into(),
            goal: "Do it".into(),
            role: Some(role.into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_task_for_a_kind_goes_to_the_first_of_its_roles_and_stays_with_it() {
        let roster = [
            RoleRef::new("lead", None),
            RoleRef::new("impl-a", Some("implementer")),
            RoleRef::new("impl-b", Some("implementer")),
            RoleRef::new("docs", None),
        ];
        let (one, other, docs) = (&roster[1], &roster[2], &roster[3]);
        let for_kind = |title: &str| TaskDraft {
            title: title.into(),
            goal: "Do it".into(),
            kind: Some(" implementer ".into()),
            ..Default::default()
        };
        let mut b = Board::new("/p");
        // Written for the kind: for any role of it, and for no other.
        let c = b.create(for_kind("A"), &lead(), &roster, 1).unwrap();
        assert_eq!(c.task.role, None);
        assert_eq!(c.task.kind.as_deref(), Some("implementer"));
        assert_eq!(c.task.for_whom().as_deref(), Some("any implementer"));
        assert_eq!(
            c.task.history[0].detail.as_deref(),
            Some("for any implementer")
        );
        b.create(for_kind("B"), &lead(), &roster, 2).unwrap();
        assert_eq!(b.next_for(one).map(|t| t.id), Some(1));
        assert_eq!(b.next_for(other).map(|t| t.id), Some(1));
        assert_eq!(b.next_for(docs), None);
        // The first that takes it keeps it; the other takes the next.
        b.assign(1, "s-a", one, 3).unwrap();
        let task = b.get(1).unwrap();
        assert_eq!(task.role.as_deref(), Some("impl-a"));
        assert!(task
            .history
            .iter()
            .any(|h| h.action == "role" && h.detail.as_deref() == Some("impl-a")));
        assert_eq!(b.next_for(other).map(|t| t.id), Some(2));
        assert_eq!(b.assign(1, "s-b", other, 4).unwrap_err().code(), "conflict");
        // Sent back, it returns to the role that took it, with its worktree.
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Todo),
                ..Default::default()
            },
            &lead(),
            &roster,
            5,
        )
        .unwrap();
        assert_eq!(b.next_for(one).map(|t| t.id), Some(1));
        assert_eq!(b.next_for(other).map(|t| t.id), Some(2));
        let e = b.assign(1, "s-b", other, 6).unwrap_err();
        assert_eq!(e.to_string(), "Task 1 is for impl-a, not the impl-b role.");
        // A role of no kind, or of another, claims none of them; one of the
        // kind claims a task for itself.
        assert_eq!(
            b.claim(2, &worker("s-d", "docs"), &roster, 7)
                .unwrap_err()
                .to_string(),
            "Task 2 is for a role of kind implementer, which the docs role is not."
        );
        assert_eq!(
            b.claim(1, &worker("s-b", "impl-b"), &roster, 7)
                .unwrap_err()
                .code(),
            "denied"
        );
        b.claim(2, &worker("s-b", "impl-b"), &roster, 8).unwrap();
        assert_eq!(b.get(2).unwrap().role.as_deref(), Some("impl-b"));
        // The lead gives task 1 back to the kind: whichever is free takes
        // it…
        let c = b
            .update(
                1,
                TaskPatch {
                    kind: Some("implementer".into()),
                    ..Default::default()
                },
                &lead(),
                &roster,
                9,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Reassigned));
        assert_eq!(
            (c.task.role, c.task.kind.as_deref()),
            (None, Some("implementer"))
        );
        assert_eq!(b.next_for(other).map(|t| t.id), Some(1));
        // …while the one it holds stays where it is: no change.
        let c = b
            .update(
                2,
                TaskPatch {
                    role: Some("impl-b".into()),
                    ..Default::default()
                },
                &lead(),
                &roster,
                10,
            )
            .unwrap();
        assert!(c.kinds.is_empty());
        assert_eq!(c.task.status, TaskStatus::Claimed);
        // Given to the other one of its kind, it stays for the kind; to a
        // role of none, it is that role's alone.
        let c = b
            .update(
                2,
                TaskPatch {
                    role: Some("impl-a".into()),
                    ..Default::default()
                },
                &lead(),
                &roster,
                11,
            )
            .unwrap();
        assert_eq!(
            (
                c.task.role.as_deref(),
                c.task.kind.as_deref(),
                c.task.status
            ),
            (Some("impl-a"), Some("implementer"), TaskStatus::Todo)
        );
        assert_eq!(c.task.claimed_by, None);
        let c = b
            .update(
                2,
                TaskPatch {
                    role: Some("docs".into()),
                    ..Default::default()
                },
                &lead(),
                &roster,
                12,
            )
            .unwrap();
        assert_eq!((c.task.role.as_deref(), c.task.kind), (Some("docs"), None));
        // Neither both, nor a kind the team does not have, nor a worker's
        // change of either.
        let both = TaskDraft {
            role: Some("docs".into()),
            ..for_kind("C")
        };
        assert_eq!(
            b.create(both, &lead(), &roster, 13)
                .unwrap_err()
                .to_string(),
            "A task is for one role (role) or for any role of a kind (kind), not both."
        );
        let tester = TaskDraft {
            kind: Some("tester".into()),
            ..for_kind("C")
        };
        assert_eq!(
            b.create(tester.clone(), &lead(), &roster, 13)
                .unwrap_err()
                .to_string(),
            "No role of kind \"tester\" in this team (kinds: implementer)."
        );
        assert_eq!(
            b.create(tester, &lead(), &roles(), 13)
                .unwrap_err()
                .to_string(),
            "No role of kind \"tester\" in this team: none of its roles has a kind."
        );
        assert_eq!(
            b.update(
                1,
                TaskPatch {
                    kind: Some("implementer".into()),
                    ..Default::default()
                },
                &worker("s-a", "impl-a"),
                &roster,
                14,
            )
            .unwrap_err()
            .code(),
            "denied"
        );
    }

    #[test]
    fn a_task_goes_from_packet_to_done_through_review() {
        let mut b = Board::new("/p");
        let c = b
            .create(draft("Login form", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        assert_eq!(c.task.id, 1);
        assert_eq!(c.task.priority, 2, "default priority");
        assert!(c.is(ChangeKind::Created));
        // A worker that holds no task writes none (it proposes from the one
        // it holds).
        assert_eq!(
            b.create(
                draft("x", "frontend"),
                &worker("w1", "frontend"),
                &roles(),
                1
            )
            .unwrap_err()
            .code(),
            "denied"
        );
        // Only the frontend role claims it.
        assert_eq!(
            b.claim(1, &worker("w2", "backend"), &roles(), 2)
                .unwrap_err()
                .code(),
            "denied"
        );
        let c = b.claim(1, &worker("w1", "frontend"), &roles(), 2).unwrap();
        assert_eq!(c.task.status, TaskStatus::Claimed);
        assert_eq!(c.task.claimed_by.as_deref(), Some("w1"));
        assert_eq!(c.task.started_at, Some(2));
        // Claiming again is a no-op; another session cannot.
        assert!(b
            .claim(1, &worker("w1", "frontend"), &roles(), 3)
            .unwrap()
            .kinds
            .is_empty());
        assert_eq!(
            b.claim(1, &worker("w9", "frontend"), &roles(), 3)
                .unwrap_err()
                .code(),
            "conflict"
        );
        // The holder reports progress and moves it along.
        let c = b
            .update(
                1,
                TaskPatch {
                    status: Some(TaskStatus::InProgress),
                    note: Some("form drafted".into()),
                    ..Default::default()
                },
                &worker("w1", "frontend"),
                &roles(),
                4,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Started) && c.is(ChangeKind::Note));
        // A worker cannot reprioritise, edit or mark done directly.
        for patch in [
            TaskPatch {
                priority: Some(0),
                ..Default::default()
            },
            TaskPatch {
                title: Some("x".into()),
                ..Default::default()
            },
        ] {
            assert_eq!(
                b.update(1, patch, &worker("w1", "frontend"), &roles(), 5)
                    .unwrap_err()
                    .code(),
                "denied"
            );
        }
        assert_eq!(
            b.update(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Done),
                    ..Default::default()
                },
                &worker("w1", "frontend"),
                &roles(),
                5
            )
            .unwrap_err()
            .code(),
            "conflict"
        );
        // Another worker cannot touch it at all.
        assert_eq!(
            b.update(
                1,
                TaskPatch {
                    note: Some("hi".into()),
                    ..Default::default()
                },
                &worker("w2", "backend"),
                &roles(),
                5
            )
            .unwrap_err()
            .code(),
            "denied"
        );
        // Finished by the worker: review first.
        let c = b
            .finish(
                1,
                TaskReport {
                    summary: "Form and validation".into(),
                    branch: Some("worktree-frontend".into()),
                    changed_files: vec!["src/app/login.ts".into()],
                    ..Default::default()
                },
                Outcome::Done,
                true,
                &worker("w1", "frontend"),
                6,
            )
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Review);
        assert!(c.is(ChangeKind::Review) && !c.ended());
        // The lead accepts it.
        let c = b
            .update(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Done),
                    ..Default::default()
                },
                &lead(),
                &roles(),
                7,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Done) && c.ended());
        assert_eq!(c.task.ended_at, Some(7));
        assert!(c.task.history.iter().any(|h| h.action == "claimed"));
    }

    #[test]
    fn the_lead_sends_work_back_with_an_escalation_and_the_user_manages() {
        let mut b = Board::new("/p");
        b.create(draft("A", "backend"), &lead(), &roles(), 1)
            .unwrap();
        b.assign(1, "w1", &role_ref("backend"), 2).unwrap();
        let c = b
            .finish(
                1,
                TaskReport {
                    summary: "tried".into(),
                    ..Default::default()
                },
                Outcome::Failed,
                true,
                &worker("w1", "backend"),
                3,
            )
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Failed);
        assert!(c.ended());
        let c = b
            .update(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Todo),
                    escalate: true,
                    ..Default::default()
                },
                &lead(),
                &roles(),
                4,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Reopened) && c.is(ChangeKind::Escalated));
        assert_eq!(c.task.escalations, 1);
        assert!(c.task.claimed_by.is_none());
        // Escalate needs a send-back.
        assert_eq!(
            b.update(
                1,
                TaskPatch {
                    escalate: true,
                    ..Default::default()
                },
                &lead(),
                &roles(),
                5
            )
            .unwrap_err()
            .code(),
            "invalid_arguments"
        );
        // The user reprioritises, reassigns and cancels.
        let user = Actor::User("phone".into());
        let c = b
            .update(
                1,
                TaskPatch {
                    priority: Some(0),
                    role: Some("frontend".into()),
                    ..Default::default()
                },
                &user,
                &roles(),
                6,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Reprioritised) && c.is(ChangeKind::Reassigned));
        assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(1));
        assert_eq!(
            b.update(
                1,
                TaskPatch {
                    role: Some("nobody".into()),
                    ..Default::default()
                },
                &user,
                &roles(),
                7
            )
            .unwrap_err()
            .code(),
            "invalid_arguments"
        );
        let c = b
            .update(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Cancelled),
                    ..Default::default()
                },
                &user,
                &roles(),
                8,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Cancelled) && c.ended());
        assert!(b.next_for(&role_ref("frontend")).is_none());
    }

    #[test]
    fn blocked_tasks_wait_and_released_ones_return() {
        let mut b = Board::new("/p");
        b.create(draft("A", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        b.create(
            TaskDraft {
                priority: Some(0),
                ..draft("B", "frontend")
            },
            &lead(),
            &roles(),
            2,
        )
        .unwrap();
        assert_eq!(
            b.next_for(&role_ref("frontend")).map(|t| t.id),
            Some(2),
            "P0 first"
        );
        b.assign(2, "w1", &role_ref("frontend"), 3).unwrap();
        assert_eq!(b.held_by("w1").map(|t| t.id), Some(2));
        let c = b
            .update(
                2,
                TaskPatch {
                    blocked: Some("Which API?".into()),
                    ..Default::default()
                },
                &worker("w1", "frontend"),
                &roles(),
                4,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Blocked));
        let c = b
            .update(
                2,
                TaskPatch {
                    blocked: Some(String::new()),
                    ..Default::default()
                },
                &lead(),
                &roles(),
                5,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Unblocked));
        let released = b.release("w1", "its session ended", 6);
        assert_eq!(released.len(), 1);
        assert_eq!(b.get(2).unwrap().status, TaskStatus::Todo);
        assert!(b.held_by("w1").is_none());
    }

    #[test]
    fn a_new_session_takes_over_only_a_task_its_last_one_still_holds() {
        let mut b = Board::new("/p");
        b.create(draft("A", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        b.assign(1, "w1", &role_ref("frontend"), 2).unwrap();
        // The role's new session (a fork, a new conversation) holds it now…
        b.rehold(1, "w1", "w2", 3).unwrap();
        let t = b.get(1).unwrap();
        assert_eq!(
            (t.status, t.claimed_by.as_deref()),
            (TaskStatus::Claimed, Some("w2"))
        );
        let last = t.history.last().unwrap();
        assert_eq!(
            (last.action.as_str(), last.detail.as_deref()),
            ("taken over", Some("w2"))
        );
        // …and a copy that still names the one before takes nothing.
        assert_eq!(b.rehold(1, "w1", "w3", 4).unwrap_err().code(), "conflict");
        assert_eq!(b.get(1).unwrap().claimed_by.as_deref(), Some("w2"));
        // Given to another role meanwhile, then to its session: never taken
        // back.
        b.update(
            1,
            TaskPatch {
                role: Some("backend".into()),
                ..Default::default()
            },
            &lead(),
            &roles(),
            5,
        )
        .unwrap();
        assert_eq!(b.rehold(1, "w2", "w4", 6).unwrap_err().code(), "conflict");
        assert_eq!(b.get(1).unwrap().status, TaskStatus::Todo);
        b.assign(1, "wb", &role_ref("backend"), 7).unwrap();
        assert_eq!(b.rehold(1, "w2", "w4", 8).unwrap_err().code(), "conflict");
        assert_eq!(b.get(1).unwrap().claimed_by.as_deref(), Some("wb"));
        // Back on the board, or ended: neither.
        b.release("wb", "its session ended", 9);
        assert_eq!(b.rehold(1, "wb", "w5", 10).unwrap_err().code(), "conflict");
        b.assign(1, "wb", &role_ref("backend"), 11).unwrap();
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Cancelled),
                ..Default::default()
            },
            &lead(),
            &roles(),
            12,
        )
        .unwrap();
        assert_eq!(b.rehold(1, "wb", "w5", 13).unwrap_err().code(), "conflict");
        // The session that holds it goes on with it: nothing to record.
        b.create(draft("B", "frontend"), &lead(), &roles(), 14)
            .unwrap();
        b.assign(2, "w6", &role_ref("frontend"), 15).unwrap();
        let before = b.get(2).unwrap().history.len();
        b.rehold(2, "w6", "w6", 16).unwrap();
        assert_eq!(b.get(2).unwrap().history.len(), before);
        assert_eq!(b.rehold(9, "w6", "w7", 17).unwrap_err().code(), "not_found");
    }

    #[test]
    fn each_round_of_a_task_starts_at_its_own_assignment() {
        let mut b = Board::new("/w/app");
        b.create(draft("Login", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        let c = b.assign(1, "w1", &role_ref("frontend"), 2).unwrap();
        assert_eq!(
            (c.task.started_at, c.task.round_started_at),
            (Some(2), Some(2))
        );
        // A new session that takes it over goes on with the same round.
        b.rehold(1, "w1", "w2", 3).unwrap();
        assert_eq!(b.get(1).unwrap().round_started_at, Some(2));
        // Sent back from review, its next round begins when it is handed out
        // again; the task still says when it was first claimed.
        b.finish(
            1,
            TaskReport {
                summary: "Form done".into(),
                ..Default::default()
            },
            Outcome::Done,
            true,
            &worker("w2", "frontend"),
            4,
        )
        .unwrap();
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Todo),
                ..Default::default()
            },
            &lead(),
            &roles(),
            5,
        )
        .unwrap();
        let c = b.claim(1, &worker("w2", "frontend"), &roles(), 6).unwrap();
        assert_eq!(
            (c.task.started_at, c.task.round_started_at),
            (Some(2), Some(6))
        );
        // Claiming what it holds already changes nothing.
        let c = b.claim(1, &worker("w2", "frontend"), &roles(), 7).unwrap();
        assert_eq!(c.task.round_started_at, Some(6));
        let json = serde_json::to_value(b.get(1).unwrap()).unwrap();
        assert_eq!(json["roundStartedAt"], 6);
        assert_eq!(json["startedAt"], 2);
    }

    #[test]
    fn text_is_cleaned_and_bounded() {
        let mut b = Board::new("/p");
        let c = b
            .create(
                TaskDraft {
                    title: format!("  bell\u{7} {}", "x".repeat(500)),
                    acceptance: vec!["".into(), " one ".into()],
                    priority: Some(1),
                    class: Some("implement".into()),
                    ..Default::default()
                },
                &Actor::User("mac".into()),
                &roles(),
                1,
            )
            .unwrap();
        assert!(!c.task.title.contains('\u{7}'));
        assert_eq!(c.task.title.chars().count(), 200);
        assert_eq!(c.task.acceptance, vec!["one".to_string()]);
        assert_eq!(
            b.create(
                TaskDraft {
                    title: "x".into(),
                    class: Some("dance".into()),
                    ..Default::default()
                },
                &lead(),
                &roles(),
                1
            )
            .unwrap_err()
            .code(),
            "invalid_arguments"
        );
        assert_eq!(
            b.create(
                TaskDraft {
                    title: "x".into(),
                    priority: Some(9),
                    ..Default::default()
                },
                &lead(),
                &roles(),
                1
            )
            .unwrap_err()
            .code(),
            "invalid_arguments"
        );
    }

    fn user() -> Actor {
        Actor::User("desktop".into())
    }

    fn set(title: &str) -> GoalDraft {
        GoalDraft {
            title: title.into(),
            ..Default::default()
        }
    }

    fn to(status: GoalStatus) -> GoalPatch {
        GoalPatch {
            status: Some(status),
            ..Default::default()
        }
    }

    #[test]
    fn goals_are_set_closed_with_a_report_and_cancelled_with_their_tasks() {
        let mut b = Board::new("/p");
        // The lead, the user and Mother Claude set goals; a worker does not.
        let w = worker("w1", "frontend");
        assert_eq!(
            b.create_goal(set("x"), &w, &GoalRule::default(), 1)
                .unwrap_err()
                .code(),
            "denied"
        );
        assert_eq!(
            b.create_goal(set("  "), &lead(), &GoalRule::default(), 1)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        let ended = GoalDraft {
            status: Some(GoalStatus::Done),
            ..set("x")
        };
        assert_eq!(
            b.create_goal(ended, &lead(), &GoalRule::default(), 1)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        let two_lines = GoalDraft {
            plan_ref: Some("docs/a.md\ndocs/b.md".into()),
            ..set("x")
        };
        assert_eq!(
            b.create_goal(two_lines, &lead(), &GoalRule::default(), 1)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        let login = GoalDraft {
            brief: "Sign in and out.".into(),
            plan_ref: Some("docs/plans/login.md".into()),
            ..set("Login")
        };
        let c = b
            .create_goal(login, &user(), &GoalRule::default(), 1)
            .unwrap();
        assert_eq!(c.goal.id, 1);
        assert_eq!(c.goal.status, GoalStatus::Planning);
        assert_eq!(c.goal.created_by, "user (desktop)");
        assert_eq!(c.goal.plan_ref.as_deref(), Some("docs/plans/login.md"));
        assert!(c.goal.by_user() && c.is(GoalChangeKind::Created));
        let docs = GoalDraft {
            status: Some(GoalStatus::Active),
            ..set("Docs")
        };
        let c = b
            .create_goal(docs, &lead(), &GoalRule::default(), 2)
            .unwrap();
        assert_eq!((c.goal.id, c.goal.status), (2, GoalStatus::Active));
        assert!(!c.goal.by_user());

        // A task is for an open goal of the board.
        let for_goal = |id: u64, title: &str| TaskDraft {
            goal_id: Some(id),
            ..draft(title, "frontend")
        };
        let t = b.create(for_goal(1, "Form"), &lead(), &roles(), 3).unwrap();
        let tid = t.task.id;
        assert_eq!(t.task.goal_id, Some(1));
        assert_eq!(t.task.row().goal_id, Some(1));
        let e = b
            .create(for_goal(9, "x"), &lead(), &roles(), 3)
            .unwrap_err();
        assert_eq!(e.to_string(), "No goal 9 on this board (open goals: 1, 2).");
        let rows = b.goal_rows();
        assert_eq!((rows[0].id, rows[0].tasks, rows[0].open), (1, 1, 1));

        // Done: once its tasks ended, and with a report.
        let done = |report: Option<&str>| GoalPatch {
            report: report.map(str::to_string),
            ..to(GoalStatus::Done)
        };
        let e = b
            .update_goal(1, done(Some("ok")), &lead(), &GoalRule::default(), 4)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string().contains("tasks that have not ended (1)"),
            "{e}"
        );
        let e = b
            .update_goal(2, done(None), &lead(), &GoalRule::default(), 4)
            .unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        let c = b
            .update_goal(2, done(Some("Written.")), &lead(), &GoalRule::default(), 5)
            .unwrap();
        assert!(c.is(GoalChangeKind::Status) && c.is(GoalChangeKind::Reported));
        assert_eq!((c.before, c.goal.ended_at), (GoalStatus::Active, Some(5)));
        // An ended goal takes no task and ends no other way.
        let e = b
            .create(for_goal(2, "x"), &lead(), &roles(), 6)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        let e = b
            .update_goal(
                2,
                to(GoalStatus::Cancelled),
                &lead(),
                &GoalRule::default(),
                6,
            )
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        let rename = GoalPatch {
            title: Some("y".into()),
            ..Default::default()
        };
        assert_eq!(
            b.update_goal(1, rename, &w, &GoalRule::default(), 6)
                .unwrap_err()
                .code(),
            "denied"
        );
        assert_eq!(
            b.update_goal(7, to(GoalStatus::Active), &lead(), &GoalRule::default(), 6)
                .unwrap_err()
                .code(),
            "not_found"
        );

        // Cancelled: its open tasks with it, their holders named (its plan
        // approved first: its task waited until then).
        b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 6)
            .unwrap();
        assert_eq!(b.settle(6).len(), 1);
        b.assign(tid, "w1", &role_ref("frontend"), 6).unwrap();
        let c = b
            .update_goal(
                1,
                to(GoalStatus::Cancelled),
                &user(),
                &GoalRule::default(),
                7,
            )
            .unwrap();
        assert_eq!(c.tasks.len(), 1);
        assert_eq!(c.tasks[0].task.status, TaskStatus::Cancelled);
        assert_eq!(c.tasks[0].held_by.as_deref(), Some("w1"));
        assert_eq!(b.get(tid).unwrap().claimed_by, None);
        // Its task opens again only with its goal, or for another one.
        let again = TaskPatch {
            status: Some(TaskStatus::Todo),
            ..Default::default()
        };
        let e = b
            .update(tid, again.clone(), &lead(), &roles(), 8)
            .unwrap_err();
        assert!(e.to_string().contains("open the goal again first"), "{e}");
        let c = b
            .update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 9)
            .unwrap();
        assert_eq!((c.before, c.goal.ended_at), (GoalStatus::Cancelled, None));
        b.update(tid, again, &lead(), &roles(), 10).unwrap();
        // A manager moves a task to another open goal, or out of every one.
        let moved = |g: u64| TaskPatch {
            goal_id: Some(g),
            ..Default::default()
        };
        assert_eq!(
            b.update(tid, moved(2), &lead(), &roles(), 11)
                .unwrap_err()
                .code(),
            "conflict"
        );
        assert_eq!(
            b.update(tid, moved(1), &w, &roles(), 11)
                .unwrap_err()
                .code(),
            "denied"
        );
        let c = b.update(tid, moved(0), &user(), &roles(), 11).unwrap();
        assert_eq!(c.task.goal_id, None);
    }

    #[test]
    fn a_goals_plan_keeps_its_tasks_waiting_until_it_is_approved() {
        let mut b = Board::new("/p");
        let rule = GoalRule::default();
        let w = worker("w1", "frontend");
        b.create_goal(set("Login"), &lead(), &rule, 1).unwrap();
        let ready = GoalDraft {
            status: Some(GoalStatus::Active),
            ..set("Docs")
        };
        b.create_goal(ready, &user(), &rule, 1).unwrap();
        let in_goal = |title: &str, goal: u64| TaskDraft {
            goal_id: Some(goal),
            ..draft(title, "frontend")
        };
        // A task of a goal still planning waits, its blocked text saying so.
        let a = b.create(in_goal("Form", 1), &lead(), &roles(), 2).unwrap();
        let text = "Waits for the plan of goal 1 to be approved.";
        assert_eq!(
            a.task.wait.as_ref().map(|w| (w.kind.clone(), w.on.clone())),
            Some((WaitKind::Goal, vec![1]))
        );
        assert_eq!(a.task.blocked.as_deref(), Some(text));
        assert_eq!(a.task.history.last().unwrap().action, "waits");
        // One of an active goal, or of none, does not.
        let d = b.create(in_goal("Guide", 2), &lead(), &roles(), 2).unwrap();
        assert!(!d.task.waits());
        assert_eq!(
            b.next_for(&role_ref("frontend")).map(|t| t.id),
            Some(d.task.id)
        );
        b.update(
            d.task.id,
            TaskPatch {
                status: Some(TaskStatus::Cancelled),
                ..Default::default()
            },
            &lead(),
            &roles(),
            2,
        )
        .unwrap();
        assert_eq!(
            b.next_for(&role_ref("frontend")),
            None,
            "the waiting one is never next"
        );
        assert_eq!(b.claim(1, &w, &roles(), 3).unwrap_err().code(), "conflict");
        assert_eq!(
            b.assign(1, "w1", &role_ref("frontend"), 3)
                .unwrap_err()
                .code(),
            "conflict"
        );
        // The wait is Mother Claude's: unblocking it by hand is refused…
        let unblock = TaskPatch {
            blocked: Some(String::new()),
            ..Default::default()
        };
        for who in [lead(), user()] {
            let e = b.update(1, unblock.clone(), &who, &roles(), 3).unwrap_err();
            assert_eq!(e.code(), "conflict");
            assert!(
                e.to_string().contains("waits for the plan of goal 1"),
                "{e}"
            );
        }
        // …but a reason somebody gave comes and goes over it.
        let why = TaskPatch {
            blocked: Some("Ask the designer first.".into()),
            ..Default::default()
        };
        let t = b.update(1, why, &user(), &roles(), 3).unwrap().task;
        assert_eq!(t.blocked.as_deref(), Some("Ask the designer first."));
        assert!(t.wait.is_some());
        let t = b
            .update(1, unblock.clone(), &user(), &roles(), 3)
            .unwrap()
            .task;
        assert_eq!(t.blocked.as_deref(), Some(text), "still waiting");
        // The lead approves its own plan: the task may start, and the goal
        // keeps where its work starts.
        let approve = GoalRule {
            by_user: false,
            base: Some("abc123".into()),
            ..Default::default()
        };
        let c = b
            .update_goal(1, to(GoalStatus::Active), &lead(), &approve, 4)
            .unwrap();
        assert_eq!(c.goal.status, GoalStatus::Active);
        assert_eq!(c.goal.base.as_deref(), Some("abc123"));
        let settled = b.settle(4);
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Unblocked]);
        assert_eq!(settled[0].actor, Actor::System);
        assert!(!settled[0].task.waits());
        assert_eq!(settled[0].task.history.last().unwrap().action, "ready");
        assert!(b.settle(4).is_empty(), "settled once");
        assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(1));
        // Put back to planning, it waits again.
        b.update_goal(1, to(GoalStatus::Planning), &user(), &rule, 5)
            .unwrap();
        let settled = b.settle(5);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
        assert_eq!(settled[0].task.blocked.as_deref(), Some(text));
        // The user approves this team's plans: the lead's `active` asks,
        // once, and the goal stays planning.
        let asks = GoalRule {
            by_user: true,
            base: Some("def456".into()),
            ..Default::default()
        };
        let c = b
            .update_goal(1, to(GoalStatus::Active), &lead(), &asks, 6)
            .unwrap();
        assert_eq!(c.kinds, vec![GoalChangeKind::Asked]);
        assert_eq!(
            (c.goal.status, c.goal.asked_at),
            (GoalStatus::Planning, Some(6))
        );
        let again = b
            .update_goal(1, to(GoalStatus::Active), &lead(), &asks, 7)
            .unwrap();
        assert!(again.kinds.is_empty());
        assert_eq!(again.goal.asked_at, Some(6));
        assert!(b.settle(7).is_empty(), "nothing starts on an ask");
        // Sent back: the user's, with what to change.
        assert_eq!(
            b.send_back(1, "Smaller.", &lead(), 8).unwrap_err().code(),
            "denied"
        );
        assert_eq!(
            b.send_back(1, "  ", &user(), 8).unwrap_err().code(),
            "invalid_arguments"
        );
        let c = b.send_back(1, "Split the form.", &user(), 8).unwrap();
        assert_eq!(c.kinds, vec![GoalChangeKind::SentBack]);
        assert_eq!(c.goal.asked_at, None);
        let last = c.goal.history.last().unwrap();
        assert_eq!(
            (last.action.as_str(), last.detail.as_deref()),
            ("sent back", Some("Split the form."))
        );
        assert_eq!(
            b.send_back(1, "Again.", &user(), 8).unwrap_err().code(),
            "conflict"
        );
        // Asked again and approved by the user: the first base stays.
        b.update_goal(1, to(GoalStatus::Active), &lead(), &asks, 9)
            .unwrap();
        let c = b
            .update_goal(1, to(GoalStatus::Active), &user(), &asks, 10)
            .unwrap();
        assert_eq!((c.goal.status, c.goal.asked_at), (GoalStatus::Active, None));
        assert_eq!(c.goal.base.as_deref(), Some("abc123"));
        assert_eq!(b.settle(10)[0].kinds, vec![ChangeKind::Unblocked]);
        // The lead's new goal starts in planning however it asks, and an
        // ended one it opens again is planning too.
        let eager = GoalDraft {
            status: Some(GoalStatus::Active),
            ..set("Payments")
        };
        let c = b.create_goal(eager, &lead(), &asks, 11).unwrap();
        assert_eq!(c.goal.status, GoalStatus::Planning);
        let id = c.goal.id;
        b.update_goal(id, to(GoalStatus::Cancelled), &lead(), &asks, 11)
            .unwrap();
        let c = b
            .update_goal(id, to(GoalStatus::Active), &lead(), &asks, 12)
            .unwrap();
        assert_eq!(
            (c.goal.status, c.goal.asked_at),
            (GoalStatus::Planning, None)
        );
        // A task held while its goal went back to planning keeps going; let
        // go, it waits.
        b.claim(1, &w, &roles(), 13).unwrap();
        b.update_goal(1, to(GoalStatus::Planning), &user(), &rule, 13)
            .unwrap();
        assert!(b.settle(13).is_empty(), "held: no wait");
        let released = b.release("w1", "its session ended", 14);
        assert_eq!(released[0].task.blocked.as_deref(), Some(text));
        // A board an older version wrote, its text cleared: it waits again.
        b.tasks[0].blocked = None;
        let settled = b.settle(15);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
        assert_eq!(settled[0].task.blocked.as_deref(), Some(text));
        // A wait a newer version set stays as it is.
        let read: Task = serde_json::from_value(serde_json::json!({
            "id": 9, "title": "x", "status": "todo", "goalId": 1,
            "blocked": "Waits for a vote.", "wait": { "kind": "vote", "on": [3], "why": 1 }
        }))
        .unwrap();
        assert_eq!(
            read.wait.as_ref().unwrap().kind,
            WaitKind::Other("vote".into())
        );
        b.tasks.push(read);
        assert!(b.settle(16).is_empty());
        let v = serde_json::to_value(b.get(9).unwrap()).unwrap();
        assert_eq!(
            v["wait"],
            serde_json::json!({ "kind": "vote", "on": [3], "why": 1 })
        );
        assert_eq!(v["blocked"], "Waits for a vote.");
        // The lead finishes a waiting task itself: no wait is left on it.
        let c = b
            .finish(
                1,
                TaskReport {
                    summary: "Done by hand.".into(),
                    ..Default::default()
                },
                Outcome::Done,
                true,
                &lead(),
                17,
            )
            .unwrap();
        assert_eq!(
            (
                c.task.status,
                c.task.wait.is_none(),
                c.task.blocked.is_none()
            ),
            (TaskStatus::Done, true, true)
        );
    }

    fn after(title: &str, role: &str, on: &[u64]) -> TaskDraft {
        TaskDraft {
            depends_on: on.to_vec(),
            ..draft(title, role)
        }
    }

    fn status(s: TaskStatus) -> TaskPatch {
        TaskPatch {
            status: Some(s),
            ..Default::default()
        }
    }

    #[test]
    fn a_task_starts_once_what_it_depends_on_is_done() {
        let mut b = Board::new("/p");
        let api = b
            .create(draft("API", "backend"), &lead(), &roles(), 1)
            .unwrap()
            .task
            .id;
        // A task waits for what it builds on, its blocked text saying so.
        let form = b
            .create(after("Form", "frontend", &[api]), &lead(), &roles(), 1)
            .unwrap()
            .task;
        assert_eq!(form.depends_on, vec![api]);
        let w = form.wait.clone().unwrap();
        assert_eq!((w.kind, w.on, w.ended), (WaitKind::Deps, vec![api], vec![]));
        assert_eq!(
            form.blocked.as_deref(),
            Some("Waits for task 1 to be done.")
        );
        assert_eq!(b.next_for(&role_ref("frontend")), None);
        assert_eq!(
            b.assign(form.id, "wf", &role_ref("frontend"), 2)
                .unwrap_err()
                .code(),
            "conflict"
        );
        // Finished by its worker, the API is not done yet: in review.
        b.assign(api, "wb", &role_ref("backend"), 2).unwrap();
        let done = TaskReport {
            summary: "In.".into(),
            ..Default::default()
        };
        b.finish(api, done, Outcome::Done, true, &worker("wb", "backend"), 3)
            .unwrap();
        assert!(b.settle(3).is_empty(), "in review is not done");
        // Accepted: the form may start, by itself.
        b.update(api, status(TaskStatus::Done), &lead(), &roles(), 4)
            .unwrap();
        let settled = b.settle(4);
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].task.id, form.id);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Unblocked]);
        assert_eq!(settled[0].actor, Actor::System);
        assert_eq!(settled[0].task.blocked, None);
        assert_eq!(settled[0].task.history.last().unwrap().action, "ready");
        assert_eq!(
            b.next_for(&role_ref("frontend")).map(|t| t.id),
            Some(form.id)
        );
        // One that depends on a task done already never waits.
        let docs = b
            .create(after("Docs", "frontend", &[api]), &lead(), &roles(), 5)
            .unwrap()
            .task;
        assert!(!docs.waits());

        // ── one it depends on ends without being done ──
        let schema = b
            .create(draft("Schema", "backend"), &lead(), &roles(), 6)
            .unwrap()
            .task
            .id;
        let table = b
            .create(
                after("Table", "frontend", &[schema, api]),
                &lead(),
                &roles(),
                6,
            )
            .unwrap()
            .task;
        assert_eq!(
            table.wait.as_ref().unwrap().on,
            vec![schema],
            "the API is done"
        );
        b.update(schema, status(TaskStatus::Failed), &user(), &roles(), 7)
            .unwrap();
        let settled = b.settle(7);
        assert_eq!(settled.len(), 1);
        assert_eq!(
            settled[0].kinds,
            vec![ChangeKind::Blocked, ChangeKind::Stuck]
        );
        let stuck = "Cannot start: task 4 ended without being done (reopen it, or change \
                     dependsOn).";
        assert_eq!(settled[0].task.blocked.as_deref(), Some(stuck));
        assert_eq!(settled[0].task.wait.as_ref().unwrap().ended, vec![schema]);
        assert!(b.settle(8).is_empty(), "said once");
        // Nobody clears that by hand…
        let unblock = TaskPatch {
            blocked: Some(String::new()),
            ..Default::default()
        };
        let e = b
            .update(table.id, unblock.clone(), &lead(), &roles(), 8)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert_eq!(
            e.to_string(),
            "Task 5 cannot start: task 4 ended without being done. Reopen it, or change what it \
             depends on (dependsOn)."
        );
        // …the task it depends on opened again, it waits as before, and is
        // not said to be stuck.
        b.update(schema, status(TaskStatus::Todo), &lead(), &roles(), 9)
            .unwrap();
        let settled = b.settle(9);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
        assert_eq!(
            settled[0].task.blocked.as_deref(),
            Some("Waits for task 4 to be done.")
        );
        let e = b
            .update(table.id, unblock.clone(), &user(), &roles(), 9)
            .unwrap_err();
        assert!(
            e.to_string()
                .starts_with("Task 5 waits for task 4 to be done, and starts once it is"),
            "{e}"
        );
        // Cancelled, it is stuck again — and the lead hears of it again.
        b.update(schema, status(TaskStatus::Cancelled), &lead(), &roles(), 10)
            .unwrap();
        assert_eq!(
            b.settle(10)[0].kinds,
            vec![ChangeKind::Blocked, ChangeKind::Stuck]
        );
        // What it depends on is the lead's or the user's to change: without
        // the cancelled one, it may start.
        let mine = TaskPatch {
            depends_on: Some(vec![]),
            ..Default::default()
        };
        assert_eq!(
            b.update(
                table.id,
                mine.clone(),
                &worker("wf", "frontend"),
                &roles(),
                11
            )
            .unwrap_err()
            .code(),
            "denied"
        );
        let c = b.update(table.id, mine, &lead(), &roles(), 11).unwrap();
        assert!(c.kinds.contains(&ChangeKind::Edited));
        assert!(
            c.task.depends_on.is_empty() && !c.task.waits(),
            "{:?}",
            c.task
        );
        let actions: Vec<&str> = c.task.history.iter().map(|h| h.action.as_str()).collect();
        assert!(actions.ends_with(&["depends", "ready"]), "{actions:?}");
        // A goal's plan comes first: approved, the task waits for its
        // dependencies, then starts.
        b.create_goal(set("Later"), &lead(), &GoalRule::default(), 12)
            .unwrap();
        let in_goal = TaskDraft {
            goal_id: Some(1),
            ..after("Polish", "frontend", &[schema])
        };
        let polish = b.create(in_goal, &lead(), &roles(), 12).unwrap().task;
        assert_eq!(polish.wait.as_ref().unwrap().kind, WaitKind::Goal);
        b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 13)
            .unwrap();
        let settled = b.settle(13);
        let w = settled[0].task.wait.as_ref().unwrap();
        assert_eq!(
            (w.kind.clone(), w.ended.clone()),
            (WaitKind::Deps, vec![schema])
        );
    }

    #[test]
    fn what_a_task_depends_on_is_checked_and_kept() {
        let mut b = Board::new("/p");
        for t in ["A", "B", "C"] {
            b.create(draft(t, "frontend"), &lead(), &roles(), 1)
                .unwrap();
        }
        let refused = |b: &mut Board, id: u64, on: Vec<u64>| {
            let patch = TaskPatch {
                depends_on: Some(on),
                ..Default::default()
            };
            let e = b.update(id, patch, &lead(), &roles(), 2).unwrap_err();
            assert_eq!(e.code(), "invalid_arguments", "{e}");
            e.to_string()
        };
        assert_eq!(
            refused(&mut b, 1, vec![1]),
            "Task 1 cannot depend on itself."
        );
        assert!(refused(&mut b, 1, vec![9]).starts_with("No task 9 on this board"));
        assert_eq!(
            refused(&mut b, 1, (2..=18).collect()),
            "A task depends on at most 16 others."
        );
        // Each one once.
        let d = b
            .create(after("D", "frontend", &[1, 1, 2]), &lead(), &roles(), 3)
            .unwrap()
            .task;
        assert_eq!(d.depends_on, vec![1, 2]);
        assert_eq!(
            d.blocked.as_deref(),
            Some("Waits for tasks 1, 2 to be done.")
        );
        // A cycle never starts: refused, named.
        let on = |b: &mut Board, id: u64, deps: Vec<u64>| {
            let patch = TaskPatch {
                depends_on: Some(deps),
                ..Default::default()
            };
            b.update(id, patch, &user(), &roles(), 4).unwrap();
        };
        on(&mut b, 2, vec![3]);
        on(&mut b, 3, vec![1]);
        assert_eq!(
            refused(&mut b, 1, vec![2]),
            "That would be a cycle, which never starts: task 1 → task 2 → task 3 → task 1 (each \
             waits for the next)."
        );
        assert!(refused(&mut b, 1, vec![4]).contains("task 1 → task 4 → task 1"));
        assert!(b.get(1).unwrap().depends_on.is_empty(), "nothing changed");
        // A dependency is in the task's row and in its JSON.
        let row = serde_json::to_value(b.get(4).unwrap().row()).unwrap();
        assert_eq!(row["dependsOn"], serde_json::json!([1, 2]));
        let v = serde_json::to_value(b.get(4).unwrap()).unwrap();
        assert_eq!(v["dependsOn"], serde_json::json!([1, 2]));
        assert_eq!(
            v["wait"],
            serde_json::json!({ "kind": "deps", "on": [1, 2] }),
            "nothing ended"
        );

        // ── a board that lost its waits is repaired ──
        let mut old: Board = serde_json::from_value(serde_json::json!({
            "project": "/p", "nextId": 3,
            "tasks": [
                { "id": 1, "title": "API", "status": "in_progress", "role": "backend" },
                { "id": 2, "title": "Form", "status": "todo", "role": "frontend",
                  "dependsOn": [1] }
            ]
        }))
        .unwrap();
        assert_eq!(
            old.next_for(&role_ref("frontend")).map(|t| t.id),
            Some(2),
            "unguarded"
        );
        let settled = old.settle(5);
        assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
        assert_eq!(
            settled[0].task.blocked.as_deref(),
            Some("Waits for task 1 to be done.")
        );
        assert_eq!(old.next_for(&role_ref("frontend")), None);
        // A task no longer on the board counts as done.
        old.tasks.remove(0);
        assert_eq!(old.settle(6)[0].kinds, vec![ChangeKind::Unblocked]);

        // ── what an open task depends on outlives the board's bound ──
        let mut big = Board::new("/p");
        for id in 1..=MAX_TASKS as u64 + 1 {
            big.tasks.push(Task {
                id,
                title: "x".into(),
                status: TaskStatus::Done,
                ended_at: Some(id as i64),
                ..Default::default()
            });
        }
        big.tasks.push(Task {
            id: 9999,
            title: "open".into(),
            depends_on: vec![1],
            ..Default::default()
        });
        big.prune();
        assert_eq!(big.tasks.len(), MAX_TASKS);
        assert!(big.get(1).is_some(), "an open task depends on it");
        assert!(
            big.get(2).is_none() && big.get(3).is_none(),
            "the oldest others went"
        );
    }

    #[test]
    fn a_refused_change_changes_nothing() {
        let mut b = Board::new("/p");
        for t in ["API", "Form"] {
            b.create(draft(t, "frontend"), &lead(), &roles(), 1)
                .unwrap();
        }
        b.assign(2, "wf", &role_ref("frontend"), 2).unwrap();
        let was = serde_json::to_value(&b).unwrap();
        let (holder, lead) = (worker("wf", "frontend"), lead());
        // Each of these used to be refused after its first parts were
        // written.
        let refused = [
            // The holder's note and reason, with a move only the lead makes.
            (
                &holder,
                TaskPatch {
                    note: Some("Drafted.".into()),
                    blocked: Some("Needs the API.".into()),
                    status: Some(TaskStatus::Done),
                    ..Default::default()
                },
                "conflict",
            ),
            // A priority, then an empty title.
            (
                &lead,
                TaskPatch {
                    priority: Some(0),
                    title: Some(" ".into()),
                    ..Default::default()
                },
                "invalid_arguments",
            ),
            // What it depends on, then an empty title.
            (
                &lead,
                TaskPatch {
                    depends_on: Some(vec![1]),
                    title: Some(String::new()),
                    ..Default::default()
                },
                "invalid_arguments",
            ),
            // A priority, then a class that is none.
            (
                &lead,
                TaskPatch {
                    priority: Some(1),
                    class: Some("nonsense".into()),
                    ..Default::default()
                },
                "invalid_arguments",
            ),
            // Another role, which takes it from its holder, then escalated
            // without being sent back.
            (
                &lead,
                TaskPatch {
                    role: Some("backend".into()),
                    escalate: true,
                    ..Default::default()
                },
                "invalid_arguments",
            ),
            // Another role, then done: back in todo, nobody finished it.
            (
                &lead,
                TaskPatch {
                    role: Some("backend".into()),
                    status: Some(TaskStatus::Done),
                    ..Default::default()
                },
                "conflict",
            ),
        ];
        for (actor, patch, code) in refused {
            let e = b.update(2, patch.clone(), actor, &roles(), 3).unwrap_err();
            assert_eq!(e.code(), code, "{patch:?}: {e}");
            assert_eq!(serde_json::to_value(&b).unwrap(), was, "{patch:?}");
        }
        // Without what was refused, each goes through.
        let c = b
            .update(
                2,
                TaskPatch {
                    note: Some("Drafted.".into()),
                    status: Some(TaskStatus::InProgress),
                    ..Default::default()
                },
                &holder,
                &roles(),
                4,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Started) && c.is(ChangeKind::Note));
        let c = b
            .update(
                2,
                TaskPatch {
                    status: Some(TaskStatus::Todo),
                    escalate: true,
                    ..Default::default()
                },
                &lead,
                &roles(),
                5,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Escalated) && c.task.claimed_by.is_none());
        let c = b
            .update(
                2,
                TaskPatch {
                    role: Some("backend".into()),
                    priority: Some(1),
                    ..Default::default()
                },
                &lead,
                &roles(),
                6,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Reassigned) && c.is(ChangeKind::Reprioritised));
    }

    #[test]
    fn a_worker_proposes_a_task_and_the_lead_or_the_user_decides() {
        let mut b = Board::new("/p");
        b.create_goal(set("Login"), &lead(), &GoalRule::default(), 1)
            .unwrap();
        b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 1)
            .unwrap();
        let form = TaskDraft {
            goal_id: Some(1),
            priority: Some(1),
            ..draft("Form", "frontend")
        };
        b.create(form, &lead(), &roles(), 1).unwrap();
        b.assign(1, "wf", &role_ref("frontend"), 2).unwrap();
        let wf = worker("wf", "frontend");
        // Its task_create proposes: from the task it holds, for that task's
        // goal, never more urgent than it.
        let asked = TaskDraft {
            priority: Some(0),
            ..draft("Rate limits", "backend")
        };
        let c = b.create(asked, &wf, &roles(), 3).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::Created]);
        let t = c.task;
        assert_eq!(
            (
                t.id,
                t.parent,
                t.proposed_by.as_deref(),
                t.goal_id,
                t.priority
            ),
            (2, Some(1), Some("frontend"), Some(1), 1)
        );
        assert!(t.is_proposal());
        assert_eq!(
            t.blocked.as_deref(),
            Some("Proposed: waits for the lead or the user to accept it.")
        );
        let actions: Vec<&str> = t.history.iter().map(|h| h.action.as_str()).collect();
        assert_eq!(actions, ["proposed", "waits"]);
        assert_eq!(
            t.history[0].detail.as_deref(),
            Some("for backend, from task 1")
        );
        let row = serde_json::to_value(t.row()).unwrap();
        assert_eq!(row["proposedBy"], "frontend");
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(
            (&v["parent"], &v["proposedBy"], &v["wait"]),
            (
                &serde_json::json!(1),
                &serde_json::json!("frontend"),
                &serde_json::json!({ "kind": "proposal" })
            )
        );
        // Nobody takes it, and the board leaves it waiting.
        assert_eq!(b.next_for(&role_ref("backend")), None);
        assert_eq!(
            b.assign(2, "wb", &role_ref("backend"), 4)
                .unwrap_err()
                .code(),
            "conflict"
        );
        assert!(b.settle(4).is_empty());
        // Only the lead or the user decides on it.
        let unblock = TaskPatch {
            blocked: Some(String::new()),
            ..Default::default()
        };
        for w in [&wf, &worker("wb", "backend")] {
            let e = b.update(2, unblock.clone(), w, &roles(), 4).unwrap_err();
            assert_eq!(e.code(), "denied");
        }
        // The lead accepts it: it may start, and who proposed it stays known.
        let c = b.update(2, unblock.clone(), &lead(), &roles(), 5).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::Accepted]);
        assert!(!c.task.waits(), "{:?}", c.task);
        assert_eq!(c.task.history.last().unwrap().action, "accepted");
        assert_eq!(c.task.proposed_by.as_deref(), Some("frontend"));
        assert_eq!(b.next_for(&role_ref("backend")).map(|t| t.id), Some(2));

        // ── accepted, it waits for what else holds it back ──
        b.create_goal(set("Later"), &lead(), &GoalRule::default(), 6)
            .unwrap();
        let later = TaskDraft {
            goal_id: Some(2),
            ..draft("Audit", "backend")
        };
        let p = b.create(later, &wf, &roles(), 6).unwrap().task;
        assert_eq!(p.goal_id, Some(2), "the goal it names");
        assert_eq!(p.wait.as_ref().unwrap().kind, WaitKind::Proposal);
        let c = b
            .update(p.id, unblock.clone(), &user(), &roles(), 7)
            .unwrap();
        assert_eq!(c.task.wait.as_ref().unwrap().kind, WaitKind::Goal);
        assert_eq!(
            c.task.blocked.as_deref(),
            Some("Waits for the plan of goal 2 to be approved.")
        );

        // ── declined ──
        let p = b
            .create(draft("Dark mode", "frontend"), &wf, &roles(), 8)
            .unwrap()
            .task;
        let decline = TaskPatch {
            status: Some(TaskStatus::Cancelled),
            note: Some("Later.".into()),
            ..Default::default()
        };
        let c = b.update(p.id, decline, &lead(), &roles(), 9).unwrap();
        assert!(c.is(ChangeKind::Cancelled) && c.is(ChangeKind::Declined));
        assert!(
            c.task.wait.is_none() && c.task.blocked.is_none(),
            "{:?}",
            c.task
        );
        // An ordinary task cancelled is declined by nobody.
        let c = b.update(1, status(TaskStatus::Cancelled), &lead(), &roles(), 9);
        assert!(!c.unwrap().is(ChangeKind::Declined));
    }

    #[test]
    fn a_proposal_comes_from_the_task_its_worker_holds_and_stays_bounded() {
        let mut b = Board::new("/p");
        for t in ["A", "B"] {
            b.create(draft(t, "frontend"), &lead(), &roles(), 1)
                .unwrap();
        }
        let wf = worker("wf", "frontend");
        let e = b
            .create(draft("x", "backend"), &wf, &roles(), 2)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("you hold none"), "{e}");
        b.assign(1, "wf", &role_ref("frontend"), 2).unwrap();
        b.assign(2, "wf", &role_ref("frontend"), 2).unwrap();
        // It holds two: it names the one this comes from.
        let e = b
            .create(draft("x", "backend"), &wf, &roles(), 3)
            .unwrap_err();
        assert_eq!(
            e.to_string(),
            "You hold tasks 1, 2: name the one this comes from (parent)."
        );
        let from = |p: u64| TaskDraft {
            parent: Some(p),
            ..draft("x", "backend")
        };
        let e = b.create(from(7), &wf, &roles(), 3).unwrap_err();
        assert_eq!(e.code(), "denied");
        assert_eq!(
            b.create(from(2), &wf, &roles(), 3).unwrap().task.parent,
            Some(2)
        );
        // No model: the lead or the user chooses it.
        let with_model = TaskDraft {
            model: Some(ModelChoice::new("opus", None)),
            ..from(1)
        };
        let e = b.create(with_model, &wf, &roles(), 3).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        // At most so many of a role's wait at once…
        for _ in 1..MAX_OPEN_PROPOSALS {
            b.create(from(1), &wf, &roles(), 4).unwrap();
        }
        let e = b.create(from(1), &wf, &roles(), 5).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string()
                .starts_with("The frontend role has 5 proposals waiting for the lead"),
            "{e}"
        );
        // …another role's are its own, and one decided on no longer counts.
        let c = b
            .create(draft("C", "backend"), &lead(), &roles(), 5)
            .unwrap()
            .task
            .id;
        b.assign(c, "wb", &role_ref("backend"), 5).unwrap();
        let theirs = b
            .create(
                draft("y", "frontend"),
                &worker("wb", "backend"),
                &roles(),
                5,
            )
            .unwrap()
            .task;
        assert_eq!(theirs.proposed_by.as_deref(), Some("backend"));
        let unblock = TaskPatch {
            blocked: Some(String::new()),
            ..Default::default()
        };
        b.update(3, unblock, &lead(), &roles(), 6).unwrap();
        b.create(from(1), &wf, &roles(), 6).unwrap();
        // The lead's and the user's tasks are no proposals; theirs may come
        // from any task on the board.
        let c = b
            .create(
                TaskDraft {
                    parent: Some(1),
                    ..draft("z", "backend")
                },
                &lead(),
                &roles(),
                7,
            )
            .unwrap();
        assert_eq!(
            (c.task.parent, c.task.proposed_by.clone(), c.task.waits()),
            (Some(1), None, false)
        );
        let e = b
            .create(
                TaskDraft {
                    parent: Some(99),
                    ..draft("z", "backend")
                },
                &user(),
                &roles(),
                7,
            )
            .unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
    }

    fn report(concerns: &[&str]) -> TaskReport {
        TaskReport {
            summary: "Built it".into(),
            concerns: concerns.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }
    }

    fn logged(t: &Task, action: &str, detail: &str) -> bool {
        t.history
            .iter()
            .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
    }

    #[test]
    fn a_task_finishes_with_concerns_and_evidence() {
        let mut b = Board::new("/p");
        for t in ["A", "B", "C", "D", "E"] {
            b.create(draft(t, "frontend"), &lead(), &roles(), 1)
                .unwrap();
        }
        // A worker's concerns are reviewed, even in a team that does not
        // review; said with done, they make it done with concerns.
        let w1 = worker("w1", "frontend");
        b.claim(1, &w1, &roles(), 2).unwrap();
        let c = b
            .finish(
                1,
                report(&["The retry is untested", " "]),
                Outcome::Done,
                false,
                &w1,
                3,
            )
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Review);
        assert!(c.is(ChangeKind::Review) && !c.ended());
        assert_eq!(
            c.task.result.as_ref().unwrap().concerns,
            ["The retry is untested"]
        );
        assert!(logged(
            &c.task,
            "status",
            "claimed → review (with concerns)"
        ));
        // Done with concerns names them: refused without, nothing changed.
        let w2 = worker("w2", "frontend");
        b.claim(2, &w2, &roles(), 4).unwrap();
        for concerns in [&[][..], &["  "][..]] {
            assert_eq!(
                b.finish(2, report(concerns), Outcome::DoneWithConcerns, true, &w2, 5)
                    .unwrap_err()
                    .code(),
                "invalid_arguments"
            );
        }
        assert_eq!(b.get(2).unwrap().status, TaskStatus::Claimed);
        assert!(b.get(2).unwrap().result.is_none());
        // Evidence: the last five commands, each with the end of what it
        // printed; one without a command is none, and nothing but the
        // command, its exit code and the output is kept — never a role's
        // word that Mother Claude ran it.
        let mut evidence: Vec<Evidence> = (0..7)
            .map(|i| Evidence {
                cmd: format!("npm test -- part{i}"),
                exit: Some(i),
                tail: format!("{}end {i}\n", "x".repeat(3000)),
                verified: true,
                extra: [("pid".to_string(), serde_json::json!(42))].into(),
            })
            .collect();
        evidence.push(Evidence {
            cmd: "  ".into(),
            ..Default::default()
        });
        let c = b
            .finish(
                2,
                TaskReport {
                    summary: "Built it".into(),
                    evidence,
                    ..Default::default()
                },
                Outcome::Done,
                false,
                &w2,
                6,
            )
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Done, "no review, no concerns");
        let ev = &c.task.result.as_ref().unwrap().evidence;
        assert_eq!(ev.len(), MAX_EVIDENCE);
        assert_eq!(ev[0].cmd, "npm test -- part2");
        assert_eq!(ev[4].exit, Some(6));
        assert_eq!(ev[4].tail.chars().count(), EVIDENCE_TAIL_MAX);
        assert!(ev[4].tail.ends_with("xend 6"), "{}", ev[4].tail);
        assert!(ev.iter().all(|e| e.extra.is_empty() && !e.verified));
        // With a team that reviews, done goes to review as before.
        let w3 = worker("w3", "frontend");
        b.claim(3, &w3, &roles(), 7).unwrap();
        let c = b
            .finish(3, report(&[]), Outcome::Done, true, &w3, 8)
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Review);
        assert!(logged(&c.task, "status", "claimed → review"));
        // The lead's own concerns: it finishes the task itself, done.
        let c = b
            .finish(4, report(&["Slow"]), Outcome::Done, true, &lead(), 9)
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Done);
        assert!(logged(&c.task, "status", "todo → done (with concerns)"));
        // Failed stays failed, with what it said; five concerns at most.
        let w5 = worker("w5", "frontend");
        b.claim(5, &w5, &roles(), 10).unwrap();
        let many: Vec<String> = (0..8).map(|i| format!("concern {i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let c = b
            .finish(5, report(&many), Outcome::Failed, true, &w5, 11)
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Failed);
        let concerns = &c.task.result.as_ref().unwrap().concerns;
        assert_eq!(concerns.len(), MAX_CONCERNS);
        assert_eq!(concerns[0], "concern 0");
        // A report without them is written as before.
        let plain = serde_json::to_value(report(&[])).unwrap();
        assert_eq!(plain, serde_json::json!({"summary": "Built it"}));
        assert_eq!(
            serde_json::from_value::<Outcome>(serde_json::json!("doneWithConcerns")).unwrap(),
            Outcome::DoneWithConcerns
        );
    }

    fn needs(need: &str, question: &str) -> TaskPatch {
        TaskPatch {
            need: Some(need.into()),
            blocked: Some(question.into()),
            ..Default::default()
        }
    }

    fn ask_user() -> TaskPatch {
        TaskPatch {
            ask_user: true,
            ..Default::default()
        }
    }

    #[test]
    fn a_worker_says_what_it_needs_and_the_lead_or_the_user_answers() {
        let mut b = Board::new("/p");
        for t in ["A", "B"] {
            b.create(draft(t, "frontend"), &lead(), &roles(), 1)
                .unwrap();
        }
        let w = worker("w1", "frontend");
        b.claim(1, &w, &roles(), 2).unwrap();
        // The holder or the lead says what a task needs: one of three, with
        // its question.
        let refused = |b: &mut Board, patch: TaskPatch, actor: &Actor| {
            b.update(1, patch, actor, &roles(), 3).unwrap_err().code()
        };
        assert_eq!(
            refused(
                &mut b,
                needs("decision", "Which?"),
                &worker("w2", "frontend")
            ),
            "denied"
        );
        assert_eq!(
            refused(&mut b, needs("decision", "Which?"), &user()),
            "denied"
        );
        assert_eq!(
            refused(&mut b, needs("money", "Which?"), &w),
            "invalid_arguments"
        );
        assert_eq!(
            refused(&mut b, needs("decision", " "), &w),
            "invalid_arguments"
        );
        let bare = TaskPatch {
            need: Some("decision".into()),
            ..Default::default()
        };
        assert_eq!(refused(&mut b, bare, &w), "invalid_arguments");
        assert!(b.get(1).unwrap().blocked.is_none());
        // A decision: the lead hears of it, and the task waits while its
        // question stands — settling the board keeps it.
        let c = b
            .update(1, needs("decision", "REST or GraphQL?"), &w, &roles(), 4)
            .unwrap();
        assert!(c.is(ChangeKind::Blocked) && c.is(ChangeKind::Needs));
        assert!(!c.is(ChangeKind::AskedUser));
        let wait = c.task.wait.clone().unwrap();
        assert_eq!(wait.kind, WaitKind::Need);
        assert_eq!(wait.need.as_deref(), Some("decision"));
        assert!(!wait.ask_user);
        assert_eq!(wait.text(), "Needs a decision to go on.");
        assert_eq!(c.task.blocked.as_deref(), Some("REST or GraphQL?"));
        assert_eq!(c.task.status, TaskStatus::Claimed);
        assert!(logged(&c.task, "needs", "decision"));
        assert!(b.settle(5).is_empty());
        // Only the lead passes a question on to the user, and only one that
        // stands.
        assert_eq!(refused(&mut b, ask_user(), &w), "denied");
        assert_eq!(refused(&mut b, ask_user(), &user()), "denied");
        assert_eq!(
            b.update(2, ask_user(), &lead(), &roles(), 6)
                .unwrap_err()
                .code(),
            "conflict"
        );
        let unblock_and_ask = TaskPatch {
            blocked: Some(String::new()),
            ask_user: true,
            ..Default::default()
        };
        assert_eq!(refused(&mut b, unblock_and_ask, &lead()), "conflict");
        let c = b.update(1, ask_user(), &lead(), &roles(), 7).unwrap();
        assert!(c.is(ChangeKind::AskedUser) && !c.is(ChangeKind::Needs));
        let wait = c.task.wait.clone().unwrap();
        assert!(wait.ask_user);
        assert_eq!(wait.need.as_deref(), Some("decision"));
        assert_eq!(c.task.blocked.as_deref(), Some("REST or GraphQL?"));
        assert!(logged(&c.task, "asked", "the user"));
        // Asked once: asking again changes nothing.
        assert!(b
            .update(1, ask_user(), &lead(), &roles(), 8)
            .unwrap()
            .kinds
            .is_empty());
        // The user answers: the need ends with its question.
        let c = b
            .update(
                1,
                TaskPatch {
                    blocked: Some(String::new()),
                    note: Some("REST".into()),
                    ..Default::default()
                },
                &user(),
                &roles(),
                9,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Unblocked) && c.is(ChangeKind::Answered));
        assert!(c.task.wait.is_none() && c.task.blocked.is_none());
        // Access is the user's at once.
        let c = b
            .update(1, needs("access", "The staging password"), &w, &roles(), 10)
            .unwrap();
        assert!(c.is(ChangeKind::Needs) && c.is(ChangeKind::AskedUser));
        let wait = c.task.wait.clone().unwrap();
        assert!(wait.ask_user);
        assert_eq!(wait.text(), "Needs access from the user to go on.");
        assert_eq!(
            serde_json::to_value(&wait).unwrap(),
            serde_json::json!({"kind": "need", "need": "access", "askUser": true})
        );
        // Its session ends: the task goes back to the board still waiting
        // for the answer, and nobody takes it meanwhile.
        assert_eq!(b.release("w1", "its session ended", 11).len(), 1);
        let t = b.get(1).unwrap();
        assert_eq!(t.status, TaskStatus::Todo);
        assert_eq!(t.wait.as_ref().map(|w| &w.kind), Some(&WaitKind::Need));
        assert!(b.settle(12).is_empty());
        assert_eq!(b.next_for(&role_ref("frontend")).unwrap().id, 2);
        // An older version cleared the question: the need goes with it.
        b.get_mut(1).unwrap().blocked = None;
        assert_eq!(b.settle(13).len(), 1);
        assert!(b.get(1).unwrap().wait.is_none());
        assert_eq!(b.next_for(&role_ref("frontend")).unwrap().id, 1);
        // The lead says what a task needs and asks the user at once; the
        // need ends with the task.
        let c = b
            .update(
                2,
                TaskPatch {
                    ask_user: true,
                    ..needs("decision", "Which payment provider?")
                },
                &lead(),
                &roles(),
                14,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Needs) && c.is(ChangeKind::AskedUser));
        let c = b
            .update(2, status(TaskStatus::Cancelled), &lead(), &roles(), 15)
            .unwrap();
        assert!(c.task.wait.is_none());
        assert!(b.settle(16).is_empty());
    }

    fn ruling(decided: &str) -> Ruling {
        Ruling {
            decided: decided.into(),
            why: "The API has it already".into(),
            cost_if_wrong: "A day to switch".into(),
        }
    }

    fn rules(decided: &str) -> TaskPatch {
        TaskPatch {
            ruling: Some(ruling(decided)),
            ..Default::default()
        }
    }

    #[test]
    fn the_lead_and_the_user_record_rulings() {
        let mut b = Board::new("/p");
        let active = GoalDraft {
            status: Some(GoalStatus::Active),
            ..set("Login")
        };
        let g = b
            .create_goal(active, &user(), &GoalRule::default(), 1)
            .unwrap()
            .goal
            .id;
        let t = b
            .create(
                TaskDraft {
                    goal_id: Some(g),
                    ..draft("A", "frontend")
                },
                &lead(),
                &roles(),
                2,
            )
            .unwrap()
            .task
            .id;
        let w = worker("w1", "frontend");
        b.claim(t, &w, &roles(), 3).unwrap();
        // A worker never rules: it says what it needs.
        let refused = b.update(t, rules("REST"), &w, &roles(), 4).unwrap_err();
        assert_eq!(refused.code(), "denied");
        assert!(refused.to_string().contains("(blocked, need)"), "{refused}");
        // Each part of a ruling is needed.
        for r in [
            Ruling {
                decided: " ".into(),
                ..ruling("x")
            },
            Ruling {
                why: String::new(),
                ..ruling("x")
            },
            Ruling {
                cost_if_wrong: String::new(),
                ..ruling("x")
            },
        ] {
            let patch = TaskPatch {
                ruling: Some(r),
                ..Default::default()
            };
            assert_eq!(
                b.update(t, patch, &lead(), &roles(), 4).unwrap_err().code(),
                "invalid_arguments"
            );
        }
        // Refused with the rest of its change: nothing is recorded.
        let bad = TaskPatch {
            priority: Some(9),
            ..rules("REST")
        };
        assert!(b.update(t, bad, &lead(), &roles(), 4).is_err());
        assert!(b.decisions.is_empty());
        // The lead rules on a task: kept with the task's goal, and in its
        // history.
        let c = b.update(t, rules("REST"), &lead(), &roles(), 5).unwrap();
        assert_eq!(c.kinds, [ChangeKind::Ruled]);
        assert!(logged(
            &c.task,
            "ruling",
            "REST (why: The API has it already; if it is wrong: A day to switch)"
        ));
        assert_eq!(c.task.status, TaskStatus::Claimed, "nothing else changes");
        assert_eq!(
            serde_json::to_value(&b.decisions).unwrap(),
            serde_json::json!([{
                "at": 5, "by": "lead (lead)", "task": t, "goal": g, "decided": "REST",
                "why": "The API has it already", "costIfWrong": "A day to switch"
            }])
        );
        // The user rules on the goal; a worker cannot.
        let on_goal = |decided: &str| GoalPatch {
            ruling: Some(ruling(decided)),
            ..Default::default()
        };
        assert_eq!(
            b.update_goal(g, on_goal("x"), &w, &GoalRule::default(), 6)
                .unwrap_err()
                .code(),
            "denied"
        );
        let c = b
            .update_goal(
                g,
                on_goal("No social login"),
                &user(),
                &GoalRule::default(),
                6,
            )
            .unwrap();
        assert_eq!(c.kinds, [GoalChangeKind::Ruled]);
        assert_eq!(
            c.goal.history.last().unwrap().detail.as_deref(),
            Some("No social login (why: The API has it already; if it is wrong: A day to switch)")
        );
        let d = &b.decisions[1];
        assert_eq!(
            (d.by.as_str(), d.task, d.goal),
            ("user (desktop)", None, Some(g))
        );
        // Read by goal (its tasks' rulings with it) and by task.
        assert_eq!(b.decisions_for(Some(g), None).len(), 2);
        assert_eq!(b.decisions_for(None, Some(t)).len(), 1);
        assert_eq!(b.decisions_for(Some(g), Some(t)).len(), 1);
        assert!(b.decisions_for(Some(g + 1), None).is_empty());
        // The last ones kept.
        for i in 0..MAX_DECISIONS {
            b.update(t, rules(&format!("r{i}")), &lead(), &roles(), 10 + i as i64)
                .unwrap();
        }
        assert_eq!(b.decisions.len(), MAX_DECISIONS);
        assert_eq!(b.decisions[0].decided, "r0");
        // A board without rulings is written as before.
        let plain = serde_json::to_value(Board::new("/q")).unwrap();
        assert!(plain.get("decisions").is_none(), "{plain}");
    }

    #[test]
    fn a_board_without_goals_is_written_as_before_and_goals_stay_bounded() {
        // A board from before goals is written back without their keys.
        let mut b = Board::new("/p");
        b.create(draft("A", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        let v = serde_json::to_value(&b).unwrap();
        assert!(
            v.get("goals").is_none() && v.get("nextGoalId").is_none(),
            "{v}"
        );
        assert!(v["tasks"][0].get("goalId").is_none(), "{v}");
        assert!(v["tasks"][0].get("wait").is_none(), "{v}");
        // A newer version's status reads as planning, never as an end.
        let read: Goal = serde_json::from_value(serde_json::json!({
            "id": 4, "title": "x", "status": "parked", "createdBy": "lead (lead)",
            "createdAt": 1, "updatedAt": 1, "sparkle": true
        }))
        .unwrap();
        assert_eq!(read.status, GoalStatus::Planning);
        assert_eq!(read.extra["sparkle"], true);
        // A brief's title is its first line that says something.
        assert_eq!(
            title_of("\n  Build the login page.\n\nWith a link."),
            "Build the login page."
        );
        let long = "word ".repeat(40);
        let title = title_of(&long);
        assert!(
            title.ends_with('…') && title.chars().count() <= 121,
            "{title}"
        );
        // At most so many goals open at once…
        for i in 0..MAX_OPEN_GOALS {
            b.create_goal(set(&format!("g{i}")), &lead(), &GoalRule::default(), 2)
                .unwrap();
        }
        assert_eq!(
            b.create_goal(set("one more"), &lead(), &GoalRule::default(), 3)
                .unwrap_err()
                .code(),
            "conflict"
        );
        let report = GoalPatch {
            report: Some("Done.".into()),
            ..to(GoalStatus::Done)
        };
        b.update_goal(1, report.clone(), &lead(), &GoalRule::default(), 3)
            .unwrap();
        b.create_goal(set("in its place"), &lead(), &GoalRule::default(), 3)
            .unwrap();
        assert_eq!(
            b.update_goal(
                1,
                to(GoalStatus::Planning),
                &lead(),
                &GoalRule::default(),
                4
            )
            .unwrap_err()
            .code(),
            "conflict",
            "opened again past the limit"
        );
        // …and so many kept: the oldest ended ones go first, never one a
        // task names.
        b.create(
            TaskDraft {
                goal_id: Some(2),
                ..draft("B", "frontend")
            },
            &lead(),
            &roles(),
            4,
        )
        .unwrap();
        let cancel = |b: &mut Board, id: u64, at: i64| {
            b.update_goal(
                id,
                to(GoalStatus::Cancelled),
                &lead(),
                &GoalRule::default(),
                at,
            )
            .unwrap();
        };
        cancel(&mut b, 2, 5);
        for id in 3..=u64::try_from(MAX_OPEN_GOALS).unwrap() + 1 {
            cancel(&mut b, id, 6);
        }
        let mut at = 7;
        while b.goals.len() < MAX_GOALS + 3 {
            let c = b
                .create_goal(set("later"), &lead(), &GoalRule::default(), at)
                .unwrap();
            b.update_goal(c.goal.id, report.clone(), &lead(), &GoalRule::default(), at)
                .unwrap();
            at += 1;
            if b.goals.len() == MAX_GOALS {
                break;
            }
        }
        assert_eq!(b.goals.len(), MAX_GOALS);
        let c = b
            .create_goal(set("one more"), &lead(), &GoalRule::default(), at)
            .unwrap();
        assert_eq!(b.goals.len(), MAX_GOALS);
        assert!(b.goal(1).is_none(), "the oldest ended one went");
        assert!(b.goal(2).is_some(), "a task names it");
        assert!(b.goal(c.goal.id).is_some());
        assert_eq!(b.next_goal_id, c.goal.id + 1);
    }

    #[test]
    fn a_task_keeps_where_its_work_started_and_ended() {
        let (a, b, c, d) = (
            "a".repeat(40),
            "b".repeat(40),
            "c".repeat(40),
            "d".repeat(40),
        );
        let mut board = Board::new("/p");
        let id = board
            .create(draft("Form", "frontend"), &lead(), &roles(), 1)
            .unwrap()
            .task
            .id;
        // Only for the session that holds it.
        assert!(board
            .start_work(id, "s-fe", Some(a.clone()), false)
            .is_none());
        board.assign(id, "s-fe", &role_ref("frontend"), 2).unwrap();
        assert!(board
            .start_work(id, "s-other", Some(a.clone()), false)
            .is_none());
        // Never an id git would not have given.
        assert!(board
            .start_work(id, "s-fe", Some("HEAD".into()), false)
            .is_none());
        let t = board.start_work(id, "s-fe", Some(a.clone()), true).unwrap();
        let w = t.work.unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head, w.shared),
            (Some(a.as_str()), None, true)
        );
        // Once: a second read in the same round changes nothing.
        assert!(board
            .start_work(id, "s-fe", Some(b.clone()), false)
            .is_none());
        // Its end; its start stays.
        let t = board.end_work(id, Some(b.clone()), true, true).unwrap();
        let w = t.work.unwrap();
        assert_eq!(w.base.as_deref(), Some(a.as_str()));
        assert_eq!((w.head.as_deref(), w.dirty), (Some(b.as_str()), true));
        // A later round goes on from the same base, and its end replaces
        // the last one (one that could not be read is none).
        board.release("s-fe", "test", 3);
        board.assign(id, "s-fe2", &role_ref("frontend"), 4).unwrap();
        assert!(board
            .start_work(id, "s-fe2", Some(c.clone()), false)
            .is_none());
        let w = board.end_work(id, None, false, true).unwrap().work.unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head, w.dirty),
            (Some(a.as_str()), None, false)
        );

        // A task first handed out before Mother Claude kept this gets no
        // base: one taken later would leave its first rounds out.
        let old = board
            .create(draft("Old", "frontend"), &lead(), &roles(), 5)
            .unwrap()
            .task
            .id;
        board
            .assign(old, "s-fe2", &role_ref("frontend"), 6)
            .unwrap();
        board.release("s-fe2", "test", 7);
        board.get_mut(old).unwrap().work = None;
        board
            .assign(old, "s-fe3", &role_ref("frontend"), 8)
            .unwrap();
        assert!(board
            .start_work(old, "s-fe3", Some(c.clone()), false)
            .is_none());

        // A role on another computer: the range of its first result for
        // the task, then each later result's commit, from the same base.
        let far = board
            .create(draft("Far", "backend"), &lead(), &roles(), 9)
            .unwrap()
            .task
            .id;
        board.assign(far, "s-be", &role_ref("backend"), 10).unwrap();
        let landed = |tip: &str, base: &str| RemoteWork {
            machine: "m-b".into(),
            machine_name: "B".into(),
            branch: Some("mother-claude/b/shop/backend".into()),
            tip: Some(tip.to_string()),
            base: Some(base.to_string()),
            commits: 1,
            files: 1,
            at: 11,
            ..Default::default()
        };
        let w = board
            .set_remote(far, landed(&b, &a), 11)
            .unwrap()
            .work
            .unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head.as_deref()),
            (Some(a.as_str()), Some(b.as_str()))
        );
        assert!(
            !w.shared && !w.dirty,
            "its own worktree there; the commit holds it all"
        );
        let w = board
            .set_remote(far, landed(&d, &c), 12)
            .unwrap()
            .work
            .unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head.as_deref()),
            (Some(a.as_str()), Some(d.as_str()))
        );
        // Its work still on its way when the task was done: the range
        // comes with the commit.
        let late = board
            .create(draft("Late", "backend"), &lead(), &roles(), 12)
            .unwrap()
            .task
            .id;
        board
            .assign(late, "s-be2", &role_ref("backend"), 12)
            .unwrap();
        let on_its_way = RemoteWork {
            tip: None,
            base: None,
            note: Some("Its work is still on its way".into()),
            ..landed(&b, &a)
        };
        assert_eq!(board.set_remote(late, on_its_way, 12).unwrap().work, None);
        let w = board
            .set_remote(late, landed(&d, &c), 13)
            .unwrap()
            .work
            .unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head.as_deref()),
            (Some(c.as_str()), Some(d.as_str()))
        );
        // In place nothing came here: it ends where that computer read its
        // folder, and starts where it read it at the hand-out.
        let near = board
            .create(draft("Near", "backend"), &lead(), &roles(), 13)
            .unwrap()
            .task
            .id;
        board
            .assign(near, "s-be3", &role_ref("backend"), 13)
            .unwrap();
        board.start_work(near, "s-be3", Some(c.clone()), false);
        let there = RemoteWork {
            in_place: true,
            folder: Some(r"C:\work\api".into()),
            base: None,
            uncommitted: true,
            ..landed(&b, &a)
        };
        let w = board.set_remote(near, there, 14).unwrap().work.unwrap();
        assert_eq!(
            (w.base.as_deref(), w.head.as_deref(), w.dirty),
            (Some(c.as_str()), Some(b.as_str()), true)
        );
        // A folder there with no commit (or no repository) ends nowhere.
        let bare = board
            .create(draft("Bare", "backend"), &lead(), &roles(), 15)
            .unwrap()
            .task
            .id;
        let no_git = RemoteWork {
            in_place: true,
            tip: None,
            base: None,
            no_git: true,
            ..landed(&b, &a)
        };
        assert_eq!(board.set_remote(bare, no_git, 16).unwrap().work, None);
        // Kept as written, and a board without it reads as before.
        let text = serde_json::to_string(board.get(id).unwrap()).unwrap();
        assert!(
            text.contains(&format!(r#""work":{{"base":"{a}","shared":true}}"#)),
            "{text}"
        );
        let plain = serde_json::to_string(board.get(bare).unwrap()).unwrap();
        assert!(!plain.contains("\"work\""), "{plain}");
        assert!(plain.contains(r#""noGit":true"#), "{plain}");
    }

    // ─────────────────────────────── review stages ───────────────────────────────

    /// A lead, two implementers of one kind, a checker and docs.
    fn crew() -> Vec<RoleRef> {
        vec![
            RoleRef::new("lead", None),
            RoleRef::new("impl-a", Some("implementer")),
            RoleRef::new("impl-b", Some("implementer")),
            RoleRef::new("checker", None),
            RoleRef::new("docs", None),
        ]
    }

    /// The review of a team with `stages` (an id, who reviews there).
    fn staged(stages: &[(&str, &str)]) -> ReviewRule {
        ReviewRule {
            reviews: true,
            stages: stages
                .iter()
                .map(|(id, by)| crate::orchestration::templates::Stage {
                    id: id.to_string(),
                    by: by.to_string(),
                    ..Default::default()
                })
                .collect(),
            roles: crew(),
            lead: Some("lead".into()),
            ..Default::default()
        }
    }

    /// A board whose task 1, for `role`, its session (`s-<role>`) finished
    /// under `rule`.
    fn finished(rule: &ReviewRule, role: &str) -> Board {
        let mut b = Board::new("/p");
        b.create(draft("Parser", role), &lead(), &crew(), 1)
            .unwrap();
        let w = worker(&format!("s-{role}"), role);
        b.claim(1, &w, &crew(), 2).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, rule, &w, 3)
            .unwrap();
        b
    }

    fn verdict(v: &str) -> VerdictDraft {
        VerdictDraft {
            verdict: v.into(),
            summary: "Read the diff".into(),
            ..Default::default()
        }
    }

    fn finding(severity: &str, text: &str) -> FindingDraft {
        FindingDraft {
            severity: severity.into(),
            file: Some("src/parse.rs".into()),
            line: Some(12),
            text: text.into(),
        }
    }

    fn changes(severity: &str, text: &str) -> VerdictDraft {
        VerdictDraft {
            findings: vec![finding(severity, text)],
            ..verdict("changes")
        }
    }

    #[test]
    fn a_finished_task_goes_through_its_stages_and_never_to_its_own_role() {
        let rule = staged(&[("peer", "implementer"), ("final", "lead")]);
        let mut b = finished(&rule, "impl-a");
        let (a, bee) = (worker("s-impl-a", "impl-a"), worker("s-impl-b", "impl-b"));
        let t = b.get(1).unwrap().clone();
        assert_eq!(t.status, TaskStatus::Review);
        let st = t.stage().unwrap();
        assert_eq!(
            (
                st.stage.as_str(),
                st.reviewer,
                st.by.as_deref(),
                st.round,
                st.child
            ),
            ("peer", Reviewer::Kind, Some("implementer"), 1, None)
        );
        assert!(logged(&t, "stage", "peer, by any implementer"));
        assert_eq!(t.row().stage.as_deref(), Some("peer"));
        // Mother Claude opens its review task, once.
        let opened = b.open_review(1, &rule, 4);
        assert_eq!(opened.len(), 2);
        assert!(opened[0].is(ChangeKind::Created));
        let r = &opened[0].task;
        assert_eq!(r.id, 2);
        assert_eq!(
            (r.role.as_deref(), r.kind.as_deref()),
            (None, Some("implementer"))
        );
        assert_eq!(r.class.as_deref(), Some("review"));
        assert_eq!((r.review_of, r.row().review_of), (Some(1), Some(1)));
        assert_eq!(r.title, "Review task 1: Parser");
        assert!(r.goal.contains("at stage peer"), "{}", r.goal);
        assert_eq!(r.created_by, "Mother Claude");
        assert_eq!(b.get(1).unwrap().stage().unwrap().child, Some(2));
        assert!(b.open_review(1, &rule, 4).is_empty(), "one at a time");
        // Never the role that did the work: not claimed, not handed to it.
        assert!(!may_take(&b.tasks, b.get(2).unwrap(), "impl-a"));
        assert!(may_take(&b.tasks, b.get(2).unwrap(), "impl-b"));
        let e = b.claim(2, &a, &crew(), 5).unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("never reviews its own work"), "{e}");
        assert_eq!(
            b.assign(2, "s-impl-a", &crew()[1], 5).unwrap_err().code(),
            "conflict"
        );
        // While its task is in review, its role takes only reviews.
        b.create(draft("Lexer", "impl-a"), &lead(), &crew(), 5)
            .unwrap();
        let e = b.claim(3, &a, &crew(), 5).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string().contains("Task 1 of your role is in review"),
            "{e}"
        );
        // Until its review task is claimed nobody gives the verdict; then
        // its holder alone — not the lead, not the user.
        assert_eq!(
            b.review(1, verdict("approve"), &bee, &rule, 5)
                .unwrap_err()
                .code(),
            "denied"
        );
        let c = b.claim(2, &bee, &crew(), 6).unwrap();
        assert_eq!(c.task.role.as_deref(), Some("impl-b"));
        let e = b
            .review(1, verdict("approve"), &lead(), &rule, 6)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("its verdict decides"), "{e}");
        let e = b
            .review(1, verdict("approve"), &user(), &rule, 6)
            .unwrap_err();
        assert!(e.to_string().contains("accept it outright"), "{e}");
        // A review ends with its verdict, never task_done.
        let e = b
            .finish_with(2, report(&[]), Outcome::Done, &rule, &bee, 6)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains("task_review"), "{e}");
        // Sent back: the review task is done, the work goes back to its role.
        let out = b
            .review(
                2,
                changes("critical", "Drops the last line"),
                &bee,
                &rule,
                7,
            )
            .unwrap();
        assert_eq!(out.len(), 2);
        let (closed, work) = (&out[0].task, &out[1]);
        assert_eq!((closed.id, closed.status), (2, TaskStatus::Done));
        assert_eq!(
            closed.result.as_ref().unwrap().summary,
            "Verdict: changes at stage peer (1 finding, 1 critical): Read the diff"
        );
        assert!(work.is(ChangeKind::Reviewed) && work.is(ChangeKind::Reopened));
        assert_eq!(work.before, TaskStatus::Review);
        assert_eq!(work.held_by.as_deref(), Some("s-impl-a"));
        let w = &work.task;
        assert_eq!(
            (w.status, w.claimed_by.as_deref(), w.role.as_deref()),
            (TaskStatus::Todo, None, Some("impl-a"))
        );
        let v = w.verdicts.last().unwrap();
        assert_eq!(
            (v.by.as_str(), v.stage.as_str(), v.round, v.verdict),
            ("impl-b", "peer", 1, VerdictKind::Changes)
        );
        assert_eq!(v.findings[0].severity, Severity::Critical);
        assert_eq!(
            (v.findings[0].file.as_deref(), v.findings[0].line),
            (Some("src/parse.rs"), Some(12))
        );
        let kept = w.review.as_ref().unwrap();
        assert_eq!(
            (kept.stage.as_str(), kept.round, kept.child),
            ("peer", 1, None)
        );
        assert_eq!(w.stage(), None, "a stage only while in review");
        // Done again: the same stage, a round on.
        b.claim(1, &a, &crew(), 8).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 9)
            .unwrap();
        let st = b.get(1).unwrap().stage().unwrap().clone();
        assert_eq!((st.stage.as_str(), st.round), ("peer", 2));
        assert!(logged(
            b.get(1).unwrap(),
            "stage",
            "peer, by any implementer (round 2)"
        ));
        // Approved there, it goes on to the lead's stage.
        let child = b.open_review(1, &rule, 10)[0].task.id;
        assert_eq!(child, 4);
        b.claim(child, &bee, &crew(), 10).unwrap();
        let out = b.review(1, verdict("approve"), &bee, &rule, 11).unwrap();
        let work = out.last().unwrap();
        assert!(work.is(ChangeKind::Reviewed) && work.is(ChangeKind::Review));
        let st = work.task.stage().unwrap();
        assert_eq!(
            (st.stage.as_str(), st.reviewer, st.round),
            ("final", Reviewer::Lead, 2)
        );
        assert!(
            b.open_review(1, &rule, 11).is_empty(),
            "the lead's stage has no review task"
        );
        // The lead's verdict ends it.
        let out = b.review(1, verdict("approve"), &lead(), &rule, 12).unwrap();
        assert_eq!(out.len(), 1);
        assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Done));
        let w = b.get(1).unwrap();
        assert_eq!(w.status, TaskStatus::Done);
        let rounds: Vec<u8> = w.verdicts.iter().map(|v| v.round).collect();
        assert_eq!(rounds, vec![1, 2, 2]);
        // Its role takes new work again.
        b.claim(3, &a, &crew(), 13).unwrap();
    }

    #[test]
    fn the_lead_accepts_only_at_its_own_last_stage_and_the_user_may_override() {
        let rule = staged(&[("check", "checker"), ("final", "lead")]);
        let mut b = finished(&rule, "impl-a");
        let done = |note: &str| TaskPatch {
            status: Some(TaskStatus::Done),
            note: Some(note.into()),
            ..Default::default()
        };
        // At the checker's stage the lead's done is refused…
        let e = b
            .update_with(1, done("fine"), &lead(), &crew(), &rule, 4)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(
            e.to_string()
                .contains("is in review at stage check (the checker role)"),
            "{e}"
        );
        // …and so is its done on a task a worker holds: it goes through the
        // stages.
        let docs = worker("s-docs", "docs");
        b.create(draft("Docs", "docs"), &lead(), &crew(), 4)
            .unwrap();
        b.claim(2, &docs, &crew(), 4).unwrap();
        let e = b
            .update_with(2, done("fine"), &lead(), &crew(), &rule, 5)
            .unwrap_err();
        assert!(e.to_string().contains("reviewed in stages"), "{e}");
        // The checker approves; at its own last stage the lead's done is
        // its approval.
        let checker = worker("s-checker", "checker");
        let child = b.open_review(1, &rule, 5)[0].task.id;
        b.claim(child, &checker, &crew(), 5).unwrap();
        b.review(child, verdict("approve"), &checker, &rule, 6)
            .unwrap();
        let c = b
            .update_with(1, done("Looks right"), &lead(), &crew(), &rule, 7)
            .unwrap();
        assert!(c.is(ChangeKind::Done) && c.is(ChangeKind::Reviewed));
        let v = c.task.verdicts.last().unwrap();
        assert_eq!(
            (v.by.as_str(), v.stage.as_str(), v.round, v.verdict),
            ("lead (lead)", "final", 1, VerdictKind::Approve)
        );
        assert_eq!(v.summary, "Looks right");
        // The user accepts outright at any stage, and its open review task
        // ends.
        b.finish_with(2, report(&[]), Outcome::Done, &rule, &docs, 8)
            .unwrap();
        let child = b.open_review(2, &rule, 8)[0].task.id;
        b.claim(child, &checker, &crew(), 8).unwrap();
        let c = b
            .update_with(2, done("Good enough"), &user(), &crew(), &rule, 9)
            .unwrap();
        assert!(c.is(ChangeKind::Done) && !c.is(ChangeKind::Reviewed));
        let settled = b.settle(10);
        let cancelled = settled.iter().find(|c| c.task.id == child).unwrap();
        assert!(cancelled.is(ChangeKind::Cancelled));
        assert_eq!(cancelled.held_by.as_deref(), Some("s-checker"));
        assert_eq!(cancelled.actor, Actor::System);
        assert!(b.settle(11).is_empty());
    }

    #[test]
    fn a_stage_that_would_be_the_workers_own_is_the_leads_and_classes_choose_stages() {
        let reviewer = |rule: &ReviewRule, role: &str| {
            finished(rule, role)
                .get(1)
                .unwrap()
                .stage()
                .unwrap()
                .reviewer
        };
        // The checker's own work at the checker's stage: the lead's.
        assert_eq!(
            reviewer(&staged(&[("c", "checker")]), "checker"),
            Reviewer::Lead
        );
        assert_eq!(
            reviewer(&staged(&[("c", "checker")]), "docs"),
            Reviewer::Role
        );
        // A kind with no other role that can run, a role that cannot run:
        // the lead's too.
        let mut alone = staged(&[("peer", "implementer")]);
        assert_eq!(reviewer(&alone, "impl-a"), Reviewer::Kind);
        alone.roles.retain(|r| r.id != "impl-b");
        assert_eq!(reviewer(&alone, "impl-a"), Reviewer::Lead);
        let mut gone = staged(&[("c", "checker")]);
        gone.roles.retain(|r| r.id != "checker");
        assert_eq!(reviewer(&gone, "docs"), Reviewer::Lead);
        assert_eq!(reviewer(&staged(&[("l", "lead")]), "docs"), Reviewer::Lead);
        assert_eq!(reviewer(&staged(&[("u", "user")]), "docs"), Reviewer::User);
        // A stage reviews the classes it names.
        let mut rule = staged(&[("ui", "checker"), ("final", "lead")]);
        rule.stages[0].classes = vec!["implement".into()];
        let mut b = Board::new("/p");
        let ui = TaskDraft {
            class: Some("implement".into()),
            ..draft("Form", "impl-a")
        };
        let fix = TaskDraft {
            class: Some("fix".into()),
            ..draft("Crash", "impl-b")
        };
        b.create(ui, &lead(), &crew(), 1).unwrap();
        b.create(fix, &lead(), &crew(), 1).unwrap();
        for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
            let w = worker(&format!("s-{role}"), role);
            b.claim(id, &w, &crew(), 2).unwrap();
            b.finish_with(id, report(&[]), Outcome::Done, &rule, &w, 3)
                .unwrap();
        }
        assert_eq!(b.get(1).unwrap().stage().unwrap().stage, "ui");
        assert_eq!(b.get(2).unwrap().stage().unwrap().stage, "final");
        // A task no stage takes waits for the lead's review as without
        // stages (`integration.review`), or is done.
        rule.stages.truncate(1);
        let docs = worker("s-docs", "docs");
        for (id, reviews, to) in [(3, true, TaskStatus::Review), (4, false, TaskStatus::Done)] {
            rule.reviews = reviews;
            let d = TaskDraft {
                class: Some("fix".into()),
                ..draft("Typos", "docs")
            };
            b.create(d, &lead(), &crew(), 4).unwrap();
            b.claim(id, &docs, &crew(), 4).unwrap();
            let c = b
                .finish_with(id, report(&[]), Outcome::Done, &rule, &docs, 5)
                .unwrap();
            assert_eq!((c.task.status, c.task.stage()), (to, None));
        }
        // The lead's own task goes through none.
        b.create(draft("Plan", "lead"), &lead(), &crew(), 6)
            .unwrap();
        let c = b
            .finish_with(5, report(&[]), Outcome::Done, &rule, &lead(), 7)
            .unwrap();
        assert_eq!(c.task.status, TaskStatus::Done);
    }

    #[test]
    fn a_verdict_is_checked_before_anything_changes() {
        let rule = staged(&[("final", "lead")]);
        let mut b = finished(&rule, "impl-a");
        let before = serde_json::to_value(&b).unwrap();
        let many: Vec<FindingDraft> = (0..31)
            .map(|i| finding("minor", &format!("n{i}")))
            .collect();
        let bad: Vec<(VerdictDraft, &str)> = vec![
            (verdict("maybe"), "not a verdict"),
            (
                VerdictDraft {
                    spec: Some("half".into()),
                    ..verdict("approve")
                },
                "not a spec verdict",
            ),
            (changes("bad", "x"), "not a finding's severity"),
            (changes("critical", "  "), "Say what is wrong"),
            (
                VerdictDraft {
                    findings: vec![FindingDraft {
                        line: Some(0),
                        ..finding("critical", "x")
                    }],
                    ..verdict("changes")
                },
                "counts from 1",
            ),
            (
                VerdictDraft {
                    findings: many,
                    ..verdict("approve")
                },
                "At most 30 findings",
            ),
            (
                VerdictDraft {
                    cannot_verify: vec!["x".into(); 11],
                    ..verdict("approve")
                },
                "at most 10 items",
            ),
            (changes("minor", "A nit"), "Changes needs"),
            (
                VerdictDraft {
                    findings: vec![finding("critical", "Unsafe")],
                    ..verdict("approve")
                },
                "must be fixed",
            ),
            (
                VerdictDraft {
                    spec: Some("missing".into()),
                    ..verdict("approve")
                },
                "Approve says",
            ),
        ];
        for (d, says) in bad {
            let e = b.review(1, d, &lead(), &rule, 4).unwrap_err();
            assert_eq!(e.code(), "invalid_arguments");
            assert!(e.to_string().contains(says), "{says}: {e}");
        }
        assert_eq!(
            serde_json::to_value(&b).unwrap(),
            before,
            "a refused verdict changes nothing"
        );
        // A file on one line; a line only with a file; an unmet spec alone
        // sends the work back.
        let d = VerdictDraft {
            spec: Some("missing".into()),
            findings: vec![
                FindingDraft {
                    file: Some("src/a\nb.rs".into()),
                    ..finding("minor", "Odd name")
                },
                FindingDraft {
                    file: None,
                    line: Some(3),
                    ..finding("minor", "No test")
                },
            ],
            cannot_verify: vec!["Windows paths".into()],
            ..verdict("changes")
        };
        let out = b.review(1, d, &lead(), &rule, 5).unwrap();
        let v = out[0].task.verdicts.last().unwrap();
        assert_eq!((v.verdict, v.spec), (VerdictKind::Changes, Spec::Missing));
        assert_eq!(v.findings[0].file.as_deref(), Some("src/a b.rs"));
        assert_eq!(
            (v.findings[1].file.as_deref(), v.findings[1].line),
            (None, None)
        );
        assert_eq!(v.cannot_verify, vec!["Windows paths".to_string()]);
        assert_eq!(v.weight(), (0, 0));
        // Minor findings go with an approval.
        let a = worker("s-impl-a", "impl-a");
        b.claim(1, &a, &crew(), 6).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 7)
            .unwrap();
        let d = VerdictDraft {
            findings: vec![finding("minor", "A nit")],
            ..verdict("approve")
        };
        assert!(b.review(1, d, &lead(), &rule, 8).unwrap()[0].is(ChangeKind::Done));
    }

    #[test]
    fn the_user_reviews_at_their_stage_and_a_team_without_stages_takes_verdicts_too() {
        let rule = staged(&[("peer", "implementer"), ("you", "user")]);
        let mut b = finished(&rule, "impl-a");
        let bee = worker("s-impl-b", "impl-b");
        let child = b.open_review(1, &rule, 4)[0].task.id;
        b.claim(child, &bee, &crew(), 4).unwrap();
        b.review(child, verdict("approve"), &bee, &rule, 5).unwrap();
        let st = b.get(1).unwrap().stage().unwrap().clone();
        assert_eq!((st.stage.as_str(), st.reviewer), ("you", Reviewer::User));
        assert!(b.open_review(1, &rule, 5).is_empty());
        let e = b
            .review(1, verdict("approve"), &lead(), &rule, 6)
            .unwrap_err();
        assert!(
            e.to_string()
                .contains("waits for your user's review at stage you"),
            "{e}"
        );
        let out = b.review(1, verdict("approve"), &user(), &rule, 6).unwrap();
        assert!(out[0].is(ChangeKind::Done));
        assert_eq!(out[0].task.verdicts.last().unwrap().by, "user (desktop)");

        // Without stages the lead or the user may give a verdict as well as
        // accept it.
        let plain = ReviewRule {
            roles: crew(),
            lead: Some("lead".into()),
            ..ReviewRule::plain(true)
        };
        let mut b = finished(&plain, "impl-a");
        let a = worker("s-impl-a", "impl-a");
        assert_eq!(
            (b.get(1).unwrap().status, b.get(1).unwrap().stage()),
            (TaskStatus::Review, None)
        );
        assert!(b.open_review(1, &plain, 4).is_empty());
        let e = b.review(1, verdict("approve"), &a, &plain, 4).unwrap_err();
        assert!(e.to_string().contains("waits for the lead's review"), "{e}");
        let out = b
            .review(1, changes("important", "No test"), &lead(), &plain, 5)
            .unwrap();
        assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Reopened));
        let w = &out[0].task;
        assert_eq!((w.status, w.review.as_ref()), (TaskStatus::Todo, None));
        let v = serde_json::to_value(w.verdicts.last().unwrap()).unwrap();
        assert!(v.get("stage").is_none() && v.get("round").is_none(), "{v}");
        // Its role goes on meanwhile: without stages nothing holds it.
        b.claim(1, &a, &crew(), 6).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &plain, &a, 7)
            .unwrap();
        b.create(draft("Next", "impl-a"), &lead(), &crew(), 7)
            .unwrap();
        b.claim(2, &a, &crew(), 8).unwrap();
        let out = b.review(1, verdict("approve"), &user(), &plain, 9).unwrap();
        assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Done));
    }

    #[test]
    fn a_review_task_follows_its_task_and_one_cancelled_comes_back() {
        let rule = staged(&[("check", "checker")]);
        let mut b = finished(&rule, "impl-a");
        let checker = worker("s-checker", "checker");
        let child = b.open_review(1, &rule, 4)[0].task.id;
        b.claim(child, &checker, &crew(), 4).unwrap();
        // Who reviews it and for what are Mother Claude's.
        for p in [
            TaskPatch {
                role: Some("docs".into()),
                ..Default::default()
            },
            TaskPatch {
                kind: Some("implementer".into()),
                ..Default::default()
            },
            TaskPatch {
                class: Some("fix".into()),
                ..Default::default()
            },
            TaskPatch {
                goal_id: Some(1),
                ..Default::default()
            },
            TaskPatch {
                depends_on: Some(vec![1]),
                ..Default::default()
            },
        ] {
            let e = b
                .update_with(child, p, &lead(), &crew(), &rule, 5)
                .unwrap_err();
            assert_eq!(e.code(), "denied");
        }
        for s in [TaskStatus::Done, TaskStatus::Failed] {
            let e = b
                .update_with(child, status(s), &user(), &crew(), &rule, 5)
                .unwrap_err();
            assert_eq!(e.code(), "conflict");
            assert!(e.to_string().contains("ends with its verdict"), "{e}");
        }
        // Cancelled, its stage gets a new one.
        let c = b
            .update_with(
                child,
                status(TaskStatus::Cancelled),
                &user(),
                &crew(),
                &rule,
                6,
            )
            .unwrap();
        assert_eq!(c.held_by.as_deref(), Some("s-checker"));
        let settled = b.settle(7);
        assert!(settled.iter().any(|c| c.task.id == 1 && c.kinds.is_empty()));
        assert_eq!(b.get(1).unwrap().stage().unwrap().child, None);
        let again = b.open_review(1, &rule, 8)[0].task.id;
        assert_ne!(again, child);
        // The work sent back meanwhile: its review task is cancelled.
        b.claim(again, &checker, &crew(), 8).unwrap();
        let c = b
            .update_with(1, status(TaskStatus::Todo), &lead(), &crew(), &rule, 9)
            .unwrap();
        assert!(c.is(ChangeKind::Reopened));
        let settled = b.settle(10);
        let gone = settled.iter().find(|c| c.task.id == again).unwrap();
        assert!(gone.is(ChangeKind::Cancelled));
        assert_eq!(gone.held_by.as_deref(), Some("s-checker"));
        assert!(logged(
            &gone.task,
            "status",
            "claimed → cancelled (task 1 no longer waits for this review)"
        ));
    }

    #[test]
    fn a_task_reopened_after_its_review_goes_through_every_stage_again() {
        let rule = staged(&[("check", "checker"), ("final", "lead")]);
        let mut b = finished(&rule, "impl-a");
        let (a, checker) = (worker("s-impl-a", "impl-a"), worker("s-checker", "checker"));
        let child = b.open_review(1, &rule, 4)[0].task.id;
        b.claim(child, &checker, &crew(), 4).unwrap();
        b.review(child, verdict("approve"), &checker, &rule, 5)
            .unwrap();
        // Sent back at the lead's stage, done again it comes back there.
        b.review(1, changes("important", "Needs a test"), &lead(), &rule, 6)
            .unwrap();
        b.claim(1, &a, &crew(), 7).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 8)
            .unwrap();
        let st = b.get(1).unwrap().stage().unwrap().clone();
        assert_eq!((st.stage.as_str(), st.round), ("final", 2));
        b.review(1, verdict("approve"), &lead(), &rule, 9).unwrap();
        // Opened again once done: from the first stage, a round on.
        b.update_with(1, status(TaskStatus::Todo), &lead(), &crew(), &rule, 10)
            .unwrap();
        b.claim(1, &a, &crew(), 11).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 12)
            .unwrap();
        let st = b.get(1).unwrap().stage().unwrap().clone();
        assert_eq!((st.stage.as_str(), st.round), ("check", 3));
    }

    #[test]
    fn a_ruling_goes_with_a_verdict_of_the_lead_or_the_user() {
        let rule = staged(&[("check", "checker"), ("final", "lead")]);
        let mut b = finished(&rule, "impl-a");
        let checker = worker("s-checker", "checker");
        let child = b.open_review(1, &rule, 4)[0].task.id;
        b.claim(child, &checker, &crew(), 4).unwrap();
        let ruled = VerdictDraft {
            ruling: Some(ruling("Keep the old parser")),
            ..verdict("approve")
        };
        let e = b
            .review(child, ruled.clone(), &checker, &rule, 5)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("records a ruling"), "{e}");
        b.review(child, verdict("approve"), &checker, &rule, 5)
            .unwrap();
        let out = b.review(1, ruled, &lead(), &rule, 6).unwrap();
        assert!(out[0].is(ChangeKind::Ruled) && out[0].is(ChangeKind::Done));
        let d = b.decisions_for(None, Some(1));
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].decided.as_str(), d[0].by.as_str()),
            ("Keep the old parser", "lead (lead)")
        );
    }

    /// One round of task 1's review: Mother Claude opens its review task,
    /// `reviewer` takes it and sends the work back.
    fn sent_back(b: &mut Board, rule: &ReviewRule, reviewer: &Actor, at: i64) -> Change {
        let child = b.open_review(1, rule, at)[0].task.id;
        b.claim(child, reviewer, &crew(), at).unwrap();
        b.review(
            child,
            changes("important", "Still drops it"),
            reviewer,
            rule,
            at,
        )
        .unwrap()
        .pop()
        .unwrap()
    }

    #[test]
    fn a_task_sent_back_past_its_rounds_goes_to_a_new_session_then_waits_for_a_ruling() {
        let rule = staged(&[("peer", "implementer"), ("final", "lead")]);
        assert_eq!(rule.rounds(), 3);
        let mut b = finished(&rule, "impl-a");
        let bee = worker("s-impl-b", "impl-b");
        let finish = |b: &mut Board, session: &str, at: i64| {
            let w = worker(session, "impl-a");
            if !b.get(1).unwrap().status.held() {
                b.claim(1, &w, &crew(), at).unwrap();
            }
            b.finish_with(1, report(&[]), Outcome::Done, &rule, &w, at)
                .unwrap();
        };
        // Rounds 1 and 2 go back to its role's conversation.
        for round in 1..=2u8 {
            let c = sent_back(&mut b, &rule, &bee, i64::from(round) * 10);
            assert!(c.is(ChangeKind::Reopened) && !c.is(ChangeKind::Fresh));
            let st = c.task.review.as_ref().unwrap();
            assert_eq!((st.round, st.fresh, st.needs_ruling), (round, false, false));
            assert!(!c.task.wants_fresh());
            finish(&mut b, "s-impl-a", i64::from(round) * 10 + 5);
        }
        // Sent back in its role's last round: a new session takes it.
        let c = sent_back(&mut b, &rule, &bee, 30);
        assert!(c.is(ChangeKind::Reviewed) && c.is(ChangeKind::Reopened));
        assert!(c.is(ChangeKind::Fresh) && !c.is(ChangeKind::Escalated));
        assert!(c.task.wants_fresh());
        assert_eq!(c.task.escalations, 0, "kept once a new session runs");
        assert!(logged(
            &c.task,
            "fresh",
            "sent back in round 3: a new session of its role takes it, on a stronger model"
        ));
        let json = serde_json::to_value(&c.task).unwrap();
        assert_eq!(json["review"]["fresh"], true, "{json}");
        assert!(json["review"].get("needsRuling").is_none(), "{json}");
        // Its role's session may not take it back itself.
        let e = b
            .claim(1, &worker("s-impl-a", "impl-a"), &crew(), 31)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains("sent back 3 times"), "{e}");
        // Mother Claude hands it to a new session, which keeps the step.
        b.assign(1, "s-new-1", &crew()[1], 32).unwrap();
        assert!(b.took_fresh(1, "s-impl-a", Some(2), 32).is_none());
        let c = b.took_fresh(1, "s-new-1", Some(2), 32).unwrap();
        assert!(!c.task.review.as_ref().unwrap().fresh);
        assert_eq!(c.task.escalations, 2);
        assert!(logged(
            &c.task,
            "escalated",
            "step 2: a new session of its role took it"
        ));
        assert!(b.took_fresh(1, "s-new-1", Some(3), 33).is_none(), "once");
        // Round 4: a new session again; the step never goes down.
        finish(&mut b, "s-new-1", 35);
        let c = sent_back(&mut b, &rule, &bee, 40);
        assert!(c.is(ChangeKind::Fresh));
        b.assign(1, "s-new-2", &crew()[1], 41).unwrap();
        let c = b.took_fresh(1, "s-new-2", Some(1), 41).unwrap();
        assert_eq!(c.task.escalations, 2);
        // Round 5, after two new sessions: it waits for the lead's ruling.
        finish(&mut b, "s-new-2", 45);
        let c = sent_back(&mut b, &rule, &bee, 50);
        assert!(c.is(ChangeKind::Reviewed) && c.is(ChangeKind::Review));
        assert!(c.is(ChangeKind::RulingDue) && !c.is(ChangeKind::Reopened));
        let t = b.get(1).unwrap();
        assert_eq!(t.status, TaskStatus::Review);
        let st = t.stage().unwrap();
        assert_eq!(
            (
                st.stage.as_str(),
                st.reviewer,
                st.child,
                st.needs_ruling,
                st.round
            ),
            ("peer", Reviewer::Lead, None, true, 5)
        );
        assert_eq!(stage_line(st), "peer, a ruling by the lead (round 5)");
        assert!(logged(t, "stage", "peer, a ruling by the lead (round 5)"));
        assert_eq!(t.verdicts.last().unwrap().round, 5);
        assert!(b.open_review(1, &rule, 51).is_empty(), "no reviewer now");
        // Nobody but the lead (or the user) gives it, and the lead with a
        // ruling.
        let e = b
            .review(1, verdict("approve"), &bee, &rule, 51)
            .unwrap_err();
        assert!(e.to_string().contains("waits for the lead's ruling"), "{e}");
        let e = b
            .review(1, verdict("approve"), &lead(), &rule, 51)
            .unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        assert!(e.to_string().contains("A ruling is due on task 1"), "{e}");
        let done = TaskPatch {
            status: Some(TaskStatus::Done),
            ..Default::default()
        };
        let e = b
            .update_with(1, done, &lead(), &crew(), &rule, 51)
            .unwrap_err();
        assert!(e.to_string().contains("a ruling is due"), "{e}");
        // The ruling approves: on to the next stage, recorded.
        let ruled = VerdictDraft {
            ruling: Some(ruling("Accept it: the last line is never empty")),
            ..verdict("approve")
        };
        let out = b.review(1, ruled, &lead(), &rule, 52).unwrap();
        let c = out.last().unwrap();
        assert!(c.is(ChangeKind::Ruled) && c.is(ChangeKind::Review));
        let st = c.task.stage().unwrap();
        assert_eq!(
            (st.stage.as_str(), st.needs_ruling, st.round),
            ("final", false, 5)
        );
        assert_eq!(b.decisions_for(None, Some(1)).len(), 1);
        b.review(1, verdict("approve"), &lead(), &rule, 53).unwrap();
        assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
    }

    #[test]
    fn the_rounds_follow_the_template_and_a_ruling_ends_the_loop() {
        // One round with its role's conversation; the lead reviews.
        let rule = ReviewRule {
            max_rounds: 1,
            ..staged(&[("final", "lead")])
        };
        let mut b = finished(&rule, "impl-a");
        let a = worker("s-impl-a", "impl-a");
        let c = b
            .review(1, changes("critical", "Wrong"), &lead(), &rule, 4)
            .unwrap();
        assert!(c[0].is(ChangeKind::Fresh), "round 1 was its role's last");
        // Given to another role, it goes to that role as any task does.
        let other = TaskPatch {
            role: Some("impl-b".into()),
            ..Default::default()
        };
        let c = b.update_with(1, other, &lead(), &crew(), &rule, 5).unwrap();
        assert!(!c.task.wants_fresh());
        let back = TaskPatch {
            role: Some("impl-a".into()),
            ..Default::default()
        };
        b.update_with(1, back, &lead(), &crew(), &rule, 5).unwrap();
        b.claim(1, &a, &crew(), 6).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 6)
            .unwrap();
        let c = b
            .review(1, changes("critical", "Wrong"), &lead(), &rule, 7)
            .unwrap();
        assert!(c[0].is(ChangeKind::Fresh), "round 2: a new session's");
        b.assign(1, "s-new", &crew()[1], 8).unwrap();
        b.took_fresh(1, "s-new", Some(1), 8).unwrap();
        let n = worker("s-new", "impl-a");
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 9)
            .unwrap();
        // Round 3 is past them: at its own stage the lead sends it back only
        // with a ruling, and then to the session it has.
        let e = b
            .review(1, changes("critical", "Wrong"), &lead(), &rule, 10)
            .unwrap_err();
        assert!(e.to_string().contains("round 3"), "{e}");
        let ruled = VerdictDraft {
            ruling: Some(ruling("Use the streaming parser")),
            ..changes("critical", "Wrong")
        };
        let c = b.review(1, ruled, &lead(), &rule, 10).unwrap();
        assert!(c[0].is(ChangeKind::Reopened) && c[0].is(ChangeKind::Ruled));
        assert!(!c[0].is(ChangeKind::Fresh) && !c[0].task.wants_fresh());
        // An approval needs no ruling; your verdict never needs one.
        b.claim(1, &n, &crew(), 11).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 11)
            .unwrap();
        let c = b
            .review(1, changes("critical", "Wrong"), &user(), &rule, 12)
            .unwrap();
        assert!(c[0].is(ChangeKind::Reopened) && !c[0].is(ChangeKind::Ruled));
        b.claim(1, &n, &crew(), 13).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 13)
            .unwrap();
        b.review(1, verdict("approve"), &lead(), &rule, 14).unwrap();
        assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);

        // A ruling due at the last stage: the lead's done carries it.
        let rule = ReviewRule {
            max_rounds: 1,
            ..staged(&[("check", "checker")])
        };
        let checker = worker("s-checker", "checker");
        let mut b = finished(&rule, "impl-a");
        for (at, session) in [(10, "s-impl-a"), (20, "s-n1"), (30, "s-n2")] {
            if at > 10 {
                b.assign(1, session, &crew()[1], at).unwrap();
                b.took_fresh(1, session, Some(1), at);
                b.finish_with(
                    1,
                    report(&[]),
                    Outcome::Done,
                    &rule,
                    &worker(session, "impl-a"),
                    at,
                )
                .unwrap();
            }
            sent_back(&mut b, &rule, &checker, at + 1);
        }
        let st = b.get(1).unwrap().stage().unwrap().clone();
        assert!(st.needs_ruling && st.reviewer == Reviewer::Lead);
        let e = b
            .update_with(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Done),
                    ..Default::default()
                },
                &lead(),
                &crew(),
                &rule,
                40,
            )
            .unwrap_err();
        assert!(e.to_string().contains("A ruling is due on task 1"), "{e}");
        let c = b
            .update_with(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Done),
                    ruling: Some(ruling("Good enough for now")),
                    ..Default::default()
                },
                &lead(),
                &crew(),
                &rule,
                41,
            )
            .unwrap();
        assert!(c.is(ChangeKind::Done) && c.is(ChangeKind::Ruled) && c.is(ChangeKind::Reviewed));
        // Reopened, it starts over: no ruling due, nothing fresh.
        let c = b
            .update_with(
                1,
                TaskPatch {
                    status: Some(TaskStatus::Todo),
                    ..Default::default()
                },
                &lead(),
                &crew(),
                &rule,
                42,
            )
            .unwrap();
        let st = c.task.review.as_ref().unwrap();
        assert!(!st.needs_ruling && !st.fresh && st.stage.is_empty());
    }

    #[test]
    fn a_task_without_review_stages_is_written_as_before() {
        let mut b = Board::new("/p");
        b.create(draft("Login form", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        let w = worker("w1", "frontend");
        b.claim(1, &w, &roles(), 2).unwrap();
        b.finish(1, report(&[]), Outcome::Done, true, &w, 3)
            .unwrap();
        let json = serde_json::to_value(b.get(1).unwrap()).unwrap();
        for key in ["review", "reviewOf", "verdicts"] {
            assert!(json.get(key).is_none(), "{key}: {json}");
        }
        let row = serde_json::to_value(b.get(1).unwrap().row()).unwrap();
        assert!(
            row.get("reviewOf").is_none() && row.get("stage").is_none(),
            "{row}"
        );
        // What a newer version writes is read with care: an unknown
        // reviewer asks, an unknown verdict sends back, an unknown spec or
        // severity weighs more; unknown fields are kept.
        let t: Task = serde_json::from_value(serde_json::json!({
            "id": 9, "title": "x", "status": "review",
            "review": { "stage": "s", "reviewer": "robot", "round": 2, "future": 1 },
            "verdicts": [{ "verdict": "maybe", "spec": "partly",
                           "findings": [{ "severity": "blocker", "text": "t" }] }],
        }))
        .unwrap();
        let st = t.stage().unwrap();
        assert_eq!((st.reviewer, st.round), (Reviewer::User, 2));
        assert_eq!(st.extra.get("future"), Some(&serde_json::json!(1)));
        let v = &t.verdicts[0];
        assert_eq!(
            (v.verdict, v.spec, v.findings[0].severity),
            (VerdictKind::Changes, Spec::Missing, Severity::Important)
        );
    }

    #[test]
    fn the_store_writes_privately_and_reads_tolerantly() {
        let dir = tempfile::tempdir().unwrap();
        let store = BoardStore::new(Some(dir.path()));
        store
            .mutate("/work/app", |b| {
                b.create(draft("A", "frontend"), &lead(), &roles(), 1)
            })
            .unwrap();
        let file = dir
            .path()
            .join("boards")
            .join(format!("{}.json", board_key("/work/app")));
        assert!(file.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // A newer version's status and fields read without failing.
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        v["tasks"][0]["status"] = "parked".into();
        v["tasks"][0]["sparkle"] = true.into();
        std::fs::write(&file, v.to_string()).unwrap();
        let again = BoardStore::new(Some(dir.path()));
        again.read("/work/app", |b| {
            assert_eq!(b.tasks[0].status, TaskStatus::Todo);
            assert_eq!(b.tasks[0].extra["sparkle"], true);
            assert_eq!(b.next_id, 2);
        });
        // A Windows folder is one board in any case and with either
        // separator.
        assert_eq!(board_key(r"C:\Work\App"), board_key("c:/work/app"));
        assert_ne!(board_key("/work/app"), board_key("/work/App"));
    }

    /// `rule` with Mother Claude's gate (`npm test`) on the tasks of
    /// `roles`.
    fn gated(rule: ReviewRule, roles: &[&str]) -> ReviewRule {
        ReviewRule {
            gate: Some(GateRule {
                cmd: "npm test".into(),
                roles: roles.iter().map(|r| r.to_string()).collect(),
            }),
            ..rule
        }
    }

    /// A team without stages (the lead reviews when `reviews`).
    fn unstaged(reviews: bool) -> ReviewRule {
        ReviewRule {
            roles: crew(),
            lead: Some("lead".into()),
            ..ReviewRule::plain(reviews)
        }
    }

    fn gate_end(state: GateState, exit: Option<i32>, tail: &str) -> GateEnd {
        GateEnd {
            state,
            exit,
            tail: tail.into(),
            note: None,
        }
    }

    fn noted(state: GateState, note: &str) -> GateEnd {
        GateEnd {
            state,
            note: Some(note.into()),
            ..Default::default()
        }
    }

    #[test]
    fn mother_claudes_gate_runs_between_task_done_and_done() {
        let rule = gated(unstaged(false), &["impl-a"]);
        let mut b = Board::new("/p");
        for t in ["Parser", "Lexer"] {
            b.create(draft(t, "impl-a"), &lead(), &crew(), 1).unwrap();
        }
        b.create(draft("Guide", "docs"), &lead(), &crew(), 1)
            .unwrap();
        let a = worker("s-impl-a", "impl-a");
        b.claim(1, &a, &crew(), 2).unwrap();
        // What a role says of the gate, and of what it ran, is its claim.
        let said = TaskReport {
            gate_passed: Some(true),
            evidence: vec![Evidence {
                cmd: "cargo test".into(),
                exit: Some(0),
                tail: "ok".into(),
                verified: true,
                extra: BTreeMap::new(),
            }],
            ..report(&[])
        };
        let c = b.finish_with(1, said, Outcome::Done, &rule, &a, 3).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::Review, ChangeKind::GateQueued]);
        let t = &c.task;
        assert_eq!(t.status, TaskStatus::Review);
        assert!(t.gate_pending() && t.review.is_none());
        let g = t.gate.clone().unwrap();
        assert_eq!(
            (g.run, g.state, g.cmd.as_str(), g.queued_at, g.then_done),
            (1, GateState::Queued, "npm test", 3, true)
        );
        let r = t.result.as_ref().unwrap();
        assert_eq!(r.gate_passed, None, "Mother Claude's run decides");
        assert!(!r.evidence[0].verified);
        assert!(logged(t, "gate", "run 1 waits for its turn"));
        let json = serde_json::to_value(t).unwrap();
        assert_eq!(json["gate"]["state"], "queued", "{json}");
        assert_eq!(json["gate"]["thenDone"], true, "{json}");
        assert!(json["gate"].get("failedBefore").is_none(), "{json}");
        assert!(json["gate"].get("startedAt").is_none(), "{json}");
        // Its role takes nothing while the gate reads its worktree; the
        // others go on.
        assert_eq!((b.gating("impl-a"), b.gating("impl-b")), (Some(1), None));
        assert!(b.next_for(&crew()[1]).is_none());
        let e = b.claim(2, &a, &crew(), 4).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string()
                .contains("Task 1's gate runs in your worktree: you take no task until it ends"),
            "{e}"
        );
        b.claim(3, &worker("s-docs", "docs"), &crew(), 4).unwrap();
        // Nobody reviews it meanwhile, and the lead does not accept it.
        let e = b
            .update_with(1, status(TaskStatus::Done), &lead(), &crew(), &rule, 4)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string().contains(
                "Task 1's gate waits for its turn: Mother Claude runs `npm test` in its role's \
                 worktree"
            ),
            "{e}"
        );
        let e = b
            .review(1, verdict("approve"), &lead(), &rule, 4)
            .unwrap_err();
        assert!(e.to_string().contains("You can send it back"), "{e}");
        let user = Actor::User("desktop".into());
        let e = b
            .review(1, verdict("approve"), &user, &rule, 4)
            .unwrap_err();
        assert!(e.to_string().contains("You can cancel the gate"), "{e}");
        // It starts at the worktree's commit, once.
        assert_eq!(b.gates_queued(), vec![(1, 1, 3)]);
        let oid = "0123456789abcdef0123456789abcdef01234567";
        assert!(b.gate_started(1, 2, Some(oid.into()), 5).is_none());
        let c = b.gate_started(1, 1, Some(oid.into()), 5).unwrap();
        assert!(c.kinds.is_empty());
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!(
            (g.state, g.started_at, g.commit.as_deref()),
            (GateState::Running, Some(5), Some(oid))
        );
        assert!(logged(&c.task, "gate", "run 1 started"));
        assert!(b.gates_queued().is_empty());
        assert_eq!(b.gates_running(), vec![(1, 1)]);
        assert!(b.gate_started(1, 1, None, 6).is_none(), "once");
        let e = b
            .update_with(1, status(TaskStatus::Done), &lead(), &crew(), &rule, 6)
            .unwrap_err();
        assert!(e.to_string().contains("Task 1's gate runs:"), "{e}");
        // It passes: done, with its run as verified evidence.
        let end = gate_end(GateState::Passed, Some(0), "42 passed");
        let c = b.gate_ended(1, 1, end, &rule, 9).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Done]);
        assert!(matches!(c.actor, Actor::System));
        let t = b.get(1).unwrap();
        assert_eq!((t.status, t.ended_at), (TaskStatus::Done, Some(9)));
        let r = t.result.as_ref().unwrap();
        assert_eq!(r.gate_passed, Some(true));
        let e = r.evidence.last().unwrap();
        assert_eq!(
            (e.cmd.as_str(), e.exit, e.tail.as_str(), e.verified),
            ("npm test", Some(0), "42 passed", true)
        );
        assert!(logged(t, "gate", "run 1 passed"));
        assert!(logged(t, "status", "review → done"));
        let json = serde_json::to_value(r).unwrap();
        assert_eq!(json["evidence"][1]["verified"], true, "{json}");
        assert!(json["evidence"][0].get("verified").is_none(), "{json}");
        assert!(
            b.gate_ended(1, 1, gate_end(GateState::Failed, Some(1), ""), &rule, 10)
                .is_none(),
            "it ended"
        );
        // Its role takes its next task; a failed one gets no gate.
        assert_eq!(b.gating("impl-a"), None);
        assert_eq!(b.next_for(&crew()[1]).map(|t| t.id), Some(2));
        b.claim(2, &a, &crew(), 11).unwrap();
        let c = b
            .finish_with(2, report(&[]), Outcome::Failed, &rule, &a, 12)
            .unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::Failed]);
        assert!(c.task.gate.is_none());
        // A state a newer version writes reads as one that could not run.
        let g: GateRun = serde_json::from_value(serde_json::json!({
            "run": 2, "state": "paused", "cmd": "npm test", "queuedAt": 1, "lane": 3
        }))
        .unwrap();
        assert_eq!(
            (g.state, g.extra["lane"].clone()),
            (GateState::Error, 3.into())
        );
    }

    #[test]
    fn the_review_opens_once_the_gate_passed_and_a_failure_goes_back_with_the_output() {
        let rule = gated(
            staged(&[("check", "checker"), ("final", "lead")]),
            &["impl-a"],
        );
        let mut b = finished(&rule, "impl-a");
        let t = b.get(1).unwrap();
        assert!(t.gate_pending());
        assert_eq!(t.stage().unwrap().stage, "check");
        assert!(!t.gate.as_ref().unwrap().then_done, "its review comes next");
        // Nobody reviews it while the gate is due.
        assert!(b.open_review(1, &rule, 4).is_empty());
        // The gate fails: back to its role, with the output.
        b.gate_started(1, 1, None, 4).unwrap();
        let end = gate_end(GateState::Failed, Some(3), "missing ok.txt");
        let c = b.gate_ended(1, 1, end, &rule, 5).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Reopened]);
        assert_eq!(
            (c.before, c.held_by.as_deref()),
            (TaskStatus::Review, Some("s-impl-a"))
        );
        let t = b.get(1).unwrap();
        assert_eq!(
            (t.status, t.claimed_by.as_deref()),
            (TaskStatus::Todo, None)
        );
        assert_eq!(t.result.as_ref().unwrap().gate_passed, Some(false));
        assert!(!t.wants_fresh(), "round 1 of 3");
        let g = t.gate_sent_back().unwrap();
        assert_eq!(
            (g.state, g.exit, g.tail.as_str(), g.ended_at),
            (GateState::Failed, Some(3), "missing ok.txt", Some(5))
        );
        assert!(logged(t, "gate", "run 1 failed with exit code 3"));
        assert!(logged(t, "status", "review → todo"));
        // Its role fixes it; the second run passes and opens the review.
        let a = worker("s-impl-a", "impl-a");
        b.claim(1, &a, &crew(), 6).unwrap();
        let c = b
            .finish_with(1, report(&[]), Outcome::Done, &rule, &a, 7)
            .unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::Review, ChangeKind::GateQueued]);
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!((g.run, g.failed_before, g.state), (2, 1, GateState::Queued));
        assert_eq!(c.task.stage().unwrap().round, 2);
        assert!(c.task.gate_sent_back().is_none());
        b.gate_started(1, 2, None, 8).unwrap();
        let end = gate_end(GateState::Passed, Some(0), "all good");
        let c = b.gate_ended(1, 2, end, &rule, 9).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Review]);
        let opened = b.open_review(1, &rule, 9);
        let review = &opened[0].task;
        assert_eq!(review.role.as_deref(), Some("checker"));
        assert!(
            review
                .goal
                .contains("Mother Claude ran the gate on it (`npm test`): it passed."),
            "{}",
            review.goal
        );
        let t = b.get(1).unwrap();
        assert!(t.result.as_ref().unwrap().evidence.last().unwrap().verified);
        // A pass ends the count of failures in a row.
        let checker = worker("s-checker", "checker");
        b.claim(review.id, &checker, &crew(), 10).unwrap();
        b.review(
            review.id,
            changes("important", "Drops the last line"),
            &checker,
            &rule,
            11,
        )
        .unwrap();
        b.claim(1, &a, &crew(), 12).unwrap();
        let c = b
            .finish_with(1, report(&[]), Outcome::Done, &rule, &a, 13)
            .unwrap();
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!((g.run, g.failed_before), (3, 0));
    }

    #[test]
    fn a_gate_that_keeps_failing_counts_the_rounds_of_its_review() {
        let rule = ReviewRule {
            max_rounds: 1,
            ..gated(staged(&[("check", "checker")]), &["impl-a"])
        };
        let mut b = finished(&rule, "impl-a");
        let fail = |b: &mut Board, run: u32, at: i64| {
            b.gate_started(1, run, None, at).unwrap();
            let end = gate_end(GateState::Failed, Some(1), "1 failed");
            b.gate_ended(1, run, end, &rule, at + 1).unwrap()
        };
        let finish = |b: &mut Board, session: &str, at: i64| {
            b.assign(1, session, &crew()[1], at).unwrap();
            b.took_fresh(1, session, Some(2), at).unwrap();
            let w = worker(session, "impl-a");
            b.finish_with(1, report(&[]), Outcome::Done, &rule, &w, at + 1)
                .unwrap();
        };
        // Round 1 is its role's last: a new session takes it.
        let c = fail(&mut b, 1, 10);
        assert_eq!(
            c.kinds,
            vec![
                ChangeKind::GateFailed,
                ChangeKind::Reopened,
                ChangeKind::Fresh
            ]
        );
        assert!(c.task.wants_fresh());
        assert!(logged(
            &c.task,
            "fresh",
            "sent back in round 1: a new session of its role takes it, on a stronger model"
        ));
        finish(&mut b, "s-new-1", 12);
        // Round 2: a new session again.
        let c = fail(&mut b, 2, 20);
        assert!(c.is(ChangeKind::Fresh));
        finish(&mut b, "s-new-2", 22);
        // Round 3, after two new sessions: the lead rules.
        let c = fail(&mut b, 3, 30);
        assert_eq!(
            c.kinds,
            vec![
                ChangeKind::GateFailed,
                ChangeKind::Review,
                ChangeKind::RulingDue
            ]
        );
        let t = b.get(1).unwrap();
        assert_eq!(t.status, TaskStatus::Review);
        let st = t.stage().unwrap();
        assert_eq!(
            (st.reviewer, st.needs_ruling, st.round),
            (Reviewer::Lead, true, 3)
        );
        assert_eq!(t.gate.as_ref().unwrap().failed_before, 2);
        assert!(b.open_review(1, &rule, 32).is_empty(), "no reviewer now");
        // The lead's ruling sends it back: its packet then says the
        // ruling's findings, not the gate's output.
        assert!(b.get(1).unwrap().gate_sent_back().is_some());
        let ruled = VerdictDraft {
            ruling: Some(ruling("Split the parser first")),
            ..changes("important", "Too big to fix in place")
        };
        let out = b.review(1, ruled, &lead(), &rule, 33).unwrap();
        let c = out.last().unwrap();
        assert!(c.is(ChangeKind::Reopened) && c.is(ChangeKind::Ruled));
        assert!(b.get(1).unwrap().gate_sent_back().is_none());
    }

    #[test]
    fn without_stages_the_gate_fails_its_rounds_then_stays_for_the_lead() {
        let rule = gated(unstaged(true), &["impl-a"]);
        assert_eq!(rule.rounds(), 3);
        let mut b = finished(&rule, "impl-a");
        let a = worker("s-impl-a", "impl-a");
        let user = Actor::User("desktop".into());
        let run = |b: &mut Board, run: u32, end: GateEnd, at: i64| {
            b.gate_started(1, run, None, at).unwrap();
            b.gate_ended(1, run, end, &rule, at + 1).unwrap()
        };
        let again = |b: &mut Board, at: i64| {
            b.claim(1, &a, &crew(), at).unwrap();
            b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, at)
                .unwrap()
        };
        // A failure goes back to its role, outside any round.
        let c = run(&mut b, 1, gate_end(GateState::Failed, Some(1), "x"), 10);
        assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Reopened]);
        assert!(!c.task.wants_fresh() && c.task.review.is_none());
        let c = again(&mut b, 12);
        assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 1);
        // A run cancelled neither ends the count nor adds to it.
        let c = run(&mut b, 2, noted(GateState::Cancelled, "by desktop"), 20);
        assert_eq!(c.kinds, vec![ChangeKind::GateSkipped, ChangeKind::Review]);
        let c = b.gate_again(1, "npm test", &user, 22).unwrap();
        assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 1);
        // Out of time is a failure.
        let c = run(&mut b, 3, noted(GateState::TimedOut, "within 30 min"), 30);
        assert!(c.is(ChangeKind::Reopened));
        let g = c.task.gate_sent_back().unwrap();
        assert_eq!(g.line(), "did not finish within 30 min");
        let c = again(&mut b, 32);
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!((g.run, g.failed_before), (4, 2));
        let json = serde_json::to_value(g).unwrap();
        assert_eq!(json["failedBefore"], 2, "{json}");
        // The third failure in a row stays in review for the lead.
        let c = run(&mut b, 4, gate_end(GateState::Failed, Some(2), "y"), 40);
        assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Review]);
        let t = b.get(1).unwrap();
        assert_eq!(
            (t.status, t.claimed_by.as_deref()),
            (TaskStatus::Review, Some("s-impl-a"))
        );
        assert!(!t.gate_pending());
        assert!(logged(
            t,
            "gate",
            "failed 3 times in a row: it stays in review for the lead"
        ));
        // The lead sends it back with what to change; its packet keeps the
        // gate's output.
        let back = TaskPatch {
            status: Some(TaskStatus::Todo),
            note: Some("Mock the clock".into()),
            escalate: true,
            ..Default::default()
        };
        b.update_with(1, back, &lead(), &crew(), &rule, 42).unwrap();
        assert!(b.get(1).unwrap().gate_sent_back().is_some());
        let c = again(&mut b, 44);
        assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 3);
        let c = run(&mut b, 5, gate_end(GateState::Passed, Some(0), "ok"), 50);
        assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Review]);
        assert!(!c.task.gate.as_ref().unwrap().then_done, "the lead reviews");
        let c = b.gate_again(1, "npm test", &user, 52).unwrap();
        assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 0);
    }

    #[test]
    fn a_gate_that_did_not_run_lets_the_review_go_on_and_runs_again_on_request() {
        let rule = gated(staged(&[("check", "checker")]), &["impl-a"]);
        let mut b = finished(&rule, "impl-a");
        let user = Actor::User("desktop".into());
        let c = b
            .gate_ended(1, 1, noted(GateState::Cancelled, "by desktop"), &rule, 5)
            .unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::GateSkipped, ChangeKind::Review]);
        let t = b.get(1).unwrap();
        assert_eq!(t.status, TaskStatus::Review);
        assert_eq!(t.result.as_ref().unwrap().gate_passed, None);
        assert!(logged(t, "gate", "run 1 was cancelled by desktop"));
        assert!(t.gate_sent_back().is_none());
        let opened = b.open_review(1, &rule, 6);
        assert!(
            opened[0]
                .task
                .goal
                .contains("Mother Claude's run of the gate (`npm test`) was cancelled by desktop."),
            "{}",
            opened[0].task.goal
        );
        // It runs again on request, once at a time, and its pass leads
        // where the first one's would have.
        let c = b.gate_again(1, "npm test", &user, 7).unwrap();
        assert_eq!(c.kinds, vec![ChangeKind::GateQueued]);
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!(
            (g.run, g.state, g.then_done, g.queued_at),
            (2, GateState::Queued, false, 7)
        );
        assert!(logged(&c.task, "gate", "run 2 waits for its turn"));
        let e = b.gate_again(1, "npm test", &user, 8).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string().contains("Task 1's gate waits for its turn"),
            "{e}"
        );
        // It could not run: why, in its line; a state no job ends with
        // reads as that too.
        let why = "the impl-a role's worktree is not there";
        b.gate_ended(1, 2, noted(GateState::Error, why), &rule, 9)
            .unwrap();
        let g = b.get(1).unwrap().gate.clone().unwrap();
        assert_eq!(g.line(), format!("could not run: {why}"));
        b.gate_again(1, "npm test", &user, 10).unwrap();
        let c = b
            .gate_ended(1, 3, gate_end(GateState::Running, None, ""), &rule, 11)
            .unwrap();
        assert_eq!(c.task.gate.as_ref().unwrap().state, GateState::Error);
        // Only while in review.
        b.update_with(1, status(TaskStatus::Cancelled), &user, &crew(), &rule, 12)
            .unwrap();
        let e = b.gate_again(1, "npm test", &user, 13).unwrap_err();
        assert!(
            e.to_string()
                .contains("Task 1 is cancelled: its gate runs again only while it is in review"),
            "{e}"
        );
    }

    #[test]
    fn a_gate_cut_off_runs_again_and_one_nothing_waits_for_is_cancelled() {
        let rule = gated(staged(&[("check", "checker")]), &["impl-a", "impl-b"]);
        let mut b = finished(&rule, "impl-a");
        b.create(draft("Lexer", "impl-b"), &lead(), &crew(), 4)
            .unwrap();
        let bee = worker("s-impl-b", "impl-b");
        b.claim(2, &bee, &crew(), 4).unwrap();
        b.finish_with(2, report(&[]), Outcome::Done, &rule, &bee, 5)
            .unwrap();
        // The longest waiting first.
        assert_eq!(b.gates_queued(), vec![(1, 1, 3), (2, 1, 5)]);
        // Mother Claude stopped while run 1 ran: it waits again.
        b.gate_started(1, 1, Some("abc".into()), 6).unwrap();
        assert_eq!(b.get(1).unwrap().gate.as_ref().unwrap().commit, None);
        assert!(b.gate_cut(1, 2, "Mother Claude stopped", 7).is_none());
        let c = b.gate_cut(1, 1, "Mother Claude stopped", 7).unwrap();
        assert!(c.kinds.is_empty());
        let g = c.task.gate.as_ref().unwrap();
        assert_eq!((g.state, g.started_at), (GateState::Queued, None));
        assert!(logged(
            &c.task,
            "gate",
            "run 1 was cut (Mother Claude stopped): it runs again"
        ));
        assert!(b.gate_cut(1, 1, "again", 8).is_none(), "only one that runs");
        assert_eq!(b.gates_queued(), vec![(1, 1, 3), (2, 1, 5)]);
        // Task 2 is sent back while its gate waits: nothing waits for the
        // gate any more.
        let back = TaskPatch {
            status: Some(TaskStatus::Todo),
            note: Some("Wrong file".into()),
            ..Default::default()
        };
        b.update_with(2, back, &lead(), &crew(), &rule, 9).unwrap();
        let out = b.settle(9);
        assert!(out.iter().any(|c| c.task.id == 2 && c.kinds.is_empty()));
        let t = b.get(2).unwrap();
        let g = t.gate.as_ref().unwrap();
        assert_eq!((g.state, g.ended_at), (GateState::Cancelled, Some(9)));
        assert_eq!(g.line(), "was cancelled as its task is todo now");
        assert!(logged(
            t,
            "gate",
            "run 1 was cancelled as its task is todo now"
        ));
        assert_eq!(b.gating("impl-b"), None);
        assert_eq!(b.gates_queued(), vec![(1, 1, 3)]);
        assert!(b.settle(10).iter().all(|c| c.task.id != 2), "once");
        // The end of a run nothing waits for changes nothing.
        let end = gate_end(GateState::Passed, Some(0), "");
        assert!(b.gate_ended(2, 1, end, &rule, 10).is_none());
    }

    // ─────────────────────────── a goal's final review ───────────────────────────

    /// A board with goal 1 ("Login", active from `base0`) and its tasks 1
    /// and 2, P2 and P3, claimed by impl-a and impl-b.
    fn goal_board() -> Board {
        let mut b = Board::new("/p");
        let active = GoalDraft {
            brief: "Sign in and out.".into(),
            status: Some(GoalStatus::Active),
            ..set("Login")
        };
        let rule = GoalRule {
            base: Some("base0".into()),
            ..Default::default()
        };
        b.create_goal(active, &lead(), &rule, 1).unwrap();
        for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
            let d = TaskDraft {
                goal_id: Some(1),
                priority: Some(id as u8 + 1),
                ..draft(&format!("Part {id}"), role)
            };
            b.create(d, &lead(), &crew(), 1).unwrap();
            b.claim(id, &worker(&format!("s-{role}"), role), &crew(), 2)
                .unwrap();
        }
        b
    }

    /// The worker of `role` finishes task `id` as done at `at`.
    fn done_by(b: &mut Board, id: u64, role: &str, at: i64) {
        let w = worker(&format!("s-{role}"), role);
        b.finish_with(id, report(&[]), Outcome::Done, &unstaged(false), &w, at)
            .unwrap();
    }

    /// The stages of `rule`'s final review: (id, by).
    fn final_ids(rule: &ReviewRule) -> Vec<(String, String)> {
        rule.final_stages()
            .into_iter()
            .map(|s| (s.id, s.by))
            .collect()
    }

    fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
        v.iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn close(report: &str) -> GoalPatch {
        GoalPatch {
            status: Some(GoalStatus::Done),
            report: Some(report.into()),
            ..Default::default()
        }
    }

    fn goal_logged(g: &Goal, action: &str, detail: &str) -> bool {
        g.history
            .iter()
            .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
    }

    #[test]
    fn a_goals_final_review_takes_the_teams_stages_and_the_user_last() {
        // A team that reviews nothing has no final review; one that
        // reviews without stages, the lead's.
        assert!(unstaged(false).final_stages().is_empty());
        assert_eq!(final_ids(&unstaged(true)), pairs(&[("lead", "lead")]));
        // The team's stages, each on the whole change, whatever classes
        // it takes for a task.
        let mut rule = staged(&[("check", "checker"), ("final", "lead")]);
        rule.stages[0].classes = vec!["implement".into()];
        assert_eq!(
            final_ids(&rule),
            pairs(&[("check", "checker"), ("final", "lead")])
        );
        assert!(rule.final_stages().iter().all(|s| s.classes.is_empty()));
        // The user last when the team asks them, in place of a stage of
        // theirs among the team's, under an id no other stage has.
        let mut rule = staged(&[("user", "checker"), ("me", "user"), ("final", "lead")]);
        rule.finish_by_user = true;
        assert_eq!(
            final_ids(&rule),
            pairs(&[("user", "checker"), ("final", "lead"), ("user-2", "user")])
        );
        let mut alone = unstaged(false);
        alone.finish_by_user = true;
        assert_eq!(final_ids(&alone), pairs(&[("user", "user")]));
    }

    #[test]
    fn mother_claude_opens_a_goals_final_review_once_its_work_has_ended() {
        let rule = staged(&[("check", "checker"), ("final", "lead")]);
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        // A task of its work is open: not yet.
        assert!(b.final_reviews_due(&rule).is_empty());
        assert!(b
            .open_final_review(1, &rule, Some("head1".into()), 4)
            .is_none());
        done_by(&mut b, 2, "impl-b", 5);
        // A team that reviews no goal never opens one.
        assert!(b.final_reviews_due(&unstaged(false)).is_empty());
        assert_eq!(b.final_reviews_due(&rule), vec![1]);
        let c = b
            .open_final_review(1, &rule, Some("head1".into()), 6)
            .unwrap();
        assert_eq!(c.kinds, vec![GoalChangeKind::FinalReview]);
        assert_eq!(c.actor, Actor::System);
        assert_eq!(c.tasks.len(), 1);
        assert!(c.tasks[0].is(ChangeKind::Created));
        let t = &c.tasks[0].task;
        assert_eq!(
            (t.id, t.role.as_deref(), t.class.as_deref(), t.priority),
            (3, Some("checker"), Some("review"), 2)
        );
        assert_eq!(
            (t.goal_id, t.review_of_goal, t.review_of),
            (Some(1), Some(1), None)
        );
        assert!(t.is_review());
        assert_eq!(t.title, "Final review of goal 1: Login");
        assert!(t.goal.contains(r#"task_review {"goal": 1}"#), "{}", t.goal);
        assert_eq!(t.row().review_of_goal, Some(1));
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (
                r.at.stage.as_str(),
                r.at.reviewer,
                r.at.by.as_deref(),
                r.at.round,
                r.at.child
            ),
            ("check", Reviewer::Role, Some("checker"), 1, Some(3))
        );
        assert_eq!(
            (r.state, r.base.as_deref(), r.head.as_deref(), r.opened_at),
            (FinalState::Open, Some("base0"), Some("head1"), 6)
        );
        assert!(goal_logged(
            &c.goal,
            "final review",
            "check, by the checker role"
        ));
        // Once: its review task is open.
        assert!(b.final_reviews_due(&rule).is_empty());
        // The goal's row counts its work, not its review; so does the board.
        let row = &b.goal_rows()[0];
        assert_eq!((row.tasks, row.open, row.done), (2, 0, 2));
        assert_eq!((b.counts()["done"], b.counts()["todo"]), (2, 0));
        assert_eq!(
            (row.review, row.stage.as_deref()),
            (Some(FinalState::Open), Some("check"))
        );
        // The roles that did its work never review it.
        let review = b.get(3).unwrap().clone();
        assert!(!may_take(&b.tasks, &review, "impl-a"));
        assert!(!may_take(&b.tasks, &review, "impl-b"));
        assert!(may_take(&b.tasks, &review, "checker"));
        // Only the holder of its review task gives that stage's verdict.
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 7)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("review task 3"), "{e}");
        let checker = worker("s-checker", "checker");
        let e = b
            .review_goal(1, verdict("approve"), &checker, &rule, None, 7)
            .unwrap_err();
        assert!(e.to_string().contains("which you do not hold"), "{e}");
        // Its verdict is the goal's: never task_done, nor a task's review,
        // nor done or failed by hand.
        b.claim(3, &checker, &crew(), 7).unwrap();
        let e = b
            .finish_with(3, report(&[]), Outcome::Done, &rule, &checker, 7)
            .unwrap_err();
        assert!(e.to_string().contains(r#"task_review {"goal": 1"#), "{e}");
        let e = b
            .review(3, verdict("approve"), &checker, &rule, 7)
            .unwrap_err();
        assert!(e.to_string().contains(r#"task_review {"goal": 1"#), "{e}");
        let by_hand = TaskPatch {
            status: Some(TaskStatus::Done),
            ..Default::default()
        };
        assert!(b
            .update_with(3, by_hand, &lead(), &crew(), &rule, 7)
            .is_err());
        let moved = TaskPatch {
            role: Some("docs".into()),
            ..Default::default()
        };
        assert_eq!(
            b.update_with(3, moved, &lead(), &crew(), &rule, 7)
                .unwrap_err()
                .code(),
            "denied"
        );
        let c = b
            .review_goal(1, verdict("approve"), &checker, &rule, None, 8)
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::FinalReview]
        );
        assert_eq!(c.tasks.len(), 1);
        assert_eq!(
            (c.tasks[0].task.id, c.tasks[0].task.status),
            (3, TaskStatus::Done)
        );
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.at.stage.as_str(), r.at.reviewer, r.at.child, r.state),
            ("final", Reviewer::Lead, None, FinalState::Open)
        );
        let v = &r.verdicts[0];
        assert_eq!(
            (v.stage.as_str(), v.by.as_str(), v.head.as_deref()),
            ("check", "checker", Some("head1"))
        );
        // The lead's stage has no review task.
        assert!(b.final_reviews_due(&rule).is_empty());
        // The lead closes it only once the review approved it.
        let keep = GoalRule {
            final_review: true,
            ..Default::default()
        };
        let e = b
            .update_goal(1, close("Login works."), &lead(), &keep, 9)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string()
                .contains("is in its final review, at stage final, by the lead"),
            "{e}"
        );
        let c = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 9)
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::Approved]
        );
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!((r.state, r.approved_at), (FinalState::Approved, Some(9)));
        assert!(b.final_reviews_due(&rule).is_empty());
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 10)
            .unwrap_err();
        assert!(e.to_string().contains("approved it already"), "{e}");
        let c = b
            .update_goal(1, close("Login works."), &lead(), &keep, 10)
            .unwrap();
        assert_eq!(c.goal.status, GoalStatus::Done);
        let f = c.goal.finish.as_ref().unwrap();
        assert_eq!(
            (f.step, f.commit.as_deref(), f.merged, f.by.as_str()),
            (FinishStep::Keep, Some("head1"), false, "lead (lead)")
        );
        assert!(goal_logged(
            &c.goal,
            "finish",
            "its work stays on the team's branch at head1"
        ));
        // Opened again, it has not ended.
        let again = b
            .update_goal(1, to(GoalStatus::Active), &user(), &keep, 11)
            .unwrap();
        assert_eq!(again.goal.finish, None);
    }

    #[test]
    fn a_final_verdict_keeps_the_commit_its_stage_read() {
        // The goal's diff reads the team's branch as it is, so a commit
        // that lands after the round opened — the lead committing a role's
        // accepted work from a shared checkout — is what the stage read:
        // its verdict keeps it, and the review approves it.
        let mut rule = staged(&[("check", "checker")]);
        rule.finish_by_user = true;
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        done_by(&mut b, 2, "impl-b", 5);
        let (opened, committed) = ("a".repeat(40), "b".repeat(40));
        b.open_final_review(1, &rule, Some(opened), 6).unwrap();
        let checker = worker("s-checker", "checker");
        b.claim(3, &checker, &crew(), 7).unwrap();
        let c = b
            .review_goal(
                1,
                verdict("approve"),
                &checker,
                &rule,
                Some(committed.clone()),
                8,
            )
            .unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(r.verdicts[0].head.as_deref(), Some(committed.as_str()));
        assert_eq!(r.head.as_deref(), Some(committed.as_str()));
        // Not a commit: the head it has stays.
        let c = b
            .review_goal(
                1,
                verdict("approve"),
                &user(),
                &rule,
                Some("main".into()),
                9,
            )
            .unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(r.state, FinalState::Approved);
        assert_eq!(r.verdicts[1].head.as_deref(), Some(committed.as_str()));
        assert_eq!(r.head.as_deref(), Some(committed.as_str()));
    }

    #[test]
    fn a_final_review_asks_for_fixes_once_then_the_lead_rules() {
        let rule = staged(&[("check", "checker")]);
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        done_by(&mut b, 2, "impl-b", 4);
        b.open_final_review(1, &rule, Some("head1".into()), 5)
            .unwrap();
        let checker = worker("s-checker", "checker");
        b.claim(3, &checker, &crew(), 5).unwrap();
        // A verdict is checked as a task's is.
        assert_eq!(
            b.review_goal(1, verdict("changes"), &checker, &rule, None, 6)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        let c = b
            .review_goal(
                1,
                changes("important", "No sign-out"),
                &checker,
                &rule,
                None,
                6,
            )
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::FixesAsked]
        );
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.state, r.at.stage.as_str(), r.at.child),
            (FinalState::Changes, "check", None)
        );
        assert!(goal_logged(
            &c.goal,
            "final review",
            "changes asked for at stage check: the lead writes the fix tasks"
        ));
        // Nothing to review until the fixes have ended; the lead writes
        // them (a reviewer has no more to say meanwhile).
        assert!(b.final_reviews_due(&rule).is_empty());
        let e = b
            .review_goal(1, verdict("approve"), &checker, &rule, None, 7)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 7)
            .unwrap_err();
        assert!(e.to_string().contains("rule that none is needed"), "{e}");
        let fix = TaskDraft {
            goal_id: Some(1),
            ..draft("Sign out", "impl-a")
        };
        b.create(fix, &lead(), &crew(), 7).unwrap();
        b.claim(4, &worker("s-impl-a", "impl-a"), &crew(), 7)
            .unwrap();
        // While it runs, the goal is not closed, nor reviewed.
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 8)
            .unwrap_err();
        assert!(e.to_string().contains("work under way (task 4)"), "{e}");
        done_by(&mut b, 4, "impl-a", 9);
        // The stage that asked reads the change again, a round on.
        assert_eq!(b.final_reviews_due(&rule), vec![1]);
        let c = b
            .open_final_review(1, &rule, Some("head2".into()), 10)
            .unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (
                r.at.stage.as_str(),
                r.at.round,
                r.at.child,
                r.state,
                r.head.as_deref()
            ),
            ("check", 2, Some(5), FinalState::Open, Some("head2"))
        );
        assert!(c.tasks[0].task.goal.contains("round 2"));
        b.claim(5, &checker, &crew(), 10).unwrap();
        // Asked again: it waits for the lead's ruling.
        let c = b
            .review_goal(
                1,
                changes("critical", "Tokens leak"),
                &checker,
                &rule,
                None,
                11,
            )
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::RulingDue]
        );
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.state, r.at.reviewer, r.at.needs_ruling, r.at.child),
            (FinalState::Open, Reviewer::Lead, true, None)
        );
        assert_eq!(c.tasks[0].task.status, TaskStatus::Done);
        let e = b
            .review_goal(1, verdict("approve"), &checker, &rule, None, 12)
            .unwrap_err();
        assert!(e.to_string().contains("waits for the lead's ruling"), "{e}");
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 12)
            .unwrap_err();
        assert!(e.to_string().contains("A ruling is due on goal 1"), "{e}");
        let ruled = VerdictDraft {
            ruling: Some(ruling("Ship it; the leak is in a test fixture")),
            ..verdict("approve")
        };
        let c = b.review_goal(1, ruled, &lead(), &rule, None, 12).unwrap();
        assert_eq!(
            c.kinds,
            vec![
                GoalChangeKind::Verdict,
                GoalChangeKind::Approved,
                GoalChangeKind::Ruled
            ]
        );
        assert_eq!(c.goal.review.as_ref().unwrap().state, FinalState::Approved);
        let d = b.decisions_for(Some(1), None);
        assert_eq!(d.len(), 1);
        assert_eq!(
            (d[0].goal, d[0].task, d[0].by.as_str()),
            (Some(1), None, "lead (lead)")
        );
    }

    #[test]
    fn the_lead_may_rule_that_no_fix_is_needed_and_the_user_reviews_at_any_stage() {
        let mut rule = staged(&[("check", "checker")]);
        rule.finish_by_user = true;
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        done_by(&mut b, 2, "impl-b", 4);
        b.open_final_review(1, &rule, None, 5).unwrap();
        let checker = worker("s-checker", "checker");
        b.claim(3, &checker, &crew(), 5).unwrap();
        b.review_goal(
            1,
            changes("important", "No sign-out"),
            &checker,
            &rule,
            None,
            6,
        )
        .unwrap();
        // The lead rules that no fix is needed: the review goes on, to you.
        let ruled = |decided: &str| VerdictDraft {
            ruling: Some(ruling(decided)),
            ..verdict("approve")
        };
        let c = b
            .review_goal(
                1,
                ruled("Sign-out comes with the next goal"),
                &lead(),
                &rule,
                None,
                7,
            )
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![
                GoalChangeKind::Verdict,
                GoalChangeKind::FinalReview,
                GoalChangeKind::Ruled
            ]
        );
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.at.stage.as_str(), r.at.reviewer, r.state),
            ("user", Reviewer::User, FinalState::Open)
        );
        // Your stage: the lead neither gives its verdict nor overrules yours.
        assert!(b.final_reviews_due(&rule).is_empty());
        let e = b
            .review_goal(1, verdict("approve"), &lead(), &rule, None, 8)
            .unwrap_err();
        assert!(e.to_string().contains("your user's verdict"), "{e}");
        let c = b
            .review_goal(
                1,
                changes("important", "Add a sign-out test"),
                &user(),
                &rule,
                None,
                8,
            )
            .unwrap();
        assert!(c.is(GoalChangeKind::FixesAsked));
        let e = b
            .review_goal(1, ruled("Tests later"), &lead(), &rule, None, 9)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
        assert!(e.to_string().contains("Your user asked for changes"), "{e}");
        // You may take it back: it is approved as it is.
        assert_eq!(
            b.review_goal(1, changes("minor", "Typo"), &user(), &rule, None, 9)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        let c = b
            .review_goal(1, verdict("approve"), &user(), &rule, None, 9)
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::Approved]
        );
        // Work that ends after the approval sends it through its stages
        // again.
        let more = TaskDraft {
            goal_id: Some(1),
            ..draft("Polish", "impl-b")
        };
        b.create(more, &lead(), &crew(), 10).unwrap();
        b.claim(4, &worker("s-impl-b", "impl-b"), &crew(), 10)
            .unwrap();
        assert!(b.final_reviews_due(&rule).is_empty());
        done_by(&mut b, 4, "impl-b", 11);
        let c = b.open_final_review(1, &rule, None, 12).unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.at.stage.as_str(), r.at.child, r.state, r.approved_at),
            ("check", Some(5), FinalState::Open, None)
        );
        b.claim(5, &checker, &crew(), 12).unwrap();
        // You give the verdict of a stage a role reviews: its review task
        // is no longer wanted.
        let c = b
            .review_goal(1, verdict("approve"), &user(), &rule, None, 13)
            .unwrap();
        assert_eq!(
            c.kinds,
            vec![GoalChangeKind::Verdict, GoalChangeKind::FinalReview]
        );
        assert!(c.tasks.is_empty(), "you hold no review task");
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (
                r.at.stage.as_str(),
                r.at.reviewer,
                r.verdicts.last().unwrap().by.as_str()
            ),
            ("user", Reviewer::User, "user (desktop)")
        );
        let out = b.settle(13);
        assert_eq!(out.len(), 1);
        assert_eq!(
            (out[0].task.id, out[0].task.status),
            (5, TaskStatus::Cancelled)
        );
        assert_eq!(out[0].held_by.as_deref(), Some("s-checker"));
        assert!(logged(
            &out[0].task,
            "status",
            "claimed → cancelled (goal 1 no longer waits for this review)"
        ));
    }

    #[test]
    fn a_review_task_whose_goal_has_work_again_is_cancelled_and_comes_back() {
        let rule = staged(&[("check", "implementer")]);
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        // Task 2 ends without being done: impl-b did no work of the goal,
        // so it may review it.
        let failed = worker("s-impl-b", "impl-b");
        b.finish_with(
            2,
            report(&[]),
            Outcome::Failed,
            &unstaged(false),
            &failed,
            4,
        )
        .unwrap();
        let c = b.open_final_review(1, &rule, None, 5).unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.at.reviewer, r.at.by.as_deref()),
            (Reviewer::Kind, Some("implementer"))
        );
        let review = b.get(3).unwrap().clone();
        assert_eq!(review.kind.as_deref(), Some("implementer"));
        assert!(!may_take(&b.tasks, &review, "impl-a"));
        assert!(may_take(&b.tasks, &review, "impl-b"));
        // More work in the goal: its review waits for it.
        let more = TaskDraft {
            goal_id: Some(1),
            ..draft("Retry part 2", "impl-a")
        };
        b.create(more, &lead(), &crew(), 6).unwrap();
        let out = b.settle(6);
        let cancelled = out.iter().find(|c| c.task.id == 3).unwrap();
        assert_eq!(cancelled.task.status, TaskStatus::Cancelled);
        assert!(logged(
            &cancelled.task,
            "status",
            "todo → cancelled (work of goal 1 is under way again: its final review waits for it)"
        ));
        assert!(b.final_reviews_due(&rule).is_empty());
        b.claim(4, &worker("s-impl-a", "impl-a"), &crew(), 7)
            .unwrap();
        done_by(&mut b, 4, "impl-a", 8);
        // The same stage and round read the change as it is now.
        let c = b.open_final_review(1, &rule, None, 9).unwrap();
        let r = c.goal.review.as_ref().unwrap();
        assert_eq!(
            (r.at.stage.as_str(), r.at.round, r.at.child),
            ("check", 1, Some(5))
        );
        // A review task lost to a cancel comes back, in no new round.
        let cancel = TaskPatch {
            status: Some(TaskStatus::Cancelled),
            ..Default::default()
        };
        b.update_with(5, cancel, &user(), &crew(), &rule, 10)
            .unwrap();
        assert_eq!(b.final_reviews_due(&rule), vec![1]);
        let c = b.open_final_review(1, &rule, None, 11).unwrap();
        assert!(c.kinds.is_empty());
        assert_eq!(c.goal.review.as_ref().unwrap().at.child, Some(6));
        assert_eq!(c.goal.review.as_ref().unwrap().opened_at, 9);
        // A goal that is cancelled takes its review task with it.
        let c = b
            .update_goal(
                1,
                to(GoalStatus::Cancelled),
                &lead(),
                &GoalRule::default(),
                12,
            )
            .unwrap();
        assert!(c.tasks.iter().any(|t| t.task.id == 6));
    }

    #[test]
    fn a_goal_closes_once_its_finish_step_is_done() {
        let rule = staged(&[("final", "lead")]);
        let mut b = goal_board();
        done_by(&mut b, 1, "impl-a", 3);
        done_by(&mut b, 2, "impl-b", 4);
        // Without its final review open, the lead is told it comes.
        let merge = |merged: Option<MergeCheck>| GoalRule {
            final_review: true,
            finish: FinishStep::Merge,
            branch: Some("team/login".into()),
            target: Some("main".into()),
            merged,
            ..Default::default()
        };
        let e = b
            .update_goal(1, close("Done."), &lead(), &merge(None), 5)
            .unwrap_err();
        assert!(e.to_string().contains("has not opened yet"), "{e}");
        b.open_final_review(1, &rule, Some("a".repeat(40)), 5)
            .unwrap();
        b.review_goal(1, verdict("approve"), &lead(), &rule, None, 6)
            .unwrap();
        // A merge: Mother Claude checks the target holds the approved
        // commit.
        let check = |tip: Option<&str>, commit: &str, holds: bool| {
            Some(MergeCheck {
                commit: commit.into(),
                target_tip: tip.map(str::to_string),
                holds,
            })
        };
        let approved = "a".repeat(40);
        for (m, says) in [
            (None, "could not check that main holds goal 1's work"),
            (
                check(None, &approved, false),
                "There is no branch main here",
            ),
            (
                check(Some(&"b".repeat(40)), &approved, false),
                "main (at bbbbbbbbbbbb) does not hold the approved commit (aaaaaaaaaaaa)",
            ),
            (
                check(Some(&"b".repeat(40)), &"c".repeat(40), true),
                "approved commit changed meanwhile",
            ),
        ] {
            let e = b
                .update_goal(1, close("Done."), &lead(), &merge(m), 7)
                .unwrap_err();
            assert_eq!(e.code(), "conflict");
            assert!(e.to_string().contains(says), "{e}");
        }
        // A pull request is named when the goal closes, and is an address.
        let pr = |p: &str| GoalPatch {
            pull_request: Some(p.into()),
            ..close("Done.")
        };
        let to_pr = GoalRule {
            finish: FinishStep::Pr,
            ..merge(None)
        };
        let e = b
            .update_goal(1, close("Done."), &lead(), &to_pr, 7)
            .unwrap_err();
        assert!(e.to_string().contains("gh pr create"), "{e}");
        for bad in ["http://example.com/1", "https://", "https://x/1 2"] {
            assert_eq!(
                b.update_goal(1, pr(bad), &lead(), &to_pr, 7)
                    .unwrap_err()
                    .code(),
                "invalid_arguments",
                "{bad}"
            );
        }
        let early = GoalPatch {
            pull_request: Some("https://github.com/o/r/pull/7".into()),
            ..Default::default()
        };
        assert_eq!(
            b.update_goal(1, early, &lead(), &to_pr, 7)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
        // Merged: closed, and its finish says so.
        let c = b
            .update_goal(
                1,
                close("Done."),
                &lead(),
                &merge(check(Some(&"d".repeat(40)), &approved, true)),
                8,
            )
            .unwrap();
        let f = c.goal.finish.as_ref().unwrap();
        assert_eq!(
            (
                f.step,
                f.merged,
                f.target.as_deref(),
                f.target_tip.clone(),
                f.commit.clone()
            ),
            (
                FinishStep::Merge,
                true,
                Some("main"),
                Some("d".repeat(40)),
                Some(approved.clone())
            )
        );
        assert!(goal_logged(
            &c.goal,
            "finish",
            "merged into main at aaaaaaaaaaaa, which Mother Claude checked"
        ));
        // A pull request, as named; and you close a goal whatever its
        // review and finish step say — the finish as Mother Claude finds it.
        b.update_goal(1, to(GoalStatus::Active), &user(), &to_pr, 9)
            .unwrap();
        let c = b
            .update_goal(1, pr("https://github.com/o/r/pull/7"), &lead(), &to_pr, 10)
            .unwrap();
        assert!(goal_logged(
            &c.goal,
            "finish",
            "pull request https://github.com/o/r/pull/7, as named (Mother Claude does not check it)"
        ));
        b.update_goal(1, to(GoalStatus::Active), &user(), &to_pr, 11)
            .unwrap();
        let c = b
            .update_goal(1, close("Done."), &user(), &merge(None), 12)
            .unwrap();
        assert_eq!(c.goal.status, GoalStatus::Done);
        assert!(goal_logged(
            &c.goal,
            "finish",
            "closed without a merge into main found"
        ));
        // Written only when there is one.
        let text = serde_json::to_string(&b.goal(1).unwrap()).unwrap();
        assert!(text.contains(r#""finish":{"step":"merge""#), "{text}");
        let fresh = serde_json::to_string(&goal_board().goal(1).unwrap()).unwrap();
        assert!(
            !fresh.contains("finish") && !fresh.contains("review"),
            "{fresh}"
        );
    }

    #[test]
    fn a_goal_none_of_whose_work_is_done_closes_with_its_report_alone() {
        // Its tasks failed: nothing of it changed, so there is nothing to
        // review or finish.
        let mut b = goal_board();
        for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
            let w = worker(&format!("s-{role}"), role);
            b.finish_with(id, report(&[]), Outcome::Failed, &unstaged(false), &w, 3)
                .unwrap();
        }
        assert!(b.final_reviews_due(&unstaged(true)).is_empty());
        let rule = GoalRule {
            final_review: true,
            finish: FinishStep::Pr,
            branch: Some("team/login".into()),
            target: Some("main".into()),
            ..Default::default()
        };
        // A pull request would carry nothing.
        let pr = GoalPatch {
            pull_request: Some("https://github.com/o/r/pull/7".into()),
            ..close("Nothing was needed.")
        };
        let e = b.update_goal(1, pr, &lead(), &rule, 4).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        assert!(e.to_string().contains("has no task done"), "{e}");
        let c = b
            .update_goal(1, close("Nothing was needed."), &lead(), &rule, 5)
            .unwrap();
        assert_eq!(c.goal.status, GoalStatus::Done);
        assert!(c.goal.finish.is_none() && c.goal.review.is_none());
        assert!(!c.goal.history.iter().any(|h| h.action == "finish"));
    }
}
