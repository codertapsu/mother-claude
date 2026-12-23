//! Several repositories as one set of files (docs/TEAMS.md "Separate
//! repositories, checked together"): the files of a repository at a commit,
//! with those of others at a commit of theirs each in a folder of its own —
//! a super app with its mini-apps — as one commit to check out.
//!
//! It is made in a bare repository of ours, which borrows the others'
//! objects where they are (`objects/info/alternates`) and holds nothing
//! itself but the new folders and commits; neither their files, their index
//! nor their refs change. What the first repository has in such a folder
//! already gives way: older files, or a submodule it pins there. The same
//! versions make the same commit.

use std::path::{Path, PathBuf};

use super::check::{is_oid, safe_rel_path};
use super::copy::share_objects;
use super::git::{GitOp, GitRunner};
use super::repo::{repo_info, RepoInfo};
use super::types::{io_err, CodeError};
use super::work::is_worktree_of;

/// The ref of our repository that keeps the last one.
const WHOLE_REF: &str = "refs/mother-claude/whole";
/// Who makes these commits, which never leave Mother Claude's folders.
const WHO: (&str, &str) = ("Mother Claude", "mother-claude@localhost");

/// The files of a repository at a commit, at a folder of the whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// The folder whose files they are: a repository's top, or below one.
    pub repo: PathBuf,
    pub commit: String,
    /// Where they go, below the first repository's folder, `/`-separated.
    pub at: String,
}

/// A piece as its repository has it.
struct Given {
    info: RepoInfo,
    commit: String,
    /// Its files: the commit's, or those of a folder below its top.
    tree: String,
    at: String,
}

/// The files of `shell` at `tip` with each of `pieces` at its folder, as
/// one commit of the bare repository `ours` — `tip` its parent — with
/// `folder` a worktree of that repository (its files as they are: whoever
/// uses it sets it). Both are made when they are missing.
pub fn compose(
    git: &GitRunner,
    shell: &Path,
    tip: &str,
    pieces: &[Piece],
    ours: &Path,
    folder: &Path,
) -> Result<String, CodeError> {
    let op = git.begin()?;
    let from = repo_info(&op, shell)?;
    whole_commit(&op, &from.top, tip)?;
    let kind = object_format(&op, &from.top)?;
    let under = op.git(shell, &["rev-parse", "--show-prefix"])?;
    let mut given = Vec::with_capacity(pieces.len());
    for p in pieces {
        let at = format!("{under}{}", p.at);
        if !safe_rel_path(&at) || at.chars().any(char::is_control) {
            return Err(CodeError::Invalid {
                what: "folder of the whole",
                value: p.at.clone(),
            });
        }
        let info = repo_info(&op, &p.repo)?;
        whole_commit(&op, &info.top, &p.commit)?;
        if object_format(&op, &info.top)? != kind {
            return Err(CodeError::Invalid {
                what: "repository (it names its objects another way)",
                value: info.top.display().to_string(),
            });
        }
        let below = op.git(&p.repo, &["rev-parse", "--show-prefix"])?;
        let files = format!("{}:{}", p.commit, below.trim_end_matches('/'));
        let tree = op.git(&info.top, &["rev-parse", "--verify", &files])?;
        given.push(Given {
            info,
            commit: p.commit.clone(),
            tree,
            at,
        });
    }

    let bare = our_repository(&op, ours, &kind)?;
    let stores: Vec<&RepoInfo> = std::iter::once(&from)
        .chain(given.iter().map(|g| &g.info))
        .collect();
    borrow_from(ours, &stores)?;

    // An index and a work folder of this operation's own: nobody's files.
    let (index, none) = (op.scratch_path("index"), op.scratch_path("none"));
    std::fs::create_dir(&none).map_err(io_err("make an empty folder"))?;
    let run = |args: &[&str]| {
        op.cmd(&none)
            .env("GIT_DIR", ours)
            .env("GIT_WORK_TREE", &none)
            .env("GIT_INDEX_FILE", &index)
            .args(args)
    };
    run(&["read-tree", tip]).raw()?;
    for g in &given {
        let there = format!(":(literal){}", g.at);
        let there = run(&["ls-files", "-z", "--cached", "--", &there]).raw()?;
        if !there.is_empty() {
            run(&["update-index", "-z", "--force-remove", "--stdin"])
                .input(there)
                .raw()?;
        }
        run(&["read-tree", &format!("--prefix={}/", g.at), &g.tree]).raw()?;
    }
    let tree = run(&["write-tree"]).text()?;
    let when = op.git(&from.top, &["show", "-s", "--format=%cI", tip])?;
    let what: String = given
        .iter()
        .map(|g| format!("\n{} {}", g.at, g.commit))
        .collect();
    let message = format!("The application put together\n{what}");
    let commit = run(&["commit-tree", "--no-gpg-sign", "-p", tip, "-m", &message])
        .arg(&tree)
        .env("GIT_AUTHOR_NAME", WHO.0)
        .env("GIT_AUTHOR_EMAIL", WHO.1)
        .env("GIT_AUTHOR_DATE", &when)
        .env("GIT_COMMITTER_NAME", WHO.0)
        .env("GIT_COMMITTER_EMAIL", WHO.1)
        .env("GIT_COMMITTER_DATE", &when)
        .text()?;
    run(&["update-ref", WHOLE_REF, &commit]).raw()?;

    share_objects(&op, &from, tip, &bare)?;
    for g in &given {
        share_objects(&op, &g.info, &g.commit, &bare)?;
    }
    if !is_worktree_of(&op, &bare, folder)? {
        if folder.exists() {
            std::fs::remove_dir_all(folder)
                .map_err(io_err(format!("clear {}", folder.display())))?;
        }
        // `-f`: one registered here whose folder is gone is ours.
        op.cmd(ours)
            .env("GIT_DIR", ours)
            .args(["worktree", "add", "-q", "-f", "--detach", "--no-checkout"])
            .arg(folder)
            .arg(&commit)
            .raw()?;
    }
    Ok(commit)
}

/// `id` is a commit there, named whole.
fn whole_commit(op: &GitOp, top: &Path, id: &str) -> Result<(), CodeError> {
    let found = match is_oid(id) {
        true => op.rev(top, &format!("{id}^{{commit}}"))?,
        false => None,
    };
    match found.as_deref() == Some(id) {
        true => Ok(()),
        false => Err(CodeError::Invalid {
            what: "commit (not in this repository)",
            value: id.to_string(),
        }),
    }
}

/// How a repository names its objects (`sha1`, which an older git does not
/// say).
fn object_format(op: &GitOp, top: &Path) -> Result<String, CodeError> {
    let out = op
        .cmd(top)
        .args(["rev-parse", "--show-object-format"])
        .output()?;
    let said = super::git::trim_text(&out.stdout);
    Ok(match out.success && said.starts_with("sha") {
        true => said,
        false => "sha1".into(),
    })
}

/// The bare repository at `ours`, made when it is none.
fn our_repository(op: &GitOp, ours: &Path, kind: &str) -> Result<RepoInfo, CodeError> {
    let there = op
        .cmd(ours.parent().unwrap_or(ours))
        .env("GIT_DIR", ours)
        .args(["rev-parse", "--is-bare-repository"]);
    let ok = ours.join("HEAD").is_file()
        && matches!(there.output(), Ok(o) if o.success && o.stdout.starts_with(b"true"));
    if !ok {
        if ours.exists() {
            std::fs::remove_dir_all(ours).map_err(io_err(format!("clear {}", ours.display())))?;
        }
        let parent = ours.parent().unwrap_or(ours);
        std::fs::create_dir_all(parent).map_err(io_err(format!("create {}", parent.display())))?;
        let mut init = op.cmd(parent).args(["init", "-q", "--bare"]);
        if kind != "sha1" {
            init = init.arg(format!("--object-format={kind}"));
        }
        init.arg(ours).raw()?;
    }
    Ok(RepoInfo {
        top: ours.to_path_buf(),
        git_dir: ours.to_path_buf(),
        common_dir: ours.to_path_buf(),
        index_path: ours.join("index"),
        sym: None,
        head: None,
    })
}

/// `ours` reads the objects of `stores` where they are, and those of the
/// ones before them that are still there: an earlier whole may be checked
/// yet.
fn borrow_from(ours: &Path, stores: &[&RepoInfo]) -> Result<(), CodeError> {
    let file = ours.join("objects").join("info").join("alternates");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let there = |l: &&str| !l.is_empty() && Path::new(l).is_dir();
    let mut list: Vec<String> = before.lines().filter(there).map(str::to_string).collect();
    for s in stores {
        let path = s.common_dir.join("objects");
        let path = path
            .to_string_lossy()
            .replace('\\', if cfg!(windows) { "/" } else { "\\" });
        if path.contains('\n') || path.starts_with('"') {
            return Err(CodeError::Invalid {
                what: "folder (git cannot name it)",
                value: path,
            });
        }
        if !list.contains(&path) {
            list.push(path);
        }
    }
    crate::persist::write_private(&file, format!("{}\n", list.join("\n")).as_bytes())
        .map_err(io_err("say where the other repositories' files are"))
}

#[cfg(test)]
mod tests {
    use super::super::{fetch_snapshot, haves, reset_work_tree, snapshot, SnapshotRequest};
    use super::*;

    fn put(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(op: &GitOp, dir: &Path, name: &str, text: &str) -> String {
        put(dir, name, text);
        op.git(dir, &["add", "-A"]).unwrap();
        op.git(dir, &["commit", "-q", "-m", name]).unwrap();
        op.git(dir, &["rev-parse", "HEAD"]).unwrap()
    }

    fn repo(op: &GitOp, dir: &Path, name: &str, text: &str) -> String {
        std::fs::create_dir(dir).unwrap();
        op.git(dir, &["init", "-q", "-b", "main"]).unwrap();
        commit(op, dir, name, text)
    }

    /// Everything that would show a repository was written to.
    fn seen(op: &GitOp, dir: &Path) -> Vec<String> {
        let out = |args: &[&str]| op.git(dir, args).unwrap();
        vec![
            out(&["status", "--porcelain"]),
            out(&["for-each-ref"]),
            out(&["count-objects", "-v"]),
            out(&["worktree", "list"]),
            std::fs::read(dir.join(".git/index"))
                .unwrap()
                .len()
                .to_string(),
        ]
    }

    fn read(dir: &Path, name: &str) -> String {
        std::fs::read_to_string(dir.join(name)).unwrap_or_default()
    }

    #[test]
    fn mini_apps_come_together_at_their_folders_and_nothing_of_theirs_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(tmp.path()).unwrap();
        let git = GitRunner::new().isolated();
        let op = git.begin().unwrap();
        let (shell, pay, ride) = (dir.join("shell"), dir.join("pay"), dir.join("ride"));
        let old = repo(&op, &pay, "pay.js", "1\n");
        let new = commit(&op, &pay, "pay.js", "2\n");
        // Its next version, which nobody accepted yet.
        commit(&op, &pay, "pay.js", "3\n");
        // This one lives in a folder of its repository.
        let fare = repo(&op, &ride, "app/ride.js", "a fare\n");
        repo(&op, &shell, "shell.js", "the shell\n");
        // The shell pins the old version as a submodule, and has files where
        // the other goes.
        let pin = format!("160000,{old},apps/pay");
        op.git(&shell, &["update-index", "--add", "--cacheinfo", &pin])
            .unwrap();
        put(&shell, "apps/ride/old.js", "x\n");
        op.git(&shell, &["add", "apps/ride"]).unwrap();
        op.git(&shell, &["commit", "-q", "-m", "pinned"]).unwrap();
        let tip = op.git(&shell, &["rev-parse", "HEAD"]).unwrap();
        // Signed, in a repository that shows signatures wherever it can.
        op.git(&shell, &["config", "log.showSignature", "true"])
            .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let gpg = dir.join("gpg");
            std::fs::write(&gpg, "#!/bin/sh\necho 'gpg: Good signature' >&2\n").unwrap();
            std::fs::set_permissions(&gpg, std::fs::Permissions::from_mode(0o755)).unwrap();
            op.git(&shell, &["config", "gpg.program", gpg.to_str().unwrap()])
                .unwrap();
        }
        let signed = op.git(&shell, &["cat-file", "commit", &tip]).unwrap();
        let signed = signed.replacen(
            "\n\n",
            "\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n none\n -----END PGP SIGNATURE-----\n\n",
            1,
        );
        let signed = op
            .cmd(&shell)
            .args(["hash-object", "-t", "commit", "-w", "--stdin"])
            .input(signed.into_bytes())
            .text()
            .unwrap();
        op.git(&shell, &["update-ref", "HEAD", &signed]).unwrap();
        let tip = signed;
        put(&shell, "half.js", "a thought\n");
        let before: Vec<_> = [&shell, &pay, &ride].map(|r| seen(&op, r)).to_vec();

        let (ours, whole) = (dir.join("app.git"), dir.join("app"));
        let piece = |repo: PathBuf, commit: &str, at: &str| Piece {
            repo,
            commit: commit.into(),
            at: at.into(),
        };
        let pieces = [
            piece(pay.clone(), &new, "apps/pay"),
            piece(ride.join("app"), &fare, "apps/ride"),
        ];
        let made = compose(&git, &shell, &tip, &pieces, &ours, &whole).unwrap();
        reset_work_tree(&git, &whole, &whole, &made).unwrap();
        let files = op.git(&whole, &["ls-files"]).unwrap();
        let files: Vec<&str> = files.lines().collect();
        assert_eq!(files, ["apps/pay/pay.js", "apps/ride/ride.js", "shell.js"]);
        assert_eq!(read(&whole, "apps/pay/pay.js"), "2\n", "the accepted one");
        assert_eq!(read(&whole, "apps/ride/ride.js"), "a fare\n");
        assert!(!whole.join("half.js").exists(), "a commit's files only");
        assert_eq!(op.git(&whole, &["rev-parse", "HEAD^"]).unwrap(), tip);
        let after: Vec<_> = [&shell, &pay, &ride].map(|r| seen(&op, r)).to_vec();
        assert_eq!(before, after, "their repositories are as they were");
        let own = op.cmd(&dir).env("GIT_DIR", &ours).args(["count-objects"]);
        assert!(
            own.text().unwrap().starts_with("3 objects"),
            "only folders and the commit"
        );

        // The same versions are the same commit, in the same folder; a newer
        // one is another.
        put(&whole, "node_modules/x.js", "x\n");
        let again = compose(&git, &shell, &tip, &pieces, &ours, &whole).unwrap();
        assert_eq!(again, made);
        assert!(whole.join("node_modules/x.js").is_file());
        let newest = op.git(&pay, &["rev-parse", "HEAD"]).unwrap();
        let pieces = [piece(pay.clone(), &newest, "apps/pay")];
        let next = compose(&git, &shell, &tip, &pieces, &ours, &whole).unwrap();
        assert_ne!(next, made);
        reset_work_tree(&git, &whole, &whole, &next).unwrap();
        assert_eq!(read(&whole, "apps/pay/pay.js"), "3\n");
        assert_eq!(
            read(&whole, "apps/ride/old.js"),
            "x\n",
            "the shell's own again"
        );

        // Another computer's checkout of the shell takes it as it takes any
        // commit: the mini-apps' files with it.
        let there = dir.join("there");
        op.git(&dir, &["clone", "-q", "shell", "there"]).unwrap();
        let work = "wk_0123456789abcdef";
        let mut req = SnapshotRequest::new(work, 1, "machine-a", dir.join("code"));
        req.haves = haves(&git, &there, Some(work)).unwrap().haves;
        req.at = Some(made.clone());
        snapshot(&git, &whole, &req).unwrap();
        let f = fetch_snapshot(&git, &there, &dir.join("code"), work).unwrap();
        let run = dir.join("run");
        reset_work_tree(&git, &there, &run, &f.meta.snap).unwrap();
        assert_eq!(read(&run, "apps/pay/pay.js"), "2\n");
        assert_eq!(read(&run, "shell.js"), "the shell\n");
        let after: Vec<_> = [&shell, &pay, &ride].map(|r| seen(&op, r)).to_vec();
        assert_eq!(before, after, "nor did that leave anything there");
    }

    #[test]
    fn only_commits_they_have_at_folders_inside_the_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(tmp.path()).unwrap();
        let git = GitRunner::new().isolated();
        let op = git.begin().unwrap();
        let (shell, pay) = (dir.join("shell"), dir.join("pay"));
        let tip = repo(&op, &shell, "apps", "a file\n");
        let version = repo(&op, &pay, "pay.js", "1\n");
        let (ours, whole) = (dir.join("app.git"), dir.join("app"));
        let with = |tip: &str, commit: &str, at: &str| {
            let piece = Piece {
                repo: pay.clone(),
                commit: commit.into(),
                at: at.into(),
            };
            compose(&git, &shell, tip, &[piece], &ours, &whole)
        };
        for at in [
            "", "../pay", "/pay", "a/../b", ".git/x", "a\\b", "a//b", "pay\n",
        ] {
            assert!(with(&tip, &version, at).is_err(), "{at:?}");
        }
        let gone = "0".repeat(40);
        assert!(with(&gone, &version, "pay").is_err());
        assert!(with(&tip, &gone, "pay").is_err());
        assert!(with(&tip, "main", "pay").is_err());
        // It still works after all that; a file where the folder goes gives
        // way as well.
        assert!(with(&tip, &version, "pay").is_ok());
        let made = with(&tip, &version, "apps/pay").unwrap();
        reset_work_tree(&git, &whole, &whole, &made).unwrap();
        assert_eq!(op.git(&whole, &["ls-files"]).unwrap(), "apps/pay/pay.js");
    }
}
