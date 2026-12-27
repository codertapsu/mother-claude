//! A task's deliverables, as Mother Claude checks them at its `task_done`
//! (docs/TEAMS.md "Deliverables"): the files its packet names, relative to
//! its role's folder — in the commit Mother Claude recorded when the role
//! commits its work ([`in_commit`]), else as each file is in the folder
//! ([`in_folder`]) — and, later, one of them read for the people who look
//! at the task: the object that check recorded ([`read_blob`]), else the
//! file as it is in the folder now ([`read_in_folder`]). Read only.
//!
//! Git plumbing through [`GitRunner`] (`ls-tree`, `cat-file`): the commits
//! and objects are ones Mother Claude read itself, checked as full object
//! ids all the same, and every path passed [`safe_rel_path`], follows `--`
//! and is matched literally (`--literal-pathspecs`). Neither runs a filter,
//! diff driver or hook of the repository's; a file the repository keeps with
//! Git LFS is read where LFS has it, never as the text that points at it. In
//! a folder a file counts only inside it once its links are resolved.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::check::{is_oid, safe_rel_path, sha256_hex};
use super::git::{trim_text, GitOp, GitRunner};
use super::hashed::{hash_within, HASHED_MAX};
use super::repo::repo_info;
use super::snapshot::{lfs_object, lfs_pointer, LFS_POINTER_MAX};
use super::types::{io_err, CodeError};

/// How many files a task names to deliver, at most.
pub const MAX_DELIVERABLES: usize = 10;
/// How long a folder's check waits for the SHA-256 of all its files: a later
/// look says whether one changed since only when the check knew it.
const HASH_WAIT: Duration = Duration::from_secs(8);
/// The most of a file one read holds: a larger one is played or saved from
/// where it is, never read whole.
pub const READ_MAX: u64 = 5 << 20;
/// How many first bytes of a file tell its kind.
pub const HEAD: usize = 64;
/// The largest file taken out of a repository to be played or saved.
pub const TAKEN_MAX: u64 = 4 << 30;
/// A file in a folder reads as unchanged only when it was last written this
/// long before its task was first handed out: a clock on another computer
/// may be a little off, and a refusal must never come from that.
pub const SINCE_GRACE_MS: i64 = 120_000;

/// What a check found of one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileState {
    /// There, not empty, and changed by the task's work.
    Ok,
    /// Not there.
    Missing,
    /// There, with nothing in it.
    Empty,
    /// The same as where the task's work started.
    Unchanged,
    /// A link, a folder or a submodule, not a file.
    NotAFile,
    /// Not checked. (A state a newer version sends reads as this.)
    #[default]
    #[serde(other)]
    NotChecked,
}

/// One file a task names to deliver, as a check found it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCheck {
    /// As the task names it.
    pub path: String,
    pub state: FileState,
    /// Its size.
    #[serde(default)]
    pub bytes: u64,
    /// In a commit: its object there (what a later read reads).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    /// In a folder: its content's SHA-256, when it was known in time
    /// ([`HASH_WAIT`]; a later read says whether it changed since).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl FileCheck {
    fn of(path: &str, state: FileState) -> Self {
        Self {
            path: path.to_string(),
            state,
            ..Self::default()
        }
    }
}

/// The paths a check is asked: at most [`MAX_DELIVERABLES`], each a
/// relative path that stays below the folder ([`safe_rel_path`]).
fn check_asked(paths: &[String]) -> Result<(), CodeError> {
    if paths.len() > MAX_DELIVERABLES {
        return Err(CodeError::Invalid {
            what: "number of deliverables",
            value: paths.len().to_string(),
        });
    }
    if let Some(bad) = paths.iter().find(|p| !safe_rel_path(p)) {
        return Err(CodeError::Invalid {
            what: "path",
            value: bad.clone(),
        });
    }
    Ok(())
}

/// The files `paths` — relative to `folder`, a folder in a git repository —
/// as the commit `head` holds them: there, a regular file (never a link,
/// a folder or a submodule), not empty, and not the same as in `base`, the
/// commit the task's work started from (when one was recorded).
pub fn in_commit(
    git: &GitRunner,
    folder: &Path,
    base: Option<&str>,
    head: &str,
    paths: &[String],
) -> Result<Vec<FileCheck>, CodeError> {
    check_asked(paths)?;
    for id in std::iter::once(head).chain(base) {
        if !is_oid(id) {
            return Err(CodeError::Invalid {
                what: "commit",
                value: id.to_string(),
            });
        }
    }
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    for id in std::iter::once(head).chain(base) {
        if op.rev(folder, &format!("{id}^{{commit}}"))?.is_none() {
            return Err(CodeError::Invalid {
                what: "commit (not in this repository)",
                value: id.to_string(),
            });
        }
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let at_head = entries(&op, folder, head, paths)?;
    let at_base = match base {
        Some(b) => entries(&op, folder, b, paths)?,
        None => HashMap::new(),
    };
    Ok(paths
        .iter()
        .map(|p| {
            let Some(e) = at_head.get(p) else {
                return FileCheck::of(p, FileState::Missing);
            };
            if !e.is_file() {
                return FileCheck::of(p, FileState::NotAFile);
            }
            let state = match e.size {
                0 => FileState::Empty,
                _ if at_base.get(p).is_some_and(|b| b.oid == e.oid) => FileState::Unchanged,
                _ => FileState::Ok,
            };
            // (One kept with Git LFS is as large as what it points at.)
            let kept = in_lfs(&op, &info.common_dir, folder, &e.oid, e.size);
            FileCheck {
                path: p.clone(),
                state,
                bytes: kept.map_or(e.size, |(_, size)| size),
                blob: Some(e.oid.clone()),
                sha256: None,
            }
        })
        .collect())
}

/// Where Git LFS keeps the file the object `blob`, `size` bytes of the
/// repository `folder` is in, only points at, and its own size; `None`: the
/// object is the file.
fn in_lfs(
    op: &GitOp,
    common_dir: &Path,
    folder: &Path,
    blob: &str,
    size: u64,
) -> Option<(PathBuf, u64)> {
    if size > LFS_POINTER_MAX {
        return None;
    }
    let text = op.git(folder, &["cat-file", "blob", blob]).ok()?;
    let (oid, size) = lfs_pointer(&text)?;
    Some((lfs_object(common_dir, &oid), size))
}

/// One entry of a tree, as `ls-tree -l` names it.
struct Entry {
    mode: String,
    kind: String,
    oid: String,
    size: u64,
}

impl Entry {
    /// A regular file: never a link (`120000`), a folder or a submodule.
    fn is_file(&self) -> bool {
        self.kind == "blob" && matches!(self.mode.as_str(), "100644" | "100755")
    }
}

/// The entries of `commit` at `paths`, relative to `folder` (a folder of
/// the repository: git reads the paths from there and names them so).
fn entries(
    op: &GitOp,
    folder: &Path,
    commit: &str,
    paths: &[String],
) -> Result<HashMap<String, Entry>, CodeError> {
    let out = op
        .cmd(folder)
        .args(["--literal-pathspecs", "ls-tree", "-l", "-z", commit, "--"])
        .args(paths)
        .raw()?;
    let mut found = HashMap::new();
    for record in out.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let Some(tab) = record.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let (meta, path) = (&record[..tab], &record[tab + 1..]);
        let meta = String::from_utf8_lossy(meta);
        let mut parts = meta.split_whitespace();
        let (Some(mode), Some(kind), Some(oid), Some(size)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Ok(path) = std::str::from_utf8(path) else {
            continue;
        };
        found.insert(
            path.to_string(),
            Entry {
                mode: mode.to_string(),
                kind: kind.to_string(),
                oid: oid.to_string(),
                size: size.parse().unwrap_or(0),
            },
        );
    }
    Ok(found)
}

/// The files `paths` — relative to `folder` — as they are in it now: each
/// inside the folder once its links are resolved, a regular file, not
/// empty, and, with `since` (when its task was first handed out, in
/// milliseconds), written after then, by [`SINCE_GRACE_MS`]. A file whose
/// SHA-256 is known within [`HASH_WAIT`] keeps it. For a folder that is no
/// git repository, or whose role does not commit its work.
pub fn in_folder(
    folder: &Path,
    paths: &[String],
    since: Option<i64>,
) -> Result<Vec<FileCheck>, CodeError> {
    check_asked(paths)?;
    let (root, until) = (root_of(folder)?, Instant::now() + HASH_WAIT);
    let check = |p: &String| file_in(&root, p, since, until);
    Ok(paths.iter().map(check).collect())
}

/// `folder` with its links resolved — compared, never shown: the system's
/// own form (on Windows `\\?\`), which resolves every link, also on a long
/// path — or why it cannot be read.
fn root_of(folder: &Path) -> Result<PathBuf, CodeError> {
    let root = std::fs::canonicalize(folder)
        .map_err(io_err(format!("read the folder {}", folder.display())))?;
    if !root.is_dir() {
        return Err(CodeError::Io {
            what: format!("read the folder {}", folder.display()),
            source: std::io::Error::other("not a folder"),
        });
    }
    Ok(root)
}

/// The file `rel` names in the folder `root` (its links resolved), once its
/// own links are resolved: inside the folder and a regular file — or what
/// it is instead, not there or no file of the folder's (a link that leads
/// out of it, a folder).
fn resolve_in(root: &Path, rel: &str) -> Result<(PathBuf, std::fs::Metadata), FileState> {
    // Component by component: below a `\\?\` root a `/` is no separator.
    let joined = rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
    let real = std::fs::canonicalize(&joined).map_err(|_| FileState::Missing)?;
    if !real.starts_with(root) {
        return Err(FileState::NotAFile);
    }
    let meta = std::fs::metadata(&real).map_err(|_| FileState::Missing)?;
    if !meta.is_file() {
        return Err(FileState::NotAFile);
    }
    Ok((real, meta))
}

/// [`in_folder`]'s check of one file, in the folder `root` (its links
/// resolved), its SHA-256 waited for until `until`.
fn file_in(root: &Path, rel: &str, since: Option<i64>, until: Instant) -> FileCheck {
    let (real, meta) = match resolve_in(root, rel) {
        Ok(found) => found,
        Err(state) => return FileCheck::of(rel, state),
    };
    let bytes = meta.len();
    let written = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok());
    let state = match (bytes, since, written) {
        (0, _, _) => FileState::Empty,
        (_, Some(since), Some(at)) if at.saturating_add(SINCE_GRACE_MS) < since => {
            FileState::Unchanged
        }
        _ => FileState::Ok,
    };
    let wait = until.saturating_duration_since(Instant::now());
    let sha256 = match bytes {
        1..=HASHED_MAX => hash_within(&real, wait).known(),
        _ => None,
    };
    FileCheck {
        path: rel.to_string(),
        state,
        bytes,
        blob: None,
        sha256,
    }
}

/// One delivered file, as a read found it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileRead {
    /// `Ok` (or `Empty`); else what it is instead: `Missing` — no longer
    /// there, or no object of the repository's — or `NotAFile`.
    pub state: FileState,
    /// Its size.
    pub size: u64,
    /// What it holds; `None` when it is larger than the read's limit, or
    /// there is nothing to read.
    pub bytes: Option<Vec<u8>>,
    /// The SHA-256 of what it holds, when that was read.
    pub sha256: Option<String>,
    /// It is not known yet: its computer hashes it.
    pub hashing: bool,
    /// Kept with Git LFS, which does not have it on this computer.
    pub not_fetched: bool,
    /// Its first [`HEAD`] bytes, also of one too large to be read.
    pub head: Vec<u8>,
    /// The file itself, its links resolved (compared, never shown): in a
    /// folder, or where Git LFS has a commit's.
    pub real: Option<PathBuf>,
}

impl FileRead {
    fn of(state: FileState) -> Self {
        Self {
            state,
            ..Self::default()
        }
    }

    /// `bytes`, unless there are more than `max` of them (a file that grew
    /// while it was read is never shown cut).
    fn held(bytes: Vec<u8>, max: u64, real: Option<PathBuf>) -> Self {
        let size = bytes.len() as u64;
        if size > max {
            return Self {
                state: FileState::Ok,
                size,
                real,
                ..Self::default()
            };
        }
        Self {
            state: match size {
                0 => FileState::Empty,
                _ => FileState::Ok,
            },
            size,
            sha256: Some(sha256_hex(&bytes)),
            head: bytes[..bytes.len().min(HEAD)].to_vec(),
            bytes: Some(bytes),
            real,
            ..Self::default()
        }
    }
}

/// The object `blob` — a file a task's check found in a commit — of the
/// repository `folder` is in, at most `max` bytes of it: what that commit
/// held, whatever the folder holds now; one kept with Git LFS as LFS has it
/// here. `Missing` when the repository has no such object (any more),
/// `NotAFile` when it is no file.
pub fn read_blob(
    git: &GitRunner,
    folder: &Path,
    blob: &str,
    max: u64,
) -> Result<FileRead, CodeError> {
    if !is_oid(blob) {
        return Err(CodeError::Invalid {
            what: "file object",
            value: blob.to_string(),
        });
    }
    let op = git.begin()?;
    let info = repo_info(&op, folder)?;
    let found = op
        .cmd(folder)
        .args(["cat-file", "--batch-check=%(objecttype) %(objectsize)"])
        .input(format!("{blob}\n"))
        .raw()?;
    // `blob 120`, or `<id> missing`.
    let found = trim_text(&found);
    let mut parts = found.split_whitespace();
    let (kind, size) = match (parts.next(), parts.next().map(str::parse::<u64>)) {
        (Some(kind), Some(Ok(size))) => (kind, size),
        _ => return Ok(FileRead::of(FileState::Missing)),
    };
    if kind != "blob" {
        return Ok(FileRead::of(FileState::NotAFile));
    }
    if let Some((at, size)) = in_lfs(&op, &info.common_dir, folder, blob, size) {
        // Never through a link out of where LFS keeps its objects, and only
        // what the commit names: an object is called by its SHA-256.
        let kept = std::fs::canonicalize(info.common_dir.join("lfs")).ok();
        let real = std::fs::canonicalize(&at).ok();
        let real = real.filter(|r| kept.is_some_and(|k| r.starts_with(k)) && r.is_file());
        let named = |r: &FileRead| {
            let sha = r.sha256.as_deref();
            sha.is_none_or(|sha| at.file_name().is_some_and(|n| n.to_string_lossy() == sha))
        };
        let read = match real.and_then(|r| Some((r.metadata().ok()?.len(), r))) {
            Some((len, real)) if len == size => Some(read_file(real, len, max, blob)?),
            _ => None,
        };
        return Ok(read.filter(named).unwrap_or(FileRead {
            state: FileState::Ok,
            size,
            not_fetched: true,
            ..FileRead::default()
        }));
    }
    if size > max {
        let first = op.cmd(folder).args(["cat-file", "blob", blob]);
        return Ok(FileRead {
            state: FileState::Ok,
            size,
            head: first.raw_capped(HEAD)?.0,
            ..FileRead::default()
        });
    }
    let cap = usize::try_from(max.saturating_add(1)).unwrap_or(usize::MAX);
    let (bytes, _) = op
        .cmd(folder)
        .args(["cat-file", "blob", blob])
        .raw_capped(cap)?;
    Ok(FileRead::held(bytes, max, None))
}

/// The object `blob` of the repository `folder` is in, into the new file
/// `to`, and what it is (never its bytes). `Missing` and `NotAFile` as
/// [`read_blob`] says; one of more than [`TAKEN_MAX`] bytes stays where it
/// is, and so does one Git LFS keeps.
pub fn take_blob(
    git: &GitRunner,
    folder: &Path,
    blob: &str,
    to: &Path,
) -> Result<FileRead, CodeError> {
    // (What it is and how large, as a read of none of it says.)
    let found = read_blob(git, folder, blob, 0)?;
    let taken = found.real.is_none() && !found.not_fetched && found.size <= TAKEN_MAX;
    if found.state != FileState::Ok || !taken {
        return Ok(found);
    }
    let op = git.begin()?;
    op.cmd(folder)
        .args(["cat-file", "blob", blob])
        .into_file(to)?;
    Ok(found)
}

/// The first [`HEAD`] bytes of the file at `path`; none when it cannot be
/// read.
fn head_of(path: &Path) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEAD);
    if let Ok(f) = std::fs::File::open(path) {
        let _ = f.take(HEAD as u64).read_to_end(&mut out);
    }
    out
}

/// The file `rel` in `folder` as it is now, at most `max` bytes of it:
/// inside the folder once its links are resolved and a regular file, as
/// [`in_folder`] checks it — `Missing` or `NotAFile` otherwise.
pub fn read_in_folder(folder: &Path, rel: &str, max: u64) -> Result<FileRead, CodeError> {
    if !safe_rel_path(rel) {
        return Err(CodeError::Invalid {
            what: "path",
            value: rel.to_string(),
        });
    }
    let root = root_of(folder)?;
    let (real, meta) = match resolve_in(&root, rel) {
        Ok(found) => found,
        Err(state) => return Ok(FileRead::of(state)),
    };
    read_file(real, meta.len(), max, rel)
}

/// The file at `real`, `size` bytes: at most `max` of them, else its first.
/// `named`: what an error calls it.
fn read_file(real: PathBuf, size: u64, max: u64, named: &str) -> Result<FileRead, CodeError> {
    if size > max {
        return Ok(FileRead {
            state: FileState::Ok,
            size,
            head: head_of(&real),
            real: Some(real),
            ..FileRead::default()
        });
    }
    let Ok(file) = std::fs::File::open(&real) else {
        return Ok(FileRead::of(FileState::Missing));
    };
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    file.take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(io_err(format!("read {named}")))?;
    Ok(FileRead::held(bytes, max, Some(real)))
}
