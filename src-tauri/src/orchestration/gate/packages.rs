//! The packages a goal keeps (docs/TEAMS.md "Packages"): the files a check
//! on its whole change names (`Check::artifacts`) and made — on this
//! computer, or on a paired one that sends them here — in `<app
//! data>/gates/<team>/files/<goal>/<check>-<run>/`. Each check's newest,
//! until [`KEPT_MS`] after its goal has ended, or its team goes. They are
//! copied, hashed and handed out as they are: nothing here opens one or
//! runs it.
//!
//! Only the check's command passes or fails. A file that does not come is
//! said on the package; a computer that cannot be reached before all of
//! them are here has them wait there, as its checks do.

use std::collections::HashSet;
use std::time::SystemTime;

use super::*;
use crate::machines::work::files::{self, Most, MAX_BYTES, MAX_FILES};
use crate::machines::work::source;
use crate::machines::work::{Artifact, RunRecord};
use crate::mcp::ToolError;
use crate::orchestration::board::{size_words, Coming, Package, PackageFile};
use crate::orchestration::templates::Check;

/// The folder of the packages, in a team's folder of its gates.
const FILES: &str = "files";
/// How long a goal's packages are kept once it has ended.
const KEPT_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How often the ones of goals long ended are looked for.
const SWEEP_MS: i64 = 60 * 60 * 1000;

/// A check of a run on a goal's whole change.
pub(super) struct Of<'a> {
    pub team: &'a Team,
    pub goal: u64,
    pub run: u32,
    pub check: &'a Check,
    pub commit: Option<&'a str>,
}

/// Where a goal's packages are.
fn goal_dir(state: &AppState, team: &str, goal: u64) -> Option<PathBuf> {
    team_dir(state, team).map(|d| d.join(FILES).join(goal.to_string()))
}

/// Where what `check` made in run `run` is.
fn folder(state: &AppState, team: &str, goal: u64, check: &str, run: u32) -> Option<PathBuf> {
    let name = format!("{check}-{run}");
    let dir = goal_dir(state, team, goal)?;
    (code::safe_rel_path(&name) && !name.contains('/')).then(|| dir.join(name))
}

/// Where each file of a package is kept in its folder: by its own name —
/// in a numbered folder when one before it has that name.
fn kept_as<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .enumerate()
        .map(|(i, p)| {
            let name = p.rsplit('/').next().unwrap_or(p);
            match seen.insert(name.to_lowercase()) {
                true => PathBuf::from(name),
                false => PathBuf::from(format!("{}", i + 1)).join(name),
            }
        })
        .collect()
}

/// `note` and what else did not come, in one note.
fn with(note: Option<String>, left: Vec<String>) -> Option<String> {
    let all: Vec<String> = note.into_iter().chain(left).collect();
    (!all.is_empty()).then(|| all.join(" "))
}

/// The files `of`'s check names that its command made here, in `dir` from
/// `began` on: copied, and on the goal.
pub(super) async fn from_here(state: &AppState, of: &Of<'_>, dir: &Path, began: SystemTime) {
    let (top, globs) = (dir.to_path_buf(), of.check.artifacts.clone());
    let find = move || files::find(&top, &globs, began, Most::default());
    let found = tokio::task::spawn_blocking(find).await.unwrap_or_default();
    let total: u64 = found.files.iter().map(|f| f.size).sum();
    let into = folder(state, &of.team.id, of.goal, &of.check.id, of.run);
    let (kept, left) = match (files::no_room(state, total), into) {
        (Some(why), _) if total > 0 => (
            Vec::new(),
            vec![format!("They need {}: {why}.", size_words(total))],
        ),
        (_, Some(into)) => {
            let top = dir.to_path_buf();
            tokio::task::spawn_blocking(move || copy(&top, &found.files, &into))
                .await
                .unwrap_or_default()
        }
        (_, None) => return,
    };
    keep(state, of, None, kept, with(found.note, left)).await;
}

/// `files` of `top`, copied to `into`: what is there now, and why the
/// others are not.
fn copy(top: &Path, files: &[Artifact], into: &Path) -> (Vec<PackageFile>, Vec<String>) {
    let _ = std::fs::remove_dir_all(into);
    let (mut kept, mut left) = (Vec::new(), Vec::new());
    let names = kept_as(files.iter().map(|f| f.path.as_str()));
    for (f, name) in files.iter().zip(names) {
        let one = || -> std::io::Result<PackageFile> {
            let from = files::inside(top, &f.path)
                .ok_or_else(|| std::io::Error::other("it is not there any more"))?;
            let to = into.join(&name);
            private(to.parent().unwrap_or(into))?;
            std::fs::copy(from, &to)?;
            let (size, sha256) = crate::claude::transfer::sha256_file(&to)?;
            Ok(PackageFile {
                path: f.path.clone(),
                size,
                sha256,
                ..Default::default()
            })
        };
        match one() {
            Ok(f) => kept.push(f),
            Err(e) => left.push(format!("{} could not be copied: {e}.", f.path)),
        }
    }
    (kept, left)
}

/// `dir`, made for the user alone.
fn private(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    crate::claude::transfer::private_dir(dir);
    Ok(())
}

/// Why a file on another computer does not come now, and may later; else
/// it never will.
fn later(e: &ToolError) -> bool {
    !matches!(
        e.code.as_str(),
        "artifact_gone" | "artifact_unknown" | "artifact_too_large" | "too_large"
    )
}

/// The files `of`'s check names that its command made on the computer that
/// ran it (`r`: its run there): brought here, and on the goal. `Err`: why
/// they do not come now; what has come stays, and the rest is asked for
/// again.
pub(super) async fn from_there(state: &AppState, of: &Of<'_>, r: &RunRecord) -> Result<(), String> {
    let mut left: Vec<String> = Vec::new();
    // Named from its project's top there; held to what a check may bring,
    // whatever that computer says.
    let below = |path: &str| -> Option<String> {
        let rel = match r.cwd.as_str() {
            "" => Some(path),
            cwd => path.strip_prefix(cwd)?.strip_prefix('/'),
        }?;
        (code::safe_rel_path(path) && code::holdable_here(rel)).then(|| rel.to_string())
    };
    let mut files: Vec<(&Artifact, String)> = Vec::new();
    let mut total = 0u64;
    for a in &r.artifacts {
        match below(&a.path) {
            None => left.push(format!("{} cannot be kept on this computer.", a.path)),
            Some(_) if files.len() >= MAX_FILES || total.saturating_add(a.size) > MAX_BYTES => {
                left.push(format!("{} is more than a check brings.", a.path));
            }
            Some(rel) => {
                total += a.size;
                files.push((a, rel));
            }
        }
    }
    let mut kept: Vec<PackageFile> = Vec::new();
    if !files.is_empty() {
        let coming = Coming {
            files: files.len(),
            bytes: total,
            ..Default::default()
        };
        let what = coming.words();
        let (subject, check) = (Subject::Goal(of.goal), of.check.id.clone());
        on_board(state, of.team, |b, _| {
            b.step_brings(subject, of.run, &check, coming, now_ms())
        })
        .await;
        let into = folder(state, &of.team.id, of.goal, &of.check.id, of.run)
            .ok_or("Mother Claude has no data folder to keep them in")?;
        let here: u64 = kept_as(files.iter().map(|(_, rel)| rel.as_str()))
            .iter()
            .map(|n| crate::machines::chunks::have(&into.join(n)))
            .sum();
        if let Some(why) = files::no_room(state, total.saturating_sub(here)) {
            return Err(format!(
                "it passed, and its files ({what}) have no room here: {why}"
            ));
        }
        let names = kept_as(files.iter().map(|(_, rel)| rel.as_str()));
        for ((a, rel), name) in files.iter().zip(names) {
            let to = into.join(name);
            private(to.parent().unwrap_or(&into)).map_err(|e| e.to_string())?;
            let got = async {
                let file = source::look(state, r, &a.path, MAX_BYTES).await?;
                source::bring(state, r, &file, &to).await?;
                Ok::<_, ToolError>(file)
            };
            match got.await {
                Ok(file) => kept.push(PackageFile {
                    path: rel.clone(),
                    size: file.size,
                    sha256: file.sha256,
                    ..Default::default()
                }),
                Err(e) if later(&e) => {
                    let why = e.message.trim_end_matches('.');
                    return Err(format!(
                        "it passed, and its files ({what}) are still there: {why}"
                    ));
                }
                Err(e) => left.push(format!("{rel} did not come: {}", e.message)),
            }
        }
    }
    let on = Some((r.machine.as_str(), r.machine_name.as_str()));
    keep(state, of, on, kept, with(r.files_note.clone(), left)).await;
    Ok(())
}

/// The package is the goal's, and what the check made before goes.
async fn keep(
    state: &AppState,
    of: &Of<'_>,
    on: Option<(&str, &str)>,
    files: Vec<PackageFile>,
    note: Option<String>,
) {
    let (count, bytes) = (files.len(), files.iter().map(|f| f.size).sum::<u64>());
    let package = Package {
        check: of.check.id.clone(),
        title: of.check.title.clone(),
        machine: on.map(|(id, _)| id.to_string()),
        machine_name: on.map(|(_, name)| name.to_string()).unwrap_or_default(),
        run: of.run,
        commit: of.commit.map(str::to_string),
        at: now_ms(),
        files,
        note,
        ..Default::default()
    };
    let is_goal_s = on_board(state, of.team, |b, _| {
        b.keep_package(of.goal, package, now_ms())
            .map(|c| GateNews::Goal(Box::new(c)))
    })
    .await;
    if let Some(dir) = goal_dir(state, &of.team.id, of.goal) {
        let (check, run) = (of.check.id.clone(), of.run);
        let clean = move || match is_goal_s {
            true => drop_others(&dir, &check, run),
            // Its run was over before it came.
            false => {
                let _ = std::fs::remove_dir_all(dir.join(format!("{check}-{run}")));
            }
        };
        let _ = tokio::task::spawn_blocking(clean).await;
    }
    if is_goal_s {
        state
            .devices
            .audit
            .record(crate::server::devices::audit::AuditEntry {
                action: "team.gate.files".into(),
                principal: Some("system".into()),
                detail: Some(json!({
                    "team": of.team.id,
                    "goal": of.goal,
                    "check": of.check.id,
                    "run": of.run,
                    "machine": on.map(|(id, _)| id),
                    "files": count,
                    "bytes": bytes,
                })),
                ..crate::server::devices::audit::AuditEntry::now()
            });
    }
}

/// The folders in `dir` of what `check` made in runs other than `run`,
/// removed.
fn drop_others(dir: &Path, check: &str, run: u32) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let of = name.strip_prefix(check).and_then(|n| n.strip_prefix('-'));
        let of = of.and_then(|n| n.parse::<u32>().ok());
        if of.is_some_and(|n| n != run) {
            if let Err(e) = std::fs::remove_dir_all(e.path()) {
                tracing::warn!(error = %e, "an older package could not be removed");
            }
        }
    }
}

/// The packages of goals that ended [`KEPT_MS`] ago go, and so does what no
/// goal has: a run cancelled while its files were on their way leaves some.
/// Looked for once in [`SWEEP_MS`].
pub(super) async fn sweep(state: &AppState, teams: &[Team]) {
    let now = now_ms();
    {
        let swept = &state.teams.gates.swept;
        let mut last = swept.lock().unwrap_or_else(|p| p.into_inner());
        if now - *last < SWEEP_MS {
            return;
        }
        *last = now;
    }
    for team in teams {
        let Some(dir) = team_dir(state, &team.id).map(|d| d.join(FILES)) else {
            return;
        };
        if !dir.exists() {
            continue;
        }
        let boards = &state.teams.boards;
        for goal in boards.read(&team.project, |b| b.old_packages(now - KEPT_MS)) {
            on_board(state, team, |b, _| {
                b.drop_packages(goal, now)
                    .map(|c| GateNews::Goal(Box::new(c)))
            })
            .await;
        }
        let used = boards.read(&team.project, Board::packages_in_use);
        let _ = tokio::task::spawn_blocking(move || tidy(&dir, &used)).await;
    }
}

/// The folders in `dir`, a team's packages, that are none of `used` (a
/// goal, a check and its run), removed.
fn tidy(dir: &Path, used: &[(u64, String, u32)]) {
    let folders = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten();
    for goal in folders(dir) {
        let id = goal.file_name().to_string_lossy().into_owned();
        let of: Vec<String> = used
            .iter()
            .filter(|(g, ..)| g.to_string() == id)
            .map(|(_, check, run)| format!("{check}-{run}"))
            .collect();
        for made in folders(&goal.path()) {
            let name = made.file_name().to_string_lossy().into_owned();
            if !of.contains(&name) {
                if let Err(e) = std::fs::remove_dir_all(made.path()) {
                    tracing::warn!(error = %e, "a package nobody has could not be removed");
                }
            }
        }
        // Gone once it is empty.
        let _ = std::fs::remove_dir(goal.path());
    }
}

/// The `n`th file (from 1) of what `check` made of goal `goal`, and where it
/// is here: only one the goal names, and as large as it was when it came.
pub fn file(
    state: &AppState,
    team: &Team,
    goal: u64,
    check: &str,
    n: usize,
) -> Option<(PathBuf, PackageFile)> {
    let package = state.teams.boards.read(&team.project, |b| {
        let of = &b.goal(goal)?.packages;
        of.iter().find(|p| p.check == check).cloned()
    })?;
    let i = n.checked_sub(1)?;
    let file = package.files.get(i)?.clone();
    let name = kept_as(package.files.iter().map(|f| f.path.as_str())).swap_remove(i);
    let path = folder(state, &team.id, goal, &package.check, package.run)?.join(name);
    let there = std::fs::symlink_metadata(&path).ok()?;
    (there.is_file() && there.len() == file.size).then_some((path, file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_name_and_a_second_one_of_it_has_a_folder() {
        let of = ["dist/x64/app.msi", "dist/arm64/App.msi", "dist/app.zip"];
        assert_eq!(
            kept_as(of.into_iter()),
            [
                PathBuf::from("app.msi"),
                PathBuf::from("2").join("App.msi"),
                PathBuf::from("app.zip")
            ]
        );
    }

    #[test]
    fn a_newer_package_takes_the_place_of_its_check_s_alone() {
        let dir = tempfile::tempdir().unwrap();
        let there = || -> Vec<String> {
            let mut all: Vec<String> = std::fs::read_dir(dir.path())
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            all.sort();
            all
        };
        for d in ["win-1", "win-2", "win-2-1", "mac-1"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        drop_others(dir.path(), "win", 2);
        assert_eq!(there(), ["mac-1", "win-2", "win-2-1"]);
    }

    #[test]
    fn what_no_goal_has_goes() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["1/win-1", "1/win-2", "2/mac-1", "3/win-1"] {
            std::fs::create_dir_all(dir.path().join(d)).unwrap();
        }
        let used = [(1, "win".to_string(), 2), (3, "win".to_string(), 1)];
        tidy(dir.path(), &used);
        let there = |d: &str| dir.path().join(d).exists();
        assert!(there("1/win-2") && there("3/win-1"));
        assert!(!there("1/win-1") && !there("2"));
        tidy(&dir.path().join("none"), &used);
    }

    #[test]
    fn what_is_copied_is_hashed_and_what_is_gone_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let (top, into) = (dir.path().join("work"), dir.path().join("kept"));
        std::fs::create_dir_all(top.join("dist")).unwrap();
        std::fs::write(top.join("dist/app.msi"), b"installer").unwrap();
        let file = |path: &str| Artifact {
            path: path.into(),
            size: 9,
        };
        let (kept, left) = copy(&top, &[file("dist/app.msi"), file("dist/gone.msi")], &into);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].path.as_str(), kept[0].size), ("dist/app.msi", 9));
        assert_eq!(
            kept[0].sha256,
            crate::claude::secrets::sha256_hex(b"installer")
        );
        assert_eq!(
            left,
            ["dist/gone.msi could not be copied: it is not there any more."]
        );
        assert_eq!(std::fs::read(into.join("app.msi")).unwrap(), b"installer");
    }
}
