//! *Never ask*, for a team (docs/PERMISSIONS.md "Never ask"): what Claude Code
//! still asks its roles that run in Bypass permissions is answered yes at
//! once, here and on another computer that gave this one its `dangerous`
//! grant (`machines::work::roles::unasked_now`). What may go so is
//! `pending::unasked`'s to say; this is the choice alone ([`Team::unasked`]):
//! made as the team starts (`unasked` on `POST /api/teams`) or on its page,
//! with the dangerous right, taken back by anybody who may change a team, and
//! never a template's or a role's to make.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::json;

use super::routes::{audit, team_of};
use super::teams::{self, Team};
use crate::server::auth::{note_device_action, require_dangerous, ManageData};
use crate::server::error::ApiResult;
use crate::server::routes::Body;
use crate::state::AppState;

/// What turning it on is called where it is refused, and in the log.
pub(super) const LETS: &str = "Never asking a team's roles that run in Bypass permissions";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnaskedBody {
    pub unasked: bool,
}

/// `PUT /api/teams/{id}/unasked {unasked}`: whether its roles in Bypass
/// permissions are never asked. Turning it on needs the dangerous right and
/// answers what waits; turned off, the next call is asked about again — also
/// on the other computers its roles run on, as soon as each hears it. Answers
/// the team.
pub async fn put(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<UnaskedBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    if body.unasked {
        require_dangerous(&ctx, LETS)?;
    }
    if team.unasked != body.unasked {
        state.teams.update(&team.id, |t| t.unasked = body.unasked);
        audit(
            &state,
            &ctx,
            "team.unasked",
            json!({ "team": id, "unasked": body.unasked }),
        );
        let does = match body.unasked {
            true => format!(
                "turned off every question to the team on {} in Bypass permissions",
                team.label
            ),
            false => format!(
                "wants to be asked again by the team on {} in Bypass permissions",
                team.label
            ),
        };
        note_device_action(&state, &ctx, &does);
        // What waits here first: a computer that is off takes its time to be told.
        // All of it even when the caller goes away meanwhile.
        let (st, t) = (state.clone(), team_of(&state, &id)?);
        super::launcher::to_the_end(async move {
            if t.unasked {
                crate::pending::settle_unasked(&st).await;
            }
            super::delegation::publish_team(&st, &t.id).await;
            tell(&st, &t).await;
        })
        .await;
    }
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// The computers its roles run on hold them to the choice made now.
async fn tell(state: &AppState, team: &Team) {
    let away = |r: &&super::templates::RoleDef| team.slot(&r.id).remote.is_some();
    let roles = team.template.roles.iter().filter(away);
    let roles = roles.map(|r| r.id.clone()).collect();
    super::outside::tell_roles(state, team, roles).await;
}
