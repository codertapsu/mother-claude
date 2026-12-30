//! The files a run made, brought into the asking session's project
//! (`machine_output {id, artifact, into?, replace?}`): one by its path, or all
//! that a glob names among those the run listed.
//!
//! By themselves they go where git ignores them,
//! `.mother-claude/artifacts/<run>/`. With `into` they go to a folder of the
//! session's own, each below it as it lies below the glob's own folders
//! (`out/**`: `out/a/1.png` becomes `<into>/a/1.png`). That is a change of its
//! files like any other: only where its team's role may write, never where
//! Mother Claude guards something, never through a link, and over a file that is
//! there only when that was said. Nothing comes when one of them may not. Each
//! comes to the run's own folder first and takes its place once it is whole, if
//! that is still free: nothing half done stands in the project. One that cannot
//! come is left and named, and the others come all the same.

use std::path::{Path, PathBuf};

use futures_util::StreamExt;
use serde_json::json;

use super::source::{self, artifacts_dir, own_run, size_text};
use super::{publish, FetchedArtifact, RunRecord, MAX_ARTIFACT, MAX_ARTIFACTS};
use crate::machines::{self as m, code};
use crate::mcp::{Caller, ToolError};
use crate::orchestration::guard;
use crate::state::AppState;

/// What one call brings at most, all its files together.
const MAX_BYTES: u64 = 1 << 30;
/// How many come at the same time.
const AT_ONCE: usize = 4;
/// Files an answer names of those it leaves.
const NAMED: usize = 5;
/// Files a run kept at most before v0.31.0, on a computer that has that yet.
const OLDER_MAX: usize = 100;
/// No call is that long under way.
const LEFT_FOR: std::time::Duration = std::time::Duration::from_secs(2 * 60 * 60);
/// A file came to be where one was to go.
const THERE: &str = "already_there";
/// Refusals that hold for every file of a run.
const NOBODY_THERE: [&str; 4] = ["unreachable", "machines_off", "grant_missing", "not_paired"];

/// What a call asks for.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// A file the run listed, or a glob for several.
    pub which: String,
    /// The folder of the session's own they go to.
    pub into: Option<String>,
    /// Also over files that are there.
    pub replace: bool,
}

/// One of them: its path on the computer that made it, and below the folder it
/// goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pick {
    path: String,
    size: u64,
    below: String,
}

fn has_wildcard(part: &str) -> bool {
    part.contains(['*', '?', '['])
}

/// The files of run `r` that `which` names, as the run's own glob names them (a
/// folder: all in it), and whether that was one by its path (`into`: they go to
/// a folder of the session's own).
fn picked(r: &RunRecord, which: &str, into: bool, fold: bool) -> Result<(Vec<Pick>, bool), String> {
    let which = which.trim().replace('\\', "/");
    let which = which.trim_start_matches("./");
    let listed = || r.artifacts.iter().filter(|a| code::safe_rel_path(&a.path));
    let pick = |path: &str, size: u64, below: &str| Pick {
        path: path.to_string(),
        size,
        below: below.to_string(),
    };
    if let Some(a) = listed().find(|a| a.path == which) {
        let name = a.path.rsplit('/').next().unwrap_or(&a.path);
        let below = if into { name } else { &a.path };
        return Ok((vec![pick(&a.path, a.size, below)], true));
    }
    // The folders a glob names itself are not repeated in one's own.
    let parts: Vec<&str> = which.trim_start_matches('/').split('/').collect();
    let own = parts[..parts.len() - 1]
        .iter()
        .take_while(|p| !has_wildcard(p))
        .count();
    let files: Vec<Pick> = listed()
        .filter_map(|a| {
            let comps: Vec<String> = a.path.split('/').map(str::to_string).collect();
            guard::glob_matches(which, &comps, fold).then(|| {
                let skip = if into { own.min(comps.len() - 1) } else { 0 };
                pick(&a.path, a.size, &comps[skip..].join("/"))
            })
        })
        .collect();
    match files.is_empty() {
        true => Err(format!(
            "None of the files run {} listed is called {which}.",
            r.id
        )),
        false => Ok((files, false)),
    }
}

/// `into` as a folder below `cwd` (`""`: that itself), when it is one.
fn below(cwd: &Path, into: &str) -> Option<String> {
    let t = into.trim().replace('\\', "/");
    let rel = match Path::new(&t).is_absolute() {
        true => {
            let real = crate::claude::paths::canonical_or_given;
            let (at, own) = (real(Path::new(&t)), real(cwd));
            let rest = at.strip_prefix(&own).ok()?.to_string_lossy().into_owned();
            rest.replace('\\', "/")
        }
        false => t,
    };
    let rel = rel.trim_start_matches("./").trim_end_matches('/');
    match rel {
        "" | "." => Some(String::new()),
        r => (code::safe_rel_path(r) && code::holdable_here(r)).then(|| r.to_string()),
    }
}

/// Why nothing may be written at `rel` below `cwd` as far as its folders go: a
/// link, or a file where a folder is meant.
fn in_the_way(cwd: &Path, rel: &str) -> Option<String> {
    let mut at = cwd.to_path_buf();
    let parts: Vec<&str> = rel.split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        at.push(part);
        let Ok(meta) = std::fs::symlink_metadata(&at) else {
            return None;
        };
        let last = i + 1 == parts.len();
        let fine = match last {
            true => meta.is_file(),
            false => meta.is_dir(),
        };
        if meta.file_type().is_symlink() || !fine {
            let what = if last { "file" } else { "folder" };
            return Some(format!("{} is no {what} of this session's.", at.display()));
        }
    }
    None
}

/// Up to [`NAMED`] of `names`, and how many more there are.
fn named(names: &[&str]) -> String {
    let shown = names.iter().take(NAMED).copied().collect::<Vec<_>>();
    match names.len().saturating_sub(NAMED) {
        0 => shown.join(", "),
        n => format!("{} and {n} more", shown.join(", ")),
    }
}

fn files_word(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}

/// `machine_output {id, artifact, into?, replace?}`.
pub async fn fetch(
    state: &AppState,
    caller: &Caller,
    id: &str,
    want: Wanted,
) -> Result<String, ToolError> {
    let run = own_run(state, caller, id).await?;
    let r = run.record();
    let from_windows = state
        .machines
        .store_read(|f| f.peer(&r.machine).is_some_and(|p| p.os == "windows"));
    let (files, one) =
        picked(&r, &want.which, want.into.is_some(), from_windows).map_err(ToolError::invalid)?;
    // Too large to travel: one asked for by its name is refused by whoever has
    // it, the others are left and named.
    let (files, large): (Vec<Pick>, Vec<Pick>) = files
        .into_iter()
        .partition(|f| one || f.size <= MAX_ARTIFACT);
    let all: u64 = files.iter().map(|f| f.size).sum();
    if !one && all > MAX_BYTES {
        return Err(ToolError::new(
            "too_large",
            format!(
                "These are {} in all, and one call brings {} at most: name fewer at a time.",
                size_text(all),
                size_text(MAX_BYTES)
            ),
        ));
    }
    let (cwd, dir) = match &want.into {
        Some(into) => own_folder(state, caller, into, &files).await?,
        None => {
            let dir = artifacts_dir(Path::new(&r.project), id)
                .map_err(|e| ToolError::new("not_written", e))?;
            (dir.clone(), dir)
        }
    };
    let at = |f: &Pick| f.below.split('/').fold(dir.clone(), |p, s| p.join(s));
    let own = match want.into {
        Some(_) => Some(Own {
            replace: want.replace,
            coming: Coming::of(&r)?,
            dir: dir.clone(),
            cwd: cwd.clone(),
        }),
        None => None,
    };
    // (In the run's own folder a file is that run's, whenever it came.)
    let stays = |f: &Pick| own.as_ref().is_some_and(|o| !o.replace) && at(f).exists();
    let (mut there, coming): (Vec<Pick>, Vec<Pick>) = files.into_iter().partition(stays);

    let mut came: Vec<(Pick, PathBuf, u64)> = Vec::new();
    let mut refused: Vec<(Pick, ToolError)> = Vec::new();
    let mut gone = false;
    {
        let (r, own) = (&r, own.as_ref());
        // (Each one owned by its own work: a borrowed one is not general enough for
        // a future that may move between threads.)
        let each = coming.iter().cloned().map(|f| (at(&f), f));
        let mut going = futures_util::stream::iter(each.map(|(dest, f)| async move {
            let got = bring_one(state, r, &f, &dest, own).await;
            (f, dest, got)
        }))
        .buffer_unordered(AT_ONCE);
        while let Some((f, dest, got)) = going.next().await {
            match got {
                Ok(size) => {
                    let now = m::now();
                    run.update(|r| {
                        r.fetched.retain(|x| x.path != f.path);
                        r.fetched.push(FetchedArtifact {
                            path: f.path.clone(),
                            to: dest.display().to_string(),
                            size,
                            at: now,
                        });
                    });
                    came.push((f, dest, size));
                }
                Err(e) if e.code == THERE => there.push(f),
                Err(e) => {
                    // The computer is out of reach: so is the rest.
                    gone = NOBODY_THERE.contains(&e.code.as_str());
                    refused.push((f, e));
                    if gone {
                        break;
                    }
                }
            }
        }
    }
    if !came.is_empty() {
        state.machines.work.save(&run);
        publish(state);
    }
    if came.is_empty() && !refused.is_empty() {
        // Nothing came: why.
        let more = refused.len() - 1;
        let (f, e) = refused.remove(0);
        return Err(match (one, more) {
            (true, _) => e,
            (false, 0) => ToolError::new(e.code, format!("{}: {}", f.path, e.message)),
            (false, n) => ToolError::new(
                e.code,
                format!("{}: {} Nor did {} more come.", f.path, e.message, n),
            ),
        });
    }
    let bytes: u64 = came.iter().map(|(_, _, s)| s).sum();
    let mut out = match (came.as_slice(), one) {
        ([], _) => format!("Nothing new from {}.", r.machine_name),
        ([(f, dest, size)], true) => format!(
            "{} ({}) from {} is now at {}.",
            f.path,
            size_text(*size),
            r.machine_name,
            dest.display()
        ),
        (some, _) => format!(
            "{} ({}) from {} {} now in {}.",
            files_word(some.len()),
            size_text(bytes),
            r.machine_name,
            if some.len() == 1 { "is" } else { "are" },
            dir.display()
        ),
    };
    if !there.is_empty() {
        let names: Vec<&str> = there.iter().map(|f| f.below.as_str()).collect();
        let (were, stay) = match names.len() {
            1 => ("was", "stays as it is"),
            _ => ("were", "stay as they are"),
        };
        out.push_str(&format!(
            " {} {were} there already and {stay}: {} (replace: true writes over them).",
            files_word(names.len()),
            named(&names)
        ));
    }
    if let Some((_, e)) = refused.first() {
        let names: Vec<&str> = refused.iter().map(|(f, _)| f.path.as_str()).collect();
        out.push_str(&format!(
            " {} did not come: {}. {}{}",
            files_word(names.len()),
            named(&names),
            e.message,
            if gone {
                " Ask again for the rest: what is there stays."
            } else {
                ""
            }
        ));
    }
    if !large.is_empty() {
        let names: Vec<&str> = large.iter().map(|f| f.path.as_str()).collect();
        out.push_str(&format!(
            " Left there, being larger than {}: {}.",
            size_text(MAX_ARTIFACT),
            named(&names)
        ));
    }
    if !one && (r.artifacts.len() >= MAX_ARTIFACTS || r.artifacts.len() == OLDER_MAX) {
        out.push_str(&format!(
            " The run listed its first {} files only: there may be more.",
            r.artifacts.len()
        ));
    }
    Ok(out)
}

/// The calling session's folder and the one in it that `into` names, or why one
/// of `files` may not be written there.
async fn own_folder(
    state: &AppState,
    caller: &Caller,
    into: &str,
    files: &[Pick],
) -> Result<(PathBuf, PathBuf), ToolError> {
    let asker = source::asker(state, caller).await?;
    let rel = asker.rel.split('/').filter(|c| !c.is_empty());
    let cwd = rel.fold(asker.top.clone(), |p, c| p.join(c));
    let folder = below(&cwd, into).ok_or_else(|| {
        ToolError::invalid("into is a folder inside this session's folder (relative, no `..`).")
    })?;
    let env = crate::pending::DangerEnv::current(cwd.to_str());
    for f in files {
        let rel = match folder.as_str() {
            "" => f.below.clone(),
            d => format!("{d}/{}", f.below),
        };
        if !code::holdable_here(&rel) {
            return Err(ToolError::invalid(format!(
                "This computer cannot hold a file named {rel}."
            )));
        }
        if let Some(why) = in_the_way(&cwd, &rel) {
            return Err(ToolError::new("not_written", why));
        }
        let at = rel.split('/').fold(cwd.clone(), |p, c| p.join(c));
        let at = at.to_string_lossy();
        if let Some(what) = crate::pending::sensitive_path(&at, &env) {
            return Err(ToolError::new(
                "not_written",
                format!("{rel} is {what}: no file of a run goes there."),
            ));
        }
        let input = json!({ "file_path": at });
        let no = guard::decide(state, &asker.session, "Write", &input, cwd.to_str());
        if let Some(why) = no.await {
            return Err(ToolError::new("not_yours", why));
        }
    }
    let dir = folder.split('/').filter(|c| !c.is_empty());
    let dir = dir.fold(cwd.clone(), |p, c| p.join(c));
    Ok((cwd, dir))
}

/// A folder of the session's own that files go to.
struct Own {
    /// The session's folder, and the one in it.
    cwd: PathBuf,
    dir: PathBuf,
    /// Also over files that are there.
    replace: bool,
    coming: Coming,
}

/// Where the files of one call come before they take their place: in the run's
/// own folder, which git ignores. It goes with the call, however that ends.
struct Coming(PathBuf);

impl Coming {
    fn of(r: &RunRecord) -> Result<Self, ToolError> {
        let dir = artifacts_dir(Path::new(&r.project), &r.id)
            .map_err(|e| ToolError::new("not_written", e))?;
        let coming = dir.join(".coming");
        // (What a call left that Mother Claude's end cut off.)
        for old in std::fs::read_dir(&coming).into_iter().flatten().flatten() {
            let made = old.metadata().and_then(|m| m.modified()).ok();
            if made
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|e| e >= LEFT_FOR)
            {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        let call = uuid::Uuid::new_v4().simple().to_string();
        Ok(Self(coming.join(call)))
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        // What was made for it goes too, unless something else is in there.
        for made in self.0.ancestors().skip(1).take(2) {
            let _ = std::fs::remove_dir(made);
        }
    }
}

/// Brings one to `dest`; its size.
async fn bring_one(
    state: &AppState,
    r: &RunRecord,
    f: &Pick,
    dest: &Path,
    own: Option<&Own>,
) -> Result<u64, ToolError> {
    let file = source::look(state, r, &f.path, MAX_ARTIFACT).await?;
    let Some(own) = own else {
        source::bring(state, r, &file, dest).await?;
        return Ok(file.size);
    };
    let whole = own.coming.0.join(uuid::Uuid::new_v4().simple().to_string());
    source::bring(state, r, &file, &whole).await?;
    let (cwd, dir) = (own.cwd.clone(), own.dir.clone());
    let (below, replace) = (f.below.clone(), own.replace);
    let put = tokio::task::spawn_blocking(move || put(&cwd, &dir, &below, &whole, replace));
    put.await
        .map_err(|e| ToolError::new("internal", e.to_string()))??;
    Ok(file.size)
}

/// Puts the file `whole` at `below` in `dir`, a folder in `cwd`, as what is there
/// is now: a while went by since it was looked at.
fn put(cwd: &Path, dir: &Path, below: &str, whole: &Path, replace: bool) -> Result<(), ToolError> {
    let no = |why: String| ToolError::new("not_written", why);
    let failed = |e: std::io::Error| no(e.to_string());
    let to = below.split('/').fold(dir.to_path_buf(), |p, c| p.join(c));
    let rel = to.strip_prefix(cwd).map_err(|e| no(e.to_string()))?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    if let Some(why) = in_the_way(cwd, &rel) {
        return Err(no(why));
    }
    let folder = to.parent().unwrap_or(dir);
    std::fs::create_dir_all(folder).map_err(failed)?;
    let real = |p: &Path| crate::claude::paths::canonicalize(p).map_err(failed);
    if !real(folder)?.starts_with(real(cwd)?) {
        return Err(no(format!(
            "{} leads out of this session's folder.",
            folder.display()
        )));
    }
    if replace {
        // (Another volume cannot take it by its name alone.)
        let copied = || {
            let beside = to.with_file_name(format!(".{}.part", uuid::Uuid::new_v4().simple()));
            let done = std::fs::copy(whole, &beside).and_then(|_| std::fs::rename(&beside, &to));
            done.inspect_err(|_| {
                let _ = std::fs::remove_file(&beside);
            })
        };
        return std::fs::rename(whole, &to)
            .or_else(|_| copied())
            .map_err(failed);
    }
    let there = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ToolError::new(THERE, rel.clone()),
        _ => no(e.to_string()),
    };
    match std::fs::hard_link(whole, &to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(there(e)),
        // No links there, or another volume.
        Err(_) => {
            let new = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&to);
            let mut new = new.map_err(there)?;
            let from = std::fs::File::open(whole);
            let done = from.and_then(|mut f| std::io::copy(&mut f, &mut new));
            done.map(|_| ()).map_err(|e| {
                let _ = std::fs::remove_file(&to);
                failed(e)
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_takes_its_place_only_where_that_is_free() {
        let top = tempfile::tempdir().unwrap();
        let cwd = top.path().join("shop");
        let dir = cwd.join("art");
        std::fs::create_dir_all(&cwd).unwrap();
        let came = |text: &str| {
            let at = top.path().join(uuid::Uuid::new_v4().to_string());
            std::fs::write(&at, text).unwrap();
            at
        };
        let has = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
        put(&cwd, &dir, "a/1.txt", &came("one"), false).unwrap();
        assert_eq!(has("a/1.txt"), "one");
        // It came to be there while the other was on its way.
        let e = put(&cwd, &dir, "a/1.txt", &came("two"), false).unwrap_err();
        assert_eq!((e.code.as_str(), has("a/1.txt").as_str()), (THERE, "one"));
        put(&cwd, &dir, "a/1.txt", &came("two"), true).unwrap();
        assert_eq!(has("a/1.txt"), "two");
        assert_eq!(std::fs::read_dir(dir.join("a")).unwrap().count(), 1);
        // A folder where a file is meant, and one that became a link.
        let e = put(&cwd, &dir, "a", &came("three"), true).unwrap_err();
        assert_eq!(e.code, "not_written");
        #[cfg(unix)]
        {
            let out = top.path().join("out");
            std::fs::create_dir_all(&out).unwrap();
            std::os::unix::fs::symlink(&out, dir.join("b")).unwrap();
            let e = put(&cwd, &dir, "b/1.txt", &came("four"), true).unwrap_err();
            assert_eq!(e.code, "not_written");
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
        }
    }
}
