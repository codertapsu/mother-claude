//! Workflow templates (docs/TEAMS.md "Templates"; plan §6.1, §6.6): the
//! roles a team runs and how their work comes together. A template is data —
//! the orchestrator never knows what "frontend" means.
//!
//! Built-in templates live in code and cannot be changed (duplicate one to
//! edit it). The user's own are JSON files in `<app data dir>/workflows/`
//! (0600, written atomically through [`crate::persist`]); never anything in
//! a project or an account's config directory.
//!
//! Parsing is tolerant: unknown fields are kept as they were, missing ones
//! take their defaults, and [`validate`] reports every problem at once
//! (errors block saving and starting, warnings do not).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::claude::model::Assistant;
use crate::claude::owned::{EFFORT_LEVELS, PERMISSION_MODES, SAFE_MODES};
use crate::machines::choice::Needs;
use crate::machines::work::roles::{parse_spec, MachineSpec};

mod store;
mod validate;

pub use store::*;
pub use validate::*;

/// Longest template id.
pub const TEMPLATE_ID_MAX: usize = 64;
/// Longest role id (it names the role's worktree and is part of its session
/// name).
pub const ROLE_ID_MAX: usize = 32;
/// Roles in one template.
pub const MAX_ROLES: usize = 16;
/// Longest charter.
pub const CHARTER_MAX: usize = 20_000;
/// The budget ceiling a role may name.
pub const BUDGET_MAX_USD: f64 = 1000.0;
/// Idle minutes before a role's session stops, when the template says
/// nothing.
pub const DEFAULT_IDLE_STOP_MINUTES: u32 = 30;

/// The OSes a role's `machine` may name (`os:windows`, …).
pub const MACHINE_OSES: [&str; 3] = ["windows", "macos", "linux"];
/// The longest `machine` (a computer's name, id or `os:`).
pub const MACHINE_MAX: usize = 64;
/// The longest a check that names a computer may run, in minutes: what a
/// paired computer gives a run of another one
/// (`machines::work::MAX_TIMEOUT_SECS`).
pub const MACHINE_CHECK_MINUTES_MAX: u32 = 120;

/// Folders a template may name besides the home folder.
pub const MAX_FOLDERS: usize = 8;
/// Longest folder slot id.
pub const FOLDER_ID_MAX: usize = 32;
/// The teams a template names at most (what one team leads).
pub const MAX_TEAMS: usize = super::links::MAX_LED;
/// The globs of the files they share at most.
pub const MAX_SHARED: usize = 20;
/// The longest id of one, which may become its label.
pub const TEAM_SLOT_ID_MAX: usize = 32;
/// The tools of other apps a template names at most.
pub const MAX_OUTSIDE_TOOLS: usize = 40;
/// The longest line on what such a tool is for.
pub const OUTSIDE_TOOL_FOR_MAX: usize = 200;
/// The longest name of one, as Claude Code has it.
pub const TOOL_NAME_MAX: usize = 128;
/// The home folder's name wherever a folder is named (`addFolders`): the
/// project the team is started on. Never a slot's id.
pub const HOME_FOLDER: &str = "home";

/// Review stages a template may name.
pub const MAX_STAGES: usize = 4;
/// Longest stage id.
pub const STAGE_ID_MAX: usize = 32;
/// The longest focus a stage gives its reviewer.
pub const STAGE_FOCUS_MAX: usize = 500;
/// A stage the lead reviews (`by`).
pub const BY_LEAD: &str = "lead";
/// A stage the user reviews (`by`).
pub const BY_USER: &str = "user";
/// The rounds of review a task's work gets from its role's conversation
/// when the template does not say (`review.maxRounds`).
pub const DEFAULT_MAX_ROUNDS: u8 = 3;
/// The most rounds `review.maxRounds` may give.
pub const ROUNDS_MAX: u8 = 9;
/// The rounds a new session of the role gets after them, before the lead
/// rules (docs/TEAMS.md "Review stages").
pub const FRESH_ROUNDS: u8 = 2;
/// How long Mother Claude gives the gate when the template does not say
/// (`integration.gateMinutes`).
pub const DEFAULT_GATE_MINUTES: u32 = 30;
/// The longest `integration.gateMinutes` may give.
pub const GATE_MINUTES_MAX: u32 = 240;
/// The checks a template may name besides its gate (`integration.checks`).
pub const MAX_CHECKS: usize = 6;
/// The longest check id.
pub const CHECK_ID_MAX: usize = 32;
/// The longest check title.
pub const CHECK_TITLE_MAX: usize = 80;
/// The longest command of the gate or of a check, in bytes.
pub const COMMAND_MAX: usize = 2000;
/// The path globs a check or a review stage may name (`paths`).
pub const MAX_FILE_GLOBS: usize = 20;
/// The id the template's gate (`integration.gate`) has among the checks
/// Mother Claude runs ([`Template::checks`]): never a check's own.
pub const GATE_CHECK: &str = "gate";

/// The categories the Templates page groups by (`category`): what a
/// template's team is for. Another word is listed under "Other".
pub const CATEGORIES: [&str; 6] = [
    "software",
    "product",
    "marketing",
    "content",
    "research",
    "business",
];
/// The longest category.
pub const CATEGORY_MAX: usize = 32;
/// Examples a template may carry.
pub const MAX_EXAMPLES: usize = 4;
/// The longest example title.
pub const EXAMPLE_TITLE_MAX: usize = 80;
/// The longest note of an example: what to have ready, what comes out.
pub const EXAMPLE_NOTE_MAX: usize = 1000;

/// The task classes the router knows (`router::TaskClass`, camelCase).
pub const TASK_CLASSES: [&str; 11] = [
    "plan",
    "architecture",
    "review",
    "implement",
    "test",
    "fix",
    "search",
    "summarize",
    "classify",
    "ops",
    "other",
];

/// A template's or a role's id: lower case letters, digits and inner `-`.
pub fn is_id(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// One role of a template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoleDef {
    pub id: String,
    pub title: String,
    /// The lead (the "CEO"): plans, writes the packets, reviews and
    /// integrates. Exactly one role is the lead.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lead: bool,
    /// Its kind (docs/TEAMS.md "Several roles of one kind"): the roles of
    /// one kind share the tasks written for the kind, each task staying
    /// with the role that took it. Absent: a role of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// One line: what the role is for (its agent definition's description).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The role's standing instructions: appended to Claude Code's system
    /// prompt in its sessions, and the prompt of its agent definition.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub charter: String,
    /// Who runs it (docs/TEAMS.md "Who runs a role"): `chatgpt`, or Claude
    /// when absent (`claude` reads as absent). A name this version does not
    /// know is an error, never Claude.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "assistant_named"
    )]
    pub assistant: Option<Assistant>,
    /// Who should run it where that is possible, when `assistant` names
    /// nobody: `chatgpt` where a computer the team may use has it, else
    /// Claude, with the settings given here. Settled as its team starts
    /// ([`Self::settle`]): a running team's role says who runs it.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "assistant_named"
    )]
    pub prefers: Option<Assistant>,
    /// One of ChatGPT's that waits while ChatGPT's plan is used up. Else Claude
    /// has it until then, as the desktop set that (`chatgpt::fallback`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub awaits_chatgpt: bool,
    /// A Claude Code model alias (`opus`, `sonnet`, `haiku`, `fable`) or id;
    /// for ChatGPT's roles one of its models, or absent for the one it takes
    /// itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Always passed explicitly (`default` when absent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// Its sessions run in a git worktree of their own
    /// (`<project>/.claude/worktrees/<role>`, made by Claude Code).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub worktree: bool,
    /// The files it may change: globs relative to its folder (the project
    /// root unless `folder` names another one; its worktree when it has
    /// one). Empty: no limit.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// It changes nothing: every write is denied.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    /// `--max-budget-usd` of each of its sessions, on accounts that pay per
    /// token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_usd: Option<f64>,
    /// Started with the team (the lead's usual setting), else only when it
    /// has work.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub autostart: bool,
    /// Extra folders its sessions may use (`--add-dir`), relative to its
    /// folder.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_dirs: Vec<String>,
    /// The tools of its agent definition (when another session runs it as a
    /// subagent). Empty: every tool.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    /// The task classes it usually takes (shown to the lead).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// The computer its sessions run on (docs/TEAMS.md "A role on another
    /// computer"): a paired computer's name or id, or `os:windows`,
    /// `os:macos`, `os:linux` — the first online paired computer of that OS
    /// that lets this one run. Or what any computer of the user's must have,
    /// this one too: `any`, `has:docker` (`machines::choice`). Absent (or
    /// empty): the team's own computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// It runs on the team's own computer, also in a team that spreads its
    /// workers over the user's computers (`Team::spread`). A computer it
    /// names comes before this.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stays: bool,
    /// The folder it works in (docs/TEAMS.md "Several folders"): one of the
    /// template's folder slots. Absent: the home folder. Its `paths` and
    /// `addDirs` are relative to that folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Other folders of the team its sessions may use (`--add-dir`): slot
    /// ids, or `home`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add_folders: Vec<String>,
    /// Fields a newer version wrote; kept as they were.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// An `assistant` (or `prefers`) as a template writes it.
fn assistant_named<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Assistant>, D::Error> {
    let name = Option::<String>::deserialize(d)?;
    Assistant::named(name.as_deref()).map_err(serde::de::Error::custom)
}

impl RoleDef {
    /// Whether ChatGPT runs it.
    pub fn is_chatgpt(&self) -> bool {
        self.assistant == Some(Assistant::ChatGpt)
    }

    /// Whether it is ChatGPT's where a computer has it, and Claude's
    /// otherwise.
    pub fn prefers_chatgpt(&self) -> bool {
        self.assistant.is_none() && self.prefers == Some(Assistant::ChatGpt)
    }

    /// Settled, as it joins a team: ChatGPT's when it prefers it and `there`
    /// is one for it, else whose it is.
    pub fn settle(&mut self, there: bool) {
        let chatgpts = there && self.prefers_chatgpt();
        self.prefers = None;
        if chatgpts {
            self.give_to(Some(Assistant::ChatGpt));
        }
    }

    /// Given to `assistant` (`None`: Claude), whatever it prefers. What only
    /// the one before has — its model and effort, and for ChatGPT the
    /// worktree, the permission mode, the budget and Claude Code's tool
    /// names — goes with it.
    pub fn give_to(&mut self, assistant: Option<Assistant>) {
        self.prefers = None;
        if self.assistant == assistant {
            return;
        }
        self.assistant = assistant;
        self.model = None;
        self.effort = None;
        if self.is_chatgpt() {
            self.permission_mode = None;
            self.worktree = false;
            self.budget_usd = None;
            self.tools.clear();
        } else if !self.read_only && self.permission_mode.is_none() {
            // Its own files change without a card, as they did when ChatGPT
            // ran it: its guard decides.
            self.permission_mode = Some("acceptEdits".into());
        }
    }

    /// The permission mode its sessions start in.
    pub fn mode(&self) -> &str {
        self.permission_mode.as_deref().unwrap_or("default")
    }

    /// What it says about the computer it runs on (`machine`, not empty).
    pub fn machine_spec(&self) -> Option<&str> {
        self.machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
    }

    /// The other computer it names, by name or system. `None` for one that
    /// says only what its computer must have: that is chosen as it starts
    /// ([`Self::needs`]), and may be this one.
    pub fn names_computer(&self) -> Option<&str> {
        self.machine_spec().filter(|_| self.needs().is_none())
    }

    /// What the computer it runs on must be and have, when any that is may
    /// run it (`any`, `has:docker`).
    pub fn needs(&self) -> Option<Needs> {
        match parse_spec(self.machine_spec()?)? {
            MachineSpec::Open(needs) => Some(needs),
            _ => None,
        }
    }

    /// The folder slot it works in (`folder`, not empty); `None`: the home
    /// folder.
    pub fn folder_slot(&self) -> Option<&str> {
        self.folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
    }

    /// Its kind (`kind`, not empty).
    pub fn kind_name(&self) -> Option<&str> {
        self.kind
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty())
    }

    /// It, as the board checks a task against it.
    pub fn role_ref(&self) -> super::board::RoleRef {
        super::board::RoleRef {
            read_only: self.read_only,
            ..super::board::RoleRef::new(&self.id, self.kind_name())
        }
    }
}

/// A folder a template's team works in besides its home folder (docs/TEAMS.md
/// "Several folders"): the template names it ("api", "docs"), and whoever
/// starts a team says where it is, on this computer or a paired one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderSlot {
    pub id: String,
    pub title: String,
    /// One line: what belongs there (shown when a team is started).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// A team may start without it: the roles that work in it then never
    /// start.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A team that works for this template's (docs/TEAMS.md "Teams that work for
/// a team"): what it does, the template it is started from, and what it owns.
/// Only its user starts it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamSlot {
    pub id: String,
    pub title: String,
    /// One line: its part of the work.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The id of the template it is started from.
    pub template: String,
    /// The globs of the project it may change, in a copy of it (none: every
    /// file).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owns: Vec<String>,
    /// It has a repository of its own, which belongs at this folder of the
    /// whole ("apps/pay"). Absent: it works in a copy of the project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// How the roles' work comes together.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Integration {
    /// The branch the lead integrates into.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The role that merges (the lead when absent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_by: Option<String>,
    /// The command that must pass before a merge (`npm test && cargo test`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<String>,
    /// A worker's finished task waits for the lead's review (`review`)
    /// before it is done. Default: on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<bool>,
    /// Who runs the gate on a worker's finished task: the lead (absent),
    /// or Mother Claude (`auto`, docs/TEAMS.md "The gate").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_runner: Option<GateRunner>,
    /// How long Mother Claude gives the gate, in minutes
    /// ([`DEFAULT_GATE_MINUTES`] when absent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate_minutes: Option<u32>,
    /// What else must pass before a worker's task is reviewed, after the
    /// gate and in order ([`MAX_CHECKS`] at most, docs/TEAMS.md "Checks"):
    /// each for a folder and some task classes, or for every task.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    /// What the lead does with a goal's work once its final review
    /// approved it (docs/TEAMS.md "Finishing a goal"): leave it on the
    /// team's branch (absent), merge it into `target`, or push it and open
    /// a pull request against `target`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<FinishStep>,
    /// The branch a goal's work is merged into, or its pull request is
    /// opened against (`finish`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What the lead does with a goal's work once its final review approved it
/// (`integration.finish`, docs/TEAMS.md "Finishing a goal").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FinishStep {
    /// Merge the team's branch into `target` (`git merge`): Mother Claude
    /// checks that the target holds the approved commit before the goal
    /// closes.
    Merge,
    /// Push the team's branch and open a pull request against `target`:
    /// kept as the lead gives it, which Mother Claude does not check.
    Pr,
    /// Nothing of its own: the team works for another one, in a copy of its
    /// project, and Mother Claude hands the approved commit over to it
    /// (`orchestration::links`). For a goal that is nobody's task, as
    /// `Keep`.
    HandOver,
    /// Leave it on the team's branch. (A step a newer version writes reads
    /// as this: Mother Claude never asks for a step it does not know.)
    #[default]
    #[serde(other)]
    Keep,
}

impl FinishStep {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Keep => "keep",
            Self::Merge => "merge",
            Self::Pr => "pr",
            Self::HandOver => "handOver",
        }
    }
}

/// Who runs a team's gate (`integration.gateRunner`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GateRunner {
    /// Mother Claude, after a worker's `task_done`, in the role's own
    /// worktree on this computer; the lead still runs it for the others.
    Auto,
    /// The lead, as its charter says. (A runner a newer version writes
    /// reads as this: Mother Claude never runs what it does not know.)
    #[default]
    #[serde(other)]
    Lead,
}

/// A command that must pass on a worker's finished task besides the gate
/// (`integration.checks`, docs/TEAMS.md "Checks"): with `gateRunner: auto`,
/// Mother Claude runs it after the gate in the role's own worktree, on the
/// tasks of the folder and the classes it is for; the lead runs it where
/// Mother Claude does not, as it runs the gate.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Check {
    pub id: String,
    /// What it checks, in a few words ("Lint", "The API's tests").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub cmd: String,
    /// The folder whose roles' tasks it checks: one of the template's
    /// folder slots, or `home`. Absent: every folder, as the gate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The task classes it checks; empty: every class. `other` takes a
    /// task without a class too.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// It runs only when the task changed a file one of these globs
    /// matches (from the role's folder, as a role's `paths`; a renamed
    /// file by either of its paths), or when Mother Claude could not read
    /// what it changed. Empty: whatever it changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// How long it may run, in minutes (absent: the gate's,
    /// `gateMinutes`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u32>,
    /// It runs on a goal's whole change instead of on each task: once the
    /// goal's work has ended, before its final review, on the team's
    /// branch in a work folder of Mother Claude's own (docs/TEAMS.md
    /// "Checks"). In the home folder only; its `classes` do not apply
    /// there, and its `paths` match what the whole goal changed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// The computer it runs on (docs/TEAMS.md "Checks on other computers"):
    /// a paired one's name or id, or `os:windows`, `os:macos`, `os:linux` —
    /// this computer when it is of that system, else a paired one, settled
    /// as the team starts (`computers::settle`). Absent: this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// The files it brings back once its command passed, such as an
    /// installer: globs below the folder it runs in (docs/TEAMS.md
    /// "Packages"). Only for one on the whole change (`whole`): what is
    /// made of one task's branch lacks the others' work.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Check {
    /// The computer it names (`machine`, not empty).
    pub fn machine_spec(&self) -> Option<&str> {
        self.machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
    }

    /// The folder it is for (`folder`, not empty: a slot's id, or `home`);
    /// `None`: every folder.
    pub fn folder_slot(&self) -> Option<&str> {
        self.folder
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
    }

    /// Whether it checks the work of a role in folder `slot` (`None`: the
    /// home folder).
    pub fn covers_folder(&self, slot: Option<&str>) -> bool {
        match self.folder_slot() {
            None => true,
            Some(HOME_FOLDER) => slot.is_none(),
            Some(f) => slot == Some(f),
        }
    }

    /// Whether it checks a task of class `class` done in folder `slot`
    /// (one on the whole change checks no task).
    pub fn covers(&self, slot: Option<&str>, class: Option<&str>) -> bool {
        !self.whole && self.covers_folder(slot) && covers_class(&self.classes, class)
    }

    /// Whether it runs on a goal's whole change: marked so, and for the
    /// home folder (or every folder).
    pub fn on_whole(&self) -> bool {
        self.whole && self.covers_folder(None)
    }
}

/// One step of a template's flow (the arrows of the visual editor): when a
/// task of `from` is done, its result usually goes on to `to`. The lead is
/// told the flow and writes the next role's task; nothing moves by itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Handoff {
    pub from: String,
    pub to: String,
    /// What passes along ("the script").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The longest note on a handoff.
pub const HANDOFF_NOTE_MAX: usize = 200;

/// Who gives an approval a team asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Approver {
    /// The lead decides by itself.
    #[default]
    Lead,
    /// The user does, on the Teams page or a phone. (A value a newer
    /// version writes reads as this: it asks rather than goes ahead.)
    #[serde(other)]
    User,
}

impl Approver {
    fn is_lead(&self) -> bool {
        *self == Self::Lead
    }

    fn is_user(&self) -> bool {
        *self == Self::User
    }
}

/// The steps of a team's work that wait for an approval (docs/TEAMS.md
/// "Goals"), and who gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Approvals {
    /// A goal's plan: its tasks wait until it is approved. The lead
    /// approves its own by setting the goal active; with `user`, that asks
    /// the user.
    pub plan: Approver,
    /// A goal's final review: with `user`, its last stage is the user's
    /// (docs/TEAMS.md "Finishing a goal"), after the team's own.
    #[serde(skip_serializing_if = "Approver::is_lead")]
    pub finish: Approver,
    /// A role the lead asks for (`team_propose_role`, docs/TEAMS.md "A
    /// role the lead asks for"): the user's to grant unless the team lets
    /// the lead add it (`lead`). The user's when absent: a lead never added
    /// roles before, so a team that does not say so has not let it.
    #[serde(skip_serializing_if = "Approver::is_user")]
    pub roles: Approver,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Approvals {
    fn default() -> Self {
        Self {
            plan: Approver::Lead,
            finish: Approver::Lead,
            roles: Approver::User,
            extra: BTreeMap::new(),
        }
    }
}

impl Approvals {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One stage of a team's review (docs/TEAMS.md "Review stages"): who reviews
/// a worker's finished task there, and what they look at. Never the role
/// that did the work: a stage that would be is the lead's.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stage {
    pub id: String,
    /// A role's id, a kind (any role of it but the one that did the work),
    /// `lead` or `user`.
    pub by: String,
    /// What the reviewer looks at there ("does it do what its packet asks").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub focus: String,
    /// The task classes it reviews; empty: every class. `other` takes a
    /// task without a class too. For a stage of final reviews alone
    /// ([`Self::final_only`]): the work a goal must have for it
    /// ([`Self::takes_goal`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    /// It takes a task only when the task changed a file one of these
    /// globs matches (from the role's folder, as a check's `paths`), or
    /// when Mother Claude could not read what it changed. Empty: whatever
    /// it changed. A goal's final review is in every stage.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// It is for a goal's final review alone: no task goes through it (a
    /// tester that tries the whole once, on its system). A Mother Claude
    /// from before this has it take each task as well: more is reviewed
    /// there, never less.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub final_only: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Stage {
    /// Whether it reviews a task of `class`: never one for final reviews.
    pub fn covers(&self, class: Option<&str>) -> bool {
        !self.final_only && covers_class(&self.classes, class)
    }

    /// Whether the final review of a goal whose done tasks were of `work`
    /// goes through it: always, but for one for final reviews alone that
    /// names classes, which is for a goal with work of one of them (a tester
    /// has nothing to try in a goal that only found something out) — or with
    /// work nobody named a class for, as it may be.
    pub fn takes_goal<'a>(&self, mut work: impl Iterator<Item = Option<&'a str>>) -> bool {
        !self.final_only
            || self.classes.is_empty()
            || work.any(|c| match c.map(str::trim).filter(|c| !c.is_empty()) {
                Some(c) => self.classes.iter().any(|x| x == c),
                None => true,
            })
    }
}

/// The class of a task the classifier could not tell.
pub const OTHER_CLASS: &str = "other";

/// Whether a list of task classes (a stage's, a check's; empty: every
/// class) takes a task of `class`. A task without one is of class `other`,
/// as the router has it: the classifier found none.
fn covers_class(classes: &[String], class: Option<&str>) -> bool {
    let class = class
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .unwrap_or(OTHER_CLASS);
    classes.is_empty() || classes.iter().any(|x| x == class)
}

/// How a team reviews a worker's finished task in stages that the team
/// cannot skip (docs/TEAMS.md "Review stages"). A task no stage takes is
/// reviewed as `integration.review` says.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Review {
    /// In order: a task goes on to the next once the one before approves
    /// it.
    pub stages: Vec<Stage>,
    /// The rounds of review a task's work gets from its role's
    /// conversation (default [`DEFAULT_MAX_ROUNDS`], at most
    /// [`ROUNDS_MAX`]): sent back in the last of them, a new session of the
    /// role takes it on a stronger model, for [`FRESH_ROUNDS`] rounds; sent
    /// back after those, it waits for the lead's ruling. Without stages,
    /// the failures in a row of the gate Mother Claude runs before the
    /// task stays in review for the lead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rounds: Option<u8>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A tool of another app some roles of a team use (docs/TEAMS.md "Tools of
/// other apps"): one an MCP server of the account they run under gives.
/// Naming it lets nobody use it: whoever starts the team says which of them
/// run without a card (`Team::allowed_tools`), and the others go on asking.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OutsideTool {
    /// Its exact name, as Claude Code has it: `mcp__<server>__<tool>`.
    pub tool: String,
    /// What the team uses it for, in a line.
    pub description: String,
    /// The roles that use it, by id; empty: every role of the team.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub roles: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl OutsideTool {
    /// The server it comes from and its name there (`studio`,
    /// `film_status`); `None`: that is no MCP tool's name.
    pub fn parts(&self) -> Option<(&str, &str)> {
        let (server, tool) = self.tool.strip_prefix("mcp__")?.split_once("__")?;
        (!server.is_empty() && !tool.is_empty()).then_some((server, tool))
    }

    /// Whether `role` uses it.
    pub fn is_for(&self, role: &str) -> bool {
        self.roles.is_empty() || self.roles.iter().any(|r| r == role)
    }
}

/// What to ask a team made from a template (docs/TEAMS.md "Examples"): a
/// brief to start it with, what to have ready first, and what comes out.
/// Shown on the template and the start sheet; a team never reads it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Example {
    pub title: String,
    /// What to have ready before starting the team ("a new project", "the
    /// tickets in tickets/").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub setup: String,
    /// The brief: the lead's first message, the team's first goal.
    pub brief: String,
    /// What the team delivers.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub outcome: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A workflow template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What its team is for ([`CATEGORIES`]): the Templates page groups by
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Briefs to start its team with ([`MAX_EXAMPLES`] at most). A team
    /// started from it keeps none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<Example>,
    pub roles: Vec<RoleDef>,
    /// The folders its team works in besides the home folder (the project a
    /// team is started on, where the lead works).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderSlot>,
    /// The teams that work for its team, at most [`MAX_TEAMS`]: offered on
    /// its page, each started by its user.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<TeamSlot>,
    /// The globs of the project's files the teams that work for its team
    /// share, such as `contracts/**` ([`MAX_SHARED`] at most): each hears
    /// when one changes (docs/TEAMS.md "Shared files").
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<String>,
    /// The tools of other apps its roles use, [`MAX_OUTSIDE_TOOLS`] at
    /// most: whoever starts its team says which run without a card.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outside_tools: Vec<OutsideTool>,
    pub integration: Integration,
    /// How work usually moves on between the roles (docs/TEAMS.md
    /// "Templates"). The editor's node positions are `layout`, kept in
    /// `extra` as they came: the team never reads them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flow: Vec<Handoff>,
    /// Minutes a role's session may sit idle with nothing to do before it is
    /// stopped (0: never). Default 30.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_stop_minutes: Option<u32>,
    /// What waits for an approval, and whose (the lead's when absent).
    #[serde(skip_serializing_if = "Approvals::is_default")]
    pub approvals: Approvals,
    /// The stages a worker's finished task is reviewed in (absent: the lead
    /// reviews it, as `integration.review` says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    /// The routines its team may come with (docs/TEAMS.md "Routines"; at
    /// most [`super::routines::TEMPLATE_ROUTINES_MAX`], each repeating):
    /// offered when a team is started from it, kept only as its starter
    /// chooses, never started by themselves. Each is read alone.
    #[serde(
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "super::routines::read_defs"
    )]
    pub routines: Vec<super::routines::RoutineDef>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Template {
    /// The lead role (validation guarantees one).
    pub fn lead(&self) -> Option<&RoleDef> {
        self.roles.iter().find(|r| r.lead)
    }

    pub fn role(&self, id: &str) -> Option<&RoleDef> {
        self.roles.iter().find(|r| r.id == id)
    }

    /// One of its folder slots.
    pub fn folder(&self, id: &str) -> Option<&FolderSlot> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn idle_stop_minutes(&self) -> u32 {
        self.idle_stop_minutes.unwrap_or(DEFAULT_IDLE_STOP_MINUTES)
    }

    /// Workers' finished tasks wait for review.
    pub fn reviews(&self) -> bool {
        self.integration.review.unwrap_or(true)
    }

    /// Its review stages, in order (none: the lead reviews).
    pub fn stages(&self) -> &[Stage] {
        self.review.as_ref().map_or(&[], |r| r.stages.as_slice())
    }

    /// The ones a worker's finished task goes through: all but those for a
    /// goal's final review alone ([`Stage::final_only`]).
    pub fn task_stages(&self) -> Vec<Stage> {
        let of = self.stages().iter().filter(|s| !s.final_only);
        of.cloned().collect()
    }

    /// The rounds of review a task's work gets from its role's
    /// conversation before a new session takes it ([`Review::max_rounds`]).
    pub fn max_rounds(&self) -> u8 {
        self.review
            .as_ref()
            .and_then(|r| r.max_rounds)
            .filter(|n| (1..=ROUNDS_MAX).contains(n))
            .unwrap_or(DEFAULT_MAX_ROUNDS)
    }

    /// The user approves a goal's plan before its tasks start (else the
    /// lead does, by setting the goal active).
    pub fn plans_by_user(&self) -> bool {
        self.approvals.plan == Approver::User
    }

    /// The user gives a goal's final review its last verdict
    /// (`approvals.finish`).
    pub fn finish_by_user(&self) -> bool {
        self.approvals.finish == Approver::User
    }

    /// A goal of this template gets a final review once its work has
    /// ended: it has review stages, the lead's review, or the user's last
    /// verdict (`ReviewRule::final_stages`).
    pub fn final_review(&self) -> bool {
        !self.stages().is_empty() || self.reviews() || self.finish_by_user()
    }

    /// The user grants a role the lead asks for (`approvals.roles`); else
    /// the lead adds it.
    pub fn roles_by_user(&self) -> bool {
        self.approvals.roles == Approver::User
    }

    /// What the lead does with a goal's work once its final review
    /// approved it (`integration.finish`).
    pub fn finish_step(&self) -> FinishStep {
        self.integration.finish.unwrap_or_default()
    }

    /// The branch the lead integrates into (`integration.branch`), when it
    /// names one.
    pub fn team_branch(&self) -> Option<&str> {
        self.integration
            .branch
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
    }

    /// The branch a goal's work is merged into or its pull request is
    /// opened against (`integration.target`), when it names one.
    pub fn finish_target(&self) -> Option<&str> {
        self.integration
            .target
            .as_deref()
            .map(str::trim)
            .filter(|b| !b.is_empty())
    }

    /// Whether starting it needs the dangerous right: a role that runs
    /// without permission prompts.
    pub fn needs_dangerous(&self) -> bool {
        self.roles
            .iter()
            .any(|r| crate::claude::owned::is_dangerous_mode(Some(r.mode())))
    }

    /// Its gate's command, when it has one.
    pub fn gate_command(&self) -> Option<&str> {
        self.integration
            .gate
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
    }

    /// Whether Mother Claude runs code of its own accord for it: its gate
    /// and checks, on every worker's finished task, approved by nobody at
    /// each run — so starting or resuming it needs the dangerous right and
    /// the commands confirmed (docs/TEAMS.md "The gate").
    pub fn runs_unasked(&self) -> bool {
        self.integration.gate_runner == Some(GateRunner::Auto) && !self.checks().is_empty()
    }

    /// What must pass on a worker's finished task, in order (docs/TEAMS.md
    /// "Checks"): its gate (`integration.gate`, the check [`GATE_CHECK`] on
    /// every task), then its checks — each command trimmed, one without a
    /// command left out.
    pub fn checks(&self) -> Vec<Check> {
        let gate = self.gate_command().map(|cmd| Check {
            id: GATE_CHECK.into(),
            cmd: cmd.into(),
            ..Default::default()
        });
        let rest = self.integration.checks.iter().filter_map(|c| {
            let cmd = c.cmd.trim();
            (!cmd.is_empty()).then(|| Check {
                cmd: cmd.to_string(),
                ..c.clone()
            })
        });
        gate.into_iter().chain(rest).collect()
    }

    /// The SHA-256 of the commands of [`Self::checks`] as a person confirms
    /// them (`Team::gate_sha256`): of the gate's own command when it is the
    /// only one, as it always was. `None`: there are none.
    pub fn checks_sha256(&self) -> Option<String> {
        let checks = self.checks();
        let cmds: Vec<&str> = checks.iter().map(|c| c.cmd.as_str()).collect();
        (!cmds.is_empty()).then(|| super::board::commands_sha256(&cmds))
    }

    /// How long Mother Claude gives `check`: its own minutes, else the
    /// gate's ([`Self::gate_minutes`]) — at most
    /// [`MACHINE_CHECK_MINUTES_MAX`] for one that names a computer.
    pub fn check_minutes(&self, check: &Check) -> u32 {
        let minutes = check
            .minutes
            .filter(|m| (1..=GATE_MINUTES_MAX).contains(m))
            .unwrap_or_else(|| self.gate_minutes());
        match check.machine_spec() {
            Some(_) => minutes.min(MACHINE_CHECK_MINUTES_MAX),
            None => minutes,
        }
    }

    /// How long Mother Claude gives the gate ([`Integration::gate_minutes`]).
    pub fn gate_minutes(&self) -> u32 {
        self.integration
            .gate_minutes
            .filter(|m| (1..=GATE_MINUTES_MAX).contains(m))
            .unwrap_or(DEFAULT_GATE_MINUTES)
    }
}

// ─────────────────────────────── built-ins ───────────────────────────────

mod builtins;

pub use builtins::builtins;

/// A built-in template's handoff.
fn handoff(from: &str, to: &str, note: &str) -> Handoff {
    Handoff {
        from: from.into(),
        to: to.into(),
        note: note.into(),
        ..Default::default()
    }
}

/// Whether an id is a built-in template's.
pub fn is_builtin(id: &str) -> bool {
    builtins().iter().any(|t| t.id == id)
}

/// The first of `<id>-2`, `<id>-3`… that is not `taken`, within the
/// longest id.
fn free_id(id: &str, taken: impl Fn(&str) -> bool) -> String {
    (2u32..)
        .map(|n| {
            let suffix = format!("-{n}");
            let base: String = id.chars().take(TEMPLATE_ID_MAX - suffix.len()).collect();
            format!("{}{suffix}", base.trim_end_matches('-'))
        })
        .find(|candidate| !taken(candidate))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The dev mock lists the built-in templates as the server does
    /// (`src/app/core/mock/builtin-templates.json`), so its screens and
    /// specs see the real ones: `UPDATE_BUILTINS=1 cargo test --lib
    /// orchestration::templates` writes the file again.
    #[test]
    fn the_mock_lists_the_builtins_as_the_server_does() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../src/app/core/mock/builtin-templates.json");
        let text = serde_json::to_string_pretty(&builtins()).unwrap() + "\n";
        if std::env::var_os("UPDATE_BUILTINS").is_some() {
            std::fs::write(&path, &text).unwrap();
            return;
        }
        let have = std::fs::read_to_string(&path)
            .map(|t| t.replace("\r\n", "\n"))
            .unwrap_or_default();
        assert!(
            have == text,
            "the mock's built-in templates are not the server's: run UPDATE_BUILTINS=1 cargo test \
             --lib orchestration::templates"
        );
    }

    /// The built-ins that go the whole way: Mother Claude runs their checks,
    /// which their start confirms, and their lead merges what you approved.
    const WHOLE_WAY: [&str; 3] = [
        "end-to-end-delivery",
        "mac-windows-delivery",
        "several-teams",
    ];

    #[test]
    fn every_builtin_is_valid_and_safe() {
        let all = builtins();
        assert_eq!(all.len(), 31);
        for t in &all {
            let r = validate(t);
            assert!(r.ok(), "{}: {:?}", t.id, r.errors);
            assert!(r.warnings.is_empty(), "{}: {:?}", t.id, r.warnings);
            assert!(t.lead().is_some(), "{}", t.id);
            assert!(!t.needs_dangerous(), "{}: built-ins never bypass", t.id);
            // The lead runs the gate, but in the ones that go the whole
            // way: their start asks for the commands, confirmed.
            assert_eq!(
                t.runs_unasked(),
                WHOLE_WAY.contains(&t.id.as_str()),
                "{}: the lead runs the gate",
                t.id
            );
            assert!(
                !t.flow.is_empty() || !t.stages().is_empty(),
                "{}: the editor shows how work moves",
                t.id
            );
            // You approve each goal's plan, and give its final verdict.
            assert!(t.plans_by_user() && t.finish_by_user(), "{}", t.id);
            // Listed with the others of its kind, with a brief to start it.
            assert!(
                t.category
                    .as_deref()
                    .is_some_and(|c| CATEGORIES.contains(&c)),
                "{}",
                t.id
            );
            assert!(!t.examples.is_empty(), "{}: an example", t.id);
            for e in &t.examples {
                assert!(!e.setup.is_empty() && !e.outcome.is_empty(), "{}", t.id);
                assert!(
                    e.brief.chars().count() <= 4000,
                    "{}: a brief one reads",
                    t.id
                );
            }
            for role in &t.roles {
                assert!(!role.charter.is_empty(), "{}/{}", t.id, role.id);
                if role.is_chatgpt() {
                    // On the model ChatGPT takes itself.
                    assert_eq!((&role.model, &role.effort), (&None, &None));
                    continue;
                }
                assert!(
                    role.model
                        .as_deref()
                        .is_some_and(super::super::policy::valid_model),
                    "{}/{}: every role names a model",
                    t.id,
                    role.id
                );
                assert!(role.effort.is_some(), "{}/{}", t.id, role.id);
            }
            no_reviewer_below_its_work(t);
        }
        let ids: Vec<&str> = all.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "software-delivery",
                "spec-driven-delivery",
                "end-to-end-delivery",
                "bug-fixing",
                "several-projects",
                "across-computers",
                "mac-windows-delivery",
                "several-teams",
                "module-team",
                "maintenance-crew",
                "migration",
                "security-review",
                "product-discovery",
                "game-studio",
                "mobile-app",
                "website",
                "campaign-studio",
                "marketing-campaign",
                "content-production",
                "documentation",
                "long-form-writing",
                "localization",
                "course-design",
                "research",
                "data-analysis",
                "browser-operations",
                "support-kb",
                "proposal-response",
                "contract-review",
                "hiring-kit",
                "event-planning"
            ]
        );
        // Listed by what they are for, each group in one run.
        let categories: Vec<&str> = all
            .iter()
            .map(|t| t.category.as_deref().unwrap_or_default())
            .collect();
        let mut runs = categories.clone();
        runs.dedup();
        assert_eq!(runs, CATEGORIES);
        let builtin = |id: &str| all.iter().find(|t| t.id == id).unwrap();
        // Software delivery's work goes to its reviewer, then to the lead.
        let sd = &all[0];
        let stages: Vec<(&str, &str)> = sd
            .stages()
            .iter()
            .map(|s| (s.id.as_str(), s.by.as_str()))
            .collect();
        assert_eq!(stages, [("reviewer", "reviewer"), ("lead", "lead")]);
        let reviewer = sd.role("reviewer").unwrap();
        assert!(reviewer.read_only && reviewer.mode() == "default");
        // Two implementers share one queue, each in a worktree of its own.
        let spec = builtin("spec-driven-delivery");
        let kind: Vec<&str> = spec
            .roles
            .iter()
            .filter(|r| r.kind_name() == Some("implementer"))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(kind, ["implementer-1", "implementer-2"]);
        assert!(spec
            .roles
            .iter()
            .filter(|r| r.kind.is_some())
            .all(|r| r.worktree));
        // A worker in each project, and an optional one.
        let several = builtin("several-projects");
        let folders: Vec<(&str, bool)> = several
            .folders
            .iter()
            .map(|f| (f.id.as_str(), f.optional))
            .collect();
        assert_eq!(folders, [("api", false), ("library", true)]);
        assert_eq!(several.role("api").unwrap().folder_slot(), Some("api"));
        // End-to-end delivery goes the whole way: the gate Mother Claude
        // runs, the reviewer on each diff, then a merge into main.
        let e2e = builtin("end-to-end-delivery");
        assert_eq!(e2e.integration.gate_runner, Some(GateRunner::Auto));
        assert_eq!(e2e.gate_command(), Some("npm test"));
        assert_eq!(e2e.finish_step(), FinishStep::Merge);
        assert_eq!(
            (e2e.team_branch(), e2e.finish_target()),
            (Some("team"), Some("main"))
        );
        let stages: Vec<&str> = e2e.stages().iter().map(|s| s.by.as_str()).collect();
        assert_eq!(stages, ["reviewer"]);
        // Bug fixing: two fixers of one kind, each in its own worktree.
        let bugs = builtin("bug-fixing");
        assert!(bugs
            .roles
            .iter()
            .filter(|r| r.kind_name() == Some("fixer"))
            .all(|r| r.worktree));
        // Across computers: one role runs on another computer, one works
        // in place in a folder there, if the team names one.
        let across = builtin("across-computers");
        assert_eq!(
            across.role("cross-check").unwrap().machine_spec(),
            Some("os:windows")
        );
        assert_eq!(across.role("remote").unwrap().folder_slot(), Some("there"));
        assert!(across.folder("there").unwrap().optional);
        // Mac and Windows delivery: each finished task is checked on both,
        // the whole too, and a tester on each tries only the whole.
        let both = builtin("mac-windows-delivery");
        let there: Vec<&str> = both
            .roles
            .iter()
            .filter(|r| r.machine_spec() == Some("os:windows"))
            .map(|r| r.id.as_str())
            .collect();
        assert_eq!(there, ["windows-developer", "windows-tester"]);
        let checks: Vec<(&str, Option<&str>, bool)> = both
            .integration
            .checks
            .iter()
            .map(|c| (c.id.as_str(), c.machine_spec(), c.whole))
            .collect();
        assert_eq!(
            checks,
            [
                ("windows", Some("os:windows"), false),
                ("whole-mac", Some("os:macos"), true),
                ("whole-windows", Some("os:windows"), true),
            ]
        );
        let stages: Vec<(&str, bool)> = both
            .stages()
            .iter()
            .map(|s| (s.by.as_str(), s.final_only))
            .collect();
        assert_eq!(
            stages,
            [
                ("reviewer", false),
                ("mac-tester", true),
                ("windows-tester", true),
                ("lead", false),
            ]
        );
        // What Mother Claude runs installs first: work that comes from
        // another computer or another team is checked where nothing is.
        for id in ["mac-windows-delivery", "several-teams"] {
            let t = builtin(id);
            assert_eq!(t.gate_command(), Some("npm install-test"), "{id}");
            assert!(
                t.integration
                    .checks
                    .iter()
                    .all(|c| c.cmd == "npm install-test"),
                "{id}"
            );
        }
        // Several teams: what the parts agree on is known to all of them,
        // and the whole is checked and tried.
        let lead = builtin("several-teams");
        assert_eq!(lead.shared, ["contracts/**"]);
        assert!(lead.teams.is_empty(), "its lead asks for the ones it needs");
        assert!(lead.integration.checks.iter().any(|c| c.whole));
        assert!(lead.stages().iter().any(|s| s.final_only));
        // A module team works on the branch that is checked out, which a
        // copy takes from the application, and merges into no other.
        let module = builtin("module-team");
        assert_eq!(module.team_branch(), None);
        assert_eq!(module.finish_step(), FinishStep::Keep);
        // A checker that recomputes writes its own scripts, nowhere else.
        let checker = builtin("data-analysis").role("checker").unwrap().clone();
        assert!(!checker.read_only && checker.mode() == "default");
        assert_eq!(checker.paths, ["checks/**"]);
    }

    /// A stage's reviewer is never a weaker model, or less effort, than the
    /// roles whose work that stage reviews: a cheap reviewer misses what it
    /// is there to catch.
    fn no_reviewer_below_its_work(t: &Template) {
        use super::super::policy::rank;
        use super::super::router::ModelChoice;
        let rank_of = |r: &RoleDef| {
            rank(&ModelChoice::new(
                r.model.as_deref().unwrap_or_default(),
                r.effort.as_deref(),
            ))
        };
        for stage in t.stages() {
            let reviewers: Vec<&RoleDef> = match stage.by.as_str() {
                BY_USER => continue,
                BY_LEAD => t.lead().into_iter().collect(),
                by => t
                    .roles
                    .iter()
                    .filter(|r| r.id == by || r.kind_name() == Some(by))
                    .collect(),
            };
            assert!(!reviewers.is_empty(), "{}: {}", t.id, stage.id);
            // (A role that changes nothing leaves no work to review.)
            let reviewed = t.roles.iter().filter(|r| {
                !r.lead
                    && !r.read_only
                    && !reviewers.iter().any(|x| x.id == r.id)
                    && (stage.classes.is_empty() || r.classes.iter().any(|c| stage.covers(Some(c))))
            });
            for work in reviewed {
                for reviewer in &reviewers {
                    assert!(
                        rank_of(reviewer) >= rank_of(work),
                        "{}: {} reviews {} at the stage {}",
                        t.id,
                        reviewer.id,
                        work.id,
                        stage.id
                    );
                }
            }
        }
    }

    #[test]
    fn parsing_is_tolerant_and_keeps_unknown_fields() {
        let t = parse(
            &json!({
                "id": "mine",
                "name": "Mine",
                "roles": [
                    {"id": "boss", "title": "Boss", "lead": true, "future": {"x": 1}},
                    {"id": "dev", "title": "Dev", "paths": ["src/**"], "worktree": true}
                ],
                "integration": {"gate": "make test", "mergeQueue": true},
                "colour": "teal"
            })
            .to_string(),
        )
        .unwrap();
        assert!(validate(&t).ok());
        assert_eq!(t.roles[0].extra["future"]["x"], 1);
        assert_eq!(t.integration.extra["mergeQueue"], true);
        assert_eq!(t.extra["colour"], "teal");
        assert_eq!(t.roles[1].mode(), "default");
        assert_eq!(t.idle_stop_minutes(), DEFAULT_IDLE_STOP_MINUTES);
        // Round trip keeps them.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["colour"], "teal");
        assert_eq!(back["roles"][0]["future"]["x"], 1);
        assert!(
            back["roles"][1].get("readOnly").is_none(),
            "defaults stay out"
        );
        assert!(parse("[]").is_err());
        assert!(parse("{nope").is_err());
        assert!(parse(r#"{"roles": "x"}"#).is_err());
    }

    #[test]
    fn a_template_names_its_category_and_carries_examples() {
        let base = json!({
            "id": "mine", "name": "Mine",
            "roles": [{"id": "boss", "title": "Boss", "lead": true}]
        });
        // Without them nothing is written.
        let t = parse(&base.to_string()).unwrap();
        assert!(t.category.is_none() && t.examples.is_empty());
        let v = serde_json::to_value(&t).unwrap();
        assert!(v.get("category").is_none() && v.get("examples").is_none());
        // Kept as written, with what a newer version adds.
        let mut with = base;
        with["category"] = "content".into();
        with["examples"] = json!([{
            "title": "A launch", "setup": "A folder.", "brief": "Write the launch.",
            "outcome": "The copy.", "future": 1
        }]);
        let t = parse(&with.to_string()).unwrap();
        let r = validate(&t);
        assert!(r.ok() && r.warnings.is_empty(), "{r:?}");
        assert_eq!(t.category.as_deref(), Some("content"));
        assert_eq!(t.examples[0].brief, "Write the launch.");
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["category"], "content");
        assert_eq!(back["examples"][0]["future"], 1);
        // A category Mother Claude does not know is listed under Other.
        let mut other = t.clone();
        other.category = Some("farming".into());
        let r = validate(&other);
        assert!(r.ok());
        let warned: Vec<&str> = r.warnings.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(warned, ["category"]);
        // What could not be shown, or started with, is refused where it is.
        let mut bad = t.clone();
        bad.category = Some("Big Ideas".into());
        bad.examples = vec![
            Example {
                title: " ".into(),
                brief: "x".into(),
                ..Default::default()
            },
            Example {
                title: "No brief".into(),
                brief: "  ".into(),
                ..Default::default()
            },
            Example {
                title: "t".repeat(EXAMPLE_TITLE_MAX + 1),
                setup: "s".repeat(EXAMPLE_NOTE_MAX + 1),
                brief: "b".repeat(super::super::board::BRIEF_MAX + 1),
                outcome: "o".repeat(EXAMPLE_NOTE_MAX + 1),
                ..Default::default()
            },
        ];
        let paths = |t: &Template| -> Vec<String> {
            validate(t).errors.iter().map(|i| i.path.clone()).collect()
        };
        assert_eq!(
            paths(&bad),
            [
                "category",
                "examples[0].title",
                "examples[1].brief",
                "examples[2].title",
                "examples[2].brief",
                "examples[2].setup",
                "examples[2].outcome"
            ]
        );
        bad.category = None;
        bad.examples = vec![t.examples[0].clone(); MAX_EXAMPLES + 1];
        assert_eq!(paths(&bad), ["examples"]);
    }

    #[test]
    fn a_template_says_who_approves_a_goals_plan() {
        let lead = json!({
            "id": "mine", "name": "Mine",
            "roles": [{"id": "boss", "title": "Boss", "lead": true}]
        });
        // The lead, unless it says otherwise: and then nothing is written.
        let t = parse(&lead.to_string()).unwrap();
        assert!(!t.plans_by_user());
        assert!(serde_json::to_value(&t).unwrap().get("approvals").is_none());
        let mut asks = lead.clone();
        asks["approvals"] = json!({ "plan": "user" });
        let t = parse(&asks.to_string()).unwrap();
        assert!(t.plans_by_user());
        assert_eq!(
            serde_json::to_value(&t).unwrap()["approvals"],
            json!({ "plan": "user" })
        );
        // A newer version's approver asks rather than goes ahead; what else
        // it says is kept.
        let mut newer = lead;
        newer["approvals"] =
            json!({ "plan": "committee", "finish": "committee", "deploy": "user" });
        let t = parse(&newer.to_string()).unwrap();
        assert!(t.plans_by_user() && t.finish_by_user());
        assert_eq!(t.approvals.extra["deploy"], "user");
    }

    #[test]
    fn a_role_the_lead_asks_for_is_the_users_to_grant_unless_the_template_says() {
        let lead = json!({
            "id": "mine", "name": "Mine",
            "roles": [{"id": "boss", "title": "Boss", "lead": true}]
        });
        // The user's, and nothing is written for it.
        let t = parse(&lead.to_string()).unwrap();
        assert!(t.roles_by_user());
        assert!(serde_json::to_value(&t).unwrap().get("approvals").is_none());
        let mut asks = lead.clone();
        asks["approvals"] = json!({ "plan": "user" });
        let t = parse(&asks.to_string()).unwrap();
        assert!(t.roles_by_user());
        // The lead's when the template lets it.
        let mut lets = lead.clone();
        lets["approvals"] = json!({ "roles": "lead" });
        let t = parse(&lets.to_string()).unwrap();
        assert!(!t.roles_by_user() && !t.plans_by_user());
        assert_eq!(
            serde_json::to_value(&t).unwrap()["approvals"],
            json!({ "plan": "lead", "roles": "lead" })
        );
        // A newer version's approver asks.
        let mut newer = lead;
        newer["approvals"] = json!({ "roles": "committee" });
        assert!(parse(&newer.to_string()).unwrap().roles_by_user());
        // The built-ins ask.
        assert!(builtins().iter().all(Template::roles_by_user));
    }

    #[test]
    fn a_template_names_its_review_stages_and_who_reviews_at_each() {
        let base = json!({
            "id": "staged", "name": "Staged",
            "roles": [
                {"id": "boss", "title": "Boss", "lead": true},
                {"id": "dev", "title": "Dev", "kind": "implementer"},
                {"id": "dev-2", "title": "Dev 2", "kind": "implementer"},
                {"id": "checker", "title": "Checker", "readOnly": true}
            ]
        });
        // Without stages nothing is written, and the lead reviews.
        let t = parse(&base.to_string()).unwrap();
        assert!(t.stages().is_empty());
        assert_eq!(t.max_rounds(), DEFAULT_MAX_ROUNDS);
        assert!(serde_json::to_value(&t).unwrap().get("review").is_none());
        let mut staged = base.clone();
        staged["review"] = json!({
            "stages": [
                {"id": "spec", "by": "checker", "focus": "Does it do what its packet asks?",
                 "classes": ["implement", "fix"]},
                {"id": "peer", "by": "implementer"},
                {"id": "final", "by": "lead"},
                {"id": "you", "by": "user"}
            ],
            "maxRounds": 4,
            "future": 1
        });
        let t = parse(&staged.to_string()).unwrap();
        assert!(validate(&t).ok(), "{:?}", validate(&t));
        assert_eq!(t.stages().len(), 4);
        assert_eq!(t.max_rounds(), 4);
        assert!(t.stages()[0].covers(Some("fix")));
        assert!(!t.stages()[0].covers(Some("test")) && !t.stages()[0].covers(None));
        assert!(t.stages()[1].covers(None), "no classes: every class");
        // A task without a class is of class other.
        let mut other = t.stages()[0].clone();
        other.classes.push("other".into());
        assert!(other.covers(None) && other.covers(Some(" ")) && other.covers(Some("other")));
        assert!(!other.covers(Some("search")));
        // One for final reviews alone takes no task: its classes are the
        // work a goal has to have for it, and files are ignored.
        let mut once = t.clone();
        let stages = &mut once.review.as_mut().unwrap().stages;
        stages[1].final_only = true;
        assert!(!stages[1].covers(None) && !stages[1].covers(Some("fix")));
        let ids: Vec<String> = once.task_stages().into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["spec", "final", "you"]);
        assert!(validate(&once).ok() && once.final_review());
        let written = serde_json::to_value(&once).unwrap();
        assert_eq!(written["review"]["stages"][1]["finalOnly"], true);
        assert!(written["review"]["stages"][0].get("finalOnly").is_none());
        let warned = |t: &Template, at: &str| validate(t).warnings.iter().any(|w| w.path == at);
        assert!(!warned(&once, "review.stages[1].finalOnly"));
        let takes = |t: &Template, n: usize, work: &[Option<&str>]| {
            t.stages()[n].takes_goal(work.iter().copied())
        };
        assert!(takes(&once, 1, &[Some("search")]), "no classes: every goal");
        assert!(takes(&once, 0, &[Some("search")]), "a task's stage: too");
        once.review.as_mut().unwrap().stages[0].final_only = true;
        assert!(!warned(&once, "review.stages[0].finalOnly"));
        assert!(takes(&once, 0, &[Some("search"), Some("fix")]));
        assert!(takes(&once, 0, &[Some("search"), None]), "it may be");
        assert!(!takes(&once, 0, &[Some("search"), Some("other")]));
        assert!(!takes(&once, 0, &[]));
        once.review.as_mut().unwrap().stages[0].paths = vec!["src/**".into()];
        assert!(warned(&once, "review.stages[0].finalOnly"), "it has files");
        // The rounds count a task's: none, once every stage is the goal's.
        assert!(!warned(&once, "review.maxRounds"));
        for s in &mut once.review.as_mut().unwrap().stages {
            s.final_only = true;
        }
        assert!(once.task_stages().is_empty() && once.final_review());
        assert!(warned(&once, "review.maxRounds"));
        // Written as it is read, what a newer version added kept.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["review"]["future"], 1);
        assert_eq!(back["review"]["maxRounds"], 4);
        assert_eq!(
            back["review"]["stages"][2],
            json!({"id": "final", "by": "lead"})
        );

        // Every problem at once.
        let mut bad = base.clone();
        bad["roles"][2]["id"] = json!("user");
        bad["review"] = json!({
            "stages": [
                {"id": "Spec!", "by": "nobody", "focus": "x".repeat(501)},
                {"id": "peer", "by": ""},
                {"id": "peer", "by": "user", "classes": ["review", "dance"]},
                {"id": "four", "by": "lead"},
                {"id": "five", "by": "lead"}
            ],
            "maxRounds": 0
        });
        let r = validate(&parse(&bad.to_string()).unwrap());
        let errors: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        for want in [
            "review.stages",
            "review.maxRounds",
            "review.stages[0].id",
            "review.stages[0].by",
            "review.stages[0].focus",
            "review.stages[1].by",
            "review.stages[2].id",
            "review.stages[2].by",
        ] {
            assert!(errors.contains(&want), "missing {want} in {errors:?}");
        }
        let said = |path: &str| {
            r.errors
                .iter()
                .find(|i| i.path == path)
                .map(|i| i.message.clone())
                .unwrap_or_default()
        };
        assert!(said("review.stages[2].by").contains("which here means you"));
        assert!(said("review.stages[0].by").contains("No role or kind is called \"nobody\""));
        let warned: Vec<&str> = r.warnings.iter().map(|i| i.path.as_str()).collect();
        assert!(warned.contains(&"review.stages[2].classes[0]"));
        assert!(warned.contains(&"review.stages[2].classes[1]"));
        // Rounds past the most, and rounds with no stage to count them.
        let mut many = staged.clone();
        many["review"]["maxRounds"] = json!(10);
        let t = parse(&many.to_string()).unwrap();
        assert!(validate(&t)
            .errors
            .iter()
            .any(|i| i.path == "review.maxRounds"));
        assert_eq!(t.max_rounds(), DEFAULT_MAX_ROUNDS, "never past the most");
        let mut bare = base.clone();
        bare["review"] = json!({ "maxRounds": 2 });
        let r = validate(&parse(&bare.to_string()).unwrap());
        assert!(r.ok(), "{r:?}");
        assert!(r.warnings.iter().any(|i| i.path == "review.maxRounds"));
        // The lead's own id names the lead; a kind named "lead" would not.
        let mut lead_kind = base;
        lead_kind["roles"][1]["kind"] = json!("lead");
        lead_kind["roles"][2]["kind"] = json!("lead");
        lead_kind["review"] =
            json!({ "stages": [{"id": "a", "by": "boss"}, {"id": "b", "by": "lead"}] });
        let r = validate(&parse(&lead_kind.to_string()).unwrap());
        let errors: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        assert!(!errors.contains(&"review.stages[0].by"), "{errors:?}");
        assert!(errors.contains(&"review.stages[1].by"), "{errors:?}");
    }

    #[test]
    fn a_check_on_the_whole_change_is_for_the_home_folder_and_a_final_review() {
        let mut t = builtins().remove(0);
        assert!(t.final_review(), "the first built-in has a final review");
        t.integration.gate_runner = Some(GateRunner::Auto);
        let whole = |folder: Option<&str>| Check {
            id: "e2e".into(),
            cmd: "npm run e2e".into(),
            folder: folder.map(str::to_string),
            whole: true,
            ..Default::default()
        };
        t.integration.checks = vec![whole(None)];
        let report = validate(&t);
        assert!(report.ok(), "{:?}", report.errors);
        assert!(
            !report
                .warnings
                .iter()
                .any(|w| w.path.starts_with("integration.checks")),
            "{:?}",
            report.warnings
        );
        // A check on the whole change never runs on a task.
        let c = &t.checks().into_iter().find(|c| c.id == "e2e").unwrap();
        assert!(c.on_whole() && !c.covers(None, Some("implement")));
        t.integration.checks = vec![whole(Some("home"))];
        assert!(validate(&t).ok());
        // Another folder's is refused; classes are ignored.
        t.folders = vec![FolderSlot {
            id: "api".into(),
            title: "The API".into(),
            ..Default::default()
        }];
        t.integration.checks = vec![whole(Some("api"))];
        let report = validate(&t);
        assert_eq!(report.errors[0].path, "integration.checks[0].folder");
        t.integration.checks = vec![Check {
            classes: vec!["implement".into()],
            ..whole(None)
        }];
        let report = validate(&t);
        assert!(report.ok());
        assert_eq!(report.warnings[0].path, "integration.checks[0].classes");
        // Without Mother Claude running checks, or without a final review,
        // it never runs: said.
        t.integration.checks = vec![whole(None)];
        t.integration.gate_runner = Some(GateRunner::Lead);
        assert!(validate(&t)
            .warnings
            .iter()
            .any(|w| w.path == "integration.checks[0].whole" && w.message.contains("gateRunner")));
        t.integration.gate_runner = Some(GateRunner::Auto);
        t.review = None;
        t.integration.review = Some(false);
        t.approvals.finish = Approver::Lead;
        assert!(!t.final_review());
        assert!(validate(&t).warnings.iter().any(|w| {
            w.path == "integration.checks[0].whole" && w.message.contains("never runs")
        }));
        // It brings files back; one on tasks does not.
        let mut t = builtins().remove(0);
        t.integration.gate_runner = Some(GateRunner::Auto);
        let bringing = |globs: &[&str], whole_change: bool| Check {
            artifacts: globs.iter().map(|g| g.to_string()).collect(),
            whole: whole_change,
            ..whole(None)
        };
        t.integration.checks = vec![bringing(&["dist/*.msi", "**/*.dmg"], true)];
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        for (globs, whole_change, at) in [
            (vec!["dist/*.msi"], false, "integration.checks[0].artifacts"),
            (vec!["../x"], true, "integration.checks[0].artifacts[0]"),
            (
                vec!["a", "/etc/*"],
                true,
                "integration.checks[0].artifacts[1]",
            ),
            (vec!["./dist/*"], true, "integration.checks[0].artifacts[0]"),
            (vec![".git/*"], true, "integration.checks[0].artifacts[0]"),
            (vec!["x"; 11], true, "integration.checks[0].artifacts"),
        ] {
            t.integration.checks = vec![bringing(&globs, whole_change)];
            let errors = validate(&t).errors;
            assert_eq!(errors.len(), 1, "{globs:?}: {errors:?}");
            assert_eq!(errors[0].path, at);
        }
        // It round-trips, and a check that is not one is written as before.
        let json = serde_json::to_value(whole(None)).unwrap();
        assert_eq!(json["whole"], true);
        assert!(json.get("artifacts").is_none(), "{json}");
        let json = serde_json::to_value(Check::default()).unwrap();
        assert!(json.get("whole").is_none(), "{json}");
    }

    #[test]
    fn a_stage_names_its_files_as_a_check_does() {
        let mut t = builtins().remove(0);
        let at = t.stages().len();
        assert!(at > 0, "the first built-in reviews in stages");
        let review = t.review.as_mut().unwrap();
        review.stages[0].paths = vec!["server/auth/**".into()];
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["review"]["stages"][0]["paths"][0], "server/auth/**");
        let paths = |t: &Template| -> Vec<String> {
            validate(t).errors.iter().map(|i| i.path.clone()).collect()
        };
        t.review.as_mut().unwrap().stages[0].paths = vec!["../x".into()];
        assert_eq!(paths(&t), ["review.stages[0].paths[0]"]);
        t.review.as_mut().unwrap().stages[0].paths = vec!["src/**".into(); MAX_FILE_GLOBS + 1];
        assert_eq!(paths(&t), ["review.stages[0].paths"]);
    }

    #[test]
    fn a_templates_routines_repeat_and_file_what_its_roles_take() {
        let mut t = builtins().remove(0);
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        let worker = t.roles.iter().find(|r| !r.lead).unwrap().id.clone();
        let def =
            |v: Value| -> super::super::routines::RoutineDef { serde_json::from_value(v).unwrap() };
        let good = def(json!({
            "repeat": { "kind": "daily", "time": "09:00" },
            "task": { "title": "Update the dependencies", "role": worker },
            "skipIfOpen": true
        }));
        t.routines = vec![good.clone()];
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        let v = serde_json::to_value(&t).unwrap();
        assert_eq!(v["routines"][0]["skipIfOpen"], true, "{v}");
        let back: Template = serde_json::from_value(v).unwrap();
        assert_eq!(back, t);
        let paths = |t: &Template| -> Vec<String> {
            validate(t).errors.iter().map(|i| i.path.clone()).collect()
        };
        t.routines = vec![
            good.clone(),
            def(
                json!({ "repeat": { "kind": "once", "at": 4_000_000_000_000i64 },
                        "task": { "title": "Once" } }),
            ),
            def(
                json!({ "repeat": { "kind": "weekly", "days": [9], "time": "09:00" },
                        "task": { "title": "On no day" } }),
            ),
            def(json!({ "repeat": { "kind": "daily", "time": "09:00" },
                        "task": { "title": "Nobody's", "role": "nobody" } })),
            def(json!({ "repeat": { "kind": "daily", "time": "09:00" },
                        "task": { "title": "With a goal", "goalId": 1 } })),
        ];
        assert_eq!(
            paths(&t),
            [
                "routines[1].repeat",
                "routines[2].repeat",
                "routines[3].task",
                "routines[4].task"
            ]
        );
        t.routines = vec![good; super::super::routines::TEMPLATE_ROUTINES_MAX + 1];
        assert_eq!(paths(&t), ["routines"]);
    }

    #[test]
    fn review_stages_warn_about_a_writer_in_a_shared_checkout() {
        let shared = "Its tasks are reviewed on their diff: in a checkout it shares, that diff \
                      may hold other roles' commits too. Give it a worktree of its own.";
        let mut t = parse(
            &json!({
                "id": "staged", "name": "Staged",
                "roles": [
                    {"id": "boss", "title": "Boss", "lead": true},
                    {"id": "dev", "title": "Dev"},
                    {"id": "own", "title": "Own", "worktree": true},
                    {"id": "reader", "title": "Reader", "readOnly": true},
                    {"id": "far", "title": "Far", "machine": "os:windows"}
                ]
            })
            .to_string(),
        )
        .unwrap();
        // Without stages a shared checkout is as before.
        assert!(
            validate(&t).warnings.is_empty(),
            "{:?}",
            validate(&t).warnings
        );
        t.review = Some(Review {
            stages: vec![Stage {
                id: "reader".into(),
                by: "reader".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        // Only the worker that writes in a checkout it shares: never the
        // lead, one with a worktree, one that changes nothing, nor one on
        // another computer (its own copy there).
        let warned: Vec<(&str, &str)> = r
            .warnings
            .iter()
            .map(|i| (i.path.as_str(), i.message.as_str()))
            .collect();
        assert_eq!(warned, vec![("roles[1].worktree", shared)]);
    }

    /// A template with a lead and one role, as JSON says that one.
    fn with_role(role: serde_json::Value) -> Result<Template, serde_json::Error> {
        serde_json::from_value(serde_json::json!({
            "id": "duo", "name": "Duo",
            "roles": [{ "id": "lead", "title": "Lead", "lead": true }, role],
        }))
    }

    #[test]
    fn a_role_names_a_computer_or_what_one_must_have() {
        let role = |machine: &str| {
            let t = with_role(serde_json::json!({
                "id": "builder", "title": "Builder", "machine": machine, "worktree": true,
            }));
            t.unwrap()
        };
        let worktree = |t: &Template| {
            let warned = validate(t).warnings;
            warned.iter().any(|w| w.path == "roles[1].worktree")
        };
        for named in ["DESKTOP-PC", "os:windows"] {
            let t = role(named);
            assert_eq!(t.roles[1].names_computer(), Some(named));
            assert!(t.roles[1].needs().is_none());
            assert!(worktree(&t), "it has one there anyway");
        }
        for open in ["any", "has:docker", "os:windows has:docker"] {
            let t = role(open);
            assert!(t.roles[1].names_computer().is_none());
            assert!(t.roles[1].needs().is_some());
            assert!(validate(&t).ok() && !worktree(&t), "it may run here");
        }
        let e = validate(&role("has:gimp")).errors;
        assert_eq!(e[0].path, "roles[1].machine");
        assert!(e[0].message.contains("does not look for"), "{e:?}");
    }

    #[test]
    fn a_role_may_prefer_chatgpt_and_is_settled_as_its_team_starts() {
        let writer = serde_json::json!({
            "id": "writer", "title": "Writer", "prefers": "chatgpt", "model": "sonnet",
            "effort": "high", "permissionMode": "acceptEdits", "paths": ["copy/**"],
        });
        let t = with_role(writer.clone()).unwrap();
        let r = &t.roles[1];
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        assert!(r.prefers_chatgpt() && !r.is_chatgpt());
        let back: Template = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(back, t);

        // Nobody has it: Claude's, as the template sets it.
        let mut claudes = r.clone();
        claudes.settle(false);
        let mut as_given = r.clone();
        as_given.prefers = None;
        assert_eq!(claudes, as_given);
        // A computer has it: ChatGPT's, without what only Claude has.
        let mut theirs = r.clone();
        theirs.settle(true);
        assert!(theirs.is_chatgpt() && theirs.prefers.is_none());
        assert_eq!((&theirs.model, &theirs.permission_mode), (&None, &None));
        assert_eq!(theirs.paths, r.paths);
        // Whoever it was given to since keeps it.
        let mut given = r.clone();
        given.give_to(None);
        given.settle(true);
        assert_eq!(given, as_given);

        // The lead is Claude's, and who a role prefers is ChatGPT or nobody.
        let mut lead = with_role(serde_json::json!({ "id": "b", "title": "B" })).unwrap();
        lead.roles[0].prefers = Some(Assistant::ChatGpt);
        assert_eq!(validate(&lead).errors[0].path, "roles[0].prefers");
        let mut other = writer;
        other["prefers"] = "gemini".into();
        assert!(with_role(other).is_err());
    }

    #[test]
    fn a_role_says_who_runs_it() {
        let role = |more: serde_json::Value| {
            let mut r = serde_json::json!({ "id": "writer", "title": "Writer" });
            r.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            r
        };
        // As ever, and by name: Claude's.
        for claude in [
            serde_json::json!({}),
            serde_json::json!({ "assistant": "claude" }),
            serde_json::json!({ "assistant": null }),
        ] {
            let t = with_role(role(claude)).unwrap();
            assert!(!t.roles[1].is_chatgpt());
            assert!(!serde_json::to_string(&t).unwrap().contains("assistant"));
        }
        let ok = serde_json::json!({
            "assistant": "chatgpt", "model": "gpt-6.3-astra", "effort": "ultra", "paths": ["copy/**"],
            "machine": "os:macos",
        });
        let t = with_role(role(ok)).unwrap();
        assert!(t.roles[1].is_chatgpt());
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        let back: Template = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(back, t);
        // One a newer version may know is an error, never run as Claude.
        let e = with_role(role(serde_json::json!({ "assistant": "gemini" }))).unwrap_err();
        assert!(e.to_string().contains("gemini"), "{e}");

        // What only Claude has, or nobody offers it yet.
        for (field, value) in [
            ("lead", serde_json::json!(true)),
            ("worktree", serde_json::json!(true)),
            ("permissionMode", serde_json::json!("default")),
            ("budgetUsd", serde_json::json!(2.0)),
            ("effort", serde_json::json!("Very high!")),
        ] {
            let mut t = with_role(role(serde_json::json!({
                "assistant": "chatgpt", field: value,
            })))
            .unwrap();
            // One lead: that one.
            t.roles[0].lead = field != "lead";
            let at = match field {
                "lead" => "roles[1].assistant".to_string(),
                f => format!("roles[1].{f}"),
            };
            let errors = validate(&t).errors;
            assert!(errors.iter().any(|e| e.path == at), "{field}: {errors:?}");
        }
    }

    #[test]
    fn every_builtin_template_asks_the_user_for_a_goals_plan_and_final_verdict() {
        for t in builtins() {
            assert!(t.plans_by_user() && t.finish_by_user(), "{}", t.id);
            // Written as it is read, so a duplicate keeps asking.
            let copy = parse(&serde_json::to_string(&t).unwrap()).unwrap();
            assert!(copy.plans_by_user() && copy.finish_by_user(), "{}", t.id);
        }
    }

    /// A team whose work is files, not code, names them on its tasks, so
    /// Mother Claude checks them at each finish (docs/TEAMS.md
    /// "Deliverables"): its lead is told so; a software team's diffs are
    /// its work.
    #[test]
    fn a_builtin_whose_work_is_files_has_its_lead_name_them() {
        let mut named = Vec::new();
        for t in builtins() {
            let told = t
                .lead()
                .is_some_and(|l| l.charter.contains("in its deliverables"));
            let files = t.category.as_deref() != Some("software");
            assert_eq!(told, files, "{}", t.id);
            if told {
                named.push(t.id);
            }
        }
        assert_eq!(named.len(), 19, "{named:?}");
    }

    /// The built-ins that take a job the whole way: what they find out
    /// first is no code, and who tries the whole waits for some.
    #[test]
    fn a_builtin_for_a_whole_job_finds_out_before_it_makes() {
        let all = builtins();
        let of = |id: &str| all.iter().find(|t| t.id == id).unwrap();
        for (id, tries) in [
            ("product-discovery", &["whole"][..]),
            ("game-studio", &["playtest", "safety"]),
            ("mobile-app", &["tried"]),
            ("website", &["quality"]),
        ] {
            let t = of(id);
            let alone: Vec<&Stage> = t.stages().iter().filter(|s| s.final_only).collect();
            let ids: Vec<&str> = alone.iter().map(|s| s.id.as_str()).collect();
            assert_eq!(ids, tries, "{id}");
            for s in alone {
                assert!(s.takes_goal([Some(OTHER_CLASS), Some("implement")].into_iter()));
                assert!(!s.takes_goal([Some(OTHER_CLASS)].into_iter()), "{id}");
            }
            // The reviewer reads code; research and design are the lead's.
            let reviewer = &t.stages()[0];
            assert!(reviewer.covers(Some("fix")) && !reviewer.covers(None));
            // Its documents wait for their merge as code does, so what
            // builds on them starts with them.
            let writes = |r: &&RoleDef| !r.lead && !r.read_only;
            assert!(t.roles.iter().filter(writes).all(|r| r.worktree), "{id}");
        }
        // One team for a campaign and its films, in one folder.
        let campaign = of("campaign-studio");
        assert_eq!(campaign.roles.len(), 11);
        assert!(campaign.roles.iter().all(|r| !r.worktree));
        assert!(campaign.task_stages().is_empty() && campaign.final_review());
        // What a team may file by itself, each week.
        let files: Vec<(&str, usize)> = all
            .iter()
            .filter(|t| !t.routines.is_empty())
            .map(|t| (t.id.as_str(), t.routines.len()))
            .collect();
        assert_eq!(files, [("maintenance-crew", 3), ("campaign-studio", 2)]);
        // Two of a kind share the reading, and the moving.
        for (id, kind) in [("migration", "migrator"), ("security-review", "auditor")] {
            let two = of(id).roles.iter().filter(|r| r.kind_name() == Some(kind));
            assert_eq!(two.filter(|r| r.worktree).count(), 2, "{id}");
        }
    }

    #[test]
    fn validation_reports_every_problem() {
        let t = Template {
            id: "Bad Id".into(),
            name: " ".into(),
            roles: vec![
                RoleDef {
                    id: "a".into(),
                    title: "A".into(),
                    lead: true,
                    model: Some("--danger".into()),
                    effort: Some("turbo".into()),
                    permission_mode: Some("yolo".into()),
                    paths: vec!["/etc/**".into(), "../x/**".into(), "ok/**".into()],
                    budget_usd: Some(0.0),
                    add_dirs: vec!["~/x".into()],
                    ..Default::default()
                },
                RoleDef {
                    id: "a".into(),
                    title: String::new(),
                    lead: true,
                    permission_mode: Some("bypassPermissions".into()),
                    classes: vec!["implement".into(), "dance".into()],
                    ..Default::default()
                },
            ],
            integration: Integration {
                merge_by: Some("nobody".into()),
                ..Default::default()
            },
            idle_stop_minutes: Some(5000),
            ..Default::default()
        };
        let r = validate(&t);
        let paths: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        for want in [
            "id",
            "name",
            "roles",
            "roles[0].model",
            "roles[0].effort",
            "roles[0].permissionMode",
            "roles[0].paths[0]",
            "roles[0].paths[1]",
            "roles[0].budgetUsd",
            "roles[0].addDirs[0]",
            "roles[1].id",
            "roles[1].title",
            "integration.mergeBy",
            "idleStopMinutes",
        ] {
            assert!(paths.contains(&want), "missing {want} in {paths:?}");
        }
        assert!(!paths.contains(&"roles[0].paths[2]"));
        let warned: Vec<&str> = r.warnings.iter().map(|i| i.path.as_str()).collect();
        assert!(warned.contains(&"roles[1].permissionMode"));
        assert!(warned.contains(&"roles[1].classes[1]"));
        assert!(t.needs_dangerous());
        assert!(r.first_error().is_some());
    }

    #[test]
    fn roles_of_one_kind_work_in_one_folder_each_in_its_own_checkout() {
        let t = parse(
            &json!({
                "id": "pair",
                "name": "Pair",
                "folders": [{"id": "api", "title": "The API"}],
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "impl-a", "title": "Implementer A", "kind": "implementer",
                     "worktree": true},
                    {"id": "impl-b", "title": "Implementer B", "kind": " implementer ",
                     "worktree": true},
                    {"id": "docs", "title": "Docs", "kind": "writer"}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(
            r.ok() && r.warnings.is_empty(),
            "{:?} {:?}",
            r.errors,
            r.warnings
        );
        assert_eq!(t.roles[2].kind_name(), Some("implementer"));
        assert_eq!(
            t.roles[1].role_ref(),
            super::super::board::RoleRef::new("impl-a", Some("implementer"))
        );
        assert_eq!(t.roles[0].role_ref().kind, None);
        let reads = RoleDef {
            read_only: true,
            ..t.roles[1].clone()
        };
        assert!(reads.role_ref().read_only && !t.roles[1].role_ref().read_only);
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["roles"][1]["kind"], "implementer");
        assert!(back["roles"][0].get("kind").is_none());

        let check = |change: &dyn Fn(&mut Template)| {
            let mut t = t.clone();
            change(&mut t);
            let r = validate(&t);
            let said = |issues: &[Issue]| -> Vec<String> {
                issues
                    .iter()
                    .map(|i| format!("{}: {}", i.path, i.message))
                    .collect()
            };
            (said(&r.errors), said(&r.warnings))
        };
        // The lead is of no kind.
        let (errors, _) = check(&|t| t.roles[0].kind = Some("boss".into()));
        assert_eq!(
            errors,
            ["roles[0].kind: The lead is the only one of its kind: `kind` is for the other roles."]
        );
        // A kind is written as an id, and is not one.
        let (errors, _) = check(&|t| {
            t.roles[1].kind = Some("Impl!".into());
            t.roles[3].kind = Some("impl-b".into());
        });
        assert_eq!(
            errors,
            [
                format!(
                    "roles[1].kind: Use lower case letters, digits and - (at most {ROLE_ID_MAX})."
                ),
                "roles[3].kind: \"impl-b\" is a role's id: give the kind another name.".into(),
            ]
        );
        // A task for the kind is done in the folder of whichever takes it:
        // one folder for all of them.
        let (errors, _) = check(&|t| t.roles[2].folder = Some("api".into()));
        assert_eq!(
            errors,
            ["roles[2].kind: Roles of one kind work in one folder: impl-a works in home."]
        );
        // Two of them in one checkout change it at once; one in a worktree
        // of its own, one that only reads or one elsewhere does not.
        let (_, warnings) = check(&|t| {
            t.roles[1].worktree = false;
            t.roles[2].worktree = false;
        });
        let side_by_side = "Roles of one kind work side by side: give each a worktree, or they \
                            change one checkout at once.";
        assert_eq!(
            warnings,
            [
                format!("roles[1].worktree: {side_by_side}"),
                format!("roles[2].worktree: {side_by_side}"),
            ]
        );
        for other in [
            |t: &mut Template| t.roles[2].worktree = true,
            |t: &mut Template| t.roles[2].read_only = true,
            |t: &mut Template| t.roles[2].machine = Some("os:windows".into()),
        ] {
            let (errors, warnings) = check(&|t| {
                t.roles[1].worktree = false;
                t.roles[2].worktree = false;
                other(t);
            });
            assert!(
                errors.is_empty() && warnings.is_empty(),
                "{errors:?} {warnings:?}"
            );
        }
    }

    #[test]
    fn a_flow_names_two_roles_once_and_keeps_the_editors_layout() {
        let t = parse(
            &json!({
                "id": "flow",
                "name": "Flow",
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "writer", "title": "Writer"},
                    {"id": "qa", "title": "QA", "readOnly": true}
                ],
                "flow": [
                    {"from": "lead", "to": "writer", "note": "the outline"},
                    {"from": "writer", "to": "qa", "note": "the draft", "colour": "teal"}
                ],
                "layout": {"lead": {"x": 0, "y": 40}, "@merge": {"x": 640, "y": 40}}
            })
            .to_string(),
        )
        .unwrap();
        assert!(validate(&t).ok(), "{:?}", validate(&t).errors);
        assert_eq!(t.flow[1].note, "the draft");
        // The handoff's own unknowns and the editor's layout come back as
        // they were.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["flow"][1]["colour"], "teal");
        assert_eq!(back["layout"]["@merge"]["x"], 640);
        assert!(back["flow"][0].get("extra").is_none());
        // No flow: none written.
        let plain = serde_json::to_value(Template::default()).unwrap();
        assert!(plain.get("flow").is_none());

        let mut bad = t.clone();
        bad.flow = vec![
            handoff("writer", "nobody", ""),
            handoff("ghost", "qa", ""),
            handoff("qa", "qa", ""),
            handoff("writer", "qa", ""),
            handoff("writer", "qa", ""),
            handoff("lead", "writer", &"x".repeat(HANDOFF_NOTE_MAX + 1)),
        ];
        let r = validate(&bad);
        let paths: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "flow[0].to",
                "flow[1].from",
                "flow[2]",
                "flow[4]",
                "flow[5].note"
            ]
        );
        assert_eq!(
            r.errors[2].message,
            "A role cannot hand its work to itself."
        );
        assert_eq!(r.errors[3].message, "This handoff is there twice.");
    }

    #[test]
    fn a_role_may_name_the_computer_it_runs_on() {
        let t = parse(
            &json!({
                "id": "cross",
                "name": "Cross-platform",
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "windows", "title": "Windows", "machine": "DESKTOP-PC",
                     "paths": ["src/win/**"]},
                    {"id": "ios", "title": "iOS", "machine": "os:macos"},
                    {"id": "here", "title": "Here", "machine": "  "}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(t.roles[1].machine_spec(), Some("DESKTOP-PC"));
        assert_eq!(t.roles[2].machine_spec(), Some("os:macos"));
        assert_eq!(t.roles[3].machine_spec(), None, "empty: this computer");
        assert_eq!(t.roles[0].machine_spec(), None);
        // Kept as written on a round trip; absent stays absent.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["roles"][1]["machine"], "DESKTOP-PC");
        assert!(back["roles"][0].get("machine").is_none());
        // What is not a computer, or a lead elsewhere, is refused; a
        // worktree flag there is only a warning.
        let mut bad = t.clone();
        bad.roles[0].machine = Some("DESKTOP-PC".into());
        bad.roles[1].machine = Some("os:beos".into());
        bad.roles[2].machine = Some("x".repeat(MACHINE_MAX + 1));
        bad.roles[3].machine = Some("PC\u{7}".into());
        bad.roles[3].worktree = true;
        let r = validate(&bad);
        let errors: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        for want in [
            "roles[0].machine",
            "roles[1].machine",
            "roles[2].machine",
            "roles[3].machine",
        ] {
            assert!(errors.contains(&want), "missing {want} in {errors:?}");
        }
        let lead = r
            .errors
            .iter()
            .find(|i| i.path == "roles[0].machine")
            .unwrap();
        assert!(
            lead.message.contains("The lead runs on the computer"),
            "{lead:?}"
        );
        let mut flagged = t.clone();
        flagged.roles[1].worktree = true;
        let r = validate(&flagged);
        assert!(r.ok());
        assert_eq!(r.warnings[0].path, "roles[1].worktree");
        // A computer nobody paired is a warning at template time.
        let unpaired = |spec: &str| {
            (spec == "DESKTOP-PC").then(|| "No paired computer is called it.".to_string())
        };
        let warnings = machine_warnings(&t, &unpaired, &|_| None);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].path, "roles[1].machine");
        let every = |_: &str| Some("x".to_string());
        assert!(machine_warnings(&bad, &every, &every)
            .iter()
            .all(|w| w.path != "roles[0].machine" && w.path != "roles[1].machine"));
    }

    #[test]
    fn a_check_may_name_the_computer_it_runs_on() {
        let with = |check: Value| {
            let mut t = builtins()[0].clone();
            t.integration.gate_runner = Some(GateRunner::Auto);
            t.integration.checks = vec![serde_json::from_value(check).unwrap()];
            t
        };
        let check = |over: Value| {
            let mut v = json!({ "id": "windows", "cmd": "npm test", "machine": "os:windows" });
            for (k, x) in over.as_object().unwrap() {
                v[k] = x.clone();
            }
            with(v)
        };
        let t = check(json!({}));
        assert!(validate(&t).ok(), "{:?}", validate(&t));
        assert_eq!(t.integration.checks[0].machine_spec(), Some("os:windows"));
        // A paired computer gives a run two hours at most.
        let of = |t: &Template| t.check_minutes(t.checks().last().unwrap());
        let mut long = check(json!({ "minutes": 120 }));
        assert!(validate(&long).ok());
        assert_eq!(of(&long), 120);
        long.integration.checks[0].minutes = None;
        long.integration.gate_minutes = Some(200);
        assert_eq!(of(&long), 120, "the gate's minutes, as far as they go");
        long.integration.checks[0].machine = Some("  ".into());
        assert_eq!(of(&long), 200, "no computer named: this one");
        for (over, at) in [
            (json!({ "machine": "os:beos" }), "machine"),
            (json!({ "machine": "x".repeat(MACHINE_MAX + 1) }), "machine"),
            (json!({ "minutes": 121 }), "minutes"),
        ] {
            let r = validate(&check(over.clone()));
            let paths: Vec<&str> = r.errors.iter().map(|e| e.path.as_str()).collect();
            assert_eq!(paths, [format!("integration.checks[0].{at}")], "{over}");
        }
        // Mother Claude runs checks, or nobody does by itself.
        let mut lead = check(json!({}));
        lead.integration.gate_runner = None;
        let r = validate(&lead);
        let warned = |w: &&Issue| w.path == "integration.checks[0].machine";
        assert!(r.ok() && r.warnings.iter().any(|w| warned(&w)), "{r:?}");
        // One nothing paired is, is a warning at template time.
        let why = |spec: &str| Some(format!("no {spec}"));
        let warnings = machine_warnings(&t, &|_| None, &why);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].path, "integration.checks[0].machine");
        assert_eq!(warnings[0].message, "no os:windows");
    }

    #[test]
    fn the_teams_a_template_names_are_checked() {
        let valid = || builtins().remove(0);
        let named = |teams: serde_json::Value| -> Report {
            let mut t = valid();
            t.teams = serde_json::from_value(teams).unwrap();
            validate(&t)
        };
        let slot = |id: &str| serde_json::json!({ "id": id, "title": "Pay", "template": "module" });
        let ok = named(serde_json::json!([
            { "id": "pay", "title": "Payments", "description": "Cards.", "template": "module",
              "owns": ["src/pay/**"] },
            { "id": "map", "title": "Map", "template": "mini-app", "mount": "apps/map/" }
        ]));
        assert!(ok.ok() && ok.warnings.is_empty(), "{ok:?}");
        let field = |teams: serde_json::Value| {
            let r = named(teams);
            r.errors.first().map(|e| e.path.clone()).unwrap_or_default()
        };
        let with = |k: &str, v: serde_json::Value| {
            let mut s = slot("pay");
            s[k] = v;
            field(serde_json::json!([s]))
        };
        assert_eq!(with("id", "Pay!".into()), "teams[0].id");
        assert_eq!(with("title", " ".into()), "teams[0].title");
        assert_eq!(with("template", "".into()), "teams[0].template");
        assert_eq!(with("template", valid().id.into()), "teams[0].template");
        assert_eq!(
            with("owns", serde_json::json!(["../x"])),
            "teams[0].owns[0]"
        );
        for bad in ["/apps/pay", ".", "..", "apps/*", ""] {
            assert_eq!(with("mount", bad.into()), "teams[0].mount", "{bad}");
        }
        assert_eq!(
            field(serde_json::json!([slot("a"), slot("a")])),
            "teams[1].id"
        );
        let many: Vec<_> = (0..=MAX_TEAMS).map(|i| slot(&format!("t{i}"))).collect();
        assert_eq!(field(serde_json::json!(many)), "teams");
        // One repository inside another's folder.
        let at = |id: &str, m: &str| {
            let mut s = slot(id);
            s["mount"] = m.into();
            s
        };
        assert_eq!(
            field(serde_json::json!([at("a", "apps"), at("b", "apps/pay")])),
            "teams[1].mount"
        );
        assert_eq!(
            field(serde_json::json!([at("a", "apps"), at("b", "apps2")])),
            ""
        );
        // Two that own the same files: said, not refused.
        let mut twice = [slot("a"), slot("b")];
        for s in &mut twice {
            s["owns"] = serde_json::json!(["src/pay/**"]);
        }
        let r = named(serde_json::json!(twice));
        assert!(r.ok());
        assert_eq!(r.warnings[0].path, "teams[1].owns[0]");
        // Written as before without any.
        assert!(!serde_json::to_string(&valid()).unwrap().contains("teams"));
    }

    #[test]
    fn a_template_names_the_folders_its_roles_work_in() {
        let t = parse(
            &json!({
                "id": "several",
                "name": "Several projects",
                "folders": [
                    {"id": "api", "title": "The API", "description": "The server's repository."},
                    {"id": "docs", "title": "Docs", "optional": true, "future": 1}
                ],
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true, "addFolders": ["api", "docs"]},
                    {"id": "backend", "title": "Backend", "folder": "api", "worktree": true,
                     "paths": ["src/**"], "addFolders": ["home"]},
                    {"id": "writer", "title": "Writer", "folder": "docs"},
                    {"id": "scout", "title": "Scout", "folder": "  "}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(t.roles[1].folder_slot(), Some("api"));
        assert_eq!(t.roles[3].folder_slot(), None, "empty: the home folder");
        assert_eq!(t.roles[0].folder_slot(), None);
        assert!(t.folder("docs").unwrap().optional);
        assert!(t.folder("home").is_none());
        // Kept as written on a round trip; a template without folders gains
        // nothing.
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["folders"][1]["future"], 1);
        assert_eq!(back["roles"][1]["folder"], "api");
        assert_eq!(back["roles"][1]["addFolders"][0], "home");
        assert!(back["folders"][0].get("optional").is_none());
        // Only Several projects and Across your computers name folders.
        let with_folders = ["several-projects", "across-computers"];
        for b in builtins()
            .iter()
            .filter(|b| !with_folders.contains(&b.id.as_str()))
        {
            let v = serde_json::to_value(b).unwrap();
            assert!(v.get("folders").is_none(), "{}", b.id);
            assert!(v["roles"]
                .as_array()
                .unwrap()
                .iter()
                .all(|r| r.get("folder").is_none() && r.get("addFolders").is_none()));
        }

        // What is not a folder of the template is refused, each where it is.
        let mut bad = t.clone();
        bad.folders[0].id = "home".into();
        bad.folders[1].title = " ".into();
        bad.folders.push(FolderSlot {
            id: "docs".into(),
            title: "Again".into(),
            ..Default::default()
        });
        bad.folders.push(FolderSlot {
            id: "Bad Id".into(),
            title: "x".repeat(61),
            description: "y".repeat(301),
            ..Default::default()
        });
        bad.roles[0].folder = Some("docs".into());
        bad.roles[1].folder = Some("nowhere".into());
        bad.roles[1].add_folders = vec!["nowhere".into()];
        bad.roles[2].add_folders = vec!["docs".into(), "home".into(), "home".into()];
        bad.roles[3].folder = Some("home".into());
        let r = validate(&bad);
        let errors: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        for want in [
            "folders[0].id",
            "folders[1].title",
            "folders[2].id",
            "folders[3].id",
            "folders[3].title",
            "folders[3].description",
            "roles[0].folder",
            "roles[1].folder",
            "roles[1].addFolders[0]",
            "roles[2].addFolders[0]",
            "roles[2].addFolders[2]",
            "roles[3].folder",
        ] {
            assert!(errors.contains(&want), "missing {want} in {errors:?}");
        }
        assert!(
            !errors.contains(&"roles[2].addFolders[1]"),
            "the home folder may be added: {errors:?}"
        );
        let message = |path: &str| {
            r.errors
                .iter()
                .find(|i| i.path == path)
                .map(|i| i.message.as_str())
                .unwrap_or_default()
        };
        assert!(message("folders[0].id").contains("\"home\" is the folder the team is started on"));
        assert!(message("folders[2].id").contains("Two folders"));
        assert!(message("roles[0].folder").contains("The lead works in the home folder"));
        assert!(message("roles[2].addFolders[0]").contains("its own folder"));
        assert!(message("roles[2].addFolders[2]").contains("twice"));

        // At most eight besides the home folder, and as many added to a role.
        let mut many = t.clone();
        many.folders = (0..=MAX_FOLDERS)
            .map(|i| FolderSlot {
                id: format!("f{i}"),
                title: format!("Folder {i}"),
                ..Default::default()
            })
            .collect();
        many.roles[1].folder = Some("f0".into());
        many.roles[2].folder = None;
        many.roles[0].add_folders = (0..=MAX_FOLDERS).map(|i| format!("f{i}")).collect();
        many.roles[1].add_folders.clear();
        let r = validate(&many);
        let errors: Vec<&str> = r.errors.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(errors, ["folders", "roles[0].addFolders"], "{:?}", r.errors);
    }

    #[test]
    fn checks_follow_the_gate_each_for_its_folder_and_classes() {
        let t = parse(
            &json!({
                "id": "checked",
                "name": "Checked",
                "folders": [{"id": "api", "title": "The API"}],
                "integration": {
                    "gate": " npm test ", "gateRunner": "auto", "gateMinutes": 20,
                    "checks": [
                        {"id": "lint", "title": "Lint", "cmd": " npm run lint ", "folder": "home",
                         "minutes": 5},
                        {"id": "api-tests", "cmd": "cargo test", "folder": "api",
                         "classes": ["implement"], "future": 1}
                    ]
                },
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "web", "title": "Web", "worktree": true},
                    {"id": "api", "title": "API", "folder": "api", "worktree": true}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        // The gate first, then the checks, each command trimmed.
        let checks = t.checks();
        let ids: Vec<&str> = checks.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, [GATE_CHECK, "lint", "api-tests"]);
        let cmds: Vec<&str> = checks.iter().map(|c| c.cmd.as_str()).collect();
        assert_eq!(cmds, ["npm test", "npm run lint", "cargo test"]);
        assert_eq!(
            t.checks_sha256().unwrap(),
            super::super::board::commands_sha256(&cmds)
        );
        assert_eq!(
            (t.check_minutes(&checks[0]), t.check_minutes(&checks[1])),
            (20, 5)
        );
        assert_eq!(t.check_minutes(&checks[2]), 20);
        // Home is the home folder's; a slot is its roles'; classes as a
        // stage's.
        assert!(checks[1].covers(None, Some("fix")) && !checks[1].covers(Some("api"), None));
        assert!(checks[2].covers(Some("api"), Some("implement")));
        assert!(!checks[2].covers(Some("api"), Some("test")) && !checks[2].covers(None, None));
        assert!(checks[0].covers(Some("api"), None) && checks[0].covers(None, Some("test")));
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["integration"]["checks"][1]["future"], 1);
        assert!(back["integration"]["checks"][1].get("title").is_none());
        // With the gate alone, its hash is the command's own, as a running
        // team keeps it: nobody is asked again.
        let mut alone = t.clone();
        alone.integration.checks.clear();
        assert_eq!(
            alone.checks_sha256().unwrap(),
            crate::claude::secrets::sha256_hex(b"npm test")
        );
        // Checks without a gate run too; nothing at all runs nothing.
        let mut no_gate = t.clone();
        no_gate.integration.gate = None;
        assert!(no_gate.runs_unasked() && validate(&no_gate).ok());
        no_gate.integration.checks.clear();
        assert!(!no_gate.runs_unasked() && no_gate.checks_sha256().is_none());
        // Each problem, where it is.
        let paths =
            |r: &Report| -> Vec<String> { r.errors.iter().map(|i| i.path.clone()).collect() };
        let check = |v: Value| -> Template {
            let mut b = back.clone();
            b["integration"]["checks"] = json!([v]);
            serde_json::from_value(b).unwrap()
        };
        for (v, at) in [
            (json!({"id": "Lint", "cmd": "x"}), "id"),
            (json!({"id": "gate", "cmd": "x"}), "id"),
            (
                json!({"id": "x", "title": "t".repeat(CHECK_TITLE_MAX + 1), "cmd": "x"}),
                "title",
            ),
            (json!({"id": "x", "cmd": "  "}), "cmd"),
            (
                json!({"id": "x", "cmd": "x".repeat(COMMAND_MAX + 1)}),
                "cmd",
            ),
            (json!({"id": "x", "cmd": "x", "minutes": 0}), "minutes"),
            (json!({"id": "x", "cmd": "x", "folder": "docs"}), "folder"),
            (
                json!({"id": "x", "cmd": "x", "paths": ["/etc/**"]}),
                "paths[0]",
            ),
            (
                json!({"id": "x", "cmd": "x", "paths": vec!["src/**"; MAX_FILE_GLOBS + 1]}),
                "paths",
            ),
        ] {
            let r = validate(&check(v.clone()));
            assert_eq!(paths(&r), [format!("integration.checks[0].{at}")], "{v}");
        }
        let mut two = back.clone();
        two["integration"]["checks"][1]["id"] = "lint".into();
        let r = validate(&serde_json::from_value(two).unwrap());
        assert_eq!(paths(&r), ["integration.checks[1].id"]);
        let mut many = back.clone();
        many["integration"]["checks"] = json!((0..=MAX_CHECKS)
            .map(|i| json!({"id": format!("c{i}"), "cmd": "true"}))
            .collect::<Vec<_>>());
        let r = validate(&serde_json::from_value(many).unwrap());
        assert_eq!(paths(&r), ["integration.checks"]);
        // A folder nobody but the lead changes, a class that is none.
        let r = validate(&check(
            json!({"id": "x", "cmd": "x", "classes": ["review", "magic"]}),
        ));
        assert!(r.ok(), "{:?}", r.errors);
        let warned: Vec<&str> = r.warnings.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(
            warned,
            [
                "integration.checks[0].classes[0]",
                "integration.checks[0].classes[1]"
            ]
        );
        let mut lead_only = check(json!({"id": "x", "cmd": "x", "folder": "api"}));
        lead_only.roles.retain(|r| r.id != "api");
        let r = validate(&lead_only);
        assert!(r.ok(), "{:?}", r.errors);
        assert_eq!(r.warnings[0].path, "integration.checks[0].folder");
    }

    #[test]
    fn mother_claude_runs_the_gate_only_when_there_is_one_and_in_a_worktree() {
        let t = parse(
            &json!({
                "id": "gated",
                "name": "Gated",
                "integration": {"gate": "  npm test  ", "gateRunner": "auto",
                                "gateMinutes": 45, "future": true},
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "dev", "title": "Dev", "worktree": true, "paths": ["src/**"]}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(t.gate_command(), Some("npm test"));
        assert!(t.runs_unasked());
        assert_eq!(t.gate_minutes(), 45);
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["integration"]["gateRunner"], "auto");
        assert_eq!(back["integration"]["gateMinutes"], 45);
        assert_eq!(back["integration"]["future"], true);
        // The built-ins leave the gate with the lead, but the ones that go
        // the whole way, whose start confirms it; none says how long.
        for b in builtins() {
            let auto = WHOLE_WAY.contains(&b.id.as_str());
            assert_eq!(b.runs_unasked(), auto, "{}", b.id);
            assert_eq!(b.gate_minutes(), DEFAULT_GATE_MINUTES);
            let v = serde_json::to_value(&b).unwrap();
            assert_eq!(
                v["integration"].get("gateRunner").is_some(),
                auto,
                "{}",
                b.id
            );
            assert!(v["integration"].get("gateMinutes").is_none(), "{}", b.id);
        }
        // So do "lead" and a runner a newer version knows.
        for runner in ["lead", "robot"] {
            let mut v = back.clone();
            v["integration"]["gateRunner"] = runner.into();
            let t: Template = serde_json::from_value(v).unwrap();
            assert_eq!(t.integration.gate_runner, Some(GateRunner::Lead));
            assert!(!t.runs_unasked());
            assert!(validate(&t).ok());
        }
        let paths =
            |r: &Report| -> Vec<String> { r.errors.iter().map(|i| i.path.clone()).collect() };
        // Without a command there is nothing to run.
        let mut none = t.clone();
        none.integration.gate = Some(" ".into());
        assert!(!none.runs_unasked());
        let r = validate(&none);
        assert_eq!(paths(&r), ["integration.gateRunner"]);
        assert!(r.errors[0].message.contains("write its command (gate)"));
        // Minutes out of range: refused, and the default meanwhile.
        for m in [0, GATE_MINUTES_MAX + 1] {
            let mut long = t.clone();
            long.integration.gate_minutes = Some(m);
            assert_eq!(paths(&validate(&long)), ["integration.gateMinutes"]);
            assert_eq!(long.gate_minutes(), DEFAULT_GATE_MINUTES);
        }
        // Only in a role's own worktree: the lead runs it for the others
        // (a role that changes nothing has no work to gate).
        let mut shared = t.clone();
        shared.roles.push(RoleDef {
            id: "scout".into(),
            title: "Scout".into(),
            read_only: true,
            ..Default::default()
        });
        assert!(validate(&shared).warnings.is_empty());
        shared.roles.push(RoleDef {
            id: "docs".into(),
            title: "Docs".into(),
            ..Default::default()
        });
        let r = validate(&shared);
        assert!(r.ok(), "{:?}", r.errors);
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert_eq!(r.warnings[0].path, "integration.gateRunner");
        assert!(
            r.warnings[0]
                .message
                .ends_with("the lead runs it for the tasks of docs."),
            "{:?}",
            r.warnings
        );
        // Work brought back from another computer too, once a check names
        // one; before that the lead runs it on that work.
        let mut away = shared.clone();
        away.roles[3].machine = Some("os:windows".into());
        let r = validate(&away);
        assert!(
            r.warnings[0].message.ends_with("for the tasks of docs."),
            "{:?}",
            r.warnings
        );
        away.integration.checks = vec![Check {
            id: "windows".into(),
            title: "On Windows".into(),
            cmd: "npm test".into(),
            machine: Some("os:windows".into()),
            ..Default::default()
        }];
        assert_eq!(validate(&away), Report::default());
        shared.roles[1].worktree = false;
        let r = validate(&shared);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(
            r.warnings[0]
                .message
                .starts_with("No role works in a worktree of its own"),
            "{:?}",
            r.warnings
        );
    }

    #[test]
    fn a_read_only_role_needs_a_worktree_only_to_try_what_it_reviews() {
        let mut t = parse(
            &json!({
                "id": "tried",
                "name": "Tried",
                "roles": [
                    {"id": "lead", "title": "Lead", "lead": true},
                    {"id": "dev", "title": "Dev", "worktree": true},
                    {"id": "tester", "title": "Tester", "readOnly": true, "worktree": true}
                ]
            })
            .to_string(),
        )
        .unwrap();
        let warned = |t: &Template| -> Vec<String> {
            let r = validate(t);
            assert!(r.ok(), "{:?}", r.errors);
            r.warnings.into_iter().map(|i| i.path).collect()
        };
        assert_eq!(warned(&t), ["roles[2].worktree"]);
        // A stage that names it, or its kind: it builds and runs the work.
        for by in ["tester", "testers"] {
            t.roles[2].kind = (by == "testers").then(|| by.to_string());
            t.review = Some(Review {
                stages: vec![Stage {
                    id: "tried".into(),
                    by: by.into(),
                    ..Default::default()
                }],
                ..Default::default()
            });
            assert_eq!(warned(&t), [""; 0], "{by}");
        }
    }

    #[test]
    fn a_goals_finish_step_needs_the_teams_branch_and_another_to_take_it() {
        let t = parse(
            &json!({
                "id": "merging",
                "name": "Merging",
                "integration": {"branch": "team/login", "finish": "merge", "target": "main"},
                "approvals": {"plan": "user", "finish": "user"},
                "roles": [{"id": "lead", "title": "Lead", "lead": true}]
            })
            .to_string(),
        )
        .unwrap();
        let r = validate(&t);
        assert!(r.ok(), "{:?}", r.errors);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_eq!(t.finish_step(), FinishStep::Merge);
        assert_eq!(t.team_branch(), Some("team/login"));
        assert_eq!(t.finish_target(), Some("main"));
        assert!(t.finish_by_user() && t.plans_by_user());
        let back = serde_json::to_value(&t).unwrap();
        assert_eq!(back["integration"]["finish"], "merge");
        assert_eq!(back["approvals"], json!({"plan": "user", "finish": "user"}));
        // The lead's (the default) is left out, as before this.
        let mut lead = t.clone();
        lead.approvals.finish = Approver::Lead;
        let v = serde_json::to_value(&lead).unwrap();
        assert_eq!(v["approvals"], json!({"plan": "user"}));
        // A step a newer version knows reads as keep; the built-ins keep.
        let mut v = back.clone();
        v["integration"]["finish"] = "squash".into();
        let future: Template = serde_json::from_value(v).unwrap();
        assert_eq!(future.finish_step(), FinishStep::Keep);
        // The built-ins keep the work on the team's branch once you gave
        // the final verdict, but the ones that go the whole way merge it.
        for b in builtins() {
            let step = match WHOLE_WAY.contains(&b.id.as_str()) {
                true => FinishStep::Merge,
                false => FinishStep::Keep,
            };
            assert_eq!(b.finish_step(), step, "{}", b.id);
            assert!(b.finish_by_user(), "{}", b.id);
        }
        let paths =
            |r: &Report| -> Vec<String> { r.errors.iter().map(|i| i.path.clone()).collect() };
        // A pull request too needs both branches, and two of them.
        let mut pr = t.clone();
        pr.integration.finish = Some(FinishStep::Pr);
        pr.integration.target = None;
        let r = validate(&pr);
        assert_eq!(paths(&r), ["integration.target"]);
        assert!(r.errors[0]
            .message
            .contains("pull request is opened against"));
        pr.integration.target = Some("team/login".into());
        assert_eq!(paths(&validate(&pr)), ["integration.target"]);
        pr.integration.branch = None;
        pr.integration.target = Some("main".into());
        assert_eq!(paths(&validate(&pr)), ["integration.finish"]);
        pr.integration.target = Some("-main".into());
        assert_eq!(paths(&validate(&pr)), ["integration.target"]);
        // Keeping the work needs neither: a target is then only a warning.
        let mut keep = t.clone();
        keep.integration.finish = None;
        let r = validate(&keep);
        assert!(r.ok(), "{:?}", r.errors);
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert_eq!(r.warnings[0].path, "integration.target");
    }

    #[test]
    fn the_store_keeps_user_templates_private_and_builtins_fixed() {
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::load(Some(dir.path()));
        assert_eq!(store.all().len(), builtins().len());
        assert_eq!(
            store.save(builtins().remove(0), true).unwrap_err().code(),
            "builtin_template"
        );
        let copy = store.duplicate("software-delivery", None).unwrap();
        assert_eq!(copy.id, "software-delivery-copy");
        // A copy keeps the built-in's category and examples.
        let original = builtins().remove(0);
        assert_eq!(copy.category, original.category);
        assert_eq!(copy.examples, original.examples);
        assert_eq!(copy.name, "Software delivery (copy)");
        let again = store.duplicate("software-delivery", Some("Ours")).unwrap();
        assert_eq!(again.id, "software-delivery-copy-2");
        let file = dir.path().join("workflows/software-delivery-copy.json");
        assert!(file.is_file());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // An invalid edit is refused; a valid one is saved.
        let mut bad = copy.clone();
        bad.roles.clear();
        assert_eq!(
            store.save(bad, false).unwrap_err().code(),
            "invalid_template"
        );
        let mut good = copy.clone();
        good.name = "Renamed".into();
        store.save(good, false).unwrap();
        // A fresh store reads them back; an unreadable file is skipped.
        std::fs::write(dir.path().join("workflows/broken.json"), "{nope").unwrap();
        let reread = TemplateStore::load(Some(dir.path()));
        assert_eq!(
            reread.get("software-delivery-copy").unwrap().0.name,
            "Renamed"
        );
        assert_eq!(reread.all().len(), builtins().len() + 2);
        reread.remove("software-delivery-copy").unwrap();
        assert!(!file.exists());
        assert_eq!(
            reread.remove("software-delivery").unwrap_err().code(),
            "builtin_template"
        );
        assert_eq!(
            reread.remove("missing").unwrap_err().code(),
            "template_not_found"
        );
        // Without a data dir nothing touches the disk.
        let mem = TemplateStore::load(None);
        mem.duplicate("research", None).unwrap();
        assert_eq!(mem.all().len(), builtins().len() + 1);
    }

    /// A save keeps the version it replaces (the last 20), bringing one
    /// back saves it as the newest, and they go with their template.
    #[test]
    fn a_template_keeps_its_earlier_versions_and_brings_one_back() {
        use crate::orchestration::revisions;
        let dir = tempfile::tempdir().unwrap();
        let store = TemplateStore::load(Some(dir.path()));
        let first = store.duplicate("research", Some("Mine")).unwrap();
        let id = first.id.clone();
        assert!(store.revisions(&id).unwrap().is_empty());
        // A save that changes nothing keeps nothing.
        store.save(first.clone(), false).unwrap();
        assert!(store.revisions(&id).unwrap().is_empty());
        let mut second = first.clone();
        second.name = "Mine, second".into();
        store.save(second.clone(), false).unwrap();
        let kept = store.revisions(&id).unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].n, &kept[0].value), (1, &first));
        assert!(kept[0].saved_at > 0 && kept[0].replaced_at >= kept[0].saved_at);
        let listed = |s: &TemplateStore| {
            s.all()
                .into_iter()
                .find(|e| e.template.id == id)
                .map(|e| e.revisions)
        };
        assert_eq!(listed(&store), Some(1));
        // Back: saved as the newest, the one it replaced kept in its turn.
        assert_eq!(store.restore(&id, 1).unwrap(), first);
        assert_eq!(store.get(&id).unwrap().0, first);
        let kept = store.revisions(&id).unwrap();
        assert_eq!(kept.iter().map(|r| r.n).collect::<Vec<_>>(), vec![2, 1]);
        assert_eq!(kept[0].value, second);
        // An unknown version, a built-in, an unknown template.
        assert_eq!(
            store.revision(&id, 9).unwrap_err().code(),
            "revision_not_found"
        );
        assert_eq!(
            store.restore("research", 1).unwrap_err().code(),
            "revision_not_found"
        );
        assert!(store.revisions("research").unwrap().is_empty());
        assert_eq!(
            store.revisions("missing").unwrap_err().code(),
            "template_not_found"
        );
        // A version that does not pass today is refused as any save is.
        let history = dir.path().join("workflows").join(HISTORY_DIR).join(&id);
        let mut bad = first.clone();
        bad.roles.clear();
        assert_eq!(revisions::push(&history, 20, 0, 0, &bad).unwrap(), 3);
        assert_eq!(
            store.restore(&id, 3).unwrap_err().code(),
            "invalid_template"
        );
        assert_eq!(store.get(&id).unwrap().0, first);
        // The last 20 are kept, and a fresh store reads them; they are no
        // templates of their own.
        for i in 0..25 {
            let mut t = first.clone();
            t.name = format!("Mine {i}");
            store.save(t, false).unwrap();
        }
        let again = TemplateStore::load(Some(dir.path()));
        let kept = again.revisions(&id).unwrap();
        assert_eq!(kept.len(), revisions::KEEP);
        assert_eq!(kept[0].value.name, "Mine 23");
        assert_eq!(again.all().len(), builtins().len() + 1);
        assert_eq!(listed(&again), Some(revisions::KEEP));
        // They go with their template.
        again.remove(&id).unwrap();
        assert!(!history.exists());
        // Without a data dir nothing is kept.
        let mem = TemplateStore::load(None);
        let t = mem.duplicate("research", None).unwrap();
        let mut changed = t.clone();
        changed.name = "Changed".into();
        mem.save(changed, false).unwrap();
        assert!(mem.revisions(&t.id).unwrap().is_empty());
    }

    /// A template of the user's whose id a built-in took since it was saved
    /// goes on under the first free `<id>-2`, `<id>-3`…, its file with it;
    /// nothing of the user's is overwritten or dropped.
    #[test]
    fn a_users_template_whose_id_a_builtin_took_goes_on_under_another() {
        let dir = tempfile::tempdir().unwrap();
        let workflows = dir.path().join("workflows");
        std::fs::create_dir_all(&workflows).unwrap();
        let mine = |id: &str, name: &str| {
            json!({ "id": id, "name": name,
                    "roles": [{"id": "boss", "title": "Boss", "lead": true}] })
            .to_string()
        };
        // Theirs, and two of theirs that hold the next ids: one by its id,
        // one by its file's name.
        std::fs::write(
            workflows.join("several-projects.json"),
            mine("several-projects", "Ours"),
        )
        .unwrap();
        std::fs::write(
            workflows.join("several-projects-2.json"),
            mine("several-projects-2", "Two"),
        )
        .unwrap();
        std::fs::write(
            workflows.join("several-projects-3.json"),
            mine("three", "Three"),
        )
        .unwrap();
        let store = TemplateStore::load(Some(dir.path()));
        let (moved, builtin) = store.get("several-projects-4").expect("goes on");
        assert!(!builtin);
        assert_eq!(moved.name, "Ours");
        assert!(store.get("several-projects").unwrap().1, "the built-in");
        assert_eq!(store.get("several-projects-2").unwrap().0.name, "Two");
        assert_eq!(store.get("three").unwrap().0.name, "Three");
        assert!(!workflows.join("several-projects.json").exists());
        let file = std::fs::read_to_string(workflows.join("several-projects-4.json")).unwrap();
        assert_eq!(parse(&file).unwrap().id, "several-projects-4");
        // Read again, it stays as it is.
        let again = TemplateStore::load(Some(dir.path()));
        assert_eq!(again.all().len(), store.all().len());
        // The longest id stays within its limit.
        let long = "a".repeat(TEMPLATE_ID_MAX);
        assert_eq!(free_id(&long, |_| false).len(), TEMPLATE_ID_MAX);
        assert!(free_id(&long, |_| false).ends_with("a-2"));
    }
}
