//! A run's work folder (docs/PLAN-MACHINES.md Phase 4, decision 1): a
//! worktree of the target's checkout, set to each snapshot the source
//! sends — tracked and untracked files as the snapshot holds them, the
//! files git ignores kept, the checkout itself never touched, no hook run.

use super::*;
use crate::machines::code::{
    checkouts, fetch_snapshot, head_of, remove_work_tree, reset_work_tree, top_of, CodeError,
};

const WORK: &str = "wk_0123456789abcdef";

/// A snapshot of `from` for the work folder, fetched into `to`'s
/// repository; its commit.
fn send(w: &World, from: &Path, to: &Path, epoch: u64, name: &str) -> String {
    let git = runner();
    let dir = w.dir.join(name);
    let mut req = SnapshotRequest::new(WORK, epoch, "machine-a", dir.join("code"));
    req.haves = haves(&git, to, Some(WORK)).expect("haves").haves;
    snapshot(&git, from, &req).expect("snapshot");
    let f = fetch_snapshot(&git, to, &dir.join("code"), WORK).expect("fetched");
    f.meta.snap
}

fn files_under(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, prefix)) = stack.pop() {
        for e in std::fs::read_dir(&d).expect("read dir").flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if prefix.is_empty() && name == ".git" {
                continue;
            }
            let rel = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if e.path().is_dir() {
                stack.push((e.path(), rel));
            } else {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

#[test]
fn the_work_folder_takes_each_snapshot_and_keeps_what_git_ignores() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    w.hooks();
    let git = runner();
    let before_dst = w.fx.git(&w.dst, &["status", "--porcelain", "-uall"]);
    let dst_head = w.fx.git(&w.dst, &["rev-parse", "HEAD"]);
    // The session's uncommitted change and a new file go along.
    put(&w.src, "a.txt", "alpha, changed here\n");
    put(&w.src, "new/untracked.txt", "untracked\n");
    let snap1 = send(&w, &w.src, &w.dst, 1, "r1");
    let folder = w
        .dir
        .join("appdata")
        .join("machines")
        .join("work")
        .join(WORK);
    let made = reset_work_tree(&git, &w.dst, &folder, &snap1).expect("reset");
    assert!(made.made, "the worktree is made on first use");
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "alpha, changed here\n"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("new/untracked.txt")).unwrap(),
        "untracked\n"
    );
    // A build leaves files git ignores; something else leaves an untracked
    // file the next snapshot does not hold.
    put(&folder, "build/out.bin", "cached build output");
    put(&folder, "debug.log", "a log");
    put(&folder, "stray.txt", "not in any snapshot");
    // The session changes again: a file goes, another changes.
    std::fs::remove_file(w.src.join("new/untracked.txt")).unwrap();
    put(&w.src, "b.txt", "bravo, changed\n");
    let snap2 = send(&w, &w.src, &w.dst, 2, "r2");
    let again = reset_work_tree(&git, &w.dst, &folder, &snap2).expect("reset again");
    assert!(!again.made, "the same worktree is kept");
    assert_eq!(
        std::fs::read_to_string(folder.join("build/out.bin")).unwrap(),
        "cached build output",
        "ignored files stay between runs"
    );
    assert!(folder.join("debug.log").is_file(), "an ignored log stays");
    assert!(
        !folder.join("stray.txt").exists(),
        "an untracked file not in the snapshot goes"
    );
    assert!(
        !folder.join("new/untracked.txt").exists(),
        "a file the snapshot no longer holds goes"
    );
    assert_eq!(
        std::fs::read_to_string(folder.join("b.txt")).unwrap(),
        "bravo, changed\n"
    );
    let mut want: Vec<String> =
        w.fx.git(&w.dst, &["ls-tree", "-r", "--name-only", &snap2])
            .lines()
            .map(String::from)
            .collect();
    want.extend(["build/out.bin".to_string(), "debug.log".to_string()]);
    want.sort();
    assert_eq!(
        files_under(&folder),
        want,
        "the snapshot's files, and what git ignores"
    );
    // The user's checkout there: untouched.
    assert_eq!(
        w.fx.git(&w.dst, &["status", "--porcelain", "-uall"]),
        before_dst
    );
    assert_eq!(w.fx.git(&w.dst, &["rev-parse", "HEAD"]), dst_head);
    assert_eq!(
        std::fs::read_to_string(w.dst.join("a.txt")).unwrap(),
        "alpha\n"
    );
    assert!(w.fired().is_empty(), "no hook ran: {:?}", w.fired());
    // The worktree's own top is the folder (a run's `cwd` starts there).
    assert!(crate::claude::paths::same_dir(
        &top_of(&git, &folder).unwrap(),
        &folder
    ));
}

/// What runs in a work folder may do anything git can: the branches of the
/// repository it is a worktree of stay where they are all the same, and
/// nothing it left stands in the way of the next.
#[test]
fn a_branch_checked_out_in_a_work_folder_never_moves_and_nothing_half_done_stays() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    let git = runner();
    let snap = send(&w, &w.src, &w.dst, 1, "r1");
    let folder = w.dir.join("work").join(WORK);
    let set = |to: &str| reset_work_tree(&git, &w.dst, &folder, to).expect("set");
    set(&snap);
    // The user's own branch there, with a commit nobody else has.
    w.fx.git(&w.dst, &["branch", "develop"]);
    w.fx.git(&folder, &["checkout", "-q", "develop"]);
    put(&folder, "mine.txt", "only here\n");
    w.fx.git(&folder, &["add", "mine.txt"]);
    w.fx.git(&folder, &["commit", "-q", "-m", "mine"]);
    let mine = w.fx.git(&folder, &["rev-parse", "develop"]);
    let at = |rev: &str| w.fx.git(&folder, &["rev-parse", rev]);
    assert!(!set(&snap).made);
    assert_eq!(at("HEAD"), snap);
    assert!(
        !w.fx.ok(&folder, &["symbolic-ref", "-q", "HEAD"]),
        "on none"
    );
    assert_eq!(at("develop"), mine, "it is where its commits are");
    // A branch without a commit yet, a merge, a rebase and a bisect half done.
    w.fx.git(&folder, &["checkout", "-q", "--orphan", "fresh"]);
    set(&snap);
    assert_eq!(at("HEAD"), snap);
    let ours = |name: &str, text: &str| {
        w.fx.git(&folder, &["checkout", "-q", "-B", name, &snap]);
        put(&folder, "a.txt", text);
        w.fx.git(&folder, &["commit", "-q", "-a", "-m", name]);
    };
    ours("one", "one way\n");
    ours("other", "another way\n");
    let state = |f: &str| {
        let dir = w.fx.git(&folder, &["rev-parse", "--absolute-git-dir"]);
        PathBuf::from(dir).join(f)
    };
    for (half, left) in [
        (["merge", "one"], "MERGE_HEAD"),
        (["rebase", "one"], "rebase-merge"),
    ] {
        w.fx.git(&folder, &["checkout", "-q", "other"]);
        assert!(!w.fx.ok(&folder, &half), "a conflict");
        assert!(state(left).exists(), "{left}");
        set(&snap);
        assert!(!state(left).exists(), "{left}");
        assert_eq!(w.fx.git(&folder, &["status", "--porcelain"]), "");
    }
    w.fx.git(&folder, &["bisect", "start", "other", &snap]);
    set(&snap);
    assert!(!state("BISECT_LOG").exists());
    assert_eq!(at("HEAD"), snap);
    // A git that was killed leaves its lock.
    std::fs::write(state("index.lock"), b"").unwrap();
    set(&snap);
    assert!(!state("index.lock").exists());
}

#[test]
fn a_folder_that_is_not_the_work_folder_is_made_again() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    let git = runner();
    let snap = send(&w, &w.src, &w.dst, 1, "r1");
    let folder = w.dir.join("work").join(WORK);
    // Something else sits there (a copy, a half-made folder).
    put(&folder, "junk.txt", "junk");
    let made = reset_work_tree(&git, &w.dst, &folder, &snap).expect("reset");
    assert!(made.made);
    assert!(!folder.join("junk.txt").exists());
    assert!(folder.join("a.txt").is_file());
    // Gone meanwhile (its admin entry left behind): made again.
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(
        reset_work_tree(&git, &w.dst, &folder, &snap)
            .expect("again")
            .made
    );
    assert!(folder.join("a.txt").is_file());
    // Not a commit id: refused before git sees it.
    assert!(matches!(
        reset_work_tree(&git, &w.dst, &folder, "--help"),
        Err(CodeError::Invalid { .. })
    ));
    // Another work folder's snapshot: refused.
    let dir = w.dir.join("r1").join("code");
    assert!(matches!(
        fetch_snapshot(&git, &w.dst, &dir, "wk_ffffffffffffffff"),
        Err(CodeError::WrongSession)
    ));
}

/// A work folder goes with its entry in the repository, there or not; the
/// user's own worktrees stay known, also ones that cannot be found just now.
#[test]
fn only_the_work_folder_is_forgotten() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    let git = runner();
    let snap = send(&w, &w.src, &w.dst, 1, "r1");
    let folder = w.dir.join("work").join(WORK);
    // On a drive that is not plugged in at the moment.
    let theirs = w.dir.join("usb").join("two");
    w.fx.git(&w.dst, &["worktree", "add", "-q", "--detach", s(&theirs)]);
    std::fs::rename(w.dir.join("usb"), w.dir.join("unplugged")).unwrap();
    let known = || w.fx.git(&w.dst, &["worktree", "list"]);
    for gone_already in [false, true] {
        reset_work_tree(&git, &w.dst, &folder, &snap).expect("set");
        assert!(known().contains(WORK));
        if gone_already {
            std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
        }
        remove_work_tree(&git, &w.dst, &folder).expect("removed");
        assert!(!folder.exists());
        assert!(!known().contains(WORK), "{}", known());
        assert!(known().contains("two"), "{}", known());
    }
}

/// What asks for a snapshot at `commit`, made for what `to` has.
fn at_commit(w: &World, to: &Path, commit: &str, epoch: u64) -> SnapshotRequest {
    let dir = w.dir.join(format!("at-{epoch}")).join("code");
    let mut req = SnapshotRequest::new(WORK, epoch, "machine-a", dir);
    req.haves = haves(&runner(), to, Some(WORK)).expect("haves").haves;
    req.at = Some(commit.to_string());
    req
}

/// The source on another branch, a merge there stopped on a conflict, and
/// staged, changed and new files besides.
fn in_the_middle_of_things(w: &World) {
    w.fx.git(&w.src, &["checkout", "-q", "-b", "one", "origin/main"]);
    put(&w.src, "c.txt", "one\n");
    w.fx.git(&w.src, &["commit", "-q", "-am", "one"]);
    w.fx.git(&w.src, &["checkout", "-q", "-b", "two", "origin/main"]);
    put(&w.src, "c.txt", "two\n");
    w.fx.git(&w.src, &["commit", "-q", "-am", "two"]);
    assert!(!w.fx.ok(&w.src, &["merge", "-q", "one"]), "a conflict");
    put(&w.src, "staged.txt", "staged\n");
    w.fx.git(&w.src, &["add", "staged.txt"]);
    put(&w.src, "a.txt", "half written\n");
    put(&w.src, "untracked.txt", "untracked\n");
}

#[test]
fn a_snapshot_of_a_commit_takes_nothing_from_the_folder() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    w.hooks();
    let git = runner();
    put(&w.src, "a.txt", "alpha, committed\n");
    put(&w.src, "added.txt", "added\n");
    std::fs::remove_file(w.src.join("d.txt")).unwrap();
    w.fx.git(&w.src, &["add", "-A"]);
    w.fx.git(&w.src, &["commit", "-q", "-m", "the team's work"]);
    let commit = w.fx.git(&w.src, &["rev-parse", "HEAD"]);
    in_the_middle_of_things(&w);
    // (Not `probe`: an index with a conflict writes no tree.)
    let as_it_is = || {
        (
            w.fx.git(&w.src, &["status", "--porcelain", "-uall"]),
            w.fx.git(&w.src, &["symbolic-ref", "HEAD"]),
            w.fx.git(&w.src, &["for-each-ref", "refs/heads"]),
            std::fs::read(w.src.join(".git").join("index")).expect("the index"),
            files_under(&w.src),
        )
    };
    let before = as_it_is();

    // The folder's own state cannot be sent now; the commit can.
    let mut req = at_commit(&w, &w.dst, &commit, 1);
    req.at = None;
    assert!(matches!(
        snapshot(&git, &w.src, &req),
        Err(CodeError::InProgress(_))
    ));
    req.at = Some(commit.clone());
    let meta = snapshot(&git, &w.src, &req).expect("a snapshot of the commit");
    let tree =
        w.fx.git(&w.src, &["rev-parse", &format!("{commit}^{{tree}}")]);
    assert_eq!(meta.base.as_deref(), Some(commit.as_str()));
    assert_eq!((&meta.wt_tree, &meta.idx_tree), (&tree, &tree));
    assert_eq!(meta.branch, None, "never the branch checked out there");
    assert_eq!(meta.status, "");
    assert!(as_it_is() == before, "the folder is as it was");

    let fetched = fetch_snapshot(&git, &w.dst, &req.out_dir, WORK).expect("fetched");
    let folder = w.dir.join("work").join(WORK);
    reset_work_tree(&git, &w.dst, &folder, &fetched.meta.snap).expect("set to it");
    let want: Vec<String> =
        w.fx.git(&w.src, &["ls-tree", "-r", "--name-only", &commit])
            .lines()
            .map(String::from)
            .collect();
    assert_eq!(files_under(&folder), want);
    assert_eq!(
        std::fs::read_to_string(folder.join("a.txt")).unwrap(),
        "alpha, committed\n"
    );
    // The commit itself came along: a folder can be at it, as the team's
    // own history has it.
    reset_work_tree(&git, &w.dst, &folder, &commit).expect("at the commit");
    assert_eq!(head_of(&git, &folder).unwrap().as_deref(), Some(&*commit));
    assert_eq!(files_under(&folder), want);
    assert!(w.fired().is_empty(), "no hook ran: {:?}", w.fired());
}

#[test]
fn a_commit_the_target_has_can_be_sent_again() {
    let w = World::new();
    w.seed_with(&[BASE_FILES, &[("big.bin", "the target has this\n")]]);
    w.clones();
    let git = runner();
    let commit = w.fx.git(&w.src, &["rev-parse", "HEAD"]);
    let earlier = w.fx.git(&w.src, &["rev-parse", "HEAD~1"]);
    for (epoch, at) in [(1, &commit), (2, &commit), (3, &earlier)] {
        let req = at_commit(&w, &w.dst, at, epoch);
        let meta = snapshot(&git, &w.src, &req).expect("snapshot");
        let f = fetch_snapshot(&git, &w.dst, &req.out_dir, WORK).expect("fetched");
        assert_eq!(f.meta.base.as_ref(), Some(at));
        assert_ne!(&meta.snap, at, "a commit of its own: a bundle needs one");
    }
}

#[test]
fn a_snapshot_is_of_a_commit_named_by_its_whole_id() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    let git = runner();
    let commit = w.fx.git(&w.src, &["rev-parse", "HEAD"]);
    w.fx.git(&w.src, &["tag", "-a", "v1", "-m", "v1"]);
    let tag = w.fx.git(&w.src, &["rev-parse", "v1"]);
    let tree = w.fx.git(&w.src, &["rev-parse", "HEAD^{tree}"]);
    for no in [
        "HEAD",
        "main",
        "--all",
        "",
        &commit[..12],
        &tag,
        &tree,
        &"0".repeat(40),
    ] {
        let req = at_commit(&w, &w.dst, no, 1);
        assert!(
            matches!(snapshot(&git, &w.src, &req), Err(CodeError::Invalid { .. })),
            "{no:?}"
        );
    }
    assert_eq!(
        w.fx.git(&w.src, &["for-each-ref", "refs/mother-claude"]),
        "",
        "nothing is kept of a snapshot that was refused"
    );
}

#[test]
fn a_linked_worktree_belongs_to_the_main_checkout() {
    let w = World::new();
    w.seed_with(&[BASE_FILES]);
    w.clones();
    let git = runner();
    let same = |a: &Path, b: &Path| crate::claude::paths::same_dir(a, b);
    let (top, project) = checkouts(&git, &w.src.join("src")).expect("read");
    assert!(same(&top, &w.src) && top == project, "a plain checkout");
    let wt = w.src.join(".claude/worktrees/dev");
    w.fx.git(&w.src, &["worktree", "add", "-q", "-b", "dev", s(&wt)]);
    let (top, project) = checkouts(&git, &wt.join("src")).expect("read");
    assert!(same(&top, &wt) && same(&project, &w.src), "{project:?}");
    // One of a bare repository has no checkout besides itself.
    let of_bare = w.dir.join("of-bare");
    w.fx.git(
        &w.origin,
        &["worktree", "add", "-q", "--detach", s(&of_bare), "main"],
    );
    let (top, project) = checkouts(&git, &of_bare).expect("read");
    assert!(same(&top, &of_bare) && top == project);
}
