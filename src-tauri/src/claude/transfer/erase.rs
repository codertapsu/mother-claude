//! Deleting one conversation for good, where it lies: one an API server's
//! client deleted, on a server that keeps nothing of it
//! (`bridge::claude_api::purge`). No job, and no undo copy at any moment.
//!
//! **What goes** is what a delete takes ([`super::delete`]), in every
//! account's directory: its transcripts, its `projects/<enc>/<id>/` folder,
//! `file-history/<id>`, `session-env/<id>` and its todo lists, a project
//! folder that leaves empty, and Claude Code's temporary files of it
//! ([`temp`]). Each is looked for by the conversation's id, never through
//! another one: what a look that was cut short left is found by the next.
//!
//! **A place that cannot be read is an error**, never "nothing there": what
//! can be read goes, and the caller looks again. So it does after a look
//! that found nothing: a process that ends writes its last lines after it
//! was told to.
//!
//! **Never touched:** a conversation that runs, and one somebody else went
//! on with (its lines say which program wrote them) — it holds their work.

use std::collections::HashSet;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};

use super::delete::{left_empty, running_in};
use super::{entries, find_transcripts, kind_of, TransferError};
use crate::claude::{ids, temp, ClaudeHome};
use crate::state::AppState;

/// What one look at a conversation found, and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Nothing of it was left anywhere.
    Nothing,
    /// What was left of it is gone now.
    Removed,
    /// It runs: nothing was touched.
    Runs,
    /// Somebody else went on with it: nothing was touched.
    Theirs,
}

/// One look at conversation `id`: whatever there is of it goes. It waits
/// behind a backup or a move. `Err`: some of it may still be here.
pub async fn erase(state: &AppState, id: &str) -> Result<Look, TransferError> {
    if !ids::is_session_id(id) {
        return Err(TransferError::Invalid(format!(
            "{id:?} is not a session id"
        )));
    }
    let _one = state.jobs.lock.lock().await;
    let (st, id) = (state.clone(), id.to_string());
    tokio::task::spawn_blocking(move || {
        let homes: Vec<ClaudeHome> = st.accounts.homes().into_iter().map(|(_, h)| h).collect();
        if super::ops::is_live(&st, &id) || homes.iter().any(|h| running_in(h).contains(&id)) {
            return Ok(Look::Runs);
        }
        look(&homes, &st.claude_temp.roots(&homes), &id)
    })
    .await
    .map_err(|e| TransferError::Io(e.to_string()))?
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> TransferError + '_ {
    move |e| super::io("deleting", path, e)
}

/// [`erase`] in `homes` and the temporary folders `temps`, of a conversation
/// that does not run. Blocking.
pub(super) fn look(
    homes: &[ClaudeHome],
    temps: &[PathBuf],
    id: &str,
) -> Result<Look, TransferError> {
    let mut found = Vec::new();
    let mut unread = None;
    for home in homes {
        match pieces(home, id) {
            Ok(p) => found.push(p),
            Err(e) => unread = Some(failed(home.base())(e)),
        }
    }
    for transcript in found.iter().flat_map(|(_, transcripts)| transcripts) {
        if went_on(transcript).map_err(failed(transcript))? {
            return Ok(Look::Theirs);
        }
    }
    let mut removed = false;
    for (rest, transcripts) in &found {
        for path in rest.iter().chain(transcripts) {
            remove(path).map_err(failed(path))?;
            removed = true;
        }
        for folder in transcripts.iter().filter_map(|t| t.parent()) {
            remove_if_empty(folder);
        }
    }
    // The temporary files are one copy's while a directory may have it.
    if let Some(e) = unread {
        return Err(e);
    }
    for dir in temp::of(temps, id).map_err(|e| TransferError::Io(e.to_string()))? {
        temp::remove(&dir).map_err(failed(&dir))?;
        removed = true;
    }
    Ok(match removed {
        true => Look::Removed,
        false => Look::Nothing,
    })
}

/// Everything of a conversation in a directory, and its transcripts.
fn pieces(home: &ClaudeHome, id: &str) -> io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let transcripts = find_transcripts(home, id)?;
    let mut rest = Vec::new();
    for project in entries(&home.projects_dir())? {
        if project.file_type()?.is_dir() {
            rest.push(project.path().join(id));
        }
    }
    rest.push(home.file_history_dir().join(id));
    rest.push(home.session_env_dir().join(id));
    for e in entries(&home.todos_dir())? {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(id) && name.ends_with(".json") {
            rest.push(e.path());
        }
    }
    let mut there = Vec::new();
    for path in rest {
        // A link in its place is somebody's own.
        if kind_of(&path)?.is_some_and(|k| k.is_dir() || k.is_file()) {
            there.push(path);
        }
    }
    Ok((there, transcripts))
}

/// Whether another program than the one that began a transcript wrote into
/// it: an API server's conversations are written by the Agent SDK's Claude
/// Code alone, a terminal, an editor or a session continued in Mother Claude
/// names itself otherwise. Blocking, a line at a time.
fn went_on(transcript: &Path) -> io::Result<bool> {
    #[derive(serde::Deserialize)]
    struct Line {
        #[serde(default)]
        entrypoint: Option<String>,
    }
    let mut file = io::BufReader::new(std::fs::File::open(transcript)?);
    let (mut line, mut first) = (Vec::new(), None);
    loop {
        line.clear();
        if file.read_until(b'\n', &mut line)? == 0 {
            return Ok(false);
        }
        let by = serde_json::from_slice::<Line>(&line).ok();
        let Some(by) = by.and_then(|l| l.entrypoint) else {
            continue;
        };
        if first.get_or_insert_with(|| by.clone()) != &by {
            return Ok(true);
        }
    }
}

/// Removes a file, or a folder with links in it as links. One that is gone
/// meanwhile is gone.
fn remove(path: &Path) -> io::Result<()> {
    let removed = match kind_of(path)? {
        Some(k) if k.is_dir() => std::fs::remove_dir_all(path),
        Some(_) => std::fs::remove_file(path),
        None => Ok(()),
    };
    match removed {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// A project folder nothing is left in goes too (a `.DS_Store` with it).
fn remove_if_empty(folder: &Path) {
    if left_empty(folder, &HashSet::new()) {
        let _ = std::fs::remove_file(folder.join(".DS_Store"));
        let _ = std::fs::remove_dir(folder);
    }
}
