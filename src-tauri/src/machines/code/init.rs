//! A new repository for a new project (`orchestration::projects`): `git
//! init` in an empty folder, then an empty first commit, so a role's
//! worktree (`git worktree add`) has a commit to start from. The branch is
//! the one the user's `init.defaultBranch` names, else `main`; the commit
//! is the user's, else a stand-in's ([`super::repo::identity_env`]). Git
//! runs as every other call here does: argv only, no hooks.

use std::path::Path;

use super::git::{trim_text, GitOp};
use super::types::CodeError;

/// The first commit's message.
pub const FIRST_COMMIT: &str = "Initial commit";

/// Make `dir`, an empty folder, a repository with one empty commit; that
/// commit's id.
pub fn init_repository(op: &GitOp, dir: &Path) -> Result<String, CodeError> {
    let configured = op
        .cmd(dir)
        .args(["config", "--get", "init.defaultBranch"])
        .output()?;
    let named = configured.success && !trim_text(&configured.stdout).trim().is_empty();
    let init = if named {
        op.cmd(dir)
    } else {
        op.cmd(dir).args(["-c", "init.defaultBranch=main"])
    };
    init.args(["init", "-q"]).text()?;
    let mut commit = op
        .cmd(dir)
        .args(["commit", "--allow-empty", "-q", "-m", FIRST_COMMIT]);
    for (k, v) in super::repo::identity_env(op, dir)? {
        commit = commit.env(k, v);
    }
    commit.text()?;
    op.git(dir, &["rev-parse", "HEAD"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::code::GitRunner;

    #[test]
    fn a_new_repository_has_one_empty_commit_on_main() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("garden");
        std::fs::create_dir(&dir).unwrap();
        let op = GitRunner::new().isolated().begin().unwrap();
        let head = init_repository(&op, &dir).unwrap();
        assert_eq!(head.len(), 40, "{head}");
        let git = |args: &[&str]| op.git(&dir, args).unwrap();
        assert_eq!(git(&["rev-list", "--count", "HEAD"]), "1");
        assert_eq!(git(&["symbolic-ref", "--short", "HEAD"]), "main");
        assert_eq!(git(&["log", "-1", "--format=%s"]), FIRST_COMMIT);
        assert_eq!(git(&["ls-tree", "-r", "HEAD"]), "");
        assert_eq!(git(&["status", "--porcelain"]), "");
        // A worktree starts from it.
        let tree = tmp.path().join("garden-role");
        git(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "worktree-role",
            tree.to_str().unwrap(),
        ]);
        assert!(tree.join(".git").is_file());
    }
}
