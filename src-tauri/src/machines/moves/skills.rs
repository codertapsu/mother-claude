//! A session's own skills go along when it moves (docs/SKILLS.md "Moving a
//! session"): the ones Mother Claude keeps for it alone
//! (`claude::skills::live`), not its project's (they travel with the code)
//! nor the account's.
//!
//! They are one more file of the package ([`FILE`]), hashed and sent in parts
//! like the rest, and checked where they land like any new skill. A skill
//! tells Claude what to do and may bring programs: they are packed only for a
//! computer that takes them and gave the source its `dangerous` grant, by
//! somebody with the dangerous right — else they stay where they are, and the
//! preflight says so. What the target had of its own for the session is kept
//! in the move's folder, and an undo puts it back.

use std::path::Path;

use super::wire::{OwnSkill, OwnSkills};
use super::{Check, FileEntry};
use crate::claude::skills::live;
use crate::claude::skills::source::Sent;
use crate::state::AppState;

/// The package's file of them.
pub(super) const FILE: &str = "own-skills.json";
/// Everything that travels this way, at most.
const MAX_BYTES: u64 = 40 * 1024 * 1024;
/// What the target had, in the move's folder.
const KEPT: &str = "own-skills";

/// How many a session has of its own.
pub(super) async fn count(state: &AppState, session: &str) -> usize {
    let (st, id) = (state.clone(), session.to_string());
    tokio::task::spawn_blocking(move || live::names(&st, &id).len())
        .await
        .unwrap_or(0)
}

/// A session's own skills, written into the move's folder `dir`: the file, and
/// what the manifest says of them.
pub(super) async fn pack(
    state: &AppState,
    session: &str,
    dir: &Path,
) -> Result<(FileEntry, OwnSkills), String> {
    let (st, id, out) = (state.clone(), session.to_string(), dir.join(FILE));
    let packed = tokio::task::spawn_blocking(move || {
        let (skills, left) = live::packed(&st, &id, MAX_BYTES);
        let skills: Vec<OwnSkill> = skills
            .into_iter()
            .map(|(name, files)| OwnSkill {
                name,
                files: files.iter().map(Sent::from).collect(),
            })
            .collect();
        let bytes = serde_json::to_vec(&skills).map_err(|e| e.to_string())?;
        crate::persist::write_private(&out, &bytes).map_err(|e| e.to_string())?;
        let file = FileEntry {
            name: FILE.to_string(),
            size: bytes.len() as u64,
            sha256: crate::claude::skills::files::sha(&bytes),
            sent: 0,
        };
        let said = OwnSkills {
            count: skills.len(),
            left,
        };
        Ok((file, said))
    });
    packed.await.map_err(|e| e.to_string())?
}

/// They land for `session` here; what to tell the person about it. Never a
/// reason for the move to fail: the session goes on without them.
pub(super) async fn land(
    state: &AppState,
    session: &str,
    own: &OwnSkills,
    allowed: bool,
    move_dir: &Path,
    from: &str,
) -> Vec<Check> {
    let mut out = Vec::new();
    if !own.left.is_empty() {
        out.push(Check::new(
            "skills_left",
            format!(
                "These skills of its own were too big to travel, and stay on {from}: {}.",
                own.left.join(", ")
            ),
        ));
    }
    if own.count == 0 {
        return out;
    }
    if !allowed {
        out.push(stay(from));
        return out;
    }
    let (st, id, dir) = (state.clone(), session.to_string(), move_dir.to_path_buf());
    let landed = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(dir.join(FILE)).map_err(|e| e.to_string())?;
        let sent: Vec<OwnSkill> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let mut skills = Vec::new();
        for s in &sent {
            let files = s.files.iter().map(Sent::file).collect::<Result<_, _>>()?;
            skills.push((s.name.clone(), files));
        }
        live::unpack(&st, &id, &skills, &dir.join(KEPT)).map_err(|e| e.to_string())
    });
    let landed = landed.await.unwrap_or_else(|e| Err(e.to_string()));
    if let Err(why) = landed {
        out.push(Check::new(
            "skills_left",
            format!("The skills only this session has could not be saved here: {why}"),
        ));
    }
    out
}

/// They do not come along: this computer lacks the source's grant, or the
/// person the right.
pub(super) fn stay(from: &str) -> Check {
    Check::new(
        STAY,
        format!(
            "The skills only this session has stay on {from}: taking them along needs the \
             Dangerous permission."
        ),
    )
}

/// The preflight's word that they do not come along.
pub(super) const STAY: &str = "skills_stay";

/// What [`land`] did, taken back — for the session they landed for (a copy's
/// is another one than the move's). Skills that were added or changed here
/// since stay: what to tell the person.
pub(super) async fn undo(state: &AppState, move_dir: &Path) -> Option<Check> {
    let (st, kept) = (state.clone(), move_dir.join(KEPT));
    let done = tokio::task::spawn_blocking(move || live::put_back(&st, &kept));
    let why = match done.await {
        Ok(Ok(true)) => return None,
        Ok(Ok(false)) => "they were changed here since the move".to_string(),
        Ok(Err(e)) => e.to_string(),
        Err(e) => e.to_string(),
    };
    Some(Check::new(
        "skills_left",
        format!("The skills only this session has here stay as they are: {why}."),
    ))
}
