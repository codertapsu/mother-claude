//! A commit of one repository of this computer given to another one: the
//! application's newest code to the copy a team works in, and what that
//! team hands over back to the application ([`share_commit`]). By the path,
//! never a remote: neither repository knows of the other.

use std::path::Path;

use super::check::{is_oid, valid_branch};
use super::copy::share_objects;
use super::git::{GitOp, GitRunner};
use super::repo::{repo_info, RepoInfo};
use super::types::CodeError;

/// Where a copy keeps the application's newest code.
pub const APPLICATION_REF: &str = "refs/mother-claude/app";
/// What a commit is called for the moment it is fetched.
const SHARE_REFS: &str = "refs/mother-claude/share";

/// `commit` of the repository at `from`, with its history, in the one at
/// `to` as `name` ([`APPLICATION_REF`], or a branch): fetched there, its Git
/// LFS files with it. Neither one's checkout, index or other refs change,
/// and what `name` was before is replaced: whether it may be is the
/// caller's to know.
pub fn share_commit(
    git: &GitRunner,
    from: &Path,
    commit: &str,
    to: &Path,
    name: &str,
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
    let whole = format!("{commit}^{{commit}}");
    if op.rev(&from.top, &whole)?.as_deref() != Some(commit) {
        return Err(bad("commit (not in this repository)", commit));
    }
    if op.rev(&to.top, &whole)?.as_deref() == Some(commit) {
        op.git(&to.top, &["update-ref", name, commit])?;
    } else {
        fetch(&op, &from, commit, &to, name)?;
    }
    if op.rev(&to.top, &format!("{name}^{{commit}}"))?.as_deref() != Some(commit) {
        return Err(CodeError::FetchMismatch);
    }
    share_objects(&op, &from, commit, &to)
}

/// The commit is named there for the fetch: an older git gives no other.
fn fetch(
    op: &GitOp,
    from: &RepoInfo,
    commit: &str,
    to: &RepoInfo,
    name: &str,
) -> Result<(), CodeError> {
    let there = format!("{SHARE_REFS}/{}", uuid::Uuid::new_v4().simple());
    op.git(&from.top, &["update-ref", &there, commit])?;
    let fetched = op
        .cmd(&to.top)
        .args(["fetch", "-q", "--no-tags", "--no-recurse-submodules"])
        .arg("--no-write-fetch-head")
        .arg(&from.top)
        .arg(format!("+{there}:{name}"))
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
        share_commit(&git, &shop, &new, &pay, APPLICATION_REF).unwrap();
        let at = |dir: &Path, r: &str| op.git(dir, &["rev-parse", r]).unwrap();
        assert_eq!(at(&pay, APPLICATION_REF), new);
        assert_eq!(seen(&shop), before.0, "nothing of it stays there");
        let (status, head, refs) = seen(&pay);
        assert_eq!((status, head), (before.1 .0, before.1 .1));
        assert_eq!(refs, format!("{}\n{APPLICATION_REF}", before.1 .2));
        // Again, and once it moved: the same call.
        share_commit(&git, &shop, &new, &pay, APPLICATION_REF).unwrap();
        let newer = commit(&op, &shop, "more.md");
        share_commit(&git, &shop, &newer, &pay, APPLICATION_REF).unwrap();
        assert_eq!(at(&pay, APPLICATION_REF), newer);
        // And back, as a branch.
        let work = commit(&op, &pay, "pay.ts");
        let branch = "refs/heads/mother-claude/shop-pay-7";
        share_commit(&git, &pay, &work, &shop, branch).unwrap();
        assert_eq!(at(&shop, branch), work);
        assert_eq!(at(&shop, "HEAD"), newer);
        // Only a commit it has, to a name that is one.
        let gone = "0".repeat(40);
        assert!(share_commit(&git, &shop, &gone, &pay, APPLICATION_REF).is_err());
        assert!(share_commit(&git, &shop, "HEAD", &pay, APPLICATION_REF).is_err());
        for bad in ["refs/heads/../x", "--upload-pack=x", "refs/tags/v1"] {
            assert!(
                share_commit(&git, &shop, &newer, &pay, bad).is_err(),
                "{bad}"
            );
        }
    }
}
