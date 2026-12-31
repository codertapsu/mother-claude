//! A running team's earlier settings (docs/TEAMS.md "Changing a running
//! team"): each edit keeps the template and the roles' own accounts it
//! replaced (`<app data dir>/teams/<team>/revisions/<n>.json`, 0600,
//! atomic, the last [`KEEP`]), and they go with the team. Going back is
//! the edits that make the team so again, each one checked as any edit is
//! (`409 role_busy`, the dangerous right, `409 confirm_command`): the
//! team's editor makes them from a version it reads here.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::*;
use crate::orchestration::revisions::{self, Revision};

/// The versions a running team keeps: one an edit, and going back is an
/// edit or a few.
pub const KEEP: usize = 20;

/// What one edit replaced, and the edit.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamRevision {
    /// The team's template as it ran before the edit.
    pub template: Template,
    /// Each role's own account then (absent: the team's).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub accounts: BTreeMap<String, String>,
    /// What the user had chosen for a role then ([`Team::chosen_for`]); a
    /// revision from before v0.30.0 does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<BTreeMap<String, RoleChoice>>,
    /// The edit that replaced it: `add`, `change`, `remove` or `settings`.
    pub edit: String,
    /// The role it added, changed or removed, and its title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role_title: Option<String>,
    /// What it changed (`fields`, as the audit has them) in words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub words: String,
    /// Who made it, as the audit names them (`desktop`, a device's name,
    /// `lead`).
    pub by: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The folder of a team's earlier settings (none without a data dir).
fn dir_of(state: &AppState, team: &str) -> Option<PathBuf> {
    let data = state.teams.data_dir()?;
    teams::is_team_id(team).then(|| data.join("teams").join(team).join("revisions"))
}

/// Each role's own account in a team.
pub fn accounts_of(team: &Team) -> BTreeMap<String, String> {
    team.overrides
        .iter()
        .filter_map(|(r, o)| o.account.clone().map(|a| (r.clone(), a)))
        .collect()
}

/// What the user chose for each role of a team.
fn chosen_of(team: &Team) -> BTreeMap<String, RoleChoice> {
    let roles = team.template.roles.iter();
    roles
        .filter_map(|r| Some((r.id.clone(), team.chosen_for(r)?)))
        .collect()
}

impl Edit {
    fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "add",
            Self::Change(_) => "change",
            Self::Remove(_) => "remove",
            Self::Settings => "settings",
        }
    }
}

/// Keep what an edit replaced. Never refuses: the edit is made already, so
/// a version that cannot be written is only logged.
pub(super) fn keep(
    state: &AppState,
    before: &Team,
    after: &Team,
    edit: &Edit,
    fields: &[String],
    by: &str,
    now: i64,
) {
    let Some(dir) = dir_of(state, &before.id) else {
        return;
    };
    // (A role Claude has for now is kept as it was set up.)
    let before = &before.as_set_up();
    // It ran since the edit before it, or since the team started.
    let saved_at = revisions::numbers(&dir)
        .last()
        .and_then(|n| revisions::read::<TeamRevision>(&dir, *n))
        .map_or(before.created_at, |r| r.replaced_at);
    let role = edit.role().map(str::to_string);
    let role_title = role.as_deref().and_then(|r| {
        after
            .role(r)
            .or_else(|| before.role(r))
            .map(|d| d.title.clone())
    });
    let words = match edit {
        Edit::Change(_) | Edit::Settings => words(fields),
        Edit::Add(_) | Edit::Remove(_) => String::new(),
    };
    let r = TeamRevision {
        template: before.template.clone(),
        accounts: accounts_of(before),
        chosen: Some(chosen_of(before)),
        edit: edit.kind().into(),
        role,
        role_title,
        fields: fields.to_vec(),
        words,
        by: by.to_string(),
        extra: Default::default(),
    };
    if let Err(e) = revisions::push(&dir, KEEP, saved_at, now, &r) {
        tracing::warn!(team = %before.id, error = %e, "a running team's earlier settings were not kept");
    }
}

/// A version as listed: what replaced it, not the template.
fn row(r: &Revision<TeamRevision>) -> Value {
    let v = &r.value;
    json!({
        "n": r.n,
        "savedAt": r.saved_at,
        "replacedAt": r.replaced_at,
        "edit": v.edit,
        "role": v.role,
        "roleTitle": v.role_title,
        "fields": v.fields,
        "words": v.words,
        "by": v.by,
        "roles": v.template.roles.len(),
    })
}

/// `GET /api/teams/{id}/revisions` → `{revisions: [{n, savedAt,
/// replacedAt, edit, role, roleTitle, fields, words, by, roles}]}`, the
/// newest first: the team's settings each edit replaced, and the edit.
pub async fn list_revisions(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let rows: Vec<Value> = dir_of(&state, &team.id)
        .map(|d| revisions::list::<TeamRevision>(&d))
        .unwrap_or_default()
        .iter()
        .map(row)
        .collect();
    Ok(Json(json!({ "revisions": rows })))
}

/// `GET /api/teams/{id}/revisions/{n}` → the row with the `template`, the
/// roles' own `accounts` and what was `chosen` for them as they were: what the
/// team's editor goes back to, through the edits any change makes.
pub async fn get_revision(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let r = dir_of(&state, &team.id)
        .and_then(|d| revisions::read::<TeamRevision>(&d, n))
        .ok_or_else(|| {
            ApiError::not_found(
                "revision_not_found",
                format!("No earlier version {n} of this team's settings is kept."),
            )
        })?;
    let mut out = row(&r);
    out["template"] = json!(r.value.template);
    out["accounts"] = json!(r.value.accounts);
    if let Some(chosen) = &r.value.chosen {
        out["chosen"] = json!(chosen);
    }
    Ok(Json(out))
}
