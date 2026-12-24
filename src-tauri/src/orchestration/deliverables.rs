//! Reading a file a task delivered (docs/TEAMS.md "Deliverables"), for the
//! people who look at the task, on the desktop and on a paired phone
//! (`GET /api/teams/{id}/tasks/{task}/deliverables/{n}`). Only a file the
//! board names — the task's `n`th deliverable, never a path a request
//! names — and only one Mother Claude's check found there at its
//! `task_done`:
//!
//! * where its role commits its work, the object that check found in the
//!   commit the board recorded (`code::read_blob`), whatever the folder
//!   holds now;
//! * else the file as it is in its role's folder now
//!   (`code::read_in_folder`; for a role in place on another computer,
//!   read there), and whether it changed since that check (its SHA-256).
//!
//! Text up to [`TEXT_MAX`] (UTF-8; Markdown for `.md`, rendered by the
//! screen's escaping renderer) or an image up to [`IMAGE_MAX`], told by its
//! first bytes (PNG, JPEG, GIF, WebP). Never a web page (by its name or its
//! first bytes), anything else that is no text, a file whose name usually
//! holds secrets (the browser's upload list) or one in a config directory
//! or Mother Claude's data folder.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{json, Value};

use super::board::{size_words, Delivered, DeliveredState, Task, TaskStatus};
use super::teams::Team;
use super::work::checkout_of;
use crate::machines::code::{self, FileState};
use crate::server::error::ApiError;
use crate::state::AppState;

/// The most text shown.
pub const TEXT_MAX: usize = 256 << 10;
/// The largest image shown, and the most of a file a read reads.
pub const IMAGE_MAX: u64 = code::HASHED_MAX;

/// Why a delivered file is not shown.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("No task {0} on this board.")]
    NoTask(u64),
    /// The task names no such file.
    #[error("{0}")]
    NoFile(String),
    /// Never shown, whatever it holds: a name that usually holds secrets, a
    /// place of Claude Code's or Mother Claude's.
    #[error("{0}")]
    Refused(String),
    /// Nothing delivered to show: the task is not finished, its check found
    /// no file, or none is there any more.
    #[error("{0}")]
    NotDelivered(String),
    /// On another computer, which cannot read it now.
    #[error("{0}")]
    Elsewhere(String),
    #[error("{0}")]
    TooLarge(String),
    /// A web page, or no text or image Mother Claude shows.
    #[error("{0}")]
    NotShown(String),
    /// Git or the folder could not be read.
    #[error("{0}")]
    Failed(String),
}

impl ReadError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoTask(_) => "task_not_found",
            Self::NoFile(_) => "deliverable_not_found",
            Self::Refused(_) => "deliverable_refused",
            Self::NotDelivered(_) => "not_delivered",
            Self::Elsewhere(_) => "deliverable_elsewhere",
            Self::TooLarge(_) => "deliverable_too_large",
            Self::NotShown(_) => "deliverable_not_shown",
            Self::Failed(_) => "read_failed",
        }
    }

    pub fn into_api(self) -> ApiError {
        use axum::http::StatusCode;
        let code = self.code();
        let message = self.to_string();
        match self {
            Self::NoTask(_) | Self::NoFile(_) => ApiError::not_found(code, message),
            Self::Refused(_) => ApiError::forbidden(code, message),
            Self::NotDelivered(_) | Self::Elsewhere(_) => ApiError::conflict(code, message),
            Self::TooLarge(_) => ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, code, message),
            Self::NotShown(_) => ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, code, message),
            Self::Failed(_) => ApiError::unprocessable(code, message),
        }
    }
}

/// How a delivered file is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// UTF-8 text (a byte-order mark left out), as Markdown or as it is.
    Text { text: String, markdown: bool },
    /// An image, its type told by its first bytes.
    Image { mime: &'static str },
}

/// Task `id` and the `n`th file (from 1) it names to deliver.
fn named(state: &AppState, team: &Team, id: u64, n: usize) -> Result<(Task, String), ReadError> {
    let task = state
        .teams
        .boards
        .read(&team.project, |b| b.get(id).cloned())
        .ok_or(ReadError::NoTask(id))?;
    let path = n.checked_sub(1).and_then(|i| task.deliverables.get(i));
    if let Some(path) = path.cloned() {
        return Ok((task, path));
    }
    Err(ReadError::NoFile(match task.deliverables.len() {
        0 => format!("Task {id} names no file to deliver."),
        1 => format!("Task {id} names one file to deliver: there is no file {n}."),
        k => format!("Task {id} names {k} files to deliver: there is no file {n}."),
    }))
}

/// Where the `n`th file task `id` delivered is on this computer now, for the
/// file manager, which shows it without opening it: its role's folder — its
/// own worktree first while that work waits to be merged. A file no folder
/// here has (its role works elsewhere, its worktree has moved on) is saved
/// instead.
pub fn place_of(state: &AppState, team: &Team, id: u64, n: usize) -> Result<PathBuf, ReadError> {
    let (task, path) = named(state, team, id, n)?;
    recorded(&task, &path)?;
    let role = task.role.as_deref().and_then(|r| team.role(r));
    let here = |f: super::teams::RoleFolder| f.machine.is_none().then(|| PathBuf::from(f.path));
    let folder = role.and_then(|r| team.folder_of(r)).and_then(here);
    let own = role.and_then(|r| checkout_of(team, r)).map(|c| c.path);
    let merged = task.status == TaskStatus::Done && task.unmerged().is_none();
    // Work that is not merged yet is in its role's own checkout alone: the
    // folder still has the file as it was before.
    let places = if merged { [folder, own] } else { [own, None] };
    places
        .into_iter()
        .flatten()
        .find_map(|root| {
            crate::claude::ids::under_root(&root, &joined(&root, &path)).filter(|f| f.is_file())
        })
        .map(|f| dunce::simplified(&f).to_path_buf())
        .ok_or_else(|| {
            ReadError::NotDelivered(format!(
                "{path} is in no folder of this computer now: save it instead."
            ))
        })
}

/// The `n`th file (from 1) task `id` names to deliver, as Mother Claude
/// shows it: `{task, n, path, size, from: commit|folder, kind: text|image,
/// mime, format: markdown|plain and text (text) or data (an image, in
/// base64), blob (from a commit), sha256 and changedSince (from a folder:
/// whether it differs from what the check found, when that kept a
/// hash)}`.
pub async fn read(state: &AppState, team: &Team, id: u64, n: usize) -> Result<Value, ReadError> {
    let (task, path) = named(state, team, id, n)?;
    refuse_name(&path)?;
    let recorded = recorded(&task, &path)?;
    let role = task.role.as_deref().and_then(|r| team.role(r));
    let in_place = match &task.remote {
        Some(w) => w.in_place,
        None => role.is_some_and(|r| team.in_place_on(r).is_some()),
    };
    let forbidden = crate::extension::upload::config_dirs(state);
    let (read, from) = if let Some(blob) = recorded.blob.clone() {
        // Where the board recorded its commit: its role's folder here,
        // whose repository holds the objects of its worktrees too.
        let repo = PathBuf::from(match role {
            Some(r) => team.project_of(&r.id),
            None => team.project.clone(),
        });
        let resolved = dunce::canonicalize(&repo).ok();
        for root in std::iter::once(&repo).chain(resolved.as_ref()) {
            refuse_place(&forbidden, &joined(root, &path), &path)?;
        }
        let git = state.machines.moves.git();
        let read =
            tokio::task::spawn_blocking(move || code::read_blob(&git, &repo, &blob, IMAGE_MAX))
                .await
                .map_err(|e| ReadError::Failed(e.to_string()))?
                .map_err(|e| {
                    ReadError::Failed(format!("{path} could not be read in its repository: {e}"))
                })?;
        (read, "commit")
    } else if in_place {
        let Some(role) = role else {
            return Err(gone(id, &path));
        };
        let read = crate::machines::work::roles::lead::deliverable(state, team, &role.id, &path)
            .await
            .map_err(|e| match e.code.as_str() {
                "deliverable_refused" => ReadError::Refused(e.message),
                _ => ReadError::Elsewhere(e.message),
            })?;
        (read, "folder")
    } else if let Some(c) = role.and_then(|r| checkout_of(team, r)) {
        refuse_place(&forbidden, &joined(&c.path, &path), &path)?;
        let rel = path.clone();
        let read =
            tokio::task::spawn_blocking(move || code::read_in_folder(&c.path, &rel, IMAGE_MAX))
                .await
                .map_err(|e| ReadError::Failed(e.to_string()))?
                .map_err(|e| {
                    ReadError::Failed(format!("{path} could not be read in its folder: {e}"))
                })?;
        if let Some(real) = &read.real {
            refuse_place(&forbidden, dunce::simplified(real), &path)?;
        }
        (read, "folder")
    } else {
        return Err(gone(id, &path));
    };
    let bytes = match (read.state, read.bytes.as_deref()) {
        (FileState::Ok | FileState::Empty, Some(bytes)) => bytes,
        (FileState::Ok | FileState::Empty, None) => return Err(too_large(&path, read.size)),
        (FileState::NotAFile, _) => {
            return Err(ReadError::NotDelivered(format!(
                "{path} is now a link or a folder, not a file."
            )))
        }
        _ => {
            return Err(ReadError::NotDelivered(match from {
                "commit" => format!(
                    "{path} is no longer in its repository: the commit task {id} ended at is \
                     gone from it."
                ),
                _ => format!("{path} is no longer in its folder."),
            }))
        }
    };
    let mut out = json!({
        "task": id,
        "n": n,
        "path": path,
        "size": bytes.len(),
        "from": from,
    });
    match shown(&path, bytes)? {
        Shown::Text { text, markdown } => {
            out["kind"] = json!("text");
            out["format"] = json!(if markdown { "markdown" } else { "plain" });
            out["mime"] = json!(if markdown {
                "text/markdown"
            } else {
                "text/plain"
            });
            out["text"] = json!(text);
        }
        Shown::Image { mime } => {
            out["kind"] = json!("image");
            out["mime"] = json!(mime);
            out["data"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
    }
    if from == "commit" {
        out["blob"] = json!(recorded.blob);
    } else {
        if let Some(sha) = &read.sha256 {
            out["sha256"] = json!(sha);
        }
        if let Some(kept) = &recorded.sha256 {
            out["changedSince"] = json!(read.sha256.as_ref() != Some(kept));
        }
    }
    Ok(out)
}

/// What the check at task `task`'s `task_done` found of `path`, when it
/// found the file there; else why there is nothing to show.
fn recorded(task: &Task, path: &str) -> Result<Delivered, ReadError> {
    let id = task.id;
    let Some(report) = task.result.as_ref() else {
        return Err(ReadError::NotDelivered(format!(
            "Task {id} is not finished: Mother Claude shows the files it delivers once its role \
             has finished it."
        )));
    };
    let found = report
        .delivered
        .iter()
        .find(|d| d.path == path)
        .cloned()
        .unwrap_or_else(|| Delivered::unchecked(path));
    match found.state {
        DeliveredState::Ok => Ok(found),
        DeliveredState::NotChecked => Err(ReadError::NotDelivered(format!(
            "{path} was not checked when task {id} was finished, so Mother Claude has nothing \
             of it to show."
        ))),
        s => Err(ReadError::NotDelivered(format!(
            "{path} {} as task {id} was finished: there is nothing it delivered to show.",
            s.words()
        ))),
    }
}

/// Nothing on this computer to read it in.
fn gone(id: u64, path: &str) -> ReadError {
    ReadError::NotDelivered(format!(
        "{path} cannot be read now: task {id}'s role is no longer in this team, or has no \
         folder here."
    ))
}

/// A name never shown, whatever it holds.
fn refuse_name(path: &str) -> Result<(), ReadError> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if crate::extension::upload::secret_file(name) {
        return Err(ReadError::Refused(format!(
            "{name} usually holds secrets: Mother Claude never shows it. Open it in its folder, \
             on the computer it is on."
        )));
    }
    if web_page(name) {
        return Err(ReadError::NotShown(page(path)));
    }
    Ok(())
}

/// A place never shown: inside a config directory or Mother Claude's data
/// folder (`forbidden`, as given and resolved).
fn refuse_place(forbidden: &[PathBuf], at: &Path, path: &str) -> Result<(), ReadError> {
    if forbidden.iter().any(|d| at.starts_with(d)) {
        return Err(ReadError::Refused(format!(
            "{path} is in a Claude Code configuration folder or Mother Claude's own data: never \
             shown."
        )));
    }
    Ok(())
}

/// `rel` below `root`, component by component.
fn joined(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c))
}

/// How `bytes`, the file `path`, is shown — or why it is not.
pub fn shown(path: &str, bytes: &[u8]) -> Result<Shown, ReadError> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if web_page(name) {
        return Err(ReadError::NotShown(page(path)));
    }
    if let Some(mime) = image_mime(bytes) {
        if bytes.len() as u64 > IMAGE_MAX {
            return Err(too_large(path, bytes.len() as u64));
        }
        return Ok(Shown::Image { mime });
    }
    let body = bytes
        .strip_prefix(b"\xEF\xBB\xBF".as_slice())
        .unwrap_or(bytes);
    let text = match std::str::from_utf8(body) {
        Ok(t) if !t.contains('\0') => t,
        _ => {
            return Err(ReadError::NotShown(format!(
                "{path} is neither text nor an image Mother Claude shows (PNG, JPEG, GIF or \
                 WebP): open it in its folder, on the computer it is on."
            )))
        }
    };
    if body.len() > TEXT_MAX {
        return Err(too_large(path, bytes.len() as u64));
    }
    if html_start(text) {
        return Err(ReadError::NotShown(page(path)));
    }
    Ok(Shown::Text {
        text: text.to_string(),
        markdown: markdown(name),
    })
}

fn too_large(path: &str, size: u64) -> ReadError {
    ReadError::TooLarge(format!(
        "{path} is {}: Mother Claude shows text up to 256 KB and images up to 5 MB. Open it in \
         its folder, on the computer it is on.",
        size_words(size)
    ))
}

fn page(path: &str) -> String {
    format!(
        "{path} is a web page: Mother Claude never shows a page a role wrote, so nothing in it \
         runs here. Open it from its folder, in your browser."
    )
}

/// The extension of `name`, in lower case.
fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

/// A name a web page goes by.
fn web_page(name: &str) -> bool {
    matches!(
        extension(name).as_str(),
        "html" | "htm" | "xhtml" | "xht" | "shtml" | "mhtml" | "mht"
    )
}

fn markdown(name: &str) -> bool {
    matches!(extension(name).as_str(), "md" | "markdown")
}

/// Text that starts as a web page does, whatever its name: `<!doctype
/// html` or `<html`, after blanks and an XML declaration.
fn html_start(text: &str) -> bool {
    let mut t = text.trim_start();
    if t.starts_with("<?xml") {
        if let Some(end) = t.find("?>") {
            t = t[end + 2..].trim_start();
        }
    }
    let head: String = t.chars().take(14).collect::<String>().to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

/// An image's type, told by its first bytes: PNG, JPEG, GIF or WebP.
fn image_mime(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
