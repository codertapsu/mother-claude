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

use crate::claude::owned::{EFFORT_LEVELS, PERMISSION_MODES, SAFE_MODES};

/// Longest template id.
pub const TEMPLATE_ID_MAX: usize = 64;
/// Longest role id (it names the role's worktree and is part of its session
/// name).
pub const ROLE_ID_MAX: usize = 32;
/// Roles in one template.
pub const MAX_ROLES: usize = 12;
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

/// Folders a template may name besides the home folder.
pub const MAX_FOLDERS: usize = 8;
/// Longest folder slot id.
pub const FOLDER_ID_MAX: usize = 32;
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
    /// A Claude Code model alias (`opus`, `sonnet`, `haiku`, `fable`) or id.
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
    /// that lets this one run. Absent (or empty): the team's own computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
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

impl RoleDef {
    /// The permission mode its sessions start in.
    pub fn mode(&self) -> &str {
        self.permission_mode.as_deref().unwrap_or("default")
    }

    /// The computer it runs on when that is another one (`machine`, not
    /// empty).
    pub fn machine_spec(&self) -> Option<&str> {
        self.machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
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
        super::board::RoleRef::new(&self.id, self.kind_name())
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
    /// task without a class too.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub classes: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Stage {
    /// Whether it reviews a task of `class`. A task without one is of class
    /// `other`, as the router has it: the classifier found none.
    pub fn covers(&self, class: Option<&str>) -> bool {
        let class = class
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or(OTHER_CLASS);
        self.classes.is_empty() || self.classes.iter().any(|x| x == class)
    }
}

/// The class of a task the classifier could not tell.
pub const OTHER_CLASS: &str = "other";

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

/// A workflow template.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Template {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub roles: Vec<RoleDef>,
    /// The folders its team works in besides the home folder (the project a
    /// team is started on, where the lead works).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folders: Vec<FolderSlot>,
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

    /// Whether Mother Claude runs code of its own accord for it: its gate,
    /// on every worker's finished task, approved by nobody at each run —
    /// so starting or resuming it needs the dangerous right and the
    /// command confirmed (docs/TEAMS.md "The gate").
    pub fn runs_unasked(&self) -> bool {
        self.integration.gate_runner == Some(GateRunner::Auto) && self.gate_command().is_some()
    }

    /// How long Mother Claude gives the gate ([`Integration::gate_minutes`]).
    pub fn gate_minutes(&self) -> u32 {
        self.integration
            .gate_minutes
            .filter(|m| (1..=GATE_MINUTES_MAX).contains(m))
            .unwrap_or(DEFAULT_GATE_MINUTES)
    }
}

/// One problem in a template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    /// Where (`roles[2].paths[0]`), empty for the whole template.
    pub path: String,
    pub message: String,
}

/// What [`validate`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.errors.is_empty()
    }

    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(Issue {
            path: path.into(),
            message: message.into(),
        });
    }

    fn warn(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.warnings.push(Issue {
            path: path.into(),
            message: message.into(),
        });
    }

    /// The first error, for a one-line refusal.
    pub fn first_error(&self) -> Option<String> {
        self.errors.first().map(|i| {
            if i.path.is_empty() {
                i.message.clone()
            } else {
                format!("{}: {}", i.path, i.message)
            }
        })
    }
}

/// A relative path or glob that stays inside the folder it is relative to.
pub(crate) fn is_inside_relative(p: &str) -> bool {
    let p = p.trim();
    !p.is_empty()
        && !crate::claude::paths::is_absolute_anywhere(p)
        && !p.starts_with('~')
        && !p.split(['/', '\\']).any(|c| c == "..")
}

/// Every problem of a template.
pub fn validate(t: &Template) -> Report {
    let mut r = Report::default();
    if !is_id(&t.id, TEMPLATE_ID_MAX) {
        r.error(
            "id",
            format!("Use lower case letters, digits and - (at most {TEMPLATE_ID_MAX})."),
        );
    }
    if t.name.trim().is_empty() {
        r.error("name", "Give the template a name.");
    } else if t.name.chars().count() > 80 {
        r.error("name", "At most 80 characters.");
    }
    if t.description.chars().count() > 2000 {
        r.error("description", "At most 2000 characters.");
    }
    if t.roles.is_empty() {
        r.error("roles", "A team needs at least one role.");
    }
    if t.roles.len() > MAX_ROLES {
        r.error("roles", format!("At most {MAX_ROLES} roles."));
    }
    let leads = t.roles.iter().filter(|x| x.lead).count();
    if !t.roles.is_empty() && leads == 0 {
        r.error("roles", "Make one role the lead (\"lead\": true).");
    }
    if leads > 1 {
        r.error("roles", "Only one role can be the lead.");
    }
    if t.folders.len() > MAX_FOLDERS {
        r.error(
            "folders",
            format!("At most {MAX_FOLDERS} folders besides the home folder."),
        );
    }
    let mut slots: Vec<&str> = Vec::new();
    for (i, f) in t.folders.iter().enumerate() {
        let at = |x: &str| format!("folders[{i}].{x}");
        if !is_id(&f.id, FOLDER_ID_MAX) {
            r.error(
                at("id"),
                format!("Use lower case letters, digits and - (at most {FOLDER_ID_MAX})."),
            );
        } else if f.id == HOME_FOLDER {
            r.error(
                at("id"),
                "\"home\" is the folder the team is started on; give this one another id.",
            );
        } else if slots.contains(&f.id.as_str()) {
            r.error(at("id"), format!("Two folders are called {:?}.", f.id));
        }
        slots.push(&f.id);
        if f.title.trim().is_empty() {
            r.error(at("title"), "Give the folder a title.");
        } else if f.title.chars().count() > 60 {
            r.error(at("title"), "At most 60 characters.");
        }
        if f.description.chars().count() > 300 {
            r.error(at("description"), "At most 300 characters.");
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for (i, role) in t.roles.iter().enumerate() {
        let at = |f: &str| format!("roles[{i}].{f}");
        if !is_id(&role.id, ROLE_ID_MAX) {
            r.error(
                at("id"),
                format!("Use lower case letters, digits and - (at most {ROLE_ID_MAX})."),
            );
        } else if seen.contains(&role.id.as_str()) {
            r.error(at("id"), format!("Two roles are called {:?}.", role.id));
        }
        seen.push(&role.id);
        if role.title.trim().is_empty() {
            r.error(at("title"), "Give the role a title.");
        } else if role.title.chars().count() > 60 {
            r.error(at("title"), "At most 60 characters.");
        }
        if role.description.chars().count() > 300 {
            r.error(at("description"), "At most 300 characters.");
        }
        if role.charter.chars().count() > CHARTER_MAX {
            r.error(at("charter"), format!("At most {CHARTER_MAX} characters."));
        }
        if let Some(m) = &role.model {
            if crate::claude::owned::validate_model(m).is_err() {
                r.error(at("model"), format!("{m:?} is not a model name."));
            }
        }
        if let Some(e) = &role.effort {
            if !EFFORT_LEVELS.contains(&e.as_str()) {
                r.error(
                    at("effort"),
                    format!("Use one of {}.", EFFORT_LEVELS.join(", ")),
                );
            }
        }
        if let Some(m) = &role.permission_mode {
            if !PERMISSION_MODES.contains(&m.as_str()) {
                r.error(
                    at("permissionMode"),
                    format!("Use one of {}.", PERMISSION_MODES.join(", ")),
                );
            } else if !SAFE_MODES.contains(&m.as_str()) {
                r.warn(
                    at("permissionMode"),
                    "Runs without permission prompts: starting this team needs the dangerous \
                     right (this computer, or a device allowed dangerous actions).",
                );
            }
        }
        for (j, p) in role.paths.iter().enumerate() {
            if !is_inside_relative(p) {
                r.error(
                    format!("roles[{i}].paths[{j}]"),
                    "A path glob is relative to the project (no leading /, ~ or ..).",
                );
            }
        }
        if role.paths.len() > 100 {
            r.error(at("paths"), "At most 100 globs.");
        }
        if role.read_only && !role.paths.is_empty() {
            r.warn(
                at("paths"),
                "A read-only role changes nothing: its paths are unused.",
            );
        }
        if role.lead && role.worktree {
            r.warn(
                at("worktree"),
                "The lead usually integrates in the main checkout, not a worktree.",
            );
        }
        if role.read_only && role.worktree {
            r.warn(at("worktree"), "A read-only role needs no worktree.");
        }
        if let Some(b) = role.budget_usd {
            if !(b > 0.0 && b <= BUDGET_MAX_USD) {
                r.error(
                    at("budgetUsd"),
                    format!("A budget above $0 and at most ${BUDGET_MAX_USD:.0}."),
                );
            }
        }
        for (j, d) in role.add_dirs.iter().enumerate() {
            if !is_inside_relative(d) || d.contains(['*', '?', '[']) {
                r.error(
                    format!("roles[{i}].addDirs[{j}]"),
                    "A folder relative to the project (no leading /, ~ or .., no globs).",
                );
            }
        }
        if role.tools.len() > 60 {
            r.error(at("tools"), "At most 60 tools.");
        }
        for (j, tool) in role.tools.iter().enumerate() {
            let ok = !tool.trim().is_empty()
                && tool.len() <= 200
                && !tool.starts_with('-')
                && !tool.chars().any(|c| c.is_control());
            if !ok {
                r.error(format!("roles[{i}].tools[{j}]"), "Not a tool name.");
            }
        }
        for (j, c) in role.classes.iter().enumerate() {
            if !TASK_CLASSES.contains(&c.as_str()) {
                r.warn(
                    format!("roles[{i}].classes[{j}]"),
                    format!(
                        "{c:?} is not a task class ({}); it is ignored.",
                        TASK_CLASSES.join(", ")
                    ),
                );
            }
        }
        if let Some(m) = &role.machine {
            let m = m.trim();
            if m.chars().count() > MACHINE_MAX || m.chars().any(char::is_control) {
                r.error(
                    at("machine"),
                    format!(
                        "A paired computer's name or id (at most {MACHINE_MAX} characters), or \
                         os:windows, os:macos or os:linux."
                    ),
                );
            } else if let Some(os) = m.strip_prefix("os:") {
                if !MACHINE_OSES.contains(&os.trim()) {
                    r.error(
                        at("machine"),
                        "Use os:windows, os:macos or os:linux, or a paired computer's name or id.",
                    );
                }
            }
        }
        if let Some(slot) = role.folder_slot() {
            if role.lead {
                r.error(
                    at("folder"),
                    "The lead works in the home folder: `folder` is for the other roles.",
                );
            } else if slot == HOME_FOLDER {
                r.error(
                    at("folder"),
                    "Leave `folder` out for a role that works in the home folder.",
                );
            } else if !slots.contains(&slot) {
                r.error(at("folder"), format!("No folder is called {slot:?}."));
            }
        }
        if let Some(k) = role.kind_name() {
            let alike = |x: &RoleDef| !std::ptr::eq(x, role) && x.kind_name() == Some(k);
            if role.lead {
                r.error(
                    at("kind"),
                    "The lead is the only one of its kind: `kind` is for the other roles.",
                );
            } else if !is_id(k, ROLE_ID_MAX) {
                r.error(
                    at("kind"),
                    format!("Use lower case letters, digits and - (at most {ROLE_ID_MAX})."),
                );
            } else if t.roles.iter().any(|x| x.id == k) {
                r.error(
                    at("kind"),
                    format!("{k:?} is a role's id: give the kind another name."),
                );
            } else if let Some(other) = t.roles[..i]
                .iter()
                .find(|x| alike(x) && x.folder_slot() != role.folder_slot())
            {
                // A task for the kind is done wherever the role that takes
                // it works.
                r.error(
                    at("kind"),
                    format!(
                        "Roles of one kind work in one folder: {} works in {}.",
                        other.id,
                        other.folder_slot().unwrap_or(HOME_FOLDER)
                    ),
                );
            }
            // Two of them would change one checkout at once: neither has a
            // worktree, writes, and runs here.
            let in_checkout =
                |x: &RoleDef| !x.worktree && !x.read_only && x.machine_spec().is_none();
            if in_checkout(role) && t.roles.iter().any(|x| alike(x) && in_checkout(x)) {
                r.warn(
                    at("worktree"),
                    "Roles of one kind work side by side: give each a worktree, or they change \
                     one checkout at once.",
                );
            }
        }
        if role.add_folders.len() > MAX_FOLDERS {
            r.error(at("addFolders"), format!("At most {MAX_FOLDERS} folders."));
        }
        for (j, f) in role.add_folders.iter().enumerate() {
            let at = format!("roles[{i}].addFolders[{j}]");
            let own = role.folder_slot().unwrap_or(HOME_FOLDER);
            if f != HOME_FOLDER && !slots.contains(&f.as_str()) {
                r.error(at, format!("No folder is called {f:?}."));
            } else if f == own {
                r.error(at, "A role already works in its own folder.");
            } else if role.add_folders[..j].contains(f) {
                r.error(at, format!("{f:?} is there twice."));
            }
        }
        if role.machine_spec().is_some() {
            if role.lead {
                r.error(
                    at("machine"),
                    "The lead runs on the computer that runs the team: `machine` is for the other \
                     roles.",
                );
            }
            if role.worktree {
                r.warn(
                    at("worktree"),
                    "A role on another computer always works in a worktree of its own there: \
                     `worktree` does not apply to it.",
                );
            }
        }
    }
    if let Some(m) = &t.integration.merge_by {
        if !t.roles.iter().any(|x| &x.id == m) {
            r.error("integration.mergeBy", format!("No role is called {m:?}."));
        }
    }
    if t.integration
        .branch
        .as_deref()
        .is_some_and(|b| !is_branch_name(b))
    {
        r.error("integration.branch", "Not a branch name.");
    }
    validate_finish(t, &mut r);
    if t.integration
        .gate
        .as_deref()
        .is_some_and(|g| g.len() > 2000)
    {
        r.error("integration.gate", "At most 2000 characters.");
    }
    validate_gate(t, &mut r);
    if t.idle_stop_minutes.is_some_and(|m| m > 24 * 60) {
        r.error("idleStopMinutes", "At most 1440 (a day); 0 never stops.");
    }
    validate_stages(t, &mut r);
    let mut steps: Vec<(&str, &str)> = Vec::new();
    for (i, h) in t.flow.iter().enumerate() {
        let at = |f: &str| format!("flow[{i}].{f}");
        let from = t.roles.iter().any(|x| x.id == h.from);
        let to = t.roles.iter().any(|x| x.id == h.to);
        if !from {
            r.error(at("from"), format!("No role is called {:?}.", h.from));
        }
        if !to {
            r.error(at("to"), format!("No role is called {:?}.", h.to));
        }
        if from && to {
            // The editor's own words for these (template-graph.ts).
            if h.from == h.to {
                r.error(
                    format!("flow[{i}]"),
                    "A role cannot hand its work to itself.",
                );
            } else if steps.contains(&(h.from.as_str(), h.to.as_str())) {
                r.error(format!("flow[{i}]"), "This handoff is there twice.");
            }
            steps.push((&h.from, &h.to));
        }
        if h.note.chars().count() > HANDOFF_NOTE_MAX {
            r.error(
                at("note"),
                format!("At most {HANDOFF_NOTE_MAX} characters."),
            );
        }
    }
    r
}

/// Whether `b` may be written as a branch's name in a template: one word,
/// never read as an option.
fn is_branch_name(b: &str) -> bool {
    !b.trim().is_empty()
        && b.len() <= 200
        && !b.starts_with('-')
        && !b.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// What the lead does with a goal's work: a merge or a pull request needs
/// the team's branch and another branch to take it.
fn validate_finish(t: &Template, r: &mut Report) {
    if t.integration
        .target
        .as_deref()
        .is_some_and(|b| !is_branch_name(b))
    {
        r.error("integration.target", "Not a branch name.");
        return;
    }
    let step = t.finish_step();
    if step == FinishStep::Keep {
        if t.finish_target().is_some() {
            r.warn(
                "integration.target",
                "It is used only when a goal's work is merged or goes to a pull request \
                 (finish).",
            );
        }
        return;
    }
    if t.team_branch().is_none() {
        r.error(
            "integration.finish",
            "Name the branch the team integrates into (branch): it is what a goal's work is \
             merged from, or pushed.",
        );
    }
    match t.finish_target() {
        None => r.error(
            "integration.target",
            match step {
                FinishStep::Merge => "Say which branch a goal's work is merged into (target).",
                _ => "Say which branch a goal's pull request is opened against (target).",
            },
        ),
        Some(target) if Some(target) == t.team_branch() => r.error(
            "integration.target",
            "The team's own branch cannot take its work: name another branch.",
        ),
        Some(_) => {}
    }
}

/// Who runs the gate, and for how long.
fn validate_gate(t: &Template, r: &mut Report) {
    let i = &t.integration;
    if i.gate_minutes
        .is_some_and(|m| !(1..=GATE_MINUTES_MAX).contains(&m))
    {
        r.error(
            "integration.gateMinutes",
            format!("From 1 to {GATE_MINUTES_MAX} minutes."),
        );
    }
    if i.gate_runner != Some(GateRunner::Auto) {
        return;
    }
    if t.gate_command().is_none() {
        r.error(
            "integration.gateRunner",
            "Mother Claude runs the gate only when there is one: write its command (gate).",
        );
        return;
    }
    // Mother Claude runs it in a role's own worktree only; a role that
    // changes nothing has no work to gate.
    let shared: Vec<&str> = t
        .roles
        .iter()
        .filter(|x| !x.lead && !x.worktree && !x.read_only)
        .map(|x| x.id.as_str())
        .collect();
    if t.roles.iter().all(|x| x.lead || !x.worktree) {
        r.warn(
            "integration.gateRunner",
            "No role works in a worktree of its own: Mother Claude runs the gate only there, so \
             the lead runs it as before.",
        );
    } else if !shared.is_empty() {
        r.warn(
            "integration.gateRunner",
            format!(
                "Mother Claude runs the gate only in a role's own worktree: the lead runs it for \
                 the tasks of {}.",
                shared.join(", ")
            ),
        );
    }
}

/// The problems of a template's review stages.
fn validate_stages(t: &Template, r: &mut Report) {
    let stages = t.stages();
    if stages.len() > MAX_STAGES {
        r.error("review.stages", format!("At most {MAX_STAGES} stages."));
    }
    // A worker that writes in a checkout it shares: the range of its task's
    // work there may hold other roles' commits, which its review reads as
    // the task's (docs/TEAMS.md "A task's diff").
    if !stages.is_empty() {
        for (i, x) in t.roles.iter().enumerate() {
            if !x.lead && !x.read_only && !x.worktree && x.machine_spec().is_none() {
                r.warn(
                    format!("roles[{i}].worktree"),
                    "Its tasks are reviewed on their diff: in a checkout it shares, that diff \
                     may hold other roles' commits too. Give it a worktree of its own.",
                );
            }
        }
    }
    match t.review.as_ref().and_then(|v| v.max_rounds) {
        Some(n) if !(1..=ROUNDS_MAX).contains(&n) => r.error(
            "review.maxRounds",
            format!("From 1 to {ROUNDS_MAX} rounds."),
        ),
        Some(_) if stages.is_empty() && !t.runs_unasked() => r.warn(
            "review.maxRounds",
            "It counts the rounds of review stages, or the failures in a row of the gate Mother \
             Claude runs: without either it is ignored.",
        ),
        _ => {}
    }
    let kinds: Vec<&str> = t.roles.iter().filter_map(RoleDef::kind_name).collect();
    // A word a stage gives the lead or the user that also names one of the
    // roles (but the lead) or a kind would say two things.
    let taken = |word: &str| {
        t.roles
            .iter()
            .any(|x| (x.id == word && !x.lead) || x.kind_name() == Some(word))
    };
    let mut ids: Vec<&str> = Vec::new();
    for (i, s) in stages.iter().enumerate() {
        let at = |f: &str| format!("review.stages[{i}].{f}");
        if !is_id(&s.id, STAGE_ID_MAX) {
            r.error(
                at("id"),
                format!("Use lower case letters, digits and - (at most {STAGE_ID_MAX})."),
            );
        } else if ids.contains(&s.id.as_str()) {
            r.error(at("id"), format!("Two stages are called {:?}.", s.id));
        }
        ids.push(&s.id);
        let by = s.by.trim();
        if by.is_empty() {
            r.error(
                at("by"),
                "Say who reviews here: a role, a kind, \"lead\" or \"user\".",
            );
        } else if by == BY_LEAD || by == BY_USER {
            if taken(by) {
                r.error(
                    at("by"),
                    format!(
                        "A role or a kind is called {by:?}, which here means {}: rename it.",
                        if by == BY_LEAD { "the lead" } else { "you" }
                    ),
                );
            }
        } else if !t.roles.iter().any(|x| x.id == by) && !kinds.contains(&by) {
            r.error(
                at("by"),
                format!("No role or kind is called {by:?} (or write \"lead\" or \"user\")."),
            );
        }
        if s.focus.chars().count() > STAGE_FOCUS_MAX {
            r.error(
                at("focus"),
                format!("At most {STAGE_FOCUS_MAX} characters."),
            );
        }
        for (j, c) in s.classes.iter().enumerate() {
            let at = format!("review.stages[{i}].classes[{j}]");
            if c == "review" {
                r.warn(
                    at,
                    "A review is never reviewed itself: this class is ignored.",
                );
            } else if !TASK_CLASSES.contains(&c.as_str()) {
                r.warn(
                    at,
                    format!(
                        "{c:?} is not a task class ({}); it is ignored.",
                        TASK_CLASSES.join(", ")
                    ),
                );
            }
        }
    }
}

/// Warnings about the computers its roles name (a template-time warning; a
/// start refuses): `check(machine)` says why no paired computer matches
/// it, when none does (`machines::work::roles::spec_warning`). Roles whose
/// `machine` is invalid already have an error, and the lead never runs
/// elsewhere.
pub fn machine_warnings(t: &Template, check: &dyn Fn(&str) -> Option<String>) -> Vec<Issue> {
    t.roles
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.lead)
        .filter_map(|(i, r)| {
            let spec = r.machine_spec()?;
            let os_ok = spec
                .strip_prefix("os:")
                .is_none_or(|os| MACHINE_OSES.contains(&os.trim()));
            if !os_ok || spec.chars().count() > MACHINE_MAX {
                return None;
            }
            check(spec).map(|message| Issue {
                path: format!("roles[{i}].machine"),
                message,
            })
        })
        .collect()
}

/// Parse a template from JSON text: the template, or why it is not one.
pub fn parse(text: &str) -> Result<Template, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("Not JSON: {e}"))?;
    if !v.is_object() {
        return Err("A template is a JSON object.".into());
    }
    serde_json::from_value(v).map_err(|e| format!("Not a template: {e}"))
}

// ─────────────────────────────── built-ins ───────────────────────────────

/// What every coding worker's charter ends with.
const WORKER_HABITS: &str = "Work in small, reviewable steps. Run the tests that cover what you \
change before you report. When the packet is unclear or you need a file another role owns, \
ask the lead instead of guessing.";

#[allow(clippy::too_many_arguments)]
fn role(
    id: &str,
    title: &str,
    description: &str,
    charter: &str,
    model: &str,
    effort: &str,
    mode: &str,
    paths: &[&str],
) -> RoleDef {
    RoleDef {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        charter: charter.into(),
        model: Some(model.into()),
        effort: Some(effort.into()),
        permission_mode: Some(mode.into()),
        paths: paths.iter().map(|p| p.to_string()).collect(),
        ..Default::default()
    }
}

fn classes(list: &[&str]) -> Vec<String> {
    list.iter().map(|c| c.to_string()).collect()
}

fn software_delivery() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Plans the work, writes task packets, reviews and integrates.",
        "You run the delivery of features on this project. Break each request into tasks one \
         role can finish alone, write a packet for each, and merge the work its review passed.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    let mut frontend = role(
        "frontend",
        "Frontend",
        "Builds the user interface.",
        &format!("You build the user interface: components, pages, styles. {WORKER_HABITS}"),
        "sonnet",
        "medium",
        "acceptEdits",
        &[
            "src/app/**",
            "src/components/**",
            "src/pages/**",
            "src/styles/**",
            "frontend/**",
            "web/**",
            "public/**",
        ],
    );
    frontend.worktree = true;
    frontend.budget_usd = Some(5.0);
    frontend.classes = classes(&["implement", "test", "fix"]);
    let mut backend = role(
        "backend",
        "Backend & API",
        "Builds the server side and the API.",
        &format!("You build the server side: the API, data and services. {WORKER_HABITS}"),
        "sonnet",
        "medium",
        "acceptEdits",
        &[
            "src/server/**",
            "src/api/**",
            "server/**",
            "backend/**",
            "api/**",
            "src-tauri/**",
            "migrations/**",
        ],
    );
    backend.worktree = true;
    backend.budget_usd = Some(5.0);
    backend.classes = classes(&["implement", "test", "fix"]);
    let mut scout = role(
        "scout",
        "Scout",
        "Finds things in the code and reports; changes nothing.",
        "You answer questions about the code base: where things are, how they work, what a \
         change would touch. You change nothing; report findings in task_done.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    scout.read_only = true;
    scout.classes = classes(&["search", "summarize", "classify"]);
    let reviewer = reviewer(
        "Reads the workers' changes before the lead does; changes nothing.",
        "You review the changes the frontend and the backend make, before the lead accepts \
         them. You change nothing.",
    );
    Template {
        id: "software-delivery".into(),
        name: "Software delivery".into(),
        description: "A lead with frontend and backend workers in their own worktrees, a \
                      read-only scout, and a reviewer who reads the workers' changes before the \
                      lead does. Adjust the paths to your project's layout (duplicate it first)."
            .into(),
        roles: vec![lead, frontend, backend, scout, reviewer],
        flow: vec![
            handoff("scout", "frontend", "what the code already does"),
            handoff("scout", "backend", "what the code already does"),
        ],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            gate: Some("npm test".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

/// A lead who writes the spec and a plan the user approves, two
/// implementers of one kind who share its queue, each in a worktree of its
/// own, and a reviewer who checks their changes against the spec.
fn spec_driven_delivery() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Writes the spec and the plan, and accepts the work against them.",
        "You write a spec before any code: agree the design with the user, commit it under \
         specs/, then split it into small tasks, each with the files it touches and the check \
         that proves it. Accept work only against the spec.",
        "opus",
        "high",
        "default",
        &["specs/**", "docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    let implementer = |n: u8| {
        let mut r = role(
            &format!("implementer-{n}"),
            &format!("Implementer {n}"),
            "Implements tasks of the approved plan, test first.",
            &format!(
                "You implement one task of the approved spec at a time: first a test that \
                 fails, then the code that makes it pass, then the checks the task names. \
                 {WORKER_HABITS}"
            ),
            "sonnet",
            "medium",
            "acceptEdits",
            &[],
        );
        r.kind = Some("implementer".into());
        r.worktree = true;
        r.budget_usd = Some(5.0);
        r.classes = classes(&["implement", "test", "fix"]);
        r
    };
    let reviewer = reviewer(
        "Checks the implementers' changes against the spec, then their quality; changes \
         nothing.",
        "You check the implementers' changes against the spec and their tasks before the lead \
         accepts them. You change nothing.",
    );
    Template {
        id: "spec-driven-delivery".into(),
        name: "Spec-driven delivery".into(),
        description: "A lead who writes the spec and a plan you approve, two implementers who \
                      share one queue, each in its own worktree, and a reviewer who checks their \
                      changes against the spec."
            .into(),
        roles: vec![lead, implementer(1), implementer(2), reviewer],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            gate: Some("npm test".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

/// One team across projects: the app it is started on, the API the app
/// talks to and, when there is one, a library both use — a worker in each,
/// in its own worktree there — and a reviewer who reads their changes.
fn several_projects() -> Template {
    let mut lead = role(
        "lead",
        "Lead",
        "Plans work that spans the projects, and accepts it.",
        "You plan work that spans several projects: first the contract between them (what one \
         asks of the other, and what it answers), then a task for each project in the order \
         they must land. Accept each against the contract.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "architecture", "review"]);
    lead.add_folders = vec!["api".into(), "library".into()];
    let worker = |id: &str, title: &str, description: &str, charter: &str, folder: Option<&str>| {
        let mut r = role(
            id,
            title,
            description,
            &format!("{charter} {WORKER_HABITS}"),
            "sonnet",
            "medium",
            "acceptEdits",
            &[],
        );
        r.folder = folder.map(str::to_string);
        r.worktree = true;
        r.budget_usd = Some(5.0);
        r.classes = classes(&["implement", "test", "fix"]);
        r
    };
    let mut app = worker(
        "app",
        "App",
        "Works on the app, the project the team is started on.",
        "You build the app, the project this team was started on.",
        None,
    );
    // What the app calls, and what it uses, to read.
    app.add_folders = vec!["api".into(), "library".into()];
    let mut api = worker(
        "api",
        "API",
        "Works on the API, in its own project.",
        "You build the API the app talks to, in its own project.",
        Some("api"),
    );
    api.add_folders = vec!["library".into()];
    let library = worker(
        "library",
        "Library",
        "Works on the library the app and the API share.",
        "You build the library the app and the API share, in its own project.",
        Some("library"),
    );
    let mut reviewer = reviewer(
        "Reads the workers' changes in each project before the lead does; changes nothing.",
        "You review the changes made in each of the projects before the lead accepts them. You \
         change nothing.",
    );
    reviewer.add_folders = vec!["api".into(), "library".into()];
    let slot = |id: &str, title: &str, description: &str, optional: bool| FolderSlot {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        optional,
        ..Default::default()
    };
    Template {
        id: "several-projects".into(),
        name: "Several projects".into(),
        description: "One team across projects: the app it is started on, the API the app talks \
                      to and, if there is one, a library both use, each with a worker of its \
                      own; a reviewer reads their changes."
            .into(),
        folders: vec![
            slot(
                "api",
                "API",
                "The project of the service the app talks to.",
                false,
            ),
            slot(
                "library",
                "Library",
                "A library the app and the API share, if there is one.",
                true,
            ),
        ],
        roles: vec![lead, app, api, library, reviewer],
        flow: vec![
            handoff("library", "api", "the library it changed"),
            handoff("library", "app", "the library it changed"),
            handoff("api", "app", "the API it changed"),
        ],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("lead".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(30),
        approvals: asks_user(),
        review: reviewer_then_lead(),
        ..Default::default()
    }
}

fn content_production() -> Template {
    let mut planner = role(
        "planner",
        "Planner",
        "Plans the piece, assigns the parts and accepts the result.",
        "You plan a piece of content from the brief: its outline, the parts each role makes \
         and the order. Review every part against the brief before you accept it.",
        "opus",
        "high",
        "default",
        &["briefs/**", "*.md"],
    );
    planner.lead = true;
    planner.autostart = true;
    planner.classes = classes(&["plan", "review"]);
    let mut writer = role(
        "scriptwriter",
        "Scriptwriter",
        "Writes scripts and copy.",
        "You write scripts and copy that follow the brief's voice and length.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["scripts/**", "copy/**", "drafts/**"],
    );
    writer.classes = classes(&["implement"]);
    let mut designer = role(
        "designer",
        "Designer",
        "Makes the visual assets.",
        "You make the visual assets the plan asks for (images, layouts, thumbnails) with the \
         tools you have, and describe each one in task_done.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["assets/**", "design/**"],
    );
    designer.classes = classes(&["implement"]);
    let mut producer = role(
        "producer",
        "Producer",
        "Assembles and renders the final media.",
        "You assemble the parts into the final media (for example with ffmpeg or Remotion) \
         and check that it plays.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["build/**", "renders/**", "media/**"],
    );
    producer.classes = classes(&["implement", "ops"]);
    let mut qa = role(
        "qa",
        "QA",
        "Checks every part against a rubric; changes nothing.",
        "You check each part against the brief and a rubric (accuracy, tone, length, \
         technical quality) and report pass or fail with reasons. You change nothing.",
        "opus",
        "medium",
        "plan",
        &[],
    );
    qa.read_only = true;
    qa.classes = classes(&["review"]);
    let mut publisher = role(
        "publisher",
        "Publisher",
        "Prepares the release: titles, descriptions, upload drafts.",
        "You prepare the release: titles, descriptions, tags and upload drafts. Never publish \
         anything without the planner's go.",
        "sonnet",
        "medium",
        "default",
        &["publish/**"],
    );
    publisher.classes = classes(&["ops"]);
    Template {
        id: "content-production".into(),
        name: "Content production".into(),
        description: "From a brief to a finished piece: plan, script, design, produce, check, \
                      publish."
            .into(),
        roles: vec![planner, writer, designer, producer, qa, publisher],
        flow: vec![
            handoff("planner", "scriptwriter", "the outline"),
            handoff("scriptwriter", "designer", "the script"),
            handoff("designer", "producer", "the assets"),
            handoff("producer", "qa", "the cut"),
            handoff("qa", "publisher", "the approved piece"),
        ],
        integration: Integration {
            merge_by: Some("planner".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn research() -> Template {
    let mut lead = role(
        "lead",
        "Research lead",
        "Frames the questions and decides what is known.",
        "You frame the research questions, split them into tasks for the researcher, and \
         decide what is established. Every claim in the report needs a source.",
        "opus",
        "high",
        "default",
        &["reports/**", "*.md"],
    );
    lead.lead = true;
    lead.autostart = true;
    lead.classes = classes(&["plan", "review"]);
    let mut researcher = role(
        "researcher",
        "Researcher",
        "Finds and reads sources, takes notes.",
        "You find and read sources for one question at a time and write notes with a link and \
         the exact passage for every claim.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["notes/**", "sources/**"],
    );
    researcher.classes = classes(&["search", "summarize"]);
    let mut synthesiser = role(
        "synthesiser",
        "Synthesiser",
        "Turns the notes into the report.",
        "You turn the notes into a clear report: findings first, then the evidence, then what \
         is still open.",
        "opus",
        "medium",
        "acceptEdits",
        &["reports/**"],
    );
    synthesiser.classes = classes(&["summarize", "implement"]);
    let mut checker = role(
        "fact-checker",
        "Fact-checker",
        "Checks every claim against its source; changes nothing.",
        "You check each claim of the report against its source and list what does not hold. \
         You change nothing.",
        "sonnet",
        "medium",
        "plan",
        &[],
    );
    checker.read_only = true;
    checker.classes = classes(&["review"]);
    Template {
        id: "research".into(),
        name: "Research & analysis".into(),
        description: "A lead, a researcher, a synthesiser and a fact-checker.".into(),
        roles: vec![lead, researcher, synthesiser, checker],
        flow: vec![
            handoff("researcher", "synthesiser", "the notes"),
            handoff("synthesiser", "fact-checker", "the draft report"),
        ],
        integration: Integration {
            merge_by: Some("lead".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn browser_operations() -> Template {
    let mut operator = role(
        "operator",
        "Operator",
        "Carries out web tasks in the browser on allow-listed sites.",
        "You carry out web tasks in the user's browser on the sites the task names, one step \
         at a time, and stop before anything irreversible (payment, sending, deleting) for the \
         user's approval. Record what you did in runs/.",
        "sonnet",
        "medium",
        "default",
        &["runs/**", "*.md"],
    );
    operator.lead = true;
    operator.autostart = true;
    operator.classes = classes(&["ops", "plan"]);
    let mut verifier = role(
        "verifier",
        "Verifier",
        "Reads the pages again and confirms the result; changes nothing.",
        "You confirm that each web task really happened by reading the pages again. You change \
         nothing and never act on a page.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    verifier.read_only = true;
    verifier.classes = classes(&["review"]);
    Template {
        id: "browser-operations".into(),
        name: "Browser operations".into(),
        description: "An operator that acts in the browser with approvals, and a read-only \
                      verifier."
            .into(),
        roles: vec![operator, verifier],
        flow: vec![handoff("operator", "verifier", "what was done")],
        integration: Integration {
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(15),
        approvals: asks_user(),
        ..Default::default()
    }
}

fn documentation() -> Template {
    let mut editor = role(
        "editor",
        "Editor",
        "Plans the documentation and has the last word.",
        "You plan the documentation: what is missing, what is wrong, who writes what. Edit \
         for accuracy and plain language before you accept a page.",
        "opus",
        "high",
        "default",
        &["docs/**", "*.md"],
    );
    editor.lead = true;
    editor.autostart = true;
    editor.classes = classes(&["plan", "review"]);
    let mut librarian = role(
        "librarian",
        "Librarian",
        "Indexes what exists and finds what is undocumented; changes nothing.",
        "You index what the code and the docs already say and list what is undocumented or \
         out of date, with file references. You change nothing.",
        "haiku",
        "low",
        "plan",
        &[],
    );
    librarian.read_only = true;
    librarian.classes = classes(&["search", "summarize"]);
    let mut writer = role(
        "writer",
        "Writer",
        "Writes and updates pages.",
        "You write and update documentation pages from the packet and the code, with working \
         examples.",
        "sonnet",
        "medium",
        "acceptEdits",
        &["docs/**", "*.md"],
    );
    writer.worktree = true;
    writer.classes = classes(&["implement"]);
    Template {
        id: "documentation".into(),
        name: "Documentation".into(),
        description: "An editor, a read-only librarian and a writer in its own worktree.".into(),
        roles: vec![editor, librarian, writer],
        flow: vec![handoff("librarian", "writer", "what is missing")],
        integration: Integration {
            branch: Some("main".into()),
            merge_by: Some("editor".into()),
            review: Some(true),
            ..Default::default()
        },
        idle_stop_minutes: Some(20),
        approvals: asks_user(),
        ..Default::default()
    }
}

/// The built-in templates' approvals: each goal's plan waits for the user
/// (docs/TEAMS.md "Goals"), and its final review ends with theirs
/// ("Finishing a goal"); a team's start may leave either to the team
/// (`approvals` on `POST /api/teams`).
fn asks_user() -> Approvals {
    Approvals {
        plan: Approver::User,
        finish: Approver::User,
        ..Default::default()
    }
}

/// The built-ins' reviewer: read-only, on the strongest model the
/// built-ins use and never below the roles it reviews (a cheap reviewer
/// misses what it is there to catch), in the default mode, so what it runs
/// asks first.
fn reviewer(description: &str, charter: &str) -> RoleDef {
    let mut r = role(
        "reviewer",
        "Reviewer",
        description,
        charter,
        "opus",
        "high",
        "default",
        &[],
    );
    r.read_only = true;
    r.classes = classes(&["review"]);
    r
}

/// The built-ins' review stages: the reviewer's for the work that changes
/// code, then the lead's for everything.
fn reviewer_then_lead() -> Option<Review> {
    let stage = |id: &str, focus: &str, list: &[&str]| Stage {
        id: id.into(),
        by: id.into(),
        focus: focus.into(),
        classes: classes(list),
        ..Default::default()
    };
    Some(Review {
        stages: vec![
            // What changes code, and what the classifier could not tell.
            stage(
                "reviewer",
                "Does the change do what its task asks, and nothing more? Then: is it well \
                 made?",
                &["implement", "test", "fix", OTHER_CLASS],
            ),
            stage(
                "lead",
                "Does it fit the plan and the rest of the code?",
                &[],
            ),
        ],
        ..Default::default()
    })
}

/// A built-in template's handoff.
fn handoff(from: &str, to: &str, note: &str) -> Handoff {
    Handoff {
        from: from.into(),
        to: to.into(),
        note: note.into(),
        ..Default::default()
    }
}

/// The built-in templates, in the order the UI lists them.
pub fn builtins() -> Vec<Template> {
    vec![
        software_delivery(),
        spec_driven_delivery(),
        several_projects(),
        content_production(),
        research(),
        browser_operations(),
        documentation(),
    ]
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

// ─────────────────────────────── the store ───────────────────────────────

/// A template as listed: built in or the user's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    pub template: Template,
    pub builtin: bool,
    /// What validation says now (a file written by an older or newer version
    /// may not pass).
    pub report: Report,
}

/// Why a template could not be saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("{0}")]
    Invalid(String),
    #[error("The built-in template {0:?} cannot be changed; duplicate it first.")]
    Builtin(String),
    #[error("No template {0:?}.")]
    NotFound(String),
    #[error("A template called {0:?} exists already.")]
    Exists(String),
    #[error("Could not save the template: {0}")]
    Io(String),
}

impl TemplateError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid_template",
            Self::Builtin(_) => "builtin_template",
            Self::NotFound(_) => "template_not_found",
            Self::Exists(_) => "template_exists",
            Self::Io(_) => "template_not_saved",
        }
    }
}

/// The user's templates (`<app data dir>/workflows/<id>.json`) and the
/// built-ins.
#[derive(Debug, Default)]
pub struct TemplateStore {
    dir: Option<PathBuf>,
    user: RwLock<BTreeMap<String, Template>>,
}

impl TemplateStore {
    /// Read the user's templates (an unreadable file is skipped and logged).
    /// One whose id a built-in took since it was saved goes on under the
    /// first free `<id>-2`, `<id>-3`…, its file with it.
    pub fn load(data_dir: Option<&Path>) -> Self {
        let dir = data_dir.map(|d| d.join("workflows"));
        let mut user = BTreeMap::new();
        if let Some(dir) = &dir {
            let mut found: Vec<(PathBuf, Template)> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    let path = e.path();
                    if path.extension().and_then(|x| x.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    match parse(&text) {
                        Ok(t) if is_id(&t.id, TEMPLATE_ID_MAX) => found.push((path, t)),
                        Ok(_) => {
                            tracing::warn!(path = %path.display(), "template with a bad id ignored")
                        }
                        Err(e) => {
                            tracing::warn!(path = %path.display(), error = %e, "unreadable template ignored")
                        }
                    }
                }
            }
            found.sort_by(|a, b| a.0.cmp(&b.0));
            let (built_in, own): (Vec<_>, Vec<_>) =
                found.into_iter().partition(|(_, t)| is_builtin(&t.id));
            for (_, t) in own {
                user.insert(t.id.clone(), t);
            }
            for (path, mut t) in built_in {
                let id = free_id(&t.id, |id| {
                    is_builtin(id)
                        || user.contains_key(id)
                        || dir.join(format!("{id}.json")).exists()
                });
                tracing::info!(from = %t.id, to = %id, "a template whose id is a built-in's now goes on under another");
                t.id = id;
                match crate::persist::write_json_private(&dir.join(format!("{}.json", t.id)), &t) {
                    Ok(()) => {
                        if let Err(e) = std::fs::remove_file(&path) {
                            tracing::warn!(path = %path.display(), error = %e, "a renamed template's old file stays");
                        }
                    }
                    Err(e) => {
                        tracing::warn!(path = %path.display(), error = %e, "a renamed template is kept in memory only")
                    }
                }
                user.insert(t.id.clone(), t);
            }
        }
        Self {
            dir,
            user: RwLock::new(user),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Template>> {
        self.user.read().unwrap_or_else(|p| p.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<String, Template>> {
        self.user.write().unwrap_or_else(|p| p.into_inner())
    }

    /// Every template: the built-ins first, then the user's by name.
    pub fn all(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = builtins()
            .into_iter()
            .map(|t| Entry {
                report: validate(&t),
                template: t,
                builtin: true,
            })
            .collect();
        let mut user: Vec<Template> = self.read().values().cloned().collect();
        user.sort_by_key(|t| t.name.to_lowercase());
        out.extend(user.into_iter().map(|t| Entry {
            report: validate(&t),
            template: t,
            builtin: false,
        }));
        out
    }

    /// One template and whether it is built in.
    pub fn get(&self, id: &str) -> Option<(Template, bool)> {
        if let Some(t) = builtins().into_iter().find(|t| t.id == id) {
            return Some((t, true));
        }
        self.read().get(id).cloned().map(|t| (t, false))
    }

    /// Create (`create: true`, the id must be free) or replace one of the
    /// user's templates. Validation errors refuse it.
    pub fn save(&self, t: Template, create: bool) -> Result<Template, TemplateError> {
        if is_builtin(&t.id) {
            return Err(TemplateError::Builtin(t.id));
        }
        let report = validate(&t);
        if let Some(e) = report.first_error() {
            return Err(TemplateError::Invalid(e));
        }
        let mut user = self.write();
        if create && user.contains_key(&t.id) {
            return Err(TemplateError::Exists(t.id));
        }
        if !create && !user.contains_key(&t.id) {
            return Err(TemplateError::NotFound(t.id));
        }
        if let Some(dir) = &self.dir {
            crate::persist::write_json_private(&dir.join(format!("{}.json", t.id)), &t)
                .map_err(|e| TemplateError::Io(e.to_string()))?;
        }
        user.insert(t.id.clone(), t.clone());
        Ok(t)
    }

    /// Remove one of the user's templates.
    pub fn remove(&self, id: &str) -> Result<(), TemplateError> {
        if is_builtin(id) {
            return Err(TemplateError::Builtin(id.to_string()));
        }
        let mut user = self.write();
        if user.remove(id).is_none() {
            return Err(TemplateError::NotFound(id.to_string()));
        }
        if let Some(dir) = &self.dir {
            let path = dir.join(format!("{id}.json"));
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(TemplateError::Io(e.to_string()));
                }
            }
        }
        Ok(())
    }

    /// A copy of a template under a new id (`<id>-copy`, `-copy-2`, …).
    pub fn duplicate(&self, id: &str, name: Option<&str>) -> Result<Template, TemplateError> {
        let (mut t, _) = self
            .get(id)
            .ok_or_else(|| TemplateError::NotFound(id.to_string()))?;
        let base: String = format!("{}-copy", t.id)
            .chars()
            .take(TEMPLATE_ID_MAX - 3)
            .collect();
        let taken = |c: &str| is_builtin(c) || self.read().contains_key(c);
        let mut candidate = base.clone();
        let mut n = 2;
        while taken(&candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        t.id = candidate;
        t.name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => n.chars().take(80).collect(),
            None => format!("{} (copy)", t.name).chars().take(80).collect(),
        };
        self.save(t, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_builtin_is_valid_and_safe() {
        let all = builtins();
        assert_eq!(all.len(), 7);
        for t in &all {
            let r = validate(t);
            assert!(r.ok(), "{}: {:?}", t.id, r.errors);
            assert!(r.warnings.is_empty(), "{}: {:?}", t.id, r.warnings);
            assert!(t.lead().is_some(), "{}", t.id);
            assert!(!t.needs_dangerous(), "{}: built-ins never bypass", t.id);
            assert!(!t.runs_unasked(), "{}: the lead runs the gate", t.id);
            assert!(
                !t.flow.is_empty() || !t.stages().is_empty(),
                "{}: the editor shows how work moves",
                t.id
            );
            // You approve each goal's plan, and give its final verdict.
            assert!(t.plans_by_user() && t.finish_by_user(), "{}", t.id);
            for role in &t.roles {
                assert!(!role.charter.is_empty(), "{}/{}", t.id, role.id);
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
                "several-projects",
                "content-production",
                "research",
                "browser-operations",
                "documentation"
            ]
        );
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
        let spec = &all[1];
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
        let several = &all[2];
        let folders: Vec<(&str, bool)> = several
            .folders
            .iter()
            .map(|f| (f.id.as_str(), f.optional))
            .collect();
        assert_eq!(folders, [("api", false), ("library", true)]);
        assert_eq!(several.role("api").unwrap().folder_slot(), Some("api"));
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
            let reviewed = t.roles.iter().filter(|r| {
                !r.lead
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

    #[test]
    fn every_builtin_template_asks_the_user_for_a_goals_plan_and_final_verdict() {
        for t in builtins() {
            assert!(t.plans_by_user() && t.finish_by_user(), "{}", t.id);
            // Written as it is read, so a duplicate keeps asking.
            let copy = parse(&serde_json::to_string(&t).unwrap()).unwrap();
            assert!(copy.plans_by_user() && copy.finish_by_user(), "{}", t.id);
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
        let warnings = machine_warnings(&t, &|spec| {
            (spec == "DESKTOP-PC").then(|| "No paired computer is called it.".to_string())
        });
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert_eq!(warnings[0].path, "roles[1].machine");
        assert!(machine_warnings(&bad, &|_| Some("x".into()))
            .iter()
            .all(|w| w.path != "roles[0].machine" && w.path != "roles[1].machine"));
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
        // Only Several projects names folders.
        for b in builtins().iter().filter(|b| b.id != "several-projects") {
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
        // The built-ins leave the gate with the lead.
        for b in builtins() {
            assert!(!b.runs_unasked(), "{}", b.id);
            assert_eq!(b.gate_minutes(), DEFAULT_GATE_MINUTES);
            let v = serde_json::to_value(&b).unwrap();
            assert!(v["integration"].get("gateRunner").is_none(), "{}", b.id);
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
        // The built-ins keep the work on the team's branch, once you gave
        // the final verdict.
        for b in builtins() {
            assert_eq!(b.finish_step(), FinishStep::Keep, "{}", b.id);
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
        assert_eq!(store.all().len(), 7);
        assert_eq!(
            store.save(software_delivery(), true).unwrap_err().code(),
            "builtin_template"
        );
        let copy = store.duplicate("software-delivery", None).unwrap();
        assert_eq!(copy.id, "software-delivery-copy");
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
        assert_eq!(reread.all().len(), 9);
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
        assert_eq!(mem.all().len(), 8);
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
