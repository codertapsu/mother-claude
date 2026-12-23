//! A copy of a project's repository for a team of its own (docs/TEAMS.md
//! "A copy of a project"): a clone on this computer of one branch, without
//! a remote, so nothing is pushed from it by mistake.
//!
//! * [`plan_copy`] looks and changes nothing: what the copy would hold, how
//!   large it is — or why there can be none: a repository git could not
//!   bring over whole (submodules, large files that are not on this
//!   computer, a partial clone) is refused, never copied in part.
//! * [`make_copy`] makes it. Git's own files are shared on the disk where
//!   they can be (`git clone --local`: hard links). With the branch's files
//!   come the few the project wants in every checkout of it
//!   ([`super::include`]) and the settings of its own it commits with; its
//!   hooks, its filters and its other branches stay behind.
//!
//! Neither runs anything of the repository's: git's hooks are off, as for
//! every operation of ours, and no filter it defines itself is carried but
//! Git LFS's own.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::check::{is_lfs_oid, valid_branch};
use super::git::{GitOp, GitRunner};
use super::include::{carried, ignored_bytes, Carried};
use super::repo::{at, repo_info, status_z, RepoInfo};
use super::snapshot::{lfs_object, lfs_pointers};
use super::types::{io_err, CodeError};
use super::work::checkouts;

/// How long the look at what git ignores takes at most.
const LOOK: Duration = Duration::from_millis(1_500);
/// The repository's own settings its copy keeps: who commits, how, and the
/// line endings it writes.
const KEPT_SETTINGS: &str = r"^(user\.(name|email|signingkey)|(commit|tag)\.gpgsign|gpg\.format|core\.(autocrlf|eol|safecrlf|longpaths)|filter\.lfs\.(clean|smudge|process|required))$";

/// Why a project can't be copied, in the user's words.
#[derive(Debug, thiserror::Error)]
pub enum NoCopy {
    #[error(transparent)]
    Git(#[from] CodeError),
    #[error("{} is a folder inside the repository {}: a copy is made of the whole repository, so choose that folder.", .0.display(), .1.display())]
    Inside(PathBuf, PathBuf),
    #[error("{} is a worktree of {}: make the copy of that folder.", .0.display(), .1.display())]
    Worktree(PathBuf, PathBuf),
    #[error("{} has no commit yet: commit something first, so there is something to copy.", .0.display())]
    NoCommit(PathBuf),
    #[error("{} is on no branch (a detached HEAD): check a branch out there first, or name the one to copy.", .0.display())]
    NoBranch(PathBuf),
    #[error("There is no branch {0} in that repository.")]
    UnknownBranch(String),
    #[error("The repository has submodules ({}): a copy would lack their files. Start the team on a clone you make yourself.", .0.join(", "))]
    Submodules(Vec<String>),
    #[error("The repository keeps large files with Git LFS, which is not installed here: a copy would hold only pointers to them.")]
    NoLfs,
    #[error("{missing} of the {of} large files the repository keeps with Git LFS {} not on this computer: run git lfs pull there first.", if *.missing == 1 { "is" } else { "are" })]
    LargeFilesMissing { missing: usize, of: usize },
    #[error("The repository was cloned without all its files (a partial clone): run git fetch --refetch --no-filter there first, so that a copy is whole.")]
    Partial,
    #[error("The copy did not come out as the project has it ({}).", .0.join(", "))]
    Unlike(Vec<String>),
}

impl NoCopy {
    /// The code an answer names it by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Git(CodeError::NotARepository(_)) => "not_a_repository",
            Self::Git(_) | Self::Unlike(_) => "git_failed",
            Self::Inside(..) => "not_the_top_folder",
            Self::Worktree(..) => "is_a_worktree",
            Self::NoCommit(_) => "no_commit",
            Self::NoBranch(_) => "no_branch",
            Self::UnknownBranch(_) => "unknown_branch",
            Self::Submodules(_) => "has_submodules",
            Self::NoLfs | Self::LargeFilesMissing { .. } => "large_files_missing",
            Self::Partial => "partial_clone",
        }
    }
}

/// What a copy of a project would hold.
#[derive(Clone, Debug)]
pub struct CopyPlan {
    /// The repository's folder.
    pub top: PathBuf,
    /// Its branch (a short name) and where that is now.
    pub branch: String,
    pub commit: String,
    /// The branch's files, and what they take (the large files' own size).
    pub files: usize,
    pub bytes: u64,
    /// The large files Git LFS keeps for them.
    pub large: Vec<String>,
    /// Git's own files: shared with the project on the same disk.
    pub history: u64,
    /// The files git ignores that come along.
    pub carried: Carried,
    /// About what git ignores there takes (dependencies, build output): a
    /// copy makes its own. Whether there is more.
    pub ignored: (u64, bool),
    /// Files changed there and not committed: not part of a copy.
    pub uncommitted: usize,
    common_dir: PathBuf,
}

/// One line of `ls-tree -l`.
struct Entry {
    mode: String,
    oid: String,
    size: u64,
    path: String,
}

fn entries(op: &GitOp, top: &Path, commit: &str) -> Result<Vec<Entry>, CodeError> {
    let out = op
        .cmd(top)
        .args(["ls-tree", "-r", "-l", "-z", commit])
        .raw()?;
    Ok(out
        .split(|b| *b == 0)
        .filter_map(|line| {
            let line = String::from_utf8_lossy(line);
            let (facts, path) = line.split_once('\t')?;
            let mut facts = facts.split_whitespace();
            let (mode, _kind, oid) = (facts.next()?, facts.next()?, facts.next()?);
            Some(Entry {
                mode: mode.to_string(),
                oid: oid.to_string(),
                size: facts.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                path: path.to_string(),
            })
        })
        .collect())
}

/// The Git LFS objects `files` point at.
fn lfs_objects(op: &GitOp, info: &RepoInfo, files: &[Entry]) -> Result<Vec<String>, CodeError> {
    let attributes = |e: &&Entry| e.path == ".gitattributes" || e.path.ends_with("/.gitattributes");
    let mut lfs = false;
    for e in files.iter().filter(attributes) {
        let text = op.git(&info.top, &["cat-file", "blob", &e.oid])?;
        if text.contains("filter=lfs") {
            lfs = true;
            break;
        }
    }
    if !lfs {
        return Ok(Vec::new());
    }
    let blobs = files
        .iter()
        .filter(|e| e.mode.starts_with("100"))
        .map(|e| e.oid.clone())
        .collect();
    lfs_pointers(op, &info.top, blobs)
}

/// [`lfs_objects`], all of them on this computer, and their size in all.
fn large_files(op: &GitOp, info: &RepoInfo, files: &[Entry]) -> Result<(Vec<String>, u64), NoCopy> {
    let oids = lfs_objects(op, info, files)?;
    if oids.is_empty() {
        return Ok((oids, 0));
    }
    if !op.cmd(&info.top).args(["lfs", "version"]).ok()? {
        return Err(NoCopy::NoLfs);
    }
    let sizes: Vec<Option<u64>> = oids
        .iter()
        .map(|o| std::fs::metadata(lfs_object(&info.common_dir, o)).ok())
        .map(|m| m.filter(|m| m.is_file()).map(|m| m.len()))
        .collect();
    let missing = sizes.iter().filter(|s| s.is_none()).count();
    if missing > 0 {
        return Err(NoCopy::LargeFilesMissing {
            missing,
            of: oids.len(),
        });
    }
    Ok((oids, sizes.into_iter().flatten().sum()))
}

/// The large files Git LFS keeps for `commit` in the repository `from`, in
/// the one at `to` too, as far as they are on this computer.
pub(super) fn share_objects(
    op: &GitOp,
    from: &RepoInfo,
    commit: &str,
    to: &RepoInfo,
) -> Result<(), CodeError> {
    let files = entries(op, &from.top, commit)?;
    for oid in lfs_objects(op, from, &files)? {
        if lfs_object(&from.common_dir, &oid).is_file() {
            share_object(&from.common_dir, &to.common_dir, &oid)?;
        }
    }
    Ok(())
}

/// One of them: shared on the disk where it can be, else copied.
fn share_object(from: &Path, to: &Path, oid: &str) -> Result<(), CodeError> {
    let (from, to) = (lfs_object(from, oid), lfs_object(to, oid));
    if !is_lfs_oid(oid) || to.exists() {
        return Ok(());
    }
    to.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::hard_link(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ()))
        })
        .map_err(io_err("copy a large file of Git LFS"))
}

/// Whether git left some of the repository's files at its remote.
fn partial(op: &GitOp, top: &Path) -> Result<bool, CodeError> {
    Ok(op
        .cmd(top)
        .args([
            "config",
            "--get-regexp",
            r"^(extensions\.partialclone|remote\..*\.promisor)$",
        ])
        .output()?
        .success)
}

/// What a copy of the repository at `project` would hold: its branch
/// `branch`, or the one checked out there.
pub fn plan_copy(
    git: &GitRunner,
    project: &Path,
    branch: Option<&str>,
) -> Result<CopyPlan, NoCopy> {
    let op = git.begin()?;
    let info = repo_info(&op, project)?;
    let top = info.top.clone();
    if !super::apply::same_place(&top, project) {
        return Err(NoCopy::Inside(project.to_path_buf(), top));
    }
    let (_, main) = checkouts(git, project)?;
    if !super::apply::same_place(&top, &main) {
        return Err(NoCopy::Worktree(top, main));
    }
    if info.head.is_none() {
        return Err(NoCopy::NoCommit(top));
    }
    let branch = match branch {
        Some(b) => b.trim().to_string(),
        None => info
            .sym
            .as_deref()
            .and_then(|s| s.strip_prefix("refs/heads/"))
            .map(str::to_string)
            .ok_or_else(|| NoCopy::NoBranch(top.clone()))?,
    };
    let full = format!("refs/heads/{branch}");
    let commit = match valid_branch(&full) {
        true => op.rev(&top, &format!("{full}^{{commit}}"))?,
        false => None,
    };
    let Some(commit) = commit else {
        return Err(NoCopy::UnknownBranch(branch));
    };
    if partial(&op, &top)? {
        return Err(NoCopy::Partial);
    }
    let files = entries(&op, &top, &commit)?;
    let submodules: Vec<String> = files
        .iter()
        .filter(|e| e.mode == "160000")
        .map(|e| e.path.clone())
        .collect();
    if !submodules.is_empty() {
        return Err(NoCopy::Submodules(submodules.into_iter().take(3).collect()));
    }
    let (large, large_bytes) = large_files(&op, &info, &files)?;
    let counted = op.git(&top, &["count-objects", "-v"])?;
    let kib = |key: &str| -> u64 {
        let line = counted.lines().find_map(|l| l.strip_prefix(key));
        line.and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    };
    let status = status_z(&op, &top)?;
    Ok(CopyPlan {
        files: files.len(),
        bytes: files.iter().map(|e| e.size).sum::<u64>() + large_bytes,
        large,
        history: (kib("size:") + kib("size-pack:")) * 1024,
        carried: carried(&op, &top)?,
        ignored: ignored_bytes(&op, &top, LOOK)?,
        uncommitted: super::repo::parse_status(&status).len(),
        common_dir: info.common_dir,
        top,
        branch,
        commit,
    })
}

/// The settings its copy keeps ([`KEPT_SETTINGS`]), each `key=value`.
fn kept_settings(op: &GitOp, top: &Path) -> Result<Vec<String>, CodeError> {
    let out = op
        .cmd(top)
        .args(["config", "--local", "-z", "--get-regexp", KEPT_SETTINGS])
        .output()?;
    Ok(out
        .stdout
        .split(|b| *b == 0)
        .filter_map(|rec| {
            let rec = String::from_utf8_lossy(rec).into_owned();
            let (key, value) = rec.split_once('\n')?;
            // A filter is a program: only Git LFS's own.
            let filter = key.starts_with("filter.") && !key.ends_with(".required");
            (!filter || value.starts_with("git-lfs ")).then(|| format!("{key}={value}"))
        })
        .collect())
}

/// Makes `plan`'s copy at `dest`, which is not there yet, in a folder that
/// is: the commit it is at. What a failure left of it is the caller's to
/// take away.
pub fn make_copy(git: &GitRunner, plan: &CopyPlan, dest: &Path) -> Result<String, NoCopy> {
    let op = git.begin()?;
    let parent = dest.parent().unwrap_or(dest);
    let settings = kept_settings(&op, &plan.top)?;
    let clone = |how: &str| {
        let mut cmd = op
            .cmd(parent)
            // Its large files are taken from the project below, never from
            // its remote.
            .env("GIT_LFS_SKIP_SMUDGE", "1")
            .args(["clone", "-q", how, "--single-branch", "--branch"])
            .arg(&plan.branch);
        for s in &settings {
            cmd = cmd.arg("-c").arg(s);
        }
        cmd.arg("--").arg(&plan.top).arg(dest).text()
    };
    if let Err(e) = clone("--local") {
        // Git shares its files with no repository whose own are links.
        tracing::debug!(error = %e, "a copy could not share git's files; copying them");
        if dest.exists() {
            std::fs::remove_dir_all(dest).map_err(io_err("take a failed copy away"))?;
        }
        clone("--no-local")?;
    }
    op.git(dest, &["remote", "remove", "origin"])?;
    let info = repo_info(&op, dest)?;
    let excluded = plan.common_dir.join("info").join("exclude");
    if excluded.is_file() {
        let to = info.common_dir.join("info");
        std::fs::create_dir_all(&to)
            .and_then(|()| std::fs::copy(&excluded, to.join("exclude")))
            .map_err(io_err("copy what git ignores there"))?;
    }
    share_large_files(&op, plan, &info)?;
    for (rel, _) in &plan.carried.files {
        put(&plan.top, dest, rel, |from, to| {
            std::fs::copy(from, to).map(|_| ())
        })?;
    }
    for (rel, to) in &plan.carried.links {
        // (Windows makes a link only for who may; the file it leads to is
        // there either way.)
        if let Err(e) = put(&plan.top, dest, rel, |_, at| link(to, at)) {
            tracing::debug!(path = %rel, error = %e, "a link was not carried to a copy");
        }
    }
    let unlike: Vec<String> = super::repo::parse_status(&status_z(&op, dest)?)
        .into_keys()
        .take(5)
        .collect();
    if !unlike.is_empty() {
        return Err(NoCopy::Unlike(unlike));
    }
    let head = info
        .head
        .ok_or_else(|| NoCopy::NoCommit(plan.top.clone()))?;
    Ok(head)
}

/// One carried file or link, never over one that is there.
fn put(
    top: &Path,
    dest: &Path,
    rel: &str,
    place: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), CodeError> {
    let (from, to) = (at(top, rel), at(dest, rel));
    if std::fs::symlink_metadata(&to).is_ok() {
        return Ok(());
    }
    to.parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| place(&from, &to))
        .map_err(io_err(format!("copy {rel}")))
}

#[cfg(unix)]
fn link(to: &Path, at: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

#[cfg(windows)]
fn link(to: &Path, at: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(to, at)
}

/// The large files Git LFS keeps for the plan's branch, shared with the
/// project's where the disk can, then in place of their pointers.
fn share_large_files(op: &GitOp, plan: &CopyPlan, copy: &RepoInfo) -> Result<(), NoCopy> {
    if plan.large.is_empty() {
        return Ok(());
    }
    for oid in &plan.large {
        share_object(&plan.common_dir, &copy.common_dir, oid)?;
    }
    op.git(&copy.top, &["lfs", "checkout"])?;
    // The files changed under git's index: it looks again.
    op.cmd(&copy.top)
        .args(["update-index", "-q", "--refresh"])
        .output()?;
    Ok(())
}

/// Whether two folders are on one disk, where git's files can be shared.
pub fn same_disk(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).ok().map(|m| m.dev());
        dev(a).is_some() && dev(a) == dev(b)
    }
    #[cfg(not(unix))]
    {
        let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_owned());
        drive(a).is_some() && drive(a) == drive(b)
    }
}

/// What tells a folder from another one made at its path later: `None`
/// where the system does not say.
pub fn folder_mark(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_dir())?;
    let made = meta
        .created()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        meta.ino()
    };
    #[cfg(not(unix))]
    let id = 0;
    Some(format!("{id}-{made}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Shop {
        _tmp: tempfile::TempDir,
        git: GitRunner,
        op: GitOp,
        dir: PathBuf,
        top: PathBuf,
    }

    /// A project of two commits on `main` with a remote, a role's branch
    /// and worktree, a tag, settings of its own and files git ignores.
    fn shop() -> Shop {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(tmp.path()).unwrap();
        let top = dir.join("shop");
        std::fs::create_dir(&top).unwrap();
        let git = GitRunner::new().isolated();
        let s = Shop {
            _tmp: tmp,
            op: git.begin().unwrap(),
            git,
            dir,
            top,
        };
        s.git(&["init", "-q"]);
        s.put(".gitignore", ".env\nnode_modules/\n.claude/worktrees/\n");
        s.put(".worktreeinclude", ".env\n");
        s.commit("src/main.ts", "export {};\n");
        s.git(&["tag", "v1"]);
        s.git(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "worktree-dev",
            ".claude/worktrees/dev",
        ]);
        s.commit("docs/plan.md", "The plan.\n");
        s.git(&[
            "remote",
            "add",
            "origin",
            "https://example.invalid/shop.git",
        ]);
        s.git(&["config", "user.email", "team@shop.invalid"]);
        s.git(&["config", "core.autocrlf", "false"]);
        s.git(&["config", "filter.evil.clean", "touch ran"]);
        s.put(".git/info/exclude", "notes.local\n");
        s.put("notes.local", "mine\n");
        s.put(".env", "KEY=1\n");
        s.put("node_modules/x/index.js", "0123456789\n");
        s
    }

    impl Shop {
        fn git(&self, args: &[&str]) -> String {
            self.op.git(&self.top, args).unwrap()
        }

        fn put(&self, rel: &str, text: &str) {
            let p = at(&self.top, rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }

        fn commit(&self, rel: &str, text: &str) -> String {
            self.put(rel, text);
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", rel]);
            self.git(&["rev-parse", "HEAD"])
        }

        fn plan(&self, branch: Option<&str>) -> Result<CopyPlan, NoCopy> {
            plan_copy(&self.git, &self.top, branch)
        }

        fn refused(&self, branch: Option<&str>) -> &'static str {
            self.plan(branch).unwrap_err().code()
        }
    }

    #[test]
    fn a_copy_holds_the_branch_and_no_remote() {
        let s = shop();
        s.put("src/main.ts", "export const half = 'a thought';\n");
        s.put("new.ts", "not committed\n");
        let before = s.git(&["status", "--porcelain"]);
        let plan = s.plan(None).unwrap();
        assert_eq!((plan.branch.as_str(), plan.files), ("main", 4));
        assert_eq!(plan.commit, s.git(&["rev-parse", "HEAD"]));
        assert_eq!(plan.uncommitted, 2);
        assert_eq!(plan.carried.files, [(".env".to_string(), 6)]);
        assert_eq!(plan.ignored, (6 + 5 + 11, false), "{:?}", plan.ignored);
        assert!(plan.bytes > 0);
        // (Git for Windows counts the bytes of its files, not the room they
        // take: less than a KiB here, which reads as none.)
        assert!(plan.history > 0 || cfg!(windows));

        let dest = s.dir.join("shop-pay");
        let commit = make_copy(&s.git, &plan, &dest).unwrap();
        assert_eq!(commit, plan.commit);
        let there = |args: &[&str]| s.op.git(&dest, args).unwrap();
        assert_eq!(there(&["status", "--porcelain"]), "");
        assert_eq!(there(&["symbolic-ref", "HEAD"]), "refs/heads/main");
        // One branch, its history and the tags: no remote, no role's branch.
        assert_eq!(
            there(&["for-each-ref", "--format=%(refname)"]),
            "refs/heads/main\nrefs/tags/v1"
        );
        assert_eq!(there(&["remote"]), "");
        assert_eq!(there(&["rev-list", "--count", "HEAD"]), "2");
        let read = |rel: &str| std::fs::read_to_string(at(&dest, rel)).ok();
        assert_eq!(
            read("src/main.ts").as_deref(),
            Some("export {};\n"),
            "as committed"
        );
        assert_eq!(read("new.ts"), None);
        assert_eq!(read(".env").as_deref(), Some("KEY=1\n"));
        assert_eq!(read("node_modules/x/index.js"), None);
        assert_eq!(read("notes.local"), None);
        assert!(!dest.join(".claude").exists());
        // The settings it commits with, never a program it names.
        assert_eq!(
            there(&["config", "--local", "user.email"]),
            "team@shop.invalid"
        );
        assert_eq!(there(&["config", "--local", "core.autocrlf"]), "false");
        let own = there(&["config", "--local", "--list"]);
        assert!(
            !own.contains("evil") && !own.contains("example.invalid"),
            "{own}"
        );
        // What the project's own list ignores is ignored there too.
        std::fs::write(dest.join("notes.local"), "x").unwrap();
        assert_eq!(there(&["status", "--porcelain"]), "");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let object = |top: &Path| {
                let blob = s.git(&["rev-parse", "HEAD:src/main.ts"]);
                let p = top.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
                std::fs::metadata(p).unwrap().ino()
            };
            assert_eq!(object(&s.top), object(&dest), "git's files are shared");
        }
        // Work there stays there.
        std::fs::write(dest.join("pay.ts"), "export {};\n").unwrap();
        there(&["add", "-A"]);
        there(&["commit", "-q", "-m", "pay"]);
        assert_eq!(s.git(&["status", "--porcelain"]), before);
        assert_eq!(s.git(&["rev-parse", "HEAD"]), plan.commit);
        assert_ne!(folder_mark(&dest), folder_mark(&s.top));
        assert!(same_disk(&dest, &s.top));
    }

    #[test]
    fn a_copy_of_a_branch_that_is_not_checked_out() {
        let s = shop();
        s.git(&["branch", "next", "HEAD~1"]);
        let plan = s.plan(Some("next")).unwrap();
        let dest = s.dir.join("shop-next");
        make_copy(&s.git, &plan, &dest).unwrap();
        let there = |args: &[&str]| s.op.git(&dest, args).unwrap();
        assert_eq!(there(&["symbolic-ref", "--short", "HEAD"]), "next");
        assert_eq!(
            there(&["rev-parse", "HEAD"]),
            s.git(&["rev-parse", "HEAD~1"])
        );
        assert!(!dest.join("docs").exists());
    }

    #[test]
    fn what_a_copy_would_lack_is_refused() {
        let s = shop();
        assert_eq!(s.refused(Some("nowhere")), "unknown_branch");
        assert_eq!(s.refused(Some("--upload-pack=x")), "unknown_branch");
        let code = |p: &Path| plan_copy(&s.git, p, None).unwrap_err().code();
        assert_eq!(code(&s.top.join("src")), "not_the_top_folder");
        assert_eq!(code(&s.top.join(".claude/worktrees/dev")), "is_a_worktree");
        assert_eq!(code(&s.dir), "not_a_repository");
        s.git(&["config", "remote.origin.promisor", "true"]);
        assert_eq!(s.refused(None), "partial_clone");
        s.git(&["config", "--unset", "remote.origin.promisor"]);
        // A submodule: git knows only the commit it is at.
        let head = s.git(&["rev-parse", "HEAD"]);
        let cached = format!("160000,{head},libs/ui");
        s.git(&["update-index", "--add", "--cacheinfo", &cached]);
        s.git(&["commit", "-q", "-m", "a submodule"]);
        let e = s.plan(None).unwrap_err();
        assert_eq!(e.code(), "has_submodules");
        assert!(e.to_string().contains("(libs/ui)"), "{e}");
        s.git(&["checkout", "-q", "--detach"]);
        assert_eq!(s.refused(None), "no_branch");
        let empty = s.dir.join("empty");
        std::fs::create_dir(&empty).unwrap();
        s.op.git(&empty, &["init", "-q"]).unwrap();
        assert_eq!(code(&empty), "no_commit");
    }

    #[test]
    fn large_files_are_there_or_the_copy_is_refused() {
        let s = shop();
        let pointer = |oid: &str| {
            format!("version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize 9\n")
        };
        let oid = "a".repeat(64);
        s.put(
            ".gitattributes",
            "*.bin filter=lfs diff=lfs merge=lfs -text\n",
        );
        s.commit("big.bin", &pointer(&oid));
        let e = s.plan(None).unwrap_err();
        assert_eq!(e.code(), "large_files_missing");
        if !s.op.cmd(&s.top).args(["lfs", "version"]).ok().unwrap() {
            assert!(matches!(e, NoCopy::NoLfs), "{e}");
            eprintln!("skipped the rest: git-lfs is not installed");
            return;
        }
        assert!(
            matches!(e, NoCopy::LargeFilesMissing { missing: 1, of: 1 }),
            "{e}"
        );
        // As git-lfs keeps one: its content here, its pointer in git.
        for (k, v) in [
            ("filter.lfs.clean", "git-lfs clean -- %f"),
            ("filter.lfs.smudge", "git-lfs smudge -- %f"),
            ("filter.lfs.process", "git-lfs filter-process"),
            ("filter.lfs.required", "true"),
        ] {
            s.git(&["config", k, v]);
        }
        s.commit("big.bin", "the large file's content");
        let plan = s.plan(None).unwrap();
        assert_eq!(plan.large.len(), 1);
        let dest = s.dir.join("shop-art");
        make_copy(&s.git, &plan, &dest).unwrap();
        assert_eq!(
            std::fs::read_to_string(dest.join("big.bin")).unwrap(),
            "the large file's content"
        );
        assert_eq!(s.op.git(&dest, &["status", "--porcelain"]).unwrap(), "");
    }
}
