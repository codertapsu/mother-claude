//! A commit of one repository of this computer given to another one: the
//! application's newest code to the copy a team works in, and what that
//! team hands over back to the application ([`share_commit`]). By the path,
//! never a remote: neither repository knows of the other.

use std::path::Path;

use super::apply::other_worktree_on;
use super::check::{is_oid, valid_branch};
use super::copy::share_objects;
use super::git::{GitOp, GitRunner};
use super::repo::{repo_info, RepoInfo};
use super::task::is_ancestor;
use super::types::CodeError;

/// Where a copy keeps the application's newest code.
pub const APPLICATION_REF: &str = "refs/mother-claude/app";
/// What a commit is called for the moment it is fetched.
const SHARE_REFS: &str = "refs/mother-claude/share";

/// `commit` of the repository at `from`, with its history, in the one at
/// `to` as `name` ([`APPLICATION_REF`], or a branch): fetched there, its Git
/// LFS files with it. Neither one's checkout, index or other refs change. A
/// branch goes forward only, or on from `last`, the commit it was given
/// before: one that somebody has checked out there, or put commits of their
/// own on, is left as it is ([`CodeError::Invalid`]).
pub fn share_commit(
    git: &GitRunner,
    from: &Path,
    commit: &str,
    to: &Path,
    name: &str,
    last: Option<&str>,
) -> Result<(), CodeError> {
    let bad = |what: &'static str, value: &str| CodeError::Invalid {
        what,
        value: value.to_string(),
    };
    if !is_oid(commit) {
        return Err(bad("commit", commit));
    }
    if name != APPLICATION_REF && !valid_branch(name) {
        return Err(bad("branch", name));
    }
    let op = git.begin()?;
    let (from, to) = (repo_info(&op, from)?, repo_info(&op, to)?);
    let taken = to.sym.as_deref() == Some(name) || other_worktree_on(&op, &to.top, name)?.is_some();
    if taken {
        return Err(bad("branch (checked out there)", name));
    }
    let whole = format!("{commit}^{{commit}}");
    if op.rev(&from.top, &whole)?.as_deref() != Some(commit) {
        return Err(bad("commit (not in this repository)", commit));
    }
    let before = op.rev(&to.top, &format!("{name}^{{commit}}"))?;
    if let Some(there) = before.as_deref().filter(|_| name != APPLICATION_REF) {
        // (Commits of somebody's own are not in the repository it is from.)
        let ours = there == commit
            || last == Some(there)
            || op.rev(&from.top, &format!("{there}^{{commit}}"))?.is_some()
                && is_ancestor(&op, &from.top, there, commit)?;
        if !ours {
            return Err(bad("branch (it has commits of its own there)", name));
        }
    }
    if op.rev(&to.top, &whole)?.as_deref() != Some(commit) {
        fetch(&op, &from, commit, &to)?;
    }
    if op.rev(&to.top, &whole)?.as_deref() != Some(commit) {
        return Err(CodeError::FetchMismatch);
    }
    // From what it was as this read it: nobody's commit of this moment goes.
    op.cmd(&to.top)
        .args(["update-ref", name, commit])
        .arg(before.as_deref().unwrap_or(""))
        .raw()?;
    share_objects(&op, &from, commit, &to)
}

/// Where the histories of two commits part, in the repository at `repo`:
/// what `b` brings that `a` lacks starts there. `None`: they share none, or
/// one of them is not there.
pub fn merge_base(
    git: &GitRunner,
    repo: &Path,
    a: &str,
    b: &str,
) -> Result<Option<String>, CodeError> {
    if !is_oid(a) || !is_oid(b) {
        return Ok(None);
    }
    let op = git.begin()?;
    let out = op.cmd(repo).args(["merge-base", a, b]).output()?;
    let base = super::git::trim_text(&out.stdout);
    Ok((out.success && is_oid(&base)).then_some(base))
}

/// A commit of a branch's own line, with the paths it changed there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineCommit {
    pub commit: String,
    pub paths: Vec<String>,
}

/// The commits of a line read at once: the newest.
const LINE_MAX: &str = "500";

/// The commits `tip` has and `since` lacks in the repository at `repo`,
/// newest first, on the branch's own line: a merge is one of them, with all
/// it brought.
pub fn line_since(
    git: &GitRunner,
    repo: &Path,
    since: &str,
    tip: &str,
) -> Result<Vec<LineCommit>, CodeError> {
    for commit in [since, tip] {
        if !is_oid(commit) {
            return Err(CodeError::Invalid {
                what: "commit",
                value: commit.to_string(),
            });
        }
    }
    let op = git.begin()?;
    let info = repo_info(&op, repo)?;
    // (Each commit starts with a character no path has: its paths follow.)
    let out = op
        .cmd(&info.top)
        .args(["log", "--first-parent", "-m", "--name-only", "--no-renames"])
        .args(["--no-ext-diff", "-z", "-n", LINE_MAX, "--format=%x01%H"])
        .arg(format!("{since}..{tip}"))
        .arg("--")
        .text()?;
    let mut line: Vec<LineCommit> = Vec::new();
    for part in out.split('\0') {
        let part = part.strip_prefix('\n').unwrap_or(part);
        if let Some(commit) = part.strip_prefix('\u{1}') {
            line.push(LineCommit {
                commit: commit.trim().to_string(),
                paths: Vec::new(),
            });
        } else if let Some(last) = line.last_mut().filter(|_| !part.is_empty()) {
            last.paths.push(part.to_string());
        }
    }
    Ok(line)
}

/// `commit` of the repository at `from` in the one at `to`, with its
/// history: on no ref of either. (It is named for the fetch: an older git
/// gives no other commit.)
fn fetch(op: &GitOp, from: &RepoInfo, commit: &str, to: &RepoInfo) -> Result<(), CodeError> {
    let there = format!("{SHARE_REFS}/{}", uuid::Uuid::new_v4().simple());
    op.git(&from.top, &["update-ref", &there, commit])?;
    let fetched = op
        .cmd(&to.top)
        .args(["fetch", "-q", "--no-tags", "--no-recurse-submodules"])
        .arg("--no-write-fetch-head")
        .arg(&from.top)
        .arg(&there)
        .text();
    let gone = op.git(&from.top, &["update-ref", "-d", &there]);
    fetched?;
    gone?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(op: &GitOp, dir: &Path) {
        std::fs::create_dir(dir).unwrap();
        op.git(dir, &["init", "-q"]).unwrap();
        commit(op, dir, "a.txt");
    }

    fn commit(op: &GitOp, dir: &Path, name: &str) -> String {
        std::fs::write(dir.join(name), format!("{name}\n")).unwrap();
        op.git(dir, &["add", "-A"]).unwrap();
        op.git(dir, &["commit", "-q", "-m", name]).unwrap();
        op.git(dir, &["rev-parse", "HEAD"]).unwrap()
    }

    #[test]
    fn a_branchs_own_line_says_what_each_commit_and_each_merge_changed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(tmp.path()).unwrap().join("shop");
        let git = GitRunner::new().isolated();
        let op = git.begin().unwrap();
        std::fs::create_dir(&dir).unwrap();
        op.git(&dir, &["init", "-q", "-b", "main"]).unwrap();
        let first = commit(&op, &dir, "a.txt");
        op.git(&dir, &["switch", "-q", "-c", "work"]).unwrap();
        commit(&op, &dir, "one.md");
        // (A name git would quote.)
        commit(&op, &dir, "gi\u{e1} \u{2019}ti\u{1ec1}n.md");
        op.git(&dir, &["mv", "a.txt", "b.txt"]).unwrap();
        op.git(&dir, &["commit", "-q", "-m", "renamed"]).unwrap();
        op.git(&dir, &["switch", "-q", "main"]).unwrap();
        let direct = commit(&op, &dir, "two.md");
        op.git(&dir, &["merge", "-q", "--no-ff", "-m", "merged", "work"])
            .unwrap();
        let merge = op.git(&dir, &["rev-parse", "HEAD"]).unwrap();
        op.git(&dir, &["commit", "-q", "--allow-empty", "-m", "nothing"])
            .unwrap();
        let tip = op.git(&dir, &["rev-parse", "HEAD"]).unwrap();
        let line = line_since(&git, &dir, &first, &tip).unwrap();
        let got: Vec<(&str, Vec<&str>)> = line
            .iter()
            .map(|c| (&*c.commit, c.paths.iter().map(|p| &**p).collect()))
            .collect();
        let brought = vec![
            "a.txt",
            "b.txt",
            "gi\u{e1} \u{2019}ti\u{1ec1}n.md",
            "one.md",
        ];
        assert_eq!(
            got,
            [
                (&*tip, vec![]),
                (&*merge, brought),
                (&*direct, vec!["two.md"])
            ]
        );
        assert_eq!(line_since(&git, &dir, &tip, &tip).unwrap(), []);
        assert!(line_since(&git, &dir, "main", &tip).is_err());
        let gone = "0".repeat(40);
        assert!(line_since(&git, &dir, &gone, &tip).is_err());
    }

    #[test]
    fn a_commit_goes_from_one_repository_to_another_by_its_path() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(tmp.path()).unwrap();
        let git = GitRunner::new().isolated();
        let op = git.begin().unwrap();
        let (shop, pay) = (dir.join("shop"), dir.join("shop-pay"));
        repo(&op, &shop);
        let plan = super::super::plan_copy(&git, &shop, None).unwrap();
        super::super::make_copy(&git, &plan, &pay).unwrap();
        let new = commit(&op, &shop, "contracts.md");
        std::fs::write(pay.join("half.txt"), "a thought\n").unwrap();
        let seen = |dir: &Path| {
            let refs = op.git(dir, &["for-each-ref", "--format=%(refname)"]);
            (
                op.git(dir, &["status", "--porcelain"]).unwrap(),
                op.git(dir, &["rev-parse", "HEAD"]).unwrap(),
                refs.unwrap(),
            )
        };
        let before = (seen(&shop), seen(&pay));
        share_commit(&git, &shop, &new, &pay, APPLICATION_REF, None).unwrap();
        let at = |dir: &Path, r: &str| op.git(dir, &["rev-parse", r]).unwrap();
        assert_eq!(at(&pay, APPLICATION_REF), new);
        assert_eq!(seen(&shop), before.0, "nothing of it stays there");
        let (status, head, refs) = seen(&pay);
        let (was, start, refs_before) = before.1;
        assert_eq!((&status, &head), (&was, &start));
        assert_eq!(refs, format!("{refs_before}\n{APPLICATION_REF}"));
        // Again, and once it moved: the same call.
        share_commit(&git, &shop, &new, &pay, APPLICATION_REF, None).unwrap();
        let newer = commit(&op, &shop, "more.md");
        share_commit(&git, &shop, &newer, &pay, APPLICATION_REF, None).unwrap();
        assert_eq!(at(&pay, APPLICATION_REF), newer);
        // And back, as a branch.
        let work = commit(&op, &pay, "pay.ts");
        let branch = "refs/heads/mother-claude/shop-pay-7";
        share_commit(&git, &pay, &work, &shop, branch, None).unwrap();
        assert_eq!(at(&shop, branch), work);
        assert_eq!(at(&shop, "HEAD"), newer);
        // Where the two part: the copy never took the newer commits in.
        assert_eq!(merge_base(&git, &shop, &newer, &work).unwrap(), Some(start));
        assert_eq!(merge_base(&git, &shop, &newer, "HEAD").unwrap(), None);
        // Never under somebody who has it checked out.
        op.git(
            &shop,
            &[
                "worktree",
                "add",
                "-q",
                "../read",
                "mother-claude/shop-pay-7",
            ],
        )
        .unwrap();
        assert!(share_commit(&git, &pay, &new, &shop, branch, None).is_err());
        let own = op.git(&shop, &["symbolic-ref", "HEAD"]).unwrap();
        assert!(share_commit(&git, &pay, &new, &shop, &own, None).is_err());
        assert_eq!(at(&shop, branch), work);
        op.git(&shop, &["worktree", "remove", "../read"]).unwrap();
        // It goes forward, and on from what was handed over last when that
        // team wrote its history anew.
        let give = |commit: &str, last: Option<&str>| {
            share_commit(&git, &pay, commit, &shop, branch, last)
        };
        let next = commit(&op, &pay, "refund.ts");
        give(&next, None).unwrap();
        op.git(&pay, &["commit", "-q", "--amend", "-m", "said better"])
            .unwrap();
        let amended = at(&pay, "HEAD");
        assert!(give(&amended, None).is_err());
        give(&amended, Some(&next)).unwrap();
        assert_eq!(at(&shop, branch), amended);
        // Never over what somebody committed on it there.
        op.git(&shop, &["switch", "-q", "mother-claude/shop-pay-7"])
            .unwrap();
        let theirs = commit(&op, &shop, "a-fix-here.ts");
        op.git(&shop, &["switch", "-q", "-"]).unwrap();
        let last = commit(&op, &pay, "tax.ts");
        assert!(give(&last, Some(&amended)).is_err());
        assert_eq!(at(&shop, branch), theirs);
        // Only a commit it has, to a name that is one.
        let gone = "0".repeat(40);
        assert!(share_commit(&git, &shop, &gone, &pay, APPLICATION_REF, None).is_err());
        assert!(share_commit(&git, &shop, "HEAD", &pay, APPLICATION_REF, None).is_err());
        for bad in ["refs/heads/../x", "--upload-pack=x", "refs/tags/v1"] {
            assert!(
                share_commit(&git, &shop, &newer, &pay, bad, None).is_err(),
                "{bad}"
            );
        }
    }
}
