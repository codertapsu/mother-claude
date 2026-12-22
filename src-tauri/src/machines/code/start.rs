//! The code a role's next task starts from (docs/TEAMS.md "Where a task's
//! code comes from"): which plain git commands bring its worktree there,
//! and where that code came in. Mother Claude only reads: the role runs the
//! commands itself, each by itself, in a worktree Claude Code made for it.
//!
//! Nothing of the role's is ever lost by one: finished work that is not
//! merged yet stays under what comes in, and work that was not taken is
//! kept on a branch before the worktree leaves it.
//!
//! Mother Claude lets its role run exactly these without a permission card
//! ([`may_run`]), so they run nothing but git: in a repository with hooks —
//! which its own files may hold, and a worker may change — each of them
//! turns the hooks off ([`NO_HOOKS`]).

use std::path::Path;

use super::apply::same_place;
use super::check::{is_oid, valid_branch};
use super::git::{GitOp, GitRunner};
use super::repo::{busy, native, repo_info, RepoInfo};
use super::review::tracked_changes;
use super::task::is_ancestor;
use super::types::CodeError;

/// How a command starts in a repository with hooks: with none of them.
const NO_HOOKS: &str = "git -c core.hooksPath=/dev/null ";

/// What `command`, one of a start's, does: what follows `git` and its
/// options (`merge --no-edit …`). `None`: no command of ours.
pub fn verb_of(command: &str) -> Option<&str> {
    command
        .strip_prefix(NO_HOOKS)
        .or_else(|| command.strip_prefix("git "))
}

/// Whether the repository has hooks a git command there would run: a file
/// of its hooks folder, or of the one its configuration names, that is no
/// sample.
fn has_hooks(op: &GitOp, info: &RepoInfo) -> Result<bool, CodeError> {
    // (Ours, given with every command, comes last.)
    let named = op
        .cmd(&info.top)
        .args(["config", "--type=path", "--get-all", "core.hooksPath"])
        .output()?;
    let named = String::from_utf8_lossy(&named.stdout).into_owned();
    let folder = match named.lines().rev().nth(1) {
        Some(p) => info.top.join(native(p)),
        None => info.common_dir.join("hooks"),
    };
    let hooks = match std::fs::read_dir(&folder) {
        Ok(list) => list
            .flatten()
            .any(|e| e.path().is_file() && e.path().extension().is_none_or(|x| x != "sample")),
        Err(_) => false,
    };
    Ok(hooks)
}

/// The command that brings `target` into the work at `folder`, keeping all
/// of it.
pub fn merge_command(git: &GitRunner, folder: &Path, target: &str) -> Result<String, CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let git = if has_hooks(&op, &info)? {
        NO_HOOKS
    } else {
        "git "
    };
    Ok(format!("{git}merge --no-edit {target}"))
}

/// Whether `command` — one of `commands`, which bring the worktree
/// `worktree` from `from` to `tip` — may run now in `cwd`: there, in its
/// turn, and only while it drops nothing of the role's. A command that no
/// longer turns off the hooks there are, one given for a worktree that has
/// moved on since, or one whose work the worktree holds already, may not.
#[allow(clippy::too_many_arguments)]
pub fn may_run(
    git: &GitRunner,
    worktree: &Path,
    cwd: &Path,
    from: &str,
    tip: &str,
    commands: &[String],
    command: &str,
) -> Result<bool, CodeError> {
    let Some(does) = verb_of(command).filter(|_| commands.iter().any(|c| c == command)) else {
        return Ok(false);
    };
    let op = git.begin()?;
    let info = repo_info(&op, cwd)?;
    let Some(head) = info.head.clone() else {
        return Ok(false);
    };
    if !same_place(&info.top, worktree)
        || busy(&info).is_some()
        || (!command.starts_with(NO_HOOKS) && has_hooks(&op, &info)?)
    {
        return Ok(false);
    }
    let given = |what: &str| {
        commands
            .iter()
            .filter_map(|c| verb_of(c))
            .find_map(|c| c.strip_prefix(what))
    };
    if does.starts_with("merge ") {
        // After the reset it follows, else wherever the work is: a merge
        // drops nothing.
        let there = given("reset --hard ").is_none_or(|on| on == head);
        return Ok(there && !is_ancestor(&op, &info.top, tip, &head)?);
    }
    if head != from {
        return Ok(false);
    }
    if does.starts_with("reset ") {
        let kept = match given("branch ") {
            Some(name) => op.rev(&info.top, &format!("refs/heads/{name}"))? == Some(head),
            None => true,
        };
        return Ok(kept && tracked_changes(&op, &info.top)?.is_empty());
    }
    Ok(true)
}

/// What [`bring_up`] is asked.
#[derive(Clone, Debug)]
pub struct BringUp<'a> {
    /// The commit the task starts from.
    pub target: &'a str,
    pub how: Bring,
    /// Where its role's finished work ended that may not be in the team's
    /// code yet: it stays in the worktree.
    pub standing: &'a [String],
    /// The branch (its short name) that keeps work that was not taken.
    pub keep_as: &'a str,
    /// The worktree is not made yet: Claude Code will make it at the HEAD
    /// of this folder, with nothing in it but that commit.
    pub unmade: bool,
}

/// How the worktree is to hold the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bring {
    /// With nothing besides but its role's finished work: a new task.
    Clean,
    /// Whatever else it holds: a task goes on from its own work so far.
    Held,
    /// Exactly there: a review reads that commit.
    Exact,
}

/// What brings a worktree to the code its task starts from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Steps {
    /// The commit the worktree is at now.
    pub from: String,
    /// The commands, in order; none: it holds that code already.
    pub commands: Vec<String>,
    /// Where the task's work starts once they ran: `None` when that is the
    /// merge the last of them makes ([`came_in`]).
    pub base: Option<String>,
    /// A merge, a rebase or the like is under way there: its role ends it
    /// before anything else, and no command is given.
    pub busy: Option<String>,
}

/// What brings the worktree `folder` (or, `unmade`, one made of it) to
/// `req`'s target. `None`: there is nothing to bring — no commit there yet,
/// or the target is not in its repository.
pub fn bring_up(
    git: &GitRunner,
    folder: &Path,
    req: &BringUp<'_>,
) -> Result<Option<Steps>, CodeError> {
    let target = req.target;
    if !is_oid(target) || !valid_branch(&format!("refs/heads/{}", req.keep_as)) {
        return Err(CodeError::Invalid {
            what: "start",
            value: format!("{target} ({})", req.keep_as),
        });
    }
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let top = &info.top;
    let here = op.rev(top, &format!("{target}^{{commit}}"))?;
    let (Some(head), true) = (info.head.clone(), here.as_deref() == Some(target)) else {
        return Ok(None);
    };
    let mut steps = Steps {
        from: head.clone(),
        ..Default::default()
    };
    // Whether the first commit holds the second.
    let holds = |a: &str, b: &str| is_ancestor(&op, top, b, a);
    if req.how == Bring::Held && holds(&head, target)? {
        steps.base = Some(target.to_string());
        return Ok(Some(steps));
    }
    let run = if has_hooks(&op, &info)? {
        NO_HOOKS
    } else {
        "git "
    };
    if !req.unmade {
        if let Some(what) = busy(&info) {
            steps.busy = Some(what);
            return Ok(Some(steps));
        }
        if !tracked_changes(&op, top)?.is_empty() {
            steps.commands.push(format!("{run}stash push"));
        }
    }
    let on = match req.how {
        _ if head == target => target.to_string(),
        Bring::Clean | Bring::Held if holds(target, &head)? => {
            steps
                .commands
                .push(format!("{run}merge --ff-only {target}"));
            target.to_string()
        }
        _ => {
            // Its own finished work that stays: the last of it.
            let mut stays: Option<&String> = None;
            for c in req.standing.iter().filter(|_| req.how != Bring::Exact) {
                if holds(&head, c)? && !holds(target, c)? {
                    let later = match stays {
                        Some(s) => holds(c, s)?,
                        None => true,
                    };
                    if later {
                        stays = Some(c);
                    }
                }
            }
            let on = stays.map_or(target, String::as_str);
            if on != head {
                let kept = req.unmade
                    || holds(on, &head)?
                    || on_another_branch(&op, top, &head, info.sym.as_deref())?;
                if !kept {
                    let name = free_name(&op, top, req.keep_as)?;
                    steps.commands.push(format!("{run}branch {name}"));
                }
                steps.commands.push(format!("{run}reset --hard {on}"));
            }
            on.to_string()
        }
    };
    if holds(&on, target)? {
        steps.base = Some(on);
    } else {
        steps
            .commands
            .push(format!("{run}merge --no-edit {target}"));
    }
    Ok(Some(steps))
}

/// Whether a branch other than `own` (a local one, or a remote's as last
/// fetched) holds `commit`: leaving it loses nothing.
fn on_another_branch(
    op: &GitOp,
    top: &Path,
    commit: &str,
    own: Option<&str>,
) -> Result<bool, CodeError> {
    let out = op
        .cmd(top)
        .args(["for-each-ref", "--format=%(refname)", "--contains", commit])
        .args(["refs/heads", "refs/remotes"])
        .text()?;
    Ok(out.lines().any(|r| Some(r.trim()) != own))
}

/// `name`, or the first of `name-2`, `name-3`… that no branch has.
fn free_name(op: &GitOp, top: &Path, name: &str) -> Result<String, CodeError> {
    let mut free = name.to_string();
    let mut n = 1;
    while op.rev(top, &format!("refs/heads/{free}"))?.is_some() {
        n += 1;
        free = format!("{name}-{n}");
    }
    Ok(free)
}

/// Where the commit `tip` came into the work that ended at `head`, begun on
/// a worktree at `from`: `tip` itself when the work goes on from it, the
/// merge that brought it when the worktree was still as it was — else
/// `from`, so a change made before the merge is never left out. `None`:
/// that work does not hold `tip`.
pub fn came_in(
    git: &GitRunner,
    repo: &Path,
    from: &str,
    tip: &str,
    head: &str,
) -> Result<Option<String>, CodeError> {
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    if !is_ancestor(&op, &top, tip, head)? {
        return Ok(None);
    }
    // The work's own line since, oldest first. Its first commit that holds
    // the tip follows it, or merged it; every later one holds it too.
    let line = op
        .cmd(&top)
        .args(["rev-list", "--first-parent", "--reverse"])
        .arg(format!("{tip}..{head}"))
        .text()?;
    let line: Vec<&str> = line.lines().collect();
    let (mut without, mut with) = (0, line.len());
    while without < with {
        let middle = (without + with) / 2;
        match is_ancestor(&op, &top, tip, line[middle])? {
            true => with = middle,
            false => without = middle + 1,
        }
    }
    let Some(first) = line.get(with) else {
        return Ok(Some(tip.to_string()));
    };
    let before = op.rev(&top, &format!("{first}^1"))?;
    Ok(Some(match before.as_deref() {
        Some(p) if p == from && from != tip => first.to_string(),
        Some(p) if p != tip && is_ancestor(&op, &top, from, head)? => from.to_string(),
        _ => tip.to_string(),
    }))
}
