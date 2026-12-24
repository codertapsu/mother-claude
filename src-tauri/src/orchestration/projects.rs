//! A new project folder for a team (docs/TEAMS.md "A team on a new
//! project"): `POST /api/teams/projects {parent, name}`, from the desktop
//! only. Mother Claude makes the folder in one that exists — never inside
//! an account's config directory or its own data folder — and makes it a
//! git repository with an empty first commit, so a role's worktree has a
//! commit to start from (`machines::code::init_repository`: argv only, no
//! hooks). It makes nothing else, and only on that request.

use std::path::{Path, PathBuf};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use crate::claude::paths;
use crate::server::auth::DesktopOnly;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// A folder name's longest form, in characters.
pub const NAME_MAX: usize = 100;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NewProject {
    /// The folder it goes in: a full path of this computer, which exists.
    pub parent: String,
    /// The new folder's name: one name, no path.
    pub name: String,
}

/// `POST /api/teams/projects {parent, name}` → `201 {path, name, commit}`:
/// the new folder (its real path), a git repository with one empty commit.
pub async fn create(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<NewProject>,
) -> ApiResult<Response> {
    let name = check_name(&body.name)?;
    let parent = check_parent(&body.parent)?;
    let path = parent.join(&name);
    if let Some(dir) = reserved(&state)
        .into_iter()
        .find(|dir| paths::is_within(&path, dir))
    {
        return Err(ApiError::unprocessable(
            "folder_not_allowed",
            format!(
                "{} is inside {}: Mother Claude never makes a project inside a Claude \
                 configuration folder or its own data folder.",
                path.display(),
                dir.display()
            ),
        ));
    }
    let git = state.machines.moves.git();
    let made = path.clone();
    let commit = tokio::task::spawn_blocking(move || make(&git, &made))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))??;
    let path = paths::canonicalize(&path)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned();
    super::routes::audit(&state, &ctx, "team.project.create", json!({ "path": path }));
    Ok((
        StatusCode::CREATED,
        Json(json!({ "path": path, "name": name, "commit": commit })),
    )
        .into_response())
}

/// The new folder's name, trimmed: one name every system keeps as it is
/// (a project may be kept the same on a Mac and a Windows computer).
pub fn check_name(raw: &str) -> ApiResult<String> {
    let name = raw.trim();
    let bad = |why: String| ApiError::unprocessable("invalid_name", why);
    if name.is_empty() {
        return Err(bad("Give the new folder a name.".into()));
    }
    if name.chars().count() > NAME_MAX {
        return Err(bad(format!(
            "A folder's name has at most {NAME_MAX} characters."
        )));
    }
    let refused = |c: char| {
        c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    };
    if name == "." || name == ".." || name.chars().any(refused) {
        return Err(bad(
            "A folder's name is one name, without / \\ < > : \" | ? * (it is not a path).".into(),
        ));
    }
    if paths::portable_name(name) != name {
        return Err(bad(format!(
            "Windows cannot keep the name {name}: it ends in a dot or a space, or is a \
             device's name (CON, PRN, AUX, NUL, COM1, LPT1, …)."
        )));
    }
    Ok(name.to_string())
}

/// The folder the new one goes in: a full path of this computer, with no
/// `.` or `..` part, that exists — resolved.
pub fn check_parent(raw: &str) -> ApiResult<PathBuf> {
    let raw = paths::trim_end_separators(raw.trim());
    if raw.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_cwd",
            "Choose the folder the new project goes in.",
        ));
    }
    if !Path::new(raw).is_absolute() || paths::has_dot_segments(raw) {
        return Err(ApiError::unprocessable(
            "invalid_cwd",
            paths::not_a_full_path(raw),
        ));
    }
    paths::canonicalize(Path::new(raw))
        .ok()
        .filter(|p| p.is_dir())
        .ok_or_else(|| ApiError::unprocessable("invalid_cwd", format!("{raw} is not a folder.")))
}

/// Where a project never goes, nor a file the desktop saves
/// (`user_file`): every account's config directory and Mother Claude's data
/// folder, as given and resolved.
pub(crate) fn reserved(state: &AppState) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = state
        .accounts
        .homes()
        .into_iter()
        .map(|(_, h)| h.base().to_path_buf())
        .chain([state.home.base().to_path_buf()])
        .chain(crate::claude::accounts::published_config_dirs())
        .chain(state.auth.config_dir.clone())
        .chain(crate::persist::app_data_dir())
        .collect();
    let resolved: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| paths::canonicalize(d).ok())
        .collect();
    dirs.extend(resolved);
    dirs
}

/// [`reserved`], for what a session that works in `cwd` saves inside that
/// folder: not Mother Claude's data folder when it is there that the session
/// works, in the project another computer sent for its task or its role.
pub(crate) fn reserved_inside(state: &AppState, cwd: &Path) -> Vec<PathBuf> {
    use crate::machines::work::project_folder;
    let forms = [cwd.to_path_buf(), paths::canonical_or_given(cwd)];
    let holds = |d: &PathBuf| forms.iter().any(|c| project_folder(d, c).is_some());
    reserved(state).into_iter().filter(|d| !holds(d)).collect()
}

/// Make the folder and its repository; the first commit's id. A folder it
/// made is taken away again when git fails in it: nothing but git's own
/// files are in it yet.
fn make(git: &crate::machines::code::GitRunner, path: &Path) -> ApiResult<String> {
    std::fs::create_dir(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ApiError::conflict(
            "folder_exists",
            format!(
                "{} exists already: choose another name, or start the team on that folder.",
                path.display()
            ),
        ),
        _ => ApiError::unprocessable(
            "invalid_cwd",
            format!("Could not make {}: {e}", path.display()),
        ),
    })?;
    let made = git
        .begin()
        .and_then(|op| crate::machines::code::init_repository(&op, path));
    made.map_err(|e| {
        if let Err(gone) = std::fs::remove_dir_all(path) {
            tracing::warn!(path = %path.display(), error = %gone, "a new project's folder was left behind");
        }
        ApiError::unprocessable(
            "git_failed",
            format!("Could not make {} a git repository: {e}", path.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_projects_name_is_one_name_every_system_keeps() {
        assert_eq!(check_name("  garden ").unwrap(), "garden");
        assert_eq!(check_name("Acme web-shop 2").unwrap(), "Acme web-shop 2");
        assert_eq!(check_name(".config-lab").unwrap(), ".config-lab");
        for bad in [
            "",
            "  ",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a:b",
            "what?",
            "a*",
            "a|b",
            "<a>",
            "\"a\"",
            "a\tb",
            "CON",
            "nul.txt",
            "Lpt1",
            "dots.",
            "x".repeat(NAME_MAX + 1).as_str(),
        ] {
            let e = check_name(bad).unwrap_err();
            assert_eq!(e.code, "invalid_name", "{bad:?}");
        }
        assert!(check_name(&"x".repeat(NAME_MAX)).is_ok());
    }

    #[test]
    fn a_projects_parent_is_a_folder_of_this_computer() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = check_parent(&tmp.path().to_string_lossy()).unwrap();
        assert!(paths::same_dir(&parent, tmp.path()));
        let file = tmp.path().join("notes.txt");
        std::fs::write(&file, "x").unwrap();
        let through = format!("{}/../x", tmp.path().display());
        for bad in [
            String::new(),
            "relative/dir".into(),
            through,
            file.to_string_lossy().into_owned(),
            tmp.path().join("missing").to_string_lossy().into_owned(),
        ] {
            let e = check_parent(&bad).unwrap_err();
            assert_eq!(e.code, "invalid_cwd", "{bad:?}");
        }
    }
}
