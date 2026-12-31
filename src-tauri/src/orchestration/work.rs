//! Where a task's work starts and ends, and what it changed (docs/TEAMS.md
//! "A task's diff"): the commit its role's checkout is at when the task is
//! first handed out, the one it is at when the task is done, and the diff
//! between them — read by Mother Claude with git (`machines::code`:
//! `head_of`, `head_state`, `range_diff`), never from a ref, an id or an
//! option a session wrote.
//!
//! A role on this computer is read in its checkout here: its worktree when
//! it has one (before Claude Code made it, the folder's HEAD, which Claude
//! Code makes it from), else its folder, which other roles may share. One in
//! a worktree starts each task from the team's newest code (*Where a task's
//! code comes from*): the commands that bring its worktree there are read
//! here ([`begin_of`]) and run by the role. A role
//! on another computer at the lead's code is read in the project here,
//! between the commits its results brought back (`Board::set_remote`). A
//! role that works in place in a folder of another computer is read there,
//! in the same way, by that computer (`machines::work::roles::host`), and
//! the lead's board keeps both commits as for every other role.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use super::board::{
    is_one_of, names_it, Begin, BoardError, Changed, Delivered, Round, Task, TaskStatus, Work,
    CHANGED_NAMES, CHANGED_OUTSIDE,
};
use super::guard::Parts;
use super::lines::{self, CameIn, Place};
use super::teams::Team;
use super::templates::RoleDef;
use crate::machines::code::{
    self, CodeError, DiffRequest, GitRunner, HeadState, Left, Want, MAX_ASKED, MAX_BUDGET,
};
use crate::state::AppState;

/// A role's checkout on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    /// Where to read it.
    pub path: PathBuf,
    /// It is the role's own worktree.
    pub own: bool,
    /// The role works in a worktree of its own: this one, or one Claude
    /// Code makes from this folder's HEAD when its session starts.
    pub worktree: bool,
}

/// Where `role` works on this computer; `None` when it works on another
/// one, or has no folder in the team.
pub fn checkout_of(team: &Team, role: &RoleDef) -> Option<Checkout> {
    if team.runs_elsewhere(role) {
        return None;
    }
    let folder = PathBuf::from(team.folder_of(role)?.path);
    let worktree = PathBuf::from(team.base_of(role));
    if role.worktree && worktree.is_dir() {
        return Some(Checkout {
            path: worktree,
            own: true,
            worktree: true,
        });
    }
    Some(Checkout {
        path: folder,
        own: false,
        worktree: role.worktree,
    })
}

/// Whether `role` goes on with a task that builds on none of its work in
/// review instead of waiting for the verdict (docs/TEAMS.md "Review
/// stages"): in a worktree of its own here, whose code Mother Claude sets for
/// each task, so every task is a line of its own — and only once the lead's
/// conversation heard that a task names all it builds on, also the role's own
/// earlier ones. Since when (epoch ms, `RoleSlot::ahead_since`): a task
/// written before that may count on the order alone.
pub fn goes_on(team: &Team, role: &RoleDef) -> Option<i64> {
    let worker = !role.lead && !role.read_only && !role.is_chatgpt();
    if !worker || !team.merges() || team.slot(&role.id).foreign {
        return None;
    }
    checkout_of(team, role).filter(|c| c.worktree)?;
    team.slot(&team.lead()?.id).ahead_since
}

/// Where a task's work starts for `role`: the commit its checkout is at
/// now, and whether that checkout is shared with other roles — read on
/// the computer it is on for a role that works in place on another one.
/// `None`: nothing to read (a role on another computer at the lead's code,
/// whose results say; no repository, no commit yet, that computer could not
/// say, or git failed, which is logged).
///
/// For a role that shares its folder here it is what stands there, committed
/// or not ([`kept`]): what it finished before is none of this task's.
pub async fn start_of(state: &AppState, team: &Team, role: &RoleDef) -> Option<(String, bool)> {
    if team.in_place_on(role).is_some() {
        return crate::machines::work::roles::lead::head_there(state, team, &role.id)
            .await
            .map(|head| (head, !role.worktree));
    }
    let c = checkout_of(team, role)?;
    if shares(&c, role) {
        // (Nobody can say: from HEAD, which shows more, never less.)
        if let Some(Left::Commit(commit)) = kept(state, team, role, START_WAIT).await {
            return Some((commit, true));
        }
    }
    let git = state.machines.moves.git();
    let path = c.path.clone();
    let head = tokio::task::spawn_blocking(move || code::head_of(&git, &path))
        .await
        .ok()?;
    match head {
        Ok(h) => h.map(|h| (h, !c.worktree)),
        Err(CodeError::NotARepository(_)) => None,
        Err(e) => {
            tracing::warn!(role = %role.id, error = %e, "where a task's work starts could not be read");
            None
        }
    }
}

/// The files of a folder others share that are a role's: what it may change
/// there, by its paths and by what its team owns.
#[derive(Debug, Clone)]
struct Its {
    paths: Vec<String>,
    owns: Vec<String>,
    /// It changes nothing.
    none: bool,
    /// Where its folder is below the repository's top ([`prefix_in`]).
    below: Option<String>,
}

impl Its {
    fn of(team: &Team, role: &RoleDef) -> Self {
        Self {
            paths: role.paths.clone(),
            owns: team.owned_by(role).to_vec(),
            none: role.read_only,
            below: None,
        }
    }

    /// Whether every file there is.
    fn all(&self) -> bool {
        !self.none && self.paths.is_empty() && self.owns.is_empty()
    }

    /// Whether `file` is, by its path from the folder.
    fn has(&self, file: &str) -> bool {
        let at: Vec<String> = file.split('/').map(str::to_string).collect();
        let names = |g: &String| super::guard::glob_matches(g, &at, cfg!(windows));
        let any = |globs: &[String]| globs.is_empty() || globs.iter().any(names);
        !self.none && any(&self.paths) && any(&self.owns)
    }

    /// [`Self::has`], by its path from the repository's top.
    fn has_from_top(&self, file: &str) -> bool {
        let rel = match self.below.as_deref() {
            None => Some(file),
            Some(b) => file.strip_prefix(b).and_then(|f| f.strip_prefix('/')),
        };
        rel.is_some_and(|f| self.has(f))
    }
}

/// Of the range of a task whose role shares its folder (`work`), the files that
/// are the role's: what others committed there meanwhile is none of the
/// task's. `None`: the whole range is — its checkout is its own, or it may
/// change everything there.
async fn its_part(state: &AppState, team: &Team, role: &RoleDef, work: &Work) -> Option<Its> {
    let its = Its::of(team, role);
    if !work.shared || its.all() {
        return None;
    }
    let below = prefix_in(state, Path::new(&team.project_of(&role.id))).await;
    Some(Its { below, ..its })
}

/// Whether `role`, which works in `c`, leaves what it changes in a folder others
/// work in too, for Mother Claude to read there ([`kept`]): in a worktree of its
/// own it commits.
fn shares(c: &Checkout, role: &RoleDef) -> bool {
    !c.worktree && !role.read_only
}

/// The other roles that leave what they change in the folder `role` works in.
fn beside<'a>(team: &'a Team, role: &RoleDef) -> Vec<&'a RoleDef> {
    let Some(at) = checkout_of(team, role) else {
        return Vec::new();
    };
    let there = |r: &&RoleDef| {
        let c = checkout_of(team, r).filter(|c| shares(c, r));
        r.id != role.id && c.is_some_and(|c| c.path == at.path)
    };
    team.template.roles.iter().filter(there).collect()
}

/// How long reading what a role left may take as its task starts, where the
/// loop that hands out every team's tasks waits for it…
const START_WAIT: Duration = Duration::from_secs(10);
/// … and as it ends, or as somebody asks for its diff.
const END_WAIT: Duration = Duration::from_secs(60);

/// What `role` left uncommitted in a folder it shares here ([`shares`]), as it
/// stands there: Mother Claude keeps it as a commit of its own
/// ([`code::keep_work`]), which a review reads as any other role's — ChatGPT
/// cannot commit, and a role beside others leaves that to the lead. `None`:
/// nobody can say (more files than are kept, git failed or took longer than
/// `wait`), which is logged and never the same as nothing.
async fn kept(state: &AppState, team: &Team, role: &RoleDef, wait: Duration) -> Option<Left> {
    use crate::extension::upload::secret_file;
    let folder = checkout_of(team, role)?.path;
    let git = state.machines.moves.git();
    let (of, id, its) = (team.id.clone(), role.id.clone(), Its::of(team, role));
    let read = tokio::task::spawn_blocking(move || {
        let wants = |file: &str| match its.has(file) {
            false => Want::No,
            true if file.split('/').any(secret_file) => Want::Named,
            true => Want::Whole,
        };
        code::keep_work(&git, &folder, &of, &id, &wants)
    });
    let why = match tokio::time::timeout(wait, read).await {
        Ok(Ok(Ok(Left::TooMany))) => "too many files are changed there".to_string(),
        Ok(Ok(Ok(kept))) => return Some(kept),
        Ok(Ok(Err(CodeError::NotARepository(_)))) => return Some(Left::Nothing),
        Ok(Ok(Err(e))) => e.to_string(),
        Ok(Err(e)) => e.to_string(),
        Err(_) => format!("it took longer than {} s", wait.as_secs()),
    };
    tracing::warn!(role = %role.id, %why, "what a role left in its folder could not be kept");
    None
}

/// `team` is gone, and what was kept of its roles' work with it ([`kept`]):
/// of every role, as one that is Claude's now may have been ChatGPT's.
pub async fn forget_team(state: &AppState, team: &Team) {
    let roles = team.template.roles.iter();
    let folders: std::collections::BTreeSet<PathBuf> = roles
        .filter_map(|r| checkout_of(team, r))
        .map(|c| c.path)
        .collect();
    let (git, id) = (state.machines.moves.git(), team.id.clone());
    let gone = tokio::task::spawn_blocking(move || {
        for folder in folders {
            match code::drop_kept_work(&git, &folder, &id) {
                Ok(_) | Err(CodeError::NotARepository(_)) => {}
                Err(e) => tracing::debug!(error = %e, "what a team's roles left was not dropped"),
            }
        }
    });
    let _ = gone.await;
}

/// Where `task`'s work starts as it is handed to `role`, and the code its
/// role brings its worktree to first (docs/TEAMS.md "Where a task's code
/// comes from"), read before anybody is told of it:
///
/// * a role in a worktree of its own here: the team's newest code, under
///   its own finished work that is not merged yet; a task that goes on —
///   sent back, or given back and taken again — its own work so far; a
///   review, the commit it is of;
/// * every other role: where its checkout is ([`start_of`]), and nothing to
///   bring. So is a worktree in a team that merges nothing, and one of a
///   session started elsewhere, which may work anywhere.
///
/// `None`: nothing to read (a review that brings nothing, no repository).
/// [`Unread`]: the task is not handed out now.
pub async fn begin_of(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: &Task,
) -> Result<Option<Begin>, Unread> {
    let own = checkout_of(team, role).filter(|c| c.worktree);
    if let Some(c) = own.filter(|_| team.merges() && !team.slot(&role.id).foreign) {
        let ask = |b: &super::board::Board| lines::Ask::of(b, task, &role.id);
        let ask = state.teams.boards.read(&team.project, ask);
        let leaves = ask.leaves();
        if let Some(begin) = bring(state, team, role, ask, &c).await {
            return Ok(Some(begin));
        }
        // Its worktree may hold other work of its that nobody accepted, and
        // nothing says how to leave it: this task's would bring it along.
        if leaves {
            return Err(Unread);
        }
    }
    if task.is_review() {
        return Ok(None);
    }
    let begin = start_of(state, team, role).await;
    Ok(begin.map(|(base, shared)| Begin {
        base: Some(base),
        shared,
        start: None,
    }))
}

/// A task that is not handed out for now: git could not say how its role's
/// worktree leaves the other work it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread;

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "git could not say how its worktree leaves the role's other work, which is not \
             accepted yet: Mother Claude tries again",
        )
    }
}

/// [`begin_of`] for a role in the worktree `c` ([`lines::begin`]).
async fn bring(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    ask: lines::Ask,
    c: &Checkout,
) -> Option<Begin> {
    let folder = team.project_of(&role.id);
    let newest = super::delegation::newest_in(state, team, &folder).await;
    let (path, unmade) = (c.path.clone(), !c.own);
    let what = "what brings a role's worktree to its task's code";
    read_git(state, what, move |git| {
        let at = Place {
            git,
            path: &path,
            unmade,
            newest: newest.as_deref(),
        };
        lines::begin(&at, &ask)
    })
    .await?
}

/// What `read` finds with git, off the async runtime. `None`: no repository
/// there, or git failed (logged: `what` could not be read).
async fn read_git<T: Send + 'static>(
    state: &AppState,
    what: &str,
    read: impl FnOnce(&GitRunner) -> Result<T, CodeError> + Send + 'static,
) -> Option<T> {
    let git = state.machines.moves.git();
    match tokio::task::spawn_blocking(move || read(&git)).await.ok()? {
        Ok(found) => Some(found),
        Err(CodeError::NotARepository(_)) => None,
        Err(e) => {
            tracing::warn!(error = %e, "{what} could not be read");
            None
        }
    }
}

/// What a role is told whose worktree somebody deleted, as Claude Code makes it
/// again for the task it goes on with (`-w <role>`): it stands at the commit
/// `folder` is at, and so does its branch then (verified on CLI 2.1.358). What
/// the role had committed stays in the repository, on no branch: named, as long
/// as the folder does not have it.
pub async fn left_behind(state: &AppState, folder: &str, role: &str) -> Option<String> {
    let repo = PathBuf::from(folder);
    let branch = format!("refs/heads/worktree-{role}");
    let what = "what a deleted worktree had";
    let tip = read_git(state, what, move |git| {
        let Some(tip) = code::tip_of(git, &repo, &branch)? else {
            return Ok(None);
        };
        let there = match code::head_of(git, &repo)? {
            Some(head) => code::contains(git, &repo, &tip, &head)?,
            None => false,
        };
        Ok((!there).then_some(tip))
    });
    let tip = tip.await??;
    Some(format!(
        "[Mother Claude] Somebody deleted your worktree while you were stopped, so it was made \
         again, at the commit the project's folder is at. What you had not committed is gone. \
         Your own commits end at {tip} and are on no branch now: before you go on, bring them \
         back with\n    git merge --no-edit {tip}"
    ))
}

/// What is left of a task's start for the role that holds it, as its
/// session starts again ([`lines::left`]). `None`: as the board says.
pub async fn still_to_run(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: &Task,
) -> Option<Vec<String>> {
    task.start.as_ref().filter(|s| !s.commands.is_empty())?;
    let c = checkout_of(team, role).filter(|c| c.own)?;
    let task = task.clone();
    read_git(state, "what is left of a task's start", move |git| {
        let at = Place {
            git,
            path: &c.path,
            unmade: false,
            newest: None,
        };
        lines::left(&at, &task)
    })
    .await?
}

/// What the finished work of `task`, at `head` in the worktree of `role`
/// here, holds besides its own ([`lines::end`]). `None`: git could not tell.
pub async fn holds(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: &Task,
    head: &str,
) -> Option<lines::End> {
    let c = checkout_of(team, role).filter(|c| c.own)?;
    let newest = super::delegation::newest_in(state, team, &team.project_of(&role.id)).await;
    let others = |b: &super::board::Board| b.others(&role.id, task.id);
    let others = state.teams.boards.read(&team.project, others);
    let (task, id, head) = (task.clone(), role.id.clone(), head.to_string());
    read_git(state, "what a task's work holds", move |git| {
        let at = Place {
            git,
            path: &c.path,
            unmade: false,
            newest: newest.as_deref(),
        };
        lines::end(&at, &id, &task, &others, &head)
    })
    .await
}

/// Where a reviewer reads the work of `task`: at its commit, as its role goes
/// on with other work in the same worktree. Empty: no commit is known.
pub fn at_its_commit(task: &Task) -> String {
    let head = task.work.as_ref().and_then(|w| w.head.as_deref());
    head.map(|h| {
        let short = super::board::short_commit(h);
        format!(
            " as it is at {short} (git show {short}:<path>), as its role's worktree may hold \
             other work by now"
        )
    })
    .unwrap_or_default()
}

/// Whether session `session` may run `command` in `cwd` without a permission
/// card: it is, to the letter, a command its task's packet opened with —
/// the task that session holds, of the role Mother Claude started it for —
/// in that role's own worktree and in its turn ([`code::may_run`]). Every
/// other command is asked about as its permission mode says. The task it is
/// for.
pub async fn starts_with(
    state: &AppState,
    session: &str,
    command: &str,
    cwd: &Path,
) -> Option<u64> {
    code::verb_of(command)?;
    let (team, role) = state.teams.owned_role(session)?;
    let task = state.teams.boards.read(&team.project, |b| {
        b.tasks
            .iter()
            .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(session))
            .find(|t| {
                let given = t.start.as_ref().map(|s| s.commands.as_slice());
                given.unwrap_or_default().iter().any(|c| c == command)
            })
            .cloned()
    })?;
    let start = task.start?;
    let c = checkout_of(&team, team.role(&role)?).filter(|c| c.own)?;
    let git = state.machines.moves.git();
    let (cwd, command) = (cwd.to_path_buf(), command.to_string());
    let may = tokio::task::spawn_blocking(move || {
        let at = start.given_at();
        code::may_run(&git, &c.path, &cwd, at, &start.commands, &command)
    })
    .await
    .ok()?;
    match may {
        Ok(may) => may.then_some(task.id),
        Err(e) => {
            tracing::warn!(session, error = %e, "whether a task's git command may run could not be read");
            None
        }
    }
}

/// Where a task's work ended, read as it is finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Its role's checkout here: its HEAD and what was left uncommitted;
    /// `own`: the role's own worktree.
    Read { state: HeadState, own: bool },
    /// Its folder is not a git repository.
    NoGit,
}

impl End {
    /// The role's own worktree holds tracked files it did not commit.
    pub fn uncommitted_own(&self) -> Option<&HeadState> {
        match self {
            Self::Read { state, own: true } if state.is_dirty() => Some(state),
            _ => None,
        }
    }

    /// What git is in the middle of in the role's own worktree.
    pub fn under_way_own(&self) -> Option<&str> {
        match self {
            Self::Read { state, own: true } => state.under_way.as_deref(),
            _ => None,
        }
    }
}

/// Where a task's work ends for `role` now ([`End`]); `None`: nothing to
/// read here, or git failed (logged).
pub async fn end_of(state: &AppState, team: &Team, role: &RoleDef) -> Option<End> {
    let c = checkout_of(team, role)?;
    let git = state.machines.moves.git();
    let path = c.path.clone();
    let read = tokio::task::spawn_blocking(move || code::head_state(&git, &path))
        .await
        .ok()?;
    match read {
        Ok(mut head) => {
            // What it leaves in a folder it shares is in the commit kept of it,
            // and whatever else is changed there somebody else's. Where nobody
            // can say what it left, no end is recorded: never one without it.
            if shares(&c, role) {
                match kept(state, team, role, END_WAIT).await {
                    Some(Left::Commit(commit)) => head.head = Some(commit),
                    Some(_) => {}
                    None => head.head = None,
                }
            }
            if !c.worktree {
                (head.dirty, head.dirty_count) = (Vec::new(), 0);
            }
            Some(End::Read {
                state: head,
                own: c.own,
            })
        }
        Err(CodeError::NotARepository(_)) => Some(End::NoGit),
        Err(e) => {
            tracing::warn!(role = %role.id, error = %e, "where a task's work ended could not be read");
            None
        }
    }
}

/// What a worker that left tracked files uncommitted in its worktree is
/// told when it says its task is done.
pub fn commit_first(s: &HeadState) -> String {
    let more = s.dirty_count.saturating_sub(s.dirty.len());
    let list = match more {
        0 => s.dirty.join(", "),
        n => format!("{} and {n} more", s.dirty.join(", ")),
    };
    let (files, are) = match s.dirty_count {
        1 => ("1 tracked file".to_string(), "is"),
        n => (format!("{n} tracked files"), "are"),
    };
    format!(
        "Commit your work first: {files} in your worktree {are} changed and not committed \
         ({list}). Its review reads your commits, so it would not see them. Then call task_done \
         again (outcome \"failed\" is never refused)."
    )
}

/// What [`task_diff`] and [`goal_diff`] are asked: the files whose patches
/// are wanted (every file's when none), the patches' byte budget, and — a
/// task's — whether it runs from where its work was at its last verdict
/// (`from: lastReview`) rather than where it started.
#[derive(Debug, Clone, Default)]
pub struct Asked {
    pub files: Vec<String>,
    pub max: Option<usize>,
    pub since_review: bool,
}

impl Asked {
    /// The files as git will be asked them: trimmed, `./` taken off, each
    /// once; at most [`MAX_ASKED`], each a relative path in the project.
    fn checked(&self) -> Result<Vec<String>, DiffError> {
        let mut out: Vec<String> = Vec::new();
        for f in &self.files {
            let f = f.trim();
            let f = f.strip_prefix("./").unwrap_or(f);
            if f.is_empty() || out.iter().any(|o| o == f) {
                continue;
            }
            if !code::safe_rel_path(f) {
                return Err(DiffError::Invalid(format!(
                    "{f:?} is not a file of the project as the diff names it (a relative path, \
                     no \"..\")."
                )));
            }
            out.push(f.to_string());
        }
        if out.len() > MAX_ASKED {
            return Err(DiffError::Invalid(format!(
                "Ask for at most {MAX_ASKED} files at once."
            )));
        }
        Ok(out)
    }
}

/// Why a diff could not be given.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiffError {
    #[error("No task {0} on this board.")]
    NoTask(u64),
    #[error("No goal {0} on this board.")]
    NoGoal(u64),
    /// Its work is on another computer, which could not read it now (not
    /// reached, not updated, no session of the role there).
    #[error("{0}")]
    Elsewhere(String),
    /// Where it starts or ends was not recorded.
    #[error("{0}")]
    NotRecorded(String),
    #[error("{0}")]
    Invalid(String),
    /// Git could not read it.
    #[error("{0}")]
    Failed(String),
}

impl DiffError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoTask(_) => "task_not_found",
            Self::NoGoal(_) => "goal_not_found",
            Self::Elsewhere(_) => "diff_elsewhere",
            Self::NotRecorded(_) => "diff_not_recorded",
            Self::Invalid(_) => "invalid_diff",
            Self::Failed(_) => "git_failed",
        }
    }

    /// The code a team tool's refusal ends with.
    pub fn tool_code(&self) -> &'static str {
        match self {
            Self::NoTask(_) | Self::NoGoal(_) => "not_found",
            Self::Elsewhere(_) => "elsewhere",
            Self::NotRecorded(_) => "not_recorded",
            Self::Invalid(_) => "invalid_arguments",
            Self::Failed(_) => "failed",
        }
    }

    pub fn into_api(self) -> crate::server::error::ApiError {
        use crate::server::error::ApiError;
        let code = self.code();
        match self {
            Self::NoTask(_) | Self::NoGoal(_) => ApiError::not_found(code, self.to_string()),
            Self::Elsewhere(_) | Self::NotRecorded(_) => ApiError::conflict(code, self.to_string()),
            Self::Invalid(_) | Self::Failed(_) => ApiError::unprocessable(code, self.to_string()),
        }
    }
}

impl From<BoardError> for DiffError {
    fn from(e: BoardError) -> Self {
        match e {
            BoardError::NotFound(id) => Self::NoTask(id),
            BoardError::NoGoal(id) => Self::NoGoal(id),
            other => Self::Invalid(other.to_string()),
        }
    }
}

/// What task `id`'s work changed: from where its role's checkout was when
/// it was first handed out to where it was at its `task_done` (while the
/// task is open, where that checkout is now) — every file, then each
/// file's patch as far as the budget allows. A folder that is not a git
/// repository: the files its role said it changed.
pub async fn task_diff(
    state: &AppState,
    team: &Team,
    id: u64,
    asked: &Asked,
) -> Result<Value, DiffError> {
    let files = asked.checked()?;
    let task = state
        .teams
        .boards
        .read(&team.project, |b| b.get(id).cloned())
        .ok_or(DiffError::NoTask(id))?;
    let since = match asked.since_review {
        true => Some(last_review(&task)?),
        false => None,
    };
    let role = task.role.as_deref().and_then(|r| team.role(r));
    // Its work stays in a folder of another computer: read there. The task
    // says so once its role finished it there; until then its role does.
    let in_place = match &task.remote {
        Some(w) => w.in_place,
        None => role.is_some_and(|r| team.in_place_on(r).is_some()),
    };
    if in_place {
        return in_place_diff(state, team, &task, since, &files, asked.max).await;
    }
    let repo = PathBuf::from(match role {
        Some(r) => team.project_of(&r.id),
        None => team.project.clone(),
    });
    let elsewhere = task.remote.is_some() || role.is_some_and(|r| team.runs_elsewhere(r));
    let work = task.work.clone().unwrap_or_default();
    let reviewed = since.is_some();
    let base = match since {
        Some(c) => Some(c),
        None => open_base(state, team, role, &task)
            .await
            .or_else(|| work.base.clone()),
    };
    let Some(base) = base else {
        if !is_repository(state, &repo).await {
            return Ok(no_git_task(&task));
        }
        if let Some(t) = &task.team {
            return Err(DiffError::NotRecorded(format!(
                "Task {id} is with {}, and none of its work is here: work in a copy of this \
                 project comes once that team hands it over; one in a repository of its own is \
                 read there (task_diff {{\"team\": \"{}\", \"goal\": {}}}).",
                t.named(),
                t.label,
                t.goal.map_or("…".to_string(), |g| g.to_string())
            )));
        }
        return Err(DiffError::NotRecorded(match (task.started_at, elsewhere) {
            (None, _) => format!("Task {id} has not been handed out yet: it has no work to read."),
            (Some(_), true) => format!(
                "Task {id}'s work has not come here: its role on another computer brought no \
                 commit back for it (nothing new, or its work could not be taken there)."
            ),
            (Some(_), false) => format!(
                "Mother Claude has no record of where task {id}'s work started: it reads that \
                 when a task is first handed out, and could not for this one (it was handed out \
                 before Mother Claude kept one, or its checkout had no commit then)."
            ),
        }));
    };
    let (head, now) = match work.head.clone() {
        Some(h) => (h, false),
        None => {
            let here = role.and_then(|r| Some((r, checkout_of(team, r)?)));
            let left = match &here {
                Some((r, c)) if shares(c, r) => kept(state, team, r, END_WAIT).await,
                _ => Some(Left::Nothing),
            };
            let head = match (left, here) {
                (Some(Left::Commit(commit)), _) => Some(commit),
                (None, Some((r, c))) => {
                    return Err(DiffError::Failed(format!(
                        "What the {} role left in {} could not be read: look at its files there.",
                        r.id,
                        c.path.display()
                    )))
                }
                (_, Some((_, c))) => head_now(state, &c.path).await,
                (_, None) => None,
            };
            let head = head.ok_or_else(|| {
                DiffError::NotRecorded(match elsewhere {
                    true => format!(
                        "Task {id}'s work is not here yet: it comes with its role's task_done."
                    ),
                    false => format!("Where task {id}'s work ended could not be read."),
                })
            })?;
            (head, true)
        }
    };
    let its = match role {
        Some(r) => its_part(state, team, r, &work).await,
        None => None,
    };
    let part = its.as_ref().map(|its| match its.none {
        true => "Its role only reads: it changes no file.",
        false => {
            "Its role works in a folder others share: this shows the files it may change there, \
             with what nobody committed yet."
        }
    });
    let diff = range(state, &repo, (&base, &head), &files, asked.max, its).await?;
    let mut out = json!({
        "task": id,
        "title": task.title,
        "status": task.status.as_str(),
        "git": true,
    });
    if let Some(w) = task.remote.as_ref() {
        out["computer"] = json!(w.machine_name);
        if let Some(b) = &w.branch {
            out["branch"] = json!(b);
        }
    }
    let mut notes = flags(&mut out, &task, &work, now, part, "");
    if reviewed {
        notes.insert(0, from_review(&mut out, &task));
    }
    Ok(merge(out, diff, &files, notes))
}

/// Where the diff of a task that its role works on now, in a worktree of
/// its own, starts: where the code it starts from came in, or where the
/// worktree was while it has not ([`lines::came_in`]). `None`: as the board says.
async fn open_base(
    state: &AppState,
    team: &Team,
    role: Option<&RoleDef>,
    task: &Task,
) -> Option<String> {
    let start = task.start.as_ref().filter(|_| !task.is_review())?;
    let known = task.work.as_ref();
    if known.is_some_and(|w| w.head.is_some()) {
        return None;
    }
    let c = checkout_of(team, role?).filter(|c| c.own)?;
    let head = head_now(state, &c.path).await?;
    let (begun, path) = (start.clone(), c.path);
    let came_in = read_git(state, "where a task's code came in", move |git| {
        let at = Place {
            git,
            path: &path,
            unmade: false,
            newest: None,
        };
        lines::came_in(&at, &begun, &head)
    });
    match came_in.await? {
        CameIn::At(base) => known.and_then(|w| w.base.clone()).or(Some(base)),
        CameIn::Missing => Some(start.from.clone()),
    }
}

/// Where task `id`'s work was at its last verdict: where its diff starts
/// with `from: lastReview`.
fn last_review(task: &Task) -> Result<String, DiffError> {
    let id = task.id;
    let v = task.verdicts.last().ok_or_else(|| {
        DiffError::NotRecorded(format!(
            "Task {id} has no verdict yet: its diff starts where its work started (from: base)."
        ))
    })?;
    v.head.clone().filter(|h| code::is_oid(h)).ok_or_else(|| {
        DiffError::NotRecorded(format!(
            "Where task {id}'s work was at its last verdict is not recorded: ask for its whole \
             diff (from: base)."
        ))
    })
}

/// A diff from the last verdict: `from` set on `out`, and its note.
fn from_review(out: &mut Value, task: &Task) -> String {
    out["from"] = json!("lastReview");
    let at = task
        .verdicts
        .last()
        .map(|v| match v.stage.as_str() {
            "" => String::new(),
            s => format!(" (stage {s}, round {})", v.round),
        })
        .unwrap_or_default();
    format!(
        "This runs from where task {}'s work was at its last verdict{at}: what changed since.",
        task.id
    )
}

/// [`task_diff`] of a task whose work stays in a folder of another
/// computer, where its role works in place: the two commits the board kept
/// were read there (as it was first handed out, at its `task_done`), and
/// that computer reads the diff between them (`roles::lead::diff`) — while
/// the task is open, up to where its role's checkout there is now.
async fn in_place_diff(
    state: &AppState,
    team: &Team,
    task: &Task,
    since: Option<String>,
    files: &[String],
    max: Option<usize>,
) -> Result<Value, DiffError> {
    let id = task.id;
    let role = task.role.clone().unwrap_or_default();
    let remote = task.remote.as_ref().filter(|w| w.in_place);
    let computer = match remote {
        Some(w) => w.machine_name.clone(),
        None => team
            .role(&role)
            .and_then(|r| team.in_place_on(r))
            .map(|machine| crate::machines::peer_name(state, &machine))
            .unwrap_or_else(|| "another computer".to_string()),
    };
    let work = task.work.clone().unwrap_or_default();
    let reviewed = since.is_some();
    let Some(base) = since.or_else(|| work.base.clone()) else {
        if remote.is_some_and(|w| w.no_git) {
            return Ok(no_git_task(task));
        }
        return Err(DiffError::NotRecorded(match task.started_at {
            None => format!("Task {id} has not been handed out yet: it has no work to read."),
            Some(_) => format!(
                "Mother Claude has no record of where task {id}'s work started in its folder on \
                 {computer}: it asks {computer} when a task is first handed out, and could not \
                 for this one (it was handed out before Mother Claude kept one, {computer} could \
                 not say then, or the folder had no commit)."
            ),
        }));
    };
    let (diff, now) = crate::machines::work::roles::lead::diff(
        state,
        team,
        &role,
        &base,
        work.head.as_deref(),
        files,
        max,
    )
    .await?;
    let mut out = json!({
        "task": id,
        "title": task.title,
        "status": task.status.as_str(),
        "git": true,
        "computer": computer,
    });
    if let Some(w) = remote {
        if let Some(f) = &w.folder {
            out["folder"] = json!(f);
        }
        if let Some(b) = &w.branch {
            out["branch"] = json!(b);
        }
    }
    let mut notes = flags(&mut out, task, &work, now, None, &format!(" on {computer}"));
    if reviewed {
        notes.insert(0, from_review(&mut out, task));
    }
    Ok(merge(out, diff, files, notes))
}

/// A task diff's flags (`now`, `shared`, `uncommitted`) set on `out`, and
/// their notes. `part`: what to say of one that shows the files of its role
/// alone ([`its_part`]); `on`: where its role's checkout is, when not here.
fn flags(
    out: &mut Value,
    task: &Task,
    work: &Work,
    now: bool,
    part: Option<&str>,
    on: &str,
) -> Vec<String> {
    let id = task.id;
    let mut notes = Vec::new();
    if now {
        out["now"] = json!(true);
        let finished = task.status == TaskStatus::Review || task.status.ended();
        notes.push(match finished {
            false => format!(
                "Task {id} is not done: this is its work so far, up to where its role's checkout{on} \
                 is now."
            ),
            true => format!(
                "Where task {id}'s work ended was not recorded: this runs up to where its role's \
                 checkout{on} is now."
            ),
        });
    }
    let read = task.result.as_ref().and_then(|r| r.changed.as_ref());
    if let Some(words) = read.and_then(Changed::meanwhile_words) {
        notes.push(format!("Some of it may be {words} in the same folder."));
    }
    if work.shared {
        out["shared"] = json!(true);
        notes.push(match (part, on.is_empty()) {
            (Some(part), _) => part.to_string(),
            (None, true) => "Its role works in a folder others share (no worktree of its own): \
                             what they changed there meanwhile may be in this too."
                .to_string(),
            (None, false) => "Its role works in a checkout others share (no worktree of its \
                              own): the range may hold their commits too."
                .to_string(),
        });
    }
    if work.dirty {
        out["uncommitted"] = json!(true);
        notes.push(
            "Its role left tracked files uncommitted when it finished: they are not in this diff."
                .to_string(),
        );
    }
    notes
}

/// What goal `id`'s work changed as a whole: from where the team's branch
/// was when its plan was approved to where it is now — for a goal that
/// closed as done, to where its work ended then (`Finished::commit`: the
/// commit its final review approved, else the branch's tip), since the
/// branch goes on with the team's later goals.
pub async fn goal_diff(
    state: &AppState,
    team: &Team,
    id: u64,
    asked: &Asked,
) -> Result<Value, DiffError> {
    let files = asked.checked()?;
    let (goal, tasks) = state
        .teams
        .boards
        .read(&team.project, |b| {
            let tasks: Vec<Task> = b
                .tasks
                .iter()
                .filter(|t| t.goal_id == Some(id))
                .cloned()
                .collect();
            b.goal(id).cloned().map(|g| (g, tasks))
        })
        .ok_or(DiffError::NoGoal(id))?;
    let repo = PathBuf::from(&team.project);
    let Some(base) = goal.base.clone() else {
        if !is_repository(state, &repo).await {
            let mut changed: Vec<String> = Vec::new();
            for f in tasks
                .iter()
                .filter_map(|t| t.result.as_ref())
                .flat_map(|r| r.changed_files.iter())
            {
                if !changed.contains(f) {
                    changed.push(f.clone());
                }
            }
            return Ok(json!({
                "goal": id,
                "title": goal.title,
                "git": false,
                "changedFiles": changed,
                "notes": ["The team's folder is not a git repository: these are the files its \
                           tasks' roles said they changed."],
            }));
        }
        return Err(DiffError::NotRecorded(format!(
            "Mother Claude has no record of where goal {id}'s work started: it records where the \
             team's branch is when a goal's plan is approved, and this one's {}.",
            match goal.status {
                super::board::GoalStatus::Planning => "is not approved yet",
                _ => "was approved before it kept one",
            }
        )));
    };
    let closed = goal
        .finish
        .as_ref()
        .and_then(|f| f.commit.clone())
        .filter(|_| goal.status == super::board::GoalStatus::Done);
    let mut notes = Vec::new();
    let head = match closed {
        Some(commit) => {
            notes.push(format!(
                "Goal {id} is done: its change ends where its work ended when it closed ({}), \
                 whatever the team's branch holds since.",
                super::board::short_commit(&commit)
            ));
            commit
        }
        None => super::delegation::branch_tip(state, team)
            .await
            .ok_or_else(|| {
                DiffError::Failed("Where the team's branch is now could not be read.".into())
            })?,
    };
    let diff = range(state, &repo, (&base, &head), &files, asked.max, None).await?;
    if goal.status != super::board::GoalStatus::Done {
        notes.extend(left_uncommitted(state, team, &tasks).await);
    }
    let mut out = json!({
        "goal": id,
        "title": goal.title,
        "status": goal.status.as_str(),
        "git": true,
    });
    if let Some(b) = team
        .template
        .integration
        .branch
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    {
        out["branch"] = json!(b);
    }
    Ok(merge(out, diff, &files, notes))
}

/// At most this many files are named in a note.
const LEFT_NAMED: usize = 10;

/// What `tasks` changed in the home folder their roles share and nobody
/// committed yet, in a sentence for whoever reads their goal's change: that
/// holds commits alone. By what Mother Claude read of each as it was finished,
/// so nothing of the user's is named, nor a file that usually holds a secret.
/// `None`: nothing.
async fn left_uncommitted(state: &AppState, team: &Team, tasks: &[Task]) -> Option<String> {
    use crate::extension::upload::secret_file;
    let here = |t: &&Task| {
        let role = t.role.as_deref().and_then(|r| team.role(r));
        let folder = role.and_then(|r| team.folder_of(r));
        folder.is_some_and(|f| f.slot.is_none()) && t.work.as_ref().is_some_and(|w| w.shared)
    };
    let read = tasks.iter().filter(here).filter_map(|t| t.result.as_ref());
    let names = read
        .filter_map(|r| r.changed.as_ref())
        .flat_map(|c| &c.names);
    let names: std::collections::BTreeSet<String> = names
        .filter(|f| !f.split('/').any(secret_file))
        .cloned()
        .collect();
    if names.is_empty() {
        return None;
    }
    let (git, repo) = (state.machines.moves.git(), PathBuf::from(&team.project));
    let read = tokio::task::spawn_blocking(move || code::uncommitted(&git, &repo));
    let mut left = read.await.ok()?.ok()?;
    left.retain(|f| names.contains(f));
    let more = match left.len().saturating_sub(LEFT_NAMED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    let (files, them) = match left.len() {
        0 => return None,
        1 => ("1 file".to_string(), ["is", "it is", "it"]),
        n => (format!("{n} files"), ["are", "they are", "them"]),
    };
    let [are, they, it] = them;
    left.truncate(LEFT_NAMED);
    Some(format!(
        "{files} this goal's tasks changed in the folder {are} not committed, so {they} not in \
         this diff: read {it} there ({}{more}).",
        left.join(", ")
    ))
}

/// How long the computer a role works in place on gets to read what a
/// task changed: inside that role's `task_done`, which waits there.
const CHANGED_WAIT: Duration = Duration::from_secs(15);

/// What `task`'s work changed (docs/TEAMS.md "What a task changed"), read
/// with git between the two commits its [`Work`] keeps — `task` as its
/// `task_done` records them — in its role's repository here, or there for
/// a role that works in place on another computer. `None`: nothing to read
/// (no role, no start or end recorded), or the read failed (logged). A role
/// that only reads changed nothing.
pub async fn changed_of(state: &AppState, team: &Team, task: &Task) -> Option<Changed> {
    let work = task.work.as_ref()?;
    let (base, head) = (work.base.as_deref()?, work.head.as_deref()?);
    let role = task.role.as_deref().and_then(|r| team.role(r))?;
    if role.read_only {
        return Some(Changed::default());
    }
    let folder = team.folder_of(role).map(|f| f.path);
    let in_place = match &task.remote {
        Some(w) => w.in_place,
        None => team.in_place_on(role).is_some(),
    };
    // What a role of ChatGPT's leaves there is in no commit, and nothing of
    // ours is written in a folder of another computer: nobody can tell.
    if in_place && role.is_chatgpt() {
        return None;
    }
    if in_place {
        let read = tokio::time::timeout(
            CHANGED_WAIT,
            crate::machines::work::roles::lead::diff(
                state,
                team,
                &role.id,
                base,
                Some(head),
                &[],
                Some(0),
            ),
        )
        .await;
        let diff = match read {
            Ok(Ok((diff, _))) => diff,
            Ok(Err(e)) => {
                tracing::warn!(task = task.id, error = %e, "what a task changed could not be read where its role works");
                return None;
            }
            Err(_) => {
                tracing::warn!(
                    task = task.id,
                    "what a task changed was not read in time where its role works"
                );
                return None;
            }
        };
        let fold = folder
            .as_deref()
            .is_some_and(crate::claude::paths::is_windows_absolute);
        let roots: Vec<String> = folder.into_iter().collect();
        let left = |n: &Named| loose(&diff, n, None, fold).len();
        let boards = &state.teams.boards;
        let (named, meanwhile) = boards.read(&team.project, |b| {
            with_others(&b.tasks, task, &roots, &left)
        });
        return Some(Changed {
            meanwhile,
            ..changed_from(&diff, &named, None, fold)
        });
    }
    let repo = PathBuf::from(team.project_of(&role.id));
    let its = its_part(state, team, role, work).await;
    let diff = match range(state, &repo, (base, head), &[], Some(0), its).await {
        Ok(diff) => diff,
        Err(e) => {
            tracing::warn!(task = task.id, error = %e, "what a task changed could not be read");
            return None;
        }
    };
    let prefix = prefix_in(state, &repo).await;
    let mut roots = vec![team.base_of(role)];
    roots.extend(folder);
    // Of the files others may change in the folder it shares, none is held
    // against it.
    let others = match work.shared {
        true => beside(team, role),
        false => Vec::new(),
    };
    let (below, fold) = (prefix.as_deref(), cfg!(windows));
    let left = |n: &Named| loose(&diff, n, below, fold).len();
    let boards = &state.teams.boards;
    let (mut named, meanwhile) = boards.read(&team.project, |b| {
        with_others(&b.tasks, task, &roots, &left)
    });
    match others.iter().any(|r| r.paths.is_empty()) {
        true => named.globs.clear(),
        false if !named.globs.is_empty() => named
            .globs
            .extend(others.iter().flat_map(|r| r.paths.clone())),
        false => {}
    }
    let theirs: Vec<Its> = others
        .iter()
        .map(|r| Its {
            below: prefix.clone(),
            ..Its::of(team, r)
        })
        .collect();
    let theirs = |f: &code::DiffFile| theirs.iter().any(|its| its.has_from_top(&f.path));
    Some(Changed {
        beside: diff.files.iter().any(theirs),
        meanwhile,
        ..changed_from(&diff, &named, below, fold)
    })
}

/// The files of `diff` that `named` says nothing of (`prefix` and `fold_case`
/// as in [`Named::it`]).
fn loose<'a>(
    diff: &'a code::RangeDiff,
    named: &Named,
    prefix: Option<&str>,
    fold_case: bool,
) -> Vec<&'a str> {
    let names = |f: &code::DiffFile| {
        let it = |path: &str| named.it(path, prefix, fold_case);
        it(&f.path) || f.from.as_deref().is_some_and(it)
    };
    let files = diff.files.iter().filter(|f| !names(f));
    files.map(|f| f.path.as_str()).collect()
}

/// The tasks among `tasks` that `task`'s role had at some time while it had this
/// one: one of them was set aside meanwhile (`Wait::take_next`), or ended and
/// was opened again. What they changed in a folder it shares may be in the range
/// of this one too. (In a checkout of its own each task is a line of its own.)
fn meanwhile<'a>(tasks: &'a [Task], task: &Task) -> Vec<&'a Task> {
    let shared = task.work.as_ref().is_some_and(|w| w.shared);
    let its = shared && task.role.is_some();
    let Some(began) = task.started_at.filter(|_| its) else {
        return Vec::new();
    };
    let since = |r: &Round| r.to.is_none_or(|to| to > began);
    let overlaps = |o: &&Task| {
        let its = o.id != task.id && o.role == task.role && !o.is_review();
        its && o.own_rounds().iter().any(since)
    };
    tasks.iter().filter(overlaps).collect()
}

/// What `task` names, and what the tasks its role did meanwhile do: none of
/// theirs counts as outside of it. And which of them some of its change may be
/// of (`left`: how many of the files it changed nothing is said of).
fn with_others(
    tasks: &[Task],
    task: &Task,
    roots: &[String],
    left: &dyn Fn(&Named) -> usize,
) -> (Named, Vec<u64>) {
    let own = Named::by(task, roots);
    let (mut all, mut maybe, others) = (own.clone(), Vec::new(), left(&own));
    for t in meanwhile(tasks, task) {
        let theirs = Named::done_by(t, roots);
        let mut both = own.clone();
        both.paths.extend(theirs.paths.iter().cloned());
        both.globs.extend(theirs.globs.iter().cloned());
        // (One that names nothing may have changed any of them.)
        let says_nothing = theirs.globs.is_empty() && theirs.paths.is_empty();
        if left(&both) < others || others > 0 && says_nothing {
            maybe.push(t.id);
        }
        all.paths.extend(theirs.paths);
        // (A task that names no file it is about has none outside.)
        if !own.globs.is_empty() {
            all.globs.extend(theirs.globs);
        }
    }
    (all, maybe)
}

/// What a goal's whole change touched — the home folder's repository from
/// the goal's `base` to `head` — for the checks on the whole change that
/// name files (`GateRule::whole_steps`). `None`: nothing to read, or the
/// read failed (logged): every such check then runs.
pub async fn goal_changed(
    state: &AppState,
    team: &Team,
    base: Option<&str>,
    head: Option<&str>,
) -> Option<Changed> {
    let (base, head) = (base?, head?);
    let repo = PathBuf::from(&team.project);
    let diff = match range(state, &repo, (base, head), &[], Some(0), None).await {
        Ok(diff) => diff,
        Err(e) => {
            tracing::warn!(error = %e, "what a goal's whole change touched could not be read");
            return None;
        }
    };
    let prefix = prefix_in(state, &repo).await;
    let nothing = Named::default();
    Some(changed_from(
        &diff,
        &nothing,
        prefix.as_deref(),
        cfg!(windows),
    ))
}

/// Whether nobody else on the team writes the file `path` of `role`'s checkout:
/// it is among the role's own files, or one of the lead's papers.
fn writes_alone(role: &RoleDef, path: &str, fold_case: bool) -> bool {
    role.lead || names_it(&role.paths, path, None, fold_case)
}

/// Whether roles `a` and `b` work in one folder: no file one of them writes is
/// the other's by its path alone.
fn in_one_folder(team: &Team, a: &RoleDef, b: &RoleDef) -> bool {
    let at = |r: &RoleDef| team.folder_of(r).map(|f| (f.machine, f.path));
    let own = team.own_checkout(a) || team.own_checkout(b);
    a.id == b.id || !own && at(a).is_some_and(|x| at(b) == Some(x))
}

/// The others of `tasks` that were to write the file `path` of the folder
/// `task`'s role works in: done there, and named by its path in their packets —
/// or, of another role's that ended, changed by it where its packet or its role
/// has its files. (What one of the same role only changed on the way may be the
/// next task's, begun early; and what one of another role changed outside of its
/// own, somebody else's who writes there too.)
fn writers<'a>(
    team: &Team,
    tasks: &'a [Task],
    task: &Task,
    path: &str,
    fold_case: bool,
) -> Vec<&'a Task> {
    let role_of = |t: &Task| t.role.as_deref().and_then(|r| team.role(r));
    let Some(role) = role_of(task) else {
        return Vec::new();
    };
    let writes = |o: &&Task| {
        let there = role_of(o).filter(|r| in_one_folder(team, role, r));
        let Some(there) = there.filter(|_| o.id != task.id) else {
            return false;
        };
        let folder = team.folder_of(there).map(|f| f.path);
        let roots: Vec<String> = folder.into_iter().chain([team.base_of(there)]).collect();
        let named = Named::by(o, &roots);
        let read = o.result.as_ref().and_then(|r| r.changed.as_ref());
        let prefix = read.and_then(|c| c.prefix.as_deref());
        let from_top = prefix.map_or_else(|| path.to_string(), |p| format!("{p}/{path}"));
        let mut names = named.paths.iter().chain(&named.globs);
        if names.any(|n| is_one_of(std::slice::from_ref(n), &from_top, prefix, fold_case)) {
            return true;
        }
        // (Without a read, or with more files than it names, it may have.)
        let changed = read.is_none_or(|c| {
            c.files as usize > c.names.len() || is_one_of(&c.names, &from_top, None, fold_case)
        });
        let own = || {
            names_it(&named.globs, &from_top, prefix, fold_case)
                || names_it(&there.paths, path, None, fold_case)
        };
        there.id != role.id && o.result.is_some() && changed && own()
    };
    tasks.iter().filter(writes).collect()
}

/// Since when a file that `task` delivers counts as written for it though that
/// was not handed out yet: since it was planned, and since the last of its other
/// `writers` was done with it. `None`: one of those was at work on it as `task`
/// began, or is still.
fn ahead_since(writers: &[&Task], task: &Task) -> Option<i64> {
    let began = task.started_at.unwrap_or(i64::MAX);
    let mut since = task.created_at;
    for o in writers {
        let before = o.rounds().into_iter().rfind(|r| r.from < began);
        since = since.max(before.map_or(Some(since), |r| r.to)?);
    }
    Some(since)
}

/// Whether one of `writers` delivered the file `found` just so: touched since,
/// it is their work all the same. (One too large to compare is told by its time
/// alone.)
fn as_delivered(writers: &[&Task], found: &code::FileCheck) -> bool {
    let results = writers.iter().filter_map(|t| t.result.as_ref());
    let mut same = results.flat_map(|r| &r.delivered);
    same.any(|d| d.path == found.path && d.sha256.is_some() && d.sha256 == found.sha256)
}

/// The files `task` names to deliver, as Mother Claude finds them at its
/// `task_done` (docs/TEAMS.md "Deliverables") — `task` as that call
/// records its work, `end` where its role's checkout here ended. Paths are
/// relative to its role's checkout: its worktree, else its folder.
///
/// * In the commit the board records when its role commits its work
///   (`code::in_commit`): its worktree of its own here, whose `task_done`
///   waits for its commits; a role elsewhere at the lead's code, whose
///   work came back as a commit here (its uncommitted files too).
/// * Else each file as it is in its folder (`code::in_folder`, its SHA-256
///   kept): a folder it shares with other roles, one that is no
///   repository, and — checked there — the folder of a role that works in
///   place on another computer. It counts as written for the task once that was
///   handed out; ahead of that, only where nobody else writes
///   ([`writes_alone`]), and as no other task left it ([`ahead_since`]). So
///   does what a task delivers that its lead finishes without handing it out.
///
/// One entry for each, in order; not checked when nothing could be read
/// (logged), which never refuses a `done`.
pub async fn delivered_of(
    state: &AppState,
    team: &Team,
    task: &Task,
    end: Option<&End>,
) -> Vec<Delivered> {
    if task.deliverables.is_empty() {
        return Vec::new();
    }
    let unchecked = || {
        task.deliverables
            .iter()
            .map(|p| Delivered::unchecked(p))
            .collect::<Vec<_>>()
    };
    let Some(role) = task.role.as_deref().and_then(|r| team.role(r)) else {
        return unchecked();
    };
    let paths = task.deliverables.clone();
    let in_place = match &task.remote {
        Some(w) => w.in_place,
        None => team.in_place_on(role).is_some(),
    };
    let found: Result<Vec<code::FileCheck>, String> = if in_place {
        in_its_folder(state, team, task, role, None).await
    } else if let Some(w) = &task.remote {
        // At the lead's code: the commit its work became here, in this
        // call (none while it is still on its way).
        let Some(head) = w.tip.clone().filter(|t| !w.pending && code::is_oid(t)) else {
            return unchecked();
        };
        let base = task.work.as_ref().and_then(|w| w.base.clone());
        let folder = PathBuf::from(team.project_of(&role.id));
        in_commit_off(state, folder, base, head, paths).await
    } else {
        match (end, checkout_of(team, role)) {
            (
                Some(End::Read {
                    state: s,
                    own: true,
                }),
                Some(c),
            ) => {
                let Some(head) = s.head.clone() else {
                    return unchecked();
                };
                let base = task.work.as_ref().and_then(|w| w.base.clone());
                in_commit_off(state, c.path, base, head, paths).await
            }
            (Some(End::Read { own: false, .. } | End::NoGit), Some(c)) => {
                in_its_folder(state, team, task, role, Some(c.path)).await
            }
            _ => return unchecked(),
        }
    };
    match found {
        Ok(found) => {
            let found: Vec<Delivered> = found.into_iter().map(Delivered::from_check).collect();
            task.deliverables
                .iter()
                .map(|p| {
                    found
                        .iter()
                        .find(|f| f.path == *p)
                        .cloned()
                        .unwrap_or_else(|| Delivered::unchecked(p))
                })
                .collect()
        }
        Err(e) => {
            tracing::warn!(task = task.id, error = %e, "the files a task delivers could not be checked");
            unchecked()
        }
    }
}

/// The files `task` delivers as they stand in the folder `role` works in: `here`
/// on this computer, or the one it works in place in on another.
async fn in_its_folder(
    state: &AppState,
    team: &Team,
    task: &Task,
    role: &RoleDef,
    here: Option<PathBuf>,
) -> Result<Vec<code::FileCheck>, String> {
    let look = |paths: Vec<String>, since: i64| {
        let here = here.clone();
        async move {
            let Some(folder) = here else {
                use crate::machines::work::roles::lead;
                return lead::deliverables(state, team, &role.id, &paths, Some(since)).await;
            };
            tokio::task::spawn_blocking(move || code::in_folder(&folder, &paths, Some(since)))
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
        }
    };
    // (Never handed out, nothing was written since.)
    let began = task.started_at.unwrap_or(i64::MAX);
    let mut found = look(task.deliverables.clone(), began).await?;
    let fold = match &here {
        Some(_) => cfg!(windows),
        None => team
            .folder_of(role)
            .is_some_and(|f| crate::claude::paths::is_windows_absolute(&f.path)),
    };
    // Written before the task was handed out?
    let ahead = |f: &&code::FileCheck| {
        let may = task.started_at.is_none() || writes_alone(role, &f.path, fold);
        f.state == code::FileState::Unchanged && may
    };
    let ahead: Vec<String> = found.iter().filter(ahead).map(|f| f.path.clone()).collect();
    if ahead.is_empty() {
        return Ok(found);
    }
    let tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    let writers = |path: &str| writers(team, &tasks, task, path, fold);
    // (One look for all that count since the same time: it may be a question to
    // another computer.)
    let mut looks: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for path in ahead {
        if let Some(mut since) = ahead_since(&writers(&path), task) {
            // (The other task's last write is none of this one's.)
            if since > task.created_at {
                since = since.saturating_add(code::SINCE_GRACE_MS);
            }
            looks.entry(since).or_default().push(path);
        }
    }
    for (since, paths) in looks {
        // (What the first look found stands, should this one fail.)
        let Ok(files) = look(paths, since).await else {
            continue;
        };
        for f in files {
            let its = f.state == code::FileState::Ok && !as_delivered(&writers(&f.path), &f);
            if let Some(at) = found.iter_mut().find(|a| its && a.path == f.path) {
                *at = f;
            }
        }
    }
    Ok(found)
}

/// [`code::in_commit`], off the runtime.
async fn in_commit_off(
    state: &AppState,
    folder: PathBuf,
    base: Option<String>,
    head: String,
    paths: Vec<String>,
) -> Result<Vec<code::FileCheck>, String> {
    let git = state.machines.moves.git();
    tokio::task::spawn_blocking(move || {
        code::in_commit(&git, &folder, base.as_deref(), &head, &paths)
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r.map_err(|e| e.to_string()))
}

/// The files a task names, relative to its role's checkout or to the
/// repository's top.
#[derive(Debug, Clone, Default)]
pub struct Named {
    /// The ones it is about: paths and globs.
    globs: Vec<String>,
    /// Paths and nothing else: the ones it delivers, which nobody has to name
    /// twice.
    paths: Vec<String>,
}

impl Named {
    /// What a packet names. An absolute path counts below one of `roots` (its
    /// role's checkout, its folder).
    pub fn new(files: &[String], delivers: &[String], roots: &[String]) -> Self {
        Self {
            globs: files.iter().filter_map(|f| packet_glob(f, roots)).collect(),
            paths: delivers.to_vec(),
        }
    }

    fn by(task: &Task, roots: &[String]) -> Self {
        Self::new(&task.files, &task.deliverables, roots)
    }

    /// … and what it changed, as far as it was finished.
    fn done_by(task: &Task, roots: &[String]) -> Self {
        let mut named = Self::by(task, roots);
        let read = task.result.as_ref().and_then(|r| r.changed.as_ref());
        let names = read.into_iter().flat_map(|c| c.names.iter().cloned());
        named.paths.extend(names);
        named
    }

    /// Whether it names `path`, from the repository's top; `prefix`: where its
    /// role's folder is below that; `fold_case`: names compare without case
    /// (Windows).
    fn it(&self, path: &str, prefix: Option<&str>, fold_case: bool) -> bool {
        names_it(&self.globs, path, prefix, fold_case)
            || is_one_of(&self.paths, path, prefix, fold_case)
    }
}

/// [`Changed`] from a diff read without patches: what of it is outside of what
/// `named` says, unless that names no file its task is about (`prefix` and
/// `fold_case` as in [`Named::it`]).
pub fn changed_from(
    diff: &code::RangeDiff,
    named: &Named,
    prefix: Option<&str>,
    fold_case: bool,
) -> Changed {
    let outside: Vec<&str> = match named.globs.is_empty() {
        true => Vec::new(),
        false => loose(diff, named, prefix, fold_case),
    };
    let outside_total = u32::try_from(outside.len()).unwrap_or(u32::MAX);
    let first = outside.into_iter().take(CHANGED_OUTSIDE);
    let outside: Vec<String> = first.map(Changed::name).collect();
    Changed {
        files: u32::try_from(diff.files_total).unwrap_or(u32::MAX),
        added: diff.added,
        removed: diff.removed,
        names: diff
            .files
            .iter()
            .take(CHANGED_NAMES)
            .map(|f| Changed::name(&f.path))
            .collect(),
        from: diff
            .files
            .iter()
            .take(CHANGED_NAMES)
            .filter_map(|f| f.from.as_deref().map(Changed::name))
            .collect(),
        prefix: prefix
            .map(|p| p.trim_matches('/').to_string())
            .filter(|p| !p.is_empty()),
        outside,
        outside_total,
        beside: false,
        meanwhile: Vec::new(),
        extra: Default::default(),
    }
}

/// A file a task's packet names as a glob relative to its role's checkout:
/// as written, or — absolute — below one of `roots` (all of it when it is
/// the root itself); `None` for an empty one or one elsewhere.
fn packet_glob(file: &str, roots: &[String]) -> Option<String> {
    let file = file.trim();
    if file.is_empty() {
        return None;
    }
    if Parts::absolute(file).is_none() {
        return Some(file.to_string());
    }
    roots
        .iter()
        .filter_map(|r| Parts::absolute(r))
        .find_map(|root| super::guard::resolve(file, Some(&root), None)?.below(&root))
        .map(|below| match below.is_empty() {
            true => "*".to_string(),
            false => below.join("/"),
        })
}

/// [`prefix_of`], off the runtime.
pub(super) async fn prefix_in(state: &AppState, folder: &Path) -> Option<String> {
    let git = state.machines.moves.git();
    let folder = folder.to_path_buf();
    tokio::task::spawn_blocking(move || prefix_of(&git, &folder))
        .await
        .ok()
        .flatten()
}

/// Where `folder` is below the top of its repository, `/`-separated;
/// `None` at the top, or when it cannot be read.
fn prefix_of(git: &code::GitRunner, folder: &Path) -> Option<String> {
    let top = code::top_of(git, folder).ok()?;
    // Git names the top with its links resolved (macOS's /var is
    // /private/var): the folder too, before they are compared.
    let top = crate::claude::paths::canonicalize(&top).unwrap_or(top);
    let here = crate::claude::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let below: Vec<String> = here
        .strip_prefix(&top)
        .ok()?
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!below.is_empty()).then(|| below.join("/"))
}

/// The answer of a task whose folder is no git repository.
fn no_git_task(task: &Task) -> Value {
    json!({
        "task": task.id,
        "title": task.title,
        "status": task.status.as_str(),
        "git": false,
        "changedFiles": task
            .result
            .as_ref()
            .map(|r| r.changed_files.clone())
            .unwrap_or_default(),
        "notes": ["Its folder is not a git repository: these are the files its role said it \
                   changed."],
    })
}

/// The commit `path`'s checkout is at now.
async fn head_now(state: &AppState, path: &Path) -> Option<String> {
    let git = state.machines.moves.git();
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || code::head_of(&git, &path))
        .await
        .ok()?
        .ok()
        .flatten()
}

/// Whether `repo` is in a git working tree.
async fn is_repository(state: &AppState, repo: &Path) -> bool {
    let git = state.machines.moves.git();
    let repo = repo.to_path_buf();
    tokio::task::spawn_blocking(move || code::top_of(&git, &repo).is_ok())
        .await
        .unwrap_or(false)
}

/// The diff from `base` to `head` in `repo`; `its`: of a role's files alone.
async fn range(
    state: &AppState,
    repo: &Path,
    (base, head): (&str, &str),
    files: &[String],
    max: Option<usize>,
    its: Option<Its>,
) -> Result<code::RangeDiff, DiffError> {
    let git = state.machines.moves.git();
    let (repo, base, head, files) = (
        repo.to_path_buf(),
        base.to_string(),
        head.to_string(),
        files.to_vec(),
    );
    let max = max.map(|m| m.min(MAX_BUDGET));
    tokio::task::spawn_blocking(move || {
        let has = its.map(|its| move |file: &str| its.has_from_top(file));
        code::range_diff(
            &git,
            &repo,
            &DiffRequest {
                base: &base,
                head: &head,
                files: &files,
                max,
                only: has.as_ref().map(|has| code::Only(has)),
            },
        )
    })
    .await
    .map_err(|e| DiffError::Failed(e.to_string()))?
    .map_err(|e| match e {
        CodeError::Invalid {
            what: "commit (not in this repository)",
            value,
        } => DiffError::Failed(format!(
            "The commit {} is no longer in the repository, so this diff cannot be read.",
            &value[..12.min(value.len())]
        )),
        CodeError::NotARepository(p) => DiffError::Failed(format!(
            "{} is not in a git repository any more.",
            p.display()
        )),
        other => DiffError::Failed(other.to_string()),
    })
}

/// `head` (the task's or goal's fields) with the diff's, the notes, and
/// the asked files the range did not change.
fn merge(
    mut head: Value,
    diff: code::RangeDiff,
    asked: &[String],
    mut notes: Vec<String>,
) -> Value {
    let not_changed: Vec<&String> = asked
        .iter()
        .filter(|a| {
            !diff
                .files
                .iter()
                .any(|f| f.path == **a || f.from.as_deref() == Some(a.as_str()))
        })
        .collect();
    // (What was kept of a folder others share here may be committed by now.)
    let kept = head["shared"] == true && head["computer"].is_null();
    if !diff.linear && !kept {
        notes.push(
            "Where it started is not in the history of where it ended (a rebase or a reset): \
             this compares the two commits' files."
                .to_string(),
        );
    }
    if !diff.omitted.is_empty() {
        notes.push(format!(
            "Patches over the budget are named in omitted: ask for them with files, or a larger \
             max (at most {MAX_BUDGET} bytes)."
        ));
    }
    if diff.files_total > diff.files.len() {
        notes.push(format!(
            "It changed {} files: the first {} are listed.",
            diff.files_total,
            diff.files.len()
        ));
    }
    if !not_changed.is_empty() {
        head["notChanged"] = json!(not_changed);
    }
    if let (Some(o), Ok(Value::Object(d))) = (head.as_object_mut(), serde_json::to_value(&diff)) {
        o.extend(d);
    }
    if !notes.is_empty() {
        head["notes"] = json!(notes);
    }
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::TaskReport;

    #[test]
    fn asked_files_are_relative_paths_each_once() {
        let asked = Asked {
            files: vec![
                " ./src/a.rs ".into(),
                "src/a.rs".into(),
                "".into(),
                "b.md".into(),
            ],
            ..Default::default()
        };
        assert_eq!(asked.checked().unwrap(), ["src/a.rs", "b.md"]);
        for bad in ["../x", "/etc/passwd", "a/../../b"] {
            let e = Asked {
                files: vec![bad.into()],
                ..Default::default()
            }
            .checked()
            .unwrap_err();
            assert_eq!(e.code(), "invalid_diff", "{bad}");
        }
        let many = Asked {
            files: (0..=MAX_ASKED).map(|i| format!("f{i}")).collect(),
            ..Default::default()
        };
        assert!(many
            .checked()
            .unwrap_err()
            .to_string()
            .contains("at most 20"));
    }

    #[test]
    fn a_role_writes_alone_what_is_among_its_own_files() {
        let role = |lead: bool, paths: &[&str]| RoleDef {
            lead,
            paths: strings(paths),
            ..Default::default()
        };
        let films = role(false, &["films/**", "notes.md"]);
        assert!(writes_alone(&films, "films/a/cut.mp4", false));
        assert!(writes_alone(&films, "notes.md", false));
        assert!(!writes_alone(&films, "copy/post.md", false));
        assert!(!writes_alone(&films, "Films/a.mp4", false));
        assert!(writes_alone(&films, "Films/a.mp4", true));
        // One without files of its own shares them all; the lead's papers are
        // its own.
        assert!(!writes_alone(&role(false, &[]), "films/a.mp4", false));
        assert!(writes_alone(&role(true, &[]), "docs/plan.md", false));
    }

    /// A team in `/w/app` with a lead, two makers there, one in a worktree of
    /// its own and one in another folder.
    fn studio() -> Team {
        let role = |id: &str| json!({ "id": id, "title": id });
        let with = |id: &str, key: &str, value: Value| {
            let mut r = role(id);
            r[key] = value;
            r
        };
        serde_json::from_value(json!({
            "id": "tm_0123456789ab",
            "project": "/w/app",
            "label": "app",
            "templateId": "t",
            "template": { "id": "t", "name": "Studio", "roles": [
                with("lead", "lead", json!(true)),
                role("films"),
                role("copy"),
                with("apart", "worktree", json!(true)),
                with("site", "folder", json!("site")),
            ]},
            "folders": { "site": { "path": "/w/site" } },
            "account": "default",
            "createdAt": 1,
        }))
        .unwrap()
    }

    /// Task `id` of `role`, held for `rounds` (each from, until).
    fn done_in(id: u64, role: &str, rounds: &[(i64, Option<i64>)]) -> Task {
        use crate::orchestration::board::HistoryEntry;
        let line = |at: i64, action: &str, detail: Option<&str>| HistoryEntry {
            at,
            action: action.into(),
            detail: detail.map(str::to_string),
            ..Default::default()
        };
        let mut t = Task {
            id,
            role: Some(role.into()),
            started_at: rounds.first().map(|r| r.0),
            ..Default::default()
        };
        for (from, to) in rounds {
            t.history.push(line(*from, "claimed", None));
            t.status = TaskStatus::Claimed;
            if let Some(to) = to {
                t.history
                    .push(line(*to, "status", Some("claimed → review")));
                t.status = TaskStatus::Review;
            }
        }
        t
    }

    #[test]
    fn who_else_was_to_write_a_file_named_it_by_its_path() {
        let team = studio();
        let task = |id: u64, role: &str, files: &[&str], delivers: &[&str]| Task {
            id,
            role: Some(role.into()),
            files: strings(files),
            deliverables: strings(delivers),
            ..Default::default()
        };
        let read = |t: Task, names: &[&str]| Task {
            result: Some(TaskReport {
                changed: Some(Changed {
                    files: names.len() as u32,
                    names: strings(names),
                    prefix: Some("app".into()),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..t
        };
        let film = "films/a.mp4";
        let mut nobodys = task(8, "films", &[], &[film]);
        nobodys.role = None;
        let tasks = [
            task(1, "films", &[], &[film]),
            task(2, "copy", &["/w/app/films/a.mp4"], &[]),
            // (Its folder is below the repository's top.)
            read(task(3, "lead", &["app/films/a.mp4"], &[]), &[]),
            // It changed it on the way, and names it nowhere: that may be the
            // next task's, begun early.
            read(task(4, "films", &["films/**"], &[]), &["app/films/a.mp4"]),
            read(task(5, "films", &[], &[]), &["app/films/a.mp4"]),
            // The same path in another folder, or in a checkout of its own.
            task(6, "apart", &[], &[film]),
            task(7, "site", &[], &[film]),
            nobodys,
            task(9, "films", &[], &["films/A.mp4"]),
        ];
        let ids = |of: &Task, path: &str, fold: bool| -> Vec<u64> {
            let these = writers(&team, &tasks, of, path, fold);
            these.iter().map(|t| t.id).collect()
        };
        assert_eq!(ids(&tasks[0], film, false), [2, 3], "not itself");
        // (To another role task 4 wrote it: among the files it was about.)
        assert_eq!(ids(&task(20, "lead", &[], &[]), film, false), [1, 2, 3, 4]);
        let copy = task(20, "copy", &[], &[]);
        assert_eq!(ids(&copy, film, true), [1, 2, 3, 4, 9]);
        assert_eq!(ids(&task(20, "apart", &[], &[]), film, false), [6]);
        assert_eq!(ids(&task(20, "site", &[], &[]), film, false), [7]);
        assert!(ids(&task(20, "gone", &[], &[]), film, false).is_empty());
    }

    /// What another role's task changed among its own files is its work, whether
    /// its packet names that file or only the folder it is in.
    #[test]
    fn what_another_role_wrote_among_its_own_files_is_its_work() {
        let mut team = studio();
        let the_leads = Task {
            id: 9,
            role: Some("lead".into()),
            ..Default::default()
        };
        let plan = "campaign/plan.md";
        // A task of the copy role about `files`, ended with `changed` read of it.
        let wrote = |team: &Team, files: &[&str], changed: Option<(u32, &[&str])>| {
            let o = Task {
                id: 1,
                role: Some("copy".into()),
                files: strings(files),
                result: Some(TaskReport {
                    changed: changed.map(|(files, names)| Changed {
                        files,
                        names: strings(names),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            };
            !writers(team, &[o], &the_leads, plan, false).is_empty()
        };
        let all = &["campaign/**"][..];
        assert!(wrote(&team, all, Some((1, &[plan]))));
        assert!(!wrote(&team, all, Some((1, &["campaign/a.md"]))));
        // Nobody could read what it changed, or not all of it is named.
        assert!(wrote(&team, all, None));
        assert!(wrote(&team, all, Some((60, &["campaign/a.md"]))));
        // Outside of what it was about, it may be the lead's own, written
        // meanwhile in the folder both work in — unless it is its role's.
        assert!(!wrote(&team, &["copy/**"], Some((1, &[plan]))));
        assert!(!wrote(&team, &[], Some((1, &[plan]))));
        let copy = team.template.roles.iter_mut().find(|r| r.id == "copy");
        copy.unwrap().paths = strings(all);
        assert!(wrote(&team, &[], Some((1, &[plan]))));
        // At work on it still, it has said nothing of that file yet.
        let holds = Task {
            files: strings(all),
            ..done_in(1, "copy", &[(5, None)])
        };
        assert!(writers(&team, &[holds], &the_leads, plan, false).is_empty());
    }

    #[test]
    fn a_file_written_ahead_counts_since_the_last_other_task_was_done_with_it() {
        let since = |began: Option<i64>, others: &[Task]| {
            let task = Task {
                id: 9,
                created_at: 20,
                started_at: began,
                ..Default::default()
            };
            ahead_since(&others.iter().collect::<Vec<_>>(), &task)
        };
        let one = |rounds: &[(i64, Option<i64>)]| [done_in(1, "films", rounds)];
        assert_eq!(since(Some(50), &[]), Some(20), "as it was planned");
        assert_eq!(since(Some(50), &one(&[])), Some(20), "nobody began it");
        assert_eq!(since(Some(50), &one(&[(5, Some(10))])), Some(20));
        assert_eq!(since(Some(50), &one(&[(5, Some(40))])), Some(40));
        // At work on it as this one began, or since then.
        assert_eq!(since(Some(50), &one(&[(5, None)])), None);
        assert_eq!(since(Some(50), &one(&[(5, Some(60))])), Some(60));
        assert_eq!(since(Some(50), &one(&[(55, None)])), Some(20));
        let twice = [(5, Some(40)), (55, None)];
        assert_eq!(since(Some(50), &one(&twice)), Some(40));
        // Never handed out: whoever has it now is at work on it.
        assert_eq!(since(None, &one(&[(5, Some(40))])), Some(40));
        assert_eq!(since(None, &one(&twice)), None);
        let two = [
            done_in(1, "films", &[(5, Some(30))]),
            done_in(2, "films", &[(31, Some(45))]),
        ];
        assert_eq!(since(Some(50), &two), Some(45));
    }

    #[test]
    fn what_another_task_delivered_just_so_is_its_work() {
        let found = |path: &str, sha: Option<&str>| code::FileCheck {
            path: path.into(),
            state: code::FileState::Ok,
            sha256: sha.map(str::to_string),
            ..Default::default()
        };
        let delivered = |path: &str, sha: Option<&str>| Delivered {
            path: path.into(),
            sha256: sha.map(str::to_string),
            ..Default::default()
        };
        let done = Task {
            result: Some(TaskReport {
                delivered: vec![
                    delivered("post.md", Some("aa")),
                    delivered("film.mp4", None),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        let as_was = |path, sha| as_delivered(&[&Task::default(), &done], &found(path, sha));
        assert!(as_was("post.md", Some("aa")));
        assert!(!as_was("post.md", Some("bb")), "written again since");
        assert!(!as_was("copy.md", Some("aa")), "another file");
        // Too large to compare, then or now: its time alone says it.
        assert!(!as_was("film.mp4", Some("cc")) && !as_was("post.md", None));
        assert!(!as_was("film.mp4", None));
    }

    /// What a role did in the same folder while it had this task: none of it is
    /// outside of this one, and which task it may be of is said.
    #[test]
    fn what_a_role_did_meanwhile_is_told_apart() {
        let task = |id: u64, role: &str, rounds: &[(i64, Option<i64>)], files: &[&str]| Task {
            files: strings(files),
            work: Some(Work {
                shared: true,
                ..Default::default()
            }),
            ..done_in(id, role, rounds)
        };
        let film = task(1, "maker", &[(100, None)], &["films/a"]);
        let mut post = task(2, "maker", &[(200, Some(220))], &["copy"]);
        post.result = Some(TaskReport {
            changed: Some(Changed {
                names: strings(&["extra.md"]),
                ..Default::default()
            }),
            ..Default::default()
        });
        let tasks = [
            film.clone(),
            post,
            // Before it, another role's, one nobody began: not meanwhile.
            task(3, "maker", &[(50, Some(90))], &["films/old"]),
            // Begun before it: held still, or done since.
            task(4, "maker", &[(20, None)], &["films/c"]),
            task(5, "reader", &[(210, Some(230))], &["films/b"]),
            task(6, "maker", &[], &["films/d"]),
            task(7, "maker", &[(10, Some(30)), (40, Some(110))], &["films/e"]),
        ];
        let ids = |of: &Task| -> Vec<u64> {
            let these = meanwhile(&tasks, of);
            these.iter().map(|t| t.id).collect()
        };
        assert_eq!(ids(&film), [2, 4, 7]);
        assert_eq!(ids(&tasks[5]), Vec::<u64>::new(), "it has not begun");
        let alone = Task {
            work: Some(Work::default()),
            ..film.clone()
        };
        assert_eq!(ids(&alone), Vec::<u64>::new(), "a line of its own");
        let d = diff_of(&[
            ("films/a/cut.mp4", None),
            ("copy/post.md", None),
            ("extra.md", None),
            ("films/b/cut.mp4", None),
        ]);
        let left = |n: &Named| loose(&d, n, None, false).len();
        let (named, maybe) = with_others(&tasks, &film, &[], &left);
        assert_eq!(maybe, [2], "nothing here is of tasks 4 and 7");
        let c = changed_from(&d, &named, None, false);
        assert_eq!(c.outside, ["films/b/cut.mp4"]);
        // A packet that names no file says of none that it is outside.
        let bare = task(1, "maker", &[(100, None)], &[]);
        let (named, maybe) = with_others(&tasks, &bare, &[], &left);
        assert_eq!(maybe, [2]);
        assert_eq!(changed_from(&d, &named, None, false).outside_total, 0);
        // Of one that names nothing nobody can tell what it changed.
        let silent = [film.clone(), task(8, "maker", &[(150, None)], &[])];
        assert_eq!(with_others(&silent, &film, &[], &left).1, [8]);
        let words = |ids: &[u64]| {
            let c = Changed {
                meanwhile: ids.to_vec(),
                ..Default::default()
            };
            c.meanwhile_words()
        };
        assert_eq!(words(&[]), None);
        assert_eq!(
            words(&[6]).as_deref(),
            Some("task 6's, which its role did meanwhile")
        );
        assert_eq!(
            words(&[6, 8]).as_deref(),
            Some("of tasks 6, 8, which its role did meanwhile")
        );
    }

    #[test]
    fn a_worker_is_told_what_it_left_uncommitted() {
        let one = HeadState {
            dirty: vec!["src/a.rs".into()],
            dirty_count: 1,
            ..Default::default()
        };
        let text = commit_first(&one);
        assert!(text.starts_with("Commit your work first: 1 tracked file in your worktree is"));
        assert!(text.contains("(src/a.rs)"), "{text}");
        let many = HeadState {
            dirty: vec!["a".into(), "b".into()],
            dirty_count: 30,
            ..one
        };
        assert!(commit_first(&many).contains("30 tracked files in your worktree are"));
        assert!(commit_first(&many).contains("(a, b and 28 more)"));
    }

    /// A diff of `paths` (each with the path it was renamed from), one line
    /// added to each.
    fn diff_of(paths: &[(&str, Option<&str>)]) -> code::RangeDiff {
        code::RangeDiff {
            base: "a".repeat(40),
            head: "b".repeat(40),
            commits: 1,
            linear: true,
            files: paths
                .iter()
                .map(|(path, from)| code::DiffFile {
                    path: path.to_string(),
                    from: from.map(str::to_string),
                    change: match from {
                        Some(_) => code::FileChange::Renamed,
                        None => code::FileChange::Modified,
                    },
                    added: Some(1),
                    removed: Some(0),
                    patch: None,
                    cut: false,
                })
                .collect(),
            files_total: paths.len(),
            added: paths.len() as u64,
            removed: 0,
            omitted: vec![],
            budget: 0,
        }
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    /// What a change of `d` is to a packet that names `files`.
    fn changed(
        d: &code::RangeDiff,
        files: &[String],
        roots: &[String],
        prefix: Option<&str>,
        fold_case: bool,
    ) -> Changed {
        changed_from(d, &Named::new(files, &[], roots), prefix, fold_case)
    }

    #[test]
    fn outside_is_what_matches_none_of_the_files_its_packet_names() {
        let d = diff_of(&[
            ("Cargo.lock", None),
            ("docs/new.md", Some("docs/old.md")),
            ("src/app/form.ts", None),
            ("src/app/sub/deep.ts", None),
        ]);
        // A packet that names no file: nothing is outside it.
        let c = changed(&d, &[], &[], None, false);
        assert_eq!((c.files, c.added, c.removed), (4, 4, 0));
        assert_eq!(c.names.len(), 4);
        assert!(c.outside.is_empty() && c.outside_total == 0, "{c:?}");
        // A folder, a glob, a folder written loosely, a name at any depth.
        for files in [
            &["src/app"][..],
            &["src/app/**"],
            &[" ./src/app/ "],
            &["*.ts"],
        ] {
            let c = changed(&d, &strings(files), &[], None, false);
            assert_eq!(c.outside, ["Cargo.lock", "docs/new.md"], "{files:?}");
            assert_eq!(c.outside_total, 2);
        }
        let c = changed(&d, &strings(&["src/app", "docs/old.md"]), &[], None, false);
        assert_eq!(c.outside, ["Cargo.lock"], "a rename by its old path");
        // It keeps the old paths too, for a check or a stage by files.
        assert_eq!(c.from, ["docs/old.md"]);
        assert_eq!(c.prefix, None);
        assert_eq!(
            changed(&d, &[], &[], Some("/app/"), false)
                .prefix
                .as_deref(),
            Some("app")
        );
        // Names fold only where the computer's do.
        let files = strings(&["SRC/App", "cargo.LOCK", "docs"]);
        assert_eq!(changed(&d, &files, &[], None, true).outside_total, 0);
        assert_eq!(changed(&d, &files, &[], None, false).outside_total, 3);
        // An absolute path counts below its role's checkout or its folder.
        let roots = strings(&["/work/shop/.claude/worktrees/fe", "/work/shop"]);
        let files = strings(&[
            "/work/shop/Cargo.lock",
            "/work/shop/.claude/worktrees/fe/src/app",
            "/elsewhere/docs",
        ]);
        let c = changed(&d, &files, &roots, None, false);
        assert_eq!(c.outside, ["docs/new.md"]);
        let all = changed(&d, &strings(&["/work/shop/"]), &roots, None, false);
        assert_eq!(all.outside_total, 0, "its whole folder");
        // On Windows, as Git Bash writes its paths.
        let win = [r"D:\work\shop".to_string()];
        let docs = |at: &str| {
            let named = strings(&[&format!("{at}/docs/")]);
            changed(&d, &named, &win, None, true).outside
        };
        assert!(!docs(r"D:\work\shop").is_empty());
        assert_eq!(docs("/d/work/shop"), docs(r"D:\work\shop"));
        // One elsewhere only names nothing here: nothing is said outside.
        let none = changed(&d, &strings(&["/elsewhere/x"]), &roots, None, false);
        assert_eq!(none.outside_total, 0);
        // Its role's folder below the repository's top: a file by its path
        // from there, or from the top.
        let sub = diff_of(&[("app/src/a.rs", None), ("lib/b.rs", None)]);
        let c = changed(&sub, &strings(&["src/a.rs"]), &[], Some("app"), false);
        assert_eq!(c.outside, ["lib/b.rs"]);
        let c = changed(
            &sub,
            &strings(&["app/src/a.rs", "lib"]),
            &[],
            Some("app"),
            false,
        );
        assert_eq!(c.outside_total, 0);
        let c = changed(&sub, &strings(&["src/a.rs"]), &[], None, false);
        assert_eq!(
            c.outside_total, 2,
            "no folder below the top: from the top only"
        );
    }

    /// A file it is to deliver is named by that: by its path, not as a glob.
    #[test]
    fn a_file_a_packet_has_delivered_is_not_outside() {
        let d = diff_of(&[
            ("app/copy/post.md", None),
            ("app/draft [1].md", None),
            ("app/old/draft [1].md", None),
            ("app/src/a.rs", None),
        ]);
        let (files, delivers) = (
            strings(&["src"]),
            strings(&["copy/post.md", "draft [1].md"]),
        );
        let outside = |files: &[String], delivers: &[String], prefix, fold| {
            changed_from(&d, &Named::new(files, delivers, &[]), prefix, fold).outside
        };
        // From its role's folder, or from the top.
        let app = Some("app");
        assert_eq!(
            outside(&files, &delivers, app, false),
            ["app/old/draft [1].md"]
        );
        let from_top = strings(&["app/copy/post.md"]);
        assert_eq!(outside(&files, &from_top, None, false).len(), 2);
        // Names fold only where the computer's do.
        let loud = strings(&["Copy/Post.md"]);
        assert_eq!(outside(&files, &loud, app, false).len(), 3);
        assert_eq!(outside(&files, &loud, app, true).len(), 2);
        // A packet that names only what it delivers says nothing of the rest.
        assert!(outside(&[], &delivers, app, false).is_empty());
    }

    #[test]
    fn a_large_change_keeps_its_counts_and_its_first_names() {
        let names: Vec<String> = (0..60).map(|i| format!("f{i:02}.rs")).collect();
        let pairs: Vec<(&str, Option<&str>)> = names.iter().map(|n| (n.as_str(), None)).collect();
        let mut d = diff_of(&pairs);
        d.files_total = 1500;
        let c = changed(&d, &strings(&["src"]), &[], None, false);
        assert_eq!(c.files, 1500, "every file it changed");
        assert_eq!(c.names.len(), CHANGED_NAMES);
        assert_eq!(c.names[0], "f00.rs");
        assert_eq!(c.outside.len(), CHANGED_OUTSIDE);
        assert_eq!(c.outside_total, 60, "of the files listed");
        // A name is kept without its control characters.
        let odd = diff_of(&[("a\nb\u{7}.rs", None)]);
        assert_eq!(changed(&odd, &[], &[], None, false).names, ["a?b?.rs"]);
    }

    fn git_in(dir: &Path, args: &[&str]) -> String {
        let op = code::GitRunner::new().isolated().begin().unwrap();
        op.git(dir, args)
            .unwrap_or_else(|e| panic!("git {}: {e}", args.join(" ")))
            .trim()
            .to_string()
    }

    #[test]
    fn what_a_task_changed_is_read_with_git_without_its_patches() {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path();
        let put = |path: &str, bytes: &[u8]| {
            let file = repo.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        };
        git_in(repo, &["init", "-q", "-b", "main"]);
        put("app/src/login.ts", b"export const login = 1;\n");
        put(
            "app/docs/old.md",
            b"# Notes\nThe same text, kept whole.\nAnd more of it.\n",
        );
        put("Cargo.lock", b"one\n");
        git_in(repo, &["add", "-A"]);
        git_in(repo, &["commit", "-q", "-m", "base"]);
        let base = git_in(repo, &["rev-parse", "HEAD"]);
        put("app/src/login.ts", b"export const login = 2;\n");
        put(
            "app/src/form.ts",
            b"export const form = 1;\nexport const more = 2;\n",
        );
        git_in(repo, &["mv", "app/docs/old.md", "app/docs/new.md"]);
        put("Cargo.lock", b"one\ntwo\n");
        put("app/logo.png", &[0x89, b'P', b'N', b'G', 0, 1, 2, 0, 3]);
        git_in(repo, &["add", "-A"]);
        git_in(repo, &["commit", "-q", "-m", "the form"]);
        let head = git_in(repo, &["rev-parse", "HEAD"]);

        let git = code::GitRunner::new().isolated();
        let app = repo.join("app");
        let ask = DiffRequest {
            base: &base,
            head: &head,
            files: &[],
            max: Some(0),
            only: None,
        };
        let diff = code::range_diff(&git, &app, &ask).unwrap();
        assert!(diff.files.iter().all(|f| f.patch.is_none()), "{diff:?}");
        // The role's folder is below the repository's top (macOS's temp
        // folder is behind a link, which git resolves).
        let prefix = prefix_of(&git, &app);
        assert_eq!(prefix.as_deref(), Some("app"));
        assert_eq!(prefix_of(&git, repo), None, "at the top");
        assert_eq!(prefix_of(&git, &repo.join("nowhere")), None);
        let files = strings(&["src/**", "docs/old.md"]);
        let c = changed(&diff, &files, &[], prefix.as_deref(), false);
        assert_eq!(c.files, 5, "{c:?}");
        assert_eq!((c.added, c.removed), (4, 1), "a binary file counts no line");
        let mut names = c.names.clone();
        names.sort();
        assert_eq!(
            names,
            [
                "Cargo.lock",
                "app/docs/new.md",
                "app/logo.png",
                "app/src/form.ts",
                "app/src/login.ts"
            ]
        );
        let mut outside = c.outside.clone();
        outside.sort();
        assert_eq!(outside, ["Cargo.lock", "app/logo.png"], "{c:?}");
        assert_eq!(c.outside_total, 2);
        // The same commits read as no change.
        let same = DiffRequest {
            base: &head,
            head: &head,
            files: &[],
            max: Some(0),
            only: None,
        };
        let none = changed(
            &code::range_diff(&git, &app, &same).unwrap(),
            &files,
            &[],
            None,
            false,
        );
        assert_eq!((none.files, none.counts()), (0, "no file".to_string()));
    }

    #[test]
    fn the_answer_names_what_was_not_changed_and_what_did_not_fit() {
        let diff = code::RangeDiff {
            base: "a".repeat(40),
            head: "b".repeat(40),
            commits: 2,
            linear: false,
            files: vec![code::DiffFile {
                path: "new.rs".into(),
                from: Some("old.rs".into()),
                change: code::FileChange::Renamed,
                added: Some(1),
                removed: Some(0),
                patch: None,
                cut: false,
            }],
            files_total: 1,
            added: 1,
            removed: 0,
            omitted: vec!["new.rs".into()],
            budget: 10,
        };
        let v = merge(
            json!({ "task": 3 }),
            diff,
            &["old.rs".into(), "gone.rs".into()],
            vec![],
        );
        assert_eq!(
            v["notChanged"],
            json!(["gone.rs"]),
            "a rename by its old name is changed"
        );
        assert_eq!(v["filesTotal"], 1);
        assert_eq!(v["task"], 3);
        let notes = v["notes"].to_string();
        assert!(notes.contains("a rebase or a reset"), "{notes}");
        assert!(notes.contains("ask for them with files"), "{notes}");
    }
}
