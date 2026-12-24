//! A project this computer does not have, for work another computer sends
//! (docs/MACHINES.md "A project that travels with the work"): a repository
//! of Mother Claude's own, `<app data>/machines/work/repos/<wr_…>/<name>`,
//! that keeps what came of it. It is an ordinary one with nothing checked
//! out, so a run, a task or a role makes its work folder from it as from a
//! checkout of the user's ([`super::target::locate`]) and the next work
//! sends only what is new.
//!
//! * **Whose.** One for each computer that asks and project there. Whoever
//!   may run here may fill one (the `run` grant, checked where the work
//!   comes in); it is never made in a folder of the user's, and never used
//!   for a project this computer has.
//! * **How long.** It goes with its work: once nothing used it for
//!   [`KEPT_MS`], or sooner, the one used longest ago first, while all of
//!   them take more than [`CAP`]. Never within [`RECENT_MS`] of its last use,
//!   nor while a run, a task or a role still has its folder made of it
//!   ([`sweep`], at the start and each day).
//! * **One at a time.** Making one and removing it wait for each other: two
//!   first runs of a project never meet in a half-made one.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Direction, WorkState};
use crate::claude::paths;
use crate::machines::code::{self, io_err};
use crate::machines::setup::folders::name_of;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The capability of a computer that takes work of a project it does not
/// have.
pub const CAPABILITY: &str = "workRepo";
/// The folder under `machines/work/` that holds them.
pub const DIR: &str = "repos";
/// Beside each: whose it is and when it was used.
const RECORD: &str = "repo.json";
/// How long one is kept after its last use.
pub const KEPT_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// What all of them may take together before the oldest go, in bytes.
pub const CAP: u64 = 10 << 30;
/// One used this lately stays: its work may be on the way, told what is
/// there but with no folder of its own yet.
pub const RECENT_MS: i64 = 60 * 60 * 1000;

/// Whose a repository is, and when it was used.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    /// The computer that sends the work (its id).
    pub from: String,
    /// The project's folder there.
    pub project: String,
    pub used_at: i64,
}

fn key(from: &str, project: &str) -> String {
    let text = format!("{from}\n{}", paths::path_key(project));
    let hash = crate::claude::secrets::sha256_hex(text.as_bytes());
    format!("wr_{}", &hash[..16])
}

/// The one for `project` of the computer `from`: its folder, made now when
/// it is not there.
pub(super) async fn of(state: &AppState, from: &str, project: &str) -> ApiResult<PathBuf> {
    let no_place = || ApiError::internal("This build has no data folder.");
    let key = key(from, project);
    let one = state.machines.work.lock_of(&key);
    let _one = one.lock().await;
    let dir = folder(&state.machines.work).ok_or_else(no_place)?;
    let dir = dir.join(key);
    let top = dir.join(super::folder_name(&name_of(project)));
    if !top.join(".git").exists() {
        if let Some(why) = super::files::no_room(state, 0) {
            let why = format!("{why}: make room there.");
            return Err(ApiError::conflict("disk_full", why));
        }
    }
    let record = Record {
        from: from.to_string(),
        project: project.to_string(),
        used_at: crate::machines::now(),
    };
    let git = state.machines.moves.git();
    let made = tokio::task::spawn_blocking(move || {
        if !top.join(".git").exists() {
            let made = std::fs::create_dir_all(&top);
            made.map_err(io_err("make a folder for the project's code"))?;
            crate::claude::transfer::private_dir(&dir);
            git.begin()?.git(&top, &["init", "-q"])?;
        }
        let kept = crate::persist::write_json_private(&dir.join(RECORD), &record);
        kept.map_err(io_err("keep whose code it is"))?;
        code::top_of(&git, &top)
    });
    made.await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::unprocessable("run_failed", e.to_string()))
}

fn folder(work: &WorkState) -> Option<PathBuf> {
    work.dir().map(|d| d.join(DIR))
}

/// Whether the checkout `path` is one of them.
pub fn is_ours(state: &AppState, path: &Path) -> bool {
    folder(&state.machines.work).is_some_and(|d| {
        let real = dunce::canonicalize(&d).unwrap_or_else(|_| d.clone());
        path.starts_with(&d) || path.starts_with(real)
    })
}

/// Whether something this computer runs, or keeps for another one, is made
/// of the repository in `dir`.
fn in_use(state: &AppState, dir: &Path) -> bool {
    let work = &state.machines.work;
    let real = dunce::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let of_it = |checkout: &str| {
        let at = Path::new(checkout);
        at.starts_with(dir) || at.starts_with(&real)
    };
    work.all()
        .iter()
        .any(|r| r.peek(|r| r.direction == Direction::In && !r.state.ended() && of_it(&r.checkout)))
        || work
            .tasks
            .all()
            .iter()
            .any(|t| t.peek(|t| t.direction == Direction::In && of_it(&t.checkout)))
        || work.roles.all().iter().any(|h| of_it(&h.record().checkout))
}

/// The bytes of the files below `dir`.
fn bytes_of(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => bytes_of(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn used_at(dir: &Path) -> i64 {
    let kept: Record = crate::persist::read_json(&dir.join(RECORD)).unwrap_or_default();
    kept.used_at
}

/// Removes the ones nobody used for long, and the oldest while all of them
/// take more than `cap`: with the work folders of runs made of them, which
/// only hold what was built there. None that is in use.
pub async fn sweep(state: &AppState, now: i64, cap: u64) {
    let Some(root) = folder(&state.machines.work) else {
        return;
    };
    let dirs = std::fs::read_dir(&root).into_iter().flatten().flatten();
    let mut kept: Vec<(i64, u64, PathBuf)> = dirs
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .map(|dir| (used_at(&dir), bytes_of(&dir), dir))
        .collect();
    kept.sort();
    let mut all: u64 = kept.iter().map(|(_, size, _)| size).sum();
    for (used, size, dir) in kept {
        if now - used <= KEPT_MS && (all <= cap || now - used <= RECENT_MS) {
            continue;
        }
        let key = dir.file_name().unwrap_or_default().to_string_lossy();
        let Ok(_one) = state.machines.work.lock_of(&key).try_lock_owned() else {
            continue;
        };
        // Used while the others were looked through.
        let unused = used_at(&dir) == used && !in_use(state, &dir);
        if unused && remove(state, &dir).await {
            tracing::info!(
                size,
                "removed the code of a project that came with its work"
            );
            all = all.saturating_sub(size);
        }
    }
}

/// The repository in `dir` goes, and first the runs' work folders that are
/// worktrees of it: none of them, when a run uses one just now.
async fn remove(state: &AppState, dir: &Path) -> bool {
    let work = &state.machines.work;
    let Some(root) = work.dir().map(Path::to_path_buf) else {
        return false;
    };
    let (git, of) = (state.machines.moves.git(), dir.to_path_buf());
    let found = tokio::task::spawn_blocking(move || {
        let real = dunce::canonicalize(&of).unwrap_or(of);
        let folders = std::fs::read_dir(&root).into_iter().flatten().flatten();
        folders
            .filter(|e| super::is_work_id(&e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .filter(|p| code::checkouts(&git, p).is_ok_and(|(_, main)| main.starts_with(&real)))
            .collect::<Vec<PathBuf>>()
    });
    let mut held = Vec::new();
    for folder in found.await.unwrap_or_default() {
        let id = folder.file_name().unwrap_or_default().to_string_lossy();
        let Ok(one) = work.lock_of(&id).try_lock_owned() else {
            return false;
        };
        held.push((one, folder.clone()));
    }
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || {
        for (_one, folder) in &held {
            let _ = std::fs::remove_dir_all(folder);
        }
        std::fs::remove_dir_all(&dir).is_ok()
    })
    .await
    .unwrap_or(false)
}
