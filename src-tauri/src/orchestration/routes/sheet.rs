//! A team as its start sheet has it, before it is one (docs/TEAMS.md
//! "Starting a team"): the template it starts from — the saved one, or what
//! its starter made of it for this team alone — and what the sheet asks of it.

use super::*;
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
