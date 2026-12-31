//! Claude stands in for a role ChatGPT runs while ChatGPT's plan is used up
//! (docs/TEAMS.md "When ChatGPT's plan is used up").
//!
//! * **When** ([`due`]): the role has something to do, the plan is used up
//!   wherever ChatGPT could run it, the desktop wants Claude to go on
//!   (`chatgpt::fallback`), and the role does not say that it waits
//!   (`RoleDef::awaits_chatgpt`).
//! * **How** ([`begin`]): the team is changed as an edit of the user's would:
//!   the role is Claude's, with the model, the effort and the mode of that
//!   setting (a mode without prompts only where whoever started the team may
//!   choose one, and on another computer only as that one allows it). Its place
//!   stays: the computer, the folder, the task it had in hand. Its next session
//!   is one of Claude's, which takes over from the last one as any new session
//!   of a role does (`launcher::launch`), and hears what ChatGPT said of the task
//!   last and what somebody told it that it never answered ([`Leaves`]).
//! * **Until** ChatGPT has room again ([`end`]), by its own word and not by what
//!   nobody has heard of it: between two tasks the role is ChatGPT's as it was
//!   set up, in the conversation it had — unless the user has Claude keep it
//!   (`roster::keep_claude`), or gave it to somebody themselves. In the middle of
//!   one, too, once a limit of Claude's own plan holds its session.
//! * **The team is still the one the user set up** ([`Team::as_set_up`]): that is
//!   what is edited, kept as its earlier settings and gone back to
//!   ([`Team::keep_stand_ins`]).
//!
//! Nothing here starts a session: the loop does, as for every role.

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::board::{self, BoardError};
use super::teams::{RoleOverride, RoleSlot, Team};
use super::templates::RoleDef;
use super::{launcher, runner};
use crate::chatgpt::elsewhere::{self, Room};
use crate::chatgpt::fallback::{self, Leaves, Part};
use crate::claude::model::{Assistant, NoticeLevel};
use crate::claude::registry::now_ms;
use crate::claude::{schedule, usage_guard};
use crate::machines::work::roles::lead;
use crate::mcp::sessions::target::Place;
use crate::server::devices::audit::AuditEntry;
use crate::server::ws;
use crate::state::AppState;

/// What a role goes back to once ChatGPT has room again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StandIn {
    pub since: i64,
    /// When ChatGPT's plan opens again, as it was known then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// The role as it is set up for ChatGPT.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    /// What the user had chosen for it in this team.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<RoleOverride>,
    /// Its conversation with ChatGPT: that goes on then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theirs: Option<Theirs>,
    /// The paired computer whose ChatGPT will run it, while the role has not
    /// begun anywhere yet: Claude has it there, too (`launcher::place`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// What the first session of Claude's is told of what was before it.
    #[serde(skip_serializing_if = "Told::is_empty")]
    pub told: Told,
    /// What was written to ChatGPT, and never answered, by somebody who may not
    /// write to a session without permission prompts: it hears that itself.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<Part>,
    /// It had not heard of the time before yet (`RoleSlot::away_since`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub away_since: Option<i64>,
}

/// ChatGPT's conversation of a role, and what it knows of its team.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Theirs {
    pub session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charter_rev: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub charter_changed: bool,
}

/// What ChatGPT leaves to whoever has its role next.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Told {
    /// What somebody told it that it never answered.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub written: Vec<Part>,
    /// What it said last of the task it was at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub said: Option<LastWords>,
}

impl Told {
    fn is_empty(&self) -> bool {
        self.written.is_empty() && self.said.is_none()
    }
}

/// What was said of a task last.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastWords {
    pub task: u64,
    pub text: String,
}

impl StandIn {
    /// `role` as it is set up, with everything that was changed of it since.
    fn undo(&self, role: &mut RoleDef) {
        role.give_to(Some(Assistant::ChatGpt));
        role.model.clone_from(&self.model);
        role.effort.clone_from(&self.effort);
        role.permission_mode.clone_from(&self.permission_mode);
    }

    /// What the user had chosen of these, with what they chose of others since.
    fn undo_chosen(&self, now: &mut RoleOverride) {
        now.take_from(&self.chosen.clone().unwrap_or_default());
    }

    /// Its conversation with ChatGPT.
    pub fn conversation(&self) -> Option<&str> {
        self.theirs.as_ref().map(|t| t.session.as_str())
    }
}

impl RoleOverride {
    /// Who runs the role, and how: as `other` says it.
    fn take_from(&mut self, other: &RoleOverride) {
        self.assistant.clone_from(&other.assistant);
        self.model.clone_from(&other.model);
        self.effort.clone_from(&other.effort);
        self.permission_mode.clone_from(&other.permission_mode);
    }
}

/// How many of a role's sessions the other assistant had are remembered.
const OTHERS_KEPT: usize = 20;

fn remember(kept: &mut Vec<String>, sessions: impl IntoIterator<Item = String>) {
    for s in sessions {
        kept.retain(|k| *k != s);
        kept.push(s);
    }
    kept.drain(..kept.len().saturating_sub(OTHERS_KEPT));
}

impl RoleSlot {
    /// Its next session is told something of what was before it, which nobody
    /// else would tell it again ([`Self::has_told`]).
    pub(super) fn tells(&self) -> bool {
        let told = self.stand_in.as_ref().is_some_and(|w| !w.told.is_empty());
        told || self.away_since.is_some() || !self.owed.is_empty()
    }

    /// … and has taken it.
    pub fn has_told(&mut self) {
        self.away_since = None;
        self.owed.clear();
        if let Some(was) = self.stand_in.as_mut() {
            was.told = Told::default();
        }
    }

    /// Its session, as far as whoever runs the role now can go on with it:
    /// ChatGPT's conversation is none for the Claude that has it meanwhile.
    pub fn resumes(&self) -> Option<&str> {
        match self.stand_in {
            Some(_) => self.claudes(),
            None => self.session_id.as_deref(),
        }
    }

    /// The session Claude has the role with for ChatGPT, once it has one.
    pub fn claudes(&self) -> Option<&str> {
        let was = self.stand_in.as_ref()?;
        let its = self.session_id.as_deref();
        its.filter(|s| Some(*s) != was.conversation())
    }

    /// A session of Claude's has the role for ChatGPT: what it does is Claude's
    /// work, whoever has the role later.
    pub(super) fn note_stands_in(&mut self) {
        let session = self.claudes().map(str::to_string);
        remember(&mut self.stood_in, session);
    }

    /// The role is not ChatGPT's to go back to any more: what that did in it
    /// stays its work.
    pub(super) fn stays_claudes(&mut self) -> Option<Box<StandIn>> {
        let was = self.stand_in.take()?;
        let theirs = |s: &&String| !self.stood_in.contains(s);
        let mut all: Vec<String> = self.previous.iter().filter(theirs).cloned().collect();
        all.extend(was.conversation().map(str::to_string));
        remember(&mut self.chatgpts, all);
        // (What Claude had not begun to answer it is still told.)
        self.owed.extend(was.told.written.iter().cloned());
        Some(was)
    }
}

impl Team {
    /// Its roles as they were set up: those Claude has for now are ChatGPT's.
    /// What the user edits, what a version of the team's settings keeps, and a
    /// template made of it.
    pub fn as_set_up(&self) -> Team {
        let mut t = self.clone();
        for (id, slot) in &self.roles {
            let Some(was) = &slot.stand_in else {
                continue;
            };
            t.change_role(id, |role, chosen| {
                was.undo(role);
                was.undo_chosen(chosen);
            });
        }
        t
    }

    /// This team as it is set up now ([`Self::as_set_up`], edited since): the roles
    /// Claude has for now run as they did in `ran`, and go back to what they are
    /// set up as here. One the user gave to Claude is Claude's from now on.
    pub fn keep_stand_ins(&mut self, ran: &Team) {
        let for_now = |(id, s): (&String, &RoleSlot)| s.stand_in.is_some().then(|| id.clone());
        let ids: Vec<String> = self.roles.iter().filter_map(for_now).collect();
        for id in ids {
            let set = self.role(&id).filter(|r| r.is_chatgpt()).cloned();
            let chosen = self.overrides.get(&id).cloned();
            let Some(slot) = self.roles.get_mut(&id) else {
                continue;
            };
            let (Some(set), Some(runs)) = (set, ran.role(&id)) else {
                slot.stays_claudes();
                continue;
            };
            if let Some(was) = slot.stand_in.as_mut() {
                was.model = set.model;
                was.effort = set.effort;
                was.permission_mode = set.permission_mode;
                was.chosen = chosen;
            }
            let theirs = ran.overrides.get(&id).cloned().unwrap_or_default();
            let runs = runs.clone();
            self.change_role(&id, |role, chosen| {
                role.give_to(None);
                role.model = runs.model;
                role.effort = runs.effort;
                role.permission_mode = runs.permission_mode;
                chosen.take_from(&theirs);
            });
        }
    }

    /// Change role `id` and what is chosen for it in this team.
    pub(super) fn change_role(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut RoleDef, &mut RoleOverride),
    ) {
        let Some(role) = self.template.roles.iter_mut().find(|r| r.id == id) else {
            return;
        };
        let mut chosen = self.overrides.remove(id).unwrap_or_default();
        f(role, &mut chosen);
        if chosen != RoleOverride::default() {
            self.overrides.insert(id.to_string(), chosen);
        }
    }

    /// Whose work `session` did as `role`: ChatGPT's, or Claude's (none), whoever
    /// has the role by now.
    pub fn assistant_of(&self, role: &RoleDef, session: Option<&str>) -> Option<Assistant> {
        let slot = self.slot(&role.id);
        let is = |of: &[String]| session.is_some_and(|s| of.iter().any(|x| x == s));
        let theirs = match role.is_chatgpt() || slot.stand_in.is_some() {
            true => !is(&slot.stood_in),
            false => is(&slot.chatgpts),
        };
        theirs.then_some(Assistant::ChatGpt)
    }
}

/// The model ChatGPT runs `role` with: it may have a limit of its own.
pub(super) fn model_of(state: &AppState, role: &RoleDef, slot: &RoleSlot) -> Option<String> {
    let its = slot.session_id.as_deref();
    let runs = its.and_then(|s| state.chatgpt.threads.model_of(s));
    runs.or_else(|| role.model.clone())
}

/// How the ChatGPT stands that runs `role`, whose slot is `slot`. `says`: a
/// session of its there says that the plan is used up.
async fn room(state: &AppState, team: &Team, role: &RoleDef, slot: &RoleSlot, says: bool) -> Room {
    let model = model_of(state, role, slot);
    let model = model.as_deref();
    if let Some(peer) = lead::computer_of(state, team, role, slot) {
        return elsewhere::room_on(state, &peer.id, model, says).await;
    }
    if role.names_computer().is_some() || team.in_place_on(role).is_some() {
        return Room::No;
    }
    let here = elsewhere::room_here(state, model);
    // Its conversation is here, so it goes on here.
    if slot.remote.is_none() && slot.session_id.is_some() {
        return here;
    }
    // Nor does one leave whose project cannot travel.
    if here == Room::No && launcher::is_tied(state, team, role).await {
        return Room::No;
    }
    // Nobody named a computer: this one's, else a paired one's, as its start
    // looks for it.
    let waits = launcher::chatgpt_waits(state, team, role).await.is_some();
    match (here, waits) {
        (Room::Yes, _) => Room::Yes,
        (Room::UsedUp(until), true) => Room::UsedUp(until),
        (_, waits) => match elsewhere::room_elsewhere(state, model).await.0 {
            Room::Yes if waits => Room::No,
            there => there,
        },
    }
}

/// Whether `role`, which ChatGPT runs, goes to Claude now: until when ChatGPT
/// has no room for it, as far as that is known. (This, [`begin`] and [`end`] are on
/// the heap: whoever asks, the teams' loop above all, has a full stack already.)
pub fn due<'a>(
    state: &'a AppState,
    team: &'a Team,
    role: &'a RoleDef,
) -> BoxFuture<'a, Option<Option<i64>>> {
    Box::pin(is_due(state, team, role))
}

async fn is_due(state: &AppState, team: &Team, role: &RoleDef) -> Option<Option<i64>> {
    if !role.is_chatgpt() || role.awaits_chatgpt || !state.chatgpt.fallback().on {
        return None;
    }
    let slot = team.slot(&role.id);
    let there = slot.remote.as_ref();
    let said = there.and_then(|r| state.teams.remote_status(&r.binding)?.waits);
    match room(state, team, role, &slot, said.is_some()).await {
        Room::UsedUp(until) => Some(until),
        Room::Yes | Room::No => None,
    }
}

/// Claude takes `role` of `team` over from ChatGPT, when that is [`due`]: its
/// session is stopped and the role is changed. Its next start is Claude's, in the
/// same place, with the task it had in hand. Whether it did.
pub fn begin<'a>(state: &'a AppState, team: &'a Team, role: &'a RoleDef) -> BoxFuture<'a, bool> {
    Box::pin(takes_over(state, team, role))
}

async fn takes_over(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    let Some(until) = due(state, team, role).await else {
        return false;
    };
    let id = role.id.as_str();
    if super::teams::liveness(state, &team.slot(id)).await.0 {
        let why = "ChatGPT's plan is used up: Claude goes on";
        launcher::stop_role(state, &team.id, id, why).await;
    }
    // (Stopped, it is told nothing more.)
    let (left, said) = left_by(state, team, role).await;
    let Some(before) = state.teams.get(&team.id) else {
        return false;
    };
    let slot = before.slot(id);
    let set = state.chatgpt.fallback();
    let machine = place_of(state, &before, role, &slot).await;
    let there = match &machine {
        Some(machine) => state.machines.store_read(|f| f.peer(machine).cloned()),
        None => lead::computer_of(state, &before, role, &slot),
    };
    let lets = there.is_none_or(|peer| lead::lets_unprompted(state, &peer));
    let mode = set.mode_for(before.starter.may_dangerous && lets && !slot.asks);
    let mode = mode.to_string();
    // What somebody without the right to a session without prompts wrote does not
    // go into one.
    let free = crate::claude::owned::is_dangerous_mode(Some(&mode));
    let all = slot.owed.iter().cloned().chain(left);
    let (held, written): (Vec<Part>, Vec<Part>) = all.partition(|p| free && p.restricted);
    let now = now_ms();
    let made = state.teams.edit(&team.id, |t, starting| {
        // (As it was read: whoever changed it since decides.)
        let same = t.role(id) == Some(role) && t.slot(id) == slot;
        if !same || starting(id) || t.stopped || t.paused.is_some() {
            return None;
        }
        let mut was = StandIn {
            since: now,
            until,
            chosen: t.overrides.get(id).cloned(),
            machine,
            ..Default::default()
        };
        t.change_role(id, |role, chosen| {
            was.model = role.model.take();
            was.effort = role.effort.take();
            was.permission_mode = role.permission_mode.take();
            role.give_to(None);
            role.model = Some(set.model.clone());
            role.effort.clone_from(&set.effort);
            role.permission_mode = Some(mode.clone());
            // The setting is the user's choice: no rule of theirs for a kind of
            // task takes its place.
            chosen.model = Some(set.model.clone());
            chosen.effort.clone_from(&set.effort);
        });
        let s = t.roles.entry(id.to_string()).or_default();
        was.theirs = s.session_id.clone().map(|session| Theirs {
            session,
            charter_rev: s.charter_rev,
            charter_changed: s.charter_changed,
        });
        // (That is ChatGPT's to hear, and nobody else's.)
        was.away_since = s.away_since.take();
        // (It starts for what it was told, too, and not for what it is not to hear.)
        let for_words = !std::mem::take(&mut s.owed).is_empty();
        s.wanted = !written.is_empty() || (s.wanted && !for_words);
        was.told = Told { written, said };
        was.held = held;
        s.stand_in = Some(Box::new(was));
        Some(t.clone())
    });
    let Some(made) = made.flatten() else {
        return false;
    };
    // (What it was told is kept with the role from here on.)
    match (&slot.remote, slot.session_id.as_deref()) {
        (Some(r), Some(_)) => lead::has_left(state, team, r).await,
        (None, Some(theirs)) => state.chatgpt.threads.answered_elsewhere(theirs),
        (_, None) => {}
    }
    state.teams.with_runtime(&team.id, id, |r| {
        r.waiting = None;
        r.last_error = None;
        r.retry_after = None;
        r.told_lead = false;
    });
    say_where(state, &made.slot(id)).await;
    tell(state, team, role, &set, until).await;
    let detail = json!({
        "team": team.id, "role": id, "model": set.model, "effort": set.effort,
        "permissionMode": mode, "until": until,
    });
    audit(state, "team.role.stand_in", detail);
    super::delegation::publish_team(state, &team.id).await;
    state.teams.nudge();
    true
}

/// The paired computer Claude has `role` on, when that has not begun anywhere yet
/// and nobody named one: the one whose ChatGPT will run it. `None`: here, or where
/// its slot or its template says.
async fn place_of(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
) -> Option<String> {
    let named = role.names_computer().is_some() || team.in_place_on(role).is_some();
    if named || slot.remote.is_some() || slot.session_id.is_some() || role.stays {
        return None;
    }
    let model = model_of(state, role, slot);
    match elsewhere::room_here(state, model.as_deref()) {
        Room::Yes | Room::UsedUp(_) => None,
        Room::No => match elsewhere::room_elsewhere(state, model.as_deref()).await.1? {
            Place::Peer { id, .. } => Some(id),
            Place::Here => None,
        },
    }
}

/// What ChatGPT leaves of `role` for Claude: what was written to it and never
/// answered, and what it said of its task last.
async fn left_by(state: &AppState, team: &Team, role: &RoleDef) -> (Vec<Part>, Option<LastWords>) {
    let slot = team.slot(&role.id);
    let Some(session) = slot.session_id.as_deref() else {
        return Default::default();
    };
    // (Of the task it is at, since it was handed that.)
    let read = |b: &board::Board| board::at_since(&b.tasks, session);
    let at = state.teams.boards.read(&team.project, read);
    let since = at.map(|(_, since)| since);
    let left = match &slot.remote {
        None => fallback::leaves(state, session, since).await,
        Some(r) => lead::left(state, team, r, since).await,
    };
    let Leaves {
        mut told,
        pictures,
        said,
    } = left;
    if pictures > 0 {
        let text = format!(
            "[Mother Claude] {pictures} picture(s) came with that: they are in ChatGPT's \
             conversation."
        );
        told.push(text.into());
    }
    let said = at
        .zip(said)
        .map(|((task, _), text)| LastWords { task, text });
    (told, said)
}

/// Whether ChatGPT was told something in `role`'s conversation that it never
/// answered: also without a task that waits, somebody has to.
pub fn owes_an_answer(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    let slot = team.slot(&role.id);
    match (&slot.remote, &slot.session_id) {
        (Some(r), _) => {
            let status = state.teams.remote_status(&r.binding);
            status.is_some_and(|s| s.unanswered)
        }
        (None, Some(s)) => !fallback::unanswered(state, s).0.is_empty(),
        (None, None) => false,
    }
}

/// A limit of Claude's own plan holds `session`, which has the role of `slot`.
fn is_held(state: &AppState, slot: &RoleSlot, session: &str) -> bool {
    match &slot.remote {
        Some(r) => {
            let status = state.teams.remote_status(&r.binding);
            status.is_some_and(|s| s.limited)
        }
        None => runner::is_limited(state, session),
    }
}

/// ChatGPT has room again for `role`, which Claude has for it and which is
/// between two tasks, or whose session a limit of Claude's own plan holds — or the
/// user would have it wait: it is ChatGPT's as it is set up, in the conversation it
/// had. Whether it is.
pub fn end<'a>(state: &'a AppState, team: &'a Team, role: &'a RoleDef) -> BoxFuture<'a, bool> {
    Box::pin(gives_back(state, team, role))
}

async fn gives_back(state: &AppState, team: &Team, role: &RoleDef) -> bool {
    let id = role.id.as_str();
    let slot = team.slot(id);
    let Some(was) = slot.stand_in.as_deref().filter(|_| !slot.foreign) else {
        return false;
    };
    // (What is set aside or waits for an answer goes on with ChatGPT as well.)
    let works = |s: &str| {
        let read = |b: &board::Board| !board::works_on(&b.tasks, s).is_empty();
        state.teams.boards.read(&team.project, read)
    };
    if slot
        .claudes()
        .is_some_and(|s| works(s) && !is_held(state, &slot, s))
    {
        return false;
    }
    // Its conversation as somebody uses it now: once they are done.
    let theirs = was.conversation().map(str::to_string);
    let in_use = |s: &String| slot.remote.is_none() && runner::busy(state, s) == Some(true);
    if theirs.as_ref().is_some_and(in_use) {
        return false;
    }
    let mut anew = team.as_set_up();
    if let Some(s) = anew.roles.get_mut(id) {
        s.stand_in = None;
        s.session_id.clone_from(&theirs);
    }
    let Some(set) = anew.role(id) else {
        return false;
    };
    let waits = set.awaits_chatgpt || !state.chatgpt.fallback().on;
    if !waits && room(state, &anew, set, &anew.slot(id), false).await != Room::Yes {
        return false;
    }
    let why = match waits {
        true => "it waits for ChatGPT",
        false => "ChatGPT has room again",
    };
    launcher::stop_role(state, &team.id, id, why).await;
    let Some(before) = state.teams.get(&team.id) else {
        return false;
    };
    let made = state.teams.edit(&team.id, |t, starting| {
        let now = t.slot(id);
        if before.slot(id) != now || t.role(id) != Some(role) || starting(id) {
            return None;
        }
        let was = now.stand_in.clone()?;
        t.change_role(id, |role, chosen| {
            was.undo(role);
            was.undo_chosen(chosen);
        });
        let s = t.roles.entry(id.to_string()).or_default();
        s.stand_in = None;
        let since = was.away_since.unwrap_or(was.since);
        s.away_since = was.conversation().map(|_| since);
        // (What Claude never got to hear, or was not to: it starts for that.)
        s.owed = was.told.written;
        s.owed.extend(was.held);
        s.wanted |= !s.owed.is_empty();
        s.stopped_at = Some(now_ms());
        // (Without one it begins a conversation, in place of Claude's session.)
        if let Some(theirs) = was.theirs {
            // It goes on: it is none of the earlier ones any more.
            s.previous.retain(|p| *p != theirs.session);
            let claudes = now.claudes().map(str::to_string);
            remember(&mut s.previous, claudes);
            s.session_id = Some(theirs.session);
            s.charter_rev = theirs.charter_rev;
            s.charter_changed = theirs.charter_changed;
        }
        Some(t.clone())
    });
    let Some(made) = made.flatten() else {
        return false;
    };
    if let (Some(claudes), Some(theirs)) = (before.slot(id).claudes(), &theirs) {
        give_on(state, team, claudes, theirs).await;
        // (Scheduled for the role's session, it is for the one it has now.)
        schedule::follow(state, claudes, theirs);
    }
    // No limit of Claude's goes on with a session that has the role no more: what
    // that held for it is for whoever has the role now.
    if let Some(claudes) = before.slot(id).claudes() {
        let held = usage_guard::let_go(state, claudes).await;
        owes(state, &team.id, id, held);
    }
    if let Some(theirs) = theirs.as_ref().filter(|_| slot.remote.is_none()) {
        // (Its start does so too, before it is told anything.)
        if let Err(e) = runner::hold_to_role(state, theirs).await {
            tracing::debug!(session = %theirs, code = %e.code, "held to its role as it starts");
        }
    }
    say_where(state, &before.slot(id)).await;
    let where_ = match theirs {
        Some(_) => ", in the conversation it had",
        None => "",
    };
    let text = match waits {
        true => format!(
            "[Mother Claude · team] Your user would have the {} role wait for ChatGPT: it is \
             ChatGPT's again{where_}, and its tasks wait until its plan has room.",
            role.title
        ),
        false => format!(
            "[Mother Claude · team] ChatGPT has room again: the {} role is its own from now \
             on{where_}. Its tasks go on as before.",
            role.title
        ),
    };
    if let Some(lead) = made.lead() {
        super::delegation::deliver(state, &made, &lead.id, &text).await;
    }
    audit(
        state,
        "team.role.stand_in.end",
        json!({ "team": team.id, "role": id }),
    );
    super::delegation::publish_team(state, &team.id).await;
    state.teams.nudge();
    true
}

/// `messages` for role `id` that its session never got: its next one hears them, and
/// starts for that.
pub(crate) fn owes(state: &AppState, team: &str, id: &str, messages: Vec<String>) {
    if messages.is_empty() {
        return;
    }
    state.teams.update(team, |t| {
        let slot = t.roles.entry(id.to_string()).or_default();
        slot.owed.extend(messages.into_iter().map(Part::from));
        slot.wanted = true;
    });
}

/// The user gave role `id`, which Claude had for a while, to a session: it is that
/// one's from now on, and no more ChatGPT's.
pub async fn given(state: &AppState, team: &str, id: &str) {
    let made = state.teams.update(team, |t| {
        let slot = t.roles.get_mut(id)?;
        slot.stays_claudes()
    });
    if let Some(was) = made.flatten() {
        say_unanswered(state, team, id, &was);
        publish_theirs(state, &was).await;
    }
}

/// Role `id` is not ChatGPT's to go back to: what was kept for that alone (`was`)
/// nobody answers, which the user hears.
pub(super) fn say_unanswered(state: &AppState, team: &str, id: &str, was: &StandIn) {
    if was.held.is_empty() {
        return;
    }
    let team = state.teams.get(team);
    let title = team.as_ref().and_then(|t| Some(t.role(id)?.title.clone()));
    ws::publish_notice(
        state,
        NoticeLevel::Warning,
        format!(
            "{} message(s) to the {} role stay unanswered: whoever wrote them may not write to a \
             session without permission prompts. They are in ChatGPT's conversation.",
            was.held.len(),
            title.unwrap_or_else(|| id.to_string())
        ),
        was.conversation(),
    );
}

/// What ChatGPT's conversation of the role with `slot` is told first as it goes on,
/// when Claude had that meanwhile.
pub(super) fn heard_back(state: &AppState, team: &Team, slot: &RoleSlot) -> Option<String> {
    let since = slot.away_since?;
    Some(format!(
        "[Mother Claude · team] The role is yours again. Since {} Claude had it, as your plan was \
         used up. What it did stands in the folder: look before you go on with something you had \
         begun.{}",
        board::clock(since),
        done_since(state, team, slot, since)
    ))
}

/// The tasks that Claude's sessions of the role ended since then, as a sentence's
/// end.
fn done_since(state: &AppState, team: &Team, slot: &RoleSlot, since: i64) -> String {
    let done: Vec<String> = state.teams.boards.read(&team.project, |b| {
        let ours = |s: &String| slot.stood_in.contains(s);
        let its = |t: &&board::Task| t.claimed_by.as_ref().is_some_and(ours) && !t.status.held();
        let late = |t: &&board::Task| t.left_at().is_some_and(|at| at >= since);
        let all = b.tasks.iter().filter(its).filter(late);
        all.map(|t| format!("{} «{}»", t.id, t.title)).collect()
    });
    match done.as_slice() {
        [] => " It ended none of your tasks.".into(),
        [one] => format!(" It did task {one}: that is not yours any more, unless it comes back."),
        all => format!(
            " It did tasks {}: they are not yours any more, unless they come back.",
            super::charter::and_list(all.to_vec())
        ),
    }
}

/// What was written to a role and never answered ([`RoleSlot::owed`]), as its next
/// session is told it.
pub(crate) fn owed_words(owed: &[Part]) -> Option<String> {
    (!owed.is_empty()).then(|| {
        format!(
            "[Mother Claude] Written to you, and not answered yet:\n\n{}",
            texts(owed)
        )
    })
}

fn texts(parts: &[Part]) -> String {
    let all: Vec<&str> = parts.iter().map(|p| p.text.as_str()).collect();
    all.join("\n\n")
}

/// ChatGPT's conversation of a role that Claude has (`slot`), or had until now,
/// shows where the role is.
pub async fn say_where(state: &AppState, slot: &RoleSlot) {
    if let Some(was) = &slot.stand_in {
        publish_theirs(state, was).await;
    }
}

async fn publish_theirs(state: &AppState, was: &StandIn) {
    if let Some(theirs) = was.conversation() {
        crate::chatgpt::threads::publish(state, theirs).await;
    }
}

/// What `session` was at in the role is `next`'s now, and what else it had is on
/// the board again.
async fn give_on(state: &AppState, team: &Team, session: &str, next: &str) {
    let why = "its role goes on with another session";
    let now = now_ms();
    let changes = state.teams.boards.mutate(&team.project, |b| {
        let at: Vec<u64> = board::works_on(&b.tasks, session)
            .iter()
            .map(|t| t.id)
            .collect();
        for id in at {
            let _ = b.rehold(id, session, next, now);
        }
        Ok::<_, BoardError>(b.release(session, why, now))
    });
    super::delegation::on_changes(state, &team.id, changes.unwrap_or_default()).await;
}

/// The lead and the user hear who has the role now, and until when.
async fn tell(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    set: &fallback::Fallback,
    until: Option<i64>,
) {
    let used_up = format!("ChatGPT's plan is used up {}", fallback::until_words(until));
    let title = &role.title;
    if let Some(lead) = team.lead() {
        let text = format!(
            "[Mother Claude · team] {used_up}: Claude has the {title} role until then, with the \
             same instructions and files, and goes on with its tasks. It makes no pictures as \
             ChatGPT does: what needs one waits, so order the rest of the work first."
        );
        super::delegation::deliver(state, team, &lead.id, &text).await;
    }
    ws::publish_notice(
        state,
        NoticeLevel::Info,
        format!(
            "{used_up}: Claude ({}) has the {title} role of {} until then",
            set.model, team.label
        ),
        None,
    );
}

/// What a session Claude has the role with is told first (`takes_next`: it may
/// take its next task while one is set aside).
pub fn opening(role: &RoleDef, was: &StandIn, takes_next: bool) -> String {
    let said = was.told.said.as_ref().map(|s| {
        format!(
            " Of task {} it said last: «{}»",
            s.task,
            board::unmarked(&s.text)
        )
    });
    let written = (!was.told.written.is_empty()).then(|| {
        format!(
            "\n\n[Mother Claude] Told to ChatGPT as its plan ran out, and not answered yet:\n\n{}",
            texts(&was.told.written)
        )
    });
    let next = match takes_next {
        true => ", and takeNext: true when you can do your next task meanwhile",
        false => "",
    };
    format!(
        "[Mother Claude · team] You have the {} role for now: ChatGPT runs it, and its plan is \
         used up {}. What it did stands in the folder, so look before you do something again. It \
         could make pictures itself and you cannot: a task that needs one you set aside until \
         then (task_update with later and a note{next}), and what you can do of it you do.{}{}",
        role.title,
        fallback::until_words(was.until),
        said.unwrap_or_default(),
        written.unwrap_or_default()
    )
}

fn audit(state: &AppState, action: &str, detail: serde_json::Value) {
    state.devices.audit.record(AuditEntry {
        action: action.into(),
        principal: Some("host".into()),
        detail: Some(detail),
        ..AuditEntry::now()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team() -> Team {
        serde_json::from_value(json!({
            "id": "tm_0123456789ab", "project": "/w/app", "label": "app", "templateId": "t",
            "template": { "id": "t", "name": "Posts", "roles": [
                { "id": "lead", "title": "Lead", "lead": true },
                { "id": "writer", "title": "Writer", "assistant": "chatgpt", "model": "gpt",
                  "effort": "high", "paths": ["copy/**"] },
            ]},
            "overrides": { "writer": { "model": "gpt", "account": "acc_1" } },
            "account": "default", "createdAt": 1,
        }))
        .unwrap()
    }

    /// Claude has the writer role, as [`begin`] leaves it.
    fn stood_in() -> Team {
        let mut t = team();
        let was = StandIn {
            since: 5,
            model: Some("gpt".into()),
            effort: Some("high".into()),
            chosen: t.overrides.get("writer").cloned(),
            theirs: Some(Theirs {
                session: "theirs".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        t.change_role("writer", |role, chosen| {
            role.give_to(None);
            role.model = Some("opus".into());
            role.effort = Some("max".into());
            role.permission_mode = Some("bypassPermissions".into());
            chosen.model = Some("opus".into());
            chosen.effort = Some("max".into());
        });
        let slot = t.roles.entry("writer".into()).or_default();
        slot.previous = vec!["theirs-before".into(), "theirs".into()];
        slot.stand_in = Some(Box::new(was));
        for session in ["claudes-before", "claudes"] {
            slot.session_id = Some(session.into());
            slot.note_stands_in();
        }
        t
    }

    #[test]
    fn a_team_is_edited_as_it_was_set_up_and_claude_keeps_what_it_has() {
        let ran = stood_in();
        let mut set = ran.as_set_up();
        assert_eq!(set.template, team().template);
        assert_eq!(set.overrides, team().overrides);
        // The user changes what the role is, for whoever has it, and ChatGPT's
        // effort: Claude goes on as it runs.
        set.change_role("writer", |role, _| {
            role.paths = vec!["posts/**".into()];
            role.effort = Some("low".into());
        });
        let mut now = set.clone();
        now.keep_stand_ins(&ran);
        let role = now.role("writer").unwrap();
        assert!(!role.is_chatgpt());
        assert_eq!(role.paths, ["posts/**"]);
        assert_eq!(role.model.as_deref(), Some("opus"));
        assert_eq!(role.effort.as_deref(), Some("max"));
        assert_eq!(role.mode(), "bypassPermissions");
        assert_eq!(now.overrides["writer"].model.as_deref(), Some("opus"));
        assert_eq!(now.overrides["writer"].account.as_deref(), Some("acc_1"));
        assert_eq!(
            now.as_set_up().template,
            set.template,
            "… until ChatGPT is back"
        );
        // Given to Claude, it is Claude's.
        let mut given = ran.as_set_up();
        given.change_role("writer", |role, _| role.give_to(None));
        given.keep_stand_ins(&ran);
        assert!(given.slot("writer").stand_in.is_none());
        assert_eq!(given.role("writer").unwrap().mode(), "acceptEdits");
    }

    /// ChatGPT's conversation is none for Claude Code to go on with.
    #[test]
    fn only_its_own_session_goes_on() {
        let mut slot = stood_in().slot("writer");
        assert_eq!(slot.resumes(), Some("claudes"));
        slot.session_id = Some("theirs".into());
        assert_eq!((slot.resumes(), slot.claudes()), (None, None));
        slot.stand_in = None;
        assert_eq!(slot.resumes(), Some("theirs"));
    }

    #[test]
    fn whose_work_it_was_is_told_by_the_session_that_did_it() {
        let t = stood_in();
        let role = t.role("writer").unwrap();
        let did = |t: &Team, s: &str| t.assistant_of(t.role("writer").unwrap(), Some(s));
        assert_eq!(did(&t, "claudes"), None);
        assert_eq!(did(&t, "claudes-before"), None);
        assert_eq!(did(&t, "theirs"), Some(Assistant::ChatGpt));
        assert_eq!(t.assistant_of(role, None), Some(Assistant::ChatGpt));
        // ChatGPT has it again: what Claude did stays Claude's.
        let mut back = team();
        back.roles.entry("writer".into()).or_default().stood_in = vec!["claudes".into()];
        assert_eq!(did(&back, "claudes"), None);
        assert_eq!(did(&back, "theirs"), Some(Assistant::ChatGpt));
        // Claude keeps it: what ChatGPT did stays ChatGPT's.
        let mut kept = t.clone();
        let slot = kept.roles.get_mut("writer").unwrap();
        assert!(slot.stays_claudes().is_some() && slot.stand_in.is_none());
        for theirs in ["theirs", "theirs-before"] {
            assert_eq!(did(&kept, theirs), Some(Assistant::ChatGpt), "{theirs}");
        }
        assert_eq!(did(&kept, "claudes"), None);
        assert_eq!(did(&kept, "another"), None);
        let lead = t.lead().unwrap();
        assert_eq!(t.assistant_of(lead, Some("x")), None);
    }
}
