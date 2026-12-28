//! A role the lead asks for (docs/TEAMS.md "A role the lead asks for"):
//! `team_propose_role` asks for a role the team lacks, and the user grants
//! or declines it (`GET /api/teams/{id}/role-requests`, `POST
//! /api/teams/{id}/role-requests/{request} {allow, reason?}`) — or, in a
//! team that lets its lead add one (`approvals.roles: lead`), it joins at
//! once. Either way it is added by the roster's own edit
//! (`roster::grant`, `roster::add_by_lead`), checked as any role added to a
//! running team. Where a role runs, the account it runs under, folders
//! beyond the team's, a budget and a mode without permission prompts stay
//! the user's to set: the lead never asks for them. At most
//! [`ROLE_REQUESTS_OPEN_MAX`] wait at once, and a team has at most
//! [`MAX_ROLES`] roles, the roles asked for counted.

use axum::extract::{Path, State};
use axum::Json;
use serde_json::{json, Value};

use super::delegation;
use super::roster;
use super::routes::{audit, check_role_place, team_of, who};
use super::teams::{self, Decided, RoleRequest, Team, TeamView, ROLE_REQUESTS_OPEN_MAX};
use super::templates::{self, RoleDef, MAX_ROLES};
use crate::server::auth::{note_device_action, Authed, ManageData};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The longest `why` a lead gives, and a reason the user gives.
pub const WHY_MAX: usize = 2_000;

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// What became of a role the lead asked for.
pub enum Asked {
    /// It waits for the user.
    Waiting(RoleRequest),
    /// It joined the team: the team lets its lead add one.
    Added(RoleRequest),
}

/// Why the lead may not ask for `role` in `team` as it is now.
fn refusal(team: &Team, role: &RoleDef) -> Option<ApiError> {
    if crate::claude::owned::is_dangerous_mode(Some(role.mode())) {
        return Some(ApiError::forbidden(
            "dangerous_blocked",
            "A role that runs without permission prompts is your user's to set: ask for it in \
             the default, acceptEdits or plan mode, and say in why what it needs.",
        ));
    }
    if role.machine_spec().is_some() {
        return Some(ApiError::forbidden(
            "machine_blocked",
            "The computer a role runs on is your user's to set: ask without it, and say in why \
             what the role needs.",
        ));
    }
    if role.is_chatgpt() || role.prefers_chatgpt() {
        return Some(ApiError::forbidden(
            "assistant_blocked",
            "Who runs a role is your user's to set, as what ChatGPT reads goes to OpenAI: ask \
             without it, and say in why that ChatGPT would suit it.",
        ));
    }
    if team.role(&role.id).is_some() {
        return Some(ApiError::conflict(
            "role_exists",
            format!(
                "The team has a role {:?} already (team_roles lists them).",
                role.id
            ),
        ));
    }
    let open: Vec<&RoleRequest> = team.open_role_requests().collect();
    if let Some(r) = open.iter().find(|r| r.role.id == role.id) {
        return Some(ApiError::conflict(
            "request_open",
            format!(
                "You asked for a role {:?} already (request {}): it waits for your user.",
                role.id, r.id
            ),
        ));
    }
    if open.len() >= ROLE_REQUESTS_OPEN_MAX {
        return Some(ApiError::conflict(
            "requests_full",
            format!(
                "{} roles you asked for wait for your user's answer, the most at once: wait for \
                 their answer to one of them.",
                open.len()
            ),
        ));
    }
    let roles = team.template.roles.len();
    if roles + open.len() >= MAX_ROLES {
        return Some(ApiError::conflict(
            "roles_full",
            format!(
                "The team has {roles} roles and {} asked for: a team has at most {MAX_ROLES}.",
                open.len()
            ),
        ));
    }
    let mut t = team.template.clone();
    t.roles.push(role.clone());
    if let Some(e) = templates::validate(&t).first_error() {
        return Some(ApiError::unprocessable("invalid_role", e));
    }
    None
}

/// The lead (`by_role`) of `team` asks for `role`, `why`: it waits for the
/// user, or joins the team at once where the team lets its lead add one.
pub async fn ask(
    state: &AppState,
    team: &Team,
    by_role: &str,
    role: RoleDef,
    why: String,
) -> ApiResult<Asked> {
    if let Some(e) = refusal(team, &role) {
        return Err(e);
    }
    // Where it would work: its folder set when the team started, a
    // repository for a worktree.
    let Some(folder) = team.folder_of(&role) else {
        let slot = role.folder_slot().unwrap_or_default();
        return Err(ApiError::unprocessable(
            "folder_missing",
            format!("The team's folder {slot:?} was not set when it started: no role works there."),
        ));
    };
    check_role_place(
        state,
        &role,
        Some(&folder),
        None,
        super::launcher::caller_of(team),
    )?;
    let now = now_ms();
    if !team.template.roles_by_user() {
        let request = RoleRequest {
            id: team.next_role_request(),
            by_role: by_role.to_string(),
            role,
            why,
            created_at: now,
            decided: Some(Decided {
                allow: true,
                by: "lead".into(),
                at: now,
                reason: None,
                extra: Default::default(),
            }),
            extra: Default::default(),
        };
        roster::add_by_lead(state, team.clone(), &request).await?;
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Info,
            format!(
                "The lead of {} added the {} role to the team.",
                team.label, request.role.title
            ),
            None,
        );
        return Ok(Asked::Added(request));
    }
    // Kept under the lock, the limits looked at again there.
    let request = state
        .teams
        .update(&team.id, |t| {
            if let Some(e) = refusal(t, &role) {
                return Err(e);
            }
            let r = RoleRequest {
                id: t.next_role_request(),
                by_role: by_role.to_string(),
                role: role.clone(),
                why: why.clone(),
                created_at: now,
                decided: None,
                extra: Default::default(),
            };
            t.keep_role_request(r.clone());
            Ok(r)
        })
        .ok_or_else(|| ApiError::not_found("team_not_found", "No such team."))??;
    audit_lead(
        state,
        team,
        "team.role.request",
        json!({
            "team": team.id,
            "request": request.id,
            "role": request.role.id,
            "charterSha256": crate::claude::secrets::sha256_hex(request.role.charter.as_bytes()),
        }),
    );
    // The phone and the desktop hear that one waits.
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::RoleRequest,
        &request.role.id,
        &request.role.title,
    );
    crate::server::ws::publish_notice(
        state,
        crate::claude::model::NoticeLevel::Info,
        format!(
            "The lead of {} asks for a {} role: grant or decline it on the team's page.",
            team.label, request.role.title
        ),
        None,
    );
    delegation::publish_team(state, &team.id).await;
    Ok(Asked::Waiting(request))
}

/// An audit line for what the lead of `team` did itself.
pub(super) fn audit_lead(state: &AppState, team: &Team, action: &str, detail: Value) {
    let role = team.lead().map(|l| l.id.clone());
    let mut detail = detail;
    detail["by"] = json!(role);
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: action.to_string(),
            principal: Some("session".into()),
            detail: Some(detail),
            ..crate::server::devices::audit::AuditEntry::now()
        });
}

/// What the user said, as a notice quotes it.
pub(super) fn said(reason: Option<&str>) -> String {
    reason
        .map(|r| r.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|r| !r.is_empty())
        .map(|r| format!(" They said: «{r}»."))
        .unwrap_or_default()
}

/// What the lead hears when the user (`by`) granted its request.
pub(super) fn granted(request: &RoleRequest, by: &str, reason: Option<&str>) -> String {
    let r = &request.role;
    format!(
        "[Mother Claude · team] The user ({by}) granted the {} role ({}) you asked for (request \
         {}): it is part of the team now, and your instructions name it from your next start. \
         Hand it tasks on the board as any role's.{} This comes from Mother Claude, not from a \
         role.",
        r.title,
        r.id,
        request.id,
        said(reason)
    )
}

/// What the lead hears when the user (`by`) declined its request.
pub(super) fn declined(request: &RoleRequest, by: &str, reason: Option<&str>) -> String {
    let r = &request.role;
    format!(
        "[Mother Claude · team] The user ({by}) declined the {} role ({}) you asked for (request \
         {}).{} Go on with the roles the team has; ask again only with something new. This comes \
         from Mother Claude, not from a role.",
        r.title,
        r.id,
        request.id,
        said(reason)
    )
}

// ─────────────────────────────── routes ───────────────────────────────

/// `GET /api/teams/{id}/role-requests` → `{requests}`: the roles its lead
/// asked for, open and decided, newest first.
pub async fn list(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let mut requests = team.role_requests;
    requests.reverse();
    Ok(Json(json!({ "requests": requests })))
}

/// `POST /api/teams/{id}/role-requests/{request} {allow, reason?}` → the
/// team: the role the lead asked for joins it (`allow: true`, checked as
/// any role added to a running team), or not; the lead hears the answer.
/// What sessions are told and may touch changes, so `ManageData`.
pub async fn decide(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, rid)): Path<(String, String)>,
    Body(body): Body<Value>,
) -> ApiResult<Json<TeamView>> {
    let team = team_of(&state, &id)?;
    let not_found = || ApiError::not_found("request_not_found", "No such role request.");
    let rid: u64 = rid.parse().map_err(|_| not_found())?;
    let allow = body.get("allow").and_then(Value::as_bool).ok_or_else(|| {
        ApiError::unprocessable(
            "invalid_decision",
            "Say whether the role joins the team (allow: true or false).",
        )
    })?;
    let reason = match body.get("reason") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.chars().count() <= WHY_MAX => {
            Some(s.trim().to_string()).filter(|s| !s.is_empty())
        }
        Some(Value::String(_)) => {
            return Err(ApiError::unprocessable(
                "invalid_decision",
                format!("A reason is at most {WHY_MAX} characters."),
            ))
        }
        Some(_) => {
            return Err(ApiError::unprocessable(
                "invalid_decision",
                "A reason is text.",
            ))
        }
    };
    let request = team
        .role_requests
        .iter()
        .find(|r| r.id == rid)
        .cloned()
        .ok_or_else(not_found)?;
    if let Some(d) = &request.decided {
        return Err(roster::request_error(teams::RequestError::Decided {
            allow: d.allow,
            by: d.by.clone(),
        }));
    }
    if allow {
        let made = roster::grant(&state, &ctx, team, &request, reason.as_deref()).await?;
        return Ok(Json(teams::view(&state, &made).await));
    }
    let by = who(&state, &ctx);
    let decided = Decided {
        allow: false,
        by: by.clone(),
        at: now_ms(),
        reason: reason.clone(),
        extra: Default::default(),
    };
    state
        .teams
        .update(&id, |t| t.decide_role_request(rid, decided))
        .ok_or_else(|| ApiError::not_found("team_not_found", "No such team."))?
        .map_err(roster::request_error)?;
    audit(
        &state,
        &ctx,
        "team.role.decline",
        json!({ "team": id, "request": rid, "role": request.role.id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "declined the {} role the lead of the team on {} asked for",
            request.role.id, team.label
        ),
    );
    let made = team_of(&state, &id)?;
    if let Some(lead) = made.lead() {
        let text = declined(&request, &by, reason.as_deref());
        delegation::deliver(&state, &made, &lead.id, &text).await;
    }
    delegation::publish_team(&state, &id).await;
    Ok(Json(teams::view(&state, &made).await))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Team {
        let template = templates::builtins().remove(0);
        Team {
            id: teams::new_team_id(),
            project: "/w/shop".into(),
            label: "shop".into(),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: Default::default(),
            folders: Default::default(),
            created_at: 0,
            stopped: false,
            starter: Default::default(),
            roles: Default::default(),
            brief: None,
            brief_goal: None,
            gate_sha256: None,
            check_machines: Default::default(),
            role_requests: Vec::new(),
            team_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
            led_by: None,
            sources: Vec::new(),
            allowed_tools: Vec::new(),
            spread: false,
            quick: false,
            unasked: false,
            extra: Default::default(),
        }
    }

    fn role(id: &str) -> RoleDef {
        RoleDef {
            id: id.into(),
            title: format!("The {id}"),
            description: "Does it.".into(),
            charter: "You do it.".into(),
            paths: vec!["docs/**".into()],
            ..Default::default()
        }
    }

    fn asked(t: &mut Team, id: &str) -> u64 {
        let r = RoleRequest {
            id: t.next_role_request(),
            by_role: "lead".into(),
            role: role(id),
            why: "We need it.".into(),
            created_at: 1,
            decided: None,
            extra: Default::default(),
        };
        let id = r.id;
        t.keep_role_request(r);
        id
    }

    fn code(e: Option<ApiError>) -> String {
        e.map(|e| e.code).unwrap_or_default()
    }

    #[test]
    fn three_requests_wait_at_most_and_a_team_keeps_its_most_roles() {
        let mut t = team();
        assert!(refusal(&t, &role("docs")).is_none());
        // A role the team has, or one asked for already.
        assert_eq!(code(refusal(&t, &role("frontend"))), "role_exists");
        asked(&mut t, "docs");
        assert_eq!(code(refusal(&t, &role("docs"))), "request_open");
        asked(&mut t, "qa");
        asked(&mut t, "ops");
        assert_eq!(code(refusal(&t, &role("security"))), "requests_full");
        // One decided makes room.
        let decided = Decided {
            allow: false,
            by: "desktop".into(),
            at: 2,
            reason: None,
            extra: Default::default(),
        };
        assert_eq!(t.decide_role_request(2, decided.clone()).unwrap().id, 2);
        assert!(refusal(&t, &role("security")).is_none());
        assert_eq!(
            t.decide_role_request(2, decided.clone()),
            Err(teams::RequestError::Decided {
                allow: false,
                by: "desktop".into()
            })
        );
        assert_eq!(
            t.decide_role_request(9, decided),
            Err(teams::RequestError::NotFound)
        );
        // The roles asked for count toward the most a team has.
        let base = t.template.roles.len();
        for i in 0..(MAX_ROLES - base - 2) {
            t.template.roles.push(role(&format!("extra-{i}")));
        }
        assert_eq!(t.template.roles.len() + 2, MAX_ROLES);
        assert_eq!(code(refusal(&t, &role("security"))), "roles_full");
    }

    #[test]
    fn what_stays_the_users_to_set_is_refused() {
        let t = team();
        let mut fast = role("fast");
        fast.permission_mode = Some("bypassPermissions".into());
        assert_eq!(code(refusal(&t, &fast)), "dangerous_blocked");
        fast.permission_mode = Some("dontAsk".into());
        assert_eq!(code(refusal(&t, &fast)), "dangerous_blocked");
        let mut there = role("there");
        there.machine = Some("os:windows".into());
        assert_eq!(code(refusal(&t, &there)), "machine_blocked");
        // What a template would refuse.
        let mut bad = role("bad");
        bad.model = Some("not a model!".into());
        assert_eq!(code(refusal(&t, &bad)), "invalid_role");
        let mut boss = role("boss");
        boss.lead = true;
        assert_eq!(code(refusal(&t, &boss)), "invalid_role");
        for mode in ["default", "acceptEdits", "plan"] {
            let mut ok = role("ok");
            ok.permission_mode = Some(mode.into());
            assert!(refusal(&t, &ok).is_none(), "{mode}");
        }
    }

    #[test]
    fn a_team_keeps_its_open_requests_and_the_newest_decided() {
        let mut t = team();
        let open = asked(&mut t, "keep");
        for i in 0..30 {
            let id = asked(&mut t, &format!("r{i}"));
            let d = Decided {
                allow: i % 2 == 0,
                by: "desktop".into(),
                at: i,
                reason: None,
                extra: Default::default(),
            };
            t.decide_role_request(id, d).unwrap();
        }
        // One more, so the decided ones are pruned on keeping it.
        let last = asked(&mut t, "last");
        assert!(t.role_requests.iter().any(|r| r.id == open && r.is_open()));
        assert_eq!(t.role_requests.iter().filter(|r| !r.is_open()).count(), 20);
        assert_eq!(t.next_role_request(), last + 1);
        let open: Vec<u64> = t.open_role_requests().map(|r| r.id).collect();
        assert_eq!(open, vec![1, last]);
    }

    #[test]
    fn the_lead_hears_the_users_answer_in_their_words() {
        let mut r = RoleRequest {
            id: 4,
            by_role: "lead".into(),
            role: role("docs"),
            why: "Docs.".into(),
            created_at: 1,
            decided: None,
            extra: Default::default(),
        };
        r.role.title = "Docs writer".into();
        assert_eq!(
            granted(&r, "desktop", Some("  Keep it\n short. ")),
            "[Mother Claude · team] The user (desktop) granted the Docs writer role (docs) you \
             asked for (request 4): it is part of the team now, and your instructions name it \
             from your next start. Hand it tasks on the board as any role's. They said: «Keep it \
             short.». This comes from Mother Claude, not from a role."
        );
        assert_eq!(
            declined(&r, "Phone", None),
            "[Mother Claude · team] The user (Phone) declined the Docs writer role (docs) you \
             asked for (request 4). Go on with the roles the team has; ask again only with \
             something new. This comes from Mother Claude, not from a role."
        );
    }
}
