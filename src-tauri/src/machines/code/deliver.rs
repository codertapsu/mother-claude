//! A task's deliverables, as Mother Claude checks them at its `task_done`
//! (docs/TEAMS.md "Deliverables"): the files its packet names, relative to
//! its role's folder — in the commit Mother Claude recorded when the role
//! commits its work ([`in_commit`]), else as each file is in the folder
//! ([`in_folder`]). Read only.
//!
//! Git plumbing through [`GitRunner`] (`ls-tree`): the commits are ones
//! Mother Claude read itself, checked as full object ids all the same, and
//! every path passed [`safe_rel_path`], follows `--` and is matched
//! literally (`--literal-pathspecs`). `ls-tree` runs no filter, diff driver
//! or hook of the repository's. In a folder a file counts only inside it
//! once its links are resolved.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::check::{hex, is_oid, safe_rel_path};
use super::git::{GitOp, GitRunner};
use super::repo::repo_info;
use super::types::{io_err, CodeError};

/// How many files a task names to deliver, at most.
pub const MAX_DELIVERABLES: usize = 10;
/// The largest file a folder's check keeps the SHA-256 of: what is larger
/// is never shown, so nothing compares it later.
pub const HASHED_MAX: u64 = 5 << 20;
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
    /// In a folder: its content's SHA-256, when it is at most
    /// [`HASHED_MAX`] bytes (a later read says whether it changed since).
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
    repo_info(&op, folder)?;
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
            FileCheck {
                path: p.clone(),
                state,
                bytes: e.size,
                blob: Some(e.oid.clone()),
                sha256: None,
            }
        })
        .collect())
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
/// milliseconds), written after then, by [`SINCE_GRACE_MS`]. A file of at
/// most [`HASHED_MAX`] bytes keeps its SHA-256. For a folder that is no
/// git repository, or whose role does not commit its work.
pub fn in_folder(
    folder: &Path,
    paths: &[String],
    since: Option<i64>,
) -> Result<Vec<FileCheck>, CodeError> {
    check_asked(paths)?;
    // Compared, never shown: the system's own form (on Windows `\\?\`),
    // which resolves every link, also on a long path.
    let root = std::fs::canonicalize(folder)
        .map_err(io_err(format!("read the folder {}", folder.display())))?;
    if !root.is_dir() {
        return Err(CodeError::Io {
            what: format!("read the folder {}", folder.display()),
            source: std::io::Error::other("not a folder"),
        });
    }
    Ok(paths.iter().map(|p| file_in(&root, p, since)).collect())
}

/// [`in_folder`]'s check of one file, in the folder `root` (its links
/// resolved).
fn file_in(root: &Path, rel: &str, since: Option<i64>) -> FileCheck {
    // Component by component: below a `\\?\` root a `/` is no separator.
    let joined = rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c));
    let Ok(real) = std::fs::canonicalize(&joined) else {
        return FileCheck::of(rel, FileState::Missing);
    };
    // A link that leads out of the folder is no file of its.
    if !real.starts_with(root) {
        return FileCheck::of(rel, FileState::NotAFile);
    }
    let Ok(meta) = std::fs::metadata(&real) else {
        return FileCheck::of(rel, FileState::Missing);
    };
    if !meta.is_file() {
        return FileCheck::of(rel, FileState::NotAFile);
    }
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
    let sha256 = match bytes {
        1..=HASHED_MAX => sha256_of(&real),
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

/// The SHA-256 of the file at `path`, read at most [`HASHED_MAX`] bytes
/// far; `None` when it cannot be read.
pub fn sha256_of(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut reader = file.take(HASHED_MAX);
    let mut buf = vec![0u8; 64 << 10];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return None,
        }
    }
    Some(hex(&hasher.finalize()))
}
