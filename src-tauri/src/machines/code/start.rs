//! The code a role's next task starts from (docs/TEAMS.md "Where a task's
//! code comes from"): which plain git commands bring its worktree there,
//! and where that code came in. Mother Claude only reads: the role runs the
//! commands itself, each by itself, in a worktree Claude Code made for it.
//!
//! Nothing of the role's is ever lost by one: finished work that is not
//! merged yet stays under what comes in, and work that was not taken is
//! kept on a branch before the worktree leaves it — what nobody committed
//! too, as a commit of its own there: never on the stash, which every
//! worktree of the repository shares, the user's checkout among them.
//!
//! Mother Claude lets its role run exactly these without a permission card
//! ([`may_run`]), so they run nothing but git: in a repository with hooks —
//! which its own files may hold, and a worker may change — each of them
//! turns the hooks off ([`NO_HOOKS`]), and where its configuration has git
//! run other programs ([`has_programs`]) they are asked about as any.

use std::collections::BTreeSet;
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

/// Whether the repository's configuration has git run a program as it
/// writes files or merges: a merge driver, a filter other than Git LFS's, a
/// monitor of its files. What one does may be in a file a worker changed.
fn has_programs(op: &GitOp, top: &Path) -> Result<bool, CodeError> {
    let set = op
        .cmd(top)
        .args(["config", "-z", "--get-regexp"])
        .arg(r"^(merge\..*\.driver|filter\..*\.(clean|smudge|process)|core\.fsmonitor)$")
        .output()?;
    let program = |entry: &[u8]| {
        let entry = String::from_utf8_lossy(entry);
        let (key, value) = entry.split_once('\n').unwrap_or((&entry, ""));
        let value = value.trim();
        match key {
            // (On or off: git's own.)
            "core.fsmonitor" => !matches!(
                value.to_ascii_lowercase().as_str(),
                "" | "true" | "false" | "yes" | "no" | "on" | "off" | "1" | "0"
            ),
            k if k.starts_with("filter.lfs.") => {
                !value.is_empty() && !value.starts_with("git-lfs ")
            }
            _ => !value.is_empty(),
        }
    };
    Ok(set.stdout.split(|b| *b == 0).any(program))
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
    let writes = ["add ", "reset ", "merge "]
        .iter()
        .any(|v| does.starts_with(v));
    if writes && has_programs(&op, &info.top)? {
        return Ok(false);
    }
    if does.starts_with("merge ") {
        // After the reset it follows, else wherever the work is: a merge
        // drops nothing.
        let there = given("reset --hard ").is_none_or(|on| on == head);
        return Ok(there && !is_ancestor(&op, &info.top, tip, &head)?);
    }
    // What nobody had committed is a commit on top, once that one ran.
    let committed = given("commit ").is_some();
    let on_top = || op.rev(&info.top, &format!("{head}^1^{{commit}}"));
    let in_turn = match committed && !does.starts_with("add ") && !does.starts_with("commit ") {
        true => head != from && on_top()?.as_deref() == Some(from),
        false => head == from,
    };
    if !in_turn {
        return Ok(false);
    }
    if let Some(on) = does.strip_prefix("reset --hard ") {
        let kept = match given("branch ") {
            Some(name) => op.rev(&info.top, &format!("refs/heads/{name}"))? == Some(head.clone()),
            None => true,
        };
        return Ok(kept
            && tracked_changes(&op, &info.top)?.is_empty()
            && in_the_way(&op, &info.top, &head, on)?.is_empty());
    }
    Ok(true)
}

/// The files in the worktree at `top` that git does not know there and the
/// commit `on` has, or has a folder for: a reset writes over them without a
/// word. `head` is the commit checked out.
fn in_the_way(op: &GitOp, top: &Path, head: &str, on: &str) -> Result<Vec<String>, CodeError> {
    let changed = |filter: &str| -> Result<BTreeSet<String>, CodeError> {
        let out = op
            .cmd(top)
            .args(["diff-tree", "-r", "-z", "--name-only", "--no-renames"])
            .args([filter, head, on])
            .raw()?;
        Ok(names(&out).collect())
    };
    let (comes, goes) = (changed("--diff-filter=A")?, changed("--diff-filter=D")?);
    // (Where a file's case alone changes, the one there is the one that goes.)
    let known: BTreeSet<String> = goes.iter().map(|p| p.to_lowercase()).collect();
    let there = |rel: &str| {
        let at = top.join(native(rel));
        let found = std::fs::symlink_metadata(at).ok()?;
        (!known.contains(&rel.to_lowercase())).then_some(found)
    };
    let mut out = BTreeSet::new();
    for path in &comes {
        // A file where one of its folders is to be.
        let mut up = path.as_str();
        while let Some((folder, _)) = up.rsplit_once('/') {
            if there(folder).is_some_and(|m| !m.is_dir()) {
                out.insert(folder.to_string());
            }
            up = folder;
        }
        match there(path) {
            Some(m) if m.is_dir() => {
                let inside = op
                    .cmd(top)
                    .args(["ls-files", "--others", "-z", "--"])
                    .arg(format!(":(literal){path}"))
                    .raw()?;
                out.extend(names(&inside));
            }
            Some(_) => {
                out.insert(path.clone());
            }
            None => {}
        }
    }
    Ok(out.into_iter().collect())
}

/// The names in what git printed with `-z`.
fn names(out: &[u8]) -> impl Iterator<Item = String> + '_ {
    out.split(|b| *b == 0)
        .filter(|n| !n.is_empty())
        .map(|n| String::from_utf8_lossy(n).into_owned())
}

/// Of `files`, whether git would add any: one it does not ignore.
fn any_kept_by_git(op: &GitOp, top: &Path, files: &[String]) -> Result<bool, CodeError> {
    if files.is_empty() {
        return Ok(false);
    }
    let input: String = files.iter().map(|f| format!("{f}\0")).collect();
    let ignored = op
        .cmd(top)
        .args(["check-ignore", "-z", "--stdin"])
        .input(input)
        .output()?;
    let ignored: BTreeSet<String> = names(&ignored.stdout).collect();
    Ok(files.iter().any(|f| !ignored.contains(f)))
}

/// What the commit of what nobody had committed says.
const KEPT_AS: &str = "Kept by Mother Claude: not committed when the next task began";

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
    }
    // Where it is set before the team's code comes in: at its own finished
    // work that stays (the last of it), else at that code.
    let forward = head != target && holds(target, &head)?;
    let mut stays: Option<&String> = None;
    if head != target && !forward && req.how != Bring::Exact {
        for c in req.standing {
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
    }
    let on = stays.map_or(target, String::as_str).to_string();
    // What nobody committed there: files changed, and ones git does not know
    // that what comes in has as well.
    let changed = !req.unmade && !tracked_changes(&op, top)?.is_empty();
    let covered = !req.unmade && {
        let mut files = in_the_way(&op, top, &head, &on)?;
        files.extend(in_the_way(&op, top, &head, target)?);
        any_kept_by_git(&op, top, &files)?
    };
    let loose = changed || covered;
    if loose {
        let what = if covered { "--all" } else { "--update" };
        steps.commands.push(format!("{run}add {what}"));
        steps
            .commands
            .push(format!("{run}commit --no-gpg-sign -m \"{KEPT_AS}\""));
    }
    if forward && !loose && req.how != Bring::Exact {
        steps
            .commands
            .push(format!("{run}merge --ff-only {target}"));
    } else if loose || on != head {
        let kept = !loose
            && (req.unmade
                || holds(&on, &head)?
                || on_another_branch(&op, top, &head, info.sym.as_deref())?);
        if !kept {
            let name = free_name(&op, top, req.keep_as)?;
            steps.commands.push(format!("{run}branch {name}"));
        }
        steps.commands.push(format!("{run}reset --hard {on}"));
    }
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
