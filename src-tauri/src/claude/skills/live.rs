//! One session's own skills, and telling running sessions of a change
//! (docs/SKILLS.md "Only this session").
//!
//! They are a plugin folder of Mother Claude's own, one for each session:
//!
//! ```text
//! <app data>/skills/sessions/<session id>/session/.claude-plugin/plugin.json
//! <app data>/skills/sessions/<session id>/session/skills/<name>/SKILL.md
//! ```
//!
//! The session is given it with `--plugin-dir` at every launch
//! ([`launch_dir`], `claude::control`), so its skills are there after each
//! continue, restart and switch of account; a fork takes a copy along
//! ([`carry`]). In the session they are `/session:<name>`.
//!
//! **While it runs** (verified on Claude Code 2.1.358, with control requests
//! alone): the first one is loaded with `reload_plugins` and `add_plugins`,
//! which Claude Code does between turns only; from then on `reload_skills` is
//! enough, at any time. That request also makes a session Mother Claude runs
//! read its project's and its account's skills again ([`reload_where`]): it
//! does not watch those folders, as a terminal's does.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::files::{self, File};
use super::{rows, Place, Row};
use crate::claude::control::Driver;
use crate::claude::{ids, owned, paths};
use crate::server::error::{ApiError, ApiResult};
use crate::state::{AppState, ServerEvent};

/// The plugin a session's own skills are in, and so the name before theirs.
const PACK: &str = "session";
pub(super) const PREFIX: &str = "session:";
/// How long apart a session is asked again while Claude Code calls it busy:
/// soon, for its turn's last moment; then rarely, for what runs behind it.
const SOON: Duration = Duration::from_millis(1200);
const SOON_TRIES: u32 = 5;
const LATER: Duration = Duration::from_secs(20);

/// Why a running session does not have its own skills yet.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wait {
    /// It works, in a turn or behind it: they are loaded once Claude Code
    /// calls itself idle — also when that changes its MCP servers, if the
    /// person asked for it so (`force`).
    Work {
        force: bool,
    },
    /// Loading them would also change its MCP servers: the person decides.
    Held,
    Failed(String),
}

/// The sessions whose own skills still have to be loaded.
#[derive(Debug, Default)]
pub struct Waits {
    waits: Mutex<HashMap<String, Wait>>,
    /// The ones asked again until they have them ([`keep_trying`]).
    trying: Mutex<HashSet<String>>,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Waits {
    fn set(&self, id: &str, wait: Option<Wait>) {
        match wait {
            Some(w) => locked(&self.waits).insert(id.to_string(), w),
            None => locked(&self.waits).remove(id),
        };
    }

    fn get(&self, id: &str) -> Option<Wait> {
        locked(&self.waits).get(id).cloned()
    }

    /// It waits for its work's end: whether with `force`.
    fn for_work(&self, id: &str) -> Option<bool> {
        match self.get(id) {
            Some(Wait::Work { force }) => Some(force),
            _ => None,
        }
    }
}

/// How a session's own skills stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Loading {
    /// The running session has them.
    Loaded,
    /// It gets them once it finished what it is doing.
    AfterTurn,
    /// Loading them would also change its MCP servers.
    Held,
    Failed {
        error: String,
    },
    /// It runs without them.
    NotLoaded,
    /// It does not run in Mother Claude now: it has them once it goes on here.
    WhenContinued,
}

// ─────────────────────────────── the folder ───────────────────────────────

/// Where every session's own skills are kept in Mother Claude's data folder.
pub fn kept_in(data: &Path) -> PathBuf {
    data.join("skills").join("sessions")
}

/// The folder of one session's own skills there.
pub fn skills_of(data: &Path, id: &str) -> Option<PathBuf> {
    let one = ids::is_uuid(id).then(|| kept_in(data).join(id));
    one.map(|d| d.join(PACK).join("skills"))
}

fn all(state: &AppState) -> Option<PathBuf> {
    state.auth.config_dir.as_deref().map(kept_in)
}

/// Everything kept for one session's own skills.
pub fn home_of(state: &AppState, id: &str) -> Option<PathBuf> {
    ids::is_uuid(id).then(|| all(state).map(|d| d.join(id)))?
}

fn pack(state: &AppState, id: &str) -> Option<PathBuf> {
    home_of(state, id).map(|d| d.join(PACK))
}

pub(super) fn folder(state: &AppState, id: &str) -> ApiResult<PathBuf> {
    super::check_session(id)?;
    pack(state, id).map(|d| d.join("skills")).ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "no_data_dir",
            "Mother Claude has no data folder to keep a session's skills in.",
        )
    })
}

/// Make the plugin around a session's skills.
pub(super) fn make_pack(state: &AppState, id: &str) -> std::io::Result<()> {
    let (Some(all), Some(pack)) = (all(state), pack(state, id)) else {
        return Ok(());
    };
    std::fs::create_dir_all(pack.join("skills"))?;
    crate::claude::transfer::private_dir(&all);
    let manifest = json!({
        "name": PACK,
        "version": "1.0.0",
        "description": "This session's own skills, kept by Mother Claude.",
    });
    crate::persist::write_json_private(&pack.join(".claude-plugin").join("plugin.json"), &manifest)
}

/// Whether a session has a skill of its own.
fn has_any(state: &AppState, id: &str) -> bool {
    pack(state, id).is_some_and(|p| {
        let entries = std::fs::read_dir(p.join("skills")).into_iter().flatten();
        let mut skills = entries.flatten().map(|e| e.path().join(files::SKILL_MD));
        skills.any(|s| s.is_file())
    })
}

/// The `--plugin-dir` a session's launch gets, when it has a skill of its
/// own.
pub fn launch_dir(state: &AppState, id: &str) -> Option<String> {
    let dir = pack(state, id).filter(|_| has_any(state, id))?;
    Some(dir.to_string_lossy().into_owned())
}

/// A new process of the session starts, with the skills it has now: nothing
/// waits to be loaded any more. Its `--plugin-dir`, if it gets one.
pub fn starts(state: &AppState, id: &str) -> Option<String> {
    state.skills.waits.set(id, None);
    launch_dir(state, id)
}

/// A fork has the skills its session had: a copy, before it is launched.
/// Whether one was made; one that has its own already (it moved here with
/// them) keeps those.
pub fn carry(state: &AppState, from: &str, to: &str) -> std::io::Result<bool> {
    if from == to || !has_any(state, from) || has_any(state, to) {
        return Ok(false);
    }
    let (Some(old), Some(new)) = (pack(state, from), pack(state, to)) else {
        return Ok(false);
    };
    make_pack(state, to)?;
    for name in names(state, from) {
        let content = files::read(&old.join("skills").join(&name))?;
        files::write_new(&new.join("skills").join(&name), &content.files)?;
    }
    Ok(true)
}

/// The names of a session's own skills.
pub fn names(state: &AppState, id: &str) -> Vec<String> {
    let dir = pack(state, id).map(|p| p.join("skills"));
    let skills = dir.map(|d| rows(&d, PREFIX)).unwrap_or_default();
    skills.into_iter().map(|r| r.name).collect()
}

/// A skill to take along: its name and its files.
pub type Packed = (String, Vec<File>);

/// A session's own skills to take along to another computer, whole, up to
/// `max` bytes in all; and the names of the ones left behind.
pub fn packed(state: &AppState, id: &str, max: u64) -> (Vec<Packed>, Vec<String>) {
    let (mut out, mut left, mut total) = (Vec::new(), Vec::new(), 0);
    let Some(dir) = pack(state, id).map(|p| p.join("skills")) else {
        return (out, left);
    };
    for name in names(state, id) {
        let whole = files::read(&dir.join(&name)).ok();
        let whole = whole.filter(|c| c.over.is_none() && c.links.is_empty());
        let bytes = |c: &files::Content| c.files.iter().map(|f| f.bytes.len() as u64).sum::<u64>();
        match whole.filter(|c| total + bytes(c) <= max) {
            Some(c) => {
                total += bytes(&c);
                out.push((name, c.files));
            }
            None => left.push(name),
        }
    }
    (out, left)
}

/// In a move's folder: what this computer had, and what landed.
const BEFORE: &str = "before";
const LANDED: &str = "landed.json";

/// What [`unpack`] did, for [`put_back`].
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Landed {
    session: String,
    /// The skills that came, by name.
    came: Vec<String>,
    /// The ones they replace are out of the way: what is there by those names
    /// from here on came.
    cleared: bool,
    /// Every skill the session had here after it, with its digest; empty
    /// until it was done.
    skills: Vec<(String, String)>,
}

impl Landed {
    fn save(&self, kept: &Path) -> std::io::Result<()> {
        crate::persist::write_json_private(&kept.join(LANDED), self)
    }
}

/// A session's own skills by name, each with the digest of its files.
fn digests(state: &AppState, id: &str) -> Vec<(String, String)> {
    let dir = pack(state, id)
        .map(|p| p.join("skills"))
        .unwrap_or_default();
    let of = |n: String| {
        let whole = files::read(&dir.join(&n)).unwrap_or_default();
        let rev = files::rev(&whole.files);
        (n, rev)
    };
    names(state, id).into_iter().map(of).collect()
}

/// A session that moved here gets the skills it had there. One this computer
/// has for it with the same name makes room; the others stay — some may never
/// have left ([`packed`]'s too big ones, or all where they were not allowed
/// to go along). What made room goes into `kept`, for [`put_back`].
pub fn unpack(state: &AppState, id: &str, skills: &[Packed], kept: &Path) -> std::io::Result<()> {
    let Some(dir) = pack(state, id).filter(|_| !skills.is_empty()) else {
        return Ok(());
    };
    for (name, content) in skills {
        let one = files::check_path(name).is_ok() && !name.contains('/') && !name.starts_with('.');
        let fine = files::check(content).and(if one { Ok(()) } else { Err("its name".into()) });
        fine.map_err(|why| std::io::Error::other(format!("{name}: {why}")))?;
    }
    std::fs::create_dir_all(kept)?;
    let mut landed = Landed {
        session: id.to_string(),
        came: skills.iter().map(|(n, _)| n.clone()).collect(),
        ..Landed::default()
    };
    // Written first: whatever stops this can be put back.
    landed.save(kept)?;
    let dir = dir.join("skills");
    let done = (|| {
        for name in names(state, id) {
            if skills.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                carry_off_whole(&dir.join(&name), &kept.join(BEFORE).join(&name))?;
            }
        }
        landed.cleared = true;
        landed.save(kept)?;
        make_pack(state, id)?;
        for (name, content) in skills {
            files::write_new(&dir.join(name), content)?;
        }
        landed.skills = digests(state, id);
        landed.save(kept)
    })();
    if done.is_err() {
        restore(state, &landed, kept)?;
    }
    done
}

/// What [`unpack`] did, undone: the skills that came go into `kept`, and the
/// ones that made room come back. `false`: somebody changed the session's
/// skills here since, so nothing was touched.
pub fn put_back(state: &AppState, kept: &Path) -> std::io::Result<bool> {
    let Some(landed) = crate::persist::read_json::<Landed>(&kept.join(LANDED)) else {
        return Ok(true);
    };
    // (One that was cut off knows no digests: it is put back all the same.)
    if !landed.skills.is_empty() && digests(state, &landed.session) != landed.skills {
        return Ok(false);
    }
    restore(state, &landed, kept)?;
    Ok(true)
}

fn restore(state: &AppState, landed: &Landed, kept: &Path) -> std::io::Result<()> {
    let Some(dir) = pack(state, &landed.session).map(|p| p.join("skills")) else {
        return Ok(());
    };
    for name in landed.came.iter().filter(|_| landed.cleared) {
        let at = dir.join(name);
        if at.is_dir() {
            carry_off_whole(&at, &kept.join("after").join(name))?;
        }
    }
    let before = std::fs::read_dir(kept.join(BEFORE)).into_iter().flatten();
    for e in before.flatten() {
        crate::claude::temp::put_back(&e.path(), &dir.join(e.file_name()))?;
    }
    std::fs::remove_file(kept.join(LANDED))
}

fn carry_off_whole(from: &Path, to: &Path) -> std::io::Result<()> {
    match crate::claude::temp::carry_off(from, to)? {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// What [`carry`] made for a fork that did not start.
pub fn drop_copy(state: &AppState, id: &str) {
    if let Some(dir) = home_of(state, id).filter(|d| d.is_dir()) {
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            tracing::warn!(error = %e, "a fork's copy of its session's skills stays");
        }
    }
}

/// The sessions with a skill of their own.
pub(super) fn sessions(state: &AppState) -> Vec<String> {
    let mut out: Vec<String> = all(state)
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|id| ids::is_uuid(id) && has_any(state, id))
        .collect();
    out.sort();
    out
}

/// A session's own skills, each with whether the running session has it.
pub(super) fn rows_of(state: &AppState, id: &str) -> Vec<Row> {
    let Some(dir) = pack(state, id) else {
        return Vec::new();
    };
    let live = state.control.state(id);
    let mut out = rows(&dir.join("skills"), PREFIX);
    for row in &mut out {
        row.loaded = live.as_ref().map(|l| {
            // Claude Code lists what a person can call.
            let listed = l.commands.iter().any(|c| c.name == row.command);
            l.skills_pack && (listed || !row.by_hand || l.commands.is_empty())
        });
    }
    out
}

// ─────────────────────────────── the session ───────────────────────────────

/// Whether a session can have skills of its own: one Mother Claude runs, or
/// one that ended and can go on here. `Err`: why not.
pub async fn may_have(state: &AppState, id: &str) -> ApiResult<()> {
    super::check_session(id)?;
    crate::chatgpt::claude_only(state, id, "Having skills of its own")?;
    if state.bridge.thread(id).await.is_some() || owned::is_an_api_clients(state, id).await {
        return Err(ApiError::conflict(
            "not_supported",
            "This conversation belongs to a client of the HTTP API, which decides what it runs \
             with.",
        ));
    }
    crate::machines::lease::require_here(state, id)?;
    if let Some(live) = state.control.state(id) {
        return match live.driver {
            Driver::Stream => Ok(()),
            Driver::Sidecar => Err(ApiError::conflict(
                "not_supported",
                "This session runs through the Agent SDK, which has no skills of its own.",
            )),
        };
    }
    if state.find_session(id).await.is_none() {
        return Err(ApiError::no_such_session(id));
    }
    if owned::live_elsewhere(state, id).await {
        return Err(ApiError::conflict(
            "session_elsewhere",
            "This session runs outside Mother Claude, where nothing can be added to it alone. \
             Add the skill to its project, or continue the session here first.",
        ));
    }
    Ok(())
}

fn is_busy(e: &ApiError) -> bool {
    e.message.contains("busy")
}

/// Bring a running session's own skills in line with its folder — now, or
/// once it finished what it is doing. One that does not run gets them at its
/// next launch.
pub async fn load(state: &AppState, id: &str, force: bool) {
    try_load(state, id, force).await;
    keep_trying(state, id);
}

async fn try_load(state: &AppState, id: &str, force: bool) {
    let waits = &state.skills.waits;
    // (Another change meanwhile takes nothing back of what was asked for.)
    let force = force || waits.for_work(id) == Some(true);
    let live = state.control.state(id);
    let Some(live) = live.filter(|l| l.driver == Driver::Stream) else {
        return waits.set(id, None);
    };
    let done = if live.skills_pack {
        owned::reload_skills(state, id).await.map(|()| false)
    } else {
        let Some(dir) = launch_dir(state, id) else {
            return waits.set(id, None);
        };
        if state.control.is_idle(id) != Some(true) {
            return waits.set(id, Some(Wait::Work { force }));
        }
        owned::reload_plugins(state, id, force, Some(dir.as_ref()))
            .await
            .map(|v| v["held"] == true)
    };
    let wait = match done {
        Ok(true) => Some(Wait::Held),
        Ok(false) => {
            state.control.update(id, |l| l.skills_pack = true);
            None
        }
        Err(e) if is_busy(&e) => Some(Wait::Work { force }),
        Err(e) => {
            tracing::warn!(session = id, error = %e.message, "a session's own skills were not loaded");
            Some(Wait::Failed(e.message))
        }
    };
    waits.set(id, wait);
}

/// A session between turns whose skills wait is asked again until it has
/// them: Claude Code calls itself busy for a moment after a turn, and as long
/// as an agent or a workflow runs behind it. Called as each turn ends.
pub fn keep_trying(state: &AppState, id: &str) {
    let waits = &state.skills.waits;
    let ready = |st: &AppState, id: &str| {
        let force = st.skills.waits.for_work(id);
        force.filter(|_| st.control.is_idle(id) == Some(true))
    };
    if ready(state, id).is_none() || !locked(&waits.trying).insert(id.to_string()) {
        return;
    }
    let (st, id) = (state.clone(), id.to_string());
    tokio::spawn(async move {
        let mut tries = 0;
        while let Some(force) = ready(&st, &id) {
            try_load(&st, &id, force).await;
            tries += 1;
            if st.skills.waits.for_work(&id).is_some() {
                let pause = if tries < SOON_TRIES { SOON } else { LATER };
                tokio::time::sleep(pause).await;
            }
        }
        locked(&st.skills.waits.trying).remove(&id);
        st.broadcast(ServerEvent::Skills);
        // Its turn may have ended just now.
        keep_trying(&st, &id);
    });
}

/// How a session's own skills stand; `None` when it has none.
pub(super) fn loading(state: &AppState, id: &str) -> Option<Loading> {
    if !has_any(state, id) {
        return None;
    }
    let live = state.control.state(id);
    let Some(live) = live.filter(|l| l.driver == Driver::Stream) else {
        return Some(Loading::WhenContinued);
    };
    Some(match state.skills.waits.get(id) {
        Some(Wait::Work { .. }) => Loading::AfterTurn,
        Some(Wait::Held) => Loading::Held,
        Some(Wait::Failed(error)) => Loading::Failed { error },
        None if live.skills_pack => Loading::Loaded,
        None => Loading::NotLoaded,
    })
}

/// The sessions Mother Claude runs that read their skills from `place` read
/// them again. In the background: nobody waits for them.
pub(super) fn reload_where(state: &AppState, place: &Place) {
    let (st, place) = (state.clone(), place.clone());
    tokio::spawn(async move {
        let sessions = st.control.accounts();
        let (inner, at) = (st.clone(), place);
        let concerned = tokio::task::spawn_blocking(move || {
            let Ok(folder) = super::folder_of(&inner, &at) else {
                return Vec::new();
            };
            let reads = |(id, account): &(String, String)| match &at {
                Place::Session { session } => id == session,
                Place::Everywhere { .. } => {
                    let home = inner.accounts.home(account);
                    home.is_some_and(|h| paths::same_dir(&h.base().join("skills"), &folder))
                }
                Place::Project { .. } => {
                    let cwd = inner.control.state(id).map(|l| PathBuf::from(l.cwd));
                    cwd.is_some_and(|c| {
                        let own = super::skills_in(&super::project_of(&inner, &c));
                        paths::same_dir(&own, &folder)
                    })
                }
            };
            let ids = sessions.into_iter().filter(|s| reads(s)).map(|(id, _)| id);
            ids.collect()
        })
        .await
        .unwrap_or_default();
        for id in concerned {
            if let Err(e) = owned::reload_skills(&st, &id).await {
                tracing::debug!(session = %id, error = %e.message, "reload_skills");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::skills::files::SKILL_MD;
    use crate::claude::ClaudeHome;
    use crate::server::auth::Auth;
    use crate::state::{Inner, ServerConfig};

    const ONE: &str = "e2b6972f-7126-4f6e-a490-5ce75cb6a9f9";
    const TWO: &str = "0a1b2c3d-7126-4f6e-a490-5ce75cb6a9f9";

    fn app(dir: &std::path::Path) -> AppState {
        let auth = Auth {
            config_dir: Some(dir.join("data")),
            ..Auth::ephemeral()
        };
        let config = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        };
        Inner::new(ClaudeHome::with_base(dir.join("claude")), config, auth)
    }

    fn give(state: &AppState, id: &str, name: &str) {
        make_pack(state, id).unwrap();
        let file = File {
            path: SKILL_MD.into(),
            bytes: format!("---\nname: {name}\ndescription: x\n---\nx\n").into_bytes(),
            exec: false,
        };
        files::write_new(&folder(state, id).unwrap().join(name), &[file]).unwrap();
    }

    #[tokio::test]
    async fn a_session_is_launched_with_its_skills_only_when_it_has_some() {
        let tmp = tempfile::tempdir().unwrap();
        let st = app(tmp.path());
        assert_eq!(launch_dir(&st, ONE), None);
        assert_eq!(loading(&st, ONE), None);
        make_pack(&st, ONE).unwrap();
        assert_eq!(launch_dir(&st, ONE), None, "an empty one is not given");
        give(&st, ONE, "pdf");
        let dir = PathBuf::from(launch_dir(&st, ONE).unwrap());
        assert!(dir.ends_with(format!("skills/sessions/{ONE}/session")));
        assert!(dir.join(".claude-plugin/plugin.json").is_file());
        assert_eq!(sessions(&st), [ONE]);
        let rows = rows_of(&st, ONE);
        assert_eq!(rows[0].command, "/session:pdf");
        assert_eq!(rows[0].loaded, None, "it does not run");
        assert_eq!(loading(&st, ONE), Some(Loading::WhenContinued));
        // Never built from what is no session's id.
        assert!(folder(&st, "../../x").is_err());
        assert_eq!(launch_dir(&st, "../x"), None);
    }

    #[tokio::test]
    async fn a_fork_takes_a_copy_of_its_sessions_skills() {
        let tmp = tempfile::tempdir().unwrap();
        let st = app(tmp.path());
        assert!(!carry(&st, ONE, TWO).unwrap(), "nothing to take along");
        assert!(!home_of(&st, TWO).unwrap().exists());
        give(&st, ONE, "pdf");
        assert!(carry(&st, ONE, TWO).unwrap());
        assert!(!carry(&st, ONE, TWO).unwrap(), "it has its own by now");
        assert_eq!(sessions(&st), [TWO, ONE]);
        assert_eq!(rows_of(&st, TWO)[0].name, "pdf");
        // One that did not start leaves nothing, and its session keeps its own.
        drop_copy(&st, TWO);
        assert_eq!(sessions(&st), [ONE]);
    }

    #[tokio::test]
    async fn a_moved_session_has_what_it_had_there_until_the_move_is_undone() {
        let tmp = tempfile::tempdir().unwrap();
        let (here, there) = (app(&tmp.path().join("a")), app(&tmp.path().join("b")));
        give(&here, ONE, "pdf");
        give(&here, ONE, "notes");
        let (all, left) = packed(&here, ONE, 1 << 20);
        assert_eq!((all.len(), left.len()), (2, 0));
        let (some, left) = packed(&here, ONE, 60);
        assert_eq!((some.len(), left), (1, vec!["pdf".to_string()]));

        // It was there before, with another one and one of the same name.
        give(&there, ONE, "old");
        give(&there, ONE, "pdf");
        let at = |name: &str| folder(&there, ONE).unwrap().join(name).join(SKILL_MD);
        std::fs::write(at("pdf"), "mine").unwrap();
        let kept = tmp.path().join("move/own-skills");
        unpack(&there, ONE, &all, &kept).unwrap();
        assert_eq!(names(&there, ONE), ["notes", "old", "pdf"]);
        assert_ne!(std::fs::read_to_string(at("pdf")).unwrap(), "mine");
        assert!(launch_dir(&there, ONE).is_some());
        assert!(put_back(&there, &kept).unwrap());
        assert_eq!(names(&there, ONE), ["old", "pdf"]);
        assert_eq!(std::fs::read_to_string(at("pdf")).unwrap(), "mine");
        // Once only.
        assert!(put_back(&there, &kept).unwrap());
        assert_eq!(names(&there, ONE), ["old", "pdf"]);

        // One that comes back without any leaves what is here: they may never
        // have left.
        unpack(&there, ONE, &[], &tmp.path().join("none")).unwrap();
        assert_eq!(names(&there, ONE), ["old", "pdf"]);

        // What was added here since is somebody's work: it stays.
        let kept = tmp.path().join("again");
        unpack(&there, ONE, &all, &kept).unwrap();
        give(&there, ONE, "new");
        assert!(!put_back(&there, &kept).unwrap());
        assert_eq!(names(&there, ONE), ["new", "notes", "old", "pdf"]);
        std::fs::remove_dir_all(at("new").parent().unwrap()).unwrap();
        assert!(put_back(&there, &kept).unwrap());
        assert_eq!(names(&there, ONE), ["old", "pdf"]);

        // What another computer sent is checked before anything changes.
        let mut bad = all.clone();
        bad[0].0 = "../out".into();
        assert!(unpack(&there, ONE, &bad, &tmp.path().join("bad")).is_err());
        assert_eq!(names(&there, ONE), ["old", "pdf"]);
    }

    /// Mother Claude ended before the ones that make room were out of the
    /// way: nothing that is there came.
    #[tokio::test]
    async fn a_landing_that_was_cut_off_takes_nothing_away() {
        let tmp = tempfile::tempdir().unwrap();
        let st = app(tmp.path());
        give(&st, ONE, "pdf");
        let kept = tmp.path().join("move");
        std::fs::create_dir_all(&kept).unwrap();
        let landed = Landed {
            session: ONE.into(),
            came: vec!["pdf".into()],
            ..Landed::default()
        };
        landed.save(&kept).unwrap();
        assert!(put_back(&st, &kept).unwrap());
        assert_eq!(names(&st, ONE), ["pdf"]);
    }

    #[test]
    fn how_they_stand_is_told_in_plain_words() {
        assert_eq!(json!(Loading::AfterTurn), json!({ "state": "afterTurn" }));
        let failed = Loading::Failed { error: "x".into() };
        assert_eq!(json!(failed), json!({ "state": "failed", "error": "x" }));
    }
}
