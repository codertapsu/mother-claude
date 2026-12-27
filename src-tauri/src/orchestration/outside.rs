//! Tools of other apps a team's roles use (docs/TEAMS.md "Tools of other
//! apps"): ones the MCP servers of the account a role runs under give, such
//! as a film studio's or an issue tracker's.
//!
//! * **The template names them** (`Template.outsideTools`), each by its exact
//!   name with what it is for, and the roles that use it. That lets nobody
//!   use one: a template may come from a file or a session.
//! * **Whoever starts the team says which run without a card**
//!   ([`Team::allowed_tools`]), with the right a standing permission takes.
//!   Any other goes on asking at each call.
//! * **Each call is decided as it is made** ([`verdict`]), so that a change
//!   holds at once for the roles that run: at the one door (`pending::raise`),
//!   as a permission is — never while permissions are paused, nor for a call
//!   that names a place Mother Claude guards (Claude Code's settings, its own
//!   data; `danger::names_guarded`). In a mode that asks nobody
//!   ([`ASKS_NOBODY`]) Claude Code would refuse such a tool or have a model
//!   decide: there the guard's callback answers, and has a person asked about
//!   one that is not allowed ([`says`]). A role without permission prompts at
//!   all uses every tool, named or not.
//! * **A role on another computer** has them while that computer gives this
//!   one its `dangerous` grant; else each call is a card there.
//! * **Whether the account has the server** ([`standing`]) is read from
//!   Claude Code's settings for the start sheet and the team's page: a team
//!   would find out in the middle of its first task. Whether the server
//!   answers, only a session says.

use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::routes::{audit, team_of, FolderBody};
use super::teams::{self, RoleOverride, Team};
use super::templates::{OutsideTool, RoleDef, Template, TOOL_NAME_MAX};
use crate::claude::plugins::connectors;
use crate::machines::work::roles;
use crate::mcp::plugin::TOOL_PREFIX;
use crate::pending::{names_guarded, DangerEnv};
use crate::server::auth::{note_device_action, require_dangerous, Authed, ManageData};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The permission modes in which Claude Code asks nobody about a tool no
/// rule names: it refuses it, or has a model decide.
const ASKS_NOBODY: [&str; 2] = ["dontAsk", "auto"];

/// What a session is told of who allowed a tool.
pub(super) const LETS: &str = "Letting a team use tools of other apps without asking";

/// The tools of other apps `role` uses.
fn of<'a>(template: &'a Template, role: &'a str) -> impl Iterator<Item = &'a OutsideTool> {
    template
        .outside_tools
        .iter()
        .filter(move |o| o.is_for(role))
}

/// The tools of other apps `role` of `team` uses without a card, by name.
pub fn allowed_for(team: &Team, role: &RoleDef) -> Vec<String> {
    if role.is_chatgpt() {
        return Vec::new();
    }
    of(&team.template, &role.id)
        .filter(|o| team.allowed_tools.contains(&o.tool))
        .map(|o| o.tool.clone())
        .collect()
}

/// Every tool of other apps `role` uses, by name.
pub fn used_by(template: &Template, role: &RoleDef) -> Vec<String> {
    if role.is_chatgpt() {
        return Vec::new();
    }
    of(template, &role.id).map(|o| o.tool.clone()).collect()
}

/// Whether `name` is one a role may be given: a tool's exact name, never a
/// pattern, a whole server's or one of Mother Claude's own.
pub fn is_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let tool = OutsideTool {
        tool: name.to_string(),
        ..OutsideTool::default()
    };
    tool.parts().is_some()
        && name.len() <= TOOL_NAME_MAX
        && name.chars().all(plain)
        && !name.starts_with(TOOL_PREFIX)
}

/// What a session here that plays a role may do with tools of other apps now.
struct Held {
    /// Its team's label.
    team: String,
    uses: Vec<String>,
    /// Those of them that run without a card.
    allowed: Vec<String>,
    /// The folders a relative path of its may be in.
    folders: Vec<String>,
}

/// The role `session` plays, in a team of this computer or of another one: as
/// its team is now, and as far as this computer lets that one's go.
fn held(state: &AppState, session: &str) -> Option<Held> {
    let live = state.live.get(session).and_then(|l| l.cwd);
    let mut folders: Vec<String> = state.control.cwd_of(session).into_iter().collect();
    folders.extend(live);
    let mut held = match state.teams.role_here(session) {
        Some((team, id)) => {
            let role = team.role(&id)?;
            folders.push(team.project_of(&id));
            folders.extend(team.slot(&id).worktree_path);
            Held {
                uses: used_by(&team.template, role),
                allowed: allowed_for(&team, role),
                team: team.label.clone(),
                folders,
            }
        }
        None => {
            let r = state.machines.work.roles.of_session(session)?.record();
            let (uses, allowed) = roles::tools_now(state, &r)?;
            folders.extend([r.folder, r.checkout]);
            Held {
                team: r.team_label,
                uses,
                allowed,
                folders,
            }
        }
    };
    held.folders.retain(|f| !f.is_empty());
    Some(held)
}

/// What a call of a tool its team uses comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It runs without a card: who agreed, in words.
    Allowed(String),
    /// A person is asked: why.
    Asks(String),
}

/// What the call of `tool` with `input` by the session `session`, in the folder
/// `cwd` when that is known, comes to; `None`: no role, or none that uses that
/// tool. It runs once whoever started its team let its roles use it — never
/// while permissions are paused, nor when it names a place Mother Claude
/// guards.
pub(crate) fn verdict(
    state: &AppState,
    session: &str,
    tool: &str,
    input: Option<&Value>,
    cwd: Option<&str>,
) -> Option<Verdict> {
    let held = held(state, session)?;
    if !held.uses.iter().any(|t| t == tool) {
        return None;
    }
    if state.rules.paused() {
        let why = "What is allowed without asking is paused in Mother Claude.";
        return Some(Verdict::Asks(why.into()));
    }
    if !held.allowed.iter().any(|t| t == tool) {
        let why = "Nobody let its team use this tool without asking.";
        return Some(Verdict::Asks(why.into()));
    }
    // (What a path means that is not whole is its app's to say.)
    let mut folders: Vec<Option<&str>> = vec![cwd.filter(|c| !c.is_empty())];
    folders.extend(held.folders.iter().map(|f| Some(f.as_str())));
    let guarded = input.and_then(|i| {
        let named = |f: &Option<&str>| names_guarded(i, &DangerEnv::current(*f));
        folders.iter().find_map(named)
    });
    Some(match guarded {
        Some(what) => Verdict::Asks(format!("It names {what}.")),
        None => Verdict::Allowed(format!(
            "the tools of other apps the team on {} may use",
            held.team
        )),
    })
}

/// [`verdict`], where the mode a session runs in (`mode`) would ask nobody;
/// `None`: Claude Code goes on by itself — it asks about the call, and the one
/// door answers, or it runs everything.
pub(crate) fn says(
    state: &AppState,
    session: &str,
    tool: &str,
    input: &Value,
    cwd: Option<&str>,
    mode: &str,
) -> Option<Verdict> {
    let asks_nobody = ASKS_NOBODY.contains(&mode);
    asks_nobody
        .then(|| verdict(state, session, tool, Some(input), cwd))
        .flatten()
}

/// How many tools of other apps a team's template names, and how many of them
/// run without a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub named: usize,
    pub allowed: usize,
}

/// [`Count`] of `team`; `None`: its template names none.
pub(super) fn count(team: &Team) -> Option<Count> {
    let named = &team.template.outside_tools;
    let allowed = |o: &&OutsideTool| team.allowed_tools.contains(&o.tool);
    (!named.is_empty()).then(|| Count {
        named: named.len(),
        allowed: named.iter().filter(allowed).count(),
    })
}

/// The most a charter says of them, in characters: with a role's longest
/// instructions, what a session is launched with still fits a command line on
/// Windows (`charter::GENERATED_MAX`).
const TOLD_MAX: usize = 2_500;

/// What a role is told of the tools of other apps it uses; nothing without
/// any. Of more than fit, the first with what they are for, the next by their
/// names, and how many more there are.
pub(crate) fn told(template: &Template, role: &RoleDef) -> String {
    if role.is_chatgpt() {
        return String::new();
    }
    let tools: Vec<&OutsideTool> = of(template, &role.id).collect();
    if tools.is_empty() {
        return String::new();
    }
    let (mut lines, mut long) = (Vec::new(), 0);
    for o in &tools {
        let what: Vec<&str> = o.description.split_whitespace().collect();
        let full = format!("{} ({})", o.tool, what.join(" ").trim_end_matches('.'));
        let room = TOLD_MAX.saturating_sub(long);
        let line = match full.chars().count() < room {
            true => full,
            false if o.tool.len() < room => o.tool.clone(),
            false => break,
        };
        long += line.chars().count() + 2;
        lines.push(line);
    }
    let more = match tools.len() - lines.len() {
        0 => String::new(),
        n => format!("; and {n} more of the same apps"),
    };
    format!(
        "- Your role works with tools of other apps: {}{more}. Your user decided which of them run \
         without asking; any other asks them at each call. When one is not among your tools, its \
         app is not connected here: say so on your task (blocked, need: access) rather than work \
         around it.\n",
        lines.join("; ")
    )
}

/// What a team may use without a card (`allowed`) is no more than what its
/// template names: a tool taken out of it, or whose last role left, is asked
/// about again once it is named anew.
pub(super) fn prune(template: &Template, allowed: &mut Vec<String>) {
    allowed.retain(|t| template.outside_tools.iter().any(|o| o.tool == *t));
}

/// Has the computers that run roles of `team` hold them to what they may use
/// now, where that is another than before (`before`): at once, or as soon as
/// one can be reached — also when whoever changed it goes away meanwhile.
pub(super) async fn tell(state: &AppState, before: &Team, team: &Team) {
    let has = |t: &Team, r: &RoleDef| (used_by(&t.template, r), allowed_for(t, r));
    let told = team.template.roles.iter().filter(|role| {
        let was = before.role(&role.id).map(|r| has(before, r));
        let away = !team.stopped && team.slot(&role.id).remote.is_some();
        away && was.is_none_or(|was| was != has(team, role))
    });
    let told: Vec<String> = told.map(|r| r.id.clone()).collect();
    // Due until it is said: a Mother Claude that closes meanwhile says it when
    // it is back.
    let due = |state: &AppState, role: &str, due: bool| {
        state.teams.update(&team.id, |t| {
            if let Some(s) = t.roles.get_mut(role) {
                s.sources_due = due;
            }
        });
    };
    told.iter().for_each(|r| due(state, r, true));
    let tell = told.into_iter().map(|role| {
        let (state, team) = (state.clone(), team.clone());
        super::launcher::to_the_end(async move {
            roles::lead::tell_due(&state, &team.id, &role).await;
        })
    });
    futures_util::future::join_all(tell).await;
}

/// `role` leaves the team: the tools named for it alone go with it.
pub(super) fn without_role(template: &mut Template, role: &str) {
    template.outside_tools.retain_mut(|o| {
        let named = !o.roles.is_empty();
        o.roles.retain(|r| r != role);
        !named || !o.roles.is_empty()
    });
}

/// Whether what `after` names is no more than what `before` did: the same
/// tools or fewer, each for the same roles or fewer. (More of one that runs
/// without a card is more that nobody is asked about.)
pub(super) fn no_wider(before: &Template, after: &Template, allowed: &[String]) -> bool {
    let kept = |o: &OutsideTool| {
        before.outside_tools.iter().any(|b| {
            b.tool == o.tool
                && (b.roles.is_empty()
                    || !o.roles.is_empty() && o.roles.iter().all(|r| b.roles.contains(r)))
        })
    };
    after
        .outside_tools
        .iter()
        .filter(|o| allowed.contains(&o.tool))
        .all(kept)
}

/// The tools a person lets a team's roles use without a card, as the team
/// keeps them: each one its template names, once.
pub(super) fn named(template: &Template, asked: &[String]) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for tool in asked {
        let tool = tool.trim();
        if !template.outside_tools.iter().any(|o| o.tool == tool) {
            let shown: String = tool.chars().filter(|c| !c.is_control()).take(150).collect();
            return Err(ApiError::unprocessable(
                "tool_not_named",
                format!(
                    "The template names no tool {shown}: only one it names can run without a card."
                ),
            )
            .with("tool", shown));
        }
        if !out.iter().any(|t| t == tool) {
            out.push(tool.to_string());
        }
    }
    Ok(out)
}

/// [`named`], at a team's start: with the right a standing permission takes.
pub(super) fn settle(
    ctx: &crate::server::context::ClientContext,
    template: &Template,
    asked: &[String],
) -> ApiResult<Vec<String>> {
    let tools = named(template, asked)?;
    if !tools.is_empty() {
        require_dangerous(ctx, LETS)?;
    }
    Ok(tools)
}

// ─────────────────────────── is its server there ───────────────────────────

/// Whether the account a role runs under has the server a tool comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Standing {
    /// Its settings name one so called.
    There,
    /// They name none: every call would fail.
    Missing,
    /// Nobody here can say: a plugin's or claude.ai's own, or a role that
    /// runs on another computer.
    Unknown,
}

/// A role that uses a tool, and whether its server is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsedBy {
    pub role: String,
    /// The account it runs under (its id).
    pub account: String,
    pub standing: Standing,
}

/// A tool the template names, for the start sheet and the team's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    pub tool: String,
    pub description: String,
    /// The MCP server it comes from.
    pub server: String,
    /// It runs without a card in this team.
    pub allowed: bool,
    /// The roles Claude runs that use it.
    pub roles: Vec<UsedBy>,
}

/// Where a role runs, as far as its MCP servers go.
struct Whereabouts {
    role: String,
    account: String,
    /// Its folder on this computer; `None`: it runs on another one.
    folder: Option<PathBuf>,
}

/// A server's name as Claude Code writes it into its tools' names.
fn as_named(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    name.chars()
        .map(|c| if plain(c) { c } else { '_' })
        .collect()
}

/// The server `tool` comes from, as its name has it: the one of `servers`
/// whose name it begins with, else what comes before its first `__` (a
/// server's own name may hold one: `My Notes (work)`).
fn server_of(tool: &OutsideTool, servers: &[String]) -> (String, bool) {
    let rest = tool.tool.strip_prefix("mcp__").unwrap_or_default();
    let named = servers.iter().map(|s| as_named(s)).filter(|s| {
        let own = rest.strip_prefix(s.as_str());
        own.is_some_and(|t| t.len() > 2 && t.starts_with("__"))
    });
    match named.max_by_key(String::len) {
        Some(server) => (server, true),
        None => (tool.parts().unwrap_or_default().0.to_string(), false),
    }
}

/// Whether the account with `servers` has the one `tool` comes from.
fn standing(tool: &OutsideTool, servers: &[String]) -> Standing {
    match server_of(tool, servers) {
        (_, true) => Standing::There,
        // Claude Code gets these elsewhere than from its own list.
        (server, _)
            if ["plugin_", "claude_ai_"]
                .iter()
                .any(|p| server.starts_with(p)) =>
        {
            Standing::Unknown
        }
        _ => Standing::Missing,
    }
}

/// The tools `template` names, and for each role that uses one whether the
/// account it runs under (`places`) has its server.
async fn views(
    state: &AppState,
    template: &Template,
    allowed: &[String],
    places: &[Whereabouts],
) -> Vec<ToolView> {
    // Each account's servers, with those of the folders its roles work in.
    let mut known: BTreeMap<(String, PathBuf), Vec<String>> = BTreeMap::new();
    for p in places {
        let Some(folder) = &p.folder else { continue };
        let key = (p.account.clone(), folder.clone());
        if known.contains_key(&key) {
            continue;
        }
        let there = connectors::names(state, Some(&p.account), Some(folder)).await;
        known.insert(key, there.unwrap_or_default());
    }
    let every: Vec<String> = known.values().flatten().cloned().collect();
    let view = |o: &OutsideTool| {
        let (server, _) = server_of(o, &every);
        let roles = places.iter().filter(|p| o.is_for(&p.role)).map(|p| UsedBy {
            role: p.role.clone(),
            account: p.account.clone(),
            standing: match &p.folder {
                Some(f) => {
                    let there = known.get(&(p.account.clone(), f.clone()));
                    standing(o, there.map_or(&[][..], Vec::as_slice))
                }
                None => Standing::Unknown,
            },
        });
        ToolView {
            tool: o.tool.clone(),
            description: o.description.clone(),
            server,
            allowed: allowed.contains(&o.tool),
            roles: roles.collect(),
        }
    };
    template.outside_tools.iter().map(view).collect()
}

/// What [`before_start`] is asked: a start as it stands on the sheet.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetBody {
    pub template: String,
    pub project: String,
    pub account: Option<String>,
    pub folders: BTreeMap<String, FolderBody>,
    pub overrides: BTreeMap<String, RoleOverride>,
    pub spread: bool,
}

/// `POST /api/teams/tools {template, project, account?, folders?, overrides?,
/// spread?}` → `{tools: [ToolView]}`: the tools of other apps a team started
/// so would use, and whether their servers are there.
pub async fn before_start(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Body(body): Body<SheetBody>,
) -> ApiResult<Json<Value>> {
    let found = state.teams.templates.get(body.template.trim());
    let (template, _) =
        found.ok_or_else(|| ApiError::not_found("template_not_found", "No such template."))?;
    let given = |a: &Option<String>| {
        let a = a.as_deref().map(str::trim).filter(|a| !a.is_empty());
        a.map(str::to_string)
    };
    let project = body.project.trim();
    let account = given(&body.account).unwrap_or_else(|| state.accounts.account_for_cwd(project));
    let mut places = Vec::new();
    for role in &template.roles {
        let o = body.overrides.get(&role.id);
        let role = o.map_or_else(|| role.clone(), |o| o.apply(role));
        if role.is_chatgpt() {
            continue;
        }
        let own = role.folder_slot().and_then(|slot| body.folders.get(slot));
        let away = own.and_then(|f| f.machine.as_deref()).map(str::trim);
        let away = away.is_some_and(|m| !m.is_empty()) || role.names_computer().is_some();
        // (A worker of a team that spreads may start on any computer.)
        let away = away || (body.spread && !role.lead && !role.stays && own.is_none());
        let folder = own.map_or(project, |f| f.path.trim());
        places.push(Whereabouts {
            account: o.and_then(|o| given(&o.account)).unwrap_or(account.clone()),
            folder: (!away).then(|| PathBuf::from(folder)),
            role: role.id,
        });
    }
    let tools = views(&state, &template, &[], &places).await;
    Ok(Json(json!({ "tools": tools })))
}

/// Where the roles of `team` that Claude runs are.
fn places_of(team: &Team) -> Vec<Whereabouts> {
    let claudes = team.template.roles.iter().filter(|r| !r.is_chatgpt());
    claudes
        .filter_map(|role| {
            let folder = team.folder_of(role)?;
            let away = folder.machine.is_some() || team.runs_elsewhere(role);
            // (One no computer was chosen for yet may start on any.)
            let away = away || team.open_to(role).is_some();
            Some(Whereabouts {
                role: role.id.clone(),
                account: team.account_of(&role.id).to_string(),
                folder: (!away).then(|| FsPath::new(&folder.path).to_path_buf()),
            })
        })
        .collect()
}

/// `GET /api/teams/{id}/tools` → `{tools: [ToolView]}`: the tools of other
/// apps this team's roles use, which run without a card, and whether their
/// servers are there.
pub async fn list(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let places = places_of(&team);
    let tools = views(&state, &team.template, &team.allowed_tools, &places).await;
    Ok(Json(json!({ "tools": tools })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AllowBody {
    /// All of them that run without a card from now on, by name.
    pub allow: Vec<String>,
}

/// `PUT /api/teams/{id}/tools {allow: [name]}`: the tools of other apps this
/// team's roles use without a card from now on, all of them. Letting one more
/// takes the dangerous right; taking one back does not. It holds at once, for
/// the calls of the roles that run. Answers the team.
pub async fn put(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<AllowBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    let tools = named(&team.template, &body.allow)?;
    if tools.iter().any(|t| !team.allowed_tools.contains(t)) {
        require_dangerous(&ctx, LETS)?;
    }
    state
        .teams
        .update(&team.id, |t| t.allowed_tools.clone_from(&tools));
    audit(
        &state,
        &ctx,
        "team.tools",
        json!({ "team": id, "allowed": tools }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "changed which tools of other apps the team on {} uses without asking",
            team.label
        ),
    );
    let (before, team) = (team, team_of(&state, &id)?);
    tell(&state, &before, &team).await;
    super::delegation::publish_team(&state, &team.id).await;
    Ok(Json(teams::view(&state, &team).await))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, roles: &[&str]) -> OutsideTool {
        OutsideTool {
            tool: name.into(),
            description: "Asks how far a film is.".into(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            extra: BTreeMap::new(),
        }
    }

    /// A template of a lead, a producer and a writer that names `tools`.
    fn template(tools: Vec<OutsideTool>) -> Template {
        let role = |id: &str, lead: bool| RoleDef {
            id: id.into(),
            title: id.into(),
            lead,
            ..Default::default()
        };
        Template {
            id: "film-desk".into(),
            name: "Film desk".into(),
            roles: vec![
                role("lead", true),
                role("producer", false),
                role("writer", false),
            ],
            outside_tools: tools,
            ..Default::default()
        }
    }

    const STATUS: &str = "mcp__studio__film_status";
    const CREATE: &str = "mcp__studio__film_create";

    #[test]
    fn a_role_hears_of_the_tools_it_uses_and_no_other() {
        let t = template(vec![tool(STATUS, &["producer"]), tool(CREATE, &[])]);
        let told = |id: &str| told(&t, t.role(id).unwrap());
        assert!(told("producer").contains(STATUS) && told("producer").contains(CREATE));
        assert!(!told("writer").contains(STATUS) && told("writer").contains(CREATE));
        assert!(
            told("lead").contains("(Asks how far a film is)"),
            "{}",
            told("lead")
        );
        // ChatGPT's roles do not have Claude Code's servers.
        let mut c = t.role("producer").unwrap().clone();
        c.give_to(Some(crate::claude::model::Assistant::ChatGpt));
        assert_eq!(super::told(&t, &c), "");
        assert_eq!(super::told(&template(Vec::new()), &t.roles[0]), "");
    }

    #[test]
    fn a_charter_names_as_many_as_fit_and_counts_the_rest() {
        let most: Vec<OutsideTool> = (0..crate::orchestration::templates::MAX_OUTSIDE_TOOLS)
            .map(|i| OutsideTool {
                tool: format!("mcp__studio__{}_{i:02}", "a".repeat(60)),
                description: "Ü".repeat(200),
                ..Default::default()
            })
            .collect();
        let t = template(most);
        let said = told(&t, &t.roles[0]);
        assert!(
            said.chars().count() < TOLD_MAX + 400,
            "{}",
            said.chars().count()
        );
        assert!(
            said.contains("_00 (Ü") && said.contains(" more of the same apps."),
            "{said}"
        );
    }

    #[test]
    fn a_role_is_given_exact_names_of_other_apps_tools_alone() {
        for ok in [STATUS, "mcp__My_Notes__work___find"] {
            assert!(is_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Bash",
            "mcp__studio",
            "mcp__studio__",
            "mcp__studio__film_*",
            "mcp__studio__film_status,Bash",
            "mcp__plugin_mother-claude_mc__task_done",
        ] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_tool_taken_out_of_the_template_is_no_longer_allowed() {
        let mut t = template(vec![tool(STATUS, &["producer"]), tool(CREATE, &[])]);
        let mut allowed = vec![STATUS.to_string(), CREATE.to_string()];
        prune(&t, &mut allowed);
        assert_eq!(allowed.len(), 2);
        without_role(&mut t, "producer");
        prune(&t, &mut allowed);
        assert_eq!(allowed, [CREATE]);
    }

    #[test]
    fn a_person_allows_only_what_the_template_names() {
        let t = template(vec![tool(STATUS, &[]), tool(CREATE, &[])]);
        let ask = |names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            named(&t, &names)
        };
        assert_eq!(
            ask(&[STATUS, " mcp__studio__film_status "]).unwrap(),
            [STATUS]
        );
        assert!(ask(&[]).unwrap().is_empty());
        for other in ["mcp__studio__film_delete", "mcp__studio", "Bash", ""] {
            let e = ask(&[STATUS, other]).unwrap_err();
            assert_eq!(e.code, "tool_not_named", "{other}");
        }
    }

    #[test]
    fn a_role_that_leaves_takes_the_tools_named_for_it_alone() {
        let mut t = template(vec![
            tool(STATUS, &["producer"]),
            tool(CREATE, &["producer", "writer"]),
            tool("mcp__studio__film_read", &[]),
        ]);
        without_role(&mut t, "producer");
        let left: Vec<(&str, usize)> = t
            .outside_tools
            .iter()
            .map(|o| (o.tool.as_str(), o.roles.len()))
            .collect();
        // One for every role stays for every role; one for nobody is gone,
        // never for everybody.
        assert_eq!(left, [(CREATE, 1), ("mcp__studio__film_read", 0)]);
    }

    #[test]
    fn a_tool_that_runs_without_a_card_reaches_no_more_roles_unasked() {
        let allowed = vec![STATUS.to_string()];
        let is = |b: &[&str], a: &[&str]| {
            no_wider(
                &template(vec![tool(STATUS, b)]),
                &template(vec![tool(STATUS, a)]),
                &allowed,
            )
        };
        assert!(is(&["producer"], &["producer"]));
        assert!(is(&["producer", "writer"], &["writer"]));
        assert!(is(&[], &["writer"]) && is(&[], &[]));
        assert!(!is(&["producer"], &["producer", "writer"]));
        assert!(!is(&["producer"], &[]));
        // One that asks may be named for anybody, and one may go.
        let both = template(vec![tool(STATUS, &["producer"]), tool(CREATE, &[])]);
        assert!(no_wider(
            &template(vec![tool(STATUS, &["producer"])]),
            &both,
            &allowed
        ));
        assert!(no_wider(&both, &template(Vec::new()), &allowed));
        // Taken out and named again it is new.
        assert!(!no_wider(&template(Vec::new()), &both, &allowed));
    }

    #[test]
    fn a_server_is_there_missing_or_nobody_can_say() {
        let has = ["studio".to_string(), "My Notes (work)".to_string()];
        let is = |name: &str| standing(&tool(name, &[]), &has);
        assert_eq!(is(STATUS), Standing::There);
        assert_eq!(is("mcp__tracker__find"), Standing::Missing);
        // A server's own name may hold what parts it from its tool's.
        let notes = tool("mcp__My_Notes__work___find", &[]);
        assert_eq!(standing(&notes, &has), Standing::There);
        assert_eq!(server_of(&notes, &has).0, "My_Notes__work_");
        for unseen in ["mcp__plugin_figma_figma__get", "mcp__claude_ai_Gmail__send"] {
            assert_eq!(is(unseen), Standing::Unknown, "{unseen}");
        }
    }
}
