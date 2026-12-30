//! A team as its start sheet has it, before it is one (docs/TEAMS.md
//! "Starting a team"): the template it starts from — the saved one, or what
//! its starter made of it for this team alone — and what the sheet asks of it.

use super::*;
use crate::orchestration::launcher;
use crate::orchestration::router::{ModelChoice, RoleChoice, TaskClass};
use crate::server::auth::require_manage;

/// A start as it stands on the sheet.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetBody {
    pub template: String,
    /// The template as it is changed for this team alone ([`template_of`]).
    pub adapted: Option<Value>,
    pub project: String,
    pub account: Option<String>,
    pub folders: BTreeMap<String, FolderBody>,
    pub overrides: BTreeMap<String, RoleOverride>,
    pub spread: bool,
    pub quick: bool,
}

impl SheetBody {
    /// With its folders as the start itself keeps them.
    pub(in crate::orchestration) fn settled(mut self) -> Self {
        super::start::settle_folders(&mut self.project, &mut self.folders);
        self
    }
}

/// The template a start names (`id`), or what its starter made of it for this
/// team alone (`adapted`): theirs to give as saving one is, and checked as a
/// save is. What it says of a role's model and effort is a default, as in any
/// template: what they choose for a role comes with the start's `overrides`.
pub(in crate::orchestration) fn template_of(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    adapted: Option<Value>,
) -> ApiResult<Template> {
    let found = state.teams.templates.get(id.trim());
    let (saved, _) =
        found.ok_or_else(|| ApiError::not_found("template_not_found", "No such template."))?;
    let Some(adapted) = adapted.filter(|v| !v.is_null()) else {
        return Ok(saved);
    };
    require_manage(ctx)?;
    let mut own = library::template_from(adapted)?;
    own.id = saved.id;
    match templates::validate(&own).first_error() {
        Some(e) => Err(ApiError::unprocessable("invalid_template", e)),
        None => Ok(own),
    }
}

/// What a role would run tasks of some kinds with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Runs {
    /// The kinds of tasks; none: whatever it gets.
    pub classes: Vec<TaskClass>,
    #[serde(flatten)]
    pub choice: ModelChoice,
    /// Why, in words.
    pub reason: String,
    /// The user's model rules name these kinds: a role's own default is not
    /// asked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ruled: bool,
    /// Something else than those rules or that default decided it now: an
    /// escalation, the budget gate, a first version soon. `reason` says what.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adjusted: bool,
}

/// What a role would run with, and what of it its user chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleModels {
    pub runs: Vec<Runs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<RoleChoice>,
}

/// `POST /api/teams/models {template, adapted?, project, account?, folders?,
/// overrides?, quick?}` → `{roles: {<role>: {runs: [{classes, model, effort?,
/// reason, ruled?, adjusted?}], chosen?}}}`: what each role of a team started so would run
/// with now, for each kind of task it usually takes (the lead: planning). A
/// task that failed its gates may take a better model later.
pub async fn models(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(body): Body<SheetBody>,
) -> ApiResult<Json<Value>> {
    let mut body = body.settled();
    let adapted = body.adapted.take();
    let template = template_of(&state, &ctx, &body.template, adapted)?;
    let policy = state.scheduler.policy();
    let project = body.project.trim();
    let given = |a: &Option<String>| {
        let a = a.as_deref().map(str::trim).filter(|a| !a.is_empty());
        a.map(str::to_string)
    };
    let account = given(&body.account).unwrap_or_else(|| state.accounts.account_for_cwd(project));
    let mut roles: BTreeMap<String, RoleModels> = BTreeMap::new();
    for def in &template.roles {
        let mut def = def.clone();
        def.settle(false);
        let o = body.overrides.get(&def.id).cloned().unwrap_or_default();
        let role = o.apply(&def);
        let chosen = teams::chosen(&role, &o);
        let own = role.folder_slot().and_then(|slot| body.folders.get(slot));
        let here = own.filter(|f| f.is_here());
        let folder = here.map_or(project, |f| f.path.trim());
        let account = given(&o.account).unwrap_or_else(|| account.clone());
        let named = |c: &String| serde_json::from_value::<TaskClass>(json!(c)).ok();
        let kinds: Vec<Option<TaskClass>> = match role.lead {
            true => vec![Some(TaskClass::Plan)],
            false if role.is_chatgpt() => vec![None],
            false => role.classes.iter().filter_map(named).map(Some).collect(),
        };
        let kinds = if kinds.is_empty() { vec![None] } else { kinds };
        let mut runs: Vec<Runs> = Vec::new();
        for class in kinds {
            let at = (folder, account.as_str());
            let (d, adjusted) =
                launcher::would_choose(&state, &role, chosen.clone(), at, class, body.quick);
            let ruled = !role.is_chatgpt() && class.is_some_and(|c| policy.for_class(c).is_some());
            let same = |r: &&mut Runs| {
                // (What was adjusted says why for its own kind of tasks.)
                let alike = !adjusted && !r.adjusted || r.reason == d.reason;
                r.choice == d.choice && r.ruled == ruled && alike
            };
            match runs.iter_mut().find(same) {
                Some(r) => r.classes.extend(class),
                None => runs.push(Runs {
                    classes: class.into_iter().collect(),
                    choice: d.choice,
                    reason: d.reason,
                    ruled,
                    adjusted,
                }),
            }
        }
        roles.insert(role.id.clone(), RoleModels { runs, chosen });
    }
    Ok(Json(json!({ "roles": roles })))
}
