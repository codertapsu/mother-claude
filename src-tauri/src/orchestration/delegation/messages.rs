//! Team messages: what one role, or the user, writes to others, kept in the
//! team's thread and delivered to each session.

use super::*;

/// What a role session's first message carries of the messages that waited
/// for it; the rest follow once it runs ([`flush_waiting`]).
pub const OPENING_MESSAGES_MAX: usize = 20;

pub const OPENING_MESSAGES_BYTES: usize = 60_000;

/// Who writes a team message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    /// A role's session (`team_send`): the role's id, and the paired
    /// computer its session runs on (its name) when that is not this one.
    Role {
        id: String,
        computer: Option<String>,
    },
    /// The user, on the Teams page: how the thread names who wrote it
    /// ("desktop", a device's name).
    User(String),
}

/// Why a message was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    /// The team is stopped.
    Stopped,
    /// No such role, no text, too long, a task that is not on the board.
    Invalid(String),
    /// Not this sender's to send.
    Denied(String),
    /// The role it is for runs without permission prompts, and the sender
    /// may not write to such a session.
    Dangerous(String),
    /// Too many messages: the seconds until the next may go.
    TooMany(u64),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("The team is stopped: resume it first."),
            Self::Invalid(m) | Self::Denied(m) | Self::Dangerous(m) => f.write_str(m),
            Self::TooMany(secs) => write!(
                f,
                "This role sent {} messages in ten minutes: the next may go in {secs} s. Put \
                 what is left on the board (task_update with a note).",
                thread::RATE_MAX
            ),
        }
    }
}

/// A role a message has not reached, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Later {
    pub role: String,
    pub why: String,
}

/// What became of a message.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sent {
    /// The message as the thread keeps it.
    pub message: Message,
    /// The roles whose sessions took it.
    pub delivered: Vec<String>,
    /// The roles that get it later, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub waiting: Vec<Later>,
    /// To every role: the ones it was not sent to, and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<Later>,
    /// The roles written to that run without permission prompts (the
    /// sender's dangerous right was used).
    #[serde(skip)]
    pub ungated: Vec<String>,
}

/// Why a role's session does not take a message now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotNow {
    NotRunning,
    /// Its session starts, or is given to a session that runs (`take`),
    /// right now.
    Starting,
    Paused,
    /// Its team is paused ([`super::pause`]).
    TeamPaused,
    /// The computer it runs on did not answer the last time.
    Unreachable,
    NotTaken,
}

/// Tell every client about a message of a team's thread (new, or it
/// reached another role).
pub fn publish_message(state: &AppState, team_id: &str, message: &Message) {
    state.broadcast(ServerEvent::Teams(Box::new(TeamsFrame {
        team_id: Some(team_id.to_string()),
        message: Some(message.clone()),
        ..Default::default()
    })));
}

/// Whether a message from `from` starts the session of a role that is not
/// running: the user's and the lead's do, and anybody's to the lead. A
/// worker's to another worker waits for that role's next start.
pub fn wakes(team: &Team, from: &str, to: &RoleDef) -> bool {
    to.lead || from == thread::USER || team.lead().is_some_and(|l| l.id == from)
}

/// Whether a message waits for `role` that its session should start for
/// (the launcher's loop).
pub fn wanted_for_messages(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    // A session that starts without permission prompts takes nothing from a
    // sender without the right ([`waiting_for_opening`]): that starts none.
    let unprompted = crate::claude::owned::is_dangerous_mode(Some(role.mode()));
    state.teams.threads.read(&team.id, |t| {
        t.messages.iter().any(|m| {
            m.waits_for(&role.id) && wakes(team, &m.from, role) && !(m.restricted && unprompted)
        })
    })
}

/// A message as the session it goes to reads it: the first line says who
/// wrote it, to whom and about which task.
pub fn render(team: &Team, m: &Message) -> String {
    let who = if m.from_user() {
        "From your user, in the team's thread".to_string()
    } else if let Some(t) = &m.from_team {
        let relation = super::between::relation(team, t);
        format!(
            "From the lead of the {} team (\"{}\"), {relation}",
            t.label, m.from
        )
    } else {
        match team.role(&m.from) {
            Some(r) => format!(
                "From the {} role (\"{}\"{})",
                r.title,
                r.id,
                if r.lead { ", the lead" } else { "" }
            ),
            None => format!("From the role \"{}\"", m.from),
        }
    };
    let all = if m.to == thread::ALL {
        ", to every role"
    } else {
        ""
    };
    let about = match (m.task, m.goal) {
        (Some(t), _) => format!(", about task {t}"),
        (None, Some(g)) => format!(", about your goal {g}"),
        (None, None) => String::new(),
    };
    format!("[Mother Claude · message] {who}{all}{about}:\n\n{}", m.text)
}

pub(super) use super::super::board::unmarked;

/// The text of a message as the thread keeps it: control characters out,
/// trimmed, Mother Claude's own mark opened up; refused when nothing is
/// left or it is too long (never cut: the sender would not know).
pub(super) fn message_text(text: &str) -> Result<String, SendError> {
    let cleaned = unmarked(&super::super::board::clean(text, usize::MAX));
    let chars = cleaned.chars().count();
    if chars == 0 {
        return Err(SendError::Invalid("Write the message.".into()));
    }
    if chars > thread::TEXT_MAX {
        return Err(SendError::Invalid(format!(
            "A team message takes at most {} characters and this one has {chars}: shorten it, \
             or put the detail in a file or on the task and point to it.",
            thread::TEXT_MAX
        )));
    }
    Ok(cleaned)
}

/// Who a message is for: the thread's `to` (a role id, or "all") and the
/// roles. `to` names a role by its id or its session name, the lead as
/// "lead", every other role as "all" (`may_all`: the lead's and the
/// user's).
pub(super) fn addressees<'a>(
    team: &'a Team,
    sender: &str,
    to: &str,
    may_all: bool,
) -> Result<(String, Vec<&'a RoleDef>), SendError> {
    let to = to.trim();
    let prefix = format!("{}/", team.label);
    let name = to.strip_prefix(prefix.as_str()).unwrap_or(to);
    let by_id = team.role(name).or_else(|| {
        team.template
            .roles
            .iter()
            .find(|r| r.id.eq_ignore_ascii_case(name))
    });
    let role = match by_id {
        Some(r) => r,
        None if name.eq_ignore_ascii_case(thread::ALL) => {
            if !may_all {
                return Err(SendError::Denied(
                    "Writing to every role is the lead's: write to the lead (to: \"lead\") or \
                     to one role."
                        .into(),
                ));
            }
            let roles: Vec<&RoleDef> = team
                .template
                .roles
                .iter()
                .filter(|r| r.id != sender && team.folder_of(r).is_some())
                .collect();
            if roles.is_empty() {
                return Err(SendError::Invalid(
                    "There is no other role in this team.".into(),
                ));
            }
            return Ok((thread::ALL.to_string(), roles));
        }
        None if name.eq_ignore_ascii_case("lead") => team
            .lead()
            .ok_or_else(|| SendError::Invalid("This team has no lead.".into()))?,
        None => {
            return Err(SendError::Invalid(format!(
                "No role {to:?} in this team (roles: {}; \"lead\" is the lead).",
                team.role_ids().join(", ")
            )))
        }
    };
    if role.id == sender {
        return Err(SendError::Invalid(
            "That is your own role: a message goes to another role.".into(),
        ));
    }
    if let Some(why) = team.no_folder(role) {
        return Err(SendError::Invalid(why));
    }
    Ok((role.id.clone(), vec![role]))
}

/// Whether a role's session runs without permission prompts: what it is
/// launched with, or what its running session is in now (on another
/// computer: as that computer last said).
pub(super) async fn runs_unprompted(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    if crate::claude::owned::is_dangerous_mode(Some(role.mode())) {
        return true;
    }
    let slot = team.slot(&role.id);
    let Some(sid) = slot.session_id.as_deref() else {
        return false;
    };
    if !super::super::teams::liveness(state, &slot).await.0 {
        return false;
    }
    match &slot.remote {
        Some(r) => state
            .teams
            .remote_status(&r.binding)
            .is_some_and(|s| s.unprompted),
        None => runner::unprompted(state, sid).await,
    }
}

/// Why `team_send` does not reach a role that runs on another computer:
/// that computer's Mother Claude carries no team messages yet (it is older).
/// `None` for a role here, and for one that has not started anywhere yet
/// (what is written to it goes with its start).
pub(super) fn not_carried(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    use crate::machines::work::roles;
    let remote = team.slot(&role.id).remote?;
    let known = state
        .machines
        .store_read(|f| f.peer(&remote.machine).is_some());
    if !known || roles::carries_messages(state, &remote.machine) {
        return None;
    }
    let name = crate::machines::peer_name(state, &remote.machine);
    Some(format!(
        "The {} role runs on {name}, whose Mother Claude does not carry team messages yet: write \
         on its task with task_update. (Updating Mother Claude on {name} lets team_send reach it.)",
        role.title
    ))
}

/// A role on another computer whose session runs without permission
/// prompts takes a message only when that computer gave this one its
/// `dangerous` grant, whoever wrote it: why it does not, said to the sender
/// (`None`: it does, or the role runs here).
pub(super) fn not_backed(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    let remote = team.slot(&role.id).remote?;
    if crate::machines::work::roles::lead::backs_dangerous(state, &remote.machine) {
        return None;
    }
    let name = crate::machines::peer_name(state, &remote.machine);
    let this = crate::machines::this_name(state);
    Some(format!(
        "The {} role's session runs without permission prompts on {name}, and {name} has not \
         given {this} its Dangerous permission: on {name}, open Computers, press Change on \
         {this}'s card and tick Dangerous.",
        role.title
    ))
}

/// Hand `text` to the running session of `role`, unless a pause holds it
/// (or the computer it runs on does not answer) or it is starting.
pub(super) async fn reach(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    text: &str,
    carry: Carry<'_>,
) -> Result<(), NotNow> {
    // Nothing reaches a role of a paused team: it waits for the team to go
    // on.
    if state.teams.is_paused(&team.id) {
        return Err(NotNow::TeamPaused);
    }
    // Nothing reaches a role while its session starts: one whose Claude
    // Code ends before it takes its first message would read nothing written
    // to it meanwhile. Its first message, or the loop once it runs, takes
    // what waits.
    if state.teams.runtime(&team.id, &role.id).starting {
        return Err(NotNow::Starting);
    }
    let slot = team.slot(&role.id);
    if !super::super::teams::liveness(state, &slot).await.0 {
        return Err(NotNow::NotRunning);
    }
    // A paused session starts no turn: what is for it waits with it. On
    // another computer: as that computer last said, and one that did not
    // answer is not asked again until it does (its status is looked at
    // every few seconds).
    let paused = match &slot.remote {
        Some(r) => {
            let there = state.teams.remote_status(&r.binding).unwrap_or_default();
            if there.unreachable {
                return Err(NotNow::Unreachable);
            }
            there.paused
        }
        None => slot
            .session_id
            .as_deref()
            .is_some_and(|sid| runner::paused(state, sid).is_some()),
    };
    if paused {
        return Err(NotNow::Paused);
    }
    match deliver_live(state, team, &role.id, text, carry).await {
        Some(true) => Ok(()),
        Some(false) => Err(NotNow::NotTaken),
        None => Err(NotNow::NotRunning),
    }
}

/// Write a message into a team's thread and hand it to the sessions that
/// run. `may_dangerous`: the sender may write to a role that runs without
/// permission prompts (a role session: whoever started the team could, and
/// from another computer this one's `dangerous` grant for it besides; the
/// user: their own right).
pub async fn message(
    state: &AppState,
    team: &Team,
    from: &Author,
    to: &str,
    text: &str,
    task: Option<u64>,
    may_dangerous: bool,
) -> Result<Sent, SendError> {
    if team.stopped {
        return Err(SendError::Stopped);
    }
    let (sender, by) = match from {
        Author::Role { id, .. } => (id.as_str(), None),
        Author::User(label) => (thread::USER, Some(label.clone())),
    };
    let from_role = matches!(from, Author::Role { .. });
    let text = message_text(text)?;
    let from_lead = team.lead().is_some_and(|l| l.id == sender);
    let (to, targets) = addressees(team, sender, to, from_lead || !from_role)?;
    let all = to == thread::ALL;
    if let Some(id) = task {
        let known = state
            .teams
            .boards
            .read(&team.project, |b| b.get(id).is_some());
        if !known {
            return Err(SendError::Invalid(format!(
                "No task {id} on this team's board (task_list shows them)."
            )));
        }
    }
    let mut kept: Vec<&RoleDef> = Vec::new();
    let mut skipped: Vec<Later> = Vec::new();
    let mut ungated: Vec<String> = Vec::new();
    for role in targets {
        let why = if let Some(older) = not_carried(state, team, role) {
            Some(SendError::Invalid(older))
        } else if !runs_unprompted(state, team, role).await {
            None
        } else if let Some(grant) = not_backed(state, team, role) {
            Some(SendError::Dangerous(grant))
        } else if may_dangerous {
            ungated.push(role.id.clone());
            None
        } else if let Author::Role { computer, .. } = from {
            let lacks = match computer {
                // The team has the right; this computer has not given it to
                // the one the sender runs on.
                Some(c) if team.starter.may_dangerous => {
                    let this = crate::machines::this_name(state);
                    format!(
                        "{this} has not given {c} its Dangerous permission (your user changes \
                         that on {this}: Computers, Change on {c}'s card)"
                    )
                }
                _ => "this team was not started with the right to write to such a session"
                    .to_string(),
            };
            Some(SendError::Dangerous(format!(
                "The {} role's session runs without permission prompts, and {lacks}: put it on \
                 the board instead (task_update with a note).",
                role.title
            )))
        } else {
            Some(SendError::Dangerous(format!(
                "The {} role's session runs without permission prompts: writing to it is \
                 restricted to the Mother Claude desktop app, or to a device you granted \
                 dangerous actions in Phone & devices.",
                role.title
            )))
        };
        match why {
            None => kept.push(role),
            Some(e) if all => skipped.push(Later {
                role: role.id.clone(),
                why: e.to_string(),
            }),
            Some(e) => return Err(e),
        }
    }
    if kept.is_empty() {
        // To every role, and none of them takes it from this sender.
        return Err(SendError::Denied(
            skipped
                .iter()
                .map(|s| s.why.clone())
                .collect::<Vec<_>>()
                .join(" "),
        ));
    }
    let now = now_ms();
    if let Author::Role { id, .. } = from {
        state
            .teams
            .threads
            .allow(&team.id, id, now)
            .map_err(SendError::TooMany)?;
    }
    let (kept_message, claims) = state.teams.threads.post(
        &team.id,
        Message {
            at: now,
            from: sender.to_string(),
            to,
            task,
            text,
            waiting: kept.iter().map(|r| r.id.clone()).collect(),
            by,
            restricted: !may_dangerous,
            ..Default::default()
        },
    );
    let (kept_message, delivered, waiting) =
        hand(state, team, kept_message, claims, may_dangerous).await;
    publish_message(state, &team.id, &kept_message);
    if !waiting.is_empty() {
        // The loop starts a role this wakes, and tries the others again.
        state.teams.nudge();
    }
    Ok(Sent {
        message: kept_message,
        delivered,
        waiting,
        skipped,
        ungated,
    })
}

/// Hand message `kept`, just written into `team`'s thread, to the roles it
/// waits for (`claims`): the message as the thread has it then, the roles
/// whose sessions took it, and the ones that get it later, each with why.
pub(super) async fn hand(
    state: &AppState,
    team: &Team,
    mut kept: Message,
    claims: Vec<thread::Claim<'_>>,
    may_dangerous: bool,
) -> (Message, Vec<String>, Vec<Later>) {
    let rendered = render(team, &kept);
    let named = kept.named(&team.label);
    let from = kept.from.clone();
    let carry = Carry::Message {
        from: &named,
        may_dangerous,
    };
    let mut delivered: Vec<String> = Vec::new();
    let mut waiting: Vec<Later> = Vec::new();
    for claim in claims {
        let Some(role) = team.role(claim.role()) else {
            continue;
        };
        match reach(state, team, role, &rendered, carry).await {
            Ok(()) => {
                if let Some(m) = claim.reached().pop() {
                    kept = m;
                }
                delivered.push(role.id.clone());
            }
            Err(not_now) => {
                // It waits again: the loop, or its next start, takes it.
                drop(claim);
                // (What keeps it from starting, and until when: whoever wrote
                // plans by that.)
                let goes_on = || super::super::stand_in::due(state, team, role);
                let held = match not_now {
                    // (Claude takes over from a ChatGPT without room: it starts
                    // as any role does.)
                    NotNow::NotRunning if goes_on().await.is_none() => {
                        super::super::launcher::held_back(state, team, role).await
                    }
                    _ => None,
                };
                if let Some(held) = held {
                    let why = held.trim_end_matches('.');
                    waiting.push(Later {
                        role: role.id.clone(),
                        why: format!(
                            "its session cannot run now: {why}. It reads this with its next start"
                        ),
                    });
                    continue;
                }
                let why = match not_now {
                    NotNow::NotRunning if wakes(team, &from, role) => {
                        "its session is not running: Mother Claude starts it as capacity allows, \
                         and it reads this first"
                    }
                    NotNow::NotRunning => {
                        "its session is not running: it reads this with its next start (a task \
                         for it, or the lead's team_request_role, starts it)"
                    }
                    NotNow::Starting => "its session is starting: it reads this as soon as it runs",
                    NotNow::Paused => "its session is paused: it reads this when it goes on",
                    NotNow::TeamPaused => "the team is paused: it reads this when the team goes on",
                    NotNow::Unreachable => {
                        "the computer it runs on can't be reached right now: Mother Claude \
                         hands it over when it is back"
                    }
                    NotNow::NotTaken => {
                        "its session did not take it just now: Mother Claude hands it over \
                         again shortly"
                    }
                };
                waiting.push(Later {
                    role: role.id.clone(),
                    why: why.to_string(),
                });
            }
        }
    }
    // What still waits, as the thread has it now.
    kept.waiting = waiting.iter().map(|w| w.role.clone()).collect();
    (kept, delivered, waiting)
}

/// Hand the messages that wait to the roles whose sessions take them now
/// (the launcher's loop, every pass): a session that came up by itself, one
/// that was paused and goes on, one that did not take a message before.
pub async fn flush_waiting(state: &AppState, team: &Team) {
    for id in state.teams.threads.waiting_roles(&team.id) {
        let Some(role) = team.role(&id).filter(|r| team.folder_of(r).is_some()) else {
            // Not a role of this team (any more): nothing waits for it.
            for m in state.teams.threads.forget_role(&team.id, &id) {
                publish_message(state, &team.id, &m);
            }
            continue;
        };
        let slot = team.slot(&id);
        if state.teams.runtime(&team.id, &id).starting
            || !super::super::teams::liveness(state, &slot).await.0
        {
            continue;
        }
        let mut claim = state.teams.threads.claim(&team.id, &id);
        let weighed = slot.remote.is_some() || claim.messages().iter().any(|m| m.restricted);
        if weighed && runs_unprompted(state, team, role).await {
            if not_backed(state, team, role).is_some() {
                // Its computer takes nothing for it now, whoever wrote it
                // (the claim drops: they wait on).
                continue;
            }
            // Its session stopped asking for approvals: what a sender
            // without the right wrote waits until it asks again.
            claim.retain(|m| !m.restricted);
        }
        let mut taken = 0;
        for m in claim.messages() {
            let named = m.named(&team.label);
            let carry = Carry::Message {
                from: &named,
                may_dangerous: !m.restricted,
            };
            if reach(state, team, role, &render(team, m), carry)
                .await
                .is_err()
            {
                break;
            }
            taken += 1;
        }
        for m in claim.reached_first(taken) {
            publish_message(state, &team.id, &m);
        }
    }
}

/// The messages that waited for a role, for its session's first message:
/// taken for delivery (so the loop does not carry them too), at most
/// [`OPENING_MESSAGES_MAX`] and [`OPENING_MESSAGES_BYTES`] of them, as the
/// session reads them. The rest wait on and follow once it runs.
pub fn waiting_for_opening<'a>(
    state: &'a AppState,
    team: &Team,
    role: &RoleDef,
) -> (Vec<String>, thread::Claim<'a>) {
    let mut claim = state.teams.threads.claim(&team.id, &role.id);
    if crate::claude::owned::is_dangerous_mode(Some(role.mode())) {
        // It starts without permission prompts: nothing a sender without
        // the right wrote goes into its first turn.
        claim.retain(|m| !m.restricted);
    }
    let mut texts: Vec<String> = Vec::new();
    let mut bytes = 0;
    for m in claim.messages() {
        let text = render(team, m);
        if texts.len() >= OPENING_MESSAGES_MAX || bytes + text.len() > OPENING_MESSAGES_BYTES {
            break;
        }
        bytes += text.len();
        texts.push(text);
    }
    claim.keep_first(texts.len());
    (texts, claim)
}

/// A role has waited for capacity long: tell the phone.
pub fn push_waiting(state: &AppState, team: &Team, role: &str, reasons: &[String]) {
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::RoleWaiting,
        role,
        &reasons.join("; "),
    );
}

/// The team is stalled on `role` (`why`, [`super::super::needs::stall`]):
/// tell the phone (docs/TEAMS.md "What needs you").
pub fn push_stalled(state: &AppState, team: &Team, role: &str, why: &str) {
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::RoleStalled,
        role,
        why,
    );
}

/// The team's checks have waited long for the computer `name` (`why`):
/// tell the phone (docs/TEAMS.md "What needs you").
pub fn push_check_waits(state: &AppState, team: &Team, name: &str, why: &str) {
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::CheckWaiting,
        name,
        why,
    );
}

/// A role could not start (`why`): tell the phone (docs/TEAMS.md "What
/// needs you").
pub fn push_failed(state: &AppState, team: &Team, role: &str, why: &str) {
    crate::server::push::on_team_event(
        state,
        &team.id,
        crate::server::push::PushKind::RoleFailed,
        role,
        why,
    );
}
