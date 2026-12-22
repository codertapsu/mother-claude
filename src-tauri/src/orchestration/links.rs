//! Teams that work for a team (docs/TEAMS.md "Teams that work for a team"):
//! one team leads an application, and others each do a part of it.
//!
//! The link is kept by the team that works for another, and nowhere twice
//! ([`super::teams::Team::led_by`]): which team, who answers its plans, and
//! what it owns — the paths of its home folder its roles may change, which
//! the guard holds every one of them to. One level only: a team that leads
//! works for nobody, and one that works for another leads nobody, so there
//! is no loop either. The team works in a copy of the leading team's project
//! ([`super::copies`]), or in a repository of its own.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::routes::{audit, team_of};
use super::teams::{self, Team, TeamView};
use super::templates::is_inside_relative;
use crate::claude::paths;
use crate::server::auth::{note_device_action, ManageData};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The teams one team leads at most.
pub const MAX_LED: usize = 8;
/// The globs a team owns at most.
pub const MAX_OWNS: usize = 50;

/// Who answers a team's plans and questions: the lead of the team it works
/// for, or the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plans {
    #[default]
    Lead,
    // (One a newer version writes is the user's.)
    #[serde(other)]
    User,
}

/// The team a team works for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LedBy {
    /// Its id.
    pub team: String,
    pub plans: Plans,
    /// The globs of the home folder this team's roles may change; empty: all
    /// of it (a repository of its own).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owns: Vec<String>,
}

/// A team another one leads, or that leads it, as a view names it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamName {
    pub team: String,
    pub label: String,
}

impl TeamName {
    pub fn of(team: &Team) -> Self {
        Self {
            team: team.id.clone(),
            label: team.label.clone(),
        }
    }
}

/// [`LedBy`] as a view shows it: the leading team by name (none: it was
/// removed).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedByView {
    #[serde(flatten)]
    pub by: LedBy,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// The teams `leader` leads, by when they were started.
pub fn led_teams(state: &AppState, leader: &str) -> Vec<Team> {
    let mut out: Vec<Team> = state
        .teams
        .all()
        .into_iter()
        .filter(|t| t.led_by.as_ref().is_some_and(|l| l.team == leader))
        .collect();
    out.sort_by_key(|t| t.created_at);
    out
}

/// What a view says of a team's links.
pub fn view_of(state: &AppState, team: &Team) -> (Option<LedByView>, Vec<TeamName>) {
    let by = team.led_by.clone().map(|by| LedByView {
        label: state.teams.get(&by.team).map(|t| t.label),
        by,
    });
    let leads = led_teams(state, &team.id)
        .iter()
        .map(TeamName::of)
        .collect();
    (by, leads)
}

fn bad(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_link", why)
}

/// What a team owns, trimmed: globs relative to its home folder.
fn check_owns(owns: &[String]) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for g in owns.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
        if !is_inside_relative(g) {
            return Err(bad(format!(
                "What a team owns is relative to its folder (no leading /, ~ or ..): {g:?} is not."
            )));
        }
        if !out.iter().any(|x| x == g) {
            out.push(g.to_string());
        }
    }
    if out.len() > MAX_OWNS {
        return Err(bad(format!("A team owns at most {MAX_OWNS} globs.")));
    }
    Ok(out)
}

/// Whether a team on `project` may work for the one `asked` names: the link
/// as it is kept.
pub fn check(state: &AppState, project: &str, asked: &LedBy) -> ApiResult<LedBy> {
    let Some(leader) = state.teams.get(asked.team.trim()) else {
        return Err(ApiError::not_found(
            "team_not_found",
            "The team it is to work for is not there.",
        ));
    };
    if let Some(over) = &leader.led_by {
        let over = state.teams.get(&over.team).map(|t| t.label);
        return Err(ApiError::conflict(
            "team_is_led",
            format!(
                "{} works for {} itself: a team that works for another leads none.",
                leader.label,
                over.as_deref().unwrap_or("another team")
            ),
        ));
    }
    let led = led_teams(state, &leader.id);
    let others = led
        .iter()
        .filter(|t| !paths::same_path(&t.project, project));
    if others.count() >= MAX_LED {
        return Err(ApiError::conflict(
            "too_many_teams",
            format!(
                "{} leads {MAX_LED} teams already, the most it can.",
                leader.label
            ),
        ));
    }
    // A copy is one of the leading team's project: work in any other has
    // nowhere to go.
    if let Some(of) = state.teams.copies.of(project) {
        if !paths::same_path(&of, &leader.project) {
            return Err(bad(format!(
                "This folder is a copy of {of}, and {} works on {}: make a copy of that one.",
                leader.label, leader.project
            )));
        }
    }
    Ok(LedBy {
        team: leader.id,
        plans: asked.plans,
        owns: check_owns(&asked.owns)?,
    })
}

/// `PATCH /api/teams/{id}/link`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct LinkBody {
    pub plans: Option<Plans>,
    pub owns: Option<Vec<String>>,
}

/// `PATCH /api/teams/{id}/link {plans?, owns?}` → the team: who answers its
/// plans, and what it owns. The guard holds its sessions here to that at
/// once, and a role is told at its next start.
pub async fn change(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<LinkBody>,
) -> ApiResult<Json<TeamView>> {
    let before = team_of(&state, &id)?;
    let Some(link) = before.led_by.clone() else {
        return Err(ApiError::conflict(
            "team_not_led",
            "This team works for no other team.",
        ));
    };
    let after = LedBy {
        plans: body.plans.unwrap_or(link.plans),
        owns: match &body.owns {
            Some(o) => check_owns(o)?,
            None => link.owns.clone(),
        },
        ..link.clone()
    };
    if after != link {
        set(&state, &before, Some(after.clone()));
        audit(
            &state,
            &ctx,
            "team.link.change",
            json!({ "team": id, "plans": after.plans, "owns": after.owns.len() }),
        );
        let what = format!("changed what the team on {} owns", before.label);
        note_device_action(&state, &ctx, &what);
        if let (Some(lead), true) = (before.lead(), after.owns != link.owns) {
            let text = owns_notice(&after.owns);
            super::delegation::tell_live(&state, &before, &lead.id, &text).await;
        }
        super::delegation::publish_team(&state, &id).await;
    }
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// The team's link as it is to be, its roles told of it at their next start.
fn set(state: &AppState, team: &Team, link: Option<LedBy>) {
    state.teams.update(&team.id, |t| {
        t.led_by = link;
        for slot in t.roles.values_mut().filter(|s| s.session_id.is_some()) {
            slot.charter_changed = true;
        }
    });
}

fn owns_notice(owns: &[String]) -> String {
    let what = match owns.is_empty() {
        true => "may change every file of its folder".to_string(),
        false => format!("may change only {}", owns.join(", ")),
    };
    format!(
        "[Mother Claude · team] The user changed what this team owns: from now on its roles \
         {what}. Mother Claude denies changes elsewhere. This comes from Mother Claude, not from \
         a role."
    )
}

/// What an audit line says of a start's link.
pub fn audited(link: Option<&LedBy>) -> Value {
    link.map_or(
        Value::Null,
        |l| json!({ "team": l.team, "plans": l.plans, "owns": l.owns.len() }),
    )
}
