//! Where a ChatGPT conversation works that is about no project: one folder
//! for all of them, `~/Mother Claude` unless the desktop chose another
//! (`chatgpt.json`, `folder`). It is made when the first one starts, and
//! nothing of ours is ever removed from it: what ChatGPT writes there is the
//! person's.
//!
//! Whoever may start a conversation may start one there — a phone, a paired
//! computer: which folder it is, is the desktop's to say, so no trust of
//! Claude Code's is asked for it.

use std::path::{Path, PathBuf};

use super::{lock, ChatGpt, Source};
use crate::claude::paths;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Its name, unless the desktop chose another folder.
pub const NAME: &str = "Mother Claude";

fn invalid(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_folder", why).with("field", "folder")
}

impl ChatGpt {
    /// The folder, made or not. None where this computer has no ChatGPT to
    /// use (a test that names none, a server without a desktop).
    pub fn folder(&self) -> Option<PathBuf> {
        let chosen = lock(&self.folder).clone();
        chosen.or_else(|| {
            let real = *lock(&self.source) == Source::Installed;
            real.then(crate::claude::user_home_dir)
                .flatten()
                .map(|home| home.join(NAME))
        })
    }

    /// Whether `path` is that folder.
    pub fn is_folder(&self, path: &str) -> bool {
        let path = paths::trim_end_separators(path.trim());
        self.folder()
            .is_some_and(|f| paths::path_key(&f.to_string_lossy()) == paths::path_key(path))
    }
}

/// Not in a config directory or our data folder, whatever it leads to.
fn check(state: &AppState, folder: &Path) -> ApiResult<()> {
    let reserved = crate::orchestration::projects::reserved(state);
    // As a file inside it, and as itself.
    crate::user_file::check_place(&folder.join("file"), &reserved)
        .and_then(|()| crate::user_file::check_place(folder, &reserved))
        .map_err(invalid)
}

/// The folder, there and ready for a conversation: made only while ChatGPT
/// is turned on.
pub async fn ready(state: &AppState) -> ApiResult<String> {
    if !state.chatgpt.is_on() {
        return Err(super::routes::rpc_error(super::rpc::RpcError::Off));
    }
    let folder = state.chatgpt.folder().ok_or_else(|| {
        invalid("There is no folder for conversations without a project: name one.")
    })?;
    check(state, &folder)?;
    let make = folder.clone();
    tokio::task::spawn_blocking(move || std::fs::create_dir_all(make))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| invalid(format!("{} could not be made: {e}", folder.display())))?;
    Ok(folder.to_string_lossy().into_owned())
}

/// Choose the folder; an empty one: `~/Mother Claude` again. The files of
/// the one before stay where they are.
pub fn choose(state: &AppState, folder: &str) -> ApiResult<()> {
    let folder = paths::trim_end_separators(folder.trim());
    let chosen = match folder {
        "" => None,
        some => {
            let path = PathBuf::from(some);
            if !path.is_absolute() {
                return Err(invalid("Name the folder by its full path."));
            }
            if path.parent().is_none() || crate::claude::user_home_dir().as_ref() == Some(&path) {
                return Err(invalid(
                    "Choose a folder of its own, not the whole disk or your home.",
                ));
            }
            if path.exists() && !path.is_dir() {
                return Err(invalid(format!("{some} is a file.")));
            }
            check(state, &path)?;
            Some(path)
        }
    };
    let before = std::mem::replace(&mut *lock(&state.chatgpt.folder), chosen);
    state.chatgpt.save().map_err(|e| {
        *lock(&state.chatgpt.folder) = before;
        ApiError::internal(format!("Could not save the setting: {e}"))
    })
}
