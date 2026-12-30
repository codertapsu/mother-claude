//! What a role leaves uncommitted in a folder it shares (docs/TEAMS.md "A
//! task's diff"): kept as a commit of Mother Claude's own, so that its review
//! reads its change as it reads any other's.
//!
//! Only files are read, and only the ones that are the role's: the
//! checkout's index, HEAD, branches and files stay as they are, and no
//! filter of the repository's runs. Not every file's content goes into the
//! repository ([`Want::Named`], [`FILE_MAX`], [`ALL_MAX`], one a filter of the
//! repository's keeps): of such a one the commit holds a mark in its place,
//! which a diff shows as a changed binary file. The commits hang on refs of
//! ours, `refs/mother-claude/work/<team>/<role>`, each on top of the one
//! before, and go with the team ([`drop_kept_work`]).

use std::collections::HashSet;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::git::{Git, GitRunner};
use super::repo::{identity_env, lossy, parse_status, repo_info};
use super::review::no_filters;
use super::types::{io_err, CodeError};
use crate::claude::paths;

/// Where they are kept.
const KEPT: &str = "refs/mother-claude/work";
/// The content of a larger file is not kept: a film or an archive, which
/// nobody reads as a patch and which would stay in the repository as long as
/// its team.
const FILE_MAX: u64 = 10 * 1024 * 1024;
/// Nor is more than this in all.
const ALL_MAX: u64 = 50 * 1024 * 1024;
/// Nothing is kept when more files than this are changed: no role made them by
/// hand.
const FILES_MAX: usize = 2_000;

/// What of a changed file [`keep_work`] is to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// It is not the role's.
    No,
    /// That it changed, without its content.
    Named,
    /// All of it.
    Whole,
}

/// What a role left uncommitted in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Left {
    /// Nothing of its own (or the repository has no commit yet).
    Nothing,
    /// It is in this commit.
    Commit(String),
    /// More files than are kept ([`FILES_MAX`]).
    TooMany,
}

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
/// the role before, which stays readable with it.
pub fn keep_work(
    git: &GitRunner,
    folder: &Path,
    team: &str,
    role: &str,
    wants: &dyn Fn(&str) -> Want,
) -> Result<Left, CodeError> {
    let to = format!("{KEPT}/{}/{}", checked(team)?, checked(role)?);
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let top = &info.top;
    let Some(head) = info.head.as_deref() else {
        return Ok(Left::Nothing);
    };
    let real = paths::canonical_or_given(folder);
    let below = real.strip_prefix(paths::canonical_or_given(top));
    let below = below.map_or(String::new(), |p| p.to_string_lossy().replace('\\', "/"));
    let want = |p: &str| -> Want {
        let rel = match below.as_str() {
            "" => Some(p),
            b => p.strip_prefix(b).and_then(|p| p.strip_prefix('/')),
        };
        rel.map_or(Want::No, wants)
    };
    let off = no_filters(&op, top)?;
    let run = |args: &[&str]| {
        let mut cmd = op.cmd(top);
        for setting in &off {
            cmd = cmd.arg("-c").arg(setting);
        }
        cmd.args(args)
    };
    let status = run(&STATUS).fail_on_unreadable().raw()?;
    // (A folder is another repository's, and none of its files. One that is
    // gone is a change too.)
    let of = |p: &str| std::fs::symlink_metadata(top.join(p)).ok();
    let mut its: Vec<(String, Want)> = parse_status(&lossy(&status))
        .into_keys()
        .map(|p| (want(&p), p))
        .filter(|(want, p)| *want != Want::No && !of(p).is_some_and(|m| m.is_dir()))
        .map(|(want, p)| (p, want))
        .collect();
    if its.is_empty() {
        return Ok(Left::Nothing);
    }
    if its.len() > FILES_MAX {
        return Ok(Left::TooMany);
    }
    let filtered = filtered(run(&["check-attr", "-z", "--stdin", "filter"]), &its)?;
    let (mut whole, mut marks, mut all) = (String::new(), Vec::new(), 0);
    for (p, want) in its.drain(..) {
        let Some(file) = of(&p) else {
            whole.push_str(&format!("{p}\0"));
            continue;
        };
        let fits = file.len() <= FILE_MAX && all + file.len() <= ALL_MAX;
        if want == Want::Whole && fits && !filtered.contains(&p) {
            all += file.len();
            whole.push_str(&format!("{p}\0"));
            continue;
        }
        // (The same as long as the file is; `\0` makes git call it binary.)
        let at = file
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        let mark = format!(
            "\0Not kept: {} bytes, {:?}\n",
            file.len(),
            at.unwrap_or_default()
        );
        let place = op.scratch_path("mark");
        std::fs::write(&place, mark).map_err(io_err(format!("write {}", place.display())))?;
        marks.push((p, place));
    }
    let index = op.scratch_path("index");
    let own = |args: &[&str]| run(args).env("GIT_INDEX_FILE", &index);
    own(&["read-tree", head]).raw()?;
    // (`--replace`: a folder that became a file, and the other way round.)
    let update = ["update-index", "-z", "--add", "--remove", "--replace"];
    if !whole.is_empty() {
        own(&[&update[..], &["--stdin"]].concat())
            .input(whole)
            .raw()?;
    }
    if !marks.is_empty() {
        let files = marks.iter().map(|(_, at)| format!("{}\n", at.display()));
        let files: String = files.collect();
        let ids = run(&["hash-object", "-w", "--no-filters", "--stdin-paths"]);
        let ids = ids.input(files).text()?;
        let named = ids.lines().zip(&marks);
        let named = named.map(|(id, (p, _))| format!("100644 {id}\t{p}\0"));
        own(&[&update[..], &["--index-info"]].concat())
            .input(named.collect::<String>())
            .raw()?;
    }
    let tree = own(&["write-tree"]).text()?;
    let tree_of = |commit: &str| op.git(top, &["rev-parse", &format!("{commit}^{{tree}}")]);
    if tree_of(head)? == tree {
        return Ok(Left::Nothing);
    }
    let before = op.rev(top, &to)?;
    if let Some(same) = &before {
        if tree_of(same)? == tree {
            return Ok(Left::Commit(same.clone()));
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
    Ok(Left::Commit(commit))
}

/// Which of `files` a filter of the repository's keeps (Git LFS, git-crypt):
/// their content as it stands in the folder does not belong into it. `ask`:
/// git's `check-attr` for them.
fn filtered(ask: Git<'_>, files: &[(String, Want)]) -> Result<HashSet<String>, CodeError> {
    let names: String = files.iter().map(|(p, _)| format!("{p}\0")).collect();
    let said = lossy(&ask.input(names).raw()?);
    let said: Vec<&str> = said.split('\0').collect();
    let has = |v: &str| !matches!(v, "unspecified" | "unset");
    let (each, _) = said.as_chunks::<3>();
    let its = each.iter().filter(|[_, _, value]| has(value));
    Ok(its.map(|[path, ..]| path.to_string()).collect())
}

/// How git is asked what is changed and not committed: every file by its name.
const STATUS: [&str; 6] = [
    "status",
    "--porcelain=v1",
    "-z",
    "--untracked-files=all",
    "--no-renames",
    "--ignore-submodules=all",
];

/// The files changed in the repository at `repo` and not committed, untracked
/// ones too, by their path from its top.
pub fn uncommitted(git: &GitRunner, repo: &Path) -> Result<Vec<String>, CodeError> {
    let op = git.begin()?;
    let top = repo_info(&op, repo)?.top;
    let mut cmd = op.cmd(&top);
    for setting in no_filters(&op, &top)? {
        cmd = cmd.arg("-c").arg(setting);
    }
    let status = cmd.args(STATUS).fail_on_unreadable().raw()?;
    Ok(parse_status(&lossy(&status)).into_keys().collect())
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
