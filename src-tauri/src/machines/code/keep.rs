//! What a role that cannot commit leaves in a folder it shares
//! (docs/TEAMS.md "Who runs a role"): kept as a commit of Mother Claude's
//! own, so that its review reads its change as it reads any other's.
//!
//! Only files are read, and only the ones that are the role's: the
//! checkout's index, HEAD, branches and files stay as they are, and no
//! filter of the repository's runs. The commits hang on refs of ours,
//! `refs/mother-claude/work/<team>/<role>`, each on top of the one before,
//! and go with the team ([`drop_kept_work`]).

use std::path::Path;

use super::git::GitRunner;
use super::repo::{identity_env, lossy, parse_status, repo_info};
use super::review::no_filters;
use super::types::CodeError;
use crate::claude::paths;

/// Where they are kept.
const KEPT: &str = "refs/mother-claude/work";

/// One part of a ref of ours: an id, never a path or an option.
fn checked(part: &str) -> Result<&str, CodeError> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    match !part.is_empty() && !part.starts_with('-') && part.len() <= 80 && part.bytes().all(plain)
    {
        true => Ok(part),
        false => Err(CodeError::Invalid {
            what: "name of kept work",
            value: part.to_string(),
        }),
    }
}

/// The files changed in `folder` and not committed — untracked ones too,
/// ignored ones not — of which `wants` (their path in `folder`) says that
/// they are the role's, as a commit on top of HEAD and of the one kept for
/// the role before, which stays readable with it: its id. `None`: there are
/// none, or the repository has no commit yet.
pub fn keep_work(
    git: &GitRunner,
    folder: &Path,
    team: &str,
    role: &str,
    wants: &dyn Fn(&str) -> bool,
) -> Result<Option<String>, CodeError> {
    let to = format!("{KEPT}/{}/{}", checked(team)?, checked(role)?);
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let top = &info.top;
    let Some(head) = info.head.as_deref() else {
        return Ok(None);
    };
    let real = paths::canonical_or_given(folder);
    let below = real.strip_prefix(paths::canonical_or_given(top));
    let below = below.map_or(String::new(), |p| p.to_string_lossy().replace('\\', "/"));
    let inside = |p: &str| -> bool {
        let rel = match below.as_str() {
            "" => Some(p),
            b => p.strip_prefix(b).and_then(|p| p.strip_prefix('/')),
        };
        rel.is_some_and(wants)
    };
    let off = no_filters(&op, top)?;
    let run = |args: &[&str]| {
        let mut cmd = op.cmd(top);
        for setting in &off {
            cmd = cmd.arg("-c").arg(setting);
        }
        cmd.args(args)
    };
    let status = run(&[
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--no-renames",
        "--ignore-submodules=all",
    ])
    .fail_on_unreadable()
    .raw()?;
    // (A folder is another repository's, and none of its files.)
    let is_folder = |p: &str| std::fs::symlink_metadata(top.join(p)).is_ok_and(|m| m.is_dir());
    let changed = parse_status(&lossy(&status)).into_keys();
    let its: String = changed
        .filter(|p| inside(p) && !is_folder(p))
        .map(|p| format!("{p}\0"))
        .collect();
    if its.is_empty() {
        return Ok(None);
    }
    let index = op.scratch_path("index");
    let own = |args: &[&str]| run(args).env("GIT_INDEX_FILE", &index);
    own(&["read-tree", head]).raw()?;
    // (`--replace`: a folder that became a file, and the other way round.)
    let update = ["update-index", "-z", "--add", "--remove", "--replace"];
    own(&[&update[..], &["--stdin"]].concat())
        .input(its)
        .raw()?;
    let tree = own(&["write-tree"]).text()?;
    let tree_of = |commit: &str| op.git(top, &["rev-parse", &format!("{commit}^{{tree}}")]);
    if tree_of(head)? == tree {
        return Ok(None);
    }
    let before = op.rev(top, &to)?;
    if let Some(same) = &before {
        if tree_of(same)? == tree {
            return Ok(before);
        }
    }
    let mut make = op
        .cmd(top)
        .args(["commit-tree", "--no-gpg-sign", "-p", head]);
    if let Some(before) = before.as_deref().filter(|b| *b != head) {
        make = make.args(["-p", before]);
    }
    for (k, v) in identity_env(&op, top)? {
        make = make.env(k, v);
    }
    let words = "Work of a team's role, kept by Mother Claude for its review";
    let commit = make.args(["-m", words, &tree]).text()?;
    op.git(top, &["update-ref", &to, &commit])?;
    Ok(Some(commit))
}

/// The team `team` is gone, and what was kept of its roles' work in the
/// repository at `repo` with it. How many refs went.
pub fn drop_kept_work(git: &GitRunner, repo: &Path, team: &str) -> Result<usize, CodeError> {
    let of = format!("{KEPT}/{}/", checked(team)?);
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    let refs = op.git(&top, &["for-each-ref", "--format=%(refname)", &of])?;
    let mut gone = 0;
    for name in refs.lines().filter(|n| n.starts_with(&of)) {
        op.git(&top, &["update-ref", "-d", name])?;
        gone += 1;
    }
    Ok(gone)
}
