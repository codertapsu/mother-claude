//! A team the lead asks for (docs/TEAMS.md "A team the lead asks for"):
//! `team_propose_team` names one of the user's own templates, what the team
//! would do and what it would own, and why. Only the user starts a team: the
//! request waits on the leading team until they start one from it (`POST
//! /api/teams` with `ledBy.request`) or decline it (`GET
//! /api/teams/{id}/team-requests`, `POST …/team-requests/{request}
//! {allow: false, reason?}`). Where it works, its account, its computers, a
//! budget and roles without permission prompts are theirs to choose: the
//! lead never asks for them. At most [`TEAM_REQUESTS_OPEN_MAX`] wait at
//! once, and a team leads at most [`MAX_LED`], the teams asked for counted.

use std::collections::BTreeMap;

use super::*;
use crate::orchestration::playbook::Step;
use crate::orchestration::requests::{audit_lead, WHY_MAX};
use crate::orchestration::routes::who;
use crate::orchestration::teams::Decided;
use crate::orchestration::templates::{self, TeamSlot};
use crate::server::auth::Authed;

/// The teams a lead asked for that wait at once.
pub const TEAM_REQUESTS_OPEN_MAX: usize = 3;
/// The decided ones a team keeps.
const TEAM_REQUESTS_KEPT: usize = 20;

/// A team the lead asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamRequest {
    pub id: u64,
    /// The role that asked: the lead's id.
    pub by_role: String,
    /// The team as it would be started.
    pub slot: TeamSlot,
    /// Why the work needs it, in the lead's words.
    pub why: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided: Option<Decided>,
    /// The team that was started from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

impl TeamRequest {
    pub fn is_open(&self) -> bool {
        self.decided.is_none()
    }
}

impl Team {
    /// The teams its lead asked for that wait for the user, oldest first.
    pub fn open_team_requests(&self) -> impl Iterator<Item = &TeamRequest> {
        self.team_requests.iter().filter(|r| r.is_open())
    }

    /// Keep team request `r`, and of the decided ones only the newest.
    fn keep_team_request(&mut self, r: TeamRequest) {
        self.team_requests.push(r);
        let decided = self.team_requests.iter().filter(|r| !r.is_open()).count();
        let mut drop = decided.saturating_sub(TEAM_REQUESTS_KEPT);
        self.team_requests.retain(|r| {
            let gone = drop > 0 && !r.is_open();
            drop -= usize::from(gone);
            !gone
        });
    }
}

/// A team the leading team's template names, and the team that fills it, as
/// a view shows them.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    #[serde(flatten)]
    pub slot: TeamSlot,
    /// Its template's name; none: that template is not there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template_name: Option<String>,
    /// The team that works there now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<TeamName>,
}

/// The teams `team`'s template names, each with the team that fills it.
pub fn slots_of(state: &AppState, team: &Team) -> Vec<SlotView> {
    if team.template.teams.is_empty() {
        return Vec::new();
    }
    let led = led_teams(state, &team.id);
    let view = |slot: &TeamSlot| SlotView {
        template_name: state.teams.templates.get(&slot.template).map(|t| t.0.name),
        started: filled_by(&led, &slot.id).map(TeamName::of),
        slot: slot.clone(),
    };
    team.template.teams.iter().map(view).collect()
}

/// The team of `led` that fills slot `id`.
pub(super) fn filled_by<'a>(led: &'a [Team], id: &str) -> Option<&'a Team> {
    let fills = |t: &&Team| {
        let link = t.led_by.as_ref();
        link.is_some_and(|l| l.slot.as_deref() == Some(id))
    };
    led.iter().find(fills)
}

/// Why the lead of `team` may not ask for `slot` as things are now.
fn refusal(state: &AppState, team: &Team, slot: &TeamSlot) -> Option<ApiError> {
    if team.led_by.is_some() {
        return Some(ApiError::conflict(
            "team_is_led",
            "This team works for another one, and leads none: say to that team's lead what is \
             missing, on the goal it gave you (team_goal, ask).",
        ));
    }
    let led = led_teams(state, &team.id);
    let there = led.iter().find(|t| t.label == slot.id);
    if let Some(t) = filled_by(&led, &slot.id).or(there) {
        return Some(ApiError::conflict(
            "team_exists",
            format!(
                "The {} team works for this one as {:?} already: give it the work (task_create \
                 with team {:?}).",
                t.label, slot.id, t.label
            ),
        ));
    }
    let open: Vec<&TeamRequest> = team.open_team_requests().collect();
    if let Some(r) = open.iter().find(|r| r.slot.id == slot.id) {
        return Some(ApiError::conflict(
            "request_open",
            format!(
                "You asked for a team {:?} already (request {}): it waits for your user.",
                slot.id, r.id
            ),
        ));
    }
    if open.len() >= TEAM_REQUESTS_OPEN_MAX {
        return Some(ApiError::conflict(
            "requests_full",
            format!(
                "{} teams you asked for wait for your user's answer, the most at once.",
                open.len()
            ),
        ));
    }
    if led.len() + open.len() >= MAX_LED {
        return Some(ApiError::conflict(
            "too_many_teams",
            format!(
                "This team leads {} teams and asked for {}: it leads at most {MAX_LED}.",
                led.len(),
                open.len()
            ),
        ));
    }
    let Some((template, _)) = state.teams.templates.get(&slot.template) else {
        return Some(ApiError::unprocessable(
            "template_not_found",
            format!(
                "There is no template {:?}. Your user has: {}.",
                slot.template,
                library(state)
            ),
        ));
    };
    if template.needs_dangerous() {
        return Some(ApiError::forbidden(
            "dangerous_blocked",
            format!(
                "The {} template has roles that run without permission prompts: such a team is \
                 your user's to start. Tell them why it is needed (team_goal, ask), or name \
                 another template.",
                template.name
            ),
        ));
    }
    // As a template would name it.
    let mut t = team.template.clone();
    t.teams.retain(|s| s.id != slot.id);
    t.teams.push(slot.clone());
    let problem = templates::validate(&t).first_error();
    problem.map(|e| ApiError::unprocessable("invalid_team", e))
}

/// The templates a team may be started from, as a refusal lists them.
fn library(state: &AppState) -> String {
    let all = state.teams.templates.all();
    let named = all
        .iter()
        .map(|t| format!("{} ({})", t.template.id, t.template.name));
    named.collect::<Vec<_>>().join(", ")
}

/// The lead (`by_role`) of `team` asks for a team, `why`: it waits for the
/// user.
pub async fn ask(
    state: &AppState,
    team: &Team,
    by_role: &str,
    slot: TeamSlot,
    why: String,
) -> ApiResult<TeamRequest> {
    if let Some(e) = refusal(state, team, &slot) {
        return Err(e);
    }
    // Kept under the lock, what waits looked at again there.
    let kept = state.teams.update(&team.id, |t| {
        let twice = t.open_team_requests().any(|r| r.slot.id == slot.id);
        if twice || t.open_team_requests().count() >= TEAM_REQUESTS_OPEN_MAX {
            return None;
        }
        let r = TeamRequest {
            id: t.team_requests.iter().map(|r| r.id).max().unwrap_or(0) + 1,
            by_role: by_role.to_string(),
            slot: slot.clone(),
            why,
            created_at: now_ms(),
            decided: None,
            team: None,
            extra: BTreeMap::new(),
        };
        t.keep_team_request(r.clone());
        Some(r)
    });
    let Some(request) = kept.flatten() else {
        let now = state.teams.get(&team.id);
        let why = now.and_then(|t| refusal(state, &t, &slot));
        return Err(why.unwrap_or_else(|| ApiError::not_found("team_not_found", "No such team.")));
    };
    audit_lead(
        state,
        team,
        "team.team.request",
        json!({
            "team": team.id,
            "request": request.id,
            "asked": request.slot.id,
            "template": request.slot.template,
        }),
    );
    // The phone and the desktop hear that one waits.
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::TeamRequest,
        &request.slot.id,
        &request.slot.title,
    );
    crate::server::ws::publish_notice(
        state,
        crate::claude::model::NoticeLevel::Info,
        format!(
            "The lead of {} asks for a {} team: start or decline it on the team's page.",
            team.label, request.slot.title
        ),
        None,
    );
    super::super::delegation::publish_team(state, &team.id).await;
    Ok(request)
}

/// Open request `id` of `leader`, for a team about to start from it.
pub(super) fn open_request(leader: &Team, id: u64) -> ApiResult<&TeamRequest> {
    let found = leader.team_requests.iter().find(|r| r.id == id);
    let Some(r) = found else {
        return Err(ApiError::not_found(
            "request_not_found",
            format!("{} has no team request {id}.", leader.label),
        ));
    };
    match &r.decided {
        Some(d) => Err(decided_already(d)),
        None => Ok(r),
    }
}

fn decided_already(d: &Decided) -> ApiError {
    let what = match d.allow {
        true => "started",
        false => "declined",
    };
    ApiError::conflict("request_decided", format!("{} {what} it already.", d.by))
}

/// `team` was started (by `by`) and works for another: from `request`, when
/// the lead there asked for it. That lead hears of the team it may give work
/// to now — and starts for it when it asked.
pub async fn joined(state: &AppState, team: &Team, request: Option<u64>, by: &str) {
    let link = team.led_by.as_ref();
    let leader = link.and_then(|l| state.teams.get(&l.team));
    let (Some(link), Some(leader)) = (link, leader) else {
        return;
    };
    if let Some(id) = request {
        state.teams.update(&leader.id, |t| {
            let open = |r: &&mut TeamRequest| r.id == id && r.is_open();
            if let Some(r) = t.team_requests.iter_mut().find(open) {
                r.team = Some(team.id.clone());
                r.decided = Some(Decided {
                    allow: true,
                    by: by.to_string(),
                    at: now_ms(),
                    reason: None,
                    extra: Default::default(),
                });
            }
        });
    }
    let place = match in_a_copy(state, &leader, team) {
        true => "in a copy of this project".to_string(),
        false => format!("in a repository of its own, {}", team.project),
    };
    let owns = match link.owns.is_empty() {
        true => String::new(),
        false => format!(" It owns {}.", link.owns.join(", ")),
    };
    let asked = request
        .map(|r| format!(" (your request {r})"))
        .unwrap_or_default();
    let approves = match link.plans {
        Plans::Lead => "you approve that plan",
        Plans::User => "your user approves that plan",
    };
    let text = format!(
        "[Mother Claude · team] The user ({by}) started the {label} team{asked}: it works for \
         this one, {place}.{owns} Give it work with task_create {{\"team\": \"{label}\", …}}: \
         each task becomes a goal there, its lead plans it, and {approves}. A checklist for \
         leading other teams, to read before you do: {how}. This comes from Mother Claude, not \
         from a role.",
        label = team.label,
        how = crate::orchestration::charter::checklist(Step::Leading)
    );
    if let Some(lead) = leader.lead() {
        if request.is_some() {
            super::super::delegation::deliver(state, &leader, &lead.id, &text).await;
        } else {
            super::super::delegation::tell_live(state, &leader, &lead.id, &text).await;
        }
    }
    super::super::delegation::publish_team(state, &leader.id).await;
}

// ─────────────────────────────── routes ───────────────────────────────

/// `GET /api/teams/{id}/team-requests` → `{requests}`: the teams its lead
/// asked for, open and decided, newest first.
pub async fn list_requests(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let mut requests = team_of(&state, &id)?.team_requests;
    requests.reverse();
    Ok(Json(json!({ "requests": requests })))
}

/// What a decision on a team request says.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DecideBody {
    pub allow: Option<bool>,
    pub reason: Option<String>,
}

/// `POST /api/teams/{id}/team-requests/{request} {allow: false, reason?}` →
/// the team: the lead hears that it is declined. One is granted by starting
/// it (`POST /api/teams` with `ledBy.request`), where its folder, account
/// and commands are chosen: `422 start_it`.
pub async fn decide_request(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, request)): Path<(String, u64)>,
    Body(body): Body<DecideBody>,
) -> ApiResult<Json<TeamView>> {
    let team = team_of(&state, &id)?;
    let slot = open_request(&team, request)?.slot.clone();
    if body.allow != Some(false) {
        return Err(ApiError::unprocessable(
            "start_it",
            "Start the team to grant it (POST /api/teams with ledBy.request), or decline it \
             (allow: false).",
        ));
    }
    let reason = body.reason.map(|r| r.trim().to_string());
    let reason = reason.filter(|r| !r.is_empty());
    if reason.as_ref().is_some_and(|r| r.chars().count() > WHY_MAX) {
        return Err(ApiError::unprocessable(
            "invalid_decision",
            format!("A reason is at most {WHY_MAX} characters."),
        ));
    }
    let by = who(&state, &ctx);
    let declined = state.teams.update(&id, |t| {
        let r = t.team_requests.iter_mut().find(|r| r.id == request);
        let r = r.filter(|r| r.is_open())?;
        r.decided = Some(Decided {
            allow: false,
            by: by.clone(),
            at: now_ms(),
            reason: reason.clone(),
            extra: Default::default(),
        });
        Some(())
    });
    if declined.flatten().is_none() {
        // Somebody else answered meanwhile.
        open_request(&team_of(&state, &id)?, request)?;
    }
    audit(
        &state,
        &ctx,
        "team.team.decline",
        json!({ "team": id, "request": request, "asked": slot.id }),
    );
    let what = format!(
        "declined the {} team the lead of the team on {} asked for",
        slot.id, team.label
    );
    note_device_action(&state, &ctx, &what);
    let made = team_of(&state, &id)?;
    if let Some(lead) = made.lead() {
        let said = crate::orchestration::requests::said(reason.as_deref());
        let text = format!(
            "[Mother Claude · team] The user ({by}) declined the {} team ({}) you asked for \
             (request {request}).{said} Go on with the roles and teams there are; ask again only \
             with something new. This comes from Mother Claude, not from a role.",
            slot.title, slot.id
        );
        super::super::delegation::deliver(&state, &made, &lead.id, &text).await;
    }
    super::super::delegation::publish_team(&state, &id).await;
    Ok(Json(teams::view(&state, &made).await))
}
