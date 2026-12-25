//! A run's work folder, git's half (docs/PLAN-MACHINES.md Phase 4, decision
//! 1): a kept `git worktree` of this computer's own checkout of a project,
//! set to the snapshot another computer sent before each run — its tracked
//! and untracked files as the snapshot holds them, the files git ignores
//! (`target/`, `node_modules/`, caches) left where they are, so a build
//! there picks up where the last one stopped.
//!
//! The user's checkout is never touched: its working tree, index, HEAD and
//! branches stay as they are. Its `.git` gains what any worktree and fetch
//! add — the worktree's admin folder, the snapshot's objects and its refs
//! under `refs/mother-claude/moves/<work>/…` — and every git call runs the
//! one way this module allows ([`super::GitRunner`]: argv only, hooks never
//! run).

use std::path::{Path, PathBuf};

use super::apply::{fetch_into, install_lfs, load_meta, same_place};
use super::check::is_oid;
use super::git::{trim_text, GitOp, GitRunner};
use super::repo::{busy, native, repo_info, unmerged, RepoInfo};
use super::types::{io_err, CodeError, SnapshotMeta};

/// The top of the working tree `path` is in.
pub fn top_of(git: &GitRunner, path: &Path) -> Result<PathBuf, CodeError> {
    let op = git.begin()?;
    Ok(repo_info(&op, path)?.top)
}

/// The top of the working tree `path` is in, and the main checkout of its
/// repository: the same, unless that working tree is a linked worktree.
pub fn checkouts(git: &GitRunner, path: &Path) -> Result<(PathBuf, PathBuf), CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, path)?;
    if same_place(&info.git_dir, &info.common_dir) {
        return Ok((info.top.clone(), info.top));
    }
    // The main one is listed first; a bare repository has none. (A git that
    // does not know `-z` there lists nothing.)
    let out = op
        .cmd(&info.top)
        .args(["worktree", "list", "--porcelain", "-z"])
        .output()?;
    let first: Vec<String> = out
        .stdout
        .split(|b| *b == 0)
        .take_while(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).into_owned())
        .collect();
    let bare = first.iter().any(|l| l == "bare");
    let main = first
        .iter()
        .find_map(|l| l.strip_prefix("worktree "))
        .map(native)
        .filter(|m| !bare && m.is_dir());
    Ok((info.top.clone(), main.unwrap_or(info.top)))
}

/// The commit HEAD is at in the working tree `path` is in; none on an
/// unborn branch.
pub fn head_of(git: &GitRunner, path: &Path) -> Result<Option<String>, CodeError> {
    let op = git.begin()?;
    Ok(repo_info(&op, path)?.head)
}

/// What [`fetch_snapshot`] brought in.
#[derive(Clone, Debug)]
pub struct Fetched {
    pub meta: SnapshotMeta,
    /// Git LFS objects the snapshot carried, newly installed here.
    pub lfs_installed: usize,
}

/// The snapshot in `in_dir` (`code/meta.json`'s folder: the record and its
/// bundle, from another computer) fetched into the repository at `repo`
/// under its refs and checked against its record, and the Git LFS objects
/// it carried installed. `work` is the snapshot's "session": the work
/// folder's id, which the record must name.
pub fn fetch_snapshot(
    git: &GitRunner,
    repo: &Path,
    in_dir: &Path,
    work: &str,
) -> Result<Fetched, CodeError> {
    let op = git.begin()?;
    let meta = load_meta(in_dir)?;
    if meta.session != work {
        return Err(CodeError::WrongSession);
    }
    let info = repo_info(&op, repo)?;
    fetch_into(&op, &info.top, in_dir, &meta, None, false)?;
    let lfs_installed = install_lfs(&info, in_dir, &meta)?;
    Ok(Fetched {
        meta,
        lfs_installed,
    })
}

/// The commit a worktree is set to for the snapshot `meta`: the commit it
/// was made of when it adds nothing to it — the source's own history then,
/// with no commit of a snapshot in it — else the snapshot.
pub fn commit_of(git: &GitRunner, repo: &Path, meta: &SnapshotMeta) -> Result<String, CodeError> {
    let Some(base) = &meta.base else {
        return Ok(meta.snap.clone());
    };
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    let tree = op.rev(&top, &format!("{base}^{{tree}}"))?;
    Ok(match tree.as_ref() == Some(&meta.wt_tree) {
        true => base.clone(),
        false => meta.snap.clone(),
    })
}

/// What [`reset_work_tree`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkTree {
    /// The worktree was made now (it was missing, or not one of `repo`).
    pub made: bool,
    /// The commit it holds.
    pub head: String,
}

/// The work folder `folder` set to the commit `snap`: made a detached
/// worktree of the repository at `repo` when it is none (missing, emptied,
/// or a folder that is not one of `repo`'s worktrees: ours to make again),
/// then reset to the commit — every file the snapshot holds as it holds it,
/// untracked files it does not hold removed — keeping the files git
/// ignores. Submodules are not followed. Whatever ran there before has
/// ended: a branch it checked out stays where it is, and nothing it left
/// half done or locked is in the way.
pub fn reset_work_tree(
    git: &GitRunner,
    repo: &Path,
    folder: &Path,
    snap: &str,
) -> Result<WorkTree, CodeError> {
    if !is_oid(snap) {
        return Err(CodeError::Invalid {
            what: "snapshot",
            value: snap.to_string(),
        });
    }
    let op = git.begin()?;
    let info = repo_info(&op, repo)?;
    let made = ensure_worktree(&op, &info, folder, snap)?;
    if !made {
        clear_locks(&op, folder)?;
        off_its_branch(&op, folder, snap)?;
    }
    op.cmd(folder)
        .args(["reset", "-q", "--hard", "--no-recurse-submodules", snap])
        .raw()?;
    // Untracked files the snapshot does not hold go; ignored ones stay.
    op.cmd(folder).args(["clean", "-f", "-d", "-q"]).raw()?;
    if !made {
        forget_half_done(&op, folder)?;
    }
    Ok(WorkTree {
        made,
        head: snap.to_string(),
    })
}

/// What is half done in the worktree or checkout at `folder`, in words ("a
/// merge"): it holds no work to take until somebody ended that. `None`:
/// nothing.
pub fn half_done(git: &GitRunner, folder: &Path) -> Result<Option<&'static str>, CodeError> {
    let op = git.begin()?;
    under_way(&op, &repo_info(&op, folder)?)
}

/// [`half_done`], in a repository read already. (A rebase picks commits, and
/// so may look like a cherry-pick too.)
pub(super) fn under_way(op: &GitOp, info: &RepoInfo) -> Result<Option<&'static str>, CodeError> {
    let rebase = |d: &str| info.git_dir.join(d).is_dir();
    if rebase("rebase-merge") || rebase("rebase-apply") {
        return Ok(Some("a rebase"));
    }
    Ok(match busy(info).as_deref() {
        Some("CHERRY_PICK_HEAD") => Some("a cherry-pick"),
        Some("REVERT_HEAD") => Some("a revert"),
        Some("BISECT_LOG") => Some("a bisect"),
        Some(_) => Some("a merge"),
        None => unmerged(op, &info.top)?.then_some("a merge"),
    })
}

/// End what is half done in the worktree `folder`, one of ours whose work is
/// taken as it stands: a rebase goes back to the commits it began with, a
/// bisect to where it came from, and of a merge, a cherry-pick or a revert
/// the files stay as they are, conflicts and all. What it was, if anything.
pub fn end_half_done(git: &GitRunner, folder: &Path) -> Result<Option<&'static str>, CodeError> {
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let Some(what) = under_way(&op, &info)? else {
        return Ok(None);
    };
    let patches = info.git_dir.join("rebase-apply").join("applying").exists();
    let back: Option<[&str; 2]> = match what {
        "a rebase" if patches => Some(["am", "--abort"]),
        "a rebase" => Some(["rebase", "--abort"]),
        "a bisect" => Some(["bisect", "reset"]),
        _ => None,
    };
    if let Some(back) = back {
        // (Files in its way: it stays where it is.)
        if !op.cmd(folder).args(back).output()?.success {
            forget_half_done(&op, folder)?;
        }
    }
    op.cmd(folder).args(["reset", "-q"]).raw()?;
    Ok(Some(what))
}

/// How long a lock another git may still hold is waited for.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Take away the locks a git that was killed (with the run it was part of,
/// or by a power loss) left in the worktree `folder`: they would stand in
/// the way of every later one.
fn clear_locks(op: &GitOp, folder: &Path) -> Result<(), CodeError> {
    let dir = repo_info(op, folder)?.git_dir;
    let locks = ["index.lock", "HEAD.lock"].map(|l| dir.join(l));
    let since = std::time::Instant::now();
    while locks.iter().any(|l| l.exists()) && since.elapsed() < LOCK_WAIT {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for lock in locks.iter().filter(|l| l.exists()) {
        tracing::warn!(lock = %lock.display(), "a git lock left behind in a work folder is taken away");
        std::fs::remove_file(lock).map_err(io_err(format!("remove {}", lock.display())))?;
    }
    Ok(())
}

/// The worktree `folder` on no branch, at the commit it is at (`snap`
/// before a first one). What ran there may have checked out one of the
/// repository's own — the user's —, and a reset would move it.
fn off_its_branch(op: &GitOp, folder: &Path, snap: &str) -> Result<(), CodeError> {
    let on = op
        .cmd(folder)
        .args(["symbolic-ref", "-q", "HEAD"])
        .output()?;
    if !on.success {
        return Ok(());
    }
    let at = op.rev(folder, "HEAD^{commit}")?;
    op.cmd(folder)
        .args(["update-ref", "--no-deref", "HEAD"])
        .arg(at.as_deref().unwrap_or(snap))
        .raw()?;
    Ok(())
}

/// Forget a rebase, a series of patches or a bisect left half done in the
/// worktree `folder`: a reset ends a merge, not these.
fn forget_half_done(op: &GitOp, folder: &Path) -> Result<(), CodeError> {
    let dir = repo_info(op, folder)?.git_dir;
    for state in ["rebase-merge", "rebase-apply"].map(|s| dir.join(s)) {
        if state.is_dir() {
            std::fs::remove_dir_all(&state)
                .map_err(io_err(format!("remove {}", state.display())))?;
        }
    }
    if dir.join("BISECT_LOG").exists() {
        op.cmd(folder).args(["bisect", "reset", "HEAD"]).raw()?;
    }
    Ok(())
}

/// Have the repository at `top` forget its worktree at `folder`, whose
/// folder is gone: that one alone. (A prune would forget the user's on a
/// drive that is not here at the moment as well.)
pub(super) fn forget_worktree(op: &GitOp, top: &Path, folder: &Path) -> Result<(), CodeError> {
    // Git keeps the path with its links resolved, which a folder that is
    // gone cannot be: the nearest one above it that is there.
    let mut above = folder;
    let mut below = Vec::new();
    let real = loop {
        if let Ok(real) = dunce::canonicalize(above) {
            break below.iter().rev().fold(real, |p: PathBuf, c| p.join(c));
        }
        match (above.parent(), above.file_name()) {
            (Some(up), Some(name)) => {
                below.push(name.to_os_string());
                above = up;
            }
            _ => break folder.to_path_buf(),
        }
    };
    let listed = op
        .cmd(top)
        .args(["worktree", "list", "--porcelain", "-z"])
        .raw()?;
    for field in listed.split(|b| *b == 0) {
        let line = String::from_utf8_lossy(field);
        let Some(named) = line.strip_prefix("worktree ") else {
            continue;
        };
        let at = native(named);
        if (at == real || at == folder) && !at.exists() {
            // By the name git has for it: with the folders above it gone as
            // well, it knows no other (on Windows, not even that name with
            // backslashes).
            op.cmd(top)
                .args(["worktree", "remove", "--force", "--force", named])
                .raw()?;
        }
    }
    Ok(())
}

/// The work folder `folder` gone: unregistered from the repository at
/// `repo` when it is one of its worktrees (`git worktree remove`, whatever
/// it holds: it is ours), then deleted. A repository that is gone leaves
/// only the folder to delete; the repository's other worktrees are never
/// touched (no prune).
pub fn remove_work_tree(git: &GitRunner, repo: &Path, folder: &Path) -> Result<(), CodeError> {
    let op = git.begin()?;
    let info = match repo_info(&op, repo) {
        Ok(i) => Some(i),
        Err(CodeError::NotARepository(_)) => None,
        Err(e) => return Err(e),
    };
    if let Some(info) = &info {
        if folder.exists() && is_worktree_of(&op, info, folder)? {
            op.cmd(&info.top)
                .args(["worktree", "remove", "--force", "--force"])
                .arg(folder)
                .raw()?;
        }
    }
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(io_err(format!("remove {}", folder.display())))?;
    }
    if let Some(info) = &info {
        forget_worktree(&op, &info.top, folder)?;
    }
    Ok(())
}

/// Whether `folder` is a worktree of `info`'s repository (its own `.git`
/// file, naming that repository's common folder).
pub(super) fn is_worktree_of(
    op: &GitOp,
    info: &RepoInfo,
    folder: &Path,
) -> Result<bool, CodeError> {
    if !folder.join(".git").is_file() {
        return Ok(false);
    }
    let out = op
        .cmd(folder)
        .args(["rev-parse", "--show-toplevel", "--git-common-dir"])
        .output()?;
    if !out.success {
        return Ok(false);
    }
    let text = trim_text(&out.stdout);
    let mut lines = text.lines();
    let (Some(top), Some(common)) = (lines.next(), lines.next()) else {
        return Ok(false);
    };
    let top = native(top);
    let common = folder.join(native(common));
    Ok(same_place(&top, folder) && same_place(&common, &info.common_dir))
}

/// `folder` made a worktree of the repository, detached at `snap`, unless
/// it is one already. Answers whether it was made now.
fn ensure_worktree(
    op: &GitOp,
    info: &RepoInfo,
    folder: &Path,
    snap: &str,
) -> Result<bool, CodeError> {
    if is_worktree_of(op, info, folder)? {
        return Ok(false);
    }
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(io_err(format!("clear {}", folder.display())))?;
    }
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent).map_err(io_err(format!("create {}", parent.display())))?;
    }
    // `-f`: a worktree registered at this path whose folder is gone is
    // ours; it is replaced, never another one.
    op.cmd(&info.top)
        .args(["worktree", "add", "-q", "-f", "--detach", "--no-checkout"])
        .arg(folder)
        .arg(snap)
        .raw()?;
    Ok(true)
}
