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
use crate::claude::uievents::sniff_image;
use crate::machines::grants::Grant;
use crate::machines::resources::{peers, Resources};
use crate::machines::store::PeerRecord;
use crate::machines::work::roles;
use crate::machines::{self as m};
use crate::mcp::sessions::target::{self, Place};
use crate::mcp::ToolError;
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
        return because(
            "chatgpt_limit",
            "has used up its plan for now: the Accounts page there says until when.",
        );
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

/// Where ChatGPT is used from here for `what`: at `asked` when somebody
/// named a computer, else here, else the paired computer whose plan has the
/// most left. Or why nowhere, in words for the session that asks.
pub(crate) async fn find(
    state: &AppState,
    asked: Option<Place>,
    what: Use,
) -> Result<Place, ToolError> {
    match asked {
        Some(Place::Peer { id, name }) => return there(state, id, name, what).await,
        Some(Place::Here) => return here(state, what).await.map(|()| Place::Here),
        None => {}
    }
    let why = match here(state, what).await {
        Ok(()) => return Ok(Place::Here),
        Err(e) => e,
    };
    let known = peers::all(state, KNOWN_FOR).await;
    let all = state.machines.store_read(|f| f.peers.clone());
    let mut can: Vec<(f64, &PeerRecord)> = all
        .iter()
        .filter(|p| not_allowed(state, p, what).is_none())
        .filter_map(|p| {
            let c = known.machines.iter().find(|c| c.machine == p.id)?;
            let has = c.has.as_ref().filter(|_| c.silent.is_none())?;
            cannot("", has, what).is_none().then(|| (fill(has), p))
        })
        .collect();
    can.sort_by(|a, b| a.0.total_cmp(&b.0));
    match can.first() {
        Some((_, p)) => Ok(Place::Peer {
            id: p.id.clone(),
            name: p.display_name().to_string(),
        }),
        // Nowhere: what this computer's own lacks, and that the others were
        // asked.
        None if all.is_empty() => Err(why),
        None => Err(ToolError::new(
            why.code,
            format!(
                "{} No paired computer that lets this one drive its sessions has a ChatGPT that \
                 is ready now either.",
                why.message
            ),
        )),
    }
}

/// Whether a role of a team started here could be ChatGPT's (`RoleDef::
/// prefers`): one is ready here, or on a paired computer that runs roles for
/// this one. One whose plan is used up for now counts too: its roles wait
/// for it.
pub(crate) async fn for_roles(state: &AppState) -> bool {
    let has_it = |has: &Resources| match cannot("", has, Use::Role) {
        None => true,
        Some((code, _)) => code == "chatgpt_limit",
    };
    if state.chatgpt.is_on() && has_it(&m::resources::here(state).await) {
        return true;
    }
    let known = peers::all(state, KNOWN_FOR).await;
    let all = state.machines.store_read(|f| f.peers.clone());
    let mut can = all
        .iter()
        .filter(|p| not_allowed(state, p, Use::Role).is_none());
    can.any(|p| {
        let c = known.machines.iter().find(|c| c.machine == p.id);
        let has = c.and_then(|c| c.has.as_ref().filter(|_| c.silent.is_none()));
        has.is_some_and(|h| has_it(h))
    })
}

/// This computer's own.
async fn here(state: &AppState, what: Use) -> Result<(), ToolError> {
    if what == Use::Role {
        // A team asks every few seconds.
        let why = why_not_here(state).await;
        return why.map_or(Ok(()), |why| {
            Err(ToolError::new("chatgpt_unavailable", why))
        });
    }
    let name = m::this_name(state);
    if !state.chatgpt.is_on() {
        return Err(off(&name));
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
        // Codex does not say: trying does.
        Some(("chatgpt_unavailable" | "chatgpt_off", _)) | None => Ok(()),
        Some((code, why)) => Err(ToolError::new(code, why)),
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
    let shown = body.references.len();
    let words = crate::server::auth::sha256_hex(&body.prompt);
    let made = draw::draw(
        &state,
        draw::Ask {
            prompt: body.prompt,
            references: body.references,
        },
    )
    .await;
    m::audit_detail(
        &state,
        "chatgpt.picture",
        &machine,
        &m::peer_name(&state, &machine),
        json!({
            "promptSha256": words,
            "references": shown,
            "made": made.is_ok(),
            "error": made.as_ref().err().map(|e| e.code.clone()),
        }),
    );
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
