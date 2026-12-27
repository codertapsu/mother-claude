//! A task's deliverables, checked at its `task_done`: in the commit Mother
//! Claude recorded (a regular file, not empty, changed since its work
//! started; never a link, a folder or a submodule), or in a folder as the
//! files are (inside it once links are resolved) — and read later: the
//! object the check recorded, or the file as it is in its folder.

use super::*;
use crate::machines::code::check::sha256_hex;
use crate::machines::code::{
    in_commit, in_folder, read_blob, read_in_folder, take_blob, CodeError, FileCheck, FileState,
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

    fn check(
        &self,
        folder: &Path,
        base: Option<&str>,
        head: &str,
        paths: &[&str],
    ) -> Vec<FileCheck> {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        in_commit(&runner(), folder, base, head, &paths).expect("a check")
    }
}

fn states(found: &[FileCheck]) -> Vec<(&str, FileState)> {
    found.iter().map(|f| (f.path.as_str(), f.state)).collect()
}

#[test]
fn a_deliverable_is_read_in_the_commit_its_task_ended_at() {
    let r = Repo::new();
    let base = r.commit(&[("notes/old.md", "kept as it was\n"), ("README.md", "x\n")]);
    std::fs::create_dir_all(r.top.join("docs")).expect("mkdir");
    let head = r.commit(&[
        ("report.md", "the findings\n"),
        ("empty.md", ""),
        ("docs/guide.md", "how to\n"),
    ]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("report.md", r.top.join("link.md")).expect("a link");
    }
    let head = match cfg!(unix) {
        true => r.commit(&[]),
        false => head,
    };
    let found = r.check(
        &r.top,
        Some(&base),
        &head,
        &[
            "report.md",
            "empty.md",
            "notes/old.md",
            "missing.md",
            "docs",
            "docs/guide.md",
        ],
    );
    assert_eq!(
        states(&found),
        vec![
            ("report.md", FileState::Ok),
            ("empty.md", FileState::Empty),
            ("notes/old.md", FileState::Unchanged),
            ("missing.md", FileState::Missing),
            // Asked beside a file inside it, a folder is not listed at all.
            ("docs", FileState::Missing),
            ("docs/guide.md", FileState::Ok),
        ]
    );
    let report = &found[0];
    assert_eq!(report.bytes, "the findings\n".len() as u64);
    assert_eq!(
        report.blob.as_deref(),
        Some(r.git(&["rev-parse", &format!("{head}:report.md")]).as_str())
    );
    assert!(
        report.sha256.is_none(),
        "a commit's file is kept by its object"
    );
    // A folder alone is no file.
    assert_eq!(
        states(&r.check(&r.top, Some(&base), &head, &["docs"])),
        vec![("docs", FileState::NotAFile)]
    );
    // A link is never a deliverable, whatever it points at.
    #[cfg(unix)]
    assert_eq!(
        states(&r.check(&r.top, Some(&base), &head, &["link.md"])),
        vec![("link.md", FileState::NotAFile)]
    );
    // Without a recorded start nothing reads as unchanged.
    assert_eq!(
        states(&r.check(&r.top, None, &head, &["notes/old.md"])),
        vec![("notes/old.md", FileState::Ok)]
    );
}

#[test]
fn a_deliverable_is_relative_to_its_roles_folder() {
    let r = Repo::new();
    let base = r.commit(&[("README.md", "x\n")]);
    let head = r.commit(&[
        ("app/out/report.md", "done\n"),
        ("report.md", "the top's\n"),
    ]);
    let app = r.top.join("app");
    assert_eq!(
        states(&r.check(&app, Some(&base), &head, &["out/report.md", "report.md"])),
        vec![
            ("out/report.md", FileState::Ok),
            ("report.md", FileState::Missing)
        ]
    );
    // Its paths are matched as written: a glob is no path.
    assert_eq!(
        states(&r.check(&app, Some(&base), &head, &["out/*.md"])),
        vec![("out/*.md", FileState::Missing)]
    );
}

#[test]
fn a_check_takes_only_paths_and_commits_it_may() {
    let r = Repo::new();
    let head = r.commit(&[("a.md", "a\n")]);
    let paths = |p: &[&str]| p.iter().map(|p| p.to_string()).collect::<Vec<_>>();
    for bad in [
        "../outside.md",
        "/etc/passwd",
        ".git/config",
        "a/../../b.md",
        "",
    ] {
        let e = in_commit(&runner(), &r.top, None, &head, &paths(&[bad])).unwrap_err();
        assert!(
            matches!(e, CodeError::Invalid { what: "path", .. }),
            "{bad}: {e}"
        );
        let e = in_folder(&r.top, &paths(&[bad]), None).unwrap_err();
        assert!(
            matches!(e, CodeError::Invalid { what: "path", .. }),
            "{bad}: {e}"
        );
    }
    let e = in_commit(&runner(), &r.top, None, "HEAD", &paths(&["a.md"])).unwrap_err();
    assert!(
        matches!(e, CodeError::Invalid { what: "commit", .. }),
        "{e}"
    );
    let unknown = "0".repeat(40);
    let e = in_commit(&runner(), &r.top, None, &unknown, &paths(&["a.md"])).unwrap_err();
    assert!(
        matches!(
            e,
            CodeError::Invalid {
                what: "commit (not in this repository)",
                ..
            }
        ),
        "{e}"
    );
    let eleven: Vec<String> = (0..11).map(|i| format!("f{i}.md")).collect();
    assert!(in_commit(&runner(), &r.top, None, &head, &eleven).is_err());
    let elsewhere = r.w.dir.join("plain");
    std::fs::create_dir_all(&elsewhere).expect("mkdir");
    let e = in_commit(&runner(), &elsewhere, None, &head, &paths(&["a.md"])).unwrap_err();
    assert!(matches!(e, CodeError::NotARepository(_)), "{e}");
}

#[test]
fn in_a_folder_a_deliverable_is_the_file_as_it_is() {
    let w = World::new();
    let folder = w.dir.join("plain");
    put(&folder, "report.md", "the findings\n");
    put(&folder, "empty.md", "");
    put(&folder, "sub/notes.md", "notes\n");
    put(&w.dir, "outside.md", "not the folder's\n");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(w.dir.join("outside.md"), folder.join("away.md"))
            .expect("a link out");
        std::os::unix::fs::symlink("report.md", folder.join("here.md")).expect("a link in");
    }
    let paths: Vec<String> = ["report.md", "empty.md", "sub", "missing.md", "sub/notes.md"]
        .iter()
        .map(|p| p.to_string())
        .collect();
    let found = in_folder(&folder, &paths, None).expect("a check");
    assert_eq!(
        states(&found),
        vec![
            ("report.md", FileState::Ok),
            ("empty.md", FileState::Empty),
            ("sub", FileState::NotAFile),
            ("missing.md", FileState::Missing),
            ("sub/notes.md", FileState::Ok),
        ]
    );
    assert_eq!(found[0].bytes, 13);
    assert_eq!(
        found[0].sha256.as_deref(),
        Some(sha256_hex(b"the findings\n").as_str())
    );
    assert!(found[0].blob.is_none());
    assert!(
        found[1].sha256.is_none(),
        "nothing to keep of an empty file"
    );
    #[cfg(unix)]
    {
        let links = vec!["away.md".to_string(), "here.md".to_string()];
        assert_eq!(
            states(&in_folder(&folder, &links, None).expect("a check")),
            vec![("away.md", FileState::NotAFile), ("here.md", FileState::Ok)]
        );
    }
    // Written before its task was first handed out: unchanged — but only
    // past the grace a clock elsewhere may be off by.
    let now = chrono::Utc::now().timestamp_millis();
    let one = vec!["report.md".to_string()];
    let later = now + crate::machines::code::SINCE_GRACE_MS + 60_000;
    assert_eq!(
        states(&in_folder(&folder, &one, Some(later)).expect("a check")),
        vec![("report.md", FileState::Unchanged)]
    );
    assert_eq!(
        states(&in_folder(&folder, &one, Some(now + 30_000)).expect("a check")),
        vec![("report.md", FileState::Ok)]
    );
    assert!(in_folder(&w.dir.join("nowhere"), &one, None).is_err());
}

#[test]
fn a_read_is_the_object_its_check_recorded() {
    let r = Repo::new();
    let big = "x".repeat(100);
    let head = r.commit(&[("report.md", "the findings\n"), ("big.md", &big)]);
    let blob = r.git(&["rev-parse", &format!("{head}:report.md")]);
    // The folder moved on since: a read is what the commit held.
    put(&r.top, "report.md", "changed since\n");
    let read = read_blob(&runner(), &r.top, &blob, 1 << 20).expect("a read");
    assert_eq!(read.state, FileState::Ok);
    assert_eq!(read.bytes.as_deref(), Some(b"the findings\n".as_slice()));
    assert_eq!(read.size, 13);
    assert_eq!(
        read.sha256.as_deref(),
        Some(sha256_hex(b"the findings\n").as_str())
    );
    assert!(read.real.is_none(), "an object is no file");
    // From a folder below the top too.
    std::fs::create_dir_all(r.top.join("app")).expect("mkdir");
    let below = read_blob(&runner(), &r.top.join("app"), &blob, 1 << 20).expect("a read");
    assert_eq!(below.bytes, read.bytes);
    // Larger than asked: its size, nothing of it.
    let large = r.git(&["rev-parse", &format!("{head}:big.md")]);
    let read = read_blob(&runner(), &r.top, &large, 50).expect("a read");
    assert_eq!(
        (read.state, read.size, read.bytes),
        (FileState::Ok, 100, None)
    );
    // An object the repository does not have, and one that is no file.
    let none = read_blob(&runner(), &r.top, &"0".repeat(40), 1 << 20).expect("a read");
    assert_eq!(none.state, FileState::Missing);
    let tree = r.git(&["rev-parse", &format!("{head}^{{tree}}")]);
    let tree = read_blob(&runner(), &r.top, &tree, 1 << 20).expect("a read");
    assert_eq!(tree.state, FileState::NotAFile);
    // Only an object id, and only in a repository.
    for bad in ["HEAD", "--output=x", "report.md"] {
        let e = read_blob(&runner(), &r.top, bad, 1 << 20).unwrap_err();
        assert!(matches!(e, CodeError::Invalid { .. }), "{bad}: {e}");
    }
    let plain = r.w.dir.join("plain");
    std::fs::create_dir_all(&plain).expect("mkdir");
    let e = read_blob(&runner(), &plain, &blob, 1 << 20).unwrap_err();
    assert!(matches!(e, CodeError::NotARepository(_)), "{e}");
}

/// A file the repository keeps with Git LFS is read where LFS has it, never as
/// the text that points at it.
#[test]
fn a_file_git_lfs_keeps_is_the_file_and_not_its_pointer() {
    let r = Repo::new();
    let film = b"\0\0\0\x20ftypisom and the film".to_vec();
    let oid = sha256_hex(&film);
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {}\n",
        film.len()
    );
    let head = r.commit(&[("out/film.mp4", &pointer)]);
    let found = r.check(&r.top, None, &head, &["out/film.mp4"]);
    assert_eq!(
        (found[0].state, found[0].bytes),
        (FileState::Ok, film.len() as u64)
    );
    let blob = found[0].blob.clone().expect("its object");
    let read = |max| read_blob(&runner(), &r.top, &blob, max).expect("a read");
    // Not fetched to this computer.
    let away = read(1 << 20);
    assert!(away.not_fetched && away.bytes.is_none());
    assert_eq!(away.size, film.len() as u64);
    let at = r
        .top
        .join(".git/lfs/objects")
        .join(&oid[..2])
        .join(&oid[2..4]);
    std::fs::create_dir_all(&at).expect("mkdir");
    std::fs::write(at.join(&oid), &film).expect("the object");
    let here = read(1 << 20);
    assert_eq!(here.bytes.as_deref(), Some(film.as_slice()));
    let first = read(4);
    assert!(first.bytes.is_none() && first.head.starts_with(&film[..12]));
    let object = at.join(&oid);
    let is = std::fs::canonicalize(&object).expect("the object");
    assert_eq!(first.real, Some(is), "played from where it is");
    // Never copied out beside it.
    let to = r.w.dir.join("taken");
    take_blob(&runner(), &r.top, &blob, &to).expect("left there");
    assert!(!to.exists());
    // Another file in its place, or a link to one, is not what the commit
    // names.
    std::fs::write(&object, vec![7u8; film.len()]).expect("another");
    assert!(read(1 << 20).not_fetched);
    #[cfg(unix)]
    {
        let elsewhere = r.w.dir.join("elsewhere");
        std::fs::write(&elsewhere, &film).expect("elsewhere");
        std::fs::remove_file(&object).expect("gone");
        std::os::unix::fs::symlink(&elsewhere, &object).expect("a link");
        assert!(read(1 << 20).not_fetched && read(4).not_fetched);
    }
}

#[test]
fn a_read_in_a_folder_is_the_file_as_it_is_now() {
    let w = World::new();
    let folder = w.dir.join("plain");
    put(&folder, "report.md", "the findings\n");
    put(&folder, "empty.md", "");
    put(&folder, "sub/notes.md", "notes\n");
    put(&w.dir, "outside.md", "not the folder's\n");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(w.dir.join("outside.md"), folder.join("away.md"))
            .expect("a link out");
        std::os::unix::fs::symlink("report.md", folder.join("here.md")).expect("a link in");
    }
    let read = |rel: &str| read_in_folder(&folder, rel, 1 << 20).expect("a read");
    let report = read("report.md");
    assert_eq!(report.state, FileState::Ok);
    assert_eq!(report.bytes.as_deref(), Some(b"the findings\n".as_slice()));
    assert_eq!(
        report.sha256.as_deref(),
        Some(sha256_hex(b"the findings\n").as_str())
    );
    let real = report.real.expect("where it is");
    let root = std::fs::canonicalize(&folder).expect("the folder");
    assert!(
        real.starts_with(&root) && real.ends_with("report.md"),
        "{real:?}"
    );
    let empty = read("empty.md");
    assert_eq!(
        (empty.state, empty.bytes.as_deref()),
        (FileState::Empty, Some(b"".as_slice()))
    );
    assert_eq!(read("sub").state, FileState::NotAFile);
    assert_eq!(read("missing.md").state, FileState::Missing);
    assert_eq!(
        read("sub/notes.md").bytes.as_deref(),
        Some(b"notes\n".as_slice())
    );
    #[cfg(unix)]
    {
        assert_eq!(read("away.md").state, FileState::NotAFile);
        assert_eq!(read("away.md").bytes, None);
        assert_eq!(
            read("here.md").bytes.as_deref(),
            Some(b"the findings\n".as_slice())
        );
    }
    // Larger than asked: its size, nothing of it.
    let large = read_in_folder(&folder, "report.md", 5).expect("a read");
    assert_eq!(
        (large.state, large.size, large.bytes, large.sha256),
        (FileState::Ok, 13, None, None)
    );
    for bad in ["../outside.md", "/etc/passwd", ".git/config", ""] {
        let e = read_in_folder(&folder, bad, 1 << 20).unwrap_err();
        assert!(
            matches!(e, CodeError::Invalid { what: "path", .. }),
            "{bad}: {e}"
        );
    }
    assert!(read_in_folder(&w.dir.join("nowhere"), "report.md", 1 << 20).is_err());
}
