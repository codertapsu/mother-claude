//! A session's own skills go along when it moves (docs/SKILLS.md "Moving a
//! session"): the ones Mother Claude keeps for it alone
//! (`claude::skills::live`), not its project's (they travel with the code)
//! nor the account's.
//!
//! They come in the manifest ([`super::wire::OwnSkills`]), whole and checked
//! like any new skill. A skill tells Claude what to do and may bring programs:
//! they land only with the source's `dangerous` grant here and the dangerous
//! right of whoever moves it, else they stay where they are and the move says
//! so. What the target had of its own for the session is kept in the move's
//! folder, and an undo puts it back.

use std::path::{Path, PathBuf};

use super::wire::{OwnSkill, OwnSkills};
use super::Check;
use crate::claude::skills::live;
use crate::claude::skills::source::Sent;
use crate::state::AppState;

/// Everything that travels this way, at most.
const MAX_BYTES: u64 = 12 * 1024 * 1024;
/// What the target had, in the move's folder.
const KEPT: &str = "own-skills";

/// How many a session has of its own.
pub(super) async fn count(state: &AppState, session: &str) -> usize {
    let (st, id) = (state.clone(), session.to_string());
    tokio::task::spawn_blocking(move || live::names(&st, &id).len())
        .await
        .unwrap_or(0)
}

/// A session's own skills, to be sent.
pub(super) async fn pack(state: &AppState, session: &str) -> OwnSkills {
    let (st, id) = (state.clone(), session.to_string());
    let packed = tokio::task::spawn_blocking(move || live::packed(&st, &id, MAX_BYTES));
    let (skills, left) = packed.await.unwrap_or_default();
    OwnSkills {
        skills: skills
            .into_iter()
            .map(|(name, files)| OwnSkill {
                name,
                files: files.iter().map(Sent::from).collect(),
            })
            .collect(),
        left,
    }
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
    if !own.skills.is_empty() && !allowed {
        out.push(stay(from));
        return out;
    }
    let (st, id, kept) = (state.clone(), session.to_string(), move_dir.join(KEPT));
    let own = own.clone();
    let landed = tokio::task::spawn_blocking(move || {
        let mut skills = Vec::new();
        for s in &own.skills {
            let files = s.files.iter().map(Sent::file).collect::<Result<_, _>>()?;
            skills.push((s.name.clone(), files));
        }
        live::unpack(&st, &id, &skills, &kept).map_err(|e| e.to_string())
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
        "skills_stay",
        format!(
            "The skills only this session has stay on {from}: taking them along needs the \
             Dangerous permission."
        ),
    )
}

/// What [`land`] did, taken back.
pub(super) async fn undo(state: &AppState, session: &str, move_dir: &Path) {
    let (st, id): (AppState, String) = (state.clone(), session.to_string());
    let kept: PathBuf = move_dir.join(KEPT);
    let done = tokio::task::spawn_blocking(move || live::put_back(&st, &id, &kept));
    if let Ok(Err(e)) = done.await {
        tracing::warn!(session, error = %e, "a session's own skills could not be put back");
    }
}
