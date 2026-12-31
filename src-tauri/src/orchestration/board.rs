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
//! itself once what it depends on is done and in the team's code
//! ([`Merge`]); one of those that ends otherwise leaves it waiting, and the
//! lead is told.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::router::ModelChoice;
use super::templates::FinishStep;
use crate::machines::code::is_oid;

mod aside;
mod change;
mod decision;
mod deliver;
mod gate;
mod goal;
mod merge;
mod order;
mod package;
mod question;
mod review;
mod rounds;
mod store;
mod suggestion;
mod task;
mod team;
mod text;
mod wait;
mod whole;

pub use aside::*;
pub use change::*;
pub use decision::*;
pub use deliver::*;
pub use gate::*;
pub use goal::*;
pub use merge::*;
use order::*;
pub use package::*;
pub use question::*;
pub use review::*;
pub use rounds::*;
pub use store::*;
pub use suggestion::*;
pub use task::*;
pub use team::*;
pub use text::*;
pub use wait::*;
use whole::*;

/// Tasks kept per board; the oldest ended ones go first beyond it.
pub const MAX_TASKS: usize = 2000;
/// Progress notes kept per task (the newest).
pub const MAX_NOTES: usize = 50;
/// History entries kept per task (the newest).
pub const MAX_HISTORY: usize = 100;
/// The longest title of a task or a goal.
pub const TITLE_MAX: usize = 200;
/// The longest goal of a task: what and why.
pub const GOAL_MAX: usize = 8000;
/// The longest item of a list (a criterion, a constraint, a concern, a finding)
/// and the longest line said beside something else. What is longer is refused
/// ([`fits`]), never cut.
pub const ITEM_MAX: usize = 2000;
const ITEMS_MAX: usize = 50;
/// A task's acceptance criteria, at most: as many answers as a finisher
/// may give.
pub const MAX_CRITERIA: usize = ITEMS_MAX;
/// The files a packet names, at most.
pub const FILES_MAX: usize = 500;
/// The longest note, and the longest question of a task.
pub const NOTE_MAX: usize = 4000;
/// The longest summary of a result or a verdict.
pub const SUMMARY_MAX: usize = 8000;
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
/// The longest report of a goal.
pub const REPORT_MAX: usize = 8000;
/// The longest place of a plan (a path in the repository).
pub const PLAN_REF_MAX: usize = 500;
/// The longest pull request address a goal keeps.
const PULL_REQUEST_MAX: usize = 500;
/// The most tasks one task may depend on.
pub const MAX_DEPENDS: usize = 16;
/// The most goals one goal may come after ([`Goal::after`]).
pub const MAX_AFTER: usize = 8;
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
pub const FILE_REF_MAX: usize = 300;
/// The longest branch a result names.
const BRANCH_MAX: usize = 500;
const CMD_MAX: usize = 2000;
/// The rounds of fix tasks a goal's final review asks for before the lead
/// rules: its second request for changes waits for the lead's ruling.
pub const FINAL_FIX_ROUNDS: u8 = 1;

/// How the board's history names Mother Claude.
const SYSTEM: &str = "Mother Claude";

/// A role's proposals waiting for the lead or the user at once, at most.
pub const MAX_OPEN_PROPOSALS: usize = 5;
/// The longest question the lead asks on a goal.
pub const QUESTION_MAX: usize = 1000;
/// The longest option a question offers.
pub const OPTION_MAX: usize = 200;
/// The options one question offers, at most.
pub const MAX_OPTIONS: usize = 6;
/// The longest reason a question gives: what its answer changes.
pub const WHY_MAX: usize = 1000;
/// The longest answer in words.
pub const ANSWER_MAX: usize = 4000;
/// The questions of a goal that wait for the user at once, at most.
pub const MAX_OPEN_QUESTIONS: usize = 12;
/// The questions a goal keeps, answered or not.
pub const MAX_QUESTIONS: usize = 40;
/// The questions the lead asks in one call, at most.
pub const ASK_AT_ONCE: usize = 3;
/// The suggestions the lead gives as it closes a goal, at most: as many
/// wait for the user on a goal at once.
pub const MAX_SUGGESTIONS: usize = 5;
/// The suggestions a goal keeps, decided or not.
pub const MAX_SUGGESTIONS_KEPT: usize = 20;
/// The longest suggestion: a line for a role's charter, or the change in a
/// line.
const SUGGESTION_MAX: usize = 600;
/// The longest reason a suggestion gives: what the goal showed.
const SUGGESTION_WHY_MAX: usize = 600;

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
    /// Since when each finished task's work is followed into the team's
    /// code ([`Merge`]); none for a team that has nothing to merge. What
    /// ended before it — under an older version too — counts as merged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merges_since: Option<i64>,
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
    /// The team this board's team works for, by its label: what its lead
    /// asks of this one, moved here by Mother Claude
    /// (`orchestration::links`).
    Leading(String),
    /// A team that works for this board's, by its label: the work it hands
    /// over, brought here by Mother Claude.
    Led(String),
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
            Self::Leading(team) | Self::Led(team) => format!("the {team} team"),
            Self::System => "Mother Claude".to_string(),
        }
    }

    fn manages(&self) -> bool {
        matches!(
            self,
            Self::User(_) | Self::Leading(_) | Self::Session { lead: true, .. }
        )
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
    /// A goal without that question.
    #[error("Goal {0} has no question {1}.")]
    NoQuestion(u64, u64),
    /// A goal without that suggestion.
    #[error("Goal {0} has no suggestion {1}.")]
    NoSuggestion(u64, u64),
    #[error("{0}")]
    Denied(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    /// A verdict named a commit the work has moved on from since
    /// (`work_moved`): its giver reads it again.
    #[error("{0}")]
    Moved(String),
    /// An approval named a plan that has changed since (`plan_changed`):
    /// its giver reads it again.
    #[error("{0}")]
    PlanChanged(String),
}

impl BoardError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) | Self::NoGoal(_) | Self::NoQuestion(..) | Self::NoSuggestion(..) => {
                "not_found"
            }
            Self::Denied(_) => "denied",
            Self::Invalid(_) => "invalid_arguments",
            Self::Conflict(_) => "conflict",
            Self::Moved(_) => "work_moved",
            Self::PlanChanged(_) => "plan_changed",
        }
    }
}

impl Board {
    pub fn new(project: &str) -> Self {
        Self {
            project: project.to_string(),
            next_id: 1,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests;
