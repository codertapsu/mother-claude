//! ChatGPT on the user's other computers (docs/CHATGPT.md "From your other
//! computers"): where it is used from a computer that has none, or whose own
//! cannot now, and a picture made there for a session here.
//!
//! * **What is known** is what the paired computers say they have
//!   (`machines::resources`): a ChatGPT that is turned on, signed in and not
//!   used up. Nothing is started there to find out.
//! * **What it takes** is the permission to drive that computer's sessions
//!   (`control`), as starting a conversation there does; for a role of a
//!   team, its `run` as for any role there. Each picture is an audit line
//!   there, with the asking computer's name: it uses the plan of whoever is
//!   signed in there.
//! * **This computer's own first**; another one's only when it cannot, or
//!   when it is named. A picture comes back as bytes and is saved here
//!   (`mcp::sessions::picture`); nothing is written into a folder there. So
//!   do the pictures of an answer ([`bring`]).

use std::time::Duration;

use axum::extract::{DefaultBodyLimit, State};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};

use super::{draw, images};
use crate::claude::model::ImageInput;
use crate::claude::registry::now_ms;
use crate::claude::uievents::sniff_image;
use crate::machines::grants::Grant;
use crate::machines::resources::{peers, Resources};
use crate::machines::store::PeerRecord;
use crate::machines::work::roles;
use crate::machines::{self as m};
use crate::mcp::sessions::target::{self, Place};
use crate::mcp::ToolError;
use crate::orchestration::board::clock;
use crate::orchestration::capacity::span_label;
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The capability of a computer that shares its ChatGPT: pictures for others,
/// and conversations without a project.
pub const SHARED: &str = "chatgptShared";
const PICTURE_PATH: &str = "/peer/chatgpt/picture";
/// How long one may take there, its way back included.
const PICTURE_IN: Duration = Duration::from_secs(6 * 60);
/// The largest request: four references of 5 MB, as text.
const PICTURE_BODY_MAX: usize = 30 * 1024 * 1024;
/// While somebody waits for this computer's own, its account is read again
/// this often.
const ASK_AGAIN_MS: i64 = 5 * 60_000;
/// A choice goes by what a computer said within this long.
const KNOWN_FOR: Duration = Duration::from_secs(60);

/// What ChatGPT is wanted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// A conversation.
    Talk,
    Picture,
    /// A role of a team, which runs there (`machines::work::roles`).
    Role,
}

/// That its plan is used up, and until when: who waits for it plans otherwise
/// for twenty minutes than for three hours.
pub(super) fn used_up(until: Option<i64>, now: i64) -> String {
    match until.filter(|at| *at > now) {
        Some(at) => format!(
            "has used up its plan until {} (in {}).",
            clock(at),
            span_label(at - now)
        ),
        None => "has used up its plan for now: the Accounts page there says until when, once that \
                 is known."
            .into(),
    }
}

/// Why the ChatGPT of a computer cannot be used now, from what it says it
/// has: the error's code and the sentence.
fn cannot(name: &str, has: &Resources, what: Use) -> Option<(&'static str, String)> {
    let c = &has.chatgpt;
    let because = |code, why: &str| Some((code, format!("ChatGPT on {name} {why}")));
    match c.state.as_str() {
        "ready" | "checking" => {}
        "signedOut" => {
            return because(
                "chatgpt_signed_out",
                "is not signed in: the user signs in there, on the Accounts page of Mother Claude.",
            )
        }
        "off" => {
            return because(
                "chatgpt_off",
                "is not turned on in Mother Claude: the user turns it on there, on the Accounts \
                 page.",
            )
        }
        "missing" => {
            return because(
                "chatgpt_off",
                "is not installed: the user installs the ChatGPT app there and turns it on in \
                 Mother Claude, on the Accounts page.",
            )
        }
        _ => {
            return because(
                "chatgpt_unavailable",
                "does not answer: the Accounts page of Mother Claude there says why.",
            )
        }
    }
    if c.used_up {
        return because("chatgpt_limit", &used_up(c.used_up_until, now_ms()));
    }
    if what == Use::Picture && c.images == Some(false) {
        return because(
            "no_pictures",
            "cannot make pictures: its plan does not include them.",
        );
    }
    None
}

/// Why this computer may not use the ChatGPT of `peer` now, whatever it
/// has.
fn not_allowed(state: &AppState, peer: &PeerRecord, what: Use) -> Option<String> {
    if let Some(why) = target::why_not(state, &peer.id, Grant::Control) {
        return Some(why);
    }
    let lists = |capability: &str| peer.capabilities.iter().any(|c| c == capability);
    match what {
        Use::Talk => None,
        Use::Picture => (!lists(SHARED)).then(|| {
            format!(
                "The Mother Claude on {} makes no pictures for other computers yet: ask the user \
                 to update it there.",
                peer.display_name()
            )
        }),
        Use::Role if !lists(roles::CHATGPT) => Some(roles::chatgpt_update(peer.display_name())),
        Use::Role => m::work::source::why_not(state, peer),
    }
}

/// Whether `machine` shares its ChatGPT: with a folder for conversations
/// about no project ([`super::home`]).
pub fn shares(state: &AppState, machine: &str) -> bool {
    state.machines.store_read(|f| {
        f.peer(machine)
            .is_some_and(|p| p.capabilities.iter().any(|c| c == SHARED))
    })
}

/// Whether a paired computer's ChatGPT can be used, by what it said last:
/// for the list of tools, which waits for nobody.
pub fn any(state: &AppState, what: Use) -> bool {
    let all = state.machines.store_read(|f| f.peers.clone());
    all.iter().any(|p| {
        let last = state.machines.resources.peers.last(&p.id);
        last.is_some_and(|h| cannot("", &h.what, what).is_none())
            && not_allowed(state, p, what).is_none()
    })
}

/// How full the plan there is: the fullest of its windows.
fn fill(has: &Resources) -> f64 {
    has.chatgpt
        .windows
        .iter()
        .map(|w| w.pct)
        .fold(0.0, f64::max)
}

/// How this computer's own stands for one who wants it.
enum Own {
    Yes,
    /// Codex does not say: it was not found, or does not answer. Trying does.
    Maybe(ToolError),
    No(ToolError),
}

/// What keeps the ChatGPT of the other computers from being used, in
/// sentences: only of one that has it turned on.
const REASONS_MAX: usize = 3;

/// Where ChatGPT is used from here for `what`: at `asked` when somebody
/// named a computer, else here, else the paired computer whose plan has the
/// most left. Or why nowhere, in words for the session that asks.
pub(crate) async fn find(
    state: &AppState,
    asked: Option<Place>,
    what: Use,
) -> Result<Place, ToolError> {
    match asked {
        Some(Place::Peer { id, name }) => there(state, id, name, what).await,
        here => match (own(state, what).await, here) {
            (Own::Yes, _) | (Own::Maybe(_), Some(_)) => Ok(Place::Here),
            (Own::No(e), Some(_)) => Err(e),
            // Nowhere else: trying this one says what is wrong with it.
            (Own::Maybe(e), None) => match other(state, what, &[], e).await {
                Err(_) => Ok(Place::Here),
                found => found,
            },
            (Own::No(e), None) => other(state, what, &[], e).await,
        },
    }
}

/// Where a role of a team that ChatGPT runs goes when nobody named its
/// computer: here, else to a paired one. `stays`: why it cannot leave this
/// one, looked for only when it would; `turned_down`: the computers that did
/// not take it just now, and what each said.
pub(crate) async fn find_for_role(
    state: &AppState,
    turned_down: &[(String, String)],
    stays: impl std::future::Future<Output = Option<String>>,
) -> Result<Place, ToolError> {
    let why = match own(state, Use::Role).await {
        Own::Yes | Own::Maybe(_) => return Ok(Place::Here),
        Own::No(why) => why,
    };
    if state.machines.store_read(|f| f.peers.is_empty()) {
        return Err(why);
    }
    match stays.await {
        Some(stays) => {
            let why_not = format!("{} {stays}", why.message);
            Err(ToolError::new(why.code, why_not))
        }
        None => other(state, Use::Role, turned_down, why).await,
    }
}

/// The paired computer ChatGPT is used on for `what`: of those that can and
/// let this one, the one whose plan has the most left. Else `why` this
/// computer's own is none, and what keeps the others.
async fn other(
    state: &AppState,
    what: Use,
    turned_down: &[(String, String)],
    why: ToolError,
) -> Result<Place, ToolError> {
    let known = peers::all(state, KNOWN_FOR).await;
    let all = state.machines.store_read(|f| f.peers.clone());
    let mut can: Vec<(bool, f64, &PeerRecord)> = Vec::new();
    let mut reasons: Vec<String> = Vec::new();
    for p in &all {
        let said = known.machines.iter().find(|c| c.machine == p.id);
        let Some(has) = said.and_then(|c| c.has.as_ref().filter(|_| c.silent.is_none())) else {
            continue;
        };
        if let Some((_, no)) = turned_down.iter().find(|(m, _)| *m == p.id) {
            reasons.push(format!("{}: {no}", p.display_name()));
            continue;
        }
        match (
            cannot(p.display_name(), has, what),
            not_allowed(state, p, what),
        ) {
            // One that was not read yet there comes after those that are ready.
            (None, None) => can.push((!has.chatgpt.is_ready(), fill(has), p)),
            // It could, but this computer may not use it.
            (None, Some(why)) => reasons.push(why),
            (Some(("chatgpt_signed_out" | "chatgpt_limit" | "no_pictures", why)), _) => {
                reasons.push(why)
            }
            _ => {}
        }
    }
    can.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    if let Some((_, _, p)) = can.first() {
        return Ok(Place::Peer {
            id: p.id.clone(),
            name: p.display_name().to_string(),
        });
    }
    let others = match (all.is_empty(), reasons.is_empty()) {
        (true, _) => return Err(why),
        (_, true) => "No paired computer has a ChatGPT that is ready now either.".to_string(),
        _ => {
            reasons.truncate(REASONS_MAX);
            reasons.join(" ")
        }
    };
    Err(ToolError::new(
        why.code,
        format!("{} {others}", why.message),
    ))
}

/// A ChatGPT for a role: also one whose plan is used up for now, which the
/// role waits for.
fn for_a_role(has: &Resources) -> bool {
    match cannot("", has, Use::Role) {
        None => true,
        Some((code, _)) => code == "chatgpt_limit",
    }
}

/// How a ChatGPT stands for a role that waits for room there, or that Claude has
/// for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    Yes,
    /// Its plan is used up: until when, as far as that is known.
    UsedUp(Option<i64>),
    /// It is signed out, turned off or away, which is the person's to settle — or
    /// nobody knows by now how it stands.
    No,
}

/// This computer's own, for `model`: that may have a limit of its own.
pub(crate) fn room_here(state: &AppState, model: Option<&str>) -> Room {
    let account = &state.chatgpt.account;
    if !state.chatgpt.is_on() || account.signed_out() {
        return Room::No;
    }
    super::account::look_again(state);
    match account.used_up_for(model) {
        Some(until) => Room::UsedUp(until),
        None if account.says_room() => Room::Yes,
        // (Not read since the start: soon.)
        None => {
            super::account::refresh_if_old(state);
            Room::No
        }
    }
}

/// The paired computer `machine`'s for `model`, as it said last. `anew`: a session
/// there says that its plan is used up, so when it said that it has room it is asked
/// again.
pub(crate) async fn room_on(
    state: &AppState,
    machine: &str,
    model: Option<&str>,
    anew: bool,
) -> Room {
    let peer = state.machines.store_read(|f| f.peer(machine).cloned());
    let Some(peer) = peer.filter(|p| not_allowed(state, p, Use::Role).is_none()) else {
        return Room::No;
    };
    let room = room_in(peers::of(state, &peer, KNOWN_FOR).await, model);
    match anew && room == Room::Yes {
        true => room_in(peers::of(state, &peer, Duration::ZERO).await, model),
        false => room,
    }
}

/// … as it said what it has: not longer ago than a computer that answers is asked
/// again.
fn room_in(heard: Option<peers::Heard>, model: Option<&str>) -> Room {
    let now = now_ms();
    let fresh = |h: &peers::Heard| now - h.heard_at < 2 * KNOWN_FOR.as_millis() as i64;
    let Some(heard) = heard.filter(fresh) else {
        return Room::No;
    };
    let c = &heard.what.chatgpt;
    let mut models = c.used_up_models.iter();
    let own = models.find(|m| Some(m.model.as_str()) == model);
    match cannot("", &heard.what, Use::Role) {
        None if c.is_ready() => own
            .filter(|m| m.until.is_none_or(|at| at > now))
            .map_or(Room::Yes, |m| Room::UsedUp(m.until)),
        Some(("chatgpt_limit", _)) if c.used_up_until.is_none_or(|at| at > now) => {
            Room::UsedUp(c.used_up_until)
        }
        _ => Room::No,
    }
}

/// The paired computers' together: one has room, else until the first of those
/// whose plan is used up has; and which one that is.
pub(crate) async fn room_elsewhere(state: &AppState, model: Option<&str>) -> (Room, Option<Place>) {
    // (All are asked at once.)
    let known = peers::all(state, KNOWN_FOR).await;
    let mut first: Option<(Option<i64>, Place)> = None;
    for c in &known.machines {
        let there = Place::Peer {
            id: c.machine.clone(),
            name: m::peer_name(state, &c.machine),
        };
        match room_on(state, &c.machine, model, false).await {
            Room::Yes => return (Room::Yes, Some(there)),
            Room::UsedUp(at) => {
                let opens = |at: Option<i64>| at.unwrap_or(i64::MAX);
                if first.as_ref().is_none_or(|(b, _)| opens(at) < opens(*b)) {
                    first = Some((at, there));
                }
            }
            Room::No => {}
        }
    }
    match first {
        None => (Room::No, None),
        Some((until, there)) => (Room::UsedUp(until), Some(there)),
    }
}

/// That this computer's plan is used up for a role that runs with `model`, or that
/// one's own limit is reached, in words; `None`: there is room.
pub(crate) fn used_up_here(state: &AppState, model: Option<&str>) -> Option<String> {
    let until = state.chatgpt.account.used_up_for(model)?;
    let why = used_up(until, now_ms());
    Some(format!("ChatGPT on {} {why}", m::this_name(state)))
}

/// Whether this computer's own could run a role of a team.
pub(crate) async fn own_for_role(state: &AppState) -> bool {
    state.chatgpt.is_on() && for_a_role(&m::resources::here(state).await)
}

/// Whether that of a paired computer could, which runs roles for this one:
/// of `only` (its id), or of any.
pub(crate) async fn other_for_role(state: &AppState, only: Option<&str>) -> bool {
    let known = peers::all(state, KNOWN_FOR).await;
    let all = state.machines.store_read(|f| f.peers.clone());
    let mut can = all
        .iter()
        .filter(|p| only.is_none_or(|id| id == p.id))
        .filter(|p| not_allowed(state, p, Use::Role).is_none());
    can.any(|p| {
        let c = known.machines.iter().find(|c| c.machine == p.id);
        let has = c.and_then(|c| c.has.as_ref().filter(|_| c.silent.is_none()));
        has.is_some_and(|h| for_a_role(h))
    })
}

/// How this computer's own stands.
async fn own(state: &AppState, what: Use) -> Own {
    if what == Use::Role {
        // A team asks every few seconds.
        let why = why_not_here(state).await;
        return why.map_or(Own::Yes, |why| {
            Own::No(ToolError::new("chatgpt_unavailable", why))
        });
    }
    let name = m::this_name(state);
    if !state.chatgpt.is_on() {
        return Own::No(off(&name));
    }
    let known = || async { cannot(&name, &m::resources::here(state).await, what) };
    let mut why = known().await;
    if why.is_some() {
        // It may be signed in since, or have its plan back: asked again
        // before anybody is told no.
        super::account::read(state).await;
        why = known().await;
    }
    match why {
        None => Own::Yes,
        // (It is turned on: what is missing is Codex.)
        Some((code @ ("chatgpt_unavailable" | "chatgpt_off"), why)) => {
            Own::Maybe(ToolError::new(code, why))
        }
        Some((code, why)) => Own::No(ToolError::new(code, why)),
    }
}

/// Why this computer's own cannot be used now, by what is known of it: for
/// one who asks again every few seconds.
pub async fn why_not_here(state: &AppState) -> Option<String> {
    let name = m::this_name(state);
    if !state.chatgpt.is_on() {
        return Some(off(&name).message);
    }
    let why = cannot(&name, &m::resources::here(state).await, Use::Talk);
    if why.is_some() {
        super::account::refresh_if_older(state, ASK_AGAIN_MS);
    }
    why.map(|(_, why)| why)
}

/// Before a session's first list of tools: what the paired computers have,
/// when one that is on has not said it since this start. Two seconds at
/// most, and only while this computer has no ChatGPT of its own.
pub async fn settle(state: &AppState) {
    if state.chatgpt.is_on() {
        return;
    }
    let unheard = state.machines.store_read(|f| {
        f.peers.iter().any(|p| {
            state.machines.link(&p.id).online
                && p.capabilities.iter().any(|c| c == SHARED)
                && state.machines.resources.peers.last(&p.id).is_none()
        })
    });
    if unheard {
        let _ = tokio::time::timeout(Duration::from_secs(2), peers::all(state, KNOWN_FOR)).await;
    }
}

/// That of the computer `id`, which was named.
async fn there(state: &AppState, id: String, name: String, what: Use) -> Result<Place, ToolError> {
    let Some(peer) = state.machines.store_read(|f| f.peer(&id).cloned()) else {
        return Err(ToolError::new(
            "unknown_machine",
            format!("{name} is no longer paired with this computer."),
        ));
    };
    if let Some(why) = not_allowed(state, &peer, what) {
        return Err(ToolError::new("not_allowed", why));
    }
    match peers::of(state, &peer, peers::FRESH).await {
        Some(h) => match cannot(&name, &h.what, what) {
            Some((code, why)) => Err(ToolError::new(code, why)),
            None => Ok(Place::Peer { id, name }),
        },
        None => ask_itself(state, &id, &name)
            .await
            .map(|()| Place::Peer { id, name }),
    }
}

/// Whether ChatGPT is on at a computer that does not say what it has. An
/// older Mother Claude has no ChatGPT, and would start a Claude session
/// instead.
async fn ask_itself(state: &AppState, machine: &str, name: &str) -> Result<(), ToolError> {
    let asked = target::peer_call(
        state,
        machine,
        "GET",
        "/api/chatgpt",
        None,
        false,
        target::CALL,
    );
    let (status, v) = asked.await?;
    if status == 404 {
        return Err(ToolError::new(
            "update_needed",
            format!(
                "The Mother Claude on {name} has no ChatGPT yet: ask the user to update it there."
            ),
        ));
    }
    if !(200..300).contains(&status) {
        return Err(target::refused(state, machine, status, &v));
    }
    if v.get("enabled").and_then(Value::as_bool) == Some(true) {
        return Ok(());
    }
    Err(off(name))
}

fn off(computer: &str) -> ToolError {
    ToolError::new(
        "chatgpt_off",
        format!(
            "ChatGPT is not turned on in Mother Claude on {computer}: the user turns it on there, \
             on the Accounts page."
        ),
    )
}

// ─── a picture made there ──────────────────────────────────────────────────────

/// Have the ChatGPT of the paired computer `machine` make a picture.
pub async fn draw_there(
    state: &AppState,
    machine: &str,
    ask: &draw::Ask,
) -> Result<images::Bytes, ToolError> {
    let body = json!({ "prompt": ask.prompt, "references": ask.references });
    let (status, v) = target::peer_call(
        state,
        machine,
        "POST",
        PICTURE_PATH,
        Some(&body),
        false,
        PICTURE_IN,
    )
    .await?;
    if !(200..300).contains(&status) {
        return Err(target::refused(state, machine, status, &v));
    }
    let bytes = v
        .get("data")
        .and_then(Value::as_str)
        .and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok());
    // A picture by its first bytes, whatever that computer calls it.
    let picture = bytes.and_then(|bytes| {
        Some(images::Bytes {
            media_type: sniff_image(&bytes)?,
            bytes,
            prompt: v.get("prompt").and_then(Value::as_str).map(str::to_string),
        })
    });
    picture.ok_or_else(|| {
        ToolError::new(
            "no_picture",
            format!(
                "The picture from {} could not be read.",
                m::peer_name(state, machine)
            ),
        )
    })
}

// ─── the pictures of an answer ─────────────────────────────────────────────────

/// Where pictures of other computers' conversations are kept here, in the
/// data folder: `<machine>/<conversation>/`.
pub(crate) const BROUGHT: &str = "pictures";
/// How long one that was brought is kept.
const BROUGHT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Of one answer, at most.
const BRING_MAX: usize = 8;
/// How long one may take to come.
const BRING_IN: Duration = Duration::from_secs(60);

/// The pictures (their addresses in the API, [`super::images`]) that
/// conversation `id` of the paired computer `machine` made, brought here:
/// their files, in that order. One that cannot be had is left out. They stay
/// a week in Mother Claude's data folder: whoever asked copies what it
/// keeps.
pub async fn bring(state: &AppState, machine: &str, id: &str, refs: &[String]) -> Vec<String> {
    let known = m::ids::is_machine_id(machine) && crate::claude::ids::is_session_id(id);
    let Some(kept) = state.auth.config_dir.as_ref().filter(|_| known) else {
        return Vec::new();
    };
    let kept = kept.join(BROUGHT);
    let dir = kept.join(machine).join(id);
    let from = format!("/api/sessions/{id}/pictures/");
    let mut files = Vec::new();
    for address in refs.iter().take(BRING_MAX) {
        // `<turn>/<item>/<n>`: nothing else becomes a request or a name.
        let parts: Vec<&str> = address
            .strip_prefix(&from)
            .map(|p| p.split('/').collect())
            .unwrap_or_default();
        let [turn, item, n] = parts[..] else { continue };
        let plain = crate::claude::ids::is_simple_id;
        if !plain(turn) || !plain(item) || !n.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let got = m::transport::request_raw(
            state,
            machine,
            "GET",
            address,
            &[],
            axum::body::Bytes::new(),
            BRING_IN,
        );
        let Ok((200, _, bytes)) = got.await else {
            continue;
        };
        let (dir, name) = (dir.clone(), format!("{item}-{n}"));
        let written = tokio::task::spawn_blocking(move || keep(&dir, &name, &bytes)).await;
        files.extend(written.ok().flatten());
    }
    if !files.is_empty() {
        tokio::task::spawn_blocking(move || forget_old(&kept));
    }
    files
}

/// Keep a picture, readable by this user only.
fn keep(dir: &std::path::Path, name: &str, bytes: &[u8]) -> Option<String> {
    let ending = match sniff_image(bytes)? {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };
    let file = dir.join(format!("{name}.{ending}"));
    std::fs::create_dir_all(dir).ok()?;
    match crate::persist::write_private(&file, bytes) {
        Ok(()) => Some(file.to_string_lossy().into_owned()),
        Err(e) => {
            tracing::warn!(error = %e, "a picture from another computer could not be kept");
            None
        }
    }
}

/// Remove the pictures brought here more than a week ago, and those of
/// computers that are not paired any more: at the start and each day.
pub async fn sweep(state: &AppState) {
    let Some(kept) = state.auth.config_dir.as_ref().map(|d| d.join(BROUGHT)) else {
        return;
    };
    let paired = state
        .machines
        .store_read(|f| -> Vec<String> { f.peers.iter().map(|p| p.id.clone()).collect() });
    let swept = tokio::task::spawn_blocking(move || {
        for e in std::fs::read_dir(&kept).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if m::ids::is_machine_id(&name) && !paired.contains(&name) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        forget_old(&kept);
    });
    let _ = swept.await;
}

/// The computer `machine` is not paired any more: the pictures brought from
/// it go.
pub(crate) fn forget(state: &AppState, machine: &str) {
    let kept = state.auth.config_dir.as_ref();
    if let Some(kept) = kept.filter(|_| m::ids::is_machine_id(machine)) {
        let _ = std::fs::remove_dir_all(kept.join(BROUGHT).join(machine));
    }
}

/// Remove the pictures brought more than a week ago, and folders they leave
/// empty.
fn forget_old(kept: &std::path::Path) {
    let inside = |d: &std::path::Path| -> Vec<std::path::PathBuf> {
        let all = std::fs::read_dir(d).into_iter().flatten().flatten();
        all.map(|e| e.path()).collect()
    };
    for machine in inside(kept) {
        for conversation in inside(&machine) {
            for file in inside(&conversation) {
                let old = std::fs::symlink_metadata(&file)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|e| e > BROUGHT_FOR));
                if old {
                    let _ = std::fs::remove_file(&file);
                }
            }
            let _ = std::fs::remove_dir(&conversation);
        }
        let _ = std::fs::remove_dir(&machine);
    }
}

/// The paired computers' route (merged into the peer router).
pub fn peer_router() -> Router<AppState> {
    Router::new().route(
        PICTURE_PATH,
        post(peer_picture).layer(DefaultBodyLimit::max(PICTURE_BODY_MAX)),
    )
}

/// A picture made here for another computer: one audit line, however it
/// ends — also when that computer stopped waiting for it.
struct Noted<'a> {
    state: &'a AppState,
    machine: String,
    detail: Value,
}

impl Drop for Noted<'_> {
    fn drop(&mut self) {
        m::audit_detail(
            self.state,
            "chatgpt.picture",
            &self.machine,
            &m::peer_name(self.state, &self.machine),
            std::mem::take(&mut self.detail),
        );
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PictureBody {
    prompt: String,
    #[serde(default)]
    references: Vec<ImageInput>,
}

/// `POST /peer/chatgpt/picture {prompt, references}` → `{mediaType, data,
/// prompt}`: a picture from this computer's ChatGPT for a session of a
/// paired computer that may drive the sessions here.
async fn peer_picture(
    ctx: ClientContext,
    State(state): State<AppState>,
    Json(body): Json<PictureBody>,
) -> ApiResult<Json<Value>> {
    m::serving(&state)?;
    let machine = m::routes::granted(&state, &ctx, Grant::Control)?;
    if !state.chatgpt.is_on() {
        let off = off(&m::this_name(&state));
        return Err(ApiError::conflict(off.code, off.message));
    }
    let mut noted = Noted {
        state: &state,
        machine,
        detail: json!({
            "promptSha256": crate::server::auth::sha256_hex(&body.prompt),
            "references": body.references.len(),
            "made": false,
            "error": "not_waited_for",
        }),
    };
    let made = draw::draw(
        &state,
        draw::Ask {
            prompt: body.prompt,
            references: body.references,
        },
    )
    .await;
    noted.detail["made"] = json!(made.is_ok());
    noted.detail["error"] = json!(made.as_ref().err().map(|e| e.code.clone()));
    drop(noted);
    let picture = made?;
    Ok(Json(json!({
        "mediaType": picture.media_type,
        "data": base64::engine::general_purpose::STANDARD.encode(&picture.bytes),
        "prompt": picture.prompt,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::resources::ChatGptThere;

    fn with(state: &str) -> Resources {
        Resources {
            chatgpt: ChatGptThere {
                state: state.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn what_a_computer_says_tells_whether_its_chatgpt_can_be_used() {
        let code = |has: &Resources, what| cannot("Studio", has, what).map(|(code, _)| code);
        for what in [Use::Talk, Use::Picture] {
            assert_eq!(code(&with("ready"), what), None);
            assert_eq!(code(&with("signedOut"), what), Some("chatgpt_signed_out"));
            assert_eq!(code(&with("off"), what), Some("chatgpt_off"));
            assert_eq!(code(&with("missing"), what), Some("chatgpt_off"));
            assert_eq!(code(&with("dreaming"), what), Some("chatgpt_unavailable"));
        }
        let mut has = with("ready");
        has.chatgpt.images = Some(false);
        assert_eq!(code(&has, Use::Talk), None);
        assert_eq!(code(&has, Use::Picture), Some("no_pictures"));
        has.chatgpt.used_up = true;
        let (code, why) = cannot("Studio", &has, Use::Talk).unwrap();
        assert_eq!(code, "chatgpt_limit");
        assert!(why.starts_with("ChatGPT on Studio has used up"), "{why}");
        assert!(
            why.contains("the Accounts page there says until when"),
            "{why}"
        );
        has.chatgpt.used_up_until = Some(now_ms() + 2 * 3_600_000 + 5_000);
        let (_, why) = cannot("Studio", &has, Use::Role).unwrap();
        assert!(why.contains("its plan until "), "{why}");
        assert!(why.ends_with("(in 2 h)."), "{why}");
        // Over meanwhile, and that computer has not said so yet.
        has.chatgpt.used_up_until = Some(now_ms() - 5_000);
        let (_, why) = cannot("Studio", &has, Use::Talk).unwrap();
        assert!(why.contains("its plan for now"), "{why}");
    }

    #[test]
    fn what_was_brought_is_kept_a_week() {
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join(BROUGHT);
        let of = |c: &str| kept.join("machine").join(c);
        let png = b"\x89PNG\r\n\x1a\n";
        let new = keep(&of("today"), "exec-1-0", png).unwrap();
        let old = keep(&of("then"), "exec-2-0", png).unwrap();
        assert!(new.ends_with("exec-1-0.png"));
        // Words are no picture, whatever they came as.
        assert_eq!(keep(&of("today"), "exec-3-0", b"<html>"), None);
        let then = std::time::SystemTime::now() - BROUGHT_FOR * 2;
        let f = std::fs::File::options().write(true).open(&old).unwrap();
        f.set_modified(then).unwrap();
        forget_old(&kept);
        assert!(std::path::Path::new(&new).is_file());
        assert!(!of("then").exists());
    }
}
