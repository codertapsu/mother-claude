//! What a role that cannot commit leaves in the folder it shares, kept as a
//! commit of ours: its own files alone, read and never touched.

use super::*;
use crate::machines::code::{
    drop_kept_work, keep_work, range_diff, uncommitted, CodeError, DiffRequest, Left, Want,
};

const TEAM: &str = "tm_0123456789ab";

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

    fn commit(&self) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "work"]);
        self.git(&["rev-parse", "HEAD"])
    }

    /// What `role` left below `copy/` of `folder`; of a `.env` there only that
    /// it changed.
    fn kept_in(&self, folder: &Path, role: &str) -> Result<Option<String>, CodeError> {
        let wants = |f: &str| match f.starts_with("copy/") {
            true if f.ends_with(".env") => Want::Named,
            true => Want::Whole,
            false => Want::No,
        };
        keep_work(&runner(), folder, TEAM, role, &wants).map(commit)
    }

    fn kept(&self) -> Option<String> {
        self.kept_in(&self.top, "writer").expect("git reads it")
    }

    fn names(&self, base: &str, head: &str) -> Vec<String> {
        let asked = DiffRequest {
            base,
            head,
            files: &[],
            max: None,
            only: None,
        };
        let diff = range_diff(&runner(), &self.top, &asked).expect("a diff");
        diff.files.into_iter().map(|f| f.path).collect()
    }

    /// Everything git knows of the checkout, but our own refs.
    fn stands(&self) -> [String; 4] {
        [
            self.git(&["status", "--porcelain=v1", "-uall"]),
            self.git(&["rev-parse", "HEAD"]),
            self.git(&["ls-files", "--stage"]),
            self.git(&["for-each-ref", "refs/heads"]),
        ]
    }
}

fn commit(kept: Left) -> Option<String> {
    match kept {
        Left::Commit(id) => Some(id),
        Left::Nothing => None,
        Left::TooMany => panic!("too many"),
    }
}

#[test]
fn what_it_left_is_a_commit_and_the_checkout_is_as_it_was() {
    let r = Repo::new();
    put(&r.top, "copy/old.md", "Old.\n");
    put(&r.top, "copy/gone.md", "Gone.\n");
    put(&r.top, "notes.md", "Notes.\n");
    put(&r.top, ".gitignore", "*.log\n");
    assert_eq!(r.kept(), None, "no commit yet");
    let base = r.commit();
    assert_eq!(r.kept(), None, "nothing is left");

    // Its own files, new, changed and removed; somebody staged another.
    put(&r.top, "copy/old.md", "New.\n");
    put(&r.top, "copy/a post.md", "A post.\n");
    put(&r.top, "copy/run.log", "ignored\n");
    std::fs::remove_file(r.top.join("copy/gone.md")).unwrap();
    put(&r.top, "notes.md", "The user's own.\n");
    r.git(&["add", "notes.md"]);
    let before = r.stands();
    let first = r.kept().expect("a commit");
    assert_eq!(r.stands(), before);
    assert_eq!(
        r.names(&base, &first),
        ["copy/a post.md", "copy/gone.md", "copy/old.md"]
    );
    assert_eq!(r.kept().as_ref(), Some(&first), "the same while it stands");

    // What comes after is told apart from it, and it stays readable.
    put(&r.top, "copy/second.md", "Second.\n");
    let second = r.kept().unwrap();
    assert_eq!(r.names(&first, &second), ["copy/second.md"]);
    let of = format!("refs/mother-claude/work/{TEAM}/writer");
    assert_eq!(r.git(&["rev-parse", &of]), second);
    r.git(&["merge-base", "--is-ancestor", &first, &second]);

    // Committed by somebody: nothing is left again.
    r.commit();
    assert_eq!(r.kept(), None);

    // A folder that became a file, and somebody's own repository in it,
    // keep nothing else from being kept.
    put(&r.top, "copy/set/one.md", "One.\n");
    let base = r.commit();
    std::fs::remove_dir_all(r.top.join("copy/set")).unwrap();
    put(&r.top, "copy/set", "A file now.\n");
    let nested = r.top.join("copy/other");
    r.w.fx.git(&r.w.dir, &["init", "-q", s(&nested)]);
    put(&r.top, "copy/fourth.md", "Fourth.\n");
    let kept = r.kept().expect("a commit");
    assert_eq!(
        r.names(&base, &kept),
        ["copy/fourth.md", "copy/set", "copy/set/one.md"]
    );
    std::fs::remove_dir_all(&nested).unwrap();
    r.commit();

    // Gone with its team, whoever else keeps work there.
    put(&r.top, "copy/third.md", "Third.\n");
    let all = |_: &str| Want::Whole;
    let other = commit(keep_work(&runner(), &r.top, "tm_other", "writer", &all).unwrap());
    assert_eq!(drop_kept_work(&runner(), &r.top, TEAM).unwrap(), 1);
    let left = r.git(&[
        "for-each-ref",
        "--format=%(objectname)",
        "refs/mother-claude",
    ]);
    assert_eq!(Some(left), other);
}

#[test]
fn a_folder_below_the_top_has_only_its_own_and_no_filter_runs() {
    let r = Repo::new();
    put(&r.top, ".gitattributes", "*.md filter=own\n");
    let base = r.commit();
    let ran = r.w.dir.join("ran");
    let touch = format!("sh -c 'touch {} && cat'", s(&ran));
    r.git(&["config", "filter.own.clean", &touch]);
    for file in ["shop/copy/post.md", "copy/post.md"] {
        put(&r.top, file, "A post.\n");
    }
    let kept = r.kept_in(&r.top.join("shop"), "writer").unwrap().unwrap();
    assert_eq!(r.names(&base, &kept), ["shop/copy/post.md"]);
    assert!(!ran.exists(), "a filter of the repository's never runs");
    for name in ["", "-d", "a/b", "../heads/main"] {
        assert!(r.kept_in(&r.top, name).is_err(), "{name:?}");
    }
    let nowhere = r.w.dir.join("no-repo");
    std::fs::create_dir(&nowhere).unwrap();
    let none = r.kept_in(&nowhere, "writer");
    assert!(
        matches!(none, Err(CodeError::NotARepository(_))),
        "{none:?}"
    );
}

/// A film is no patch anybody reads, and a secret is nobody's to copy: that they
/// changed is kept, not what is in them, nor what a filter of the repository's
/// keeps. Thousands of files are no role's own work.
#[test]
fn some_files_are_only_named_and_very_many_are_not_kept() {
    let r = Repo::new();
    put(&r.top, "copy/post.md", "A post.\n");
    put(&r.top, "copy/data.csv", "1\n");
    put(&r.top, "notes.md", "Notes.\n");
    put(&r.top, ".gitattributes", "*.psd filter=lfs\n");
    r.commit();
    let file = |name: &str, mb: u64| {
        let f = std::fs::File::create(r.top.join(name)).unwrap();
        f.set_len(mb * 1024 * 1024).unwrap();
    };
    file("copy/data.csv", 9);
    let start = r.kept().expect("a commit");
    put(&r.top, "copy/post.md", "Better.\n");
    put(&r.top, "copy/.env", "TOKEN=hush\n");
    put(&r.top, "copy/cover.psd", "layers\n");
    put(&r.top, "notes.md", "The user's own.\n");
    // (Under the limit before, over it now: changed, never gone.)
    file("copy/data.csv", 11);
    let kept = r.kept().expect("a commit");
    let asked = DiffRequest {
        base: &start,
        head: &kept,
        files: &[],
        max: None,
        only: None,
    };
    let diff = range_diff(&runner(), &r.top, &asked).unwrap();
    let read: Vec<_> = diff
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.change, f.added))
        .collect();
    use crate::machines::code::FileChange::{Added, Modified};
    assert_eq!(
        read,
        [
            ("copy/.env", Added, None),
            ("copy/cover.psd", Added, None),
            ("copy/data.csv", Modified, None),
            ("copy/post.md", Modified, Some(1)),
        ]
    );
    let all = r.git(&["cat-file", "--batch-check", "--batch-all-objects"]);
    let ids = all.lines().filter(|l| l.contains(" blob "));
    for id in ids.map(|l| l.split(' ').next().unwrap()) {
        let size = r.git(&["cat-file", "-s", id]).parse::<u64>().unwrap();
        let small = size < 1024 && !r.git(&["cat-file", "-p", id]).contains("hush");
        assert!(small || size == 9 * 1024 * 1024, "{id}: {size}");
    }
    assert_eq!(r.kept(), Some(kept), "the same while they are");
    // All of it is named to whoever asks what nobody committed.
    let left = uncommitted(&runner(), &r.top).unwrap();
    assert_eq!(left.len(), 5, "{left:?}");
    for i in 0..2_000 {
        put(&r.top, &format!("copy/made/{i}.txt"), "x\n");
    }
    let all = |_: &str| Want::Whole;
    let kept = keep_work(&runner(), &r.top, TEAM, "writer", &all).unwrap();
    assert_eq!(kept, Left::TooMany);
}
