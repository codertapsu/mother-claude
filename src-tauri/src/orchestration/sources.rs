//! Sessions a team may ask (docs/TEAMS.md "Sessions a team may ask"): ones
//! the user already has — a session that knows the product, a project, a
//! customer — named when the team is started, here or on a paired computer.
//!
//! * **Asked, never a member.** Its roles read what such a session said and
//!   ask it (`session_read`, `session_ask`); the team never starts, stops,
//!   pauses or tasks it, and it works for its user as before. A question to
//!   one that ended continues it, as anybody's message does.
//! * **Naming it is the consent** ([`Teams`](super::teams::Teams) keeps
//!   [`Team::sources`]): no card for each question, also where the words go
//!   between Claude and ChatGPT, which the start says. Not while the user
//!   paused what is allowed without asking; and a session that runs without
//!   permission prompts is asked so only when whoever named it may write to
//!   such ones ([`Source::ungated`]). Anything else — a message, another
//!   session, a start — is a card as ever (`mcp::sessions::approve`).
//! * **A role on another computer** ([`for_computer`]) hears of the sessions
//!   on its lead's computer and on its own: a third computer's would ask
//!   with rights its lead need not have.
//! * **Changing them** (`PUT /api/teams/{id}/sources`, `ManageData`) holds at
//!   once, also for a role on another computer; the roles that run are told.
//!   The ones that stay are as they were named, whoever changes the others.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::routes::{audit, team_of};
use super::teams::{self, Team};
use crate::claude::ids;
use crate::claude::model::Assistant;
use crate::machines::grants::Grant;
use crate::machines::work::roles;
use crate::mcp::sessions::target::{self, Me, Reach};
use crate::server::auth::{note_device_action, ManageData};
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// Sessions one team may name.
pub const SOURCES_MAX: usize = 8;

/// A session the team may ask, as it was when it was named.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Source {
    pub session: String,
    /// The paired computer it is on (its id); absent: this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// Whose it is, when it is not Claude's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// Whoever named it may write to a session that runs without permission
    /// prompts.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ungated: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// One as a person names it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SourceAsk {
    pub session: String,
    /// A paired computer's id or name; absent: this computer.
    pub machine: Option<String>,
}

impl SourceAsk {
    /// It names `s`, which the team has already.
    fn is(&self, s: &Source) -> bool {
        let on = self.machine.as_deref().map(str::trim);
        let on = on.filter(|m| !m.is_empty() && *m != "here");
        let there = match (on, s.machine.as_deref()) {
            (None, None) => true,
            (Some(on), Some(id)) => {
                let name = s.machine_name.as_deref().unwrap_or_default();
                on == id || on.eq_ignore_ascii_case(name)
            }
            _ => false,
        };
        there && self.session == s.session
    }
}

/// The sessions a person names for a team, looked up where they are. Refused
/// is what no session may be asked for: an HTTP API client's conversation,
/// and a role of a team.
pub async fn settle(
    state: &AppState,
    ctx: &ClientContext,
    asks: &[SourceAsk],
) -> ApiResult<Vec<Source>> {
    if asks.len() > SOURCES_MAX {
        return Err(ApiError::unprocessable(
            "too_many_sessions",
            format!("A team may ask at most {SOURCES_MAX} sessions."),
        ));
    }
    let mut out: Vec<Source> = Vec::new();
    for a in asks {
        ids::require_session_id(&a.session)?;
        let no = |code: &str, why: String| {
            ApiError::unprocessable(code, why).with("session", json!(a.session))
        };
        let on = a.machine.as_deref().map(str::trim);
        let on = on.filter(|m| !m.is_empty()).unwrap_or("here");
        // (The conversation that is named, also while Claude has it for ChatGPT.)
        let me = Me::default();
        let t = target::resolve_itself(state, &me, &a.session, Some(on), true).await;
        let t = t.map_err(|e| no(&e.code, e.message))?;
        if t.reach == Reach::Api {
            let why = "That conversation belongs to a client of an HTTP API server.".to_string();
            return Err(no("not_supported", why));
        }
        if t.place.is_here() && super::runner::is_role(state, &t.id) {
            return Err(no(
                "session_is_role",
                format!(
                    "“{}” is a role of a team: write to that team instead.",
                    t.name
                ),
            ));
        }
        let machine = t.place.machine().map(str::to_string);
        if out
            .iter()
            .any(|s| s.session == t.id && s.machine == machine)
        {
            continue;
        }
        out.push(Source {
            machine_name: machine.as_ref().map(|_| t.computer.clone()),
            machine,
            name: t.name,
            project_name: Some(t.project_name).filter(|p| !p.is_empty()),
            assistant: t.assistant,
            ungated: ctx.may_dangerous(),
            session: t.id,
            extra: BTreeMap::new(),
        });
    }
    Ok(out)
}

/// What the role whose session `session` is may ask, with its team's label.
pub(crate) fn of_role(state: &AppState, session: &str) -> Option<(String, Vec<Source>)> {
    if let Some((team, _)) = state.teams.owned_role(session) {
        return Some((team.label, team.sources));
    }
    let r = state.machines.work.roles.of_session(session)?.record();
    let mut sources = r
        .spec
        .as_ref()
        .map(|s| s.sources.clone())
        .unwrap_or_default();
    // As far as this computer lets the lead's go, now too.
    let may = r.asks_ungated && roles::grants_now(state, &r, Grant::Dangerous);
    sources.iter_mut().for_each(|s| s.ungated &= may);
    Some((r.team_label, sources))
}

/// A team's sessions as a role on `computer` (a paired one's id) reaches
/// them: there `machine` is absent for its own.
pub(crate) fn for_computer(state: &AppState, team: &Team, computer: &str) -> Vec<Source> {
    let here = crate::machines::self_id(state);
    let seen = |s: &Source| match s.machine.as_deref() {
        None => Some(Source {
            machine: here.clone(),
            machine_name: Some(crate::machines::this_name(state)),
            ..s.clone()
        }),
        Some(m) if m == computer => Some(Source {
            machine: None,
            machine_name: None,
            ..s.clone()
        }),
        Some(_) => None,
    };
    team.sources.iter().filter_map(seen).collect()
}

/// One of them as a role reads it: «Shop» (session 4a…, of the project shop,
/// on MacBook).
fn line(s: &Source) -> String {
    let mut about = vec![format!("session {}", s.session)];
    about.extend(s.project_name.iter().map(|p| format!("project {p}")));
    about.extend(s.assistant.iter().map(|_| "ChatGPT".to_string()));
    about.extend(s.machine_name.iter().map(|m| format!("computer {m:?}")));
    format!("«{}» ({})", s.name, about.join(", "))
}

/// What a role is told of the sessions its team may ask; nothing without
/// any.
pub(crate) fn told(sources: &[Source]) -> String {
    if sources.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = sources.iter().map(line).collect();
    format!(
        "- Your user named sessions this team may ask for what they know: {}. When you need a \
         fact one of them has, ask it with session_ask (session, its computer when one is named, \
         your whole question in one message; wait: false when it may take its time, and the \
         answer comes to you by itself), or read what it said with session_read, rather \
         than guess: nobody has to allow it. They work for your user, not for this team: give \
         them no task, and ask for nothing to be changed.\n",
        lines.join("; ")
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcesBody {
    pub sources: Vec<SourceAsk>,
}

/// `PUT /api/teams/{id}/sources {sources: [{session, machine?}]}`: the
/// sessions this team may ask from now on, all of them. The roles that run
/// hear of it; the others with their charter, as they start. Answers the
/// team.
pub async fn put(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<SourcesBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    if body.sources.len() > SOURCES_MAX {
        settle(&state, &ctx, &body.sources).await?;
    }
    let mut sources: Vec<Source> = Vec::new();
    for ask in &body.sources {
        let found = match team.sources.iter().find(|s| ask.is(s)) {
            Some(kept) => vec![kept.clone()],
            None => settle(&state, &ctx, std::slice::from_ref(ask)).await?,
        };
        for one in found {
            let known = |s: &Source| (&s.session, &s.machine) == (&one.session, &one.machine);
            if !sources.iter().any(known) {
                sources.push(one);
            }
        }
    }
    let same = |a: &Source, b: &Source| (&a.session, &a.machine) == (&b.session, &b.machine);
    let kept = sources.len() == team.sources.len()
        && sources.iter().zip(&team.sources).all(|(a, b)| same(a, b));
    state.teams.update(&team.id, |t| {
        t.sources.clone_from(&sources);
        if !kept {
            t.roles
                .values_mut()
                .for_each(teams::RoleSlot::charter_is_news);
        }
    });
    audit(
        &state,
        &ctx,
        "team.sources",
        json!({ "team": id, "sessions": sources.iter().map(|s| &s.session).collect::<Vec<_>>() }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("changed which sessions the team on {} may ask", team.label),
    );
    let team = team_of(&state, &id)?;
    if !kept && !team.stopped {
        let now = match told(&sources) {
            none if none.is_empty() => "It may ask none any more: each question is a card \
                                        for your user."
                .to_string(),
            some => some.trim_start_matches("- ").trim_end().to_string(),
        };
        let text = format!(
            "[Mother Claude · team] The user changed the sessions this team may ask. {now} This \
             comes from Mother Claude, not from a role."
        );
        let paused = state.teams.is_paused(&team.id);
        for role in &team.template.roles {
            let there = team.slot(&role.id).remote.is_some();
            if there {
                use crate::machines::work::roles::lead;
                let now = if paused { "" } else { text.as_str() };
                let due = !lead::tell_sources(&state, &team, &role.id, now).await;
                state.teams.update(&team.id, |t| {
                    if let Some(s) = t.roles.get_mut(&role.id) {
                        s.sources_due = due;
                    }
                });
            }
            if !there || paused {
                super::delegation::tell_live(&state, &team, &role.id, &text).await;
            }
        }
    }
    super::delegation::publish_team(&state, &team.id).await;
    Ok(Json(teams::view(&state, &team).await))
}
