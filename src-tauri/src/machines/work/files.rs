//! The files a run made: listed there for the session that asked
//! (`machine_run`'s `artifacts`), and found for a team's check that names
//! the ones it brings back (`Check::artifacts`, docs/TEAMS.md "Packages"),
//! on whichever computer ran it — here (`orchestration::gate`) as there
//! (`target`). Never git's own files, never through a link.
//!
//! What a check brings back is what *this run* made: a work folder keeps
//! what git ignores between runs, so the package of the version before lies
//! beside the new one. At most [`MAX_FILES`], [`MAX_BYTES`] together, and
//! none whose name usually holds a secret; what is left is said.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::{Artifact, MAX_ARTIFACTS};
use crate::machines::code;
use crate::machines::setup::checks::{free_space, gigabytes};
use crate::state::AppState;

/// The capability a computer lists when it finds the files a team's check
/// names, and sends ones of any size a check may bring.
pub const CAPABILITY: &str = "runFiles";
/// Files a check brings back at most, and globs it names at most.
pub const MAX_FILES: usize = 10;
/// What they may weigh together.
pub const MAX_BYTES: u64 = 1 << 30;
/// The room a team's checks leave free on the disk of the computer they
/// run on, and on this one for what they bring.
pub const ROOM: u64 = 2 << 30;
/// The files and folders a listing looks at, at most.
const MAX_WALK: usize = 200_000;
/// File systems keep times this coarsely at worst.
const COARSE: Duration = Duration::from_secs(2);

/// How much a check brings back at most.
#[derive(Clone, Copy, Debug)]
pub struct Most {
    pub files: usize,
    pub bytes: u64,
}

impl Default for Most {
    fn default() -> Self {
        Self {
            files: MAX_FILES,
            bytes: MAX_BYTES,
        }
    }
}

/// What a check brings back, and what it leaves, said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// By path, below the folder it ran in.
    pub files: Vec<Artifact>,
    /// What it named and does not bring, and why.
    pub note: Option<String>,
}

/// When a file was last written or put where it is: a copy keeps the time
/// of the file it was made from, so its own is read too.
fn touched(meta: &std::fs::Metadata) -> Option<SystemTime> {
    let written = meta.modified().ok();
    #[cfg(unix)]
    let put = {
        use std::os::unix::fs::MetadataExt;
        let (s, n) = (
            u64::try_from(meta.ctime()).ok(),
            u32::try_from(meta.ctime_nsec()).unwrap_or(0),
        );
        s.map(|s| SystemTime::UNIX_EPOCH + Duration::new(s, n))
    };
    #[cfg(not(unix))]
    let put = meta.created().ok();
    written.max(put)
}

/// The files `glob` names under `top` (never inside `.git`, never through a
/// link), by path, each with when it was last touched: at most four times
/// [`MAX_ARTIFACTS`].
fn matching(top: &Path, glob: &str) -> Vec<(Artifact, Option<SystemTime>)> {
    let fold = cfg!(windows);
    // Start the walk at the glob's literal folders, when it has some.
    let g = glob.trim_start_matches('/');
    let mut base: Vec<String> = Vec::new();
    if g.contains('/') {
        let segs: Vec<&str> = g.split('/').collect();
        for s in &segs[..segs.len() - 1] {
            if s.contains(['*', '?', '[', '{']) || s.is_empty() {
                break;
            }
            base.push((*s).to_string());
        }
    }
    let mut out = Vec::new();
    let Some(start) = below(top, &base) else {
        return out;
    };
    let mut seen = 0usize;
    let mut stack = vec![(start, base)];
    while let Some((dir, comps)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            seen += 1;
            if seen > MAX_WALK || out.len() >= MAX_ARTIFACTS * 4 {
                break;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if comps.is_empty() && name.eq_ignore_ascii_case(".git") {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            let mut c = comps.clone();
            c.push(name);
            if meta.is_dir() {
                stack.push((e.path(), c));
            } else if meta.is_file() && crate::orchestration::guard::glob_matches(glob, &c, fold) {
                let file = Artifact {
                    path: c.join("/"),
                    size: meta.len(),
                };
                out.push((file, touched(&meta)));
            }
        }
    }
    out.sort_by(|a, b| a.0.path.cmp(&b.0.path));
    out
}

/// The files `glob` names under `top`, at most [`MAX_ARTIFACTS`], by path.
pub fn list(top: &Path, glob: &str) -> Vec<Artifact> {
    let of = matching(top, glob).into_iter().map(|(a, _)| a);
    of.take(MAX_ARTIFACTS).collect()
}

/// What a check brings back whose command ran in `top` from `since` on: the
/// files its `globs` name that this run made. When it made none of them,
/// the ones that were there: a build with nothing to do leaves its package
/// as it is.
pub fn find(top: &Path, globs: &[String], since: SystemTime, most: Most) -> Found {
    let since = since.checked_sub(COARSE).unwrap_or(since);
    let mut left: Vec<String> = Vec::new();
    let mut all: BTreeMap<String, (u64, bool)> = BTreeMap::new();
    for glob in globs {
        let of = matching(top, glob);
        if of.is_empty() {
            left.push(format!("nothing is called {glob}"));
        }
        for (a, at) in of {
            let made = at.is_some_and(|t| t >= since);
            all.insert(a.path, (a.size, made));
        }
    }
    if all.values().any(|(_, made)| *made) {
        let mut before: Vec<String> = Vec::new();
        all.retain(|path, (_, made)| {
            if !*made {
                before.push(path.clone());
            }
            *made
        });
        if !before.is_empty() {
            left.push(format!("left from an earlier run: {}", some(&before)));
        }
    }
    let mut files: Vec<Artifact> = Vec::new();
    let (mut secret, mut large, mut more) = (Vec::new(), Vec::new(), Vec::new());
    let mut total = 0u64;
    for (path, (size, _)) in all {
        let name = path.rsplit('/').next().unwrap_or(&path);
        if crate::extension::upload::secret_file(name) || !code::safe_rel_path(&path) {
            secret.push(path);
        } else if total.saturating_add(size) > most.bytes {
            large.push(path);
        } else if files.len() >= most.files {
            more.push(path);
        } else {
            total += size;
            files.push(Artifact { path, size });
        }
    }
    let mut say = |of: &[String], why: String| {
        if !of.is_empty() {
            left.push(format!("{why}: {}", some(of)));
        }
    };
    say(
        &secret,
        "never brought back (their names usually hold secrets)".into(),
    );
    let all = match most.bytes >> 30 {
        0 => super::source::size_text(most.bytes),
        gb => format!("{gb} GB"),
    };
    say(&large, format!("too large ({all} in all at most)"));
    say(&more, format!("too many ({} files at most)", most.files));
    let note = left.join("; ");
    let first = note.chars().next();
    let note = first.map(|c| format!("{}{}.", c.to_uppercase(), &note[c.len_utf8()..]));
    Found { files, note }
}

/// The folder in a run's own that has the files it listed, once its work
/// folder went to another run ([`keep`]).
pub const KEPT: &str = "files";
/// What a run's listed files may take there together (a check's: what it may
/// bring back, [`MAX_BYTES`]).
pub const KEPT_BYTES: u64 = 512 << 20;

/// Copies the files `listed` that `folder` has into `to`, by their paths,
/// before `folder` is set to other code: each as it was listed — of the same
/// size, and not touched since `ended` — none larger than `each`, and as many
/// as fit in `all` together. `to` is there once all of them are: whoever
/// fetches one meanwhile gets it from `folder`. How many it has now (blocking).
pub fn keep(
    folder: &Path,
    to: &Path,
    listed: &[Artifact],
    ended: SystemTime,
    each: u64,
    all: u64,
) -> usize {
    // (What an earlier try left, as Mother Claude was closed.)
    let part = to.with_extension("part");
    let _ = std::fs::remove_dir_all(&part);
    let (mut room, mut kept) = (all, 0);
    for a in listed.iter().filter(|a| a.size <= each) {
        let Some(path) = inside(folder, &a.path).filter(|_| a.size <= room) else {
            continue;
        };
        let as_listed = std::fs::symlink_metadata(&path).is_ok_and(|m| {
            let since = touched(&m).is_some_and(|t| t > ended + COARSE);
            m.len() == a.size && !since
        });
        let there = part.join(&a.path);
        let made = as_listed
            && there
                .parent()
                .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
            && std::fs::copy(&path, &there).is_ok();
        if made {
            room -= a.size;
            kept += 1;
        }
    }
    if kept > 0 && std::fs::rename(&part, to).is_ok() {
        return kept;
    }
    let _ = std::fs::remove_dir_all(&part);
    0
}

/// Why a team's check does not run on this computer now, or `needs` bytes
/// more are not kept here: its disk is nearly full.
pub(crate) fn no_room(state: &AppState, needs: u64) -> Option<String> {
    let work = &state.machines.work;
    let there = work.dir()?.ancestors().find(|d| d.exists())?;
    let free = free_space(there)?;
    let keep = work.room.load(std::sync::atomic::Ordering::Relaxed);
    (free < keep.saturating_add(needs)).then(|| {
        let name = crate::machines::this_name(state);
        format!("{name} has only {} free on its disk", gigabytes(free))
    })
}

/// `a`, `a, b`, `a, b, c and 4 more`.
fn some(of: &[String]) -> String {
    const NAMED: usize = 3;
    let named = of[..of.len().min(NAMED)].join(", ");
    match of.len().saturating_sub(NAMED) {
        0 => named,
        n => format!("{named} and {n} more"),
    }
}

/// The folder `parts` name below `top`, when each of them is a folder there
/// and none a link.
fn below<S: AsRef<str>>(top: &Path, parts: &[S]) -> Option<PathBuf> {
    let mut path = top.to_path_buf();
    for part in parts {
        path.push(part.as_ref());
        // (A link, a junction too, is no folder of its own.)
        let kind = std::fs::symlink_metadata(&path).ok()?.file_type();
        if !kind.is_dir() {
            return None;
        }
    }
    Some(path)
}

/// The file `rel` below `top`, when it is a plain file there and no link is
/// in its way — whatever case it is written in, where the disk takes any.
pub fn inside(top: &Path, rel: &str) -> Option<PathBuf> {
    if !code::safe_rel_path(rel) {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    let (name, folders) = parts.split_last()?;
    let path = below(top, folders)?.join(name);
    let there = std::fs::symlink_metadata(&path).ok()?;
    there.file_type().is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(top: &Path, rel: &str, size: usize) {
        let f = top.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, vec![b'x'; size]).unwrap();
    }

    /// Before a work folder goes to other code, what a run listed is copied as
    /// it was listed, and no more than there is room for.
    #[test]
    fn a_runs_files_are_kept_as_they_were_listed() {
        let dir = tempfile::tempdir().unwrap();
        let (folder, to) = (dir.path().join("work"), dir.path().join("kept"));
        for (rel, size) in [("out/a.png", 10), ("b.txt", 5), ("big.bin", 900)] {
            put(&folder, rel, size);
        }
        let listed = |files: &[(&str, u64)]| -> Vec<Artifact> {
            let of = |(path, size): &(&str, u64)| Artifact {
                path: path.to_string(),
                size: *size,
            };
            files.iter().map(of).collect()
        };
        let all = listed(&[("out/a.png", 10), ("b.txt", 5), ("big.bin", 900)]);
        let now = SystemTime::now();
        // (Part of an earlier try: none of this one's.)
        let part = dir.path().join("kept.part");
        put(&part, "old.txt", 3);
        assert_eq!(keep(&folder, &to, &all, now, 100, 1000), 2);
        assert!(!part.exists() && !to.join("old.txt").exists());
        assert_eq!(std::fs::read(to.join("out/a.png")).unwrap().len(), 10);
        assert!(to.join("b.txt").is_file() && !to.join("big.bin").exists());
        // Not one that another run wrote since, whatever its size, one that is
        // another now, one that is gone, nor one from outside.
        let to = dir.path().join("none");
        let before = now - Duration::from_secs(60);
        assert_eq!(keep(&folder, &to, &all, before, 1000, 1000), 0);
        let others = listed(&[("b.txt", 6), ("c.txt", 1), ("../kept/b.txt", 5)]);
        assert_eq!(keep(&folder, &to, &others, now, 1000, 1000), 0);
        assert!(!to.exists());
        // As many as fit.
        assert_eq!(keep(&folder, &to, &all, now, 1000, 905), 2);
        assert!(to.join("out/a.png").is_file() && !to.join("big.bin").exists());
    }

    /// A run that begins in a minute: what is there now is an earlier
    /// one's (a file's own time cannot be set back).
    fn later() -> SystemTime {
        SystemTime::now() + Duration::from_secs(60)
    }

    /// `rel`, as the run that begins at `since` makes it.
    fn make(top: &Path, rel: &str, since: SystemTime) {
        put(top, rel, 5);
        let f = std::fs::File::options()
            .write(true)
            .open(top.join(rel))
            .unwrap();
        let at = std::fs::FileTimes::new().set_modified(since + Duration::from_secs(1));
        f.set_times(at).unwrap();
    }

    fn paths(f: &Found) -> Vec<&str> {
        f.files.iter().map(|a| a.path.as_str()).collect()
    }

    #[test]
    fn a_glob_lists_the_files_it_names_and_never_git_s() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        for (p, n) in [
            ("target/release/app.exe", 3),
            ("target/release/app.pdb", 5),
            ("target/debug/app.exe", 7),
            ("dist/a.js", 1),
            (".git/HEAD", 1),
        ] {
            put(top, p, n);
        }
        let got = list(top, "target/release/*.exe");
        assert_eq!(
            got,
            vec![Artifact {
                path: "target/release/app.exe".into(),
                size: 3
            }]
        );
        let names =
            |glob: &str| -> Vec<String> { list(top, glob).into_iter().map(|a| a.path).collect() };
        assert_eq!(
            names("*.exe"),
            vec!["target/debug/app.exe", "target/release/app.exe"]
        );
        assert_eq!(
            names("target/release"),
            vec!["target/release/app.exe", "target/release/app.pdb"]
        );
        assert!(list(top, "HEAD").is_empty(), "never inside .git");
        assert!(list(top, "missing/*").is_empty());
    }

    #[test]
    fn a_check_brings_what_its_run_made_and_says_what_it_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        let globs = |g: &[&str]| g.iter().map(|g| g.to_string()).collect::<Vec<_>>();
        put(top, "dist/app-1.0.msi", 4);
        // A build that had nothing to do: what is there is its package.
        let found = find(top, &globs(&["dist/*.msi"]), later(), Most::default());
        assert_eq!(paths(&found), ["dist/app-1.0.msi"]);
        assert_eq!(found.note, None);

        // The next version's lies beside it: only that one comes.
        let since = later();
        make(top, "dist/app-1.1.msi", since);
        let found = find(
            top,
            &globs(&["dist/*.msi", "dist/*.exe"]),
            since,
            Most::default(),
        );
        assert_eq!(paths(&found), ["dist/app-1.1.msi"]);
        assert_eq!(
            found.note.as_deref(),
            Some("Nothing is called dist/*.exe; left from an earlier run: dist/app-1.0.msi.")
        );
        assert_eq!(
            find(top, &globs(&["out/*"]), since, Most::default()),
            Found {
                files: vec![],
                note: Some("Nothing is called out/*.".into())
            }
        );
    }

    #[test]
    fn never_a_secret_nor_more_than_a_check_may_bring() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        for (p, n) in [
            ("out/.env", 1),
            ("out/a.zip", 4),
            ("out/b.zip", 90),
            ("out/c.zip", 4),
            ("out/d.zip", 4),
            ("out/e.zip", 1),
            ("out/f.zip", 1),
        ] {
            put(top, p, n);
        }
        let most = Most {
            files: 3,
            bytes: 20,
        };
        let found = find(top, &["out/*".to_string()], later(), most);
        assert_eq!(paths(&found), ["out/a.zip", "out/c.zip", "out/d.zip"]);
        assert_eq!(
            found.note.as_deref(),
            Some(
                "Never brought back (their names usually hold secrets): out/.env; too large (20 B \
                 in all at most): out/b.zip; too many (3 files at most): out/e.zip, out/f.zip."
            )
        );
        let many: Vec<String> = (1..=5).map(|n| format!("f{n}")).collect();
        assert_eq!(some(&many), "f1, f2, f3 and 2 more");
    }

    #[test]
    fn a_folder_is_the_one_there_however_its_name_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        put(top, "dist/app.msi", 3);
        let glob = ["Dist/*.msi".to_string()];
        let found = find(top, &glob, later(), Most::default());
        if !top.join("DIST").exists() {
            // This disk tells them apart: another folder.
            assert!(found.files.is_empty());
            return;
        }
        assert_eq!(paths(&found), ["Dist/app.msi"]);
        let there = inside(top, "Dist/app.msi").expect("the file it found");
        assert_eq!(std::fs::read(there).unwrap(), b"xxx");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_no_file_of_the_folder_wherever_it_is_in_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let (top, out) = (dir.path().join("work"), dir.path().join("outside"));
        put(&top, "dist/app.msi", 3);
        put(&out, "secret.msi", 3);
        std::os::unix::fs::symlink(out.join("secret.msi"), top.join("dist/link.msi")).unwrap();
        std::os::unix::fs::symlink(&out, top.join("dist/more")).unwrap();
        let found = find(&top, &["**/*.msi".to_string()], later(), Most::default());
        assert_eq!(paths(&found), ["dist/app.msi"]);
        // Nor what a glob reaches through one by its name.
        let through = ["dist/more/*.msi".to_string()];
        let found = find(&top, &through, later(), Most::default());
        assert!(found.files.is_empty(), "{found:?}");
        assert_eq!(
            inside(&top, "dist/app.msi"),
            Some(top.join("dist").join("app.msi"))
        );
        for bad in [
            "dist/link.msi",
            "dist/more/secret.msi",
            "../outside/secret.msi",
            "dist",
            "dist/none.msi",
        ] {
            assert_eq!(inside(&top, bad), None, "{bad}");
        }
    }
}
