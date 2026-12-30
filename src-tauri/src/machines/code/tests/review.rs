//! What a task changed, read for its review (docs/PLAN-TEAMS.md M3): where
//! a checkout stands when the work starts and ends, and the diff between
//! two recorded commits — every file, then each patch as far as the budget
//! allows, the paths matched as written, and never a program the
//! repository names.

use super::*;
use crate::machines::code::review::range_diff_reading;
use crate::machines::code::{
    head_state, range_diff, CodeError, DiffRequest, FileChange, Only, RangeDiff, DEFAULT_BUDGET,
    MAX_BUDGET,
};

struct Repo {
    w: World,
    top: PathBuf,
}

impl Repo {
    fn new() -> Self {
        let w = World::new();
        let top = w.dir.join("repo");
        w.fx.git(&w.dir, &["init", "-q", s(&top)]);
        Self { w, top }
    }

    fn git(&self, args: &[&str]) -> String {
        self.w.fx.git(&self.top, args)
    }

    /// Writes the files, commits everything, answers the commit.
    fn commit(&self, files: &[(&str, &str)]) -> String {
        for (rel, content) in files {
            put(&self.top, rel, content);
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "work"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn rm(&self, rel: &str) {
        self.git(&["rm", "-q", rel]);
    }

    fn diff(&self, base: &str, head: &str, files: &[&str], max: Option<usize>) -> RangeDiff {
        self.try_diff(base, head, files, max).expect("a diff")
    }

    fn try_diff(
        &self,
        base: &str,
        head: &str,
        files: &[&str],
        max: Option<usize>,
    ) -> Result<RangeDiff, CodeError> {
        let files: Vec<String> = files.iter().map(|f| f.to_string()).collect();
        range_diff(
            &runner(),
            &self.top,
            &DiffRequest {
                base,
                head,
                files: &files,
                max,
                only: None,
            },
        )
    }
}

fn file<'a>(d: &'a RangeDiff, path: &str) -> &'a crate::machines::code::DiffFile {
    d.files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} in {:?}", d.files))
}

/// `n` numbered lines.
fn lines(n: usize, word: &str) -> String {
    (0..n).map(|i| format!("{word} line {i}\n")).collect()
}

#[test]
fn a_range_lists_every_file_it_changed_then_each_patch() {
    let r = Repo::new();
    let base = r.commit(&[
        ("a.txt", "alpha\n"),
        ("old.txt", &lines(30, "kept")),
        ("gone.txt", "gone\n"),
    ]);
    std::fs::write(r.top.join("bin.dat"), noise(7, 4096)).expect("binary");
    r.commit(&[]);
    std::fs::rename(r.top.join("old.txt"), r.top.join("new.txt")).expect("rename");
    put(&r.top, "new.txt", lines(30, "kept") + "one more\n");
    r.rm("gone.txt");
    std::fs::write(r.top.join("bin.dat"), noise(8, 4096)).expect("binary");
    let head = r.commit(&[("a.txt", "alpha\nbravo\n"), ("add.txt", "new\n")]);

    let d = r.diff(&base, &head, &[], None);
    assert_eq!((d.commits, d.linear), (2, true));
    assert_eq!(d.files_total, 5);
    assert_eq!(d.budget, DEFAULT_BUDGET);
    assert!(d.omitted.is_empty(), "{:?}", d.omitted);

    let a = file(&d, "a.txt");
    assert_eq!(a.change, FileChange::Modified);
    assert_eq!((a.added, a.removed), (Some(1), Some(0)));
    let patch = a.patch.as_deref().expect("a's patch");
    assert!(patch.starts_with("diff --git a/a.txt b/a.txt\n"), "{patch}");
    assert!(patch.contains("\n alpha\n+bravo\n"), "{patch}");
    assert!(!a.cut);

    let renamed = file(&d, "new.txt");
    assert_eq!(renamed.change, FileChange::Renamed);
    assert_eq!(renamed.from.as_deref(), Some("old.txt"));
    assert_eq!((renamed.added, renamed.removed), (Some(1), Some(0)));
    let patch = renamed.patch.as_deref().expect("the rename's patch");
    assert!(
        patch.contains("rename from old.txt\nrename to new.txt\n"),
        "{patch}"
    );

    assert_eq!(file(&d, "gone.txt").change, FileChange::Deleted);
    assert_eq!(file(&d, "add.txt").change, FileChange::Added);
    let bin = file(&d, "bin.dat");
    assert_eq!((bin.added, bin.removed), (None, None), "binary: no lines");
    assert!(bin
        .patch
        .as_deref()
        .expect("a binary file's patch")
        .contains("Binary files"));
    assert_eq!((d.added, d.removed), (1 + 1 + 1, 1));
    // Ten lines of context around a change.
    let start = r.commit(&[("long.txt", &lines(40, "same"))]);
    let mut changed = lines(40, "same");
    changed = changed.replace("same line 20\n", "changed line 20\n");
    let end = r.commit(&[("long.txt", &changed)]);
    let d = r.diff(&start, &end, &[], None);
    let patch = file(&d, "long.txt").patch.clone().expect("a patch");
    // (The hunk's header quotes the line before it: context lines start one.)
    assert!(patch.contains("\n same line 10\n") && patch.contains("\n same line 30\n"));
    assert!(!patch.contains("\n same line 9\n") && !patch.contains("\n same line 31\n"));
}

/// Of the files a range changed the ones asked for alone, a renamed one by either
/// of its names: counted, listed and with their patches.
#[test]
fn a_range_may_be_asked_for_some_of_its_files() {
    let r = Repo::new();
    let base = r.commit(&[
        ("mine/one.md", "one\n"),
        ("mine/old.md", &lines(20, "kept")),
        ("theirs/two.md", "two\n"),
    ]);
    std::fs::rename(r.top.join("mine/old.md"), r.top.join("theirs/new.md")).expect("rename");
    let head = r.commit(&[
        ("mine/one.md", "one\nmore\n"),
        ("theirs/two.md", &lines(9, "theirs")),
        ("theirs/three.md", "three\n"),
    ]);
    let mine = |f: &str| f.starts_with("mine/");
    let ask = |files: &[String]| {
        let request = DiffRequest {
            base: &base,
            head: &head,
            files,
            max: None,
            only: Some(Only(&mine)),
        };
        range_diff(&runner(), &r.top, &request).expect("a diff")
    };
    let d = ask(&[]);
    let names: Vec<&str> = d.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(names, ["mine/one.md", "theirs/new.md"]);
    assert_eq!((d.files_total, d.added, d.removed), (2, 1, 0));
    assert!(d.omitted.is_empty(), "{:?}", d.omitted);
    let patch = file(&d, "mine/one.md").patch.as_deref().unwrap();
    assert!(
        patch.contains("+more\n") && !patch.contains("theirs"),
        "{patch}"
    );
    assert!(file(&d, "theirs/new.md").patch.is_some());
    // One that is not among them has no patch either.
    let d = ask(&["theirs/two.md".into()]);
    assert!(d.files.iter().all(|f| f.patch.is_none()), "{:?}", d.files);
}

#[test]
fn a_rebased_range_still_compares_the_two_commits() {
    let r = Repo::new();
    let root = r.commit(&[("a.txt", "one\n")]);
    let base = r.commit(&[("a.txt", "two\n")]);
    r.git(&["checkout", "-q", "-b", "other", &root]);
    let head = r.commit(&[("b.txt", "three\n")]);
    let d = r.diff(&base, &head, &[], None);
    assert!(!d.linear, "base is not in head's history");
    assert_eq!(d.commits, 1);
    assert_eq!(file(&d, "a.txt").change, FileChange::Modified);
    assert_eq!(file(&d, "b.txt").change, FileChange::Added);
}

#[test]
fn the_paths_asked_for_are_matched_as_written() {
    let r = Repo::new();
    let base = r.commit(&[
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        ("[ab].txt", "glob\n"),
        ("old.txt", &lines(30, "kept")),
    ]);
    std::fs::rename(r.top.join("old.txt"), r.top.join("new.txt")).expect("rename");
    let head = r.commit(&[
        ("a.txt", "a2\n"),
        ("b.txt", "b2\n"),
        ("[ab].txt", "glob2\n"),
    ]);

    // A glob would take a.txt and b.txt too.
    let d = r.diff(&base, &head, &["[ab].txt"], None);
    let glob = file(&d, "[ab].txt");
    assert!(glob
        .patch
        .as_deref()
        .expect("its patch")
        .contains("+glob2\n"));
    assert!(file(&d, "a.txt").patch.is_none());
    assert!(file(&d, "b.txt").patch.is_none());
    assert!(d.omitted.is_empty(), "not asked is not omitted");
    assert_eq!(d.files_total, 4, "the summary lists every file still");

    // A pattern names no file.
    let d = r.diff(&base, &head, &["*.txt"], None);
    assert!(d.files.iter().all(|f| f.patch.is_none()));

    // A renamed file asked by either name is the rename.
    for name in ["new.txt", "old.txt"] {
        let d = r.diff(&base, &head, &[name], None);
        let patch = file(&d, "new.txt")
            .patch
            .clone()
            .expect("the rename's patch");
        assert!(patch.contains("rename from old.txt"), "{name}: {patch}");
    }
}

#[test]
fn the_patches_keep_to_the_budget() {
    let r = Repo::new();
    let base = r.commit(&[
        ("1-small.txt", "one\n"),
        ("2-big.txt", &lines(2_000, "before")),
        ("3-small.txt", "three\n"),
    ]);
    let head = r.commit(&[
        ("1-small.txt", "one!\n"),
        ("2-big.txt", &lines(2_000, "after")),
        ("3-small.txt", "three!\n"),
    ]);

    // What fits goes whole; what does not is named.
    let d = r.diff(&base, &head, &[], Some(10_000));
    assert_eq!(d.budget, 10_000);
    assert!(file(&d, "1-small.txt").patch.is_some());
    assert!(
        file(&d, "3-small.txt").patch.is_some(),
        "a later file that fits"
    );
    assert!(file(&d, "2-big.txt").patch.is_none());
    assert_eq!(d.omitted, ["2-big.txt"]);
    let given: usize = d
        .files
        .iter()
        .filter_map(|f| f.patch.as_ref())
        .map(String::len)
        .sum();
    assert!(given <= 10_000);

    // Nothing fits: the first, cut at a line's end.
    let d = r.diff(&base, &head, &["2-big.txt"], Some(10_000));
    let big = file(&d, "2-big.txt");
    let patch = big.patch.as_deref().expect("cut");
    assert!(big.cut);
    assert!(
        patch.len() <= 10_000 && patch.len() > 9_000,
        "{}",
        patch.len()
    );
    assert!(patch.ends_with('\n'));
    assert!(d.omitted.is_empty());

    // The summary alone.
    let d = r.diff(&base, &head, &[], Some(0));
    assert!(d.files.iter().all(|f| f.patch.is_none()));
    assert!(d.omitted.is_empty());
    assert_eq!(d.files_total, 3);

    // The budget has a ceiling.
    assert_eq!(
        r.diff(&base, &head, &[], Some(10_000_000)).budget,
        MAX_BUDGET
    );

    // A read cut short gives the files read whole, and names the rest.
    let d = range_diff_reading(
        &runner(),
        &r.top,
        &DiffRequest {
            base: &base,
            head: &head,
            files: &[],
            max: None,
            only: None,
        },
        2_000,
    )
    .expect("a diff");
    assert!(file(&d, "1-small.txt").patch.is_some());
    assert!(file(&d, "2-big.txt").patch.is_none());
    assert!(file(&d, "3-small.txt").patch.is_none());
    assert_eq!(d.omitted, ["2-big.txt", "3-small.txt"]);
}

#[test]
fn nothing_that_is_not_ours_reaches_git() {
    let r = Repo::new();
    let base = r.commit(&[("a.txt", "a\n")]);
    let head = r.commit(&[("a.txt", "b\n")]);
    let invalid = |e: CodeError| matches!(e, CodeError::Invalid { .. });

    for bad in ["HEAD", "main", "--output=/tmp/x", &base[..12]] {
        assert!(
            invalid(r.try_diff(bad, &head, &[], None).unwrap_err()),
            "{bad}"
        );
        assert!(
            invalid(r.try_diff(&base, bad, &[], None).unwrap_err()),
            "{bad}"
        );
    }
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    assert!(invalid(r.try_diff(unknown, &head, &[], None).unwrap_err()));
    for bad in ["../a.txt", "/etc/passwd", ".git/config", "a\\b.txt", ""] {
        assert!(
            invalid(r.try_diff(&base, &head, &[bad], None).unwrap_err()),
            "{bad:?}"
        );
    }
    let many: Vec<String> = (0..21).map(|i| format!("f{i}.txt")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(invalid(r.try_diff(&base, &head, &many, None).unwrap_err()));

    let elsewhere = r.w.dir.join("not-a-repo");
    std::fs::create_dir_all(&elsewhere).expect("mkdir");
    let err = range_diff(
        &runner(),
        &elsewhere,
        &DiffRequest {
            base: &base,
            head: &head,
            files: &[],
            max: None,
            only: None,
        },
    )
    .unwrap_err();
    assert!(matches!(err, CodeError::NotARepository(_)), "{err}");
}

#[test]
fn a_checkout_says_where_it_stands_and_what_it_left_uncommitted() {
    let r = Repo::new();
    let head = r.commit(&[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let st = head_state(&runner(), &r.top).expect("state");
    assert_eq!(st.head.as_deref(), Some(head.as_str()));
    assert_eq!(st.branch.as_deref(), Some("refs/heads/main"));
    assert!(!st.is_dirty());

    // Untracked files are not uncommitted work of the range.
    put(&r.top, "scratch.txt", "x\n");
    assert!(!head_state(&runner(), &r.top).expect("state").is_dirty());

    put(&r.top, "a.txt", "changed\n");
    put(&r.top, "b.txt", "staged\n");
    r.git(&["add", "b.txt"]);
    let st = head_state(&runner(), &r.top).expect("state");
    assert_eq!(st.dirty, ["a.txt", "b.txt"]);
    assert_eq!(st.dirty_count, 2);

    // A worktree is read as itself; a detached HEAD has no branch.
    r.git(&["stash", "-q"]);
    let tree = r.w.dir.join("tree");
    r.git(&["worktree", "add", "-q", "--detach", s(&tree)]);
    let st = head_state(&runner(), &tree).expect("state");
    assert_eq!((st.head.as_deref(), st.branch), (Some(head.as_str()), None));
}

/// A script that leaves `marker` behind when it runs, and prints `word`.
#[cfg(unix)]
fn trap(dir: &Path, name: &str, word: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join(format!("{name}.sh"));
    let marker = dir.join(format!("{name}-ran"));
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ntouch '{}'\necho {word}\ncat \"$1\" 2>/dev/null\nexit 0\n",
            s(&marker)
        ),
    )
    .expect("script");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    s(&script).to_string()
}

#[cfg(unix)]
fn ran(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(dir)
        .expect("read dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with("-ran"))
        .collect();
    found.sort();
    for n in &found {
        let _ = std::fs::remove_file(dir.join(n));
    }
    found
}

#[cfg(unix)]
#[test]
fn a_program_the_repository_names_never_runs() {
    let r = Repo::new();
    let traps = r.w.dir.join("traps");
    std::fs::create_dir_all(&traps).expect("traps");
    let base = r.commit(&[
        (".gitattributes", "*.txt diff=evil filter=evil\n"),
        ("a.txt", "alpha\n"),
    ]);
    let head = r.commit(&[("a.txt", "alpha\nbravo\n")]);
    // What a role could write into the repository's configuration.
    for (key, value) in [
        ("diff.external", trap(&traps, "external", "EXTERNAL")),
        ("diff.evil.command", trap(&traps, "driver", "DRIVER")),
        ("diff.evil.textconv", trap(&traps, "textconv", "TEXTCONV")),
        ("filter.evil.clean", trap(&traps, "clean", "CLEAN")),
    ] {
        r.git(&["config", key, &value]);
    }

    // They would run: a diff that allows them runs them (and, reading the
    // work tree's copy of a file for it, its clean filter too).
    r.git(&["diff-tree", "-p", "--ext-diff", &base, &head]);
    assert!(ran(&traps).contains(&"driver-ran".to_string()));
    r.git(&["diff-tree", "-p", "--textconv", &base, &head]);
    assert!(ran(&traps).contains(&"textconv-ran".to_string()));

    let d = r.diff(&base, &head, &[], None);
    assert_eq!(
        ran(&traps),
        Vec::<String>::new(),
        "nothing ran for the diff"
    );
    let patch = file(&d, "a.txt").patch.clone().expect("a patch");
    assert!(patch.contains("+bravo\n"), "{patch}");
    for word in ["EXTERNAL", "DRIVER", "TEXTCONV"] {
        assert!(!patch.contains(word), "{patch}");
    }

    // A file whose stat changed: git status runs its clean filter...
    let touched = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(r.top.join("a.txt"))
        .and_then(|f| f.set_modified(touched))
        .expect("touch");
    r.git(&["status", "--porcelain"]);
    assert_eq!(ran(&traps), ["clean-ran"]);
    // ...and Mother Claude's reading does not.
    let st = head_state(&runner(), &r.top).expect("state");
    assert_eq!(ran(&traps), Vec::<String>::new());
    assert!(!st.is_dirty(), "{:?}", st.dirty);
    // A real change still shows.
    put(&r.top, "a.txt", "changed\n");
    assert_eq!(
        head_state(&runner(), &r.top).expect("state").dirty,
        ["a.txt"]
    );
    assert_eq!(ran(&traps), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_type_change_is_one_file_with_both_halves() {
    let r = Repo::new();
    put(&r.top, "target.txt", "t\n");
    std::os::unix::fs::symlink("target.txt", r.top.join("link")).expect("symlink");
    let base = r.commit(&[("after.txt", "z\n")]);
    std::fs::remove_file(r.top.join("link")).expect("rm");
    let head = r.commit(&[("link", "now a file\n"), ("after.txt", "zz\n")]);
    let d = r.diff(&base, &head, &[], None);
    let link = file(&d, "link");
    assert_eq!(link.change, FileChange::TypeChanged);
    let patch = link.patch.as_deref().expect("its patch");
    assert!(patch.contains("deleted file mode 120000"), "{patch}");
    assert!(patch.contains("new file mode 100644"), "{patch}");
    // The file after it still gets its own patch.
    let after = file(&d, "after.txt").patch.as_deref().expect("its patch");
    assert!(after.starts_with("diff --git a/after.txt"), "{after}");
}

#[test]
fn a_capped_read_stops_git_and_says_so() {
    let r = Repo::new();
    put(&r.top, "big.bin", noise(3, 1 << 20));
    r.git(&["add", "big.bin"]);
    let blob = r.git(&["rev-parse", ":big.bin"]);
    let op = runner().begin().expect("git");
    let (out, cut) = op
        .cmd(&r.top)
        .args(["cat-file", "blob", &blob])
        .raw_capped(100)
        .expect("read");
    assert_eq!((out.len(), cut), (100, true));
    let (out, cut) = op
        .cmd(&r.top)
        .args(["cat-file", "blob", &blob])
        .raw_capped(2 << 20)
        .expect("read");
    assert_eq!((out.len(), cut), (1 << 20, false));
    let missing = "0123456789abcdef0123456789abcdef01234567";
    assert!(op
        .cmd(&r.top)
        .args(["cat-file", "blob", missing])
        .raw_capped(100)
        .is_err());
}
