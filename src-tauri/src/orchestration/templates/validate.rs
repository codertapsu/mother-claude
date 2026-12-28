//! What a template must be: every problem it has, said so it can be fixed.

use super::*;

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

/// The folder `given` names inside the project, as it is written there
/// ("apps/pay"); `None`: it names none.
pub(crate) fn mount_folder(given: &str) -> Option<String> {
    let m = given
        .trim()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string();
    let named = is_inside_relative(given) && !m.contains(['*', '?', '[']);
    (named && crate::machines::code::safe_rel_path(&m)).then_some(m)
}

/// The files its teams share: globs inside the project, none of them one
/// team's own.
fn validate_shared(t: &Template, r: &mut Report) {
    if t.shared.len() > MAX_SHARED {
        r.error("shared", format!("At most {MAX_SHARED} globs."));
    }
    for (i, g) in t.shared.iter().enumerate() {
        let at = format!("shared[{i}]");
        if !is_inside_relative(g) {
            r.error(
                at,
                "Use a glob inside the project, without a leading / or ..",
            );
            continue;
        }
        let owned = |s: &&TeamSlot| s.owns.iter().any(|o| o.trim() == g.trim());
        if let Some(s) = t.teams.iter().find(owned) {
            r.warn(
                at,
                format!(
                    "The team {:?} owns {g}: what the teams share is this team's to change, and \
                     the others build on it.",
                    s.id
                ),
            );
        }
    }
}

/// The teams that work for its team: each a part of its own.
fn validate_teams(t: &Template, r: &mut Report) {
    if t.teams.len() > MAX_TEAMS {
        r.error("teams", format!("At most {MAX_TEAMS} teams work for one."));
    }
    // A folder and the folders above it.
    let within = |a: &str, b: &str| a == b || a.starts_with(&format!("{b}/"));
    for (i, s) in t.teams.iter().enumerate() {
        let at = |x: &str| format!("teams[{i}].{x}");
        let before = &t.teams[..i];
        if !is_id(&s.id, TEAM_SLOT_ID_MAX) {
            r.error(
                at("id"),
                format!("Use lower case letters, digits and - (at most {TEAM_SLOT_ID_MAX})."),
            );
        } else if before.iter().any(|b| b.id == s.id) {
            r.error(at("id"), format!("Two teams are called {:?}.", s.id));
        }
        if s.title.trim().is_empty() {
            r.error(at("title"), "Give the team a title.");
        } else if s.title.chars().count() > 60 {
            r.error(at("title"), "At most 60 characters.");
        }
        if s.description.chars().count() > 300 {
            r.error(at("description"), "At most 300 characters.");
        }
        if !is_id(&s.template, TEMPLATE_ID_MAX) {
            r.error(at("template"), "Name the template it is started from.");
        } else if s.template == t.id {
            r.error(
                at("template"),
                "A team that works for another leads none: start it from another template.",
            );
        }
        if s.owns.len() > crate::orchestration::links::MAX_OWNS {
            let most = crate::orchestration::links::MAX_OWNS;
            r.error(at("owns"), format!("At most {most} globs."));
        }
        for (j, g) in s.owns.iter().enumerate() {
            let at = format!("teams[{i}].owns[{j}]");
            if !is_inside_relative(g) {
                r.error(
                    at,
                    "Use a glob inside the project, without a leading / or ..",
                );
                continue;
            }
            let same = |b: &&TeamSlot| b.owns.iter().any(|o| o.trim() == g.trim());
            if let Some(b) = before.iter().find(same) {
                r.warn(
                    at,
                    format!(
                        "The team {:?} owns {g} too: two teams that change the same files get in \
                         each other's way when their work comes together.",
                        b.id
                    ),
                );
            }
        }
        let Some(given) = s.mount.as_deref() else {
            continue;
        };
        let Some(m) = mount_folder(given) else {
            r.error(
                at("mount"),
                "Use a folder inside the project, such as apps/pay.",
            );
            continue;
        };
        let taken = |b: &&TeamSlot| {
            let other = b.mount.as_deref().and_then(mount_folder);
            other.is_some_and(|o| within(&m, &o) || within(&o, &m))
        };
        if let Some(b) = before.iter().find(taken) {
            r.error(
                at("mount"),
                format!(
                    "The repository of the team {:?} is there: give each its own folder.",
                    b.id
                ),
            );
        }
    }
}

/// The tools of other apps its roles use: each by its exact name, once, with
/// what it is for, and for roles there are.
fn validate_outside_tools(t: &Template, r: &mut Report) {
    if t.outside_tools.len() > MAX_OUTSIDE_TOOLS {
        r.error(
            "outsideTools",
            format!("At most {MAX_OUTSIDE_TOOLS} tools."),
        );
    }
    for (i, o) in t.outside_tools.iter().enumerate() {
        let at = |x: &str| format!("outsideTools[{i}].{x}");
        let ours = o.tool.starts_with(crate::mcp::plugin::TOOL_PREFIX);
        if !ours && !crate::orchestration::outside::is_name(&o.tool) {
            r.error(
                at("tool"),
                "Give the tool's exact name, as Claude Code has it: mcp__<server>__<tool>. No \
                 pattern, and no whole server.",
            );
        } else if ours {
            r.error(
                at("tool"),
                "That is one of Mother Claude's own tools: what a team may do with them is \
                 settled elsewhere.",
            );
        } else if t.outside_tools[..i].iter().any(|b| b.tool == o.tool) {
            r.error(at("tool"), format!("{} is named twice.", o.tool));
        }
        if o.description.trim().is_empty() {
            r.error(
                at("description"),
                "Say in a line what the team uses it for: whoever starts the team reads it.",
            );
        } else if o.description.chars().count() > OUTSIDE_TOOL_FOR_MAX {
            r.error(
                at("description"),
                format!("At most {OUTSIDE_TOOL_FOR_MAX} characters."),
            );
        }
        for (j, id) in o.roles.iter().enumerate() {
            let at = format!("outsideTools[{i}].roles[{j}]");
            match t.role(id) {
                None => r.error(at, format!("No role is called {id:?}.")),
                Some(role) if role.is_chatgpt() => r.warn(
                    at,
                    format!(
                        "ChatGPT runs the {} role: it does not get the tools of Claude Code's \
                         MCP servers.",
                        role.title
                    ),
                ),
                Some(_) => {}
            }
        }
    }
}

const LEAD_IS_CLAUDES: &str = "The lead is Claude's: ChatGPT can run any other role.";

/// What a role ChatGPT runs cannot have (docs/TEAMS.md "Who runs a role"):
/// what leads a team, and what only Claude Code does.
fn validate_chatgpt(role: &RoleDef, at: &dyn Fn(&str) -> String, r: &mut Report) {
    if role.lead {
        r.error(at("assistant"), LEAD_IS_CLAUDES);
    }
    if role.worktree {
        r.error(
            at("worktree"),
            "A role ChatGPT runs works in its folder itself: Claude Code makes the worktrees.",
        );
    }
    if role.permission_mode.is_some() {
        r.error(
            at("permissionMode"),
            "A role ChatGPT runs has no permission mode: it changes only what its paths allow.",
        );
    }
    if role.budget_usd.is_some() {
        r.error(
            at("budgetUsd"),
            "A role ChatGPT runs is on the ChatGPT plan: it has no budget in dollars.",
        );
    }
    if role
        .effort
        .as_deref()
        .is_some_and(|e| crate::chatgpt::threads::check_effort(e).is_err())
    {
        r.error(at("effort"), "Not an effort ChatGPT has.");
    }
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
    validate_examples(t, &mut r);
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
    validate_teams(t, &mut r);
    validate_shared(t, &mut r);
    validate_outside_tools(t, &mut r);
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
        if role.is_chatgpt() {
            validate_chatgpt(role, &at, &mut r);
        } else if role.lead && role.prefers_chatgpt() {
            r.error(at("prefers"), LEAD_IS_CLAUDES);
        }
        if let Some(e) = role.effort.as_ref().filter(|_| !role.is_chatgpt()) {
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
        // (One that reviews may build and run there what it reviews.)
        let kind = role.kind_name();
        let mut stages = t.stages().iter().map(|s| s.by.as_str());
        let reviews = stages.any(|by| by == role.id || kind == Some(by));
        if role.read_only && role.worktree && !reviews {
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
        if let Some(why) = role.machine.as_deref().and_then(machine_problem) {
            r.error(at("machine"), why);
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
            // worktree, writes, and runs here (or may).
            let in_checkout =
                |x: &RoleDef| !x.worktree && !x.read_only && x.names_computer().is_none();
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
            // (One any computer may run needs it when that is this one.)
            if role.worktree && role.names_computer().is_some() {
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
        .is_some_and(|g| g.len() > COMMAND_MAX)
    {
        r.error(
            "integration.gate",
            format!("At most {COMMAND_MAX} characters."),
        );
    }
    validate_gate(t, &mut r);
    validate_checks(t, &mut r);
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
    // The routines its team may come with: repeating ones, offered at the
    // start (docs/TEAMS.md "Routines").
    use super::super::routines::{def_problem, TEMPLATE_ROUTINES_MAX};
    if t.routines.len() > TEMPLATE_ROUTINES_MAX {
        r.error(
            "routines",
            format!("At most {TEMPLATE_ROUTINES_MAX} routines."),
        );
    }
    let now = crate::claude::registry::now_ms();
    for (i, d) in t.routines.iter().enumerate() {
        if let Some((part, why)) = def_problem(t, d, now) {
            r.error(format!("routines[{i}].{part}"), why);
        }
    }
    r
}

/// Whether `b` may be written as a branch's name in a template: one word,
/// never read as an option.
pub(super) fn is_branch_name(b: &str) -> bool {
    !b.trim().is_empty()
        && b.len() <= 200
        && !b.starts_with('-')
        && !b.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Its category and its examples: what the Templates page and the start
/// sheet show of it.
pub(super) fn validate_examples(t: &Template, r: &mut Report) {
    if let Some(c) = &t.category {
        if !is_id(c, CATEGORY_MAX) {
            r.error(
                "category",
                format!("Use lower case letters, digits and - (at most {CATEGORY_MAX})."),
            );
        } else if !CATEGORIES.contains(&c.as_str()) {
            r.warn(
                "category",
                format!(
                    "Not a category Mother Claude knows ({}): the template is listed under \
                     Other.",
                    CATEGORIES.join(", ")
                ),
            );
        }
    }
    if t.examples.len() > MAX_EXAMPLES {
        r.error("examples", format!("At most {MAX_EXAMPLES} examples."));
    }
    for (i, e) in t.examples.iter().enumerate() {
        let at = |f: &str| format!("examples[{i}].{f}");
        if e.title.trim().is_empty() {
            r.error(at("title"), "Give the example a title.");
        } else if e.title.chars().count() > EXAMPLE_TITLE_MAX {
            r.error(
                at("title"),
                format!("At most {EXAMPLE_TITLE_MAX} characters."),
            );
        }
        if e.brief.trim().is_empty() {
            r.error(
                at("brief"),
                "Write the brief the example starts a team with.",
            );
        } else if e.brief.chars().count() > super::super::board::BRIEF_MAX {
            r.error(
                at("brief"),
                format!(
                    "At most {} characters, as a team's brief.",
                    super::super::board::BRIEF_MAX
                ),
            );
        }
        for (field, text) in [("setup", &e.setup), ("outcome", &e.outcome)] {
            if text.chars().count() > EXAMPLE_NOTE_MAX {
                r.error(at(field), format!("At most {EXAMPLE_NOTE_MAX} characters."));
            }
        }
    }
}

/// What the lead does with a goal's work: a merge or a pull request needs
/// the team's branch and another branch to take it.
pub(super) fn validate_finish(t: &Template, r: &mut Report) {
    if t.integration
        .target
        .as_deref()
        .is_some_and(|b| !is_branch_name(b))
    {
        r.error("integration.target", "Not a branch name.");
        return;
    }
    let step = t.finish_step();
    if matches!(step, FinishStep::Keep | FinishStep::HandOver) {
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
pub(super) fn validate_gate(t: &Template, r: &mut Report) {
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
    if t.checks().is_empty() {
        r.error(
            "integration.gateRunner",
            "Mother Claude runs the gate only when there is one: write its command (gate), or a \
             check (checks).",
        );
        return;
    }
    // Mother Claude runs it in a role's own worktree and, once a check names
    // a computer, on what the roles on other computers bring back; a role
    // that changes nothing has no work to gate.
    let everywhere = t.checks().iter().any(|c| c.machine_spec().is_some());
    let gated = |x: &RoleDef| x.worktree || everywhere && x.names_computer().is_some();
    let shared: Vec<&str> = t
        .roles
        .iter()
        .filter(|x| !x.lead && !x.read_only && !gated(x))
        .map(|x| x.id.as_str())
        .collect();
    if t.roles.iter().all(|x| x.lead || !gated(x)) {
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

/// Why `m` names no computer (a role's or a check's `machine`), if so.
fn machine_problem(m: &str) -> Option<String> {
    let m = m.trim();
    if m.chars().count() > MACHINE_MAX || m.chars().any(char::is_control) {
        return Some(format!(
            "A paired computer's name or id (at most {MACHINE_MAX} characters), os:windows, \
             os:macos or os:linux, or what it must have: any, has:docker."
        ));
    }
    match parse_spec(m)? {
        MachineSpec::Os(os) if !MACHINE_OSES.contains(&os.as_str()) => Some(
            "Use os:windows, os:macos or os:linux, or a paired computer's name or id.".to_string(),
        ),
        MachineSpec::Open(needs) => needs.problem(),
        _ => None,
    }
}

/// The problems of the checks besides the gate (`integration.checks`).
pub(super) fn validate_checks(t: &Template, r: &mut Report) {
    let checks = &t.integration.checks;
    if checks.len() > MAX_CHECKS {
        r.error(
            "integration.checks",
            format!("At most {MAX_CHECKS} checks besides the gate."),
        );
    }
    let mut ids: Vec<&str> = Vec::new();
    for (i, c) in checks.iter().enumerate() {
        let at = |f: &str| format!("integration.checks[{i}].{f}");
        if !is_id(&c.id, CHECK_ID_MAX) {
            r.error(
                at("id"),
                format!("Use lower case letters, digits and - (at most {CHECK_ID_MAX})."),
            );
        } else if c.id == GATE_CHECK {
            r.error(
                at("id"),
                "\"gate\" is the gate's own (integration.gate): call the check something else.",
            );
        } else if ids.contains(&c.id.as_str()) {
            r.error(at("id"), format!("Two checks are called {:?}.", c.id));
        }
        ids.push(&c.id);
        if c.title.chars().count() > CHECK_TITLE_MAX {
            r.error(
                at("title"),
                format!("At most {CHECK_TITLE_MAX} characters."),
            );
        }
        if c.cmd.trim().is_empty() {
            r.error(at("cmd"), "Write the command it runs.");
        } else if c.cmd.len() > COMMAND_MAX {
            r.error(at("cmd"), format!("At most {COMMAND_MAX} characters."));
        }
        if c.minutes
            .is_some_and(|m| !(1..=GATE_MINUTES_MAX).contains(&m))
        {
            r.error(
                at("minutes"),
                format!("From 1 to {GATE_MINUTES_MAX} minutes."),
            );
        }
        if let Some(why) = c.machine.as_deref().and_then(machine_problem) {
            r.error(at("machine"), why);
        } else if c.machine_spec().is_some() {
            if c.minutes
                .is_some_and(|m| (MACHINE_CHECK_MINUTES_MAX + 1..=GATE_MINUTES_MAX).contains(&m))
            {
                r.error(
                    at("minutes"),
                    format!(
                        "From 1 to {MACHINE_CHECK_MINUTES_MAX} minutes for a check that names a \
                         computer."
                    ),
                );
            }
            if t.integration.gate_runner != Some(GateRunner::Auto) {
                r.warn(
                    at("machine"),
                    "Mother Claude runs checks only with gateRunner auto: without it, the lead \
                     runs this one there (machine_run).",
                );
            }
        }
        match c.folder_slot() {
            Some(f) if f != HOME_FOLDER && t.folder(f).is_none() => r.error(
                at("folder"),
                format!("No folder is called {f:?} (or write \"home\" for the home folder)."),
            ),
            // The whole change is the home folder's team branch.
            Some(f) if c.whole && f != HOME_FOLDER => r.error(
                at("folder"),
                "A check on a goal's whole change runs in the home folder: leave its folder \
                 out, or write \"home\".",
            ),
            _ if c.whole => {}
            // Only a worker's task is checked: the lead's never is.
            _ if !t
                .roles
                .iter()
                .any(|x| !x.lead && !x.read_only && c.covers_folder(x.folder_slot())) =>
            {
                r.warn(
                    at("folder"),
                    "No role but the lead changes files in that folder: the check never runs.",
                )
            }
            _ => {}
        }
        if c.paths.len() > MAX_FILE_GLOBS {
            r.error(at("paths"), format!("At most {MAX_FILE_GLOBS} globs."));
        }
        for (j, p) in c.paths.iter().enumerate() {
            if !is_inside_relative(p) {
                r.error(
                    format!("integration.checks[{i}].paths[{j}]"),
                    "A path glob is relative to its folder (no leading /, ~ or ..).",
                );
            }
        }
        let most = crate::machines::work::files::MAX_FILES;
        if c.artifacts.len() > most {
            r.error(at("artifacts"), format!("At most {most} globs."));
        }
        for (j, g) in c.artifacts.iter().enumerate() {
            if crate::machines::work::target::clean_glob(g).as_deref() != Some(g.as_str()) {
                r.error(
                    format!("integration.checks[{i}].artifacts[{j}]"),
                    "Files below the folder the check runs in, such as dist/*.msi (no leading / \
                     or ./, no .., nothing of git's).",
                );
            }
        }
        if !c.whole && !c.artifacts.is_empty() {
            r.error(
                at("artifacts"),
                "Only a check on a goal's whole change brings files back: what is made of one \
                 task's work lacks the others'. Mark it so (whole), or leave the files out.",
            );
        }
        if c.whole {
            if !c.classes.is_empty() {
                r.warn(
                    at("classes"),
                    "A goal's whole change has no task class: they are ignored.",
                );
            }
            if t.integration.gate_runner != Some(GateRunner::Auto) {
                r.warn(
                    at("whole"),
                    "Mother Claude runs checks only with gateRunner auto: without it, the lead \
                     checks the whole change.",
                );
            } else if !t.final_review() {
                r.warn(
                    at("whole"),
                    "It runs before a goal's final review, and this template has none (review \
                     stages, the lead's review or approvals.finish): it never runs.",
                );
            }
            continue;
        }
        for (j, class) in c.classes.iter().enumerate() {
            let at = format!("integration.checks[{i}].classes[{j}]");
            if class == "review" {
                r.warn(
                    at,
                    "A review changes nothing to check: this class is ignored.",
                );
            } else if !TASK_CLASSES.contains(&class.as_str()) {
                r.warn(
                    at,
                    format!(
                        "{class:?} is not a task class ({}); it is ignored.",
                        TASK_CLASSES.join(", ")
                    ),
                );
            }
        }
    }
}

/// The problems of a template's review stages.
pub(super) fn validate_stages(t: &Template, r: &mut Report) {
    let stages = t.stages();
    if stages.len() > MAX_STAGES {
        r.error("review.stages", format!("At most {MAX_STAGES} stages."));
    }
    // A worker that writes in a checkout it shares: the range of its task's
    // work there may hold other roles' commits, which its review reads as
    // the task's (docs/TEAMS.md "A task's diff").
    if stages.iter().any(|s| !s.final_only) {
        for (i, x) in t.roles.iter().enumerate() {
            if !x.lead && !x.read_only && !x.worktree && x.names_computer().is_none() {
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
        Some(_) if t.task_stages().is_empty() && !t.runs_unasked() => r.warn(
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
        if s.final_only && !s.paths.is_empty() {
            r.warn(
                at("finalOnly"),
                "A goal's final review reads the whole change, whatever files it touched: the \
                 files of a stage for it alone are ignored (its classes say which goals it is \
                 for).",
            );
        }
        if s.paths.len() > MAX_FILE_GLOBS {
            r.error(at("paths"), format!("At most {MAX_FILE_GLOBS} globs."));
        }
        for (j, p) in s.paths.iter().enumerate() {
            if !is_inside_relative(p) {
                r.error(
                    format!("review.stages[{i}].paths[{j}]"),
                    "A path glob is relative to its folder (no leading /, ~ or ..).",
                );
            }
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

/// Warnings about the computers its roles and its checks name (a
/// template-time warning; a start refuses): `role(machine)` and
/// `check(machine)` say why no computer matches, when none does. A
/// `machine` that is invalid already has an error, and the lead never runs
/// elsewhere.
pub fn machine_warnings(
    t: &Template,
    role: &dyn Fn(&str) -> Option<String>,
    check: &dyn Fn(&str) -> Option<String>,
) -> Vec<Issue> {
    let named = |spec: Option<&str>, path: String, why: &dyn Fn(&str) -> Option<String>| {
        let spec = spec.filter(|s| machine_problem(s).is_none())?;
        why(spec).map(|message| Issue { path, message })
    };
    let roles = t.roles.iter().enumerate().filter(|(_, r)| !r.lead);
    let checks = t.integration.checks.iter().enumerate();
    roles
        .filter_map(|(i, r)| named(r.machine_spec(), format!("roles[{i}].machine"), role))
        .chain(checks.filter_map(|(i, c)| {
            let path = format!("integration.checks[{i}].machine");
            named(c.machine_spec(), path, check)
        }))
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
