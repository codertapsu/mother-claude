//! Claude Code's temporary files of a conversation:
//! `<temp>/claude-<uid>/<project>/<session id>/` (`<temp>\claude\…` on
//! Windows; verified on CLI 2.1.357) — a copy of every picture it was sent
//! (`images/`), the output of its background tasks (`tasks/`, some of them
//! links to a subagent's transcript), its scratchpad and whatever else it put
//! there — and loose files named after it beside the projects
//! (`cache-break-state-<session id>.json`: hashes, no words). `<project>` is
//! the conversation's folder, encoded, or a hash of it (Windows), so a
//! conversation is found by its id.
//!
//! They outlive a deleted transcript: Claude Code only cleans up files there
//! that are a week old, and leaves the empty folders. So a delete takes them
//! along ([`super::transfer::delete`]).
//!
//! Where a delete looks is decided once the app runs for real
//! ([`Temp::enable_for_real`]); a test names folders of its own
//! ([`Temp::use_roots`]) and never touches the person's.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;
use std::time::{Duration, SystemTime};

use super::transfer::{entries, find_transcripts, kind_of};
use super::{paths, ClaudeHome};
use crate::state::AppState;

/// The variable that puts Claude Code's temporary files elsewhere: in its
/// environment, or in the user's settings.
const TMPDIR_ENV: &str = "CLAUDE_CODE_TMPDIR";

/// The folder's name in the temporary directory: one for each user, but on
/// Windows, where that directory is the user's already.
fn folder_name() -> String {
    #[cfg(unix)]
    {
        // SAFETY: getuid has no preconditions and cannot fail.
        format!("claude-{}", unsafe { libc::getuid() })
    }
    #[cfg(not(unix))]
    {
        "claude".to_string()
    }
}

/// `env.CLAUDE_CODE_TMPDIR` of a directory's `settings.json`.
fn set_in(home: &ClaudeHome) -> Option<PathBuf> {
    let settings: serde_json::Value =
        crate::persist::read_json(&home.base().join("settings.json"))?;
    let dir = settings.get("env")?.get(TMPDIR_ENV)?.as_str()?.trim();
    Some(PathBuf::from(dir)).filter(|d| d.is_absolute())
}

/// Where Claude Code keeps its temporary files for this user: each place it
/// may be, whether it is there or not. `homes`: the directories whose
/// settings may name another.
pub fn roots(homes: &[ClaudeHome]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // Its default on a Mac, whatever `TMPDIR` says.
    if cfg!(unix) {
        dirs.push(PathBuf::from("/tmp"));
    }
    dirs.push(std::env::temp_dir());
    dirs.extend(std::env::var_os(TMPDIR_ENV).map(PathBuf::from));
    dirs.extend(homes.iter().filter_map(set_in));
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in dirs.into_iter().filter(|d| d.is_absolute()) {
        let root = dir.join(folder_name());
        if !out.contains(&root) {
            out.push(root);
        }
    }
    out
}

/// A folder of this user's, not a link: somebody else on the computer may
/// have made one of that name in a directory everybody writes to.
fn is_ours(root: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: getuid has no preconditions and cannot fail.
        if meta.uid() != unsafe { libc::getuid() } {
            return false;
        }
    }
    meta.is_dir()
}

/// The conversation a loose file is named after.
fn named_after(file: &std::ffi::OsStr) -> Option<&str> {
    let name = file.to_str()?;
    (0..name.len())
        .filter_map(|at| name.get(at..at + 36))
        .find(|part| super::ids::is_session_id(part))
}

/// What there is of conversation `id` in `roots`: its folders, and the loose
/// files named after it, each once (two roots may be the same place). `Err`:
/// a place that is there could not be read.
pub fn of(roots: &[PathBuf], id: &str) -> io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !super::ids::is_session_id(id) {
        return Ok(out);
    }
    for root in roots.iter().filter(|root| is_ours(root)) {
        for e in entries(root)? {
            let kind = e.file_type()?;
            let found = if kind.is_dir() {
                let dir = e.path().join(id);
                let there = kind_of(&dir)?.is_some_and(|k| k.is_dir());
                there.then_some(dir)
            } else {
                let ours = kind.is_file() && named_after(&e.file_name()) == Some(id);
                ours.then(|| e.path())
            };
            out.extend(found.map(|p| paths::canonicalize(&p).unwrap_or(p)));
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

/// How many files there are at `path`, a folder or a file, and their size: a
/// link counts as itself.
pub fn size_of(path: &Path) -> (usize, u64) {
    match std::fs::symlink_metadata(path) {
        Err(_) => (0, 0),
        Ok(m) if !m.is_dir() => (1, m.len()),
        Ok(_) => entries(path)
            .unwrap_or_default()
            .iter()
            .map(|e| size_of(&e.path()))
            .fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1)),
    }
}

/// Makes a folder and the ones above it that are missing, for the owner only:
/// they are in a directory everybody may read.
pub fn make_private(dir: &Path) -> io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

/// Copies a folder, a file or a link as it is: a link as a link, never what
/// it points to, and no sockets or pipes.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = std::fs::symlink_metadata(from)?.file_type();
    if kind.is_dir() {
        make_private(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy(&e.path(), &to.join(e.file_name()))?;
        }
    } else if kind.is_symlink() {
        super::transfer::make_symlink(&std::fs::read_link(from)?, to)?;
    } else if kind.is_file() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// A folder with everything in it, or a file; a link as itself.
fn remove_any(path: &Path) -> io::Result<()> {
    match kind_of(path)? {
        Some(k) if k.is_dir() => std::fs::remove_dir_all(path),
        Some(_) => std::fs::remove_file(path),
        None => Ok(()),
    }
}

/// Moves one of them as it is: renamed, or copied and removed where that is
/// another volume. `Err`: it is where it was. `Ok(Some(_))`: it is there, and
/// this kept some of it from being removed here.
pub(crate) fn take(from: &Path, to: &Path) -> io::Result<Option<io::Error>> {
    let left = carry_off(from, to)?;
    if left.is_none() && kind_of(to)?.is_some_and(|k| k.is_dir()) {
        tidy(from);
    }
    Ok(left)
}

/// [`take`] for anything (a skill's folder, `claude::skills`): the folder it
/// was in stays, even empty.
pub(crate) fn carry_off(from: &Path, to: &Path) -> io::Result<Option<io::Error>> {
    if let Some(parent) = to.parent() {
        make_private(parent)?;
    }
    if std::fs::rename(from, to).is_err() {
        if let Err(e) = copy(from, to) {
            let _ = remove_any(to);
            return Err(e);
        }
        if let Err(e) = remove_any(from) {
            return Ok(Some(e));
        }
    }
    Ok(None)
}

/// Puts one that [`take`] took back where it was. Where something of it is (a
/// file in use never left) that stays as it is, and the rest joins it. `Err`:
/// not all of it is back.
pub(crate) fn put_back(saved: &Path, original: &Path) -> io::Result<()> {
    if kind_of(saved)?.is_none() {
        // An earlier attempt did.
        return Ok(());
    }
    match kind_of(original)? {
        None => return take(saved, original).map(|_| ()),
        Some(there) if !there.is_dir() => return Ok(()),
        Some(_) => {}
    }
    let mut failed = None;
    for e in std::fs::read_dir(saved)? {
        let e = e?;
        let back = put_back(&e.path(), &original.join(e.file_name()));
        failed = failed.or(back.err());
    }
    failed.map_or(Ok(()), Err)
}

/// Removes one of them for good, links as links.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let folder = kind_of(path)?.is_some_and(|k| k.is_dir());
    remove_any(path)?;
    if folder {
        tidy(path);
    }
    Ok(())
}

/// After a conversation's folder went: its project's too, when that held
/// nothing else.
fn tidy(folder: &Path) {
    if let Some(project) = folder.parent() {
        let _ = std::fs::remove_dir(project);
    }
}

/// When anything of a folder, two levels down, last changed.
fn last_change(dir: &Path, depth: usize) -> Option<SystemTime> {
    let own = std::fs::symlink_metadata(dir).ok()?.modified().ok();
    let within = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let within = within.filter_map(|e| match e.file_type().ok()?.is_dir() {
        true if depth > 0 => last_change(&e.path(), depth - 1),
        _ => e.metadata().ok()?.modified().ok(),
    });
    within.chain(own).max()
}

/// What every conversation has in `roots`, with its id. What cannot be read
/// is left out.
fn all(roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut projects = Vec::new();
    let list = |dir: &PathBuf| entries(dir).unwrap_or_default();
    for e in roots.iter().filter(|r| is_ours(r)).flat_map(list) {
        let (name, kind) = (e.file_name(), e.file_type());
        if kind.as_ref().is_ok_and(|k| k.is_dir()) {
            projects.push(e.path());
        } else if kind.is_ok_and(|k| k.is_file()) {
            out.extend(named_after(&name).map(|id| (e.path(), id.to_string())));
        }
    }
    for e in projects.iter().flat_map(list) {
        let id = e.file_name().to_string_lossy().into_owned();
        if super::ids::is_session_id(&id) && e.file_type().is_ok_and(|k| k.is_dir()) {
            out.push((e.path(), id));
        }
    }
    out
}

/// Removes for good what is left of conversations no directory of `homes` has
/// any more, once nothing changed in it for `quiet`; how many went. Never of
/// one `in_use` names, and nothing at all while a directory cannot be read:
/// its conversations would look gone. For a server that is Claude Code's only
/// user there (`mother-claude-server`), never a person's computer.
pub fn clear_orphans(
    roots: &[PathBuf],
    homes: &[ClaudeHome],
    quiet: Duration,
    in_use: &dyn Fn(&str) -> bool,
) -> usize {
    let before = SystemTime::now().checked_sub(quiet);
    let gone = |id: &str| {
        homes
            .iter()
            .all(|h| find_transcripts(h, id).is_ok_and(|t| t.is_empty()))
    };
    let mut cleared = 0;
    for (path, id) in all(roots) {
        let old = last_change(&path, 2).is_some_and(|at| Some(at) < before);
        if !old || in_use(&id) || !gone(&id) {
            continue;
        }
        match remove(&path) {
            Ok(()) => cleared += 1,
            Err(e) => tracing::warn!(error = %e, "old temporary files stay"),
        }
    }
    cleared
}

/// On a server that is Claude Code's only user there: its folder for them is
/// made (`CLAUDE_CODE_TMPDIR`: with its data, so that a delete finds them
/// after an update too), and once a day what is left there of conversations
/// that are gone goes ([`clear_orphans`]).
pub async fn mind(state: AppState) {
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);
    if let Some(dir) = std::env::var_os(TMPDIR_ENV).map(PathBuf::from) {
        if let Err(e) = make_private(&dir) {
            tracing::warn!(error = %e, "no folder for Claude Code's temporary files");
        }
    }
    loop {
        let st = state.clone();
        let look = move || {
            let homes: Vec<ClaudeHome> = st.accounts.homes().into_iter().map(|(_, h)| h).collect();
            let open = |id: &str| super::transfer::ops::is_live(&st, id) || st.bridge.api.holds(id);
            clear_orphans(&st.claude_temp.roots(&homes), &homes, DAY, &open)
        };
        if let Ok(n @ 1..) = tokio::task::spawn_blocking(look).await {
            tracing::info!(files = n, "old temporary files removed");
        }
        tokio::time::sleep(DAY).await;
    }
}

/// Where this run's deletes look for them.
#[derive(Debug, Default)]
pub struct Temp {
    real: AtomicBool,
    named: RwLock<Option<Vec<PathBuf>>>,
}

impl Temp {
    /// The app runs for real: the person's own.
    pub fn enable_for_real(&self) {
        self.real.store(true, Ordering::SeqCst);
    }

    /// These instead (a test's).
    pub fn use_roots(&self, roots: Vec<PathBuf>) {
        *self.named.write().unwrap_or_else(|e| e.into_inner()) = Some(roots);
    }

    /// The places a delete looks in now.
    pub fn roots(&self, homes: &[ClaudeHome]) -> Vec<PathBuf> {
        let named = self.named.read().unwrap_or_else(|e| e.into_inner()).clone();
        match named {
            Some(roots) => roots,
            None if self.real.load(Ordering::SeqCst) => roots(homes),
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-4333-8444-555555555555";
    const OTHER: &str = "22222222-2222-4333-8444-555555555555";

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_conversations_files_are_found_by_its_id() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one"), dir.path().join("two"));
        // By its project's name, or by a hash of it.
        write(&one.join("-work-app").join(ID).join("images/1.jpg"), "abc");
        write(&two.join("0a0aea5c9120ba97").join(ID).join("started"), "");
        write(&one.join("-work-app").join(OTHER).join("started"), "");
        write(&one.join("loose"), "a file");
        // And loose files of its name.
        write(&one.join(format!("cache-break-state-{ID}.json")), "{}");
        write(&one.join(format!("cache-break-state-{OTHER}.json")), "{}");
        let roots = [one.clone(), one.clone(), two, dir.path().join("gone")];
        let found = of(&roots, ID).unwrap();
        assert_eq!(found.len(), 3, "each once: {found:?}");
        assert!(found.iter().all(|f| f.to_string_lossy().contains(ID)));
        assert_eq!(size_of(&one.join("-work-app").join(ID)), (1, 3));
        let total: u64 = found.iter().map(|f| size_of(f).1).sum();
        assert_eq!(total, 5);
        assert!(of(&roots, "../one").unwrap().is_empty(), "an id only");
        for f in &found {
            remove(f).unwrap();
        }
        assert!(of(&roots, ID).unwrap().is_empty());
        assert_eq!(of(&roots, OTHER).unwrap().len(), 2);
    }

    /// One that a program kept a file of open goes in part (Windows); an undo
    /// brings back what went, and leaves what never did.
    #[test]
    fn what_went_joins_what_stayed() {
        let dir = tempfile::tempdir().unwrap();
        let (saved, original) = (dir.path().join("saved"), dir.path().join("p/id"));
        write(&saved.join("images/1.jpg"), "one");
        write(&saved.join("images/2.jpg"), "two");
        write(&saved.join("tasks/a.output"), "out");
        write(&original.join("images/2.jpg"), "still open");
        put_back(&saved, &original).unwrap();
        let read = |name: &str| std::fs::read_to_string(original.join(name)).unwrap();
        assert_eq!(read("images/1.jpg"), "one");
        assert_eq!(read("images/2.jpg"), "still open");
        assert_eq!(read("tasks/a.output"), "out");
        put_back(&dir.path().join("gone"), &original).unwrap();
        // A loose file is one of them too.
        let (loose, there) = (
            dir.path().join("loose.json"),
            dir.path().join("t/loose.json"),
        );
        write(&there, "{}");
        assert!(take(&there, &loose).unwrap().is_none());
        assert!(!there.exists() && there.parent().unwrap().is_dir());
        put_back(&loose, &there).unwrap();
        assert!(there.is_file() && !loose.exists());
    }

    #[test]
    fn a_test_looks_nowhere_unless_it_says_where() {
        let temp = Temp::default();
        assert!(temp.roots(&[]).is_empty());
        temp.use_roots(vec!["/x".into()]);
        temp.enable_for_real();
        assert_eq!(temp.roots(&[]), [PathBuf::from("/x")]);
    }

    #[test]
    fn it_is_where_the_settings_say_too() {
        let dir = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(dir.path());
        let elsewhere = dir.path().join("elsewhere");
        let set = |v: serde_json::Value| {
            let text = serde_json::json!({ "env": { TMPDIR_ENV: v } }).to_string();
            std::fs::write(dir.path().join("settings.json"), text).unwrap();
            roots(std::slice::from_ref(&home))
        };
        let own = elsewhere.join(folder_name());
        assert!(set(serde_json::json!(elsewhere)).contains(&own));
        let without = set(serde_json::json!("relative"));
        assert_eq!(without, roots(&[]), "a whole path, or none");
        let tmp = std::env::temp_dir().join(folder_name());
        assert!(without.contains(&tmp));
        assert_eq!(folder_name() == "claude", cfg!(windows));
    }

    #[test]
    fn what_outlived_its_conversation_is_cleared_once_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let home = ClaudeHome::with_base(dir.path().join("home"));
        let root = dir.path().join("root");
        const OPEN: &str = "33333333-2222-4333-8444-555555555555";
        let own = |id: &str| root.join("-shop-p1").join(id);
        let loose = |id: &str| root.join(format!("cache-break-state-{id}.json"));
        for id in [ID, OTHER, OPEN] {
            write(&own(id).join("images/1.jpg"), "a board");
            write(&loose(id), "{}");
        }
        write(&root.join("-shop-p1/not-a-conversation/x"), "");
        write(&home.projects_dir().join(format!("p/{OTHER}.jsonl")), "{}");
        let roots = [root.clone()];
        let missing = ClaudeHome::with_base(dir.path().join("a disk that is not connected"));
        let homes = [home, missing];
        let open = |id: &str| id == OPEN;
        let clear = |homes: &[ClaudeHome], ms| {
            clear_orphans(&roots, homes, Duration::from_millis(ms), &open)
        };
        assert_eq!(clear(&homes[..1], 3_600_000), 0, "in use a moment ago");
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(clear(&homes, 1), 0, "one of them may have it");
        assert_eq!(clear(&homes[..1], 1), 2);
        assert!(!own(ID).exists() && !loose(ID).exists());
        assert!(own(OTHER).join("images/1.jpg").is_file(), "it is there");
        assert!(own(OPEN).exists() && loose(OPEN).exists(), "it is open");
        assert!(root.join("-shop-p1/not-a-conversation/x").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let kept = dir.path().join("kept");
        write(&kept.join(ID).join("precious.txt"), "keep me");
        write(&root.join("p").join(ID).join("tasks/a.output"), "out");
        // A task's output may be a link to a transcript.
        let task = root.join("p").join(ID).join("tasks/b.output");
        symlink(kept.join(ID).join("precious.txt"), &task).unwrap();
        // A linked project, a linked conversation, a linked root.
        symlink(&kept, root.join("linked")).unwrap();
        std::fs::create_dir(root.join("q")).unwrap();
        symlink(kept.join(ID), root.join("q").join(ID)).unwrap();
        symlink(&root, dir.path().join("alias")).unwrap();
        let roots = [root.clone(), dir.path().join("alias")];
        let found = of(&roots, ID).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(size_of(&found[0]).0, 2);

        // Copied where a rename cannot go, the link stays one.
        let to = dir.path().join("undo/0");
        copy(&found[0], &to).unwrap();
        let link = to.join("tasks/b.output");
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        let mode = std::fs::metadata(&to).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "nobody else reads the pictures");
        std::fs::remove_dir_all(&to).unwrap();

        assert!(take(&found[0], &to).unwrap().is_none());
        assert!(!found[0].exists() && to.join("tasks/a.output").is_file());
        assert!(kept.join(ID).join("precious.txt").is_file());
    }
}
