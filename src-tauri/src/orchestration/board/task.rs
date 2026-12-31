//! A task: its packet, who holds it, its progress, its result and its history.

use super::*;
use crate::orchestration::guard::glob_matches;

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
    /// gate), `set aside` (until when, and for what), `looks again`.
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
    /// How its finisher found each of the task's acceptance criteria, by
    /// number, in order: its claim, as the rest of the report is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acceptance: Vec<AcceptanceResult>,
    /// What its work changed, as Mother Claude read it with git at this
    /// `task_done`: not its finisher's claim. None when there was nothing
    /// to read (no repository, no start or end recorded, a read that
    /// failed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<Changed>,
    /// The files the task names to deliver, as Mother Claude found them at
    /// this `task_done` ([`Delivered`]): not its finisher's claim.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub delivered: Vec<Delivered>,
}

/// How a finisher found one of its task's acceptance criteria.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AcceptanceStatus {
    Passed,
    Failed,
    /// Something kept it from checking it (an access, a service that is
    /// down).
    Blocked,
    /// It did not check it. (A status a newer version writes reads as
    /// this: never as passed.)
    #[default]
    #[serde(other)]
    NotRun,
}

impl AcceptanceStatus {
    pub const ALL: [Self; 4] = [Self::Passed, Self::Failed, Self::Blocked, Self::NotRun];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Blocked => "blocked",
            Self::NotRun => "notRun",
        }
    }

    /// A request's status: one of [`Self::ALL`], never another read as not
    /// run.
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.as_str() == s.trim())
    }

    /// What became of a criterion, after its name: "criterion 2 failed".
    pub fn verb(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Blocked => "was blocked",
            Self::NotRun => "was not run",
        }
    }
}

/// A finisher's answer to one of its task's acceptance criteria
/// (`task_done` `acceptance`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AcceptanceResult {
    /// The criterion, by its number in the task's list (1 first).
    pub item: u32,
    pub status: AcceptanceStatus,
    /// What showed it: a command and what it printed, where it looked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A finisher's answers as the board keeps them: each criterion of `task`
/// at most once, by its number, in order, its note cleaned and nothing
/// else a caller sent — or why they cannot be kept.
fn answers_of(
    task: &Task,
    given: &[AcceptanceResult],
) -> Result<Vec<AcceptanceResult>, BoardError> {
    let n = task.acceptance.len();
    if n == 0 && !given.is_empty() {
        return Err(BoardError::Invalid(format!(
            "Task {} has no acceptance criteria: leave acceptance out.",
            task.id
        )));
    }
    let mut out: Vec<AcceptanceResult> = Vec::with_capacity(given.len());
    for a in given {
        let item = a.item;
        if item == 0 || item as usize > n {
            let numbered = match n {
                1 => "1 acceptance criterion".to_string(),
                n => format!("{n} acceptance criteria, numbered 1 to {n}"),
            };
            return Err(BoardError::Invalid(format!(
                "Task {} has {numbered}: there is no criterion {item}.",
                task.id
            )));
        }
        if out.iter().any(|o| o.item == item) {
            return Err(BoardError::Invalid(format!(
                "Criterion {item} is answered twice: answer each one once."
            )));
        }
        fits(&format!("The note on criterion {item}"), &a.note, ITEM_MAX)?;
        out.push(AcceptanceResult {
            item,
            status: a.status,
            note: clean(&a.note, ITEM_MAX),
            extra: BTreeMap::new(),
        });
    }
    out.sort_by_key(|a| a.item);
    Ok(out)
}

/// What keeps `answers` from making a task of `n` criteria done: each
/// criterion that did not pass, then those not answered — in a sentence
/// each ("criterion 2 failed", "criteria 3 and 4 are not answered").
/// Empty: every one passed.
pub fn unmet(n: usize, answers: &[AcceptanceResult]) -> Vec<String> {
    let mut out: Vec<String> = answers
        .iter()
        .filter(|a| a.status != AcceptanceStatus::Passed)
        .map(|a| format!("criterion {} {}", a.item, a.status.verb()))
        .collect();
    let open: Vec<String> = (1..=n as u32)
        .filter(|i| !answers.iter().any(|a| a.item == *i))
        .map(|i| i.to_string())
        .collect();
    match open.as_slice() {
        [] => {}
        [one] => out.push(format!("criterion {one} is not answered")),
        [rest @ .., last] => out.push(format!(
            "criteria {} and {last} are not answered",
            rest.join(", ")
        )),
    }
    out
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
    /// The computer Mother Claude ran it on, when that is another one (its
    /// name).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub on: String,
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
            ..Default::default()
        })
    }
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
    /// `mother-claude/<computer>/<team>/<role>-<task>`, once its work is
    /// here. In place: the branch checked out in its folder there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit the branch got for this task. In place: the commit its
    /// folder there was at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    /// The commit this work began on here: the role's last result before
    /// it, when it went on from there, else the code the role got. Never in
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
    /// It changed nothing since its last result, or since the code it got:
    /// nothing is to come. (Without a commit, `pending` or this, its work
    /// could not be taken, and `note` says why.)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nothing: bool,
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
    /// The other work it held as it was finished and the team's code did not:
    /// its merge brings that along (`super::super::lines`). Task 0: commits
    /// its role's worktree held before it, which no task has.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub along: Vec<Apart>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The code a task's work starts from, in its role's own worktree
/// (docs/TEAMS.md "Where a task's code comes from"): the team's newest as
/// the task was handed out, its own work so far when it goes on, the commit
/// under review for a review. Its role brings its worktree there itself,
/// with the commands its packet opens with.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Start {
    /// The commit its worktree is to hold before the work begins.
    pub tip: String,
    /// Where the worktree was as the task was handed out.
    pub from: String,
    /// What brings it there: plain git commands, in order, each run by
    /// itself. None once it holds the commit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
    /// A merge or the like was under way in the worktree: its role ends it
    /// first, and was given no command.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    /// Mother Claude set the worktree to it itself: its own copy, on the
    /// computer its role runs on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub set: bool,
    /// Where the worktree was as [`Self::commands`] were given, when that is
    /// not `from`: they move what was done since.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// What may stay under it besides that commit: its role's finished work
    /// that is not merged yet, or all its worktree held as it goes on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
    /// Other work that was not accepted as the task was handed out, its
    /// role's or what its worktree had reviewed: this one's never holds it,
    /// as its merge would bring it along.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub apart: Vec<Apart>,
    /// Whose work is under it, as it was then: what it began with and the
    /// team's code did not hold.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub under: Vec<Apart>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Start {
    /// Where the worktree was as its commands were given.
    pub fn given_at(&self) -> &str {
        self.at.as_deref().unwrap_or(&self.from)
    }
}

/// Where the work of another task ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Apart {
    pub task: u64,
    pub commit: String,
}

/// The work of another task of the board, beside a role's own
/// ([`Board::others`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Other {
    pub task: u64,
    /// Where it ended last.
    pub commit: String,
    /// It is the same role's.
    pub mine: bool,
    pub state: OtherState,
}

/// How far another task's work is from being the team's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherState {
    /// Done: a merge may bring it.
    Accepted,
    /// It waits for the lead's look, without a review stage: what its role
    /// does next stands on it.
    Waiting,
    /// At a review stage, or sent back.
    Open,
    /// Cancelled, or it failed.
    Dropped,
}

/// Where a task's work starts, as Mother Claude read it handing it out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Begin {
    /// The commit its diff starts at; `None` where a merge its role makes
    /// first will tell ([`Board::began_at`]).
    pub base: Option<String>,
    /// Its role works in a checkout it shares.
    pub shared: bool,
    pub start: Option<Start>,
}

/// The files a [`Changed`] names, at most.
pub const CHANGED_NAMES: usize = 50;
/// The files outside its packet's a [`Changed`] names, at most.
pub const CHANGED_OUTSIDE: usize = 20;
/// The longest file name a [`Changed`] keeps.
const CHANGED_NAME_MAX: usize = 300;

/// What a task's work changed, as Mother Claude read it itself with git at
/// its `task_done` (docs/TEAMS.md "What a task changed"): between the two
/// commits its [`Work`] keeps, never a list its finisher gave. A fact for
/// its reviewer and the lead: nothing is refused for it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Changed {
    /// The files it changed, and the lines added and removed in them (a
    /// binary file counts none).
    pub files: u32,
    pub added: u64,
    pub removed: u64,
    /// The first [`CHANGED_NAMES`] of those files, by their path in the
    /// repository.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// Of them, the ones that match none of the files the task's packet
    /// names (the ownership guard's matcher; a renamed file by either of
    /// its paths): the first [`CHANGED_OUTSIDE`], and how many in all.
    /// None when the packet names no file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outside: Vec<String>,
    #[serde(skip_serializing_if = "is_zero_u32")]
    pub outside_total: u32,
    /// The paths the renamed files among [`Self::names`] had before (a
    /// check or a stage for the files it changed asks both).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<String>,
    /// Where its role's folder is below the repository's top, when it is:
    /// a glob written from that folder matches a name from there too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Another role may change some of these files too, in the folder both
    /// work in: they may be its.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub beside: bool,
    /// The tasks its role did meanwhile in the same folder that some of these
    /// files may be of ([`Wait::take_next`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub meanwhile: Vec<u64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}

/// Whether one of `globs` names `path` (a path in the repository, from its
/// top): as it is, or below its role's folder (`prefix`).
pub fn names_it(globs: &[String], path: &str, prefix: Option<&str>, fold_case: bool) -> bool {
    let ways = ways_to(path, prefix, fold_case);
    globs
        .iter()
        .any(|g| ways.iter().any(|w| glob_matches(g, w, fold_case)))
}

/// Whether `path` (as in [`names_it`]) is one of `files`, each a file's path
/// and no glob, from the repository's top or from its role's folder.
pub fn is_one_of(files: &[String], path: &str, prefix: Option<&str>, fold_case: bool) -> bool {
    let ways = ways_to(path, prefix, fold_case);
    files.iter().any(|f| {
        let f: Vec<&str> = f.split('/').filter(|c| !c.is_empty()).collect();
        let is = |w: &Vec<String>| {
            w.len() == f.len() && f.iter().zip(w).all(|(a, b)| same_name(a, b, fold_case))
        };
        ways.iter().any(is)
    })
}

/// `path`, from its repository's top, as its folders and its name: whole, and
/// from `prefix`, when it is below that.
fn ways_to(path: &str, prefix: Option<&str>, fold_case: bool) -> Vec<Vec<String>> {
    let parts = |p: &str| -> Vec<String> {
        let named = p.split('/').filter(|c| !c.is_empty());
        named.map(str::to_string).collect()
    };
    let whole = parts(path);
    let pre = prefix.map(parts).unwrap_or_default();
    let inside = !pre.is_empty()
        && whole.len() > pre.len()
        && pre
            .iter()
            .zip(&whole)
            .all(|(a, b)| same_name(a, b, fold_case));
    let below = inside.then(|| whole[pre.len()..].to_vec());
    std::iter::once(whole).chain(below).collect()
}

fn same_name(a: &str, b: &str, fold_case: bool) -> bool {
    match fold_case {
        true => a.to_lowercase() == b.to_lowercase(),
        false => a == b,
    }
}

impl Changed {
    /// Which other tasks of its role some of it may be of, as a sentence's end:
    /// "task 6's, which its role did meanwhile".
    pub fn meanwhile_words(&self) -> Option<String> {
        let these = tasks_named(&self.meanwhile);
        match self.meanwhile.len() {
            0 => None,
            1 => Some(format!("{these}'s, which its role did meanwhile")),
            _ => Some(format!("of {these}, which its role did meanwhile")),
        }
    }

    /// `path` as a [`Changed`] keeps it: no control character, at most
    /// [`CHANGED_NAME_MAX`] characters.
    pub fn name(path: &str) -> String {
        path.chars()
            .map(|c| if c.is_control() { '?' } else { c })
            .take(CHANGED_NAME_MAX)
            .collect()
    }

    /// Whether it changed a file one of `globs` matches (written as a
    /// packet's files are: from its role's folder or the repository's top,
    /// the guard's matcher; `fold_case` on Windows), a renamed one by
    /// either of its paths. `None`: it cannot tell — none of the names it
    /// kept matches, and they are not all it changed.
    pub fn touches(&self, globs: &[String], fold_case: bool) -> Option<bool> {
        let named = |n: &String| names_it(globs, n, self.prefix.as_deref(), fold_case);
        if self.names.iter().chain(&self.from).any(named) {
            return Some(true);
        }
        let cut = self
            .names
            .iter()
            .chain(&self.from)
            .any(|n| n.chars().count() >= CHANGED_NAME_MAX);
        (!cut && self.files as usize <= self.names.len()).then_some(false)
    }

    /// "3 files"; "no file" when it changed none.
    pub fn files_words(&self) -> String {
        match self.files {
            0 => "no file".to_string(),
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        }
    }

    /// "3 files, +40 −12"; "no file" when it changed none.
    pub fn counts(&self) -> String {
        match self.files {
            0 => self.files_words(),
            _ => format!("{}, +{} −{}", self.files_words(), self.added, self.removed),
        }
    }
}

/// Where a worker's proposal comes from ([`Board::proposer`]).
pub(super) struct Proposer {
    role: String,
    /// The task the worker holds.
    parent: u64,
    /// That task's priority: the proposal's is never higher.
    priority: u8,
    /// That task's goal, while open: the proposal's unless it names one.
    goal: Option<u64>,
}

/// A role of the team as the board checks a task against it: its id, its
/// kind when it has one (the roles of one kind share the tasks written for
/// the kind), whether it changes nothing (`RoleDef::read_only`) and where it
/// works.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoleRef {
    pub id: String,
    pub kind: Option<String>,
    pub read_only: bool,
    /// It works in a checkout of its own: a worktree, or a copy of the project
    /// on another computer.
    pub own_checkout: bool,
}

impl RoleRef {
    pub fn new(id: &str, kind: Option<&str>) -> Self {
        Self {
            id: id.to_string(),
            kind: kind.map(str::to_string),
            ..Default::default()
        }
    }
}

/// The ids of `roles`, for a refusal that lists them.
pub(super) fn role_names(roles: &[RoleRef]) -> String {
    roles
        .iter()
        .map(|r| r.id.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A task is for one role or for a kind of role: refused when it names
/// both, an unknown role or a kind no role of the team has.
pub(super) fn check_for_whom(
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

/// Whether `task` may be set aside as `patch` asks (`later`, read): one
/// somebody works on, for a reason, that does not wait for an answer.
fn check_later(
    task: &Task,
    patch: &TaskPatch,
    later: Option<Later>,
    user: bool,
) -> Result<(), BoardError> {
    let id = task.id;
    let says = |t: &Option<String>| t.as_deref().is_some_and(|t| !clean(t, NOTE_MAX).is_empty());
    let aside = task.aside().is_some();
    if says(&patch.for_user) && !matches!(later, Some(Later::In(_))) {
        return Err(BoardError::Invalid(
            "forUser says what your user does while the task is set aside: give it with later, \
             the time until you look again."
                .into(),
        ));
    }
    if patch.take_next.is_some() && !matches!(later, Some(Later::In(_))) {
        return Err(BoardError::Invalid(
            "takeNext says whether you take other tasks while this one is set aside: give it with \
             later, the time until you look again."
                .into(),
        ));
    }
    // (An empty one says that it is done.)
    let Some(later) = later else {
        return Ok(());
    };
    if later == Later::Now {
        // (Or its holder looks at it just now, as its time came — or as the
        // lead asked it to, and the user says that what it asked of them is
        // done.)
        let looks = task.look.as_ref().is_some_and(|l| l.by.is_none());
        let told = task.told_user.as_ref().filter(|_| user);
        if let Some(t) = told.filter(|t| patch.told_at.is_some_and(|at| at != t.at)) {
            return Err(BoardError::Conflict(format!(
                "Task {id} asks something else of you by now: «{}». Say so once that is done.",
                t.line
            )));
        }
        return match aside || looks || told.is_some() {
            true => Ok(()),
            false => Err(BoardError::Conflict(format!(
                "Task {id} is not set aside: there is nothing to end."
            ))),
        };
    }
    let moves = patch.status.is_some_and(|s| s != TaskStatus::InProgress);
    if moves || patch.role.is_some() || patch.kind.is_some() {
        return Err(BoardError::Invalid(
            "Set a task aside by itself (later, with a note): its status and its role stay.".into(),
        ));
    }
    if says(&patch.blocked) || patch.need.is_some() || patch.ask_user {
        return Err(BoardError::Invalid(
            "later is for what nobody here can answer; what somebody can, you ask with blocked and \
             need. Give one of them."
                .into(),
        ));
    }
    if !task.status.held() {
        return Err(BoardError::Conflict(format!(
            "Task {id} is {}: only one that somebody works on is set aside.",
            task.status.as_str()
        )));
    }
    // (A question needs no `need` to be one.)
    let need = task.wait.as_ref().is_some_and(|w| w.kind == WaitKind::Need);
    if need || task.blocked.is_some() && !aside {
        return Err(BoardError::Conflict(format!(
            "Task {id} waits for an answer: {}",
            task.blocked.as_deref().unwrap_or("its question is open.")
        )));
    }
    if !says(&patch.note) && !aside {
        return Err(BoardError::Invalid(
            "Say in note what it waits for: you read it again when the time comes.".into(),
        ));
    }
    Ok(())
}

/// Whether a task may go from `from` to `to` through an update: the holder
/// works on it or gives it back (and finishes it through `finish`); the
/// rest is the lead's or the user's (`manages`).
pub(super) fn may_move(from: TaskStatus, to: TaskStatus, manages: bool) -> bool {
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
    /// Or the team it is for, one that works for this one: a goal on that
    /// team's board, and nothing a role of this one takes ([`ForTeam`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<ForTeam>,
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
    /// The files it must deliver, relative to its role's folder: Mother
    /// Claude checks each at its `task_done` ([`Delivered`]), and `done`
    /// needs each one there, not empty and changed by its work.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deliverables: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    /// Its role gets this packet and nothing else: neither its goal's brief
    /// nor what the tasks it builds on found. For a cold reading, whose reader
    /// must not know beforehand what the text is meant to say.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub packet_only: bool,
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
    /// When Mother Claude asked its holder for its result in this round:
    /// the session stopped holding it with nothing to say
    /// ([`Board::ask_result`]). Asked once a round; stopped again, the task
    /// goes to the lead ([`Board::no_result`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result_asked_at: Option<i64>,
    /// It was set aside and is looked at again: what its holder is told of
    /// that, until it says something of the task ([`Look`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// Its role takes others while this one is set aside, as it last said
    /// ([`Wait::take_next`]): so it does the next time too, until it says
    /// otherwise or the task goes to somebody else.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub takes_next: bool,
    /// What its user was last told it waits for them to do elsewhere
    /// ([`Told`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_user: Option<Told>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// A role on another computer finished it: the branch its work became.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteWork>,
    /// Where its work starts and ends in its role's repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work: Option<Work>,
    /// The code its last hand-out started it from, for a role in a worktree
    /// of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<Start>,
    /// Once it is done: whether its work is in the team's code
    /// ([`Merge`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge: Option<Merge>,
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

/// The tasks of a role in a worktree of its own that may be in review while
/// it goes on with another that builds on none of them. One more waits: what
/// a review finds may hold for the next task too.
pub const REVIEWS_AHEAD: usize = 2;

/// Add a line to a history, keeping the newest [`MAX_HISTORY`].
pub(super) fn log_to(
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
    /// The commit that holds what a role on another computer did for this
    /// task as it last finished it: the one it brought back then, or, when
    /// it had changed nothing, where its work stood before. `None`: that is
    /// not here (yet).
    pub fn brought_back(&self) -> Option<&str> {
        let back = self.remote.as_ref().filter(|r| !r.in_place)?;
        let stood = || {
            let last = self.work.as_ref().and_then(|w| w.head.as_deref());
            last.or(self.start.as_ref().map(|s| s.tip.as_str()))
        };
        let commit = match back.nothing {
            true => stood(),
            false => back.tip.as_deref(),
        };
        commit.filter(|c| is_oid(c))
    }

    pub(super) fn log(&mut self, at: i64, by: &str, action: &str, detail: Option<String>) {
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

    /// When whoever plans last said what it is and what it builds on.
    pub fn planned_at(&self) -> i64 {
        let plans = |h: &&HistoryEntry| {
            matches!(
                h.action.as_str(),
                "created" | "edited" | "depends" | "accepted" | "role" | "kind"
            )
        };
        let last = self.history.iter().rev().find(plans);
        last.map_or(self.created_at, |h| h.at)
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
    /// kind, or a team.
    pub fn for_whom(&self) -> Option<String> {
        match (&self.role, &self.kind) {
            (Some(r), _) => Some(r.clone()),
            (None, Some(k)) => Some(format!("any {k}")),
            (None, None) => self.team.as_ref().map(ForTeam::named),
        }
    }

    /// Where its work ended, read in its role's checkout here as it was
    /// finished ([`Board::end_work`]): `head` (`None`: it could not be
    /// read), whether tracked files were left uncommitted there, and
    /// whether that checkout is shared. Where it started stays as it was.
    pub fn end_work_here(&mut self, head: Option<String>, dirty: bool, shared: bool) {
        let w = self.work.get_or_insert_with(Work::default);
        w.head = head.filter(|h| is_oid(h));
        w.dirty = dirty;
        w.shared = shared;
        w.along.clear();
    }

    /// Where its work began ([`Board::began_at`]).
    pub fn began_at(&mut self, base: &str, anyway: bool) {
        let w = self.work.get_or_insert_with(Work::default);
        if is_oid(base) && (anyway || w.base.is_none()) {
            w.base = Some(base.to_string());
        }
    }

    /// Where its work ended, as its role on another computer brought it
    /// back with a `task_done` ([`Board::set_remote`]; `self.remote` is
    /// still the one before it). Its range here runs from where its work
    /// began, as its first result for this task said (a later round goes
    /// on from the same base; one still on its way when the task was done
    /// brought no commit), to the commit it brought back, which holds what
    /// the role left uncommitted too.
    pub fn end_work_from(&mut self, work: &RemoteWork) {
        let Some(tip) = work.tip.clone().filter(|t| is_oid(t)) else {
            return;
        };
        let first = self.remote.as_ref().is_none_or(|r| r.tip.is_none());
        let w = self.work.get_or_insert_with(Work::default);
        if work.in_place {
            // In place nothing came here: it ends where that computer read
            // its folder at the task_done (what it left uncommitted there
            // is not in the commit); it started where that computer read
            // it as the task was handed out (`start_work`).
            w.head = Some(tip);
            w.dirty = work.uncommitted;
            return;
        }
        if first && w.base.is_none() {
            w.base = work.base.clone().filter(|b| is_oid(b));
        }
        w.head = Some(tip);
        w.dirty = false;
        w.shared = false;
    }

    /// The row `task_list` and the board columns show.
    pub fn row(&self) -> TaskRow {
        TaskRow {
            id: self.id,
            title: self.title.clone(),
            role: self.role.clone(),
            kind: self.kind.clone(),
            team: self.team.as_ref().map(|t| t.label.clone()),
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
            unmerged: self.unmerged().is_some(),
            updated_at: self.updated_at,
        }
    }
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
    /// The team it is for (its label).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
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
    /// Done, and its work waits to be merged ([`Task::unmerged`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unmerged: bool,
    pub updated_at: i64,
}

pub(super) fn valid_class(c: &str) -> bool {
    super::super::templates::TASK_CLASSES.contains(&c)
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
    /// Or a team that works for this one, by its label or id; `for_team` is
    /// that team, once it was looked up (`links::resolve`).
    pub team: Option<String>,
    #[serde(skip)]
    pub for_team: Option<ForTeam>,
    pub class: Option<String>,
    pub priority: Option<u8>,
    pub files: Vec<String>,
    /// The files it must deliver, relative to its role's folder.
    pub deliverables: Vec<String>,
    pub constraints: Vec<String>,
    /// Its role gets nothing but this packet ([`Task::packet_only`]).
    pub packet_only: bool,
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

impl TaskDraft {
    /// Refused when a text of it is longer than the board keeps ([`fits`]).
    pub fn fits(&self) -> Result<(), BoardError> {
        fits("The title", &self.title, TITLE_MAX)?;
        fits("The goal", &self.goal, GOAL_MAX)?;
        all_fit(
            "Acceptance criterion",
            &self.acceptance,
            ITEMS_MAX,
            ITEM_MAX,
        )?;
        all_fit("Constraint", &self.constraints, ITEMS_MAX, ITEM_MAX)?;
        all_fit("File", &self.files, FILES_MAX, ITEM_MAX)
    }
}

/// A draft without a class gets one from the scheduler's classifier (its
/// keyword rules, or Claude Haiku when you switched that on), when it finds
/// one: the router then gives the task its class's model (docs/ROUTING.md).
pub async fn classify_draft(state: &crate::state::AppState, draft: &mut TaskDraft) {
    if draft.class.as_deref().is_some_and(|c| !c.trim().is_empty()) {
        return;
    }
    let c = super::super::classify::classify_task(state, &draft.title, &draft.goal).await;
    if c.class == super::super::router::TaskClass::Other {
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
    /// Set aside until then ([`Later`]: `30m`, `2h`, `1d`), for what `note`
    /// says; `now`: no longer.
    pub later: Option<String>,
    /// With `later`: what the user has to do elsewhere for it meanwhile
    /// ([`Wait::for_user`]).
    pub for_user: Option<String>,
    /// With `later`: whether its role takes others meanwhile
    /// ([`Wait::take_next`]); left out, as the last time.
    pub take_next: Option<bool>,
    /// With `later: now`, the user's: when what they did was asked of them, as
    /// their screen has it ([`Told::at`]). Refused once their role asks
    /// something else of them: what they did is not that.
    pub told_at: Option<i64>,
    pub priority: Option<u8>,
    pub role: Option<String>,
    /// For any role of this kind instead of the one it names (nobody holds
    /// it then).
    pub kind: Option<String>,
    pub title: Option<String>,
    pub goal: Option<String>,
    pub acceptance: Option<Vec<String>>,
    pub files: Option<Vec<String>>,
    /// The files it must deliver: the whole list (`[]` for none).
    pub deliverables: Option<Vec<String>>,
    pub constraints: Option<Vec<String>>,
    /// Whether its role gets nothing but its packet ([`Task::packet_only`]).
    pub packet_only: Option<bool>,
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
    /// The lead or the user says a done task's work is merged — as another
    /// commit (a squash, a rebase), which Mother Claude cannot find — or
    /// needs no merge ([`MergeState::Said`]). Only `true` says anything.
    pub merged: Option<bool>,
}

impl TaskPatch {
    /// Refused when a text of it is longer than the board keeps ([`fits`]).
    fn fits(&self) -> Result<(), BoardError> {
        let text = |what: &str, s: &Option<String>, max: usize| match s {
            Some(s) => fits(what, s, max),
            None => Ok(()),
        };
        text("The title", &self.title, TITLE_MAX)?;
        text("The goal", &self.goal, GOAL_MAX)?;
        text("The note", &self.note, NOTE_MAX)?;
        text("What it is blocked on (blocked)", &self.blocked, NOTE_MAX)?;
        text("What your user does (forUser)", &self.for_user, ITEM_MAX)?;
        let list = |one: &str, items: &Option<Vec<String>>, most: usize| match items {
            Some(items) => all_fit(one, items, most, ITEM_MAX),
            None => Ok(()),
        };
        list("Acceptance criterion", &self.acceptance, ITEMS_MAX)?;
        list("Constraint", &self.constraints, ITEMS_MAX)?;
        list("File", &self.files, FILES_MAX)
    }

    /// It clears the task's blocked text (`blocked: ""`): from the lead or
    /// the user, a worker's proposal accepted.
    pub fn unblocks(&self) -> bool {
        self.blocked
            .as_deref()
            .is_some_and(|b| clean(b, NOTE_MAX).is_empty())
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
    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub(super) fn get_mut(&mut self, id: u64) -> Result<&mut Task, BoardError> {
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
    /// None while its last one is checked, or it keeps one set aside. (The
    /// launcher's own choice, `next_task`, also knows what each role has in
    /// review.)
    #[cfg(test)]
    pub fn next_for(&self, role: &RoleRef) -> Option<&Task> {
        if self
            .gating(&role.id)
            .or(self.aside_of(&role.id).map(|t| t.id))
            .is_some()
        {
            return None;
        }
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Todo && t.is_for(role))
            .filter(|t| !t.waits() && may_take(&self.tasks, t, role))
            .min_by_key(|t| (t.priority, t.id))
    }

    /// The task a session holds (claimed or in progress) and is at, if any
    /// ([`held_of`]).
    pub fn held_by(&self, session: &str) -> Option<&Task> {
        held_of(&self.tasks, session)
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
        check_team_draft(&draft, proposer.is_some())?;
        // (A routine's is checked as it is saved; one saved before that was so
        // is filed as it stands.)
        let filed = *actor == Actor::System;
        if !filed {
            draft.fits()?;
        }
        let most = |max: usize| if filed { usize::MAX } else { max };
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
                    super::super::templates::TASK_CLASSES.join(", ")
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
        let deliverables = deliverables_of(&draft.deliverables)?;
        let id = self.next_id.max(1);
        let depends_on = self.check_depends(id, &draft.depends_on)?;
        self.next_id = id + 1;
        let by = actor.label();
        let mut task = Task {
            id,
            title,
            goal: clean(&draft.goal, most(GOAL_MAX)),
            acceptance: clean_list(&draft.acceptance, most(ITEMS_MAX), most(ITEM_MAX)),
            role: role.map(str::to_string),
            kind: kind.map(str::to_string),
            team: draft.for_team,
            class: draft.class,
            goal_id,
            depends_on,
            parent,
            proposed_by: proposer.as_ref().map(|p| p.role.clone()),
            priority,
            status: TaskStatus::Todo,
            files: clean_list(&draft.files, FILES_MAX, ITEM_MAX),
            deliverables,
            constraints: clean_list(&draft.constraints, most(ITEMS_MAX), most(ITEM_MAX)),
            packet_only: draft.packet_only,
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
    pub(super) fn proposer(
        &self,
        session: &str,
        role: &str,
        draft: &TaskDraft,
    ) -> Result<Proposer, BoardError> {
        let mut held: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(session))
            .collect();
        // Of several, the one it is at: not what it set aside meanwhile.
        if draft.parent.is_none() && held.iter().any(|t| t.aside().is_none()) {
            held.retain(|t| t.aside().is_none());
        }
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
        if draft.packet_only {
            return Err(BoardError::Invalid(
                "Only the lead or the user has a task handed out alone (packetOnly): say in the \
                 proposal that its role should come to it cold."
                    .into(),
            ));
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
        let me = roles.iter().find(|r| r.id == role).cloned();
        let me = me.unwrap_or_else(|| RoleRef::new(&role, None));
        let own_work = self.get(id).is_some_and(|t| !may_take(&self.tasks, t, &me));
        if let Some(t) = self.aside_of(&role).filter(|t| t.id != id) {
            let until = t
                .aside()
                .and_then(|w| w.until)
                .map_or_else(String::new, clock);
            return Err(BoardError::Conflict(format!(
                "You keep task {0} set aside until {until}, and work on one task at a time. Look \
                 at it now (task_update {{\"id\": {0}, \"later\": \"now\"}}), or give it back \
                 first (status todo, with a note).",
                t.id
            )));
        }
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
        if let Some(t) = &task.team {
            return Err(BoardError::Denied(format!(
                "Task {id} is for {}, not for a role of this team.",
                t.named()
            )));
        }
        match (&task.role, &task.kind) {
            (Some(r), _) if *r != role => {
                return Err(BoardError::Denied(format!(
                    "Task {id} is for the {r} role, not {role}."
                )));
            }
            (None, Some(k)) if me.kind.as_ref() != Some(k) => {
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
                "Task {w} of your role is in review: you take no new task yourself until its \
                 verdict (your next commits would land in its diff), only a review. Mother Claude \
                 hands you work that builds on none of it."
            )));
        }
        if task.wants_fresh() {
            return Err(BoardError::Conflict(format!(
                "Task {id} was sent back {}: a new session of its role takes it over. Mother \
                 Claude starts it.",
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
        task.result_asked_at = None;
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
            .is_some_and(|t| !may_take(&self.tasks, t, role));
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
        task.result_asked_at = None;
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
        task.end_work_from(&work);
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

    /// Task `id` begins for `session`, which holds it, as Mother Claude read
    /// it (`begin`): where its work starts ([`Self::start_work`]: its first
    /// round's), and the code its role brings its worktree to. The task as
    /// it is now, `None` when that session does not hold it.
    pub fn begin(&mut self, id: u64, session: &str, begin: Begin, now: i64) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        if !task.status.held() || task.claimed_by.as_deref() != Some(session) {
            return None;
        }
        let mut start = begin.start;
        let mut goes_on = start.is_none();
        if let (Some(new), Some(old)) = (&mut start, &task.start) {
            // It goes on where it was: its work began at the first of them,
            // on what stayed there then, beside what was apart then.
            goes_on = new.tip == old.tip && new.commands.is_empty() && !new.busy;
            if goes_on {
                new.from.clone_from(&old.from);
                new.stays.clone_from(&old.stays);
                for (new, old) in [(&mut new.apart, &old.apart), (&mut new.under, &old.under)] {
                    let more: Vec<Apart> =
                        old.iter().filter(|a| !new.contains(a)).cloned().collect();
                    new.extend(more);
                }
            }
        }
        // Never finished, and begun anew: so does what it changes.
        if !goes_on && task.work.as_ref().is_some_and(|w| w.head.is_none()) {
            task.work = None;
        }
        if let Some(s) = start.as_ref().filter(|s| !s.commands.is_empty()) {
            let kept = s
                .commands
                .iter()
                .find_map(|c| crate::machines::code::verb_of(c)?.strip_prefix("branch "))
                .map(|b| format!("; its role's worktree held other work, which is kept on {b}"))
                .unwrap_or_default();
            let line = format!("from {}{kept}", short_commit(&s.tip));
            task.log(now, SYSTEM, "start", Some(line));
        }
        task.start = start;
        self.start_work(id, session, begin.base, begin.shared);
        self.get(id).cloned()
    }

    /// Where the work of task `id` began, once its role's merge told: kept
    /// when nothing said so before — or, `anyway`, in its place (work that
    /// never took in the code it was to start from).
    pub fn began_at(&mut self, id: u64, base: &str, anyway: bool) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        task.began_at(base, anyway);
        Some(task.clone())
    }

    /// What is left for the role of task `id` to run before its work holds
    /// the code it starts from (`[]`: it holds it).
    pub fn still_to_run(&mut self, id: u64, commands: Vec<String>) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        task.start.as_mut()?.commands = commands;
        Some(task.clone())
    }

    /// The role of task `id` is to move its own commits off other work, with
    /// `commands`, given for its worktree at `at`.
    pub fn moves_off(&mut self, id: u64, at: &str, commands: Vec<String>) -> Option<Task> {
        let start = self.get_mut(id).ok()?.start.as_mut()?;
        start.at = (start.from != at).then(|| at.to_string());
        self.still_to_run(id, commands)
    }

    /// The other work the finished work of task `id` holds ([`Work::along`]).
    pub fn keep_along(&mut self, id: u64, along: Vec<Apart>) -> Option<Task> {
        let task = self.get_mut(id).ok()?;
        task.work.as_mut()?.along = along;
        Some(task.clone())
    }

    /// Where the finished work of `role` ended that may not be in the
    /// team's code yet: waiting for the lead's look, or done and not known to
    /// be merged. Its worktree goes on holding it. Work at a review stage is
    /// no part of what the role does next: each is a line of its own, so that
    /// a merge of the one never brings the other ([`REVIEWS_AHEAD`]).
    pub fn standing(&self, role: &str) -> Vec<String> {
        self.tasks
            .iter()
            .filter(|t| t.role.as_deref() == Some(role) && !t.is_review())
            .filter(|t| match t.status {
                TaskStatus::Review => t.stage().is_none(),
                TaskStatus::Done => t
                    .merge
                    .as_ref()
                    .is_none_or(|m| m.state == MergeState::Waiting),
                _ => false,
            })
            .filter_map(|t| t.work.as_ref().and_then(|w| w.head.clone()))
            .collect()
    }

    /// The work of every task but `id` that ended somewhere, as the lines of
    /// `role`'s tasks go by it ([`Other`]) — but one that changed nothing.
    pub fn others(&self, role: &str, id: u64) -> Vec<Other> {
        let other = |t: &Task| {
            let w = t.work.as_ref()?;
            let commit = w.head.clone().filter(|h| w.base.as_ref() != Some(h))?;
            Some(Other {
                task: t.id,
                commit,
                mine: t.role.as_deref() == Some(role),
                state: match t.status {
                    TaskStatus::Done => OtherState::Accepted,
                    TaskStatus::Review if t.stage().is_none() => OtherState::Waiting,
                    s if s.ended() => OtherState::Dropped,
                    _ => OtherState::Open,
                },
            })
        };
        self.tasks
            .iter()
            .filter(|t| t.id != id && !t.is_review())
            .filter_map(other)
            .collect()
    }

    /// Whether `role` was handed no other task since task `id` was last
    /// handed to it: its worktree is as that task left it.
    pub fn last_of_role(&self, id: u64, role: &str) -> bool {
        self.get(id).is_some_and(|t| t.round_started_at.is_some()) && self.shown_by(id, role)
    }

    /// Whether `role`'s checkout shows the work of task `id`, and none of
    /// another it was handed since.
    pub fn shown_by(&self, id: u64, role: &str) -> bool {
        let last = self.get(id).and_then(|t| t.round_started_at);
        self.tasks
            .iter()
            .filter(|t| t.id != id && t.role.as_deref() == Some(role))
            .all(|t| t.round_started_at <= last)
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
        task.end_work_here(head, dirty, shared);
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
        // (What Mother Claude says itself is cut where it must be.)
        if !matches!(actor, Actor::System | Actor::Led(_)) {
            patch.fits()?;
        }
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
        // goals its goal comes after or the tasks it depends on being done,
        // or a change to any of them) — but for a proposal's, which the
        // unblock accepts.
        let wait_refused = self.get(id).and_then(|t| {
            let w = t.wait.as_ref().filter(|w| {
                matches!(
                    w.kind,
                    WaitKind::Goal
                        | WaitKind::After
                        | WaitKind::Deps
                        | WaitKind::Merge
                        | WaitKind::Team
                )
            })?;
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
            let after = facts.wanted_for(status, false, goal, deps, t.team.as_ref())?;
            Some(BoardError::Conflict(still_waits(id, &after)))
        });
        let bound = match patch.later {
            Some(_) => self.may_take_next(id, roles).err(),
            None => None,
        };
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
        // A task for a team is that team's until it hands its work over.
        if let Some(t) = &task.team {
            if patch.role.is_some() || patch.kind.is_some() || patch.model.is_some() {
                return Err(BoardError::Denied(format!(
                    "Task {id} is for {}: cancel it, and write another for a role.",
                    t.named()
                )));
            }
            let ends = matches!(patch.status, Some(TaskStatus::Done | TaskStatus::Failed));
            if ends && task.status == TaskStatus::Todo {
                return Err(BoardError::Conflict(format!(
                    "Task {id} is with {}: it ends once that team has handed its work over, or \
                     when you cancel it.",
                    t.named()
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
            || patch.deliverables.is_some()
            || patch.constraints.is_some()
            || patch.packet_only.is_some()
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
        let deliverables = patch
            .deliverables
            .as_deref()
            .map(deliverables_of)
            .transpose()?;
        // What it needs to go on: said by its holder or the lead, with its
        // question (blocked); passing a question on to the user is the
        // lead's.
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let asks = |b: &str| !clean(b, NOTE_MAX).is_empty();
        let later = patch
            .later
            .as_deref()
            .map(Later::read)
            .transpose()
            .map_err(BoardError::Invalid)?;
        if later.is_some() || patch.for_user.is_some() || patch.take_next.is_some() {
            check_later(task, &patch, later, matches!(actor, Actor::User(_)))?;
        }
        // (As it was said before, it holds only where it may.)
        let takes_next = patch
            .take_next
            .unwrap_or(task.takes_next && bound.is_none());
        if let Some(e) = bound.filter(|_| takes_next) {
            return Err(e);
        }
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
        if let Some(says) = patch.merged {
            if !manages {
                return Err(BoardError::Denied(
                    "Only the lead or the user says that a task's work is merged (merged).".into(),
                ));
            }
            if !says {
                return Err(BoardError::Invalid(
                    "merged takes true, once a task's work is merged as another commit or needs \
                     no merge; Mother Claude finds every other merge itself."
                        .into(),
                ));
            }
            if to.unwrap_or(from) != TaskStatus::Done {
                return Err(BoardError::Conflict(format!(
                    "Task {id} is not done yet: accept its work first, then merge it."
                )));
            }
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
        // that role's session as any task does. One that was set aside is
        // looked at by whoever gets it next.
        if reassigned.is_some() || to_kind.is_some() {
            if let Some(s) = task.review.as_mut() {
                s.fresh = false;
            }
            task.takes_next = false;
        }
        if reassigned.is_some() || to_kind.is_some() || to == Some(TaskStatus::Todo) {
            task.looks_again(Some(&by), now);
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
        if let Some(d) = deliverables {
            task.deliverables = d;
            edited = true;
        }
        if let Some(alone) = patch.packet_only.filter(|p| *p != task.packet_only) {
            task.packet_only = alone;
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
                    // (Unblocked by hand, it is looked at again.)
                    if task.looks_again(Some(&by), now) {
                        kinds.push(ChangeKind::LooksAgain);
                    }
                }
            } else {
                // A question takes the place of a time it was set aside to.
                if task.aside().is_some() {
                    task.wait = None;
                }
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
        // What the user does elsewhere for it is done, or was: its holder says
        // so, or they do.
        let line = patch.for_user.as_deref().map(|t| clean(t, ITEM_MAX));
        let by_user = matches!(actor, Actor::User(_)) && later == Some(Later::Now);
        let mut did = None;
        if line.as_deref() == Some("") || by_user {
            did = task.told_user.take().filter(|_| by_user);
            if let Some(w) = task.wait.as_mut() {
                w.for_user = None;
            }
        }
        let looked = task.look.clone();
        // What its holder says of it is no answer to an earlier look.
        if holder {
            task.look = None;
        }
        match later {
            Some(Later::In(ms)) => {
                let until = now + ms;
                // What it waits for stays as it was said, until another is:
                // the note, and what its user does for it.
                let kept = task.aside().and_then(|w| w.note.clone());
                let kept = kept.or(looked.map(|l| l.note));
                let note = patch.note.as_deref().map(|t| clean(t, NOTE_MAX));
                let note = note.filter(|t| !t.is_empty()).or(kept).unwrap_or_default();
                let line = line.filter(|l| !l.is_empty());
                let told = task.told_user.as_ref().map(|t| &t.line);
                if let Some(line) = line.filter(|l| told != Some(l)) {
                    task.told_user = Some(Told { line, at: now });
                    kinds.push(ChangeKind::ForUser);
                }
                let for_user = task.told_user.as_ref().map(|t| t.line.clone());
                let mut wait = Wait::later(until, note, for_user);
                wait.take_next = takes_next;
                task.takes_next = patch.take_next.unwrap_or(task.takes_next);
                task.blocked = Some(wait.text());
                task.log_aside(now, &by, wait.text());
                task.wait = Some(wait);
                task.look = None;
                kinds.push(ChangeKind::Aside);
            }
            Some(Later::Now) => {
                task.look = looked;
                if task.asked_again(&by, now) {
                    kinds.push(ChangeKind::LooksAgain);
                }
                if let (Some(l), Some(told)) = (task.look.as_mut(), did) {
                    l.user_did = Some(told.line);
                }
                // (Who says so itself knows it.)
                if holder {
                    task.look = None;
                }
            }
            None => {}
        }
        // (What it is set aside for is said with its time.)
        let note = patch
            .note
            .as_deref()
            .filter(|_| !matches!(later, Some(Later::In(_))));
        if let Some(n) = note {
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
                    if from.ended() {
                        (task.look, task.told_user) = (None, None);
                    }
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
        if patch.merged.is_some() && task.say_merged(&by, now) {
            kinds.push(ChangeKind::Merge);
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
        self.finish_as(id, report, outcome, false, rule, actor, now)
    }

    /// [`Self::finish_with`], and with `strict` — its finisher's
    /// conversation was told so (`charter::ACCEPTANCE_REV`) — `done` on a
    /// task with acceptance criteria needs each one answered as passed:
    /// otherwise the refusal says which did not and what the honest
    /// outcome is. The answers' shape is checked either way.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_as(
        &mut self,
        id: u64,
        report: TaskReport,
        outcome: Outcome,
        strict: bool,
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
        // Another team's work, handed over ([`Self::handed_over`]).
        let team = matches!(actor, Actor::Led(_)) && task.team.is_some();
        if let Some(t) = task.team.as_ref().filter(|_| !team) {
            return Err(BoardError::Denied(format!(
                "Task {id} is with {}: it ends once that team hands its work over.",
                t.named()
            )));
        }
        if !holder && !lead && !team {
            return Err(BoardError::Denied(format!(
                "Task {id} is held by another session (or nobody): claim it first."
            )));
        }
        if !(task.status.held() || ((lead || team) && task.status == TaskStatus::Todo)) {
            return Err(BoardError::Conflict(format!(
                "Task {id} is {}: there is nothing to finish.",
                task.status.as_str()
            )));
        }
        if !team {
            fits("The summary", &report.summary, SUMMARY_MAX)?;
            all_fit("Concern", &report.concerns, MAX_CONCERNS, ITEM_MAX)?;
            fits(
                "The branch",
                report.branch.as_deref().unwrap_or_default(),
                BRANCH_MAX,
            )?;
        }
        // (Another team's work: its report as it was given there, and what
        // Mother Claude says with it.)
        let most = |max: usize| if team { usize::MAX } else { max };
        let summary = clean(&report.summary, most(SUMMARY_MAX));
        if summary.is_empty() {
            return Err(BoardError::Invalid(
                "Say what was done (or why it failed) in the summary.".into(),
            ));
        }
        let concerns = clean_list(&report.concerns, most(MAX_CONCERNS), most(ITEM_MAX));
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
        let acceptance = answers_of(task, &report.acceptance)?;
        if strict && outcome == Outcome::Done {
            let unmet = unmet(task.acceptance.len(), &acceptance);
            if !unmet.is_empty() {
                return Err(BoardError::Invalid(format!(
                    "Not every acceptance criterion of task {id} passed: {}. Outcome \"done\" \
                     needs each one answered as passed, by its number (acceptance: \
                     [{{\"item\": 1, \"status\": \"passed\", \"note\": \"what showed it\"}}, \
                     …]). When one did not pass, the honest outcome is \"doneWithConcerns\", \
                     with your concerns, or \"failed\".",
                    unmet.join("; ")
                )));
            }
        }
        // Mother Claude's own check of the files it names to deliver.
        let delivered = delivered_for(task, &report.delivered);
        if outcome == Outcome::Done {
            let missing = undelivered(&delivered);
            if !missing.is_empty() {
                return Err(BoardError::Invalid(format!(
                    "Not every file task {id} names to deliver is there in its work: {}. Outcome \
                     \"done\" needs each one there, not empty and changed by this task (in its \
                     role's folder; in a worktree of its own, committed). When one cannot be, \
                     the honest outcome is \"doneWithConcerns\", with your concerns, or \
                     \"failed\".",
                    missing.join("; ")
                )));
            }
        }
        let mut evidence: Vec<Evidence> = report
            .evidence
            .iter()
            .filter_map(Evidence::cleaned)
            .collect();
        if evidence.len() > MAX_EVIDENCE {
            evidence.drain(..evidence.len() - MAX_EVIDENCE);
        }
        // The stages that take it, by what Mother Claude read it changed:
        // none for the lead's own task.
        let stages = rule.stages_with(task, report.changed.as_ref());
        let to = match outcome {
            Outcome::Failed => TaskStatus::Failed,
            // A worker's task goes through the stages, also when the lead
            // finishes it.
            _ if !stages.is_empty() => TaskStatus::Review,
            // A worker's concerns are reviewed, whether or not the team
            // reviews.
            Outcome::DoneWithConcerns if !lead => TaskStatus::Review,
            Outcome::Done if rule.reviews && !rule.quick && !lead => TaskStatus::Review,
            Outcome::Done | Outcome::DoneWithConcerns => TaskStatus::Done,
        };
        // Mother Claude's gate and checks come first: their pass leads on
        // to where the task was going (`then_done`). None that apply to
        // the task: nothing runs.
        let gate = match outcome {
            Outcome::Failed => None,
            _ => rule
                .gates(task)
                .map(|g| g.steps_for(task, report.changed.as_ref()))
                .filter(|steps| !steps.is_empty()),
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
                .map(|b| clean(&b, BRANCH_MAX))
                .filter(|b| !b.is_empty()),
            changed_files: clean_list(&report.changed_files, FILES_MAX, ITEM_MAX),
            // Its own claim, unless Mother Claude's run decides.
            gate_passed: report.gate_passed.filter(|_| gate.is_none()),
            concerns,
            evidence,
            acceptance,
            // Mother Claude's read, never the finisher's.
            changed: report.changed,
            delivered,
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
        task.look = None;
        task.told_user = None;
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
        } else if stages.is_empty() {
            // No stage takes it (any more): what one said before is over, so
            // its checks count their own rounds and the lead looks at its
            // concerns.
            task.review = None;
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
        if let Some(steps) = gate {
            let g = GateRun::queued(task.gate.as_ref(), steps, then_done, now);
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

    /// Tasks a session held go back to `todo` (its process ended without
    /// finishing them, or its role was taken away).
    pub fn release(&mut self, session: &str, why: &str, now: i64) -> Vec<Change> {
        self.release_these(session, |_| true, why, now)
    }

    /// [`Self::release`] of task `id` alone, which could not be handed to
    /// `session`: what else that holds stays its own.
    pub fn release_one(&mut self, id: u64, session: &str, why: &str, now: i64) -> Vec<Change> {
        self.release_these(session, |t| t.id == id, why, now)
    }

    fn release_these(
        &mut self,
        session: &str,
        which: impl Fn(&Task) -> bool,
        why: &str,
        now: i64,
    ) -> Vec<Change> {
        let its = |t: &Task| t.held_by(session) && which(t);
        let facts = self.wait_facts();
        let mut out = Vec::new();
        for task in self.tasks.iter_mut().filter(|t| its(t)) {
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

    /// The task `session` holds, as one Mother Claude may ask it about: held
    /// by it, and waiting for nothing.
    fn held_quiet(&mut self, id: u64, session: &str) -> Result<&mut Task, BoardError> {
        let task = self.get_mut(id)?;
        if !task.status.held() || task.claimed_by.as_deref() != Some(session) {
            return Err(BoardError::Conflict(format!(
                "Task {id} is no longer held by session {}.",
                short_id(session)
            )));
        }
        if task.waits() {
            return Err(BoardError::Conflict(format!("Task {id} waits.")));
        }
        Ok(task)
    }

    /// Mother Claude asked the session that holds task `id` for its result:
    /// it stopped between turns holding it, with nothing to say
    /// (docs/TEAMS.md "A role that stops without a result"). Once a round:
    /// refused while `session` does not hold it, while it waits, and once it
    /// was asked.
    pub fn ask_result(&mut self, id: u64, session: &str, now: i64) -> Result<Change, BoardError> {
        let task = self.held_quiet(id, session)?;
        if task.result_asked_at.is_some() {
            return Err(BoardError::Conflict(format!(
                "Task {id}'s result was asked for already."
            )));
        }
        task.result_asked_at = Some(now);
        task.log(now, SYSTEM, "result asked", Some(short_id(session)));
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::ResultAsked],
            actor: Actor::System,
            before: task.status,
            held_by: None,
        })
    }

    /// The session that holds task `id` stopped again without a result once
    /// Mother Claude had asked for it ([`Board::ask_result`]): the task
    /// waits for a decision of the lead's ([`WaitKind::Need`]), who answers
    /// it, hands it to another role or passes it to the user. Refused while
    /// `session` does not hold it, while it waits, and before it was asked.
    pub fn no_result(&mut self, id: u64, session: &str, now: i64) -> Result<Change, BoardError> {
        let task = self.held_quiet(id, session)?;
        if task.result_asked_at.is_none() {
            return Err(BoardError::Conflict(format!(
                "Task {id}'s result was not asked for yet."
            )));
        }
        let what = if task.is_review() {
            "a verdict"
        } else {
            "a result"
        };
        let why = format!(
            "Its role's session stopped twice without {what}, or saying what it needs: Mother \
             Claude asked for it once in between."
        );
        task.log(now, SYSTEM, "blocked", Some(why.clone()));
        task.log(now, SYSTEM, "needs", Some("decision".into()));
        task.blocked = Some(why);
        task.wait = Some(Wait::need(Some("decision"), false));
        Ok(Change {
            task: task.clone(),
            kinds: vec![ChangeKind::Blocked, ChangeKind::Needs, ChangeKind::NoResult],
            actor: Actor::System,
            before: task.status,
            held_by: None,
        })
    }

    /// Keep the board bounded: drop the oldest ended tasks beyond
    /// [`MAX_TASKS`].
    pub(super) fn prune(&mut self) {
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
