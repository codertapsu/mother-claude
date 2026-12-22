//! Copies of a project, for teams that share an application (docs/TEAMS.md
//! "A copy of a project"): `POST /api/teams/copies`, from the desktop only.
//! Mother Claude clones the project's repository on this computer
//! (`machines::code::make_copy`) next to it, or in another folder that
//! exists — never inside an account's config directory, its own data folder
//! or the project itself. It is asked twice: first what the copy would hold
//! and take on the disk (`dryRun`), then to make it.
//!
//! Which folder is a copy of which project is kept in `<app data
//! dir>/copies.json` (0600, atomic), and only this route writes it: a copy
//! counts as its project ([`counts_as`]) — the permissions saved for it,
//! its daily budget, its default account, the trust you gave its folder and
//! its checkout on another computer —, so nobody but the desktop may say
//! that a folder is one. A copy is made under a name of its own and put
//! in place whole; what a Mother Claude that closed in the middle left is
//! taken away at the next start. A team's end leaves its copy where it is.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::projects::{check_name, check_parent, reserved};
use crate::claude::paths;
use crate::machines::code::{self, folder_mark, same_disk, CopyPlan, NoCopy};
use crate::machines::setup::checks::{free_space, gigabytes};
use crate::machines::work::files::ROOM;
use crate::server::auth::DesktopOnly;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The file that keeps them.
const FILE: &str = "copies.json";
/// Copies remembered at most, the oldest forgotten first.
const KEEP: usize = 200;
/// What a copy is called while it is made: `.<name>.mc-copy-<hex>`.
const MAKING: &str = ".mc-copy-";

/// One copy.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CopyRecord {
    /// Its folder.
    pub path: String,
    /// The project it is a copy of.
    pub of: String,
    /// The branch it was made of, and where that was.
    pub branch: String,
    pub commit: String,
    pub made_at: i64,
    /// Tells its folder from one made at the same path later
    /// ([`folder_mark`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// Still being made, under this name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub making: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct CopiesFile {
    copies: Vec<CopyRecord>,
}

/// The copies the app knows, for what asks where no state is at hand
/// ([`counts_as`]).
static KNOWN: RwLock<Vec<CopyRecord>> = RwLock::new(Vec::new());

fn known(change: impl FnOnce(&mut Vec<CopyRecord>)) {
    change(&mut KNOWN.write().unwrap_or_else(|p| p.into_inner()));
}

impl CopyRecord {
    /// Whether `path` is in it, as long as its folder is the one that was
    /// made.
    fn holds(&self, path: &Path) -> bool {
        self.making.is_none()
            && paths::is_within(path, Path::new(&self.path))
            && (self.mark.is_none() || self.mark == folder_mark(Path::new(&self.path)))
    }
}

/// What the folder `path` counts as: in a copy of a project, the same folder
/// of that project; any other, itself.
pub fn counts_as(path: &str) -> String {
    let here = Path::new(path);
    let known = KNOWN.read().unwrap_or_else(|p| p.into_inner());
    let Some(copy) = known.iter().find(|c| c.holds(here)) else {
        return path.to_string();
    };
    let below = here
        .components()
        .skip(Path::new(&copy.path).components().count());
    let there: PathBuf = Path::new(&copy.of).components().chain(below).collect();
    there.to_string_lossy().into_owned()
}

/// The copies this computer made (`state.teams.copies`).
#[derive(Debug, Default, Clone)]
pub struct Copies {
    path: Option<PathBuf>,
    list: Arc<Mutex<Vec<CopyRecord>>>,
}

impl Copies {
    /// Read them (`None`: memory only). What was being made when Mother
    /// Claude closed is taken away, beside the start.
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let file = path.as_deref().and_then(crate::persist::read_json);
        let CopiesFile { copies } = file.unwrap_or_default();
        let (left, whole): (Vec<_>, Vec<_>) = copies.into_iter().partition(|c| c.making.is_some());
        known(|k| {
            k.retain(|c| !whole.iter().any(|w| paths::same_path(&w.path, &c.path)));
            k.extend(whole.iter().cloned());
        });
        let copies = Self {
            path,
            list: Arc::new(Mutex::new(whole)),
        };
        if !left.is_empty() {
            copies.save(&copies.lock());
            let gone: Vec<String> = left.into_iter().filter_map(|c| c.making).collect();
            std::thread::spawn(move || gone.iter().for_each(|p| remove_half(Path::new(p))));
        }
        copies
    }

    fn lock(&self) -> MutexGuard<'_, Vec<CopyRecord>> {
        self.list.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, copies: &[CopyRecord]) {
        let Some(path) = &self.path else {
            return;
        };
        let file = CopiesFile {
            copies: copies.to_vec(),
        };
        if let Err(e) = crate::persist::write_json_private(path, &file) {
            tracing::warn!(error = %e, "could not save the copies of projects");
        }
    }

    /// `record`, in place of what was kept of its folder.
    fn put(&self, record: CopyRecord) {
        known(|k| {
            k.retain(|c| !paths::same_path(&c.path, &record.path));
            k.push(record.clone());
        });
        let mut list = self.lock();
        list.retain(|c| !paths::same_path(&c.path, &record.path));
        list.push(record);
        let over = list.len().saturating_sub(KEEP);
        list.drain(..over);
        self.save(&list);
    }

    fn forget(&self, path: &str) {
        known(|k| k.retain(|c| !paths::same_path(&c.path, path)));
        let mut list = self.lock();
        list.retain(|c| !paths::same_path(&c.path, path));
        self.save(&list);
    }

    /// The project `path` is a copy of: `None` when it is none.
    pub fn of(&self, path: &str) -> Option<String> {
        let list = self.lock();
        let copy = list
            .iter()
            .find(|c| paths::same_path(&c.path, path) && c.holds(Path::new(path)));
        copy.map(|c| c.of.clone())
    }
}

/// `path` is a copy of `of` (tests of what asks [`counts_as`]).
#[cfg(test)]
pub(crate) fn remember_for_test(path: &str, of: &str) {
    Copies::default().put(CopyRecord {
        path: path.into(),
        of: of.into(),
        ..Default::default()
    });
}

/// Take away a copy that was never finished: only one by the name such a
/// one has.
fn remove_half(path: &Path) {
    let ours = path.file_name().is_some_and(|n| {
        let n = n.to_string_lossy();
        n.starts_with('.') && n.contains(MAKING)
    });
    if !ours || !path.is_dir() {
        return;
    }
    if let Err(e) = std::fs::remove_dir_all(path) {
        tracing::warn!(path = %path.display(), error = %e, "an unfinished copy was left behind");
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct CopyBody {
    /// The project: the top folder of a git repository of this computer.
    pub project: String,
    /// The folder the copy goes in (default: the one the project is in).
    pub parent: Option<String>,
    /// The copy's name (default: `<project>-copy`, or the first number that
    /// is free).
    pub name: Option<String>,
    /// The branch it is made of (default: the one checked out).
    pub branch: Option<String>,
    /// Only say what it would hold and take.
    pub dry_run: bool,
}

fn refused(e: NoCopy) -> ApiError {
    ApiError::unprocessable(e.code(), e.to_string())
}

/// `POST /api/teams/copies {project, parent?, name?, branch?, dryRun?}`:
/// what a copy of the project would hold (`200`), or the copy, made (`201`).
pub async fn create(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(body): Body<CopyBody>,
) -> ApiResult<Response> {
    let project = check_folder(&body.project)?;
    if let Some(main) = state.teams.copies.of(&project.to_string_lossy()) {
        return Err(ApiError::conflict(
            "is_a_copy",
            format!(
                "{} is itself a copy of {main}: make the copy of that project.",
                project.display()
            ),
        ));
    }
    let parent = match body.parent.as_deref().map(str::trim) {
        None | Some("") => project.parent().map(Path::to_path_buf).ok_or_else(|| {
            ApiError::unprocessable("invalid_cwd", "Choose a folder for the copy.")
        })?,
        Some(p) => check_parent(p)?,
    };
    let name = match body.name.as_deref().map(str::trim) {
        None | Some("") => free_name(&parent, &project),
        Some(n) => check_name(n)?,
    };
    let path = parent.join(&name);
    not_reserved(&state, &project, &path)?;

    let git = state.machines.moves.git();
    let (top, branch) = (project.clone(), body.branch.clone());
    let plan = tokio::task::spawn_blocking(move || {
        code::plan_copy(
            &git,
            &top,
            branch.as_deref().filter(|b| !b.trim().is_empty()),
        )
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(refused)?;
    let room = Room::of(&plan, &parent);
    if body.dry_run {
        return Ok(Json(preview(&plan, &project, &parent, &name, &path, &room)).into_response());
    }
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(ApiError::conflict(
            "folder_exists",
            format!("{} exists already: choose another name.", path.display()),
        ));
    }
    if !room.fits() {
        return Err(ApiError::unprocessable(
            "no_room",
            format!(
                "The copy takes about {}, and {} is free on that disk: {} are to stay free.",
                gigabytes(room.needs),
                gigabytes(room.free.unwrap_or(0)),
                gigabytes(ROOM)
            ),
        ));
    }
    let made = make(&state, project, path, plan).await?;
    super::routes::audit(
        &state,
        &ctx,
        "team.copy.create",
        json!({ "path": made.path, "of": made.of, "branch": made.branch }),
    );
    let body = json!({
        "path": made.path,
        "name": name,
        "copyOf": made.of,
        "branch": made.branch,
        "commit": made.commit,
    });
    Ok((StatusCode::CREATED, Json(body)).into_response())
}

/// The project's folder, resolved: a full path of this computer that
/// exists.
fn check_folder(raw: &str) -> ApiResult<PathBuf> {
    if raw.trim().is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_cwd",
            "Choose the project to copy.",
        ));
    }
    check_parent(raw)
}

/// A copy never goes into a config directory, our data folder, or the
/// project it is made of.
fn not_reserved(state: &AppState, project: &Path, path: &Path) -> ApiResult<()> {
    if paths::is_within(path, project) {
        return Err(ApiError::unprocessable(
            "folder_not_allowed",
            format!(
                "{} is inside the project itself: choose a folder outside it.",
                path.display()
            ),
        ));
    }
    match reserved(state)
        .into_iter()
        .find(|dir| paths::is_within(path, dir))
    {
        Some(dir) => Err(ApiError::unprocessable(
            "folder_not_allowed",
            format!(
                "{} is inside {}: Mother Claude never makes a copy inside a Claude configuration \
                 folder or its own data folder.",
                path.display(),
                dir.display()
            ),
        )),
        None => Ok(()),
    }
}

/// `<project>-copy`, or with the first number that is free in `parent`.
fn free_name(parent: &Path, project: &Path) -> String {
    let project = project.file_name().unwrap_or_default().to_string_lossy();
    (1..1_000)
        .map(|n| match n {
            1 => format!("{project}-copy"),
            n => format!("{project}-copy-{n}"),
        })
        .find(|name| std::fs::symlink_metadata(parent.join(name)).is_err())
        .unwrap_or_else(|| format!("{project}-copy"))
}

/// The room a copy needs on the disk it goes on, and what is free there.
struct Room {
    needs: u64,
    /// Git's own files are shared with the project's.
    shared: bool,
    free: Option<u64>,
}

impl Room {
    fn of(plan: &CopyPlan, parent: &Path) -> Self {
        let shared = same_disk(&plan.top, parent);
        let history = if shared { 0 } else { plan.history };
        Self {
            needs: plan.bytes + plan.carried.bytes() + history,
            shared,
            free: free_space(parent),
        }
    }

    fn fits(&self) -> bool {
        self.free.is_none_or(|free| free >= self.needs + ROOM)
    }
}

/// What the start sheet shows before a copy is made.
fn preview(
    plan: &CopyPlan,
    project: &Path,
    parent: &Path,
    name: &str,
    path: &Path,
    room: &Room,
) -> Value {
    json!({
        "project": project.to_string_lossy(),
        "parent": parent.to_string_lossy(),
        "name": name,
        "path": path.to_string_lossy(),
        "exists": std::fs::symlink_metadata(path).is_ok(),
        "branch": plan.branch,
        "commit": plan.commit,
        "files": plan.files,
        "needsBytes": room.needs,
        "historyShared": room.shared,
        "historyBytes": plan.history,
        "carried": plan.carried.files.iter().take(20).map(|(p, _)| p).collect::<Vec<_>>(),
        "carriedCount": plan.carried.files.len(),
        "largeFiles": plan.large.len(),
        // What git ignores there (dependencies, build output): the copy
        // makes its own.
        "ignoredBytes": plan.ignored.0,
        "ignoredMore": plan.ignored.1,
        "uncommitted": plan.uncommitted,
        "freeBytes": room.free,
        "keepFreeBytes": ROOM,
        "fits": room.fits(),
    })
}

/// Make it, to the end even when its caller goes away.
async fn make(
    state: &AppState,
    project: PathBuf,
    path: PathBuf,
    plan: CopyPlan,
) -> ApiResult<CopyRecord> {
    let git = state.machines.moves.git();
    let copies = state.teams.copies.clone();
    let work = move || -> ApiResult<CopyRecord> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let hex = uuid::Uuid::new_v4().simple().to_string();
        let half = path.with_file_name(format!(".{name}{MAKING}{}", &hex[..8]));
        let mut record = CopyRecord {
            path: path.to_string_lossy().into_owned(),
            of: project.to_string_lossy().into_owned(),
            branch: plan.branch.clone(),
            commit: plan.commit.clone(),
            made_at: crate::claude::registry::now_ms(),
            mark: None,
            making: Some(half.to_string_lossy().into_owned()),
        };
        copies.put(record.clone());
        let placed = code::make_copy(&git, &plan, &half)
            .map_err(refused)
            .and_then(|commit| {
                put_in_place(&half, &path).map_err(|e| {
                    ApiError::unprocessable(
                        "invalid_cwd",
                        format!("Could not make {}: {e}", path.display()),
                    )
                })?;
                Ok(commit)
            });
        match placed {
            Ok(commit) => {
                record.commit = commit;
                record.making = None;
                record.mark = folder_mark(&path);
                copies.put(record.clone());
                Ok(record)
            }
            Err(e) => {
                remove_half(&half);
                copies.forget(&record.path);
                Err(e)
            }
        }
    };
    tokio::spawn(async move { tokio::task::spawn_blocking(work).await })
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(e.to_string()))?
}

/// The finished copy takes its name, never over a folder that is there. On
/// Windows a program that looks at new files (a virus scanner) may hold one
/// for a moment.
fn put_in_place(half: &Path, path: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(std::io::ErrorKind::AlreadyExists.into());
        }
        match std::fs::rename(half, path) {
            Err(e) if cfg!(windows) && tries < 20 && e.raw_os_error() == Some(5) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &Path, of: &str) -> CopyRecord {
        CopyRecord {
            path: path.to_string_lossy().into_owned(),
            of: of.into(),
            mark: folder_mark(path),
            ..Default::default()
        }
    }

    #[test]
    fn a_copy_is_known_by_its_folder_as_long_as_it_is_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        let pay = tmp.path().join("shop-pay");
        std::fs::create_dir_all(pay.join("src")).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let of = |c: &Copies, p: &Path| c.of(&p.to_string_lossy());
        let copies = Copies::load(Some(&data));
        assert_eq!(of(&copies, &pay), None);
        copies.put(record(&pay, "/p/shop"));
        assert_eq!(of(&copies, &pay).as_deref(), Some("/p/shop"));
        assert_eq!(
            of(&copies, &pay.join("src")),
            None,
            "a folder in it is none"
        );
        assert_eq!(of(&copies, &tmp.path().join("shop-pay-2")), None);
        // It counts as its project, and a folder in it as that one's.
        let counts = |p: &Path| counts_as(&p.to_string_lossy());
        let native = |p: &str| p.replace('/', std::path::MAIN_SEPARATOR_STR);
        assert_eq!(counts(&pay), native("/p/shop"));
        let app = pay.join("src").join("app");
        assert_eq!(counts(&app), native("/p/shop/src/app"));
        let other = tmp.path().join("shop-pay-2");
        assert_eq!(counts(&other), other.to_string_lossy());
        // Kept over a restart.
        let again = Copies::load(Some(&data));
        assert_eq!(of(&again, &pay).as_deref(), Some("/p/shop"));
        // Another folder at its path is no copy of anything.
        std::fs::rename(&pay, tmp.path().join("moved")).unwrap();
        assert_eq!(of(&again, &pay), None);
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::create_dir(&pay).unwrap();
        assert_eq!(of(&again, &pay), None);
        assert_eq!(counts(&pay), pay.to_string_lossy());
    }

    #[test]
    fn what_was_never_finished_is_taken_away_at_the_next_start() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let half = tmp.path().join(format!(".shop-pay{MAKING}0a1b2c3d"));
        let other = tmp.path().join("precious");
        for d in [&half, &other] {
            std::fs::create_dir_all(d.join(".git")).unwrap();
        }
        let copies = Copies::load(Some(&data));
        for (name, making) in [("shop-pay", &half), ("shop-art", &other)] {
            copies.put(CopyRecord {
                making: Some(making.to_string_lossy().into_owned()),
                ..record(&tmp.path().join(name), "/p/shop")
            });
        }
        assert_eq!(
            copies.of(&tmp.path().join("shop-pay").to_string_lossy()),
            None
        );
        let again = Copies::load(Some(&data));
        assert!(again.lock().is_empty());
        for _ in 0..200 {
            if !half.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!half.exists());
        assert!(other.exists(), "never a folder by another name");
    }

    #[test]
    fn a_copy_gets_the_first_free_name() {
        let tmp = tempfile::tempdir().unwrap();
        let name = || free_name(tmp.path(), Path::new("/p/shop"));
        assert_eq!(name(), "shop-copy");
        std::fs::create_dir(tmp.path().join("shop-copy")).unwrap();
        assert_eq!(name(), "shop-copy-2");
    }
}
