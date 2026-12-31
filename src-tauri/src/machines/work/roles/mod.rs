//! A team role that runs on another computer (docs/PLAN-MACHINES.md §5.11,
//! Phase 4 decision 9; docs/TEAMS.md "A role on another computer").
//!
//! A template role may carry `machine` — a paired computer's name or id, or
//! `os:windows` / `os:macos` / `os:linux` (the first online paired computer
//! of that OS that lets this one run), or what any computer must be and have
//! (`any`, `has:docker`: `machines::choice`). The **lead's computer** keeps the
//! team, its board and its launcher; its launcher starts such a role *there*
//! through the peer link ([`lead`]); the **computer that runs it** admits it
//! with its own `capacity::admit` and starts it as an owned session in a
//! worktree of its own at the lead's code ([`host`]).
//!
//! **In place** ([`InPlace`], the capability [`IN_PLACE`]). A role whose
//! folder is one the team names *on* a paired computer runs there in that
//! folder itself, as a session started there would: nothing is copied, its
//! work stays there (in its own worktree, Claude Code's `-w <role>`, when
//! the role uses one), and neither its stop nor its removal touches the
//! folder or the worktree. It edits a real folder of that computer, so it
//! needs that computer's `control` grant besides `run` (saved grants are
//! normalized — running needs driving, `Grants::normalized` — so whoever
//! has `run` has it; the computer that runs the role checks both all the
//! same), and the folder must be one Claude Code was trusted in there. That
//! computer keeps such a role's record apart ([`RECORD_IN_PLACE`]), where a
//! Mother Claude from before this mode never reads it.
//!
//! **The binding.** The lead mints one per role and computer when it first
//! starts the role there: an opaque id (`rb_…`) and a secret. The computer
//! that runs the role keeps both in its record of it; the lead keeps the id
//! and the secret's SHA-256 in the team's role slot. A board call the role
//! session makes there reaches the lead's board only with that id, that
//! secret, from that computer, for that team and role and the role's
//! current session ([`check_binding`]); anything else is refused as if the
//! binding did not exist.
//!
//! **Who agrees.** The computer that runs it must have given the lead's its
//! `run` grant (every route of [`host`] checks it, with Machines on there),
//! and its `control` grant for a role that works in place;
//! a role that runs without permission prompts also needs its `dangerous`
//! grant and the right of whoever started the team (`X-MC-Acting`). The
//! board calls come the other way and need Machines on at the lead's and a
//! valid binding — the lead minted it for that computer itself.
//!
//! **What comes back.** When the role finishes a task (`task_done`), the
//! computer that runs it snapshots the worktree (its commits and what it
//! left in the working tree) and the lead fetches it into the project as
//! `refs/heads/mother-claude/<computer>/<team>/<role>-<task>` — the task
//! code's branch rules: never checked out, never merged, moved only forward —
//! and the board's task records it
//! ([`crate::orchestration::board::RemoteWork`]). One branch for each task:
//! once the lead has it, the role's worktree may start the next one on newer
//! code, whatever becomes of this one.
//! A role that works in place brings nothing back: the task records where
//! its work is there (the branch and its commit, as that computer read
//! them).
//!
//! **Team messages** (docs/TEAMS.md "Team messages"). A computer that lists
//! [`MESSAGES`] carries them for the roles it runs: what somebody wrote to
//! such a role comes from the lead's computer with its sender's right to
//! write to a session that runs without permission prompts (`X-MC-Acting`,
//! which this computer's `dangerous` grant must back), and is held while the
//! session is paused; the role's own `team_send` goes to the lead's computer
//! as its board calls do, with the binding. The thread itself stays on the
//! lead's computer.
//!
//! **ChatGPT's roles** ([`CHATGPT`], docs/TEAMS.md "Who runs a role"). A
//! role ChatGPT runs works on a computer that has it, with that computer's
//! ChatGPT and plan, which takes its `control` grant as any conversation
//! started there does. ChatGPT names its conversations itself: such a start
//! only opens one, told what the role is ([`host::start`]), the lead claims
//! the task for it, and the first message follows as any message to the
//! role does.
//!
//! **Records.** Both computers audit starts, stops, removals and results
//! (the team, the role, the computer — never a task's text); the computer
//! that runs a role keeps its record in `<app data>/machines/work/roles/
//! <binding>/role.json` (0600), next to its worktree; every change is a
//! `{t:"machines", what:"roles"}` frame there and a team frame at the lead's.
//! The lead's computer keeps the roles it removed while their computer could
//! not be told ([`removals`], `roles/removals.json`), and asks again.

pub mod host;
pub mod lead;
pub mod removals;
pub mod routes;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::target::FileSpec;
use crate::claude::model::{Assistant, WentOn};
use crate::machines::choice::{self, Needs};
use crate::machines::code::TaskTip;
use crate::machines::grants::Grant;
use crate::orchestration::capacity::RunningWorker;
use crate::orchestration::guard::Rule;
use crate::orchestration::runner;
use crate::orchestration::sources::Source;
use crate::server::devices::audit::AuditEntry;
use crate::state::AppState;

/// The capability a computer lists when it runs team roles for others.
pub const CAPABILITY: &str = "teamRoles";
/// The capability a computer lists when the roles it runs write and take
/// team messages (`team_send`, the team's thread): it checks each message's
/// sender against what the role's session runs in *now*, and its roles'
/// `team_send` calls reach the lead's board.
pub const MESSAGES: &str = "teamMessages";
/// The capability a computer lists when it runs a team role *in place*: in
/// a folder of its own the team names ([`InPlace`]), never a copy of the
/// lead's code. The lead's computer asks only a computer that lists it (an
/// older one would run the role on a copy of the lead's project instead).
pub const IN_PLACE: &str = "teamRolesInPlace";
/// The capability a computer lists when the team tools it serves its roles
/// take the board's newer arguments: a blocked task's need, a finished
/// task's concerns and evidence. A role there is told of them in its
/// charter; on a computer without it the role reports as before (its tools
/// there would not take them).
pub const BOARD2: &str = "teamBoard2";
/// The capability a computer lists when the team tools it serves its roles
/// review: `task_diff`, `task_review` and `team_playbook`. A role there is
/// told of them in its charter and is handed review tasks; on a computer
/// without it a review task for the role waits for that computer's update.
pub const REVIEW: &str = "teamReview";
/// The capability a computer lists when the team tools it serves its roles
/// take a finished task's answers to its acceptance criteria (`task_done`
/// `acceptance`). A role there is told of them in its charter, and its
/// `done` then needs every criterion passed; on a computer without it the
/// role finishes as before (its tools there would not take them).
pub const BOARD3: &str = "teamBoard3";
/// The capability a computer lists when it hands its lead's computer such a
/// file whatever its size, in parts, to be played or saved there
/// (`GET /peer/teams/roles/{binding}/deliverable/bytes`).
pub const DELIVERABLE_BYTES: &str = "teamDeliverableBytes";
/// The capability a computer lists when the team tools it serves its roles
/// set a task aside until a time (`task_update` `later`). A role there is
/// told so in its charter; on a computer without it the role says what it
/// waits for, as before.
pub const LATER: &str = "teamLater";
/// The capability a computer lists when its boards keep what is written on
/// them whole, or refuse it. A board of one without it cuts a text past its
/// limits and says nothing: a role here asks there with no longer one.
pub const WHOLE_TEXTS: &str = "teamWholeTexts";
/// The capability a computer lists when it checks, for its lead's board,
/// the files a task of a role that works in place there names to deliver
/// (`POST /peer/teams/roles/{binding}/deliverables`). Without it such a
/// task's files read as not checked, and never refuse its `done`.
pub const DELIVERABLES: &str = "teamDeliverables";
/// The capability a computer lists when it sets a role's worktree there to
/// the team's newest code for each task, also while the role's session runs
/// (`POST /peer/teams/roles/{binding}/code`), and gives back work of a task
/// that was taken from the role. On a computer without it a role gets new
/// code only as its session starts.
pub const FRESH_CODE: &str = "teamFreshCode";
/// The capability a computer lists when it holds a role it runs to what the
/// role's team owns ([`RoleSpec::owns`]) besides the role's own paths. A
/// computer without it runs no role that has both.
pub const OWNS: &str = "teamOwns";
/// The capability a computer lists when it runs roles of ChatGPT's for
/// others, with its own ChatGPT ([`RoleSpec::assistant`]). Asked only of one
/// that lists it, never of one that has said nothing yet: an older one would
/// start Claude Code for such a role.
pub const CHATGPT: &str = "teamChatGpt";
/// The folder under `machines/work/` holding the roles' folders.
pub const DIR: &str = "roles";
/// A role's record in its folder (on the computer that runs it).
pub const RECORD: &str = "role.json";
/// The record of a role that works in place, under a name of its own on
/// purpose. A Mother Claude from before such roles reads only [`RECORD`],
/// and takes the `folder` a record names for a worktree it made: reset
/// when the lead's code comes, deleted when the role is removed. Here that
/// folder is a real one of this computer, so a build that would do that
/// must never read the record (after a downgrade the role is simply not
/// known, and its folder stays as it is).
pub const RECORD_IN_PLACE: &str = "role-in-place.json";
/// What arrives (the lead's code there; a result at the lead's). Its
/// leading dot keeps it apart from the worktree, whose name never starts
/// with one (`code::safe_name`).
pub const IN_DIR: &str = ".in";
/// What leaves (the lead's code, at the lead's).
pub const OUT_DIR: &str = ".out";
/// The results made, one per number (on the computer that runs it).
pub const RESULTS_DIR: &str = ".results";
/// The team's role definitions (`--agents`), on the computer that runs it.
pub const AGENTS_FILE: &str = ".agents.json";
/// The largest set of them a computer takes from another one.
pub const MAX_AGENTS_BYTES: usize = 256 * 1024;
/// The OSes `os:` may name.
pub const OSES: [&str; 3] = ["windows", "macos", "linux"];

// ─── ids and the binding ───────────────────────────────────────────────────────

/// `rb_` and 16 lowercase hex characters.
pub fn is_binding_id(s: &str) -> bool {
    s.strip_prefix("rb_")
        .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A new binding: its id and its secret (64 hex characters).
pub fn new_binding() -> (String, String) {
    let id = format!("rb_{}", hex(&crate::server::auth::random_bytes(8)));
    (id, hex(&crate::server::auth::random_bytes(32)))
}

/// A secret as the lead keeps it.
pub fn secret_sha256(secret: &str) -> String {
    crate::claude::secrets::sha256_hex(secret.as_bytes())
}

/// What the lead keeps of a binding, and the role's session now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingKey<'a> {
    pub binding: &'a str,
    /// The computer it was minted for.
    pub machine: &'a str,
    pub team: &'a str,
    pub role: &'a str,
    pub secret_sha256: &'a str,
    /// The role's session (the one it started there).
    pub session: Option<&'a str>,
}

/// What a board call says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindingClaim<'a> {
    /// The computer the call came from (the transport's key, never the body).
    pub from: &'a str,
    pub binding: &'a str,
    pub secret: &'a str,
    pub team: &'a str,
    pub role: &'a str,
    pub session: &'a str,
}

/// Why a board call's binding was refused (logged; the caller only hears
/// that it was).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingRefusal {
    Binding,
    Computer,
    Team,
    Role,
    Secret,
    Session,
}

/// Whether a board call may act as the role `key` names: the same binding,
/// from the computer it was minted for, for its team and role, with its
/// secret and the role's current session.
pub fn check_binding(key: &BindingKey, claim: &BindingClaim) -> Result<(), BindingRefusal> {
    if !is_binding_id(claim.binding) || claim.binding != key.binding {
        return Err(BindingRefusal::Binding);
    }
    if claim.from != key.machine {
        return Err(BindingRefusal::Computer);
    }
    if claim.team != key.team {
        return Err(BindingRefusal::Team);
    }
    if claim.role != key.role {
        return Err(BindingRefusal::Role);
    }
    let sha = secret_sha256(claim.secret);
    if claim.secret.len() != 64 || !same_text(&sha, key.secret_sha256) {
        return Err(BindingRefusal::Secret);
    }
    if key.session != Some(claim.session) {
        return Err(BindingRefusal::Session);
    }
    Ok(())
}

/// Equal strings, compared without stopping at the first difference.
fn same_text(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

// ─── which computer a role's `machine` names ───────────────────────────────────

/// A role's `machine`, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineSpec {
    /// `os:<os>`: the first online paired computer of that OS that lets
    /// this one run.
    Os(String),
    /// A paired computer's name (or alias) or id.
    Named(String),
    /// Any of the user's computers that is and has that, this one too
    /// (`any`, `has:docker`): which one is chosen as the role starts.
    Open(Needs),
}

/// `None` for an empty one (the role runs on the team's computer).
pub fn parse_spec(s: &str) -> Option<MachineSpec> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let one = |os: &&str| os.split_whitespace().count() < 2;
    Some(match s.strip_prefix("os:").filter(one) {
        Some(os) => MachineSpec::Os(os.trim().to_ascii_lowercase()),
        None => match Needs::read(s) {
            Some(needs) => MachineSpec::Open(needs),
            None => MachineSpec::Named(s.to_string()),
        },
    })
}

/// A paired computer as resolving a role's `machine` sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    /// Its own name and the name it shows here (an alias).
    pub name: String,
    pub display: String,
    pub os: String,
    pub online: bool,
    /// It gave this computer `run` on the path in use.
    pub may_run: bool,
}

/// Why no computer was picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// No paired computer has that name or id.
    Unknown,
    /// No paired computer runs that OS.
    NoneOfOs(String),
    /// Some do, but none is online with `run` for this computer.
    NoneReady(String, Vec<String>),
    /// None was chosen yet for a role that any computer may run.
    NotChosen,
}

/// The paired computer a role's `machine` names. A name or id picks that
/// computer, whatever its state (the caller says why it can't start now);
/// `os:` picks `prefer` (the computer the role ran on before) when it is of
/// that OS — a role stays where its worktree is — else the first online
/// computer of that OS that lets this one run. For a role any computer may
/// run it is the one it was given (`prefer`).
pub fn pick<'a>(
    spec: &MachineSpec,
    candidates: &'a [Candidate],
    prefer: Option<&str>,
) -> Result<&'a Candidate, Unresolved> {
    match spec {
        MachineSpec::Named(n) => candidates
            .iter()
            .find(|c| c.id == *n)
            .or_else(|| {
                candidates
                    .iter()
                    .find(|c| c.display.eq_ignore_ascii_case(n) || c.name.eq_ignore_ascii_case(n))
            })
            .ok_or(Unresolved::Unknown),
        MachineSpec::Os(os) => {
            let of_os: Vec<&Candidate> = candidates.iter().filter(|c| c.os == *os).collect();
            if of_os.is_empty() {
                return Err(Unresolved::NoneOfOs(os.clone()));
            }
            if let Some(p) = prefer.and_then(|p| of_os.iter().find(|c| c.id == p)) {
                return Ok(p);
            }
            of_os
                .iter()
                .find(|c| c.online && c.may_run)
                .copied()
                .ok_or_else(|| {
                    Unresolved::NoneReady(
                        os.clone(),
                        of_os.iter().map(|c| c.display.clone()).collect(),
                    )
                })
        }
        MachineSpec::Open(_) => prefer
            .and_then(|p| candidates.iter().find(|c| c.id == p))
            .ok_or(Unresolved::NotChosen),
    }
}

/// An OS as a sentence names it.
pub fn os_label(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

/// [`Unresolved`] in the user's words, for `spec` as the role names it.
pub fn unresolved_text(spec: &str, u: &Unresolved) -> String {
    match u {
        Unresolved::Unknown => format!(
            "No paired computer is called {:?}: pair it in Computers, or change the \
             role's computer.",
            spec.trim()
        ),
        Unresolved::NoneOfOs(os) => format!(
            "No paired computer runs {}: pair one in Computers, or change the role's \
             computer.",
            os_label(os)
        ),
        Unresolved::NoneReady(os, names) => {
            format!(
            "No {} computer can run the role now ({} {}): it must be online and have given this \
             computer the Run permission.",
            os_label(os),
            names.join(", "),
            if names.len() == 1 { "is not ready" } else { "are not ready" }
        )
        }
        Unresolved::NotChosen => {
            "Mother Claude chooses its computer as it starts, and has chosen none yet.".into()
        }
    }
}

/// Whether `spec` (a role's `machine`) names the paired computer `machine`:
/// its name or id, `os:` of the OS it runs, or what it is and has, as far
/// as it said. A role whose folder is on a computer runs there, so its
/// `machine` may only say the same.
pub fn spec_names(state: &AppState, spec: &str, machine: &str) -> bool {
    let Some(parsed) = parse_spec(spec) else {
        return true;
    };
    if let MachineSpec::Open(needs) = &parsed {
        let os = state
            .machines
            .store_read(|f| f.peer(machine).map(|p| p.os.clone()));
        let said = state.machines.resources.peers.last(machine);
        let said = said.as_ref().map(|h| &*h.what);
        return os.is_some_and(|os| said.is_none() || needs.lacks(&os, said).is_none());
    }
    let all: Vec<Candidate> = candidates(state)
        .into_iter()
        .map(|c| Candidate {
            online: true,
            may_run: true,
            ..c
        })
        .collect();
    pick(&parsed, &all, Some(machine)).is_ok_and(|c| c.id == machine)
}

/// The paired computers, as [`pick`] reads them.
pub fn candidates(state: &AppState) -> Vec<Candidate> {
    let peers = state.machines.store_read(|f| f.peers.clone());
    peers
        .iter()
        .map(|p| {
            let link = state.machines.link(&p.id);
            let lan = link.path == Some(crate::machines::transport::PathKind::Lan);
            Candidate {
                id: p.id.clone(),
                name: p.name.clone(),
                display: p.display_name().to_string(),
                os: p.os.clone(),
                online: link.online,
                may_run: p
                    .their_grants
                    .is_none_or(|g| g.allows(crate::machines::grants::Grant::Run, lan)),
            }
        })
        .collect()
}

/// Whether the paired computer `machine` carries team messages: it lists
/// [`MESSAGES`] (one that has said nothing yet does not).
pub fn carries_messages(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        f.peer(machine)
            .is_some_and(|p| p.capabilities.iter().any(|c| c == MESSAGES))
    })
}

/// Whether the paired computer `machine` sets a task aside until a time: it
/// lists [`LATER`]. Never assumed.
pub fn sets_aside(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        let peer = f.peer(machine);
        peer.is_some_and(|p| p.capabilities.iter().any(|c| c == LATER))
    })
}

/// Whether the boards of the paired computer `machine` keep a text whole or
/// refuse it: it lists [`WHOLE_TEXTS`]. Never assumed.
pub fn keeps_whole(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        let peer = f.peer(machine);
        peer.is_some_and(|p| p.capabilities.iter().any(|c| c == WHOLE_TEXTS))
    })
}

/// Whether the paired computer `machine` sets a role's worktree there to the
/// code of each task, also while its session runs: it lists
/// [`FRESH_CODE`]. Never assumed.
pub fn sets_fresh_code(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        f.peer(machine)
            .is_some_and(|p| p.capabilities.iter().any(|c| c == FRESH_CODE))
    })
}

/// What a team is told when the computer one of its folders is on does not
/// run team roles in place yet.
pub fn in_place_update(name: &str) -> String {
    format!(
        "Update Mother Claude on {name}: it does not run a team's role in a folder of its own yet."
    )
}

/// Whether the paired computer `machine` runs team roles in place: its
/// hello listed [`IN_PLACE`]. Never assumed (a computer that said nothing
/// does not): an older Mother Claude would run the role on a copy of the
/// lead's code instead.
pub fn carries_in_place(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        f.peer(machine)
            .is_some_and(|p| p.capabilities.iter().any(|c| c == IN_PLACE))
    })
}

/// What a review waits with when the computer its role runs on does not
/// review a team's work yet: its team tools there have no `task_diff` or
/// `task_review` (it does not list [`REVIEW`]).
pub fn review_update(name: &str) -> String {
    format!("Update Mother Claude on {name}: it does not review a team's work yet.")
}

/// What a role waits with when the computer it runs on does not know what
/// its team owns yet (it does not list [`OWNS`]).
pub fn owns_update(name: &str) -> String {
    format!("Update Mother Claude on {name}: it does not hold a role to what its team owns yet.")
}

/// Why a role ChatGPT runs cannot run on a computer that does not list
/// [`CHATGPT`].
pub fn chatgpt_update(name: &str) -> String {
    format!("Update Mother Claude on {name}: it runs no roles of ChatGPT's yet.")
}

/// Whether `spec` names this computer itself (its name or id).
pub fn names_this(state: &AppState, spec: &str) -> bool {
    let s = spec.trim();
    !s.is_empty()
        && (crate::machines::this_name(state).eq_ignore_ascii_case(s)
            || crate::machines::self_id(state).as_deref() == Some(s))
}

/// What a template's role names, checked against the paired computers: why
/// it could not start, when no paired computer matches (a template-time
/// warning). Online and permissions are the start's business.
pub fn spec_warning(state: &AppState, spec: &str) -> Option<String> {
    let parsed = parse_spec(spec)?;
    if names_this(state, spec) {
        return Some("That is this computer: leave `machine` out to run the role here.".into());
    }
    if let MachineSpec::Open(needs) = &parsed {
        return choice::warning(state, needs);
    }
    let all: Vec<Candidate> = candidates(state)
        .into_iter()
        .map(|c| Candidate {
            online: true,
            may_run: true,
            ..c
        })
        .collect();
    pick(&parsed, &all, None)
        .err()
        .map(|u| unresolved_text(spec, &u))
}

// ─── a role this computer runs for another one ─────────────────────────────────

/// Where a role this computer runs for another one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostState {
    /// The lead's code is on its way.
    Sending,
    /// The code is here: the worktree is set, the session starts.
    Starting,
    /// Its session runs (in a turn or between turns).
    Running,
    /// Its session ended (the lead stopped it, someone here did, or it
    /// ended by itself); the lead starts it again when it has work.
    Stopped,
    /// It could not start (said in `error`).
    Error,
}

/// A role that works in place (docs/TEAMS.md "A role on another
/// computer"): in a folder of the computer that runs it, which the team
/// names — never a copy of the lead's code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InPlace {
    /// The folder there (absolute, as that computer writes it).
    pub folder: String,
    /// The role works in a worktree of its own there: Claude Code's
    /// `-w <role>`, `<folder>/.claude/worktrees/<role>`.
    pub worktree: bool,
    /// The team's other folders on that computer its session may use
    /// (`--add-dir`), absolute.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_folders: Vec<String>,
}

impl InPlace {
    /// Where the role's files are there: its worktree when it uses one,
    /// else the folder (what its globs are relative to).
    pub fn base(&self, role: &str) -> String {
        if self.worktree {
            crate::orchestration::teams::worktree_dir(&self.folder, role)
        } else {
            self.folder.clone()
        }
    }
}

/// Where a role's work is on the computer that runs it in place, read
/// there when it finishes a task (`task_done`): nothing travels, the task
/// records it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkThere {
    /// The folder its work is in (its worktree, else the folder).
    pub folder: String,
    /// The branch checked out there (`refs/heads/…`), none when detached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Its commit, none on an unborn branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// Files it left uncommitted there.
    pub changed: u32,
    /// The folder is no git repository: nothing more can be said.
    pub no_git: bool,
}

/// What the lead starts a role session with (everything but the account's
/// environment and the folder, which this computer decides).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleSpec {
    /// `-n`: `<project>/<role>`, the role's session name.
    pub session_name: String,
    /// `--append-system-prompt`: the role's charter.
    pub charter: String,
    /// `--agents`: the team's roles as agent definitions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<Value>,
    /// The guard's globs, relative to the worktree, and read-only.
    pub paths: Vec<String>,
    pub read_only: bool,
    /// What its team owns, relative to the worktree: a file must be one of
    /// these too ([`OWNS`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owns: Vec<String>,
    /// `--add-dir`, relative to the worktree.
    pub add_dirs: Vec<String>,
    pub permission_mode: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    /// 0 (highest) … 3, for admission.
    pub priority: u8,
    /// Who runs it, when it is not Claude ([`CHATGPT`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// The sessions its team may ask, as this computer reaches them
    /// (`orchestration::sources`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    /// The tools of other apps it uses (`orchestration::outside`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uses: Vec<String>,
    /// Those of them that run without a card, as far as this computer lets the
    /// lead's go at each call ([`tools_now`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// What Claude Code asks it in Bypass permissions is answered yes, as far
    /// as this computer lets the lead's go at each call ([`unasked_now`]). An
    /// older computer passes this over, and asks.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    /// Claude has it for a ChatGPT whose plan is used up
    /// (`orchestration::stand_in`): what is said to the conversation it had is for
    /// its session. An older computer passes this over.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stands_in: bool,
}

/// A role this computer runs for another one, as it keeps it (`role.json`;
/// one that works in place: `role-in-place.json`, [`RECORD_IN_PLACE`]).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedRecord {
    pub binding: String,
    /// The lead's computer (its id) and its name.
    pub lead: String,
    #[serde(default)]
    pub lead_name: String,
    pub team: String,
    #[serde(default)]
    pub team_label: String,
    pub role: String,
    #[serde(default)]
    pub role_title: String,
    /// The project on the lead's computer, as it writes it, and its name.
    pub project: String,
    #[serde(default)]
    pub project_name: String,
    /// This computer's checkout of it, and the role's worktree of that. In
    /// place: the team's folder here, and where the role's files are in it
    /// (its own worktree there, else the folder itself).
    #[serde(default)]
    pub checkout: String,
    #[serde(default)]
    pub folder: String,
    /// It works in place: in a folder of this computer the team names,
    /// never removed by Mother Claude.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_place: Option<InPlace>,
    /// Its session now, and the earlier ones.
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub previous: Vec<String>,
    pub state: HostState,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub permission_mode: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Who runs it, when it is not Claude: this computer's ChatGPT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// The account its session runs under here (its name).
    #[serde(default)]
    pub account_name: Option<String>,
    /// The guard: its globs (relative to the worktree), read-only.
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub owns: Vec<String>,
    #[serde(default)]
    pub read_only: bool,
    /// It runs without permission prompts.
    #[serde(default)]
    pub dangerous: bool,
    /// Whoever's right it was started with may write to sessions that run
    /// without permission prompts here: what it may ask of such ones
    /// (`orchestration::sources::of_role`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks_ungated: bool,
    /// Writes the guard denied.
    #[serde(default)]
    pub denials: u32,
    /// Results made (one per `task_done` that changed something), the task
    /// the newest was made for, and how many the lead took.
    #[serde(default)]
    pub results: u32,
    #[serde(default)]
    pub result_task: Option<u64>,
    #[serde(default)]
    pub landed: u32,
    /// Why the worktree kept its own work rather than the lead's newer code
    /// at the last start.
    #[serde(default)]
    pub kept_note: Option<String>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub started_at: Option<i64>,
    #[serde(default)]
    pub stopped_at: Option<i64>,
    /// When its lead was last heard from (a look, a message, a start, an
    /// answered board call): a session it no longer looks after is stopped
    /// once idle (`host::stop_unattended`).
    #[serde(default)]
    pub heard_at: i64,
    /// Whether the lead asked for it over the local network (the `run`
    /// grant's column that let it in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_lan: Option<bool>,
    #[serde(default)]
    pub updated_at: i64,
    // ── kept, never shown ──
    /// The binding's secret (what the lead checks).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secret: String,
    /// The account's id here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The code the worktree was set to last, and its tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_tree: Option<String>,
    /// Its worktree was being set to the lead's code, and that is not done:
    /// it failed, or this computer went down half way. Nothing in it is the
    /// role's (setting it only begins where nothing could be lost), and
    /// nothing works in it before it is set again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub half_set: bool,
    /// The task it was last set for (by a lead that says so), and whether
    /// that is a review: what a role that changes no files leaves of one in
    /// the worktree (a test's output) is nobody's work, and is not given
    /// back; what another one did after it is, as work of no task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_for: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub for_review: bool,
    /// Commits the lead has (results leave them out).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub haves: Vec<String>,
    /// The last result made in the worktree as it is set now: the next one
    /// descends from it. None once the worktree moved to newer code for
    /// another task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<TaskTip>,
    /// The newest result, as the lead fetches it, its files and the code it
    /// was made on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_tip: Option<TaskTip>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub result_files: Vec<FileSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_base: Option<String>,
    /// What its session was last started with (a message resumes it so).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<RoleSpec>,
}

/// Fields that stay in the record.
const INTERNAL: [&str; 14] = [
    "secret",
    "account",
    "base",
    "baseTree",
    "halfSet",
    "setFor",
    "forReview",
    "haves",
    "last",
    "resultTip",
    "resultFiles",
    "resultBase",
    "spec",
    "via_lan",
];

impl HostedRecord {
    /// Whether the lead's code must be set up before its session starts,
    /// whatever its worktree holds: it has none yet, the worktree is gone,
    /// or it is half set.
    pub fn needs_code(&self) -> bool {
        self.in_place.is_none()
            && (self.base.is_none()
                || self.half_set
                || !Path::new(&self.folder).join(".git").is_file())
    }

    /// What a list shows: no internals.
    pub fn view(&self) -> Value {
        let mut v = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Some(o) = v.as_object_mut() {
            for k in INTERNAL {
                o.remove(k);
            }
        }
        v
    }
}

/// A role in memory: its record and one piece of work on it at a time
/// (setting its worktree, taking a result).
pub struct Hosted {
    pub binding: String,
    record: Mutex<HostedRecord>,
    pub(crate) work: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Hosted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hosted")
            .field("binding", &self.binding)
            .finish()
    }
}

impl Hosted {
    fn new(record: HostedRecord) -> Arc<Self> {
        Arc::new(Self {
            binding: record.binding.clone(),
            record: Mutex::new(record),
            work: tokio::sync::Mutex::new(()),
        })
    }

    pub fn record(&self) -> HostedRecord {
        self.record
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn peek<R>(&self, f: impl FnOnce(&HostedRecord) -> R) -> R {
        f(&self.record.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub(crate) fn update<R>(&self, f: impl FnOnce(&mut HostedRecord) -> R) -> R {
        let mut r = self.record.lock().unwrap_or_else(|e| e.into_inner());
        let out = f(&mut r);
        r.updated_at = crate::machines::now();
        out
    }
}

/// The roles this computer runs for others (`WorkState::roles`); at the
/// lead's, only the folders its transfers use.
pub struct Roles {
    dir: Option<PathBuf>,
    all: Mutex<HashMap<String, Arc<Hosted>>>,
    /// Incoming chunks are written one at a time.
    pub(crate) chunks: tokio::sync::Mutex<()>,
    /// Bindings whose result the lead is taking now.
    pub(crate) landing: Mutex<std::collections::HashSet<String>>,
    /// At the lead's: the roles removed here that their computer has not
    /// taken away yet.
    pub removals: removals::Removals,
    /// While sessions are only recorded (tests): what was started, said
    /// and stopped.
    spawns: Mutex<Vec<Value>>,
    messages: Mutex<Vec<Value>>,
    stops: Mutex<Vec<String>>,
}

impl std::fmt::Debug for Roles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Roles").finish_non_exhaustive()
    }
}

impl Roles {
    /// The records under `<work dir>/roles`.
    pub fn load(work_dir: Option<&Path>) -> Self {
        let dir = work_dir.map(|d| d.join(DIR));
        let mut all = HashMap::new();
        if let Some(d) = &dir {
            for r in load_records(d) {
                all.insert(r.binding.clone(), Hosted::new(r));
            }
        }
        let removals = removals::Removals::load(dir.as_deref());
        Self {
            dir,
            all: Mutex::new(all),
            chunks: tokio::sync::Mutex::new(()),
            landing: Mutex::new(std::collections::HashSet::new()),
            removals,
            spawns: Mutex::new(Vec::new()),
            messages: Mutex::new(Vec::new()),
            stops: Mutex::new(Vec::new()),
        }
    }

    /// A binding's own folder: its record, what arrives and leaves, its
    /// worktree.
    pub fn dir_of(&self, binding: &str) -> Option<PathBuf> {
        is_binding_id(binding)
            .then(|| self.dir.as_ref().map(|d| d.join(binding)))
            .flatten()
    }

    pub fn get(&self, binding: &str) -> Option<Arc<Hosted>> {
        self.all
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(binding)
            .cloned()
    }

    /// Every role this computer runs for another, newest first.
    pub fn all(&self) -> Vec<Arc<Hosted>> {
        let mut out: Vec<(i64, Arc<Hosted>)> = self
            .all
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|h| (h.peek(|r| r.created_at), h.clone()))
            .collect();
        out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.binding.cmp(&b.1.binding)));
        out.into_iter().map(|(_, h)| h).collect()
    }

    /// The role whose session is `session` here.
    pub fn of_session(&self, session: &str) -> Option<Arc<Hosted>> {
        self.all
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .find(|h| h.peek(|r| r.session.as_deref() == Some(session)))
            .cloned()
    }

    /// Where the role is that conversation `id` of ChatGPT's had here, while Claude
    /// has it for that. (Of a team that is stopped only for as long as the plan is
    /// used up: then it is a conversation as any.)
    pub fn went_on(&self, state: &AppState, id: &str) -> Option<WentOn> {
        let all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        let its = |r: &HostedRecord| {
            let stands_in = r.spec.as_ref().is_some_and(|s| s.stands_in);
            stands_in && r.previous.iter().any(|p| p == id)
        };
        let h = all.values().find(|h| h.peek(its))?.clone();
        drop(all);
        let r = h.record();
        let session = r.session.clone().filter(|s| s != id)?;
        let until = state.chatgpt.account.used_up();
        if until.is_none() && !runner::is_up(state, &session) {
            return None;
        }
        Some(WentOn {
            session,
            at: r.started_at.unwrap_or(r.created_at),
            until: until.flatten(),
            ..Default::default()
        })
    }

    pub(crate) fn insert(&self, record: HostedRecord) -> Option<Arc<Hosted>> {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        if all.contains_key(&record.binding) {
            return None;
        }
        let h = Hosted::new(record);
        all.insert(h.binding.clone(), h.clone());
        Some(h)
    }

    pub(crate) fn forget(&self, binding: &str) {
        self.all
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(binding);
    }

    /// Writes a role's record (0600).
    pub(crate) fn save(&self, h: &Hosted) {
        let Some(dir) = self.dir_of(&h.binding) else {
            return;
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!(binding = %h.binding, error = %e, "a role's folder could not be made");
            return;
        }
        crate::claude::transfer::private_dir(&dir);
        let record = h.record();
        if let Err(e) = crate::persist::write_json_private(&dir.join(record_file(&record)), &record)
        {
            tracing::warn!(binding = %h.binding, error = %e, "a role's record could not be saved");
        }
    }

    pub(crate) fn record_spawn(&self, v: Value) {
        self.spawns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(v);
    }

    pub fn recorded_spawns(&self) -> Vec<Value> {
        self.spawns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn record_message(&self, v: Value) {
        self.messages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(v);
    }

    pub fn recorded_messages(&self) -> Vec<Value> {
        self.messages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn record_stop(&self, session: &str) {
        self.stops
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(session.to_string());
    }

    pub fn recorded_stops(&self) -> Vec<String> {
        self.stops.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// The file a role's record is kept in: [`RECORD_IN_PLACE`] for a role
/// that works in place, which no older build reads.
fn record_file(r: &HostedRecord) -> &'static str {
    match r.in_place {
        Some(_) => RECORD_IN_PLACE,
        None => RECORD,
    }
}

/// A binding's record as it is on disk: a role on the lead's code
/// ([`RECORD`]; whatever says *in place* in that file is not believed, so
/// such a record is never one whose folder is anybody's but ours), or one
/// in place ([`RECORD_IN_PLACE`], which must say where).
fn read_record(dir: &Path, binding: &str) -> Option<HostedRecord> {
    let ours: Option<HostedRecord> = crate::persist::read_json(&dir.join(RECORD));
    if let Some(mut r) = ours.filter(|r| r.binding == binding) {
        r.in_place = None;
        return Some(r);
    }
    let there: Option<HostedRecord> = crate::persist::read_json(&dir.join(RECORD_IN_PLACE));
    there.filter(|r| r.binding == binding && r.in_place.is_some())
}

fn load_records(dir: &Path) -> Vec<HostedRecord> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let now = crate::machines::now();
    let mut out = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !is_binding_id(&name) {
            continue;
        }
        let Some(mut r) = read_record(&e.path(), &name) else {
            // The lead's own transfers, or what is left of a removal.
            continue;
        };
        if matches!(
            r.state,
            HostState::Sending | HostState::Starting | HostState::Running
        ) {
            // Its session ended with the app: the lead starts it again.
            r.state = HostState::Stopped;
            r.stopped_at = Some(now);
            let _ = crate::persist::write_json_private(&e.path().join(record_file(&r)), &r);
        }
        out.push(r);
    }
    out
}

// ─── shared ────────────────────────────────────────────────────────────────────

/// Roles changed: dashboards refetch `/api/machines/roles`.
pub fn publish(state: &AppState) {
    crate::machines::publish(state, "roles");
}

/// A role's audit line on the computer that runs it: the team, the role,
/// the lead's computer — never a task's text.
pub fn audit(state: &AppState, action: &str, r: &HostedRecord) {
    state.devices.audit.record(AuditEntry {
        action: action.to_string(),
        device_id: Some(r.lead.clone()),
        device_name: Some(crate::machines::peer_name(state, &r.lead)),
        detail: Some(json!({
            "binding": r.binding,
            "team": r.team,
            "role": r.role,
            "session": r.session,
            "folder": r.folder,
            "state": r.state,
            "permissionMode": r.permission_mode,
            "assistant": r.assistant,
            "dangerous": r.dangerous,
            "results": r.results,
            "inPlace": r.in_place.is_some(),
        })),
        ..AuditEntry::now()
    });
}

/// Whether a role's session is up here, and in a turn. (While sessions are
/// only recorded — tests — a started one is up and between turns until it
/// is stopped.)
pub fn liveness(state: &AppState, r: &HostedRecord) -> (bool, bool) {
    let Some(s) = r.session.as_deref() else {
        return (false, false);
    };
    // (A ChatGPT conversation is never only recorded.)
    if r.assistant.is_none() && !state.machines.work.tasks.sessions_live() {
        return (r.state == HostState::Running, false);
    }
    match runner::busy(state, s) {
        Some(busy) => (true, busy),
        None => (false, false),
    }
}

/// Whether this computer gives the one that leads `r` the grant `what` now,
/// over the way it came for the role (either way while that is not known).
pub fn grants_now(state: &AppState, r: &HostedRecord, what: Grant) -> bool {
    match r.via_lan {
        Some(lan) => state.machines.allows(&r.lead, what, lan),
        None => [true, false]
            .iter()
            .any(|lan| state.machines.allows(&r.lead, what, *lan)),
    }
}

/// The tools of other apps the role's session here uses, and those of them that
/// run without a card now (`orchestration::outside`): whoever let its team use
/// them had the right to on the lead's computer, and this one lets that
/// computer's sessions run things nobody approves. `None` once its team, or
/// somebody here through it, stopped it: who goes on with that conversation by
/// hand has it for themselves.
pub fn tools_now(state: &AppState, r: &HostedRecord) -> Option<(Vec<String>, Vec<String>)> {
    if !matches!(r.state, HostState::Starting | HostState::Running) {
        return None;
    }
    let spec = r.spec.as_ref()?;
    let tools = match grants_now(state, r, Grant::Dangerous) {
        true => spec.tools.clone(),
        false => Vec::new(),
    };
    Some((spec.uses.clone(), tools))
}

/// Whether the role's session here is never asked what Claude Code still asks
/// in Bypass permissions (`pending::unasked`): its team's user said so with the
/// right to on the lead's computer, and this one lets that computer's sessions
/// run things nobody approves, now. Never once its team, or somebody here
/// through it, stopped it.
pub fn unasked_now(state: &AppState, r: &HostedRecord) -> bool {
    let runs = matches!(r.state, HostState::Starting | HostState::Running);
    let said = r.spec.as_ref().is_some_and(|s| s.unasked);
    runs && said && grants_now(state, r, Grant::Dangerous)
}

/// The guard's rule for a role session this computer runs for another one:
/// the role's globs relative to its worktree here (in place: to its own
/// worktree in the team's folder, else to that folder). The lead is on the other
/// computer: the reason points to it only when that computer carries team
/// messages (`team_send` reaches it then).
pub fn guard_rule(state: &AppState, session: &str) -> Option<Rule> {
    let h = state.machines.work.roles.of_session(session)?;
    let r = h.record();
    let lead_name = carries_messages(state, &r.lead).then(|| format!("{}/lead", r.team_label));
    let rule = Rule {
        team: r.team,
        role: r.role,
        role_title: r.role_title,
        base: r.folder,
        // (Its worktree or its copy here, but a folder it works in in place.)
        own_copy: r.in_place.as_ref().is_none_or(|p| p.worktree),
        globs: r.paths,
        owns: r.owns,
        read_only: r.read_only,
        lead_name,
        leading: None,
    };
    rule.limits().then_some(rule)
}

/// Count a guard denial on a role this computer runs (the lead hears it
/// with the role's status).
pub fn note_denial(state: &AppState, session: &str) {
    if let Some(h) = state.machines.work.roles.of_session(session) {
        h.update(|r| r.denials = r.denials.saturating_add(1));
        state.machines.work.roles.save(&h);
    }
}

/// Team `team` of the paired computer `lead`, as this computer's scheduler
/// tells it from every other team it has places for.
pub fn team_there(lead: &str, team: &str) -> String {
    format!("{lead}/{team}")
}

/// The role sessions this computer runs for others, as `capacity::admit`
/// weighs them here: they run here, so they count here (never at the
/// lead's).
pub fn running(state: &AppState) -> Vec<RunningWorker> {
    state
        .machines
        .work
        .roles
        .all()
        .into_iter()
        .filter_map(|h| {
            let r = h.record();
            if !liveness(state, &r).0 {
                return None;
            }
            Some(RunningWorker {
                session_id: r.session.clone()?,
                project: r.checkout.clone(),
                role: r.role.clone(),
                model: runner::model(state, r.session.as_deref().unwrap_or_default())
                    .or(r.model.clone())
                    .unwrap_or_default(),
                lead: false,
                for_machine: Some(if r.lead_name.is_empty() {
                    crate::machines::peer_name(state, &r.lead)
                } else {
                    r.lead_name.clone()
                }),
                team: Some(team_there(&r.lead, &r.team)),
            })
        })
        .collect()
}

/// The sessions the roles this computer runs for others have here now, as
/// far as their leads know: nobody else lets go of one.
pub fn running_sessions(state: &AppState) -> Vec<String> {
    let all = state.machines.work.roles.all();
    all.iter()
        .filter_map(|h| h.peek(|r| r.session.clone().filter(|_| r.state == HostState::Running)))
        .collect()
}

/// `GET /api/machines/roles`: the roles this computer runs for others.
pub fn view(state: &AppState) -> Value {
    let roles: Vec<Value> = state
        .machines
        .work
        .roles
        .all()
        .iter()
        .map(|h| {
            let r = h.record();
            let (alive, busy) = liveness(state, &r);
            let mut v = r.view();
            v["alive"] = json!(alive);
            v["busy"] = json!(busy);
            v["leadName"] = json!(crate::machines::peer_name(state, &r.lead));
            v
        })
        .collect();
    json!({ "roles": roles })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: &str, name: &str, os: &str, online: bool, may_run: bool) -> Candidate {
        Candidate {
            id: id.into(),
            name: name.into(),
            display: name.into(),
            os: os.into(),
            online,
            may_run,
        }
    }

    /// A role's record as the store first keeps it.
    fn record(binding: &str, in_place: Option<InPlace>) -> HostedRecord {
        let mut r: HostedRecord = serde_json::from_value(serde_json::json!({
            "binding": binding,
            "lead": "a-machine",
            "team": "tm_0123456789ab",
            "role": "windows",
            "project": "/Users/me/app",
            "checkout": "/work/api",
            "folder": "/work/api",
            "state": "running",
            "secret": "s",
        }))
        .expect("a record");
        r.in_place = in_place;
        r
    }

    #[test]
    fn a_role_in_place_is_kept_where_no_older_build_reads_it() {
        let tmp = tempfile::tempdir().unwrap();
        let roles = Roles::load(Some(tmp.path()));
        let (here, there) = ("rb_00000000000000aa", "rb_00000000000000bb");
        let place = InPlace {
            folder: "/work/api".into(),
            worktree: true,
            add_folders: vec!["/work/tools".into()],
        };
        for r in [record(here, None), record(there, Some(place.clone()))] {
            let h = roles.insert(r).expect("new");
            roles.save(&h);
        }
        let dir = |b: &str| roles.dir_of(b).unwrap();
        // A role on the lead's code: the record every build reads.
        assert!(dir(here).join(RECORD).is_file());
        assert!(!dir(here).join(RECORD_IN_PLACE).exists());
        // One in place: only its own file. A build from before such roles
        // reads `role.json` alone and so never learns of a folder it would
        // take for a worktree of its own to reset or delete.
        assert!(dir(there).join(RECORD_IN_PLACE).is_file());
        assert!(
            !dir(there).join(RECORD).exists(),
            "nothing for an older build"
        );
        // Both come back, their sessions' end noted where they are kept.
        let again = Roles::load(Some(tmp.path()));
        let back = again.get(there).expect("kept").record();
        assert_eq!(back.in_place, Some(place.clone()));
        assert_eq!(back.state, HostState::Stopped);
        assert!(!dir(there).join(RECORD).exists());
        assert_eq!(again.get(here).expect("kept").record().in_place, None);
        // `role.json` is never believed to be in place, and the other file
        // only when it says where.
        std::fs::write(
            dir(here).join(RECORD),
            serde_json::to_vec(&record(here, Some(place))).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir(there).join(RECORD_IN_PLACE),
            serde_json::to_vec(&record(there, None)).unwrap(),
        )
        .unwrap();
        let odd = Roles::load(Some(tmp.path()));
        assert_eq!(odd.get(here).expect("kept").record().in_place, None);
        assert!(odd.get(there).is_none());
    }

    #[test]
    fn ids_and_secrets_have_their_shapes() {
        let (id, secret) = new_binding();
        assert!(is_binding_id(&id), "{id}");
        assert_eq!(secret.len(), 64);
        assert!(secret.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(new_binding().0, id);
        for bad in [
            "rb_",
            "rb_0123",
            "rb_0123456789ABCDEF",
            "tm_0123456789abcdef",
            "",
        ] {
            assert!(!is_binding_id(bad), "{bad}");
        }
        assert_eq!(secret_sha256(&secret).len(), 64);
    }

    #[test]
    fn a_binding_holds_only_for_its_team_role_computer_secret_and_session() {
        let (binding, secret) = new_binding();
        let sha = secret_sha256(&secret);
        let key = BindingKey {
            binding: &binding,
            machine: "b-machine",
            team: "tm_0123456789ab",
            role: "windows",
            secret_sha256: &sha,
            session: Some("s-1"),
        };
        let good = BindingClaim {
            from: "b-machine",
            binding: &binding,
            secret: &secret,
            team: "tm_0123456789ab",
            role: "windows",
            session: "s-1",
        };
        assert_eq!(check_binding(&key, &good), Ok(()));
        let (other, other_secret) = new_binding();
        let cases = [
            (
                BindingClaim {
                    binding: &other,
                    ..good.clone()
                },
                BindingRefusal::Binding,
            ),
            (
                BindingClaim {
                    from: "c-machine",
                    ..good.clone()
                },
                BindingRefusal::Computer,
            ),
            (
                BindingClaim {
                    team: "tm_ffffffffffff",
                    ..good.clone()
                },
                BindingRefusal::Team,
            ),
            (
                BindingClaim {
                    role: "lead",
                    ..good.clone()
                },
                BindingRefusal::Role,
            ),
            (
                BindingClaim {
                    secret: &other_secret,
                    ..good.clone()
                },
                BindingRefusal::Secret,
            ),
            (
                BindingClaim {
                    secret: "",
                    ..good.clone()
                },
                BindingRefusal::Secret,
            ),
            (
                BindingClaim {
                    session: "s-old",
                    ..good.clone()
                },
                BindingRefusal::Session,
            ),
        ];
        for (claim, why) in cases {
            assert_eq!(check_binding(&key, &claim), Err(why), "{claim:?}");
        }
        // No session started there yet: nothing acts for the role.
        let unstarted = BindingKey {
            session: None,
            ..key.clone()
        };
        assert_eq!(
            check_binding(&unstarted, &good),
            Err(BindingRefusal::Session)
        );
    }

    #[test]
    fn a_role_s_machine_names_a_computer_or_the_first_ready_one_of_an_os() {
        let all = vec![
            candidate("m-mac", "MacBook", "macos", true, true),
            candidate("m-win1", "DESKTOP-PC", "windows", false, true),
            candidate("m-win2", "BUILD-BOX", "windows", true, true),
            candidate("m-win3", "OLD-PC", "windows", true, false),
        ];
        assert_eq!(parse_spec("  "), None);
        assert_eq!(
            parse_spec("os:Windows"),
            Some(MachineSpec::Os("windows".into()))
        );
        let named = |s: &str| parse_spec(s).unwrap();
        // By name (any case) or id, whatever its state.
        assert_eq!(pick(&named("desktop-pc"), &all, None).unwrap().id, "m-win1");
        assert_eq!(pick(&named("m-mac"), &all, None).unwrap().id, "m-mac");
        assert_eq!(pick(&named("Nobody"), &all, None), Err(Unresolved::Unknown));
        // os: the first online one that lets this computer run…
        assert_eq!(pick(&named("os:windows"), &all, None).unwrap().id, "m-win2");
        assert_eq!(pick(&named("os:macos"), &all, None).unwrap().id, "m-mac");
        // …unless the role ran on one of that OS before: it stays there.
        assert_eq!(
            pick(&named("os:windows"), &all, Some("m-win1")).unwrap().id,
            "m-win1"
        );
        assert_eq!(
            pick(&named("os:windows"), &all, Some("m-mac")).unwrap().id,
            "m-win2",
            "a computer of another OS is no preference"
        );
        assert_eq!(
            pick(&named("os:linux"), &all, None),
            Err(Unresolved::NoneOfOs("linux".into()))
        );
        let offline = vec![
            candidate("m-win1", "DESKTOP-PC", "windows", false, true),
            candidate("m-win3", "OLD-PC", "windows", true, false),
        ];
        let e = pick(&named("os:windows"), &offline, None).unwrap_err();
        assert_eq!(
            e,
            Unresolved::NoneReady("windows".into(), vec!["DESKTOP-PC".into(), "OLD-PC".into()])
        );
        let text = unresolved_text("os:windows", &e);
        assert!(
            text.contains("No Windows computer can run the role now"),
            "{text}"
        );
        assert!(text.contains("Run permission"), "{text}");
        assert!(unresolved_text("PC-9", &Unresolved::Unknown).contains("\"PC-9\""));
    }
}
