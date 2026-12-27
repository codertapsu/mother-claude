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
//! first bytes (PNG, JPEG, GIF, WebP), comes with the answer. A film or a
//! recording (`media::plays`) is played, and anything else saved, from where
//! it is, whatever its size ([`open`], `GET …/deliverables/{n}/open`): a
//! file of a commit is taken out of the repository for that, and one on
//! another computer brought here ([`Shelf`]). A web page is never shown, only
//! saved. Never either: a file whose name usually holds secrets (the
//! browser's upload list) or one in a config directory or Mother Claude's
//! data folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use serde_json::{json, Value};

use super::board::{size_words, Delivered, DeliveredState, Task, TaskStatus};
use super::teams::Team;
use super::work::checkout_of;
use crate::machines::chunks;
use crate::machines::code::{self, FileRead, FileState};
use crate::server::context::ClientContext;
use crate::server::error::ApiError;
use crate::server::media::{self, Served};
use crate::state::AppState;

/// The most text shown.
pub const TEXT_MAX: usize = 256 << 10;
/// The largest image shown, and the most of a file a read reads.
pub const IMAGE_MAX: u64 = code::READ_MAX;
/// How long a look waits for a large file's SHA-256, to say whether it
/// changed since its check.
const HASH_WAIT: Duration = Duration::from_secs(5);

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

/// Where a delivered file is read.
enum Place {
    /// The object its task's commit holds, whatever the folder holds now.
    Commit { repo: PathBuf, blob: String },
    /// Its role's folder here, as it is now.
    Folder(PathBuf),
    /// The folder of a role (its id) that works in place on another
    /// computer.
    There(String),
}

/// The `n`th file (from 1) task `id` names to deliver, once its check found it
/// and it is one Mother Claude shows or hands out: its path, what the check
/// found, and where it is.
fn located(
    state: &AppState,
    team: &Team,
    id: u64,
    n: usize,
) -> Result<(String, Delivered, Place), ReadError> {
    let (task, path) = named(state, team, id, n)?;
    refuse_name(&path)?;
    let found = recorded(&task, &path)?;
    let role = task.role.as_deref().and_then(|r| team.role(r));
    let in_place = match &task.remote {
        Some(w) => w.in_place,
        None => role.is_some_and(|r| team.in_place_on(r).is_some()),
    };
    let forbidden = crate::extension::upload::config_dirs(state);
    let place = if let Some(blob) = found.blob.clone() {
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
        Place::Commit { repo, blob }
    } else if in_place {
        Place::There(role.ok_or_else(|| gone(id, &path))?.id.clone())
    } else if let Some(c) = role.and_then(|r| checkout_of(team, r)) {
        refuse_place(&forbidden, &joined(&c.path, &path), &path)?;
        Place::Folder(c.path)
    } else {
        return Err(gone(id, &path));
    };
    Ok((path, found, place))
}

/// Nothing of a file Git LFS keeps is on this computer.
fn not_fetched(path: &str) -> ReadError {
    ReadError::NotDelivered(format!(
        "{path} is kept with Git LFS, which has not fetched it to this computer: run git lfs pull \
         in its repository."
    ))
}

/// At most `max` bytes of the file `path` at `place`, there and a file. Of one
/// on another computer that cannot be asked now, the very file its check found
/// (`found`), when it came here before.
async fn read_at(
    state: &AppState,
    team: &Team,
    id: u64,
    path: &str,
    place: &Place,
    found: &Delivered,
    max: u64,
) -> Result<FileRead, ReadError> {
    let failed = |what: &'static str| {
        move |e: code::CodeError| {
            ReadError::Failed(format!("{path} could not be read in its {what}: {e}"))
        }
    };
    let joining = |e: tokio::task::JoinError| ReadError::Failed(e.to_string());
    let read = match place {
        Place::Commit { repo, blob } => {
            let (git, repo, blob) = (state.machines.moves.git(), repo.clone(), blob.clone());
            tokio::task::spawn_blocking(move || code::read_blob(&git, &repo, &blob, max))
                .await
                .map_err(joining)?
                .map_err(failed("repository"))?
        }
        Place::There(role) => {
            let read = crate::machines::work::roles::lead::deliverable(state, team, role, path);
            let kept = || {
                let sha = found.sha256.as_deref()?;
                let mut read = kept_here(&shelf_dir(state)?.join(sha), max)?;
                read.sha256 = Some(sha.to_string());
                Some(read)
            };
            match read.await {
                Ok(read) => read,
                Err(e) if e.code == "deliverable_refused" => {
                    return Err(ReadError::Refused(e.message))
                }
                Err(e) => kept().ok_or(ReadError::Elsewhere(e.message))?,
            }
        }
        Place::Folder(folder) => {
            let (folder, rel) = (folder.clone(), path.to_string());
            let read =
                tokio::task::spawn_blocking(move || code::read_in_folder(&folder, &rel, max))
                    .await
                    .map_err(joining)?
                    .map_err(failed("folder"))?;
            if let Some(real) = &read.real {
                let forbidden = crate::extension::upload::config_dirs(state);
                refuse_place(&forbidden, dunce::simplified(real), path)?;
                // (A link by another name leads to the same secret.)
                refuse_name(&real.to_string_lossy().replace('\\', "/"))?;
            }
            read
        }
    };
    if read.not_fetched {
        return Err(not_fetched(path));
    }
    if read.size > code::TAKEN_MAX && !matches!(place, Place::Folder(_)) {
        return Err(ReadError::TooLarge(format!(
            "{path} is {}: Mother Claude takes files of at most {} out of a commit, or from \
             another computer. Open it in its folder, on the computer it is on.",
            size_words(read.size),
            size_words(code::TAKEN_MAX)
        )));
    }
    match read.state {
        FileState::Ok | FileState::Empty => Ok(read),
        FileState::NotAFile => Err(ReadError::NotDelivered(format!(
            "{path} is now a link or a folder, not a file."
        ))),
        _ => Err(ReadError::NotDelivered(match place {
            Place::Commit { .. } => format!(
                "{path} is no longer in its repository: the commit task {id} ended at is gone \
                 from it."
            ),
            _ => format!("{path} is no longer in its folder."),
        })),
    }
}

/// The `n`th file (from 1) task `id` names to deliver, as Mother Claude
/// shows it: `{task, n, path, size, from: commit|folder, kind:
/// text|image|video|audio|file, mime, …}` — `format: markdown|plain` and
/// `text` (text), `data` (an image, in base64), `why` it is not shown (any
/// other file); a film, a recording and any other file come with [`open`],
/// from the computer named `elsewhere` first while only that one has it.
/// Then `blob` (from a commit), or `sha256` and `changedSince` (from a
/// folder: whether it differs from what the check found, when that kept a
/// hash).
pub async fn read(state: &AppState, team: &Team, id: u64, n: usize) -> Result<Value, ReadError> {
    let (path, recorded, place) = located(state, team, id, n)?;
    let mut read = read_at(state, team, id, &path, &place, &recorded, IMAGE_MAX).await?;
    let mut out = json!({
        "task": id,
        "n": n,
        "path": path,
        "size": read.size,
        "from": if matches!(place, Place::Commit { .. }) { "commit" } else { "folder" },
    });
    let said = match read.bytes.as_deref() {
        Some(bytes) => shown(&path, bytes),
        None => Err(too_large(&path, read.size)),
    };
    // (A computer that hands over no larger file says why it is not shown.)
    let handed = match &place {
        Place::There(role) => crate::machines::work::roles::lead::hands_over(state, team, role),
        _ => true,
    };
    match said {
        Ok(Shown::Text { text, markdown }) => {
            out["kind"] = json!("text");
            out["format"] = json!(if markdown { "markdown" } else { "plain" });
            out["mime"] = json!(if markdown {
                "text/markdown"
            } else {
                "text/plain"
            });
            out["text"] = json!(text);
        }
        Ok(Shown::Image { mime }) => {
            let bytes = read.bytes.as_deref().unwrap_or_default();
            out["kind"] = json!("image");
            out["mime"] = json!(mime);
            out["data"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
        Err(ReadError::NotShown(why) | ReadError::TooLarge(why)) if handed => {
            let (kind, mime) = match media::plays(&read.head) {
                Some((mime, true)) => ("video", mime),
                Some((mime, false)) => ("audio", mime),
                None => {
                    out["why"] = json!(why);
                    ("file", media::ANY)
                }
            };
            out["kind"] = json!(kind);
            out["mime"] = json!(mime);
            if let Some(name) = still_away(state, team, &place, read.sha256.as_deref()) {
                out["elsewhere"] = json!(name);
            }
        }
        Err(e) => return Err(e),
    }
    if let Place::Commit { blob, .. } = &place {
        out["blob"] = json!(blob);
        return Ok(out);
    }
    let real = read.real.clone().filter(|_| read.sha256.is_none());
    // A large one is hashed only when its check kept a hash to compare.
    if let Some(real) = real.filter(|_| recorded.sha256.is_some()) {
        read.sha256 = tokio::task::spawn_blocking(move || code::hash_within(&real, HASH_WAIT))
            .await
            .map_err(|e| ReadError::Failed(e.to_string()))?
            .known();
    }
    if let Some(sha) = &read.sha256 {
        out["sha256"] = json!(sha);
    }
    let known = recorded.sha256.as_ref().zip(read.sha256.as_ref());
    match known.map(|(kept, now)| kept != now) {
        Some(changed) => out["changedSince"] = json!(changed),
        // (Another size says so too.)
        None if recorded.bytes > 0 && recorded.bytes != read.size => {
            out["changedSince"] = json!(true);
        }
        None => {}
    }
    Ok(out)
}

// ─────────────────────────── played and saved ───────────────────────────

/// Files taken out of a repository, or brought from another computer, to be
/// played or saved: `<app data dir>/shown/`, each by its object or its
/// SHA-256, a day after its last use at most ([`sweep`]).
#[derive(Debug, Default)]
pub struct Shelf {
    /// The ones on their way here, by their SHA-256.
    coming: Mutex<HashMap<String, Coming>>,
}

/// Whose file it is: its team, its task and what the check at its last
/// `task_done` found of it (a new round's is another file).
type Of = (String, u64, Delivered);

/// A file on its way here from another computer.
#[derive(Debug, Clone)]
struct Coming {
    of: Of,
    to: PathBuf,
    size: u64,
    /// How it ended, and when; `None`: it is on its way.
    ended: Option<(Ended, Instant)>,
}

#[derive(Debug, Clone)]
enum Ended {
    /// It is there.
    Came,
    /// Why it did not come.
    Failed(String),
}

impl Shelf {
    fn coming(&self) -> MutexGuard<'_, HashMap<String, Coming>> {
        self.coming.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What arrived of the ones on their way. (What ended long ago is
    /// forgotten: the part of one that did not come stays a day like any file,
    /// should it be asked for again.)
    fn parts(&self) -> Vec<PathBuf> {
        let mut all = self.coming();
        all.retain(|_, c| c.ended.as_ref().is_none_or(|e| e.1.elapsed() < ENDED_SAID));
        let under_way = all.values().filter(|c| c.ended.is_none());
        under_way.map(|c| chunks::part_of(&c.to)).collect()
    }
}

/// Its folder, in the app data dir.
const SHELF: &str = "shown";
/// How long a file stays there after its last use, and how much they may be
/// together: past it the ones used longest ago go.
const SHELF_KEEPS: Duration = Duration::from_secs(24 * 60 * 60);
const SHELF_MAX: u64 = 8 << 30;
/// How long how a file's way here ended waits for whoever asks next, who hears
/// it once: that it is there, without asking its computer again (a file still
/// written there would never have come), or why it did not come. Asked after
/// that, its computer says what the file is now.
const ENDED_SAID: Duration = Duration::from_secs(20);

/// Tidies the shelf in `dir`: what is past its time goes, then the oldest
/// until `room` more bytes fit — never one of `keep`.
fn tidy(dir: &Path, keep: &[PathBuf], room: u64) {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    files.sort();
    let mut held: u64 = files.iter().map(|f| f.1).sum::<u64>() + room;
    for (used, size, path) in files {
        let old = used.elapsed().is_ok_and(|age| age >= SHELF_KEEPS);
        let goes = !keep.contains(&path) && (old || held > SHELF_MAX);
        if goes && std::fs::remove_file(&path).is_ok() {
            held = held.saturating_sub(size);
        }
    }
}

fn shelf_dir(state: &AppState) -> Option<PathBuf> {
    state.auth.config_dir.as_deref().map(|d| d.join(SHELF))
}

/// What nobody used for a day goes from the shelf: at the app's start and
/// each hour.
pub fn sweep(state: &AppState) {
    if let Some(dir) = shelf_dir(state) {
        tidy(&dir, &state.teams.shelf.parts(), 0);
    }
}

/// The file `at` on the shelf counts as used now: whether it is there.
fn used(at: &Path) -> bool {
    let file = std::fs::File::options().append(true).open(at);
    file.and_then(|f| f.set_modified(SystemTime::now())).is_ok()
}

/// Where the file `key` stands on the shelf, with room there for `needs`
/// bytes more: whether it is there already, and then counts as used now.
fn on_shelf(state: &AppState, key: &str, needs: u64) -> Result<(PathBuf, bool), ReadError> {
    let failed = |e: String| ReadError::Failed(format!("The file could not be kept here: {e}"));
    let dir = shelf_dir(state).ok_or_else(|| failed("Mother Claude has no data folder".into()))?;
    std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
    crate::claude::transfer::private_dir(&dir);
    let at = dir.join(key);
    let there = used(&at);
    let mut keep = state.teams.shelf.parts();
    keep.extend([chunks::part_of(&at), at.clone()]);
    // (What has come of it already needs no room.)
    let needs = needs.saturating_sub(chunks::have(&at));
    tidy(&dir, &keep, if there { 0 } else { needs });
    if !there {
        if let Some(why) = crate::machines::work::files::no_room(state, needs) {
            return Err(ReadError::Failed(why));
        }
    }
    Ok((at, there))
}

/// The computer (its name) a file at `place`, whose SHA-256 is `sha`, has to
/// come from before it is played or saved here: none once it came. It is
/// brought only when somebody asks for it: it may be large.
fn still_away(state: &AppState, team: &Team, place: &Place, sha: Option<&str>) -> Option<String> {
    let Place::There(role) = place else {
        return None;
    };
    let on_shelf = shelf_dir(state).zip(sha);
    if on_shelf.is_some_and(|(d, sha)| d.join(sha).is_file()) {
        return None;
    }
    let machine = team.slot(role).remote.map(|r| r.machine);
    let machine = machine.or_else(|| team.role(role).and_then(|r| team.in_place_on(r)));
    machine.map(|m| crate::machines::peer_name(state, &m))
}

/// The `n`th file (from 1) task `id` delivered, for whoever `ctx` is to play
/// or save, whatever its size: `{url, mime, size}`, the address of it that
/// `server::media` serves — or `{coming: {have, size}}` while it is on its
/// way here from another computer: asked again, it is there or further.
pub async fn open(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    id: u64,
    n: usize,
) -> Result<Value, ReadError> {
    let (path, found, place) = located(state, team, id, n)?;
    let of = (team.id.clone(), id, found.clone());
    let come = match on_its_way(&state.teams.shelf, &of) {
        Some(Way::Coming(have, size)) => return Ok(coming(have, size)),
        Some(Way::Failed(why)) => return Err(ReadError::Elsewhere(why)),
        Some(Way::Came(at)) => kept_here(&at, 0),
        None => None,
    };
    let read = match come {
        Some(read) => read,
        None => read_at(state, team, id, &path, &place, &found, 0).await?,
    };
    let (at, by_content) = match (&place, &read.real) {
        (Place::Folder(_), Some(real)) => (real.clone(), false),
        // (It came from its computer, or that one cannot be asked now.)
        (Place::There(_), Some(kept)) => {
            used(kept);
            (kept.clone(), true)
        }
        // Git LFS keeps it, called by its hash: it is that file.
        (Place::Commit { .. }, Some(real)) => {
            let (real, file) = (real.clone(), real.clone());
            let hash = tokio::task::spawn_blocking(move || code::hash_within(&file, HASH_WAIT));
            let hash = hash.await.map_err(|e| ReadError::Failed(e.to_string()))?;
            let named = real.file_name().map(|n| n.to_string_lossy().into_owned());
            match hash {
                code::Hash::Soon => return Ok(coming(0, read.size)),
                code::Hash::Is(sha) if named.as_ref() == Some(&sha) => (real, true),
                _ => return Err(not_fetched(&path)),
            }
        }
        (Place::Commit { repo, blob }, None) => {
            (taken(state, repo, blob, read.size, &path).await?, true)
        }
        (Place::There(role), _) => {
            let Some(sha) = read.sha256.clone().filter(|_| read.size > 0) else {
                // (Its computer hashes it first.)
                return match (read.hashing, read.size) {
                    (true, _) => Ok(coming(0, read.size)),
                    (false, 0) => Err(gone(id, &path)),
                    _ => Err(ReadError::Elsewhere(format!(
                        "{path} could not be read on its computer just now: a program may still \
                         write it. Try again in a moment."
                    ))),
                };
            };
            let (at, there) = on_shelf(state, &sha, read.size)?;
            if !there {
                let file = Coming {
                    of,
                    to: at,
                    size: read.size,
                    ended: None,
                };
                return Ok(bring(state, team, role, &path, sha, file));
            }
            (at, true)
        }
        (Place::Folder(_), None) => return Err(gone(id, &path)),
    };
    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
    let mime = media::plays(&read.head).map_or(media::ANY, |(mime, _)| mime);
    let served = Served {
        path: at,
        name,
        mime,
        by_content,
    };
    let url = state.media.issue(ctx, served);
    let url =
        url.ok_or_else(|| ReadError::NotDelivered(format!("{path} is not there any more.")))?;
    Ok(json!({ "url": url, "mime": mime, "size": read.size }))
}

/// The object `blob` of `repo`, `size` bytes, on the shelf: taken out of the
/// repository unless it is there.
async fn taken(
    state: &AppState,
    repo: &Path,
    blob: &str,
    size: u64,
    path: &str,
) -> Result<PathBuf, ReadError> {
    let (at, there) = on_shelf(state, blob, size)?;
    if there {
        return Ok(at);
    }
    let (git, repo) = (state.machines.moves.git(), repo.to_path_buf());
    let (blob, to) = (blob.to_string(), at.clone());
    let part = at.with_extension(uuid::Uuid::new_v4().to_string());
    tokio::task::spawn_blocking(move || {
        let taken = code::take_blob(&git, &repo, &blob, &part).map_err(|e| e.to_string());
        let kept = taken.and_then(|_| std::fs::rename(&part, &to).map_err(|e| e.to_string()));
        if kept.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        // (Taken twice at once, one of them is the file.)
        kept.or_else(|e| to.is_file().then_some(()).ok_or(e))
    })
    .await
    .map_err(|e| ReadError::Failed(e.to_string()))?
    .map_err(|e| ReadError::Failed(format!("{path} could not be taken from its commit: {e}")))?;
    Ok(at)
}

/// How much has come of a file of `size` bytes.
fn coming(have: u64, size: u64) -> Value {
    json!({ "coming": { "have": have.min(size), "size": size } })
}

/// Where a file on its way here is.
enum Way {
    /// So much of so much has come.
    Coming(u64, u64),
    /// It is there.
    Came(PathBuf),
    /// Why it did not come: asked again, it is fetched anew.
    Failed(String),
}

/// Where the file `of` is, as far as that is known without asking its
/// computer.
fn on_its_way(shelf: &Shelf, of: &Of) -> Option<Way> {
    let mut all = shelf.coming();
    let (sha, c) = all.iter().find(|(_, c)| c.of == *of)?;
    if c.ended.is_none() {
        return Some(Way::Coming(chunks::have(&c.to), c.size));
    }
    let sha = sha.clone();
    let c = all.remove(&sha)?;
    let (how, at) = c.ended?;
    (at.elapsed() < ENDED_SAID).then_some(match how {
        Ended::Came => Way::Came(c.to),
        Ended::Failed(why) => Way::Failed(why),
    })
}

/// The file `at` on the shelf, at most `max` bytes of it; `None`: it is not
/// there (any more).
fn kept_here(at: &Path, max: u64) -> Option<FileRead> {
    let (dir, name) = (at.parent()?, at.file_name()?.to_str()?);
    let read = code::read_in_folder(dir, name, max).ok()?;
    (read.state == FileState::Ok).then_some(read)
}

/// The file `path` of `role`, which works on another computer, on its way
/// here beside this request: how much of it has come.
fn bring(
    state: &AppState,
    team: &Team,
    role: &str,
    path: &str,
    sha: String,
    file: Coming,
) -> Value {
    let (to, size) = (file.to.clone(), file.size);
    let now = coming(chunks::have(&to), size);
    {
        let mut all = state.teams.shelf.coming();
        // (Another task delivered the same file, and it is coming already.)
        if all.get(&sha).is_some_and(|c| c.ended.is_none()) {
            return now;
        }
        all.insert(sha.clone(), file);
    }
    let (state, team) = (state.clone(), team.clone());
    let (role, path) = (role.to_string(), path.to_string());
    tokio::spawn(async move {
        use crate::machines::work::roles::lead::bring_deliverable;
        let out = bring_deliverable(&state, &team, &role, &path, (size, &sha), &to).await;
        let how = out.map_or_else(|e| Ended::Failed(e.message), |()| Ended::Came);
        if let Some(c) = state.teams.shelf.coming().get_mut(&sha) {
            c.ended = Some((how, Instant::now()));
        }
    });
    now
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

/// A name never shown nor handed out, whatever it holds.
fn refuse_name(path: &str) -> Result<(), ReadError> {
    let name = path.rsplit('/').next().unwrap_or(path);
    if crate::extension::upload::secret_file(name) {
        return Err(ReadError::Refused(format!(
            "{name} usually holds secrets: Mother Claude never shows it. Open it in its folder, \
             on the computer it is on."
        )));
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
                "{path} is nothing Mother Claude shows or plays: save it, or open it in its \
                 folder on the computer it is on."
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
        "{path} is {}: Mother Claude shows text up to 256 KB and images up to 5 MB. Save it, or \
         open it in its folder on the computer it is on.",
        size_words(size)
    ))
}

fn page(path: &str) -> String {
    format!(
        "{path} is a web page: Mother Claude never shows a page a role wrote, so nothing in it \
         runs here. Save it, or open it from its folder, in your browser."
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
pub(crate) fn image_mime(b: &[u8]) -> Option<&'static str> {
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
