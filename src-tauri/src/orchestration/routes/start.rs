//! Starting a team: its folders, its roles' places, and the commands
//! Mother Claude is to run, confirmed.

use super::*;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartBody {
    pub project: String,
    pub template: String,
    /// The template as its starter changed it for this team alone, in place
    /// of the saved one ([`template_of`]).
    pub adapted: Option<Value>,
    pub account: Option<String>,
    pub overrides: BTreeMap<String, RoleOverride>,
    pub brief: Option<String>,
    /// Where the template's folders are, by slot id.
    pub folders: BTreeMap<String, FolderBody>,
    /// What waits for whose approval in this team, in place of what the
    /// template says.
    pub approvals: Option<templates::Approvals>,
    /// The SHA-256 of the gate's command, as the person was shown it: a
    /// team whose gate Mother Claude runs starts only with it
    /// (`409 confirm_command`).
    pub accept_command: Option<String>,
    /// The template's routines its team keeps, by their place in it (from
    /// 0): none unless chosen.
    pub routines: Vec<usize>,
    /// Which computer a check that names one runs on, by the check's id: a
    /// paired one's id or name, where several are what it names.
    pub check_machines: BTreeMap<String, String>,
    /// The team it works for, who answers its plans, and what it owns
    /// (docs/TEAMS.md "Teams that work for a team").
    pub led_by: Option<super::super::links::StartLink>,
    /// The sessions its roles may ask without a card (docs/TEAMS.md
    /// "Sessions a team may ask").
    pub sources: Vec<super::super::sources::SourceAsk>,
    /// The tools of other apps its template names that run without a card in
    /// its roles, by name (docs/TEAMS.md "Tools of other apps"): none unless
    /// said.
    pub allow_tools: Vec<String>,
    /// Its workers spread over the user's computers; absent: as the user
    /// set for new teams (`limits::Limits::spread_teams`).
    pub spread: Option<bool>,
    /// A first version soon (docs/TEAMS.md "A first version soon").
    pub quick: bool,
    /// Its roles in Bypass permissions are never asked ([`super::unasked`]):
    /// the dangerous right.
    pub unasked: bool,
}

/// Where a team's checks run, in the words of its confirmation: on each
/// worker's finished task, and — for one marked `whole` — on a goal's whole
/// change before its final review, in a folder of Mother Claude's own; and
/// on which computer, once one names it.
fn where_checks_run(checks: &[Check]) -> String {
    let of = match (
        checks.iter().any(|c| !c.whole),
        checks.iter().any(|c| c.whole),
    ) {
        (true, true) => {
            "in each worker's worktree after the tasks they check, and on each goal's whole \
             change before its final review"
        }
        (false, true) => {
            "on each goal's whole change before its final review, in a folder of its own"
        }
        _ => "in each worker's worktree after the tasks they check",
    };
    match checks.iter().any(|c| c.machine_spec().is_some()) {
        true => format!("{of}, each on the computer named beside it"),
        false => of.to_string(),
    }
}

/// A team whose gate Mother Claude runs (`Template::runs_unasked`, docs/
/// TEAMS.md "The gate"): run on every worker's finished task with nobody's
/// approval, so it starts (`what`) only for a caller with the dangerous
/// right, on commands the classifier lets through where they would run
/// (`folder`), and once the person confirmed those very commands — the
/// SHA-256 of their list as `acceptCommand`, else `409 confirm_command
/// {command, sha256}`, `command` each on a line of its own, and with
/// checks besides the gate `commands`, each with its check's id and title,
/// the files it brings back, and, for one that names a computer, where it
/// runs (`computers`: its name, and the paired computer's id). The SHA-256
/// the team keeps; `None` for any other team.
pub(in crate::orchestration) fn confirm_gate(
    ctx: &ClientContext,
    template: &Template,
    computers: &computers::CheckComputers,
    folder: &str,
    accept: Option<&str>,
    what: &str,
) -> ApiResult<Option<String>> {
    if !template.runs_unasked() {
        return Ok(None);
    }
    if !ctx.may_dangerous() {
        require_dangerous(ctx, what)?;
    }
    let checks = template.checks();
    let gate_alone = matches!(checks.as_slice(), [c] if c.id == GATE_CHECK);
    let env = crate::pending::DangerEnv::current(Some(folder));
    for c in &checks {
        if let Some(why) = crate::pending::sensitive_command(&c.cmd, &env) {
            let which = match c.id == GATE_CHECK {
                true => "this gate".to_string(),
                false => format!("the check {}", c.id),
            };
            return Err(ApiError::unprocessable(
                "gate_dangerous",
                format!(
                    "Mother Claude does not run {which} itself: the command {why}. Have the lead \
                     run it (gateRunner \"lead\"), or change it."
                ),
            ));
        }
    }
    let sha = computers::commands_sha256(template, computers).unwrap_or_default();
    if !accept.is_some_and(|a| a.trim().eq_ignore_ascii_case(&sha)) {
        let cmds: Vec<&str> = checks.iter().map(|c| c.cmd.as_str()).collect();
        let e = match gate_alone {
            true => ApiError::conflict(
                "confirm_command",
                "Mother Claude runs this team's gate itself, in each worker's worktree after \
                 every task it finishes: code nobody approves at each run. Read the command, and \
                 confirm it only if you trust it.",
            ),
            false => ApiError::conflict(
                "confirm_command",
                format!(
                    "Mother Claude runs this team's checks itself, {}: code nobody approves at \
                     each run. Read every command, and confirm them only if you trust them all.",
                    where_checks_run(&checks)
                ),
            )
            .with(
                "commands",
                json!(checks
                    .iter()
                    .map(|c| {
                        let mut v = json!({ "id": c.id, "title": c.title, "cmd": c.cmd });
                        if let Some(x) = computers.get(&c.id) {
                            v["computer"] = json!(x.name);
                            if let Some(m) = &x.machine {
                                v["machine"] = json!(m);
                            }
                        }
                        if !c.artifacts.is_empty() {
                            v["files"] = json!(c.artifacts);
                        }
                        v
                    })
                    .collect::<Vec<_>>()),
            ),
        };
        return Err(e
            .with("command", json!(cmds.join("\n")))
            .with("sha256", json!(sha)));
    }
    require_dangerous(ctx, what)?;
    Ok(Some(sha))
}

/// No team has `project`: a folder is in one team at a time.
fn is_free(state: &AppState, project: &str) -> ApiResult<()> {
    if let Some(existing) = state.teams.for_project(project) {
        return Err(ApiError::conflict(
            "team_exists",
            "This project has a team already: resume it, or remove it first.",
        )
        .with("team", existing.id));
    }
    if let Some(existing) = state.teams.using_folder(project) {
        return Err(ApiError::conflict(
            "folder_in_team",
            format!(
                "This folder is in the {} team already: a folder is in one team at a time.",
                existing.label
            ),
        )
        .with("team", existing.id));
    }
    if let Some((label, lead)) = hosted_team_in(state, project) {
        return Err(ApiError::conflict(
            "folder_in_team",
            format!(
                "This folder is in the {label} team of {lead} already: a folder is in one team \
                 at a time. {HOSTED_TEAM_GONE}"
            ),
        ));
    }
    Ok(())
}

/// Whether ChatGPT can run each role of `template` that prefers it, in a
/// team on `project` with these folders and changes.
async fn assistants(
    state: &AppState,
    template: &Template,
    project: &str,
    folders: &BTreeMap<String, FolderBody>,
    overrides: &BTreeMap<String, RoleOverride>,
) -> BTreeMap<String, bool> {
    use super::super::launcher::place::{chatgpt_can, Whereabouts};
    let mut out = BTreeMap::new();
    for role in template.roles.iter().filter(|r| r.prefers_chatgpt()) {
        let machine = overrides.get(&role.id).and_then(|o| o.machine.clone());
        let asked = RoleOverride {
            machine,
            ..Default::default()
        };
        let own = role.folder_slot().and_then(|slot| folders.get(slot));
        let on = own.and_then(|f| f.machine.as_deref()).map(str::trim);
        let there = on.filter(|m| !m.is_empty()).map(|named| {
            // (One that is not paired has none.)
            computer_named(state, named).map_or_else(|| named.to_string(), |p| p.id)
        });
        let folder = own.filter(|_| there.is_none()).map_or(project, |f| &f.path);
        let at = Whereabouts {
            folder: folder.trim().into(),
            there,
        };
        let can = chatgpt_can(state, &asked.apply(role), at).await;
        out.insert(role.id.clone(), can);
    }
    out
}

/// The folders of this computer a start names, as Claude Code will report them
/// ([`crate::claude::paths::as_reported`]): the board, a role's place in its team
/// and a project's budget are told apart by them.
pub(super) fn settle_folders(project: &mut String, folders: &mut BTreeMap<String, FolderBody>) {
    let settled = |p: &str| crate::claude::paths::as_reported(p.trim());
    *project = settled(project);
    for f in folders.values_mut().filter(|f| f.is_here()) {
        f.path = settled(&f.path);
    }
}

/// `POST /api/teams/assistants {template, adapted?, project, folders?,
/// overrides?}` → `{assistants: {<role>: "chatgpt" | "claude"}}`: who would
/// run each role that is ChatGPT's where a computer has it, for a team started
/// so. The start itself is told (`overrides.<role>.assistant`).
pub async fn who_runs(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(body): Body<SheetBody>,
) -> ApiResult<Json<Value>> {
    let mut body = body.settled();
    let adapted = body.adapted.take();
    let template = template_of(&state, &ctx, &body.template, adapted)?;
    let can = assistants(
        &state,
        &template,
        &body.project,
        &body.folders,
        &body.overrides,
    );
    let named = |chatgpt: bool| if chatgpt { "chatgpt" } else { "claude" };
    let who: BTreeMap<String, &str> = can
        .await
        .into_iter()
        .map(|(id, chatgpt)| (id, named(chatgpt)))
        .collect();
    Ok(Json(json!({ "assistants": who })))
}

/// Where one of a team's folders is, as a start names it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderBody {
    pub path: String,
    /// The paired computer it is on (its id or its name); absent or empty:
    /// this computer.
    pub machine: Option<String>,
}

impl FolderBody {
    /// It is on this computer.
    pub(super) fn is_here(&self) -> bool {
        let machine = self.machine.as_deref();
        machine.is_none_or(|m| m.trim().is_empty())
    }
}

/// The paired computer a folder's `machine` names: by its id, else by the
/// name it shows here or the one it gave itself.
fn computer_named(state: &AppState, named: &str) -> Option<crate::machines::store::PeerRecord> {
    let named = named.trim();
    state.machines.store_read(|f| {
        f.peer(named).cloned().or_else(|| {
            f.peers
                .iter()
                .find(|p| {
                    p.display_name().eq_ignore_ascii_case(named)
                        || p.name.eq_ignore_ascii_case(named)
                })
                .cloned()
        })
    })
}

/// A folder on another computer, as a team keeps it: a full path the way
/// that computer writes one, plainly (no `.` or `..`, nothing at its end).
/// Whether it is there and may be used is that computer's to say, when a
/// role starts in it.
fn folder_there(raw: &str, os: &str) -> Result<String, String> {
    use crate::claude::paths::{clean_folder, PathForm};
    let raw = raw.trim();
    if raw.chars().count() > 4096 || raw.chars().any(char::is_control) {
        return Err("that is not a folder's path".into());
    }
    let form = match os.trim() {
        // A computer that never said: as the path is written.
        "" => PathForm::of_path(raw).ok_or_else(|| format!("{raw} is not a full path"))?,
        os => PathForm::of_os(os),
    };
    clean_folder(raw, form).map_err(|why| match why.split_once(", which a folder pair") {
        Some((dots, _)) => dots.to_string(),
        None => why,
    })
}

/// What frees a folder that a team of another computer works in here when
/// that team is gone: it was removed while this computer could not be told,
/// and its computer has not asked again yet (it does, for 30 days).
const HOSTED_TEAM_GONE: &str =
    "If that team is gone, remove its role under Computers › Activity › Team roles.";

/// A team of another computer that works in `folder` here already (one of
/// its roles, in place): its label and that computer's name.
fn hosted_team_in(state: &AppState, folder: &str) -> Option<(String, String)> {
    crate::machines::work::roles::host::in_place_in(state, folder)
        .into_iter()
        .next()
        .map(|r| {
            let label = match r.team_label.trim() {
                "" => r.team.clone(),
                l => l.to_string(),
            };
            (label, crate::machines::peer_name(state, &r.lead))
        })
}

/// The folders a team is started with (docs/TEAMS.md "Several folders"):
/// each one names a slot of the template; every slot that is not optional
/// has one; none equals, holds or sits inside the home folder or another
/// one on its computer; none is another team's. One on this computer is a
/// folder this caller may start a session in. One on a paired computer
/// (`machine`) is kept as that computer writes it and checked there when a
/// role starts in it; that computer must run team roles in place (`409
/// update_needed`).
fn check_folders(
    state: &AppState,
    template: &Template,
    home: &crate::claude::ClaudeHome,
    caller: Caller,
    project: &str,
    asked: &BTreeMap<String, FolderBody>,
) -> ApiResult<BTreeMap<String, TeamFolder>> {
    let mut out: BTreeMap<String, TeamFolder> = BTreeMap::new();
    for (id, f) in asked {
        let Some(slot) = template.folder(id) else {
            return Err(ApiError::unprocessable(
                "folder_unknown",
                format!("The template names no folder {id:?}."),
            )
            .with("folder", id.clone()));
        };
        if f.path.trim().is_empty() {
            // Left out: the same as not naming it.
            continue;
        }
        let named = f
            .machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            // This computer by its own name or id: a folder here.
            .filter(|m| !crate::machines::work::roles::names_this(state, m));
        if let Some(named) = named {
            let Some(peer) = computer_named(state, named) else {
                return Err(ApiError::unprocessable(
                    "machine_unknown",
                    format!(
                        "The {} folder: no paired computer is called {named:?}. Pair it in \
                         Computers first.",
                        slot.title
                    ),
                )
                .with("folder", id.clone()));
            };
            let name = peer.display_name().to_string();
            let path = folder_there(&f.path, &peer.os).map_err(|why| {
                ApiError::unprocessable(
                    "invalid_cwd",
                    format!("The {} folder on {name}: {why}.", slot.title),
                )
                .with("folder", id.clone())
            })?;
            // Never on a guess: an older Mother Claude there would run the
            // role on a copy of the lead's code instead.
            if !crate::machines::work::roles::carries_in_place(state, &peer.id) {
                return Err(ApiError::conflict(
                    "update_needed",
                    crate::machines::work::roles::in_place_update(&name),
                )
                .with("folder", id.clone())
                .with("machine", peer.id.clone()));
            }
            out.insert(
                id.clone(),
                TeamFolder {
                    path,
                    machine: Some(peer.id.clone()),
                    machine_name: Some(name),
                    ..Default::default()
                },
            );
            continue;
        }
        let path =
            owned::launch_cwd(home, &f.path, caller).map_err(|e| e.with("folder", id.clone()))?;
        out.insert(
            id.clone(),
            TeamFolder {
                path,
                ..Default::default()
            },
        );
    }
    for slot in &template.folders {
        if !slot.optional && !out.contains_key(&slot.id) {
            return Err(ApiError::unprocessable(
                "folder_missing",
                format!("Say where the {} folder is.", slot.title),
            )
            .with("folder", slot.id.clone()));
        }
    }
    let title = |id: &str| {
        template
            .folder(id)
            .map_or(id, |f| f.title.as_str())
            .to_string()
    };
    let bound: Vec<(&String, &TeamFolder)> = out.iter().collect();
    for (i, (id, f)) in bound.iter().enumerate() {
        // The home folder is on this computer: only a folder here can
        // overlap it.
        if f.machine.is_none() && teams::folders_overlap_here(&f.path, project) {
            return Err(ApiError::unprocessable(
                "folder_overlap",
                format!(
                    "The {} folder is the team's home folder, or one is inside the other: give \
                     each its own folder.",
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
        // Two folders overlap on one computer: here as they resolve, on
        // another as they are written.
        let overlaps = |o: &TeamFolder| match (&f.machine, &o.machine) {
            (None, None) => teams::folders_overlap_here(&f.path, &o.path),
            (Some(a), Some(b)) => a == b && teams::folders_overlap(&f.path, &o.path),
            _ => false,
        };
        if let Some((other, _)) = bound[..i].iter().find(|(_, o)| overlaps(o)) {
            return Err(ApiError::unprocessable(
                "folder_overlap",
                format!(
                    "The {} and {} folders are the same folder, or one is inside the other: \
                     give each its own folder.",
                    title(other),
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
        let taken = match &f.machine {
            Some(m) => state.teams.using_folder_on(m, &f.path),
            None => state.teams.using_folder(&f.path),
        };
        if let Some(t) = taken {
            return Err(ApiError::conflict(
                "folder_in_team",
                format!(
                    "The {} folder is in the {} team already: a folder is in one team at a time.",
                    title(id),
                    t.label
                ),
            )
            .with("folder", (*id).clone())
            .with("team", t.id));
        }
        // A team of another computer works in it here.
        if let Some((label, lead)) = hosted_team_in(state, &f.path).filter(|_| f.machine.is_none())
        {
            return Err(ApiError::conflict(
                "folder_in_team",
                format!(
                    "The {} folder is in the {label} team of {lead} already: a folder is in one \
                     team at a time. {HOSTED_TEAM_GONE}",
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
    }
    Ok(out)
}

/// What a role needs where it works, checked when its team starts and
/// again when it is added or changed (`folder`: [`Team::folder_of`]; `own`:
/// its own account, when that is not the team's). Under its own account it
/// may start a session in its folder here (for a caller away from the
/// desktop the folder must be trusted there too); a worktree role's folder
/// here is a git repository; a role whose folder is on another computer
/// names no other computer (it runs where its folder is); and one that runs
/// on another computer at the code of its folder here matches a paired
/// computer, its folder a repository (its code travels as git).
pub(in crate::orchestration) fn check_role_place(
    state: &AppState,
    role: &templates::RoleDef,
    folder: Option<&teams::RoleFolder>,
    own: Option<&str>,
    caller: Caller,
) -> ApiResult<()> {
    let here = folder
        .filter(|f| f.machine.is_none())
        .map(|f| f.path.as_str());
    if let (Some(own), Some(here)) = (own, here) {
        let home = state
            .accounts
            .home(own)
            .unwrap_or_else(|| state.home.clone());
        owned::launch_cwd(&home, here, caller).map_err(|e| e.with("role", role.id.clone()))?;
    }
    let is_repo = |folder: &str| std::path::Path::new(folder).join(".git").exists();
    if let Some(here) = here.filter(|h| role.worktree && !is_repo(h)) {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            if role.folder_slot().is_some() {
                format!(
                    "The {} role works in a git worktree, and {here} is not a git repository \
                     (its top folder).",
                    role.title
                )
            } else {
                "A role of this template works in a git worktree, and this folder is not a git \
                 repository (its top folder)."
                    .to_string()
            },
        )
        .with("role", role.id.clone()));
    }
    if role.lead {
        return Ok(());
    }
    // A role whose folder is on another computer works there, in place: it
    // runs where its folder is, and nowhere else.
    let there = folder.and_then(|f| f.machine.as_deref().zip(f.machine_name.as_deref()));
    if let Some((machine, name)) = there {
        let other = role
            .machine_spec()
            .filter(|spec| !crate::machines::work::roles::spec_names(state, spec, machine));
        if let Some(spec) = other {
            return Err(ApiError::unprocessable(
                "machine_mismatch",
                format!(
                    "The {} role's folder is on {name}, and the role names another computer \
                     ({spec}): a role runs where its folder is. Leave its computer out, or name \
                     {name}.",
                    role.title
                ),
            )
            .with("role", role.id.clone()));
        }
        return Ok(());
    }
    // A role on another computer: a paired computer must match it (online
    // and its permissions are its start's business), and it works at its
    // folder's code, which travels as git. (One any computer may run stays
    // here when its folder cannot travel.)
    let (Some(spec), Some(here)) = (role.names_computer(), here) else {
        return Ok(());
    };
    if let Some(why) = crate::machines::work::roles::spec_warning(state, spec) {
        return Err(ApiError::unprocessable(
            "machine_unknown",
            format!("The {} role: {why}", role.title),
        )
        .with("role", role.id.clone()));
    }
    if !is_repo(here) {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            if role.folder_slot().is_some() {
                format!(
                    "The {} role runs on another computer, at its folder's code: {here} must be \
                     a git repository (its top folder).",
                    role.title
                )
            } else {
                format!(
                    "The {} role runs on another computer, at the project's code: this folder \
                     must be a git repository (its top folder).",
                    role.title
                )
            },
        )
        .with("role", role.id.clone()));
    }
    Ok(())
}

fn check_override(def: &templates::RoleDef, o: &RoleOverride) -> ApiResult<()> {
    if let Some(a) = &o.assistant {
        Assistant::named(Some(a))
            .map_err(|why| ApiError::unprocessable("invalid_override", why))?;
    }
    let chatgpt = o.apply(def).is_chatgpt();
    let (role, who) = (&def.id, if chatgpt { "ChatGPT" } else { "Claude Code" });
    let bad = |what: &str| {
        ApiError::unprocessable(
            "invalid_override",
            format!("The {role} role's {what} is not one {who} takes."),
        )
    };
    if let Some(m) = &o.model {
        owned::validate_model(m).map_err(|_| bad("model"))?;
    }
    if o.effort.as_deref().is_some_and(|e| match chatgpt {
        true => crate::chatgpt::threads::check_effort(e).is_err(),
        false => !EFFORT_LEVELS.contains(&e),
    }) {
        return Err(bad("effort"));
    }
    if o.permission_mode
        .as_deref()
        .is_some_and(|m| !PERMISSION_MODES.contains(&m))
    {
        return Err(bad("permission mode"));
    }
    if o.budget_usd
        .is_some_and(|b| !(b > 0.0 && b <= templates::BUDGET_MAX_USD))
    {
        return Err(bad("budget"));
    }
    if o.machine.as_deref().is_some_and(|m| {
        m.chars().count() > templates::MACHINE_MAX || m.chars().any(char::is_control)
    }) {
        return Err(bad("computer"));
    }
    Ok(())
}

/// `POST /api/teams {project, template, adapted?, account?, overrides?,
/// brief?}` → `201` the team: a template (`adapted`: as it is changed for this
/// team alone) applied to a project folder and an account (a role may have its
/// own: `overrides.<role>.account`).
pub async fn start_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(mut body): Body<StartBody>,
) -> ApiResult<Response> {
    settle_folders(&mut body.project, &mut body.folders);
    // A role's own account, as given; an empty one is the team's.
    for o in body.overrides.values_mut() {
        o.account = o
            .account
            .take()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty());
    }
    let adapted = body.adapted.take();
    let changed = adapted.as_ref().is_some_and(|v| !v.is_null());
    let mut template = template_of(&state, &ctx, &body.template, adapted)?;
    // Its examples are for whoever starts a team: the team never reads them.
    template.examples.clear();
    // Who runs a role that only says whom it prefers: whom its starter said
    // ([`who_runs`] tells the sheet); what they change holds for whoever
    // that is. Never ChatGPT unsaid: a page from before roles could be its
    // shows Claude's, and what they read would go to OpenAI.
    let open = assistants(
        &state,
        &template,
        &body.project,
        &body.folders,
        &body.overrides,
    );
    let said = |id: &String| {
        let o = body.overrides.get(id);
        o.is_some_and(|o| o.assistant.is_some())
    };
    let unsaid: Vec<String> = open
        .await
        .into_iter()
        .filter(|(id, chatgpt)| *chatgpt && !said(id))
        .map(|(id, _)| id)
        .collect();
    if !unsaid.is_empty() {
        let titles = unsaid.iter().filter_map(|id| template.role(id));
        let titles = titles.map(|r| r.title.clone()).collect();
        return Err(ApiError::conflict(
            "confirm_assistants",
            format!(
                "ChatGPT would run {}, and what they read goes to OpenAI. Say who runs each: \
                 reload this page and start the team again.",
                super::super::charter::and_list(titles)
            ),
        )
        .with("roles", json!(unsaid)));
    }
    for r in &mut template.roles {
        r.settle(false);
    }
    for (role, o) in &body.overrides {
        let Some(def) = template.role(role) else {
            return Err(ApiError::unprocessable(
                "invalid_override",
                format!("The template has no role {role:?}."),
            ));
        };
        check_override(def, o)?;
    }
    template.roles = template
        .roles
        .iter()
        .map(|r| {
            body.overrides
                .get(&r.id)
                .map(|o| o.apply(r))
                .unwrap_or_else(|| r.clone())
        })
        .collect();
    if let Some(a) = body.approvals.take() {
        template.approvals = a;
    }
    let report = templates::validate(&template);
    if let Some(e) = report.first_error() {
        return Err(ApiError::unprocessable("invalid_template", e));
    }
    if template.needs_dangerous() {
        require_dangerous(
            &ctx,
            "Starting a team with a role that runs without permission prompts",
        )?;
    }
    let account = match body
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        Some(a) => a.to_string(),
        None => state.accounts.account_for_cwd(body.project.trim()),
    };
    state.accounts.env(&account).map_err(owned::account_error)?;
    // A role's own account: one of this computer's, with its sign-in here
    // (`422 unknown_account`, `409 account_token_missing`).
    for (role, o) in &body.overrides {
        if let Some(a) = &o.account {
            state
                .accounts
                .env(a)
                .map_err(|e| owned::account_error(e).with("role", role.clone()))?;
        }
    }
    let home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let caller = Caller::of(&ctx);
    let project = owned::launch_cwd(&home, &body.project, caller)?;
    is_free(&state, &project)?;
    let led_by = match &body.led_by {
        Some(l) => Some(super::super::links::check(&state, &project, l)?),
        None => None,
    };
    let folders = check_folders(&state, &template, &home, caller, &project, &body.folders)?;
    // What each role needs where it works.
    for role in &template.roles {
        let own = body
            .overrides
            .get(&role.id)
            .and_then(|o| o.account.as_deref())
            .filter(|a| *a != account);
        let folder = teams::folder_in(&project, &folders, role);
        check_role_place(&state, role, folder.as_ref(), own, caller)?;
    }
    // Where each check that names a computer runs.
    let check_machines = match template.runs_unasked() {
        true => {
            computers::settle(
                &state,
                &template,
                &body.check_machines,
                &computers::CheckComputers::new(),
            )
            .await?
        }
        false => computers::CheckComputers::new(),
    };
    super::super::board::brief_fits(body.brief.as_deref().unwrap_or_default())
        .map_err(board_error)?;
    // Last, once nothing else is refused: what its gate runs, confirmed.
    let gate_sha256 = confirm_gate(
        &ctx,
        &template,
        &check_machines,
        &project,
        body.accept_command.as_deref(),
        "Starting a team whose gate Mother Claude runs",
    )?;
    let brief = body
        .brief
        .as_deref()
        .map(|b| super::super::board::clean(b, super::super::board::BRIEF_MAX))
        .filter(|b| !b.is_empty());
    let starter = who(&state, &ctx);
    let allowed_tools = super::super::outside::settle(&ctx, &template, &body.allow_tools)?;
    if body.unasked {
        require_dangerous(&ctx, super::super::unasked::LETS)?;
    }
    let sources = super::super::sources::settle(&state, &ctx, &body.sources).await?;
    // The template's routines its starter chose, for the roles the team
    // has (a role whose optional folder was left out has none).
    let roster: Vec<super::super::board::RoleRef> = template
        .roles
        .iter()
        .filter(|r| teams::folder_in(&project, &folders, r).is_some())
        .map(templates::RoleDef::role_ref)
        .collect();
    let mut routines =
        super::super::routines::chosen(&template, &roster, &body.routines, &starter, now_ms())?;
    // A model its template names for a routine's task is a default as well:
    // what is chosen for its role holds for that task too.
    for task in routines.iter_mut().map(|r| &mut r.task) {
        let own = task.role.as_ref().and_then(|r| body.overrides.get(r));
        if own.is_some_and(|o| o.model.is_some() || o.effort.is_some()) {
            task.model = None;
        }
    }
    // They are the team's own from now on: its copy of the template offers
    // none, so no later edit of the team is checked against routines its
    // starter did not choose.
    template.routines.clear();
    // Somebody may have started one there while the sessions and computers
    // it names were asked: looked at again, and nothing waits from here on.
    let one = state.teams.one_start();
    is_free(&state, &project)?;
    check_folders(&state, &template, &home, caller, &project, &body.folders)?;
    // The brief is a goal of the board: the lead hears of it once, as of
    // every goal, and the board's work is for it.
    let brief_goal = match &brief {
        Some(b) => {
            let draft = GoalDraft {
                title: super::super::board::title_of(b),
                brief: b.clone(),
                plan_ref: None,
                status: None,
                after: Vec::new(),
                from: None,
            };
            let actor = Actor::User(starter.clone());
            let rule = super::super::board::GoalRule::default();
            let made = state.teams.boards.mutate(&project, |board| {
                board.create_goal(draft, &actor, &rule, now_ms())
            });
            Some(made.map_err(goal_error)?)
        }
        None => None,
    };
    let label = state.teams.new_label(&project);
    let team = Team {
        id: teams::new_team_id(),
        project: project.clone(),
        label,
        template_id: template.id.clone(),
        template,
        account,
        overrides: body.overrides,
        folders,
        created_at: now_ms(),
        stopped: false,
        starter: Starter {
            desktop: ctx.is_desktop(),
            may_dangerous: ctx.may_dangerous(),
            label: starter,
        },
        roles: BTreeMap::new(),
        brief,
        brief_goal: brief_goal.as_ref().map(|c| c.goal.id),
        gate_sha256,
        check_machines,
        role_requests: Vec::new(),
        team_requests: Vec::new(),
        paused: None,
        routines,
        led_by,
        sources,
        allowed_tools,
        spread: body.spread.unwrap_or(state.scheduler.limits().spread_teams),
        quick: body.quick,
        unasked: body.unasked,
        extra: BTreeMap::new(),
    };
    let id = team.id.clone();
    state.teams.insert(team.clone());
    drop(one);
    audit(
        &state,
        &ctx,
        "team.start",
        json!({
            "team": id,
            "project": project,
            "template": team.template_id,
            "adapted": changed,
            "folders": team.folders.len(),
            "goal": team.brief_goal,
            "gateCommandSha256": team.gate_sha256,
            "routines": team.routines.len(),
            "sources": team.sources.iter().map(|s| &s.session).collect::<Vec<_>>(),
            "allowedTools": team.allowed_tools,
            "spread": team.spread,
            "quick": team.quick,
            "unasked": team.unasked,
            "ledBy": super::super::links::audited(team.led_by.as_ref()),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("started a {} team on {}", team.template.name, team.label),
    );
    // The team it works for hears of it, and its lead's request ends.
    let request = body.led_by.as_ref().and_then(|l| l.request);
    super::super::links::joined(&state, &team, request, &team.starter.label).await;
    if let Some(change) = brief_goal {
        super::super::delegation::on_goal_change(&state, &id, change).await;
    }
    super::super::delegation::publish_team(&state, &id).await;
    state.teams.nudge();
    let view = teams::view(&state, &team).await;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_on_another_computer_is_a_full_plain_path_as_that_computer_writes_one() {
        let ok = |raw: &str, os: &str| folder_there(raw, os).expect(raw);
        assert_eq!(ok("D:\\dev\\api\\", "windows"), "D:\\dev\\api");
        assert_eq!(ok("d:/dev//api", "windows"), "D:\\dev\\api");
        assert_eq!(ok(" /Users/me/api/ ", "macos"), "/Users/me/api");
        assert_eq!(ok("/srv/api", "linux"), "/srv/api");
        // A computer that never said its system: as the path is written.
        assert_eq!(ok("C:\\api", ""), "C:\\api");
        assert_eq!(ok("/api", ""), "/api");
        // Not a full path, not that computer's kind of path, or one that
        // climbs: said in words a person can act on.
        for (raw, os, why) in [
            ("api", "macos", "api is not a full path"),
            ("~/api", "macos", "~/api is not a full path"),
            ("api", "", "api is not a full path"),
            (
                "/Users/me/api",
                "windows",
                "/Users/me/api is not a Windows path (one like D:\\dev or \\\\server\\share)",
            ),
            (
                "D:\\dev",
                "macos",
                "D:\\dev is not a macOS or Linux path (one like /Users/me/dev)",
            ),
            (
                "/Users/me/../other",
                "macos",
                "/Users/me/../other names . or ..",
            ),
            (
                "D:\\dev\\.\\api",
                "windows",
                "D:\\dev\\.\\api names . or ..",
            ),
        ] {
            assert_eq!(
                folder_there(raw, os),
                Err(why.to_string()),
                "{raw} on {os:?}"
            );
        }
        assert!(folder_there("/a\u{7}b", "macos").is_err());
        assert!(folder_there(&format!("/{}", "a".repeat(5000)), "macos").is_err());
    }
}
