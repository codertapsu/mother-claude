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

/// The commit the first of `commands` that does `what` names (its last word).
fn named_by<'a>(commands: &'a [String], what: &str) -> Option<&'a str> {
    let found = commands
        .iter()
        .filter_map(|c| verb_of(c))
        .find_map(|c| c.strip_prefix(what))?;
    found.rsplit(' ').next()
}

/// Whether `command` — one of `commands`, given for the worktree `worktree`
/// as it was at the commit `at` — may run now in `cwd`: there, in its turn,
/// and only while it drops nothing of the role's. A command that no longer
/// turns off the hooks there are, one given for a worktree that has moved on
/// since, or one whose work the worktree holds already, may not.
pub fn may_run(
    git: &GitRunner,
    worktree: &Path,
    cwd: &Path,
    at: &str,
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
    let writes = ["add ", "reset ", "merge ", "cherry-pick "]
        .iter()
        .any(|v| does.starts_with(v));
    if writes && has_programs(&op, &info.top)? {
        return Ok(false);
    }
    let on_top = || op.rev(&info.top, &format!("{head}^1^{{commit}}"));
    let set_to = named_by(commands, "reset --hard ");
    if does.starts_with("merge ") {
        // After the reset it follows, else wherever the work is: a merge
        // drops nothing.
        let there = set_to.is_none_or(|on| on == head);
        let into = does.rsplit(' ').next().unwrap_or_default();
        return Ok(there && !is_ancestor(&op, &info.top, into, &head)?);
    }
    if does.starts_with("cherry-pick ") {
        // On what the reset, and the merge after it, made, and nothing more.
        let Some(on) = set_to else {
            return Ok(false);
        };
        return match named_by(commands, "merge ") {
            Some(into) => Ok(on_top()?.as_deref() == Some(on)
                && is_ancestor(&op, &info.top, into, &head)?
                && !is_ancestor(&op, &info.top, into, on)?),
            None => Ok(head == on),
        };
    }
    // What nobody had committed is a commit on top, once that one ran.
    let committed = named_by(commands, "commit ").is_some();
    let in_turn = match committed && !does.starts_with("add ") && !does.starts_with("commit ") {
        true => head != at && on_top()?.as_deref() == Some(at),
        false => head == at,
    };
    if !in_turn {
        return Ok(false);
    }
    if let Some(on) = does.strip_prefix("reset --hard ") {
        let kept = match named_by(commands, "branch ") {
            Some(name) => op.rev(&info.top, &format!("refs/heads/{name}"))? == Some(head.clone()),
            None => true,
        };
        return Ok(kept
            && tracked_changes(&op, &info.top)?.is_empty()
            && in_the_way(&op, &info.top, &head, on)?.is_empty());
    }
    Ok(true)
}

/// What of `commands`, given for the worktree `folder` as it was at the
/// commit `at`, is left to run there now — also when its role's session ended
/// in the middle of them. `None`: it cannot be told from where the worktree
/// is, as its role went on some other way.
pub fn left_to_run(
    git: &GitRunner,
    folder: &Path,
    at: &str,
    commands: &[String],
) -> Result<Option<Vec<String>>, CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let top = &info.top;
    let Some(head) = info.head.clone() else {
        return Ok(None);
    };
    let after = |what: &str| {
        let does = |c: &String| verb_of(c).is_some_and(|c| c.starts_with(what));
        commands.iter().position(does).map(|n| n + 1)
    };
    let before = op.rev(top, &format!("{head}^1^{{commit}}"))?;
    let set_to = named_by(commands, "reset --hard ");
    let mut next = (head == at).then_some(0);
    if next.is_none() && before.as_deref() == Some(at) {
        // What nobody had committed is: that commit, by what it says.
        let says = || op.cmd(top).args(["log", "-1", "--format=%s", &head]).text();
        if let Some(n) = after("commit ").filter(|_| says().is_ok_and(|s| s.trim() == KEPT_AS)) {
            next = Some(n);
        }
    }
    if next.is_none() && set_to == Some(head.as_str()) {
        next = after("reset ");
    }
    if let (None, Some(into)) = (next, named_by(commands, "merge ")) {
        let on = set_to.unwrap_or(at);
        if before.as_deref() == Some(on)
            && is_ancestor(&op, top, into, &head)?
            && !is_ancestor(&op, top, into, on)?
        {
            next = after("merge ");
        }
    }
    let Some(next) = next else {
        return Ok(None);
    };
    let mut left = Vec::new();
    for c in &commands[next..] {
        // (A branch it made already.)
        if let Some(name) = verb_of(c).and_then(|v| v.strip_prefix("branch ")) {
            if op.rev(top, &format!("refs/heads/{name}"))?.as_deref() == Some(head.as_str()) {
                continue;
            }
        }
        left.push(c.clone());
    }
    Ok(Some(left))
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
#[derive(Clone, Debug, Default)]
pub struct BringUp<'a> {
    /// The commit the task starts from.
    pub target: &'a str,
    pub how: Bring,
    /// Where its role's finished work ended that may not be in the team's
    /// code yet: it stays in the worktree.
    pub standing: &'a [String],
    /// Where its role's other work ended that is not accepted: in review, or
    /// sent back. It never stays under this task, whose merge would bring it
    /// along — but where the target holds it already.
    pub apart: &'a [String],
    /// The team's newest code: what it holds is no other work.
    pub newest: Option<&'a str>,
    /// The role was handed nothing else since this task: what the worktree
    /// holds beyond the target is this task's.
    pub mine: bool,
    /// Where the work of other roles ended, which is theirs to keep: a
    /// worktree that is at one of them (it reviewed that) just leaves it.
    pub theirs: &'a [String],
    /// The branch (its short name) that keeps work that was not taken.
    pub keep_as: &'a str,
    /// The worktree is not made yet: Claude Code will make it at the HEAD
    /// of this folder, with nothing in it but that commit.
    pub unmade: bool,
}

/// How the worktree is to hold the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bring {
    /// With nothing besides but its role's finished work: a new task.
    #[default]
    Clean,
    /// As it is, when it is at the target, or holds it and what the task
    /// itself did since: one that goes on from its own work so far. Else set
    /// to it, without what was done there for others: its line stays its own.
    Held,
    /// As [`Self::Held`], or there is nothing to bring: a task that was given
    /// back with nothing finished goes on where it was, or begins anew.
    Begun,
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
    /// What stays under it besides the target: for a new task the last of
    /// its role's finished work, for one left as it is all the worktree holds.
    pub stays: Option<String>,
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
    if matches!(req.how, Bring::Held | Bring::Begun) {
        if holds(&head, target)? && as_it_is(&op, top, &head, req)? {
            steps.base = Some(target.to_string());
            steps.stays = (head != target).then(|| head.clone());
            return Ok(Some(steps));
        }
        if req.how == Bring::Begun {
            return Ok(None);
        }
    }
    let run = if has_hooks(&op, &info)? {
        NO_HOOKS
    } else {
        "git "
    };
    // Where it is set before the team's code comes in: at its own finished
    // work that stays (the last of it), else at that code.
    let forward = head != target && holds(target, &head)?;
    let mut stays: Option<&String> = None;
    if head != target && !forward && req.how == Bring::Clean {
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
    steps.stays = stays.cloned();
    if !req.unmade {
        if let Some(what) = busy(&info) {
            steps.busy = Some(what);
            return Ok(Some(steps));
        }
    }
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
                || req.theirs.contains(&head)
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

/// Whether a task goes on in the worktree at `head`, which holds its target,
/// as it is: with no work there that is not accepted, and nothing beyond the
/// target but what the task itself left there.
fn as_it_is(op: &GitOp, top: &Path, head: &str, req: &BringUp<'_>) -> Result<bool, CodeError> {
    let known: Vec<&str> = std::iter::once(req.target).chain(req.newest).collect();
    let besides = commits_of(op, top, head, &known, &["rev-list"])?;
    if req.apart.iter().any(|c| besides.contains(c)) {
        return Ok(false);
    }
    // (What a task after it left uncommitted is that one's.)
    Ok(req.mine || head == req.target && (req.unmade || tracked_changes(op, top)?.is_empty()))
}

/// The commits `head` holds and none of `but` does, as `list` lists them.
/// (One of `but` that this repository does not have brings nothing.)
fn commits_of(
    op: &GitOp,
    top: &Path,
    head: &str,
    but: &[&str],
    list: &[&str],
) -> Result<Vec<String>, CodeError> {
    let mut cmd = op.cmd(top).args(list).arg(head);
    for c in but {
        if is_oid(c) && op.rev(top, &format!("{c}^{{commit}}"))?.is_some() {
            cmd = cmd.arg(format!("^{c}"));
        }
    }
    Ok(cmd.text()?.lines().map(str::to_string).collect())
}

/// The commits the work that ended at `head` holds and none of `but` does.
pub fn new_in(
    git: &GitRunner,
    repo: &Path,
    head: &str,
    but: &[&str],
) -> Result<BTreeSet<String>, CodeError> {
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    Ok(commits_of(&op, &top, head, but, &["rev-list"])?
        .into_iter()
        .collect())
}

/// Those of `commits` that the work at `by` holds.
pub fn held_in(
    git: &GitRunner,
    repo: &Path,
    commits: &[String],
    by: &str,
) -> Result<Vec<String>, CodeError> {
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    let mut held = Vec::new();
    for c in commits {
        if is_oid(c) && is_ancestor(&op, &top, c, by)? {
            held.push(c.clone());
        }
    }
    Ok(held)
}

/// What [`move_off`] is asked, of a task's work that ended at `head`.
#[derive(Clone, Debug, Default)]
pub struct MoveOff<'a> {
    pub head: &'a str,
    /// The code it was to start from, and what may stay under that.
    pub tip: &'a str,
    pub stays: Option<&'a str>,
    /// Where the worktree was as the task was handed out: nothing before
    /// that is the task's.
    pub from: &'a str,
    /// The team's newest code: none of it is the task's, and what of it its
    /// role brought in stays in.
    pub newest: Option<&'a str>,
    /// Where the other work ended that it leaves.
    pub apart: &'a [String],
    /// The branch (its short name) that keeps all of it as it is.
    pub keep_as: &'a str,
}

/// The commands that move a task's own commits off other work they were made
/// on, or that was merged into them: all of it is kept on a branch, the
/// worktree is set to what the task may stand on, and its commits — no merge,
/// and nothing that anybody else made — are made there again, in order.
pub fn move_off(
    git: &GitRunner,
    folder: &Path,
    req: &MoveOff<'_>,
) -> Result<Vec<String>, CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let top = &info.top;
    let holds = |a: &str, b: &str| is_ancestor(&op, top, b, a);
    // The last of the team's code its role brought in, which stays in.
    let brought = match req.newest {
        Some(newest) => {
            op.cmd(top)
                .args(["merge-base", req.head, newest])
                .output()?
                .stdout
        }
        None => Vec::new(),
    };
    let brought = String::from_utf8_lossy(&brought).trim().to_string();
    let brought = Some(brought.as_str()).filter(|c| is_oid(c));
    // What it may stand on, without what one of the others holds.
    let mut on: Vec<&str> = Vec::new();
    for c in req.stays.into_iter().chain([req.tip]).chain(brought) {
        let mut spare = !holds(req.head, c)? && c != req.tip;
        for o in &on {
            spare = spare || holds(o, c)?;
        }
        if spare {
            continue;
        }
        let mut left = Vec::new();
        for o in on {
            if !holds(c, o)? {
                left.push(o);
            }
        }
        left.push(c);
        on = left;
    }
    let others = req.apart.iter().map(String::as_str);
    let but: Vec<&str> = (on.iter().copied().chain([req.from]))
        .chain(req.newest)
        .chain(others)
        .collect();
    let list = ["rev-list", "--reverse", "--topo-order", "--no-merges"];
    let own = commits_of(&op, top, req.head, &but, &list)?;
    let run = if has_hooks(&op, &info)? {
        NO_HOOKS
    } else {
        "git "
    };
    let mut commands = Vec::new();
    if !on_another_branch(&op, top, req.head, info.sym.as_deref())? {
        let name = free_name(&op, top, req.keep_as)?;
        commands.push(format!("{run}branch {name}"));
    }
    for (n, c) in on.iter().enumerate() {
        commands.push(match n {
            0 => format!("{run}reset --hard {c}"),
            _ => format!("{run}merge --no-edit {c}"),
        });
    }
    if !own.is_empty() {
        commands.push(format!(
            "{run}cherry-pick --no-gpg-sign --keep-redundant-commits {}",
            own.join(" ")
        ));
    }
    Ok(commands)
}

/// Whether a branch other than `own` (a local one, or a remote's as last
/// fetched) holds `commit`: leaving it loses nothing. Not one of a worktree
/// Claude Code made, which its role moves on as this one does.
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
    let keeps = |r: &str| Some(r) != own && !r.starts_with("refs/heads/worktree-");
    Ok(out.lines().any(|r| keeps(r.trim())))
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
/// a worktree at one of `from` (where it was, what was left under the task):
/// `tip` itself when the work goes on from it, the merge that brought it when
/// the worktree was still as it was — else that one of `from`, so a change
/// made before the merge is never left out. `None`: that work does not hold
/// `tip`.
pub fn came_in(
    git: &GitRunner,
    repo: &Path,
    from: &[&str],
    tip: &str,
    head: &str,
) -> Result<Option<String>, CodeError> {
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    if !is_ancestor(&op, &top, tip, head)? {
        return Ok(None);
    }
    let Some(first) = first_with(&op, &top, tip, head)? else {
        return Ok(Some(tip.to_string()));
    };
    let before = op.rev(&top, &format!("{first}^1"))?;
    let Some(before) = before.filter(|p| p != tip) else {
        return Ok(Some(tip.to_string()));
    };
    if from.contains(&before.as_str()) {
        return Ok(Some(first));
    }
    for f in from {
        if is_ancestor(&op, &top, f, head)? {
            return Ok(Some(f.to_string()));
        }
    }
    Ok(Some(tip.to_string()))
}

/// The first commit of the work that ended at `head`, which holds `tip`, that
/// does: the one that follows it, or merged it. `None`: it is at `tip`.
fn first_with(op: &GitOp, top: &Path, tip: &str, head: &str) -> Result<Option<String>, CodeError> {
    // The work's own line since, oldest first: every later one holds it too.
    let line = op
        .cmd(top)
        .args(["rev-list", "--first-parent", "--reverse"])
        .arg(format!("{tip}..{head}"))
        .text()?;
    let line: Vec<&str> = line.lines().collect();
    let (mut without, mut with) = (0, line.len());
    while without < with {
        let middle = (without + with) / 2;
        match is_ancestor(op, top, tip, line[middle])? {
            true => with = middle,
            false => without = middle + 1,
        }
    }
    Ok(line.get(with).map(|c| c.to_string()))
}
