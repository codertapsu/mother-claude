//! Teams (docs/TEAMS.md "Concepts"): a workflow template applied to a
//! project folder, an account and per-role overrides; each role has at most
//! one session at a time — an owned session Mother Claude launches and
//! stops, or a foreign session that took the role from the dashboard (never
//! started or stopped by Mother Claude: the hard invariant).
//!
//! Teams are kept in `<app data dir>/teams.json` (0600, atomic); what changes
//! by the second (who waits for capacity and why, starts in flight, guard
//! denials) is runtime only. `state.teams` is this module's [`Teams`].

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::board::{BoardStore, TaskStatus};
use super::guard::Rule;
use super::router::{ModelChoice, RoleChoice};
use super::runner;
use super::templates::{Approvals, Integration, RoleDef, Template, TemplateStore};
use super::thread::ThreadStore;
use crate::chatgpt::fallback::Part;
use crate::claude::model::{Assistant, SessionRole, WentOn};
use crate::machines::choice::{self, Needs};
use crate::mcp::sessions::later::Awaited;
use crate::state::AppState;

/// Earlier sessions remembered per role.
const PREVIOUS_KEPT: usize = 10;
/// Goals a lead's conversation is remembered to know (the newest).
const GOALS_TOLD_KEPT: usize = 1000;
/// Observed agent-team hook events kept (interactive sessions' teams).
const OBSERVED_KEPT: usize = 200;
/// The roles a lead may have asked for at once, waiting for the user
/// (docs/TEAMS.md "A role the lead asks for").
pub const ROLE_REQUESTS_OPEN_MAX: usize = 3;
/// Decided role requests a team keeps (the newest).
const ROLE_REQUESTS_KEPT: usize = 20;

/// A team someone paused (docs/TEAMS.md "Pausing a team"): nothing of it
/// starts, is handed out, stops as idle or is written to until it goes on.
/// Its sessions here are each held by a pause by hand
/// (`claude::usage_guard`), taken at their safe moment; the others were told.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamPause {
    /// When, and who paused it (`desktop`, a device's name).
    pub at: i64,
    pub by: String,
    /// Asked to stop now, cutting off the steps that ran.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub now: bool,
    /// Its whole application was paused, and goes on together: a team that
    /// was paused by itself stays so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// What the pause did with each role whose session ran then, by role.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub roles: BTreeMap<String, PausedRole>,
    /// It is going on (`pause::go_on`): no session is held from now on.
    #[serde(skip)]
    pub ending: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A role's session when its team paused.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PausedRole {
    pub session: String,
    /// The pause by hand that holds it (Mother Claude runs it here): the
    /// one the team's going on resumes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause: Option<String>,
    /// It was told to stop between steps (a session started elsewhere, or
    /// one on another computer, in a turn): told again that it goes on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub told: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A role the lead asked for (`team_propose_role`, docs/TEAMS.md "A role
/// the lead asks for"): open until the user grants or declines it — or, in
/// a team that lets its lead add one (`approvals.roles: lead`), decided by
/// the lead as it asks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleRequest {
    pub id: u64,
    /// The role that asked: the lead's id.
    pub by_role: String,
    /// The role as it would join the team.
    pub role: RoleDef,
    /// Why the team needs it, in the lead's words.
    pub why: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided: Option<Decided>,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

impl RoleRequest {
    pub fn is_open(&self) -> bool {
        self.decided.is_none()
    }
}

/// How a role request was decided.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decided {
    /// The role was added.
    pub allow: bool,
    /// Who decided: `lead` (its team lets it), or the person (`desktop`, a
    /// paired device's name).
    pub by: String,
    pub at: i64,
    /// What the user said about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// Why a role request cannot be decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    NotFound,
    /// It was decided already: how.
    Decided {
        allow: bool,
        by: String,
    },
}

/// Per-role changes a team is started with, and what its user chose for a role
/// since: a model or an effort named here is theirs, whatever the routing
/// policy says ([`Team::chosen_for`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleOverride {
    /// Who runs it, in place of whom the template names: `claude` or
    /// `chatgpt`. The model and effort of the other one do not hold for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub autostart: Option<bool>,
    /// The computer it runs on (a paired computer's name or id, `os:…`);
    /// empty: this computer, whatever the template says and also when the
    /// team spreads ([`RoleDef::stays`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// The account its sessions run under (an account's id); absent: the
    /// team's ([`Team::account_of`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

impl RoleOverride {
    /// A role with these changes.
    pub fn apply(&self, role: &RoleDef) -> RoleDef {
        let mut r = role.clone();
        // (Checked before: `routes::start::check_override`.)
        if let Some(Ok(who)) = self.assistant.as_deref().map(|a| Assistant::named(Some(a))) {
            r.give_to(who);
        }
        if let Some(m) = &self.machine {
            r.machine = Some(m.trim().to_string()).filter(|m| !m.is_empty());
            r.stays = r.machine.is_none();
        }
        if let Some(m) = &self.model {
            r.model = Some(m.clone());
        }
        if let Some(e) = &self.effort {
            r.effort = Some(e.clone());
        }
        if let Some(m) = &self.permission_mode {
            r.permission_mode = Some(m.clone());
        }
        if let Some(b) = self.budget_usd {
            r.budget_usd = Some(b);
        }
        if let Some(a) = self.autostart {
            r.autostart = a;
        }
        r
    }
}

/// [`Team::chosen_for`], for `role` with its changes (`o`) made.
pub(super) fn chosen(role: &RoleDef, o: &RoleOverride) -> Option<RoleChoice> {
    let of =
        |chosen: &Option<String>, now: &Option<String>| chosen.as_ref().and(now.as_ref()).cloned();
    let c = RoleChoice {
        model: of(&o.model, &role.model),
        effort: of(&o.effort, &role.effort),
    };
    (c != RoleChoice::default()).then_some(c)
}

/// Who started a team: its later launches run with their rights.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Starter {
    /// The desktop (free working folders).
    pub desktop: bool,
    /// May use dangerous actions (bypass-class roles).
    pub may_dangerous: bool,
    /// For the history ("desktop", a device's name).
    pub label: String,
}

/// A role's session, as far as it is remembered.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleSlot {
    /// Its current (or last) session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// A foreign session took the role (never started or stopped here).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub foreign: bool,
    /// Earlier sessions of the role (forks), newest last.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previous: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<i64>,
    /// What its session was launched with, and why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_reason: Option<String>,
    /// Someone asked for it (start, `team_request_role`) even without work.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub wanted: bool,
    /// The lead's: Mother Claude stopped its session as it had nothing to
    /// do, or it ended by itself: the next move of its own starts it again.
    /// One a person stopped starts at what reaches it next (a notice, a
    /// goal, a message).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rests: bool,
    /// Where its worktree is, once it ran in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    /// It runs on another computer (its role names one): where, and the
    /// binding this computer minted for it there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteSlot>,
    /// Why it runs where it runs, when Mother Claude chose the computer
    /// (`launcher::place`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placed: Option<String>,
    /// The charter revision its conversation started with, or was last
    /// brought up to (`charter::CHARTER_REV`); absent: it started before
    /// revisions were kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charter_rev: Option<u32>,
    /// The account its current (last) session ran under: a role whose
    /// account is another now starts a new conversation, the last one
    /// being that account's. Absent: the team's (it ran before roles had
    /// accounts of their own).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The lead's: the goals its conversation heard of (in its first
    /// message, in one once it ran, or set itself). A new conversation
    /// hears of every open goal again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub goals_told: Vec<u64>,
    /// Its charter changed since its conversation began: its role or the
    /// team was changed while it ran (docs/TEAMS.md "Changing a running
    /// team"). Resumed, it is told its whole charter as it is now, in
    /// place of the one it began with.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub charter_changed: bool,
    /// The lead's: when its conversation heard that a role goes on while its
    /// work is in review, so that a task names all it builds on (epoch ms;
    /// `charter::says_ahead`). Absent: it did not, or no role does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ahead_since: Option<i64>,
    /// The sessions its team may ask changed while the computer it runs on
    /// could not be reached: it holds the role to the earlier list until it
    /// is told (`sources::put`, `roles::lead::refresh`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sources_due: bool,
    /// Claude has it for now, as ChatGPT's plan is used up: what it goes back
    /// to ([`super::stand_in`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stand_in: Option<Box<super::stand_in::StandIn>>,
    /// Of a role of ChatGPT's the sessions Claude had it with for a while, of one
    /// of Claude's those ChatGPT had it with before: what they did is that one's
    /// work.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stood_in: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chatgpts: Vec<String>,
    /// Since when ChatGPT's conversation of the role has heard nothing of what Claude
    /// did in its place: it is told as it goes on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub away_since: Option<i64>,
    /// What somebody wrote to the role, which nobody answered yet: told its session
    /// before anything else as it starts next.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owed: Vec<Part>,
    /// Whoever changed it last has no right to what asks nobody: nor has the Claude
    /// that has it for ChatGPT.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl RoleSlot {
    /// Its conversation ends here: where the role works changed
    /// (docs/TEAMS.md "Changing a running team"), so its next session is a
    /// new one there. The last one is kept with the earlier ones.
    pub fn retire(&mut self) {
        if let Some(old) = self.session_id.take() {
            self.previous.push(old);
            if self.previous.len() > PREVIOUS_KEPT {
                let excess = self.previous.len() - PREVIOUS_KEPT;
                self.previous.drain(..excess);
            }
        }
        self.foreign = false;
        self.worktree_path = None;
        self.remote = None;
        self.placed = None;
        self.charter_rev = None;
        self.charter_changed = false;
        self.ahead_since = None;
        self.account = None;
        self.goals_told.clear();
        self.away_since = None;
    }

    /// How the role or its team works is not what its conversation knows any
    /// more: it hears of it at its next start, and so does the one ChatGPT has
    /// while Claude has the role ([`super::stand_in`]).
    pub fn charter_is_news(&mut self) {
        self.charter_changed |= self.session_id.is_some();
        let waits = self.stand_in.as_mut().and_then(|w| w.theirs.as_mut());
        if let Some(theirs) = waits {
            theirs.charter_changed = true;
        }
    }

    /// Its conversation heard of goals `ids`; `fresh`: it is a new one,
    /// which knows only these.
    pub fn told_goals(&mut self, ids: &[u64], fresh: bool) {
        if fresh {
            self.goals_told.clear();
        }
        for id in ids {
            if !self.goals_told.contains(id) {
                self.goals_told.push(*id);
            }
        }
        self.goals_told.sort_unstable();
        if self.goals_told.len() > GOALS_TOLD_KEPT {
            let excess = self.goals_told.len() - GOALS_TOLD_KEPT;
            self.goals_told.drain(..excess);
        }
    }
}

/// A role that runs on another computer, as the lead's computer keeps it
/// (docs/PLAN-MACHINES.md Phase 4 decision 9).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteSlot {
    /// The computer (its id), its name and its OS.
    pub machine: String,
    pub machine_name: String,
    pub os: String,
    /// The binding (`rb_…`) and its secret's SHA-256 (the computer that
    /// runs the role keeps the secret).
    pub binding: String,
    pub secret_sha256: String,
    /// Its worktree there.
    pub folder: String,
    /// It works in place: in the folder of that computer the team names
    /// (`folder` is it, or the role's own worktree in it), not on a copy of
    /// the lead's code. Nothing of its work is taken back here.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_place: bool,
    /// The code its worktree was last set to (this computer's snapshot).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Results taken here, the branch the newest became (its task's) and
    /// its tip, and why it did not become one.
    pub landed: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_note: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What the lead's computer last heard of a role's session on another
/// computer (runtime only).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteStatus {
    pub alive: bool,
    /// In a turn.
    pub busy: bool,
    /// Its session runs without permission prompts now (what it was started
    /// in, or switched to there), and a pause holds it there: what a team
    /// message for it waits on. A computer that carries no team messages
    /// says neither.
    pub unprompted: bool,
    pub paused: bool,
    /// Its session sits quiet there ([`quiet`]); `None`: that computer does
    /// not say (an older Mother Claude).
    pub quiet: Option<bool>,
    /// Since when its session there has given no sign of life in its turn
    /// ([`runner::silent_since`]), on this computer's clock: that computer says how
    /// long (`silentMs`, a span: the two clocks may differ). `None`: between
    /// turns, or that computer does not say.
    pub silent_since: Option<i64>,
    /// Another team waits there for its place (`capacity::place_wanted`):
    /// it gives it back once it has nothing to do — and `place_due` between
    /// two tasks too. A computer that does not say: neither.
    pub place_wanted: bool,
    pub place_due: bool,
    /// What it waits for between its turns there: ChatGPT's plan is used up.
    pub waits: Option<String>,
    /// … and somebody told it something that it has not answered.
    pub unanswered: bool,
    /// A limit of its account's plan pauses it there.
    pub limited: bool,
    /// The other sessions whose answers it waits for there.
    pub awaits: Vec<Awaited>,
    pub session: Option<String>,
    /// Results made there.
    pub results: u32,
    /// Writes the guard denied there.
    pub denials: u32,
    pub error: Option<String>,
    /// Why its worktree kept its own work at the last start.
    pub kept_note: Option<String>,
    /// The computer did not answer the last time.
    pub unreachable: bool,
    /// It no longer knows the binding (removed there).
    pub gone: bool,
    /// A look is under way.
    pub refreshing: bool,
    /// When it was last heard (or asked), epoch ms.
    pub at: i64,
}

/// Where one of a team's folders is (docs/TEAMS.md "Several folders"): the
/// template names the slot, whoever starts the team says where it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamFolder {
    /// The folder's absolute path on the computer it is on.
    pub path: String,
    /// The paired computer it is on (its id); absent: this computer. A role
    /// whose folder this is works there in place
    /// (docs/TEAMS.md "A role in a folder of another computer").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// That computer's name when the team was started: what a charter
    /// calls it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A team.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub id: String,
    /// The home folder: where the lead works, and what the team's board,
    /// label and outcomes are keyed by.
    pub project: String,
    /// The project as its role sessions' names show it (`<label>/<role>`),
    /// unique among the teams.
    pub label: String,
    pub template_id: String,
    /// The template as applied, overrides merged: editing the template
    /// later does not change this team.
    pub template: Template,
    pub account: String,
    #[serde(default)]
    pub overrides: BTreeMap<String, RoleOverride>,
    /// Where the template's folder slots are, by slot id. A slot without an
    /// entry is not used by this team.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, TeamFolder>,
    pub created_at: i64,
    /// Stopped: no session runs or starts until it is resumed.
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub starter: Starter,
    #[serde(default)]
    pub roles: BTreeMap<String, RoleSlot>,
    /// The user's brief, as the team was started with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// The goal the brief became on the board (its first; the lead hears of
    /// it once). Absent with a brief: a team from before goals, whose brief
    /// the launcher's loop puts there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brief_goal: Option<u64>,
    /// The SHA-256 of the gate's command as it was confirmed when the team
    /// was started or last resumed (docs/TEAMS.md "The gate"): Mother
    /// Claude runs that command and no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_sha256: Option<String>,
    /// Where each check that names a computer runs, by the check's id
    /// (docs/TEAMS.md "Checks on other computers"): settled when the team
    /// was started, last resumed or last changed, and confirmed with the
    /// commands ([`Self::commands_sha256`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub check_machines: super::computers::CheckComputers,
    /// The roles its lead asked for, open and decided (the last
    /// [`ROLE_REQUESTS_KEPT`] decided), oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub role_requests: Vec<RoleRequest>,
    /// The teams its lead asked for, open and decided, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub team_requests: Vec<super::links::TeamRequest>,
    /// Paused (docs/TEAMS.md "Pausing a team"): it runs, but nothing of it
    /// starts, is handed out, stops as idle or is written to until it goes
    /// on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<TeamPause>,
    /// Tasks it files on a schedule (docs/TEAMS.md "Routines").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<super::routines::Routine>,
    /// The team it works for, and what it owns there (docs/TEAMS.md "Teams
    /// that work for a team").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub led_by: Option<super::links::LedBy>,
    /// The sessions its roles may ask without a card (docs/TEAMS.md
    /// "Sessions a team may ask").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<super::sources::Source>,
    /// The tools of other apps its template names that run without a card
    /// in its roles, as whoever started it said ([`super::outside`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub allowed_tools: Vec<String>,
    /// It spreads its workers over the user's computers (docs/TEAMS.md
    /// "Where a role runs"): each that names none runs, from its first
    /// start, on the one with the most room then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spread: bool,
    /// Its user wants a first version soon (docs/TEAMS.md "A first version
    /// soon"): no task is reviewed by itself, the goal's final review reads
    /// the whole once, nobody works at more than [`QUICK_EFFORT`], and each
    /// role is told what to leave for later.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quick: bool,
    /// *Never ask* (docs/PERMISSIONS.md): what Claude Code still asks its
    /// roles that run in Bypass permissions is answered yes at once
    /// (`pending::unasked`). Turned on with the dangerous right alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// The most effort a role of a team that wants a first version soon works
/// at: the levels above it take several times as long for each step.
pub const QUICK_EFFORT: &str = "high";

impl Team {
    /// What `role` may change in the home folder besides its own paths: what
    /// its team owns there. Empty: no limit, or it works in another folder.
    pub fn owned_by(&self, role: &RoleDef) -> &[String] {
        let home = self.folder_of(role).is_some_and(|f| f.slot.is_none());
        match &self.led_by {
            Some(l) if home => &l.owns,
            _ => &[],
        }
    }

    /// The role requests that wait for the user, oldest first.
    pub fn open_role_requests(&self) -> impl Iterator<Item = &RoleRequest> {
        self.role_requests.iter().filter(|r| r.is_open())
    }

    /// The number the next role request gets.
    pub fn next_role_request(&self) -> u64 {
        self.role_requests.iter().map(|r| r.id).max().unwrap_or(0) + 1
    }

    /// Keep role request `r`, and of the decided ones only the newest.
    pub fn keep_role_request(&mut self, r: RoleRequest) {
        self.role_requests.push(r);
        let decided = self.role_requests.iter().filter(|r| !r.is_open()).count();
        let mut drop = decided.saturating_sub(ROLE_REQUESTS_KEPT);
        self.role_requests.retain(|r| {
            let gone = drop > 0 && !r.is_open();
            if gone {
                drop -= 1;
            }
            !gone
        });
    }

    /// Decide open role request `id`: what it asked for.
    pub fn decide_role_request(
        &mut self,
        id: u64,
        decided: Decided,
    ) -> Result<RoleRequest, RequestError> {
        let r = self
            .role_requests
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(RequestError::NotFound)?;
        if let Some(d) = &r.decided {
            return Err(RequestError::Decided {
                allow: d.allow,
                by: d.by.clone(),
            });
        }
        r.decided = Some(decided);
        Ok(r.clone())
    }

    pub fn lead(&self) -> Option<&RoleDef> {
        self.template.lead()
    }

    pub fn role(&self, id: &str) -> Option<&RoleDef> {
        self.template.role(id)
    }

    /// The roles work can go to: every role but one whose folder was left
    /// out when the team was started.
    pub fn role_ids(&self) -> Vec<String> {
        self.roster().into_iter().map(|r| r.id).collect()
    }

    /// [`Self::role_ids`], each with its kind: what the board checks a task
    /// against.
    pub fn roster(&self) -> Vec<super::board::RoleRef> {
        self.template
            .roles
            .iter()
            .filter(|r| self.folder_of(r).is_some())
            .map(|r| super::board::RoleRef {
                own_checkout: self.own_checkout(r),
                ..r.role_ref()
            })
            .collect()
    }

    /// Whether `role` works in a checkout of its own, which holds what it has
    /// of one task: a worktree, or a copy of the project on another computer.
    pub fn own_checkout(&self, role: &RoleDef) -> bool {
        role.worktree || self.runs_elsewhere(role) && self.in_place_on(role).is_none()
    }

    /// How its board reviews a worker's finished task: the template's
    /// stages, `integration.review`, and the roles that can run.
    pub fn review_rule(&self) -> super::board::ReviewRule {
        super::board::ReviewRule {
            reviews: self.template.reviews(),
            stages: self.template.stages().to_vec(),
            roles: self.roster(),
            lead: self.lead().map(|l| l.id.clone()),
            max_rounds: self.template.max_rounds(),
            gate: self.gate_rule(),
            finish_by_user: self.template.finish_by_user(),
            leading: self.answered_by().map(|l| l.team.clone()),
            quick: self.quick,
        }
    }

    /// The team it works for, while that team's lead answers for its goals.
    pub fn answered_by(&self) -> Option<&super::links::LedBy> {
        let by = self.led_by.as_ref();
        by.filter(|l| l.plans == super::links::Plans::Lead)
    }

    /// The SHA-256 of what Mother Claude runs for it, as a person confirms
    /// it: `None` when its template has no gate and no check.
    pub fn commands_sha256(&self) -> Option<String> {
        super::computers::commands_sha256(&self.template, &self.check_machines)
    }

    /// Whether that is what was confirmed when it was started, last resumed
    /// or last changed ([`Self::gate_sha256`]).
    pub fn commands_confirmed(&self) -> bool {
        self.gate_sha256.is_some() && self.gate_sha256 == self.commands_sha256()
    }

    /// The gate and checks Mother Claude runs on its workers' finished
    /// tasks: when the template has it run them (`Template::runs_unasked`),
    /// on the tasks of each worker in a worktree of its own on this
    /// computer (elsewhere, or in a shared checkout, the lead runs them as
    /// before), each check on its folder's and classes' tasks. Once a check
    /// names a computer, or a worker may run on any of the user's, on the
    /// tasks of each worker on another computer too: at the commit it brings
    /// back (never one in place there, whose work stays there).
    pub fn gate_rule(&self) -> Option<super::board::GateRule> {
        if !self.template.runs_unasked() {
            return None;
        }
        let checks = self.template.checks();
        let roles = &self.template.roles;
        // One that was given a computer stays there, also once its team does
        // not spread any more.
        let given = |r: &RoleDef| {
            let there = self.slot(&r.id).remote;
            !r.is_chatgpt() && r.names_computer().is_none() && there.is_some_and(|s| !s.in_place)
        };
        let everywhere = checks.iter().any(|c| c.machine_spec().is_some())
            || roles.iter().any(|r| self.open_to(r).is_some() || given(r));
        let gated: Vec<&RoleDef> = roles
            .iter()
            .filter(|r| !r.lead && self.folder_of(r).is_some())
            .filter(|r| match self.runs_elsewhere(r) {
                true => everywhere && self.in_place_on(r).is_none(),
                false => r.worktree,
            })
            .collect();
        Some(super::board::GateRule {
            checks,
            computers: self.check_machines.clone(),
            roles: gated.iter().map(|r| r.id.clone()).collect(),
            folders: gated
                .iter()
                .filter_map(|r| Some((r.id.clone(), r.folder_slot()?.to_string())))
                .collect(),
        })
    }

    /// Why a role never starts in this team: its folder was left out when
    /// the team was started. `None`: it has one.
    pub fn no_folder(&self, role: &RoleDef) -> Option<String> {
        if self.folder_of(role).is_some() {
            return None;
        }
        let slot = role.folder_slot().unwrap_or_default();
        let title = self
            .template
            .folder(slot)
            .map_or(slot, |f| f.title.as_str());
        Some(format!(
            "The {} role is not part of this team: its folder ({title}) was not set when the \
             team was started.",
            role.title
        ))
    }

    /// The account a role's sessions run under: the one chosen for it when
    /// the team was started, else the team's.
    pub fn account_of(&self, role: &str) -> &str {
        self.overrides
            .get(role)
            .and_then(|o| o.account.as_deref())
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(&self.account)
    }

    /// What the user chose for `role` in this team, at its start or since: its
    /// model, its effort or both, as the role has them now. What only its
    /// template says is a default, and no choice of theirs.
    pub fn chosen_for(&self, role: &RoleDef) -> Option<RoleChoice> {
        chosen(role, self.overrides.get(&role.id)?)
    }

    /// A role session's name (`-n`, what `SendMessage` and `ListAgents`
    /// use).
    pub fn session_name(&self, role: &str) -> String {
        format!("{}/{}", self.label, role)
    }

    pub fn slot(&self, role: &str) -> RoleSlot {
        self.roles.get(role).cloned().unwrap_or_default()
    }

    /// The role a session holds in this team.
    pub fn role_of(&self, session: &str) -> Option<&str> {
        self.roles
            .iter()
            .find(|(_, s)| s.session_id.as_deref() == Some(session))
            .map(|(r, _)| r.as_str())
    }

    /// Where a role works: the folder its slot is bound to, the home folder
    /// when it names none. `None`: its slot has no folder in this team (an
    /// optional one that was left out), so the role never starts.
    pub fn folder_of(&self, role: &RoleDef) -> Option<RoleFolder> {
        folder_in(&self.project, &self.folders, role)
    }

    /// The folder on this computer a role's work belongs to: its own folder
    /// when that is here, else the home folder. It is the project the
    /// scheduler counts the role in (admission, budgets, outcomes) and the
    /// code a role that runs elsewhere on the lead's code starts from. An
    /// unknown role: the home folder.
    pub fn project_of(&self, role: &str) -> String {
        self.role(role)
            .and_then(|r| self.folder_of(r))
            .filter(|f| f.machine.is_none())
            .map(|f| f.path)
            .unwrap_or_else(|| self.project.clone())
    }

    /// The paired computer a role works on **in place** (its id): the one
    /// its own folder is on. Its session is an owned one of that computer
    /// in that folder; no code travels. `None`: its folder is on this
    /// computer, or it has none.
    pub fn in_place_on(&self, role: &RoleDef) -> Option<String> {
        self.folder_of(role).and_then(|f| f.machine)
    }

    /// Whether a role's sessions run on another computer: its folder is on
    /// one ([`Team::in_place_on`]), the role names one (`machine`: it works
    /// there on the lead's code), or it was given one when it first started,
    /// where it stays.
    pub fn runs_elsewhere(&self, role: &RoleDef) -> bool {
        let given = |s: &RoleSlot| s.remote.is_some();
        role.names_computer().is_some()
            || self.in_place_on(role).is_some()
            || self.roles.get(&role.id).is_some_and(given)
    }

    /// What the computer a role runs on must be and have, when Mother
    /// Claude chooses it as the role first starts (`launcher::place`): what
    /// the role says (`any`, `has:docker`), or nothing in particular for a
    /// worker of a team that spreads. Never for the lead, a role that names
    /// a computer, stays on this one or has its folder on one, nor one of
    /// ChatGPT's, which goes where ChatGPT is — nor one that Claude has for
    /// ChatGPT for a while ([`super::stand_in`]), whose place stays.
    pub fn open_to(&self, role: &RoleDef) -> Option<Needs> {
        let for_now = |s: &RoleSlot| s.stand_in.is_some();
        let for_now = self.roles.get(&role.id).is_some_and(for_now);
        if role.lead || role.is_chatgpt() || for_now || self.in_place_on(role).is_some() {
            return None;
        }
        let free = self.spread && role.machine_spec().is_none() && !role.stays;
        role.needs().or_else(|| free.then(Needs::default))
    }

    /// The team's other folders a role's sessions may use (`--add-dir`):
    /// its `addFolders` that are on the computer its own folder is on —
    /// `home` being the home folder, on this one. One that was left out, or
    /// is on another computer than the role's folder, is not there to add.
    pub fn added_folders(&self, role: &RoleDef) -> Vec<String> {
        let on = self.in_place_on(role);
        role.add_folders
            .iter()
            .filter_map(|id| {
                if id == super::templates::HOME_FOLDER {
                    return on.is_none().then(|| self.project.clone());
                }
                self.folders
                    .get(id)
                    .filter(|f| {
                        f.machine.as_deref().filter(|m| !m.trim().is_empty()) == on.as_deref()
                    })
                    .map(|f| f.path.clone())
            })
            .collect()
    }

    /// The folder a role's globs are relative to: its worktree, else its
    /// folder.
    pub fn base_of(&self, role: &RoleDef) -> String {
        let folder = self.project_of(&role.id);
        if !role.worktree {
            return folder;
        }
        self.slot(&role.id)
            .worktree_path
            .unwrap_or_else(|| worktree_dir(&folder, &role.id))
    }
}

/// Where a role works in a team whose home folder is `project` and whose
/// folders are `folders` ([`Team::folder_of`]; a start asks before the team
/// is made).
pub fn folder_in(
    project: &str,
    folders: &BTreeMap<String, TeamFolder>,
    role: &RoleDef,
) -> Option<RoleFolder> {
    let Some(slot) = role.folder_slot() else {
        return Some(RoleFolder {
            path: project.to_string(),
            machine: None,
            machine_name: None,
            slot: None,
        });
    };
    let f = folders.get(slot)?;
    let machine = f.machine.clone().filter(|m| !m.trim().is_empty());
    Some(RoleFolder {
        path: f.path.clone(),
        machine_name: machine.as_ref().and_then(|_| f.machine_name.clone()),
        machine,
        slot: Some(slot.to_string()),
    })
}

/// Where a role works ([`Team::folder_of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleFolder {
    /// The folder, on the computer it is on.
    pub path: String,
    /// The paired computer it is on (its id); `None`: this computer.
    pub machine: Option<String>,
    /// That computer's name when the team was started.
    pub machine_name: Option<String>,
    /// The template's slot it is; `None`: the home folder.
    pub slot: Option<String>,
}

/// Whether two folders of one team overlap: the same folder, or one inside
/// the other. Each role's globs, its sessions' place in the team and its
/// worktree are told apart by folder, so a team's folders never overlap.
pub fn folders_overlap(a: &str, b: &str) -> bool {
    use crate::claude::paths::is_within_recorded;
    is_within_recorded(a, b) || is_within_recorded(b, a)
}

/// [`folders_overlap`] for two folders of this computer: as they are
/// written, or as they resolve (one reached through a link into the other).
pub fn folders_overlap_here(a: &str, b: &str) -> bool {
    use crate::claude::paths::is_within_here;
    is_within_here(a, b) || is_within_here(b, a)
}

/// Where Claude Code puts a role's worktree (`-w <role>`: verified,
/// docs/TEAMS.md "Spike").
pub fn worktree_dir(project: &str, role: &str) -> String {
    Path::new(project)
        .join(".claude")
        .join("worktrees")
        .join(role)
        .to_string_lossy()
        .into_owned()
}

/// A session's place in a team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub team: String,
    pub project: String,
    pub role: String,
    pub lead: bool,
    pub foreign: bool,
}

/// Waiting to start: `capacity::admit` (here, or on the computer the role
/// runs on) said not now, or that computer must be updated for its task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Waiting {
    pub reasons: Vec<String>,
    pub since: i64,
    /// The "waits to start" push went out for this wait.
    pub pushed: bool,
}

/// What claiming a role's start found ([`Teams::claim_start`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartClaim {
    /// The start is the caller's: it sets [`RoleRuntime::starting`] back
    /// when it ends.
    Claimed,
    /// Another start, or a take, of the role runs.
    Starting,
    /// The team is gone, was stopped or paused, or its roles or settings
    /// changed since the caller read it (docs/TEAMS.md "Changing a running
    /// team"): read it again.
    Changed,
}

/// What changes by the second about a role.
#[derive(Debug, Clone, Default)]
pub struct RoleRuntime {
    pub waiting: Option<Waiting>,
    /// The lead was told that this role of ChatGPT's cannot go on, and what
    /// waits for it: once, until it runs again.
    pub told_lead: bool,
    pub starting: bool,
    /// The task it is about to be handed: the one its session starts for,
    /// or, on another computer, the next one while its code is on its way
    /// there. No other role takes it.
    pub handing: Option<u64>,
    pub last_error: Option<String>,
    /// No new attempt before this (epoch ms) after a failed start.
    pub retry_after: Option<i64>,
    /// When its session was last seen between turns with nothing to do.
    pub idle_since: Option<i64>,
    /// Since when its session has sat quiet ([`quiet`]) where Mother Claude
    /// looks for that: a worker holding a task that waits for nothing, the
    /// lead with moves of its own (`launcher::nudge_quiet`).
    pub quiet_since: Option<i64>,
    /// The lead's moves it was reminded of, each once
    /// ([`super::moves::Move::key`]), while they wait.
    pub reminded: BTreeSet<String>,
    /// When the lead's last reminder went.
    pub reminded_at: Option<i64>,
    /// The stall told to the phone ([`super::needs::stall`]), by its start
    /// as first seen, while it lasts: told once.
    pub stalled: Option<i64>,
    pub denials: u32,
    /// Board notices for a lead that was not running: delivered with its
    /// next start.
    pub pending_notices: Vec<String>,
    /// The computers that turned it down lately, when Mother Claude chooses
    /// its computer (`launcher::place`).
    pub turned_down: Vec<TurnedDown>,
}

impl RoleRuntime {
    /// It waits for room, for `reasons` as of `now`: the same wait as before, if
    /// it did already.
    pub fn waits_for(&mut self, reasons: Vec<String>, now: i64) -> &mut Waiting {
        let wait = self.waiting.get_or_insert_with(|| Waiting {
            since: now,
            ..Default::default()
        });
        wait.reasons = reasons;
        wait
    }
}

/// A computer a role was to start on, which did not take it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnedDown {
    /// Its id; empty for this one.
    pub machine: String,
    pub why: String,
    /// It is not asked again before this (epoch ms).
    pub until: i64,
}

/// An agent-team event an interactive session's hooks reported (observe
/// only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Observed {
    pub at: i64,
    pub session_id: String,
    pub event: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teammate: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[derive(Debug, Default)]
struct TeamsInner {
    teams: BTreeMap<String, Team>,
    runtime: HashMap<(String, String), RoleRuntime>,
    observed: VecDeque<Observed>,
    /// Roles on other computers, by binding: what was last heard of them.
    remote: HashMap<String, RemoteStatus>,
    /// Teams whose board changed since their view last went out: the
    /// loop's next pass sends it again ([`Teams::views_to_send`]).
    stale_views: BTreeSet<String>,
    /// Stopped teams whose sessions are being closed: until then each is
    /// still held to its role ([`Teams::stop`]).
    closing: BTreeSet<String>,
}

impl TeamsInner {
    /// `team`'s sessions are its roles': it runs, or they are not closed
    /// yet.
    fn holds(&self, team: &Team) -> bool {
        !team.stopped || self.closing.contains(&team.id)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct TeamsFile {
    teams: Vec<Team>,
}

/// The role a session plays ([`Teams::played_by`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Played {
    pub role: SessionRole,
    /// The permission mode the role's session starts in, when it is Mother
    /// Claude that starts it.
    pub starts_in: Option<String>,
}

/// The teams subsystem (`state.teams`).
#[derive(Debug, Default)]
pub struct Teams {
    data_dir: Option<PathBuf>,
    pub templates: TemplateStore,
    /// The templates sessions proposed, waiting for the user.
    pub proposals: super::proposals::ProposalStore,
    pub boards: BoardStore,
    /// What each team's roles and the user wrote to each other.
    pub threads: ThreadStore,
    /// The gate Mother Claude runs on workers' finished tasks: one at a
    /// time on this computer.
    pub gates: super::gate::Gates,
    /// When each team's code was last looked at for work that was merged.
    pub(crate) merges: super::merged::Looks,
    /// When each leading team's code was last looked at for a change to the
    /// files its teams share.
    pub(crate) shared_looks: super::merged::Looks,
    /// Which folders are copies of which projects.
    pub copies: super::copies::Copies,
    /// Delivered files on their way here to be played or saved.
    pub shelf: super::deliverables::Shelf,
    inner: Mutex<TeamsInner>,
    /// One start of a team at a time gets its folders ([`Teams::one_start`]).
    starts: Mutex<()>,
    /// What still needs the user, and which of it was reminded of.
    reminders: Mutex<super::needs::Reminders>,
    /// Nudges the launcher's loop (a board change, a start request).
    pub(crate) wake: std::sync::Arc<tokio::sync::Notify>,
    pub(crate) started: AtomicBool,
    /// How long a role's unanswered card waits instead of the minutes the
    /// user set, in tests ([`Self::unanswered_after_for_test`]).
    unanswered_after: Mutex<Option<std::time::Duration>>,
}

impl Teams {
    /// Load the teams, templates and boards of the app data dir (`None`:
    /// memory only, nothing touches the disk).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let mut inner = TeamsInner::default();
        if let Some(dir) = data_dir {
            if let Some(file) = crate::persist::read_json::<TeamsFile>(&dir.join("teams.json")) {
                for t in file.teams {
                    if super::templates::validate(&t.template).ok() {
                        inner.teams.insert(t.id.clone(), t);
                    } else {
                        tracing::warn!(team = %t.id, "a saved team's template does not validate; skipped");
                    }
                }
            }
        }
        Self {
            data_dir: data_dir.map(Path::to_path_buf),
            templates: TemplateStore::load(data_dir),
            proposals: super::proposals::ProposalStore::load(data_dir),
            boards: BoardStore::new(data_dir),
            threads: ThreadStore::new(data_dir),
            gates: super::gate::Gates::default(),
            merges: super::merged::Looks::default(),
            shared_looks: super::merged::Looks::default(),
            copies: super::copies::Copies::load(data_dir),
            shelf: super::deliverables::Shelf::default(),
            inner: Mutex::new(inner),
            starts: Mutex::default(),
            reminders: Mutex::default(),
            wake: std::sync::Arc::new(tokio::sync::Notify::new()),
            started: AtomicBool::new(false),
            unanswered_after: Mutex::default(),
        }
    }

    /// How long the card of a role that runs without permission prompts
    /// waits for an answer (`unanswered`): `minutes`.
    pub(crate) fn unanswered_wait(&self, minutes: u32) -> std::time::Duration {
        let named = *self
            .unanswered_after
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        named.unwrap_or_else(|| std::time::Duration::from_secs(u64::from(minutes) * 60))
    }

    /// A test does not wait minutes for nobody.
    pub fn unanswered_after_for_test(&self, after: std::time::Duration) {
        *self
            .unanswered_after
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(after);
    }

    /// Held from the last look whether a new team's folders are free until
    /// the team is there ([`Self::insert`]), with nothing awaited between.
    pub fn one_start(&self) -> MutexGuard<'_, ()> {
        self.starts.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn lock(&self) -> MutexGuard<'_, TeamsInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The app data dir (where agent definition files go), if any.
    pub fn data_dir(&self) -> Option<&Path> {
        self.data_dir.as_deref()
    }

    fn save(&self, inner: &TeamsInner) {
        let Some(dir) = &self.data_dir else {
            return;
        };
        let file = TeamsFile {
            teams: inner.teams.values().cloned().collect(),
        };
        if let Err(e) = crate::persist::write_json_private(&dir.join("teams.json"), &file) {
            tracing::warn!(error = %e, "could not save the teams");
        }
    }

    /// Wake the launcher's loop.
    pub fn nudge(&self) {
        self.wake.notify_one();
    }

    /// Whether something woke the loop since this was last asked (tests).
    #[doc(hidden)]
    pub async fn was_nudged_for_test(&self) -> bool {
        let woken = self.wake.notified();
        tokio::time::timeout(std::time::Duration::ZERO, woken)
            .await
            .is_ok()
    }

    /// Team `id`'s board changed: what its view says of the board (its
    /// counts, what needs the user) goes out again at the loop's next pass,
    /// once for every change since.
    pub fn view_changed(&self, id: &str) {
        self.lock().stale_views.insert(id.to_string());
        self.nudge();
    }

    /// The teams whose view is to go out again ([`Teams::view_changed`]),
    /// taken.
    pub fn views_to_send(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().stale_views)
            .into_iter()
            .collect()
    }

    pub fn all(&self) -> Vec<Team> {
        self.lock().teams.values().cloned().collect()
    }

    /// The sessions that hold a role in a team that is not stopped: its
    /// launcher starts, stops and resumes them (`claude::restarts` never
    /// marks one).
    pub fn held_sessions(&self) -> std::collections::HashSet<String> {
        self.lock()
            .teams
            .values()
            .filter(|t| !t.stopped)
            .flat_map(|t| t.roles.values().filter_map(|s| s.session_id.clone()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<Team> {
        self.lock().teams.get(id).cloned()
    }

    /// Team `id` is paused (docs/TEAMS.md "Pausing a team"), as it is now.
    pub fn is_paused(&self, id: &str) -> bool {
        self.lock()
            .teams
            .get(id)
            .is_some_and(|t| t.paused.is_some())
    }

    /// The team of a project (one per project).
    pub fn for_project(&self, project: &str) -> Option<Team> {
        self.lock()
            .teams
            .values()
            .find(|t| crate::claude::paths::same_path(&t.project, project))
            .cloned()
    }

    /// A team that works in `folder` already: its home folder, or one of
    /// its folders on this computer. A folder is in one team at a time (the
    /// capacity queue and the `worktree-<role>` branches are per folder).
    pub fn using_folder(&self, folder: &str) -> Option<Team> {
        // As recorded, or as the two resolve (one a link to the other).
        let same = |other: &str| {
            crate::claude::paths::same_path(other, folder)
                || crate::claude::paths::same_dir(Path::new(other), Path::new(folder))
        };
        self.lock()
            .teams
            .values()
            .find(|t| {
                same(&t.project)
                    || t.folders
                        .values()
                        .any(|f| f.machine.is_none() && same(&f.path))
            })
            .cloned()
    }

    /// A team that works in `folder` on the paired computer `machine`
    /// already (its id): one of its folders there. Recorded paths, compared
    /// as that computer writes them.
    pub fn using_folder_on(&self, machine: &str, folder: &str) -> Option<Team> {
        self.lock()
            .teams
            .values()
            .find(|t| {
                t.folders.values().any(|f| {
                    f.machine.as_deref() == Some(machine)
                        && crate::claude::paths::same_path(&f.path, folder)
                })
            })
            .cloned()
    }

    /// Add a team (the caller checked everything).
    pub fn insert(&self, team: Team) {
        let mut inner = self.lock();
        inner.teams.insert(team.id.clone(), team);
        self.save(&inner);
    }

    /// Forget a team (its board stays with the project), and the role
    /// definitions its launches wrote (`<data dir>/teams/<id>/`).
    pub fn remove(&self, id: &str) -> Option<Team> {
        let mut inner = self.lock();
        let out = inner.teams.remove(id);
        inner.runtime.retain(|(t, _), _| t != id);
        self.save(&inner);
        drop(inner);
        if let (Some(_), Some(dir)) = (&out, &self.data_dir) {
            if is_team_id(id) {
                match std::fs::remove_dir_all(dir.join("teams").join(id)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        tracing::warn!(team = %id, error = %e, "could not remove the team's role definitions");
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Change a team and save it; `None` when there is no such team.
    pub fn update<R>(&self, id: &str, f: impl FnOnce(&mut Team) -> R) -> Option<R> {
        let mut inner = self.lock();
        let team = inner.teams.get_mut(id)?;
        let out = f(team);
        self.save(&inner);
        Some(out)
    }

    /// [`Self::update`] for a change of a team's roles or settings: `f`
    /// also sees which roles are starting (`starting(role)`), under the
    /// same lock as [`Self::claim_start`], so no start claims a role
    /// between that look and the change.
    pub fn edit<R>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Team, &dyn Fn(&str) -> bool) -> R,
    ) -> Option<R> {
        let mut inner = self.lock();
        let out = {
            let TeamsInner { teams, runtime, .. } = &mut *inner;
            let team = teams.get_mut(id)?;
            let starting = |role: &str| {
                runtime
                    .get(&(id.to_string(), role.to_string()))
                    .is_some_and(|r| r.starting)
            };
            f(team, &starting)
        };
        self.save(&inner);
        Some(out)
    }

    /// Claim the start of `role` (or its take by a session) for team
    /// `seen` as the caller read it: refused while another start or take
    /// of it runs, and when the team was stopped or paused, or its roles or
    /// settings changed, since `seen` was read — the start would run the
    /// role as it was. Under the lock [`Self::edit`] takes. `task`: the one
    /// it starts for, which no other role is given meanwhile.
    pub fn claim_start(&self, seen: &Team, role: &str, task: Option<u64>) -> StartClaim {
        let mut inner = self.lock();
        let same = inner.teams.get(&seen.id).is_some_and(|t| {
            (t.stopped, t.paused.is_some()) == (seen.stopped, seen.paused.is_some())
                && t.template == seen.template
                && t.overrides == seen.overrides
        });
        if !same {
            return StartClaim::Changed;
        }
        let rt = inner
            .runtime
            .entry((seen.id.clone(), role.to_string()))
            .or_default();
        if rt.starting {
            return StartClaim::Starting;
        }
        rt.starting = true;
        rt.handing = task;
        StartClaim::Claimed
    }

    /// Forget a role's runtime state (it was removed from its team).
    pub fn forget_runtime(&self, team: &str, role: &str) {
        self.lock()
            .runtime
            .remove(&(team.to_string(), role.to_string()));
    }

    /// A role's runtime state.
    pub fn runtime(&self, team: &str, role: &str) -> RoleRuntime {
        self.lock()
            .runtime
            .get(&(team.to_string(), role.to_string()))
            .cloned()
            .unwrap_or_default()
    }

    /// What still needs the user, as far as its reminders go
    /// ([`super::needs::Reminders`]).
    pub fn reminders<R>(&self, f: impl FnOnce(&mut super::needs::Reminders) -> R) -> R {
        f(&mut self.reminders.lock().unwrap_or_else(|p| p.into_inner()))
    }

    /// Change a role's runtime state.
    pub fn with_runtime<R>(
        &self,
        team: &str,
        role: &str,
        f: impl FnOnce(&mut RoleRuntime) -> R,
    ) -> R {
        let mut inner = self.lock();
        f(inner
            .runtime
            .entry((team.to_string(), role.to_string()))
            .or_default())
    }

    /// The project label a new team on `project` gets: its folder's name,
    /// made safe for a session name, unique among the teams.
    pub fn new_label(&self, project: &str) -> String {
        let base = label_of(project);
        let inner = self.lock();
        let taken = |l: &str| {
            inner
                .teams
                .values()
                .any(|t| t.label == l && !crate::claude::paths::same_path(&t.project, project))
        };
        if !taken(&base) {
            return base;
        }
        let hash = super::board::board_key(project);
        format!("{base}-{}", &hash[..4])
    }

    /// Where a session sits in a team, if anywhere.
    pub fn binding(&self, session: &str) -> Option<Binding> {
        let inner = self.lock();
        for team in inner.teams.values() {
            if let Some(role) = team.role_of(session) {
                let slot = team.slot(role);
                return Some(Binding {
                    team: team.id.clone(),
                    project: team.project.clone(),
                    role: role.to_string(),
                    lead: team.role(role).is_some_and(|r| r.lead),
                    foreign: slot.foreign,
                });
            }
        }
        None
    }

    /// `team` stops: the loop starts nothing for it from here on. Its
    /// sessions stay its roles', with their guard, until each is closed
    /// ([`Self::closed`]).
    pub fn stop(&self, team: &str) {
        self.lock().closing.insert(team.to_string());
        self.update(team, |t| t.stopped = true);
    }

    /// Every session of the stopped `team` is closed.
    pub fn closed(&self, team: &str) {
        self.lock().closing.remove(team);
    }

    /// Where the role of ChatGPT's conversation `session` is while Claude has it
    /// for now, in a team that runs: its session, once it has one, and until when.
    pub fn went_on(&self, session: &str) -> Option<WentOn> {
        let inner = self.lock();
        let running = inner.teams.values().filter(|t| !t.stopped);
        let mut slots = running.flat_map(|t| t.roles.values());
        slots.find_map(|s| {
            let was = s.stand_in.as_ref()?;
            (was.conversation() == Some(session)).then(|| WentOn {
                session: s.claudes().unwrap_or_default().to_string(),
                at: was.since,
                until: was.until,
                ..Default::default()
            })
        })
    }

    /// The running team and the role of a session Mother Claude started here
    /// for one: never a session started elsewhere that took a role, nor one
    /// of a role that runs on another computer.
    pub fn owned_role(&self, session: &str) -> Option<(Team, String)> {
        let inner = self.lock();
        let ours = |t: &&Team| {
            let slot = t.role_of(session).map(|r| t.slot(r));
            inner.holds(t) && slot.is_some_and(|s| !s.foreign && s.remote.is_none())
        };
        let team = inner.teams.values().find(ours)?;
        Some((team.clone(), team.role_of(session)?.to_string()))
    }

    /// `session` goes on under `account` from now on (`claude::switch`): only
    /// that account can resume its conversation, so its role's slot says so.
    pub fn ran_under(&self, session: &str, account: &str) {
        let Some((team, role)) = self.owned_role(session) else {
            return;
        };
        self.update(&team.id, |t| {
            if let Some(slot) = t.roles.get_mut(&role) {
                slot.account = Some(account.to_string());
            }
        });
    }

    /// The running team and the role of a session here, whoever started it:
    /// never one of a role that runs on another computer.
    pub fn role_here(&self, session: &str) -> Option<(Team, String)> {
        let inner = self.lock();
        let here = |t: &&Team| {
            let slot = t.role_of(session).map(|r| t.slot(r));
            inner.holds(t) && slot.is_some_and(|s| s.remote.is_none())
        };
        let team = inner.teams.values().find(here)?;
        Some((team.clone(), team.role_of(session)?.to_string()))
    }

    /// The role `session` plays in a team that runs here, for the session
    /// list ([`Teams::role_here`], without a copy of the whole team). None for
    /// one started elsewhere that took a role: it goes on as any session does
    /// once it has ended, and its settings are its own.
    pub fn played_by(&self, session: &str) -> Option<Played> {
        let inner = self.lock();
        let mut teams = inner.teams.values().filter(|t| !t.stopped);
        teams.find_map(|t| {
            let role = t.role(t.role_of(session)?)?;
            let slot = t.roles.get(&role.id)?;
            if slot.remote.is_some() || slot.foreign {
                return None;
            }
            Some(Played {
                role: SessionRole {
                    team: t.id.clone(),
                    label: t.label.clone(),
                    role: role.id.clone(),
                    title: role.title.clone(),
                },
                starts_in: (!role.is_chatgpt()).then(|| role.mode().to_string()),
            })
        })
    }

    /// The sessions the roles of running teams have here.
    pub fn running_sessions(&self) -> std::collections::HashSet<String> {
        let inner = self.lock();
        let teams = inner.teams.values().filter(|t| !t.stopped);
        teams
            .flat_map(|t| t.roles.values())
            .filter(|s| s.remote.is_none() && s.stopped_at.is_none())
            .filter_map(|s| s.session_id.clone())
            .collect()
    }

    /// What the guard holds a session to (a role session of a running
    /// team whose role limits anything). A stopped team's sessions are not
    /// held once they are closed: one continued by hand is the user's again.
    pub fn guard_rule(&self, session: &str) -> Option<Rule> {
        let inner = self.lock();
        let team = inner
            .teams
            .values()
            .filter(|t| inner.holds(t))
            .find(|t| t.role_of(session).is_some())?;
        let role = team.role(team.role_of(session)?)?;
        let rule = Rule {
            team: team.id.clone(),
            role: role.id.clone(),
            role_title: role.title.clone(),
            base: team.base_of(role),
            own_copy: role.worktree,
            globs: role.paths.clone(),
            owns: team.owned_by(role).to_vec(),
            read_only: role.read_only,
            lead_name: team
                .lead()
                .filter(|l| l.id != role.id)
                .map(|l| team.session_name(&l.id)),
            leading: team
                .led_by
                .as_ref()
                .filter(|_| role.lead)
                .map(|l| l.label.clone()),
        };
        rule.limits().then_some(rule)
    }

    /// Count a guard denial on a role.
    pub fn note_denial(&self, team: &str, role: &str) {
        self.with_runtime(team, role, |r| r.denials += 1);
    }

    /// What was last heard of a role on another computer (by binding).
    pub fn remote_status(&self, binding: &str) -> Option<RemoteStatus> {
        self.lock().remote.get(binding).cloned()
    }

    /// Change what is known of a role on another computer.
    pub fn set_remote_status(&self, binding: &str, f: impl FnOnce(&mut RemoteStatus)) {
        let mut inner = self.lock();
        f(inner.remote.entry(binding.to_string()).or_default());
    }

    /// Forget a role on another computer (its team is gone).
    pub fn forget_remote_status(&self, binding: &str) {
        self.lock().remote.remove(binding);
    }

    /// Record an agent-team event from an interactive session.
    pub fn observe(&self, ev: Observed) {
        let mut inner = self.lock();
        inner.observed.push_back(ev);
        while inner.observed.len() > OBSERVED_KEPT {
            inner.observed.pop_front();
        }
    }

    /// The agent-team events observed, newest last.
    pub fn observed(&self) -> Vec<Observed> {
        self.lock().observed.iter().cloned().collect()
    }

    /// Bind a session to a role (a launch, a fork, a "take role"); the
    /// role's previous session is remembered.
    pub fn bind(&self, team: &str, role: &str, session: &str, foreign: bool, now: i64) {
        self.update(team, |t| {
            let slot = t.roles.entry(role.to_string()).or_default();
            if let Some(old) = slot.session_id.take().filter(|o| o != session) {
                slot.previous.push(old);
                if slot.previous.len() > PREVIOUS_KEPT {
                    let excess = slot.previous.len() - PREVIOUS_KEPT;
                    slot.previous.drain(..excess);
                }
            }
            slot.session_id = Some(session.to_string());
            slot.note_stands_in();
            slot.foreign = foreign;
            slot.started_at = Some(now);
            slot.stopped_at = None;
            slot.rests = false;
        });
    }
}

/// A folder's name as a session name shows it: letters, digits, `.`, `_`
/// and `-` (others become `-`), at most 40, never starting with `-`.
pub fn label_of(project: &str) -> String {
    let name = crate::claude::paths::last_component(project).unwrap_or("project");
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    while out.starts_with(['-', '.']) {
        out.remove(0);
    }
    if out.is_empty() {
        "project".to_string()
    } else {
        out
    }
}

/// A new team id.
pub fn new_team_id() -> String {
    format!("tm_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
}

/// Whether a string is a team id.
pub fn is_team_id(s: &str) -> bool {
    s.len() == 15
        && s.starts_with("tm_")
        && s[3..]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

// ─────────────────────────────── views ───────────────────────────────

/// A role's state as the Teams page shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RoleState {
    NotStarted,
    /// In the queue: capacity said not now (see the reasons).
    Waiting,
    Starting,
    /// A turn runs.
    Running,
    /// Its session is up, between turns.
    Idle,
    /// Its session ended (it resumes when there is work).
    Stopped,
}

/// One role of a team, for the Teams page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleView {
    pub id: String,
    pub title: String,
    pub lead: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Who runs it; absent: Claude.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// Claude has it for now, as ChatGPT's plan is used up: since when, and
    /// until when as far as that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stand_in: Option<StandInView>,
    pub state: RoleState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub session_name: String,
    pub foreign: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_reason: Option<String>,
    /// What the user chose for it in this team ([`Team::chosen_for`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<RoleChoice>,
    pub permission_mode: String,
    pub worktree: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree_path: Option<String>,
    pub paths: Vec<String>,
    pub read_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    /// The budget goes to its sessions (`--max-budget-usd`): the account
    /// pays per token.
    pub budget_applied: bool,
    pub autostart: bool,
    pub classes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wait_reasons: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_since: Option<i64>,
    /// The task its session holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_task: Option<u64>,
    /// The task its running session is about to be handed, while that
    /// task's code is on its way to the computer it runs on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handing: Option<u64>,
    /// Tasks waiting for it.
    pub queued_tasks: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub guard_denials: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_at: Option<i64>,
    /// The lead's: it had nothing to do, and starts again at its next move
    /// ([`RoleSlot::rests`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub rests: bool,
    /// It runs on another computer (its role names one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<RoleMachine>,
    /// What its computer must be and have (`any`, `has:docker`), when
    /// Mother Claude chooses it, and why the one it runs on was chosen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wants: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placed: Option<String>,
    /// The folder slot it works in (absent: the home folder), and why it
    /// never starts when that folder was left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_folder: Option<String>,
    /// The account its sessions run under, when that is not the team's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// How a pause holds its session: `pausing` (until its safe moment),
    /// `paused` (`stopped`, `held`: what the pause stopped of it, a
    /// scheduled run it holds), or `told` (its team is paused and it was
    /// told to stop: Mother Claude can't pause it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
    /// Since when its session has sat quiet with something of its own to
    /// do: a task it holds, the lead's own moves (`launcher::nudge_quiet`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet_since: Option<i64>,
    /// Since when its session, in a turn, has given no sign of life
    /// ([`runner::silent_since`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub silent_since: Option<i64>,
    /// The other sessions it asked something and waits for (`session_ask`), here
    /// or on the computer it runs on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub awaits: Vec<Awaited>,
}

/// Since when Claude has a role of ChatGPT's, and until when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StandInView {
    pub since: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

/// A paused team, for the Teams page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PauseView {
    pub since: i64,
    pub by: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub now: bool,
    /// With its whole application ([`TeamPause::whole`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// The roles whose session still runs until its safe moment.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pausing: Vec<String>,
}

/// One of a team's folders besides its home folder, for the Teams page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub optional: bool,
    /// Where it is; absent: left out when the team was started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The paired computer it is on (its id and name); absent: this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
}

/// Where a role on another computer runs, for the Teams page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleMachine {
    /// What the role names (`DESKTOP-PC`, `os:windows`); empty for a role
    /// that names none and works in place.
    pub spec: String,
    /// The computer it runs on, once it started there: its id, name and OS.
    /// In place they are known from the start: its folder's computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// Its worktree there. In place: the folder its session runs in (the
    /// team's folder there, or the role's worktree in it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// It works in place, in a folder of that computer the team names: its
    /// work stays there and no branch comes back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_place: bool,
    /// The branch its work became here, and why the last one did not move
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_note: Option<String>,
    /// Why its worktree kept its own work at its last start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept_note: Option<String>,
    /// That computer did not answer the last time.
    pub unreachable: bool,
}

/// A team, for the Teams page.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamView {
    pub id: String,
    pub project: String,
    /// The project its folder is a copy of ([`super::copies`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    /// The team it works for, and the teams it leads ([`super::links`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub led_by: Option<super::links::LedByView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub leads: Vec<super::links::TeamName>,
    /// The sessions its roles may ask ([`super::sources`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<super::sources::Source>,
    /// How many tools of other apps its template names, and how many of
    /// them run without a card ([`super::outside`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outside_tools: Option<super::outside::Count>,
    /// Its user wants a first version soon ([`Team::quick`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quick: bool,
    /// Its roles in Bypass permissions are never asked ([`Team::unasked`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    /// Its workers spread over the user's computers ([`Team::spread`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spread: bool,
    pub label: String,
    pub template_id: String,
    pub template_name: String,
    pub account: String,
    pub stopped: bool,
    pub created_at: i64,
    pub integration: Integration,
    pub idle_stop_minutes: u32,
    pub reviews: bool,
    /// What waits for whose approval: a goal's plan, the lead's or the
    /// user's.
    pub approvals: Approvals,
    pub roles: Vec<RoleView>,
    /// The folders its template names besides the home folder (`project`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderView>,
    pub counts: BTreeMap<&'static str, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief: Option<String>,
    /// The goal the brief became.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brief_goal: Option<u64>,
    /// The roles its lead asked for that wait for the user, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub role_requests: Vec<RoleRequest>,
    /// The teams its lead asked for that wait for the user, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_requests: Vec<super::links::TeamRequest>,
    /// The teams its template names, each with the one that fills it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub team_slots: Vec<super::links::SlotView>,
    /// What it waits for from the user, oldest first (docs/TEAMS.md "What
    /// needs you"): computed, never stored; nothing while it is stopped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<super::needs::Need>,
    /// Paused (docs/TEAMS.md "Pausing a team").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<PauseView>,
    /// The tasks it files on a schedule, each as it stands (docs/TEAMS.md
    /// "Routines"; `GET …/routines` has their whole tasks).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub routines: Vec<super::routines::RoutineView>,
    /// Where its checks that name a computer run, in their order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub check_machines: Vec<super::computers::CheckPlace>,
}

/// A team's folders as the Teams page shows them: every slot of its
/// template, with where it is.
pub fn folder_views(state: &AppState, team: &Team) -> Vec<FolderView> {
    team.template
        .folders
        .iter()
        .map(|slot| {
            let bound = team.folders.get(&slot.id);
            let machine = bound.and_then(|f| f.machine.clone());
            FolderView {
                id: slot.id.clone(),
                title: slot.title.clone(),
                description: slot.description.clone(),
                optional: slot.optional,
                path: bound.map(|f| f.path.clone()),
                machine_name: machine
                    .as_deref()
                    .map(|m| crate::machines::peer_name(state, m)),
                machine,
            }
        })
        .collect()
}

/// Whether a role session is alive, and whether it is in a turn. A role on
/// another computer: as that computer last said.
pub(crate) async fn liveness(state: &AppState, slot: &RoleSlot) -> (bool, bool) {
    let Some(id) = slot.session_id.as_deref() else {
        return (false, false);
    };
    if let Some(r) = &slot.remote {
        return state
            .teams
            .remote_status(&r.binding)
            .filter(|s| s.alive && s.session.as_deref() == Some(id))
            .map(|s| (true, s.busy))
            .unwrap_or((false, false));
    }
    if slot.foreign {
        return match state.find_session(id).await {
            Some(s) if s.live => {
                use crate::claude::model::SessionStatus as S;
                (
                    true,
                    matches!(s.status, S::Working | S::Waiting | S::Starting),
                )
            }
            _ => (false, false),
        };
    }
    match runner::busy(state, id) {
        Some(busy) => (true, busy),
        None => (false, false),
    }
}

/// Whether a role's session sits quiet: between turns as the session list
/// means it (idle, never background: no background agent, workflow or
/// shell runs, no wakeup or cron job will resume it), no pause holds it and
/// nothing in it waits for an answer. `None`: Mother Claude cannot tell — a
/// foreign session (a person's own, never asked), a role on a computer that
/// does not say or did not answer.
pub(crate) async fn quiet(state: &AppState, slot: &RoleSlot) -> Option<bool> {
    let id = slot.session_id.as_deref()?;
    if let Some(r) = &slot.remote {
        return state
            .teams
            .remote_status(&r.binding)
            .filter(|s| s.alive && !s.unreachable && s.session.as_deref() == Some(id))
            .and_then(|s| s.quiet.map(|q| q && !s.busy && !s.paused));
    }
    if slot.foreign {
        return None;
    }
    Some(runner::quiet(state, id).await)
}

/// [`runner::silent_since`] for a role's session: here, or as its computer last
/// said. Never a foreign session's: Mother Claude does not read its turns.
pub(crate) async fn role_silent_since(state: &AppState, slot: &RoleSlot) -> Option<i64> {
    let id = slot.session_id.as_deref()?;
    if let Some(r) = &slot.remote {
        return state
            .teams
            .remote_status(&r.binding)
            .filter(|s| s.alive && !s.unreachable && s.session.as_deref() == Some(id))
            .filter(|s| s.busy && !s.paused)
            .and_then(|s| s.silent_since);
    }
    if slot.foreign {
        return None;
    }
    runner::silent_since(state, id).await
}

/// A team's view (its roles' states, the board's counts).
pub async fn view(state: &AppState, team: &Team) -> TeamView {
    let (counts, tasks, goals) = state.teams.boards.read(&team.project, |b| {
        (b.counts(), b.tasks.clone(), b.goals.clone())
    });
    let moves = super::moves::all(state, team);
    let set_up = team.as_set_up();
    let mut roles = Vec::new();
    for role in &team.template.roles {
        let slot = team.slot(&role.id);
        let rt = state.teams.runtime(&team.id, &role.id);
        let (alive, busy) = liveness(state, &slot).await;
        let role_state = if alive {
            if busy {
                RoleState::Running
            } else {
                RoleState::Idle
            }
        } else if rt.starting {
            RoleState::Starting
        } else if rt.waiting.is_some() {
            RoleState::Waiting
        } else if slot.session_id.is_some() {
            RoleState::Stopped
        } else {
            RoleState::NotStarted
        };
        // What it works on, else what it keeps set aside.
        let current = slot.session_id.as_deref().and_then(|sid| {
            let kept = || {
                let mut its = tasks.iter().filter(|t| t.status.held());
                its.find(|t| t.claimed_by.as_deref() == Some(sid))
            };
            super::board::held_of(&tasks, sid)
                .or_else(kept)
                .map(|t| t.id)
        });
        let silent = match alive && busy {
            true => role_silent_since(state, &slot).await,
            false => None,
        };
        // Its own, and those for its kind that no role took yet.
        let me = role.role_ref();
        let queued = tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Todo && t.is_for(&me))
            .count();
        // What it runs: the live session's model when it is up.
        let live_model = slot
            .session_id
            .as_deref()
            .and_then(|sid| runner::model(state, sid));
        let chosen = team.chosen_for(role);
        // A role on another computer: where, and what was last heard of it.
        let heard = slot
            .remote
            .as_ref()
            .and_then(|r| state.teams.remote_status(&r.binding));
        // In place: the computer is the one its folder is on, known before
        // its first start.
        let there = team.folder_of(role).filter(|f| f.machine.is_some());
        let machine = team.runs_elsewhere(role).then(|| {
            let r = slot.remote.as_ref();
            let id = r
                .map(|r| r.machine.clone())
                .or_else(|| there.as_ref().and_then(|f| f.machine.clone()));
            RoleMachine {
                spec: role.machine_spec().unwrap_or_default().to_string(),
                name: id.as_deref().map(|m| crate::machines::peer_name(state, m)),
                id,
                os: r.map(|r| r.os.clone()).filter(|o| !o.is_empty()),
                folder: r
                    .map(|r| r.folder.clone())
                    .filter(|f| !f.is_empty())
                    .or_else(|| there.as_ref().map(|f| f.path.clone())),
                in_place: there.is_some(),
                branch: r.and_then(|r| r.branch.clone()),
                branch_note: r.and_then(|r| r.branch_note.clone()),
                kept_note: heard.as_ref().and_then(|h| h.kept_note.clone()),
                unreachable: heard.as_ref().is_some_and(|h| h.unreachable),
            }
        });
        let remote_denials = heard.as_ref().map(|h| h.denials).unwrap_or(0);
        // How a pause holds its session: here as the guard says, elsewhere
        // as that computer last said; one the team's pause only told.
        let paused = match (&slot.remote, slot.session_id.as_deref()) {
            _ if !alive => None,
            (Some(_), _) => heard
                .as_ref()
                .filter(|h| h.paused)
                .map(|_| "paused".to_string()),
            (None, Some(sid)) => runner::paused(state, sid).map(|p| match p.state.as_str() {
                "pausing" => p.state,
                _ => "paused".to_string(),
            }),
            (None, None) => None,
        }
        .or_else(|| {
            team.paused
                .as_ref()
                .and_then(|p| p.roles.get(&role.id))
                .filter(|r| r.told && slot.session_id.as_deref() == Some(r.session.as_str()))
                .map(|_| "told".to_string())
        });
        roles.push(RoleView {
            id: role.id.clone(),
            title: role.title.clone(),
            lead: role.lead,
            kind: role.kind_name().map(str::to_string),
            description: role.description.clone(),
            assistant: role.assistant,
            stand_in: slot.stand_in.as_ref().map(|s| StandInView {
                since: s.since,
                until: s.until,
            }),
            state: role_state,
            session_id: slot.session_id.clone(),
            session_name: team.session_name(&role.id),
            foreign: slot.foreign,
            // (One that never ran: what is chosen for it. Its template's
            // default is none until a task finds no rule for its kind.)
            model: live_model
                .or_else(|| slot.model.as_ref().map(|m| m.model.clone()))
                .or_else(|| chosen.as_ref()?.model.clone())
                .or_else(|| role.model.clone().filter(|_| role.is_chatgpt())),
            effort: match &slot.model {
                Some(m) => m.effort.clone(),
                None => (chosen.as_ref().and_then(|c| c.effort.clone()))
                    .or_else(|| role.effort.clone().filter(|_| role.is_chatgpt())),
            },
            model_reason: slot.model_reason.clone(),
            // (Of one Claude has for a while: what is chosen for the role, not how
            // Claude goes on with it.)
            chosen: match &slot.stand_in {
                Some(_) => set_up.role(&role.id).and_then(|r| set_up.chosen_for(r)),
                None => chosen,
            },
            permission_mode: role.mode().to_string(),
            // On the lead's code elsewhere it always has a worktree of its
            // own; in place only when the role asks for one (Claude Code
            // makes it there at its first start).
            worktree: role.worktree || machine.as_ref().is_some_and(|m| !m.in_place),
            worktree_path: match &machine {
                Some(m) if m.in_place => slot
                    .remote
                    .as_ref()
                    .filter(|r| role.worktree && !r.folder.is_empty())
                    .map(|r| r.folder.clone()),
                Some(m) => m.folder.clone(),
                None => role.worktree.then(|| team.base_of(role)),
            },
            paths: role.paths.clone(),
            read_only: role.read_only,
            budget_usd: super::launcher::session_budget(state, team, role).or(role.budget_usd),
            budget_applied: super::launcher::session_budget(state, team, role).is_some(),
            autostart: role.autostart,
            classes: role.classes.clone(),
            wait_reasons: rt
                .waiting
                .as_ref()
                .map(|w| w.reasons.clone())
                .unwrap_or_default(),
            waiting_since: rt.waiting.as_ref().map(|w| w.since),
            current_task: current,
            handing: rt.handing.filter(|_| alive),
            queued_tasks: queued,
            last_error: rt.last_error.clone(),
            guard_denials: rt.denials + remote_denials,
            started_at: slot.started_at,
            stopped_at: slot.stopped_at,
            rests: slot.rests && !alive,
            machine,
            wants: team
                .open_to(role)
                .map(|_| role.machine_spec().unwrap_or(choice::ANY).to_string()),
            placed: slot.placed.clone(),
            folder: role.folder_slot().map(str::to_string),
            no_folder: team.no_folder(role),
            account: Some(team.account_of(&role.id))
                .filter(|a| *a != team.account)
                .map(str::to_string),
            paused,
            quiet_since: rt.quiet_since.filter(|_| alive && !busy),
            silent_since: silent,
            awaits: match (&slot.remote, slot.session_id.as_deref()) {
                (Some(_), _) => heard
                    .filter(|h| !h.unreachable && !h.gone)
                    .map(|h| h.awaits)
                    .unwrap_or_default(),
                (None, Some(sid)) => state.mcp.asks().awaited(sid),
                (None, None) => Vec::new(),
            },
        });
    }
    // What it waits for from the user (a stopped team: nothing).
    let needs = if team.stopped {
        Vec::new()
    } else {
        // Each role's own moves, oldest first: what it stalls on.
        let own: Vec<Vec<super::moves::Move>> = roles
            .iter()
            .map(|r| {
                moves
                    .iter()
                    .filter(|m| m.is_for(&r.id, r.lead))
                    .cloned()
                    .collect()
            })
            .collect();
        let facts: Vec<super::needs::RoleFacts<'_>> = roles
            .iter()
            .zip(&own)
            .map(|(r, m)| super::needs::RoleFacts::from(r).with_moves(m))
            .collect();
        let mut needs = super::needs::of(
            &super::links::led_now(state, team),
            &goals,
            &tasks,
            &facts,
            &super::budget::states(state),
            crate::claude::registry::now_ms(),
        );
        needs.extend(super::links::needs_of(state, team));
        needs
    };
    let paused = team.paused.as_ref().map(|p| PauseView {
        since: p.at,
        by: p.by.clone(),
        now: p.now,
        whole: p.whole,
        pausing: roles
            .iter()
            .filter(|r| r.paused.as_deref() == Some("pausing"))
            .map(|r| r.id.clone())
            .collect(),
    });
    let (led_by, leads) = super::links::view_of(state, team);
    TeamView {
        id: team.id.clone(),
        project: team.project.clone(),
        copy_of: state.teams.copies.of(&team.project),
        led_by,
        leads,
        sources: team.sources.clone(),
        outside_tools: super::outside::count(team),
        spread: team.spread,
        quick: team.quick,
        unasked: team.unasked,
        label: team.label.clone(),
        template_id: team.template_id.clone(),
        template_name: team.template.name.clone(),
        account: team.account.clone(),
        stopped: team.stopped,
        created_at: team.created_at,
        integration: team.template.integration.clone(),
        idle_stop_minutes: team.template.idle_stop_minutes(),
        reviews: team.template.reviews(),
        approvals: team.template.approvals.clone(),
        roles,
        folders: folder_views(state, team),
        counts,
        brief: team.brief.clone(),
        brief_goal: team.brief_goal,
        role_requests: team.open_role_requests().cloned().collect(),
        team_requests: team.open_team_requests().cloned().collect(),
        team_slots: super::links::slots_of(state, team),
        needs,
        paused,
        routines: team
            .routines
            .iter()
            .map(super::routines::Routine::view)
            .collect(),
        check_machines: super::computers::places(state, &team.template, &team.check_machines),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(project: &str) -> Team {
        let template = super::super::templates::builtins().remove(0);
        Team {
            id: new_team_id(),
            project: project.into(),
            label: label_of(project),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: BTreeMap::new(),
            folders: BTreeMap::new(),
            created_at: 1,
            stopped: false,
            starter: Starter::default(),
            roles: BTreeMap::new(),
            brief: None,
            brief_goal: None,
            gate_sha256: None,
            check_machines: Default::default(),
            role_requests: Vec::new(),
            team_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
            led_by: None,
            sources: Vec::new(),
            allowed_tools: Vec::new(),
            spread: false,
            quick: false,
            unasked: false,
            extra: BTreeMap::new(),
        }
    }

    /// A session is shown as a role's when Mother Claude starts it for the role:
    /// one that took it elsewhere goes on as any other once it has ended.
    #[test]
    fn a_session_plays_a_role_that_mother_claude_starts() {
        let mut t = team("/w/shop");
        let lead = t.template.roles.iter().find(|r| r.lead).unwrap();
        let (id, mode) = (lead.id.clone(), lead.mode().to_string());
        let slot = |session: &str, foreign: bool| RoleSlot {
            session_id: Some(session.into()),
            foreign,
            ..Default::default()
        };
        t.roles.insert(id.clone(), slot("ours", false));
        let teams = Teams::default();
        teams.insert(t.clone());
        let played = teams.played_by("ours").unwrap();
        assert_eq!(
            (played.role.role, played.starts_in),
            (id.clone(), Some(mode))
        );
        t.roles.insert(id, slot("theirs", true));
        teams.insert(t);
        assert!(teams.played_by("theirs").is_none());
    }

    /// The gate runs on what comes back from another computer as long as the
    /// worker is there, also once its team spreads no more.
    #[test]
    fn a_worker_given_a_computer_keeps_its_gate() {
        use super::super::templates::GateRunner;
        let mut t = team("/w/shop");
        t.template.integration.gate = Some("npm test".into());
        t.template.integration.gate_runner = Some(GateRunner::Auto);
        let role = t
            .template
            .roles
            .iter_mut()
            .find(|r| !r.lead && r.worktree)
            .unwrap();
        // (Here it works in the team's own folder, where the lead checks.)
        role.worktree = false;
        let worker = role.id.clone();
        let gated = |t: &Team| t.gate_rule().unwrap().roles.contains(&worker);
        assert!(!gated(&t));
        t.roles.entry(worker.clone()).or_default().remote = Some(RemoteSlot {
            machine: "m1".into(),
            ..Default::default()
        });
        t.spread = true;
        assert!(gated(&t));
        t.spread = false;
        assert!(gated(&t), "it stays there, and so does its work");
        let slot = t.roles.get_mut(&worker).unwrap();
        slot.remote.as_mut().unwrap().in_place = true;
        assert!(!gated(&t), "in a folder there nothing comes back");
    }

    #[test]
    fn a_changed_boards_view_goes_out_once() {
        let teams = Teams::default();
        assert!(teams.views_to_send().is_empty());
        teams.view_changed("tm_1");
        teams.view_changed("tm_2");
        teams.view_changed("tm_1");
        assert_eq!(teams.views_to_send(), ["tm_1", "tm_2"]);
        assert!(teams.views_to_send().is_empty(), "taken");
    }

    #[test]
    fn the_lead_keeps_which_goals_its_conversation_heard_of() {
        let mut s = RoleSlot::default();
        s.told_goals(&[3, 1], false);
        s.told_goals(&[1, 2], false);
        assert_eq!(s.goals_told, [1, 2, 3]);
        // A new conversation heard of these alone.
        s.told_goals(&[5], true);
        assert_eq!(s.goals_told, [5]);
        // Written only once there is something to write.
        let v = serde_json::to_value(RoleSlot::default()).unwrap();
        assert!(v.get("goalsTold").is_none(), "{v}");
        let many: Vec<u64> = (1..=2000).collect();
        s.told_goals(&many, true);
        assert_eq!(s.goals_told.len(), GOALS_TOLD_KEPT);
        assert_eq!(s.goals_told.last(), Some(&2000), "the newest kept");
    }

    #[test]
    fn labels_and_ids_are_safe() {
        assert_eq!(label_of("/Users/me/my app!"), "my-app-");
        assert_eq!(label_of(r"C:\dev\Shop.Web"), "Shop.Web");
        assert_eq!(label_of("/x/-flag"), "flag");
        assert_eq!(label_of("/"), "project");
        let id = new_team_id();
        assert!(is_team_id(&id), "{id}");
        assert!(!is_team_id("tm_../../etc/pa"));
        assert!(!is_team_id("tm_ABCDEF123456"));
    }

    #[test]
    fn sessions_bind_to_roles_and_the_guard_rule_follows() {
        let dir = tempfile::tempdir().unwrap();
        let teams = Teams::load(Some(dir.path()));
        let t = team("/w/app");
        let id = t.id.clone();
        teams.insert(t);
        assert_eq!(teams.new_label("/w/app"), "app");
        assert_ne!(
            teams.new_label("/other/app"),
            "app",
            "two projects, two labels"
        );
        teams.bind(&id, "frontend", "s-front", false, 5);
        teams.bind(&id, "lead", "s-lead", false, 5);
        let b = teams.binding("s-front").unwrap();
        assert_eq!(
            (b.role.as_str(), b.lead, b.foreign),
            ("frontend", false, false)
        );
        assert!(teams.binding("s-lead").unwrap().lead);
        assert!(teams.binding("nobody").is_none());
        let rule = teams.guard_rule("s-front").unwrap();
        assert_eq!(rule.base, worktree_dir("/w/app", "frontend"));
        assert!(rule.globs.contains(&"src/app/**".to_string()));
        assert_eq!(rule.lead_name.as_deref(), Some("app/lead"));
        // The lead limits itself to docs; it names no lead to ask.
        assert!(teams.guard_rule("s-lead").unwrap().lead_name.is_none());
        // A stopped team holds nobody (a session continued by hand is the
        // user's again).
        teams.update(&id, |t| t.stopped = true);
        assert!(teams.guard_rule("s-front").is_none());
        assert!(teams.owned_role("s-front").is_none());
        teams.update(&id, |t| t.stopped = false);
        // One that is being stopped does, until its sessions are closed.
        teams.stop(&id);
        assert!(teams.get(&id).unwrap().stopped);
        assert!(teams.guard_rule("s-front").is_some());
        assert_eq!(teams.owned_role("s-front").unwrap().1, "frontend");
        teams.closed(&id);
        assert!(teams.guard_rule("s-front").is_none());
        teams.update(&id, |t| t.stopped = false);
        // A fork moves the role to its new session; the old one is
        // remembered and no longer bound.
        teams.bind(&id, "frontend", "s-front-2", false, 9);
        assert!(teams.binding("s-front").is_none());
        let slot = teams.get(&id).unwrap().slot("frontend");
        assert_eq!(slot.previous, vec!["s-front".to_string()]);
        // Saved privately and read back.
        let file = dir.path().join("teams.json");
        assert!(file.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let again = Teams::load(Some(dir.path()));
        assert_eq!(again.binding("s-front-2").unwrap().role, "frontend");
        assert!(again.for_project("/w/app").is_some());
        // Its role definitions go with it; another team's stay.
        let own = dir.path().join("teams").join(&id);
        let other = dir.path().join("teams").join("tm_0123456789ab");
        for d in [&own, &other] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("agents.json"), "{}").unwrap();
        }
        again.remove(&id);
        assert!(Teams::load(Some(dir.path())).all().is_empty());
        assert!(!own.exists());
        assert!(other.join("agents.json").is_file());
    }

    /// What v0.17.8 wrote for a team: a build that knows folders must write
    /// the same bytes back, so an older build reads what a newer one saved.
    const TEAMS_V0_17: &str = r#"{
  "teams": [
    {
      "id": "tm_0123456789ab",
      "project": "/w/app",
      "label": "app",
      "templateId": "mine",
      "template": {
        "id": "mine",
        "name": "Mine",
        "roles": [
          {
            "id": "lead",
            "title": "Lead",
            "lead": true,
            "autostart": true
          },
          {
            "id": "dev",
            "title": "Dev",
            "permissionMode": "acceptEdits",
            "worktree": true,
            "paths": [
              "src/**"
            ],
            "machine": "os:windows"
          }
        ],
        "integration": {
          "gate": "npm test"
        }
      },
      "account": "default",
      "overrides": {
        "dev": {
          "model": "opus"
        }
      },
      "createdAt": 1,
      "stopped": false,
      "starter": {
        "desktop": true,
        "mayDangerous": true,
        "label": "desktop"
      },
      "roles": {
        "lead": {
          "sessionId": "s-lead",
          "startedAt": 5
        }
      },
      "brief": "Ship it"
    }
  ]
}"#;

    #[test]
    fn a_team_without_folders_is_saved_as_before_and_one_with_them_keeps_them() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("teams.json");
        std::fs::write(&file, TEAMS_V0_17).unwrap();
        let teams = Teams::load(Some(dir.path()));
        let id = "tm_0123456789ab";
        let t = teams.get(id).expect("the team is read");
        assert!(t.folders.is_empty());
        // Any change saves the file; nothing new appears in it.
        teams.update(id, |t| t.stopped = false).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), TEAMS_V0_17);

        // A folder on this computer and one on a paired computer.
        teams
            .update(id, |t| {
                t.folders.insert(
                    "api".into(),
                    TeamFolder {
                        path: "/w/api".into(),
                        ..Default::default()
                    },
                );
                t.folders.insert(
                    "win".into(),
                    TeamFolder {
                        path: r"D:\work\app".into(),
                        machine: Some("m_desktop".into()),
                        ..Default::default()
                    },
                );
            })
            .unwrap();
        let saved: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let folders = &saved["teams"][0]["folders"];
        assert_eq!(folders["api"], serde_json::json!({"path": "/w/api"}));
        assert_eq!(folders["win"]["machine"], "m_desktop");
        let again = Teams::load(Some(dir.path())).get(id).unwrap();
        assert_eq!(again.folders["win"].path, r"D:\work\app");
        assert_eq!(again.folders["api"].machine, None);
    }

    #[test]
    fn a_role_works_in_its_folder_and_in_the_home_folder_without_one() {
        let mut t = team("/w/app");
        t.template.folders = ["api", "docs", "win"]
            .iter()
            .map(|id| super::super::templates::FolderSlot {
                id: id.to_string(),
                title: id.to_string(),
                optional: *id == "docs",
                ..Default::default()
            })
            .collect();
        let role = |t: &mut Team, id: &str, folder: Option<&str>| {
            let r = t.template.roles.iter_mut().find(|r| r.id == id).unwrap();
            r.folder = folder.map(str::to_string);
        };
        role(&mut t, "backend", Some("api"));
        role(&mut t, "frontend", Some("win"));
        role(&mut t, "scout", Some("docs"));
        t.folders.insert(
            "api".into(),
            TeamFolder {
                path: "/w/api".into(),
                ..Default::default()
            },
        );
        t.folders.insert(
            "win".into(),
            TeamFolder {
                path: r"D:\work\app".into(),
                machine: Some("m_desktop".into()),
                machine_name: Some("DESKTOP-PC".into()),
                ..Default::default()
            },
        );
        let of = |id: &str| t.folder_of(t.role(id).unwrap());
        // The lead, and any role that names no folder: the home folder.
        assert_eq!(
            of("lead"),
            Some(RoleFolder {
                path: "/w/app".into(),
                machine: None,
                machine_name: None,
                slot: None
            })
        );
        // A folder here, and one on a paired computer.
        let api = of("backend").unwrap();
        assert_eq!(
            (
                api.path.as_str(),
                api.machine.as_deref(),
                api.slot.as_deref()
            ),
            ("/w/api", None, Some("api"))
        );
        let win = of("frontend").unwrap();
        assert_eq!(win.machine.as_deref(), Some("m_desktop"));
        assert_eq!(win.machine_name.as_deref(), Some("DESKTOP-PC"));
        assert_eq!(win.path, r"D:\work\app");
        // A role whose folder is on another computer works there, in place;
        // one that names a computer runs there on the lead's code.
        let role_of = |id: &str| t.role(id).unwrap();
        assert_eq!(
            t.in_place_on(role_of("frontend")).as_deref(),
            Some("m_desktop")
        );
        assert_eq!(t.in_place_on(role_of("backend")), None);
        assert_eq!(t.in_place_on(role_of("scout")), None, "it has no folder");
        assert!(t.runs_elsewhere(role_of("frontend")));
        assert!(!t.runs_elsewhere(role_of("backend")));
        let mut named = role_of("backend").clone();
        named.machine = Some("os:windows".into());
        assert_eq!(t.in_place_on(&named), None);
        assert!(t.runs_elsewhere(&named));
        // An optional folder that was left out: the role has nowhere to work.
        assert_eq!(of("scout"), None);

        // Work goes only to the roles that have a folder.
        assert_eq!(t.role_ids(), ["lead", "frontend", "backend", "reviewer"]);
        assert_eq!(t.no_folder(t.role("backend").unwrap()), None);
        assert_eq!(
            t.no_folder(t.role("scout").unwrap()).as_deref(),
            Some(
                "The Scout role is not part of this team: its folder (docs) was not set when \
                 the team was started."
            )
        );

        // What the scheduler counts a role in, and its globs' base: its own
        // folder when that is here, else the home folder.
        assert_eq!(t.project_of("lead"), "/w/app");
        assert_eq!(t.project_of("backend"), "/w/api");
        assert_eq!(t.project_of("frontend"), "/w/app");
        assert_eq!(t.project_of("scout"), "/w/app");
        assert_eq!(t.project_of("nobody"), "/w/app");
        // The other folders a role may use: the ones on this computer.
        let mut lead = t.role("lead").unwrap().clone();
        lead.add_folders = vec!["api".into(), "win".into(), "docs".into()];
        assert_eq!(t.added_folders(&lead), ["/w/api"]);
        let mut backend = t.role("backend").unwrap().clone();
        backend.add_folders = vec!["home".into()];
        assert_eq!(t.added_folders(&backend), ["/w/app"]);
        // A role on another computer: the team's folders on that computer,
        // never one of this computer's (the home folder among them).
        let mut far = t.clone();
        far.folders.insert(
            "docs".into(),
            TeamFolder {
                path: r"D:\work\docs".into(),
                machine: Some("m_desktop".into()),
                ..Default::default()
            },
        );
        far.folders.insert(
            "mac".into(),
            TeamFolder {
                path: "/Users/me/tools".into(),
                machine: Some("m_laptop".into()),
                ..Default::default()
            },
        );
        let mut frontend = far.role("frontend").unwrap().clone();
        frontend.add_folders = vec!["home".into(), "api".into(), "docs".into(), "mac".into()];
        assert_eq!(far.added_folders(&frontend), [r"D:\work\docs"]);
        let backend = t.role("backend").unwrap();
        assert!(backend.worktree);
        assert_eq!(t.base_of(backend), worktree_dir("/w/api", "backend"));
        assert_eq!(t.base_of(t.role("lead").unwrap()), "/w/app");
        t.roles.insert(
            "backend".into(),
            RoleSlot {
                worktree_path: Some("/w/api/.claude/worktrees/backend-2".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            t.base_of(t.role("backend").unwrap()),
            "/w/api/.claude/worktrees/backend-2"
        );
    }

    #[test]
    fn a_teams_folders_never_overlap_and_a_folder_is_in_one_team() {
        // The same folder, one inside the other; never two that only share
        // the start of a name.
        assert!(folders_overlap("/w/app", "/w/app"));
        assert!(folders_overlap("/w/app", "/w/app/"));
        assert!(folders_overlap("/w/app", "/w/app/docs"));
        assert!(folders_overlap("/w/app/docs", "/w/app"));
        assert!(!folders_overlap("/w/app", "/w/app-api"));
        assert!(!folders_overlap("/w/app", "/w/api"));
        // Windows paths: either separator, any case.
        assert!(folders_overlap(r"D:\Work\App", "d:/work/app"));
        assert!(folders_overlap(r"D:\work\app", r"D:\work\app\docs"));
        assert!(!folders_overlap(r"D:\work\app", r"D:\work\app2"));
        assert!(!folders_overlap(r"D:\work\app", r"E:\work\app"));
        assert!(!folders_overlap(r"D:\work\app", "/work/app"));

        let teams = Teams::load(None);
        let mut t = team("/w/app");
        t.folders.insert(
            "api".into(),
            TeamFolder {
                path: "/w/api".into(),
                ..Default::default()
            },
        );
        t.folders.insert(
            "win".into(),
            TeamFolder {
                path: "/w/elsewhere".into(),
                machine: Some("m_desktop".into()),
                ..Default::default()
            },
        );
        let id = t.id.clone();
        teams.insert(t);
        assert_eq!(teams.using_folder("/w/app").map(|t| t.id), Some(id.clone()));
        assert_eq!(teams.using_folder("/w/api/").map(|t| t.id), Some(id));
        assert!(
            teams.using_folder("/w/api/src").is_none(),
            "only the folder itself"
        );
        assert!(
            teams.using_folder("/w/elsewhere").is_none(),
            "a path on another computer is not this computer's folder"
        );
        assert!(teams.using_folder("/w/other").is_none());
    }

    #[test]
    fn a_role_runs_under_the_account_chosen_for_it_else_the_teams() {
        let mut t = team("/w/app");
        let own = |a: &str| RoleOverride {
            account: Some(a.into()),
            ..Default::default()
        };
        t.overrides.insert("frontend".into(), own("acc_work"));
        t.overrides.insert("backend".into(), own("  "));
        assert_eq!(t.account_of("frontend"), "acc_work");
        assert_eq!(t.account_of("backend"), "default");
        assert_eq!(t.account_of("lead"), "default");
        // Kept only when chosen, and a slot's only once a session ran.
        assert_eq!(
            serde_json::to_value(&t.overrides["frontend"]).unwrap(),
            serde_json::json!({"account": "acc_work"})
        );
        assert_eq!(
            serde_json::to_value(RoleSlot::default()).unwrap(),
            serde_json::json!({})
        );
    }

    #[test]
    fn a_role_given_to_chatgpt_leaves_what_only_claude_has() {
        let role = RoleDef {
            id: "writer".into(),
            title: "Writer".into(),
            model: Some("sonnet".into()),
            effort: Some("high".into()),
            permission_mode: Some("acceptEdits".into()),
            worktree: true,
            budget_usd: Some(3.0),
            tools: vec!["Read".into()],
            paths: vec!["copy/**".into()],
            ..Default::default()
        };
        let to = |who: &str, model: Option<&str>| RoleOverride {
            assistant: Some(who.into()),
            model: model.map(str::to_string),
            ..Default::default()
        };
        let theirs = to("chatgpt", None).apply(&role);
        assert!(theirs.is_chatgpt());
        assert_eq!(theirs.paths, role.paths, "what it does stays");
        let same = RoleDef {
            id: role.id.clone(),
            title: role.title.clone(),
            paths: role.paths.clone(),
            assistant: Some(Assistant::ChatGpt),
            ..Default::default()
        };
        assert_eq!(theirs, same);
        // A model named with it is ChatGPT's.
        let named = to("chatgpt", Some("gpt-6.3-astra")).apply(&role);
        assert_eq!(named.model.as_deref(), Some("gpt-6.3-astra"));
        // Said of one that is Claude's already, nothing changes; and back.
        assert_eq!(to("claude", None).apply(&role), role);
        let back = to("claude", None).apply(&named);
        assert_eq!((back.assistant, back.model), (None, None));
    }

    #[test]
    fn overrides_change_only_what_they_name() {
        let t = super::super::templates::builtins().remove(0);
        let frontend = t.role("frontend").unwrap();
        let o = RoleOverride {
            model: Some("opus".into()),
            autostart: Some(true),
            ..Default::default()
        };
        let r = o.apply(frontend);
        assert_eq!(r.model.as_deref(), Some("opus"));
        assert!(r.autostart);
        assert_eq!(r.effort, frontend.effort);
        assert_eq!(r.paths, frontend.paths);
        // Its model is the user's choice for it, the template's effort none.
        let c = chosen(&r, &o).unwrap();
        assert_eq!((c.model.as_deref(), c.effort), (Some("opus"), None));
        assert_eq!(chosen(frontend, &RoleOverride::default()), None);
        // As the role has it now: changed since by an earlier version, which
        // left the start's own beside it.
        let mut since = r.clone();
        since.model = Some("sonnet".into());
        let c = chosen(&since, &o).unwrap();
        assert_eq!(c.model.as_deref(), Some("sonnet"));
        since.model = None;
        assert_eq!(chosen(&since, &o), None);
    }
}
