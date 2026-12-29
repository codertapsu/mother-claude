//! Owned-session control facade (design §5.1, §10 B3).
//!
//! Every route that drives an owned session goes through these functions; the
//! machinery (Path B stream-json control protocol, Path A sidecar) lives in
//! `claude/control.rs`. This layer adds the policy:
//!
//! * **Launch rules.** Path B always gets an explicit `--permission-mode`
//!   (omitted ⇒ `default`; a mode is never inherited on resume or fork).
//!   Bypass-class modes and `--allow-dangerously-skip-permissions` need a
//!   caller allowed dangerous actions; if a session still comes up in
//!   bypassPermissions for a caller without that right, it is stopped.
//! * **Trusted working directories.** Headless runs show no trust dialog, so
//!   an untrusted repo's hooks and `.mcp.json` would run at spawn. Callers
//!   other than the desktop may only spawn/continue in a directory the user
//!   already trusted (`~/.claude.json` `hasTrustDialogAccepted`, inherited
//!   from a parent, or one with transcripts under `projects/`).
//! * **Takeover = fork when live elsewhere.** Continuing a session that
//!   another process holds forks it under a new id (`--resume <id>
//!   --fork-session --session-id <new>`); an ended one resumes in place.
//! * **Images:** ≤ 10 per message, ≤ 5 MB decoded each, png/jpeg/gif/webp
//!   verified by magic bytes.
//! * **Background sessions** are driven by their SHORT job id only.
//! * **Session settings** change through control requests only —
//!   `apply_flag_settings {effortLevel, ultracode}` (a session-only flag
//!   layer; ultracode rides along with an effort change) and
//!   `set_max_thinking_tokens` — never a slash command (`/effort` persists to
//!   the user's settings). What the CLI then applies is read back with
//!   `get_settings` and overlaid on the summary ([`overlay_settings`]).
//! * CLI `error` replies become `422 cli_error` with the CLI's message.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::control::{
    self, ControlError, Driver, OwnedLive, OwnedThinking, SpawnOptions, REQUEST_TIMEOUT,
    THINKING_ON_BUDGET,
};
use super::model::{
    AgentInfo, BackgroundTask, CommandInfo, ControlChannel, Delivery, EffortSource, ImageInput,
    MessageReceipt, ModelInfo, QueuedMessage, SessionStatus, SessionSummary, ThinkingInfo,
    ThinkingMode, ThinkingSource, UltracodeSource, UltracodeState,
};
use crate::mcp::sessions::Gone;
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws;
use crate::state::AppState;

/// Effort levels the CLI accepts.
pub const EFFORT_LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Permission modes a spawn/continue/mode change may request.
pub const PERMISSION_MODES: [&str; 6] = [
    "default",
    "acceptEdits",
    "plan",
    "auto",
    "bypassPermissions",
    "dontAsk",
];

/// Modes any caller may launch or switch to (the rest are dangerous).
pub const SAFE_MODES: [&str; 4] = ["default", "acceptEdits", "plan", "auto"];

/// Image limits for messages and spawns.
pub const MAX_IMAGES: usize = 10;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

/// Longest message text accepted for an owned session.
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// `POST /api/sessions` body.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpawnRequest {
    pub cwd: String,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    /// Legacy `"on"`/`"off"` thinking override.
    pub thinking: Option<String>,
    pub images: Vec<ImageInput>,
    /// The account to run under (default: the project's, else the default
    /// for new sessions; docs/ACCOUNTS.md §5.4).
    pub account: Option<String>,
    /// `chatgpt`: a ChatGPT conversation instead (docs/CHATGPT.md); the
    /// Claude settings above are then not looked at.
    pub assistant: Option<super::model::Assistant>,
    /// What a ChatGPT conversation may do.
    pub access: Option<super::model::Access>,
}

/// `POST /api/sessions/{id}/continue` body.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContinueRequest {
    pub fork: Option<bool>,
    pub prompt: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    pub thinking: Option<String>,
    /// Images on the first message of the continued session.
    pub images: Vec<ImageInput>,
    /// Continue under this account ("continue on B"): another account than
    /// the session's always forks (docs/ACCOUNTS.md §5.4).
    pub account: Option<String>,
    /// The folder on this machine to continue it in, when its recorded one
    /// is another machine's or gone (the user's answer to `folder_elsewhere`).
    pub folder: Option<String>,
}

/// Who is asking, for the launch policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Caller {
    /// May use dangerous actions (L): bypass modes, the bypass flag.
    pub may_dangerous: bool,
    /// The desktop itself (D): free working directories.
    pub desktop: bool,
}

impl Caller {
    pub fn of(ctx: &ClientContext) -> Self {
        Self {
            may_dangerous: ctx.may_dangerous(),
            desktop: ctx.is_desktop(),
        }
    }
}

/// Whether a permission mode removes the human from the loop (bypass-class ⇒
/// the caller needs `ClientContext::may_dangerous`).
pub fn is_dangerous_mode(mode: Option<&str>) -> bool {
    mode.is_some_and(|m| crate::pending::UNGATED_MODES.contains(&m))
}

/// Reject unknown effort / thinking / permission-mode values.
pub fn validate_launch(
    effort: Option<&str>,
    thinking: Option<&str>,
    permission_mode: Option<&str>,
) -> ApiResult<()> {
    if let Some(e) = effort {
        if !EFFORT_LEVELS.contains(&e) {
            return Err(ApiError::unprocessable(
                "invalid_effort",
                format!("Unknown effort level {e:?} (expected one of {EFFORT_LEVELS:?})."),
            ));
        }
    }
    if let Some(t) = thinking {
        if t != "on" && t != "off" {
            return Err(ApiError::unprocessable(
                "invalid_thinking",
                format!("Unknown thinking value {t:?} (expected \"on\" or \"off\")."),
            ));
        }
    }
    if let Some(m) = permission_mode {
        if !PERMISSION_MODES.contains(&m) {
            return Err(ApiError::unprocessable(
                "invalid_permission_mode",
                format!("Unknown permission mode {m:?} (expected one of {PERMISSION_MODES:?})."),
            ));
        }
    }
    Ok(())
}

/// A model name that is safe as a CLI argument: `opus`, `claude-opus-5-5`,
/// `claude-sonnet-5[1m]`, `us.anthropic.claude-…:0`, ….
pub fn validate_model(model: &str) -> ApiResult<String> {
    let m = model.trim();
    let ok = !m.is_empty()
        && m.len() <= 128
        && !m.starts_with('-')
        && m.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/' | '[' | ']' | '@')
        });
    if ok {
        Ok(m.to_string())
    } else {
        Err(ApiError::unprocessable("invalid_model", "Name a model."))
    }
}

/// A canonical lowercase UUID (session ids, message ids).
pub fn is_uuid(id: &str) -> bool {
    super::ids::is_uuid(id)
}

/// A task / agent / tool-use id: `^[A-Za-z0-9_-]{1,80}$`.
pub fn is_simple_id(id: &str) -> bool {
    super::ids::is_simple_id(id)
}

/// Validate images: count, type, base64, size, magic bytes. A `data:` URL
/// prefix is tolerated and stripped.
pub fn validate_images(images: &[ImageInput]) -> ApiResult<Vec<ImageInput>> {
    if images.len() > MAX_IMAGES {
        return Err(ApiError::unprocessable(
            "too_many_images",
            format!("At most {MAX_IMAGES} images per message."),
        ));
    }
    images
        .iter()
        .enumerate()
        .map(|(i, img)| {
            let media_type = img.media_type.trim().to_ascii_lowercase();
            if !IMAGE_TYPES.contains(&media_type.as_str()) {
                return Err(ApiError::unprocessable(
                    "unsupported_image_type",
                    format!("Image {i}: {media_type:?} is not png, jpeg, gif or webp."),
                ));
            }
            let data = img
                .data
                .split_once(";base64,")
                .map(|(_, d)| d)
                .unwrap_or(&img.data);
            let data: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            if data.len() > MAX_IMAGE_BYTES / 3 * 4 + 8 {
                return Err(ApiError::unprocessable(
                    "image_too_large",
                    format!("Image {i} is larger than 5 MB."),
                ));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(&data)
                .map_err(|_| {
                    ApiError::unprocessable("invalid_image", format!("Image {i} is not base64."))
                })?;
            if bytes.len() > MAX_IMAGE_BYTES {
                return Err(ApiError::unprocessable(
                    "image_too_large",
                    format!("Image {i} is larger than 5 MB."),
                ));
            }
            if sniff_image(&bytes) != Some(media_type.as_str()) {
                return Err(ApiError::unprocessable(
                    "invalid_image",
                    format!("Image {i} is not a valid {media_type}."),
                ));
            }
            Ok(ImageInput { media_type, data })
        })
        .collect()
}

/// The image type the magic bytes say.
pub fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Owned by Mother Claude in any way — a Path A/B control handle, or an HTTP
/// bridge conversation (the hook short-circuit uses this). Sync.
pub fn is_owned(state: &AppState, id: &str) -> bool {
    state.control.is_owned(id)
}

/// Mother Claude holds a live control handle (Path A or B) for `id`.
pub fn has_handle(state: &AppState, id: &str) -> bool {
    state.control.controls(id)
}

/// What the control protocol reported about an owned session (model, mode,
/// activity, queue, tasks, …). The data layer overlays this on summaries.
pub fn live_state(state: &AppState, id: &str) -> Option<OwnedLive> {
    state.control.state(id)
}

/// Queued (not yet answered) messages of an owned session.
pub fn queued(state: &AppState, id: &str) -> Vec<QueuedMessage> {
    live_state(state, id).map(|l| l.queued).unwrap_or_default()
}

/// Subagents and background tasks an owned session reported.
pub fn tasks(state: &AppState, id: &str) -> (Vec<AgentInfo>, Vec<BackgroundTask>) {
    live_state(state, id)
        .map(|l| (l.agents_of(id), l.background_tasks()))
        .unwrap_or_default()
}

/// Apply what the control protocol knows to a summary built from disk (the
/// data layer calls this so a refresh never overwrites live owned state).
pub fn overlay(state: &AppState, summary: &mut SessionSummary) {
    let Some(live) = live_state(state, &summary.id) else {
        return;
    };
    let always_thinking = super::settings::always_thinking_enabled(
        &super::summaries::session_home(state, &summary.id),
    );
    overlay_settings(summary, &live, always_thinking);
    let work = control::stream_work(&live);
    if let Some(mode) = live.permission_mode {
        summary.permission_mode = Some(mode);
    }
    if let Some(model) = live.model {
        if summary.model.as_ref().map(|m| m.id.as_str()) != Some(model.as_str()) {
            summary.model = Some(ModelInfo {
                id: model.clone(),
                label: model,
                context_window: None,
            });
        }
    }
    summary.queued = summary.queued.max(live.queued.len() as u32);
    if live.last_error.is_some() && summary.last_error.is_none() {
        summary.last_error = live.last_error;
    }
    if !summary.pending.iter().any(|p| p.answerable) && live.started {
        // Between turns the stream says only "idle": what resumes the
        // session (`activity::between_turns`) stays, and background work
        // the stream reports resumes it before the files show it.
        if summary.status == SessionStatus::Idle && !live.turn_active && work.any() {
            let inputs = super::activity::Inputs {
                background: Some(&work),
                ..Default::default()
            };
            if let Some(a) = super::activity::between_turns(&inputs, live.activity.since) {
                summary.status = SessionStatus::Background;
                summary.activity = a;
            }
        } else if summary.status != SessionStatus::Background {
            summary.activity = live.activity;
        }
    }
}

/// The model an owned session runs: what `get_settings` resolved (unless a
/// model change is not confirmed yet), else the stream's report or what we
/// switched to, else the summary's.
fn current_model<'a>(summary: &'a SessionSummary, live: &'a OwnedLive) -> Option<&'a str> {
    live.applied_model()
        .and_then(|a| a.model.as_deref())
        .or(live.model.as_deref())
        .or(live.applied.as_ref().and_then(|a| a.model.as_deref()))
        .or(summary.model.as_ref().map(|m| m.id.as_str()))
}

/// Effort, ultracode, thinking, fast mode and the matching switches of an
/// owned session, from what its control protocol reported (design2 §1):
///
/// * effort: `get_settings.applied.effort` — a null there means the model
///   has no effort levels (effort absent, source `applied`); until the CLI
///   confirms a change, what we requested; else the transcript's (already
///   set);
/// * ultracode: `applied.ultracode` ⇒ on, requested but not available ⇒
///   unavailable, else off; a switch not confirmed yet shows as `requested`;
/// * thinking: what we set (spawn option or switch) — adaptive on
///   adaptive-capable models, else on with the budget — or the CLI default;
/// * fast: `fast_mode_state == "on"`;
/// * the ultracode switch whenever it has something to do: the CLI can run
///   it, or it is requested (so it can be withdrawn).
pub fn overlay_settings(
    summary: &mut SessionSummary,
    live: &OwnedLive,
    always_thinking: Option<bool>,
) {
    if let Some(a) = live.applied_effort() {
        summary.effort = a.effort.clone();
        summary.effort_source = Some(EffortSource::Applied);
    } else if let Some(e) = &live.effort {
        summary.effort = Some(e.clone());
        summary.effort_source = Some(EffortSource::Requested);
    } else if live.applied.is_some() {
        // A model change the CLI has not confirmed: its effort is unknown.
        summary.effort = None;
        summary.effort_source = None;
    }
    let ultracode = if let Some(a) = live.applied_ultracode() {
        Some((
            if a.ultracode {
                UltracodeState::On
            } else if a.ultracode_requested {
                UltracodeState::Unavailable
            } else {
                UltracodeState::Off
            },
            UltracodeSource::Applied,
        ))
    } else if let Some(on) = live.ultracode_request {
        let state = if on {
            UltracodeState::On
        } else {
            UltracodeState::Off
        };
        Some((state, UltracodeSource::Requested))
    } else {
        // A model change the CLI has not confirmed: the request stands, but
        // whether the new model can run it is not known yet.
        live.applied.as_ref().map(|a| {
            if a.ultracode_requested {
                (UltracodeState::On, UltracodeSource::Requested)
            } else {
                (UltracodeState::Off, UltracodeSource::Applied)
            }
        })
    };
    if let Some((state, source)) = ultracode {
        summary.ultracode = Some(state);
        summary.ultracode_source = Some(source);
        summary.ultracode_at = None;
        summary.ultracode_unknown = None;
        summary.ultracode_before = None;
        summary.ultracode_before_at = None;
    }
    let adaptive = current_model(summary, live).and_then(|m| {
        control::catalog_adaptive_thinking(&live.models, m)
            .or_else(|| super::pricing::supports_adaptive_thinking(m))
    });
    summary.thinking = match live.thinking {
        Some(OwnedThinking::Off) => Some(ThinkingInfo {
            mode: ThinkingMode::Off,
            source: ThinkingSource::Control,
            budget: None,
        }),
        Some(OwnedThinking::On(budget)) => Some(match adaptive {
            Some(true) => ThinkingInfo {
                mode: ThinkingMode::Adaptive,
                source: ThinkingSource::Control,
                budget: None,
            },
            _ => ThinkingInfo {
                mode: ThinkingMode::On,
                source: ThinkingSource::Control,
                budget: Some(budget),
            },
        }),
        None => super::summaries::default_thinking(always_thinking, adaptive),
    };
    if live.fast_mode_state.as_deref() == Some("on") {
        summary.fast = Some(true);
    }
    if summary.live && summary.control.channel == ControlChannel::Owned {
        let (ultracode, thinking) = super::caps::owned_switches(
            live.driver == Driver::Sidecar,
            live.ultracode_switchable(),
        );
        summary.control.set_ultracode = ultracode;
        summary.control.set_thinking = thinking;
    }
}

/// Publish an owned session's settings overlay on its summary now (after a
/// `get_settings` answer or a settings change).
pub async fn publish_settings(state: &AppState, id: &str) {
    let Some(live) = live_state(state, id) else {
        return;
    };
    let always_thinking =
        super::settings::always_thinking_enabled(&super::summaries::session_home(state, id));
    ws::patch_session(state, id, move |s| {
        overlay_settings(s, &live, always_thinking)
    })
    .await;
}

/// The effective permission mode of any session, for the "no unapproved
/// execution for callers without dangerous rights" gates: the owned
/// session's live mode, a bridge conversation's mode, else the data layer's
/// effective mode (hook / owned notes, transcript records, pidfile argv),
/// else the summary's.
pub async fn effective_permission_mode(state: &AppState, id: &str) -> Option<String> {
    if let Some(mode) = live_state(state, id).and_then(|l| l.permission_mode) {
        return Some(mode);
    }
    if let Some(t) = state.bridge.thread(id).await {
        return Some(t.permission_mode);
    }
    if let Some(mode) = super::summaries::effective_permission_mode(state, id) {
        return Some(mode);
    }
    state.find_session(id).await.and_then(|s| s.permission_mode)
}

/// Whether messages into session `id` run tools with nobody approving them.
/// Fails closed: any source saying bypassPermissions is enough — the owned
/// session's live mode, a bridge conversation's record, and every report
/// [`crate::server::hooks::reported_bypass`] weighs (hook state, the newest
/// hook / owned / transcript note, the transcript's latest record, the
/// summary). Bypass is sticky across sources on purpose: a bridge record
/// alone went stale when an approval switched the conversation to bypass, and
/// one forged hook report must never lower the gate.
pub async fn runs_unapproved(state: &AppState, id: &str) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let live = live_state(state, id).and_then(|l| l.permission_mode);
    let bridge = state.bridge.thread(id).await.map(|t| t.permission_mode);
    if [live, bridge].iter().flatten().any(|m| m == BYPASS) {
        return true;
    }
    let summary_mode = state.find_session(id).await.and_then(|s| s.permission_mode);
    crate::server::hooks::reported_bypass(state, id, summary_mode.as_deref()).unwrap_or(false)
}

/// The permission mode a launch runs in: always explicit; callers without
/// dangerous rights get `default|acceptEdits|plan|auto` only.
pub(crate) fn launch_mode(requested: Option<&str>, caller: Caller) -> ApiResult<String> {
    let mode = requested.unwrap_or("default").to_string();
    if !SAFE_MODES.contains(&mode.as_str()) && !caller.may_dangerous {
        return Err(ApiError::dangerous_blocked(
            "Starting a session without permission prompts is only possible from this \
             computer or a device allowed dangerous actions.",
        ));
    }
    Ok(mode)
}

/// "Continue on" a directory account: copy the conversation into its
/// directory first.
pub(crate) async fn copy_for_continue(
    state: &AppState,
    from: &str,
    to: &str,
    id: &str,
) -> ApiResult<()> {
    use crate::claude::transfer::ops::{self, ContinueCopyError};
    match ops::copy_for_continue(state, from, to, id).await {
        Ok(_) => Ok(()),
        Err(ContinueCopyError::ConsentRequired) => Err(ApiError::conflict(
            "copy_consent_required",
            "That account keeps its own directory: the conversation has to be copied there \
             first. Allow copies between these two accounts (on the desktop), then try again.",
        )
        .with("from", from.to_string())
        .with("to", to.to_string())),
        Err(ContinueCopyError::Transfer(e)) => {
            Err(crate::server::routes::transfers::transfer_error(e))
        }
    }
}

/// Map an account refusal onto the API envelope.
pub fn account_error(e: crate::claude::accounts::AccountError) -> ApiError {
    use crate::claude::accounts::AccountError as E;
    match &e {
        E::NotFound(_) => ApiError::unprocessable("unknown_account", e.to_string()),
        E::TokenMissing => ApiError::conflict(e.code(), e.to_string()),
        _ => ApiError::unprocessable(e.code(), e.to_string()),
    }
}

/// The account a launch in `cwd` runs under: the one asked for, else the
/// project's, else the default for new sessions — with its environment.
fn launch_account(
    state: &AppState,
    asked: Option<&str>,
    cwd: &str,
) -> ApiResult<(String, crate::claude::accounts::AccountEnv)> {
    let id = match asked.map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) => a.to_string(),
        None => state.accounts.account_for_cwd(cwd),
    };
    let env = state.accounts.env(&id).map_err(account_error)?;
    Ok((id, env))
}

/// The folder to continue a session in on this machine: the one the user
/// chose; else its recorded folder when that is a folder here; else the
/// folder a root (docs/PLAN-MACHINES.md §5.12) or a folder pair
/// (docs/BACKUP.md "Folder pairs") maps it to. Else `409 folder_elsewhere`
/// for the user to choose: a session another machine started whose folder
/// nothing maps, or one whose folder is gone from here. `--resume` finds its
/// transcript by its id wherever it was restored.
async fn folder_here(state: &AppState, recorded: &str, chosen: Option<&str>) -> ApiResult<String> {
    folder_here_from(state, None, recorded, chosen).await
}

/// [`folder_here`] for a folder that machine `from` recorded, when that is
/// known (a session another computer moved here): its roots and folder
/// pairs map it (`machines::roots::map_here`). Unknown, as for a session a
/// backup brought: the roots of any other machine, then the folder pairs.
pub async fn folder_here_from(
    state: &AppState,
    from: Option<&str>,
    recorded: &str,
    chosen: Option<&str>,
) -> ApiResult<String> {
    use crate::claude::paths::{self, PathForm};
    let here = PathForm::here();
    if let Some(c) = chosen.map(str::trim).filter(|c| !c.is_empty()) {
        // A full path of this machine (`~` as Claude Code expands it here);
        // `launch_cwd` checks the folder is there.
        return paths::expand_home(Path::new(c), crate::claude::user_home_dir().as_deref())
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|p| Path::new(p).is_absolute() && PathForm::of_path(p) == Some(here))
            .ok_or_else(|| ApiError::unprocessable("invalid_folder", paths::not_a_full_path(c)));
    }
    let Some(form) = PathForm::of_path(recorded) else {
        // Not a path anywhere: `launch_cwd` says what is wrong with it.
        return Ok(recorded.to_string());
    };
    if form == here && Path::new(recorded).is_dir() {
        return Ok(recorded.to_string());
    }
    let by_root = match from {
        Some(machine) => crate::machines::roots::map_here(state, machine, recorded),
        None => crate::machines::roots::map_here_from_any(state, recorded),
    };
    let by_pair = paths::map_here(recorded, &paths::local_pairs());
    for m in by_root.into_iter().chain(by_pair) {
        if PathForm::of_path(&m) == Some(here) && Path::new(&m).is_dir() {
            return Ok(m);
        }
    }
    Err(folder_elsewhere(state, recorded, form != here).await)
}

/// `409 folder_elsewhere`: where the conversation was, folders here that
/// look like it, and (for another machine's folder) the backups' machines of
/// that system, to pair the folders with.
async fn folder_elsewhere(state: &AppState, recorded: &str, other_machine: bool) -> ApiError {
    use crate::claude::paths::{self, PathForm};
    let mut known: Vec<String> = state
        .snapshot
        .read()
        .await
        .sessions
        .iter()
        .map(|s| s.cwd.clone())
        .collect();
    known.extend(crate::claude::settings::trusted_projects(&state.home));
    let home = crate::claude::user_home_dir();
    let recorded_owned = recorded.to_string();
    let suggestions = tokio::task::spawn_blocking(move || {
        paths::folder_candidates(&recorded_owned, home.as_deref(), &known)
    })
    .await
    .unwrap_or_default();
    let form = PathForm::of_path(recorded);
    let machines: Vec<Value> = if other_machine {
        let st = state.clone();
        let view = tokio::task::spawn_blocking(move || crate::claude::backup::ops::pairs_view(&st))
            .await
            .ok();
        view.map(|v| {
            v.machines
                .into_iter()
                .filter(|m| Some(&m.id) != v.machine.as_ref())
                .filter(|m| {
                    m.os.as_deref()
                        .is_none_or(|os| Some(PathForm::of_os(os)) == form)
                })
                .map(|m| json!({ "id": m.id, "name": m.name, "os": m.os }))
                .collect()
        })
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let noun = paths::machine_noun();
    let message = if other_machine {
        format!(
            "This conversation was started on another computer, in {recorded}. Choose the folder \
             it works in on this {noun}."
        )
    } else {
        format!(
            "{recorded} is not on this {noun} any more. Choose the folder this conversation works \
             in here."
        )
    };
    ApiError::conflict("folder_elsewhere", message)
        .with("recorded", recorded)
        .with("otherMachine", other_machine)
        .with("suggestions", json!(suggestions))
        .with("machines", json!(machines))
}

/// A spawn/continue working directory: absolute and existing; for callers
/// other than the desktop, one the user already trusted. Returned as given
/// (not canonicalized): `--resume` finds a transcript by the cwd it was
/// recorded under, which may go through a symlink.
/// Trust is read from the config directory of the account it runs under.
pub(crate) fn launch_cwd(
    home: &crate::claude::ClaudeHome,
    raw: &str,
    caller: Caller,
) -> ApiResult<String> {
    // Without a trailing separator (`\` too in a Windows path); a root keeps
    // its own.
    let raw = crate::claude::paths::trim_end_separators(raw.trim());
    if raw.is_empty() {
        return Err(ApiError::unprocessable("invalid_cwd", "`cwd` is required."));
    }
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(ApiError::unprocessable(
            "invalid_cwd",
            "`cwd` must be an absolute path.",
        ));
    }
    let canonical = crate::claude::paths::canonicalize(path)
        .ok()
        .filter(|p| p.is_dir())
        .ok_or_else(|| {
            ApiError::unprocessable("invalid_cwd", format!("{raw} is not a directory."))
        })?;
    if !caller.desktop && !is_trusted_cwd(home, path, &canonical) {
        return Err(ApiError::forbidden(
            "untrusted_cwd",
            format!(
                "Claude Code has not been trusted in this folder yet. Open it once on the {} \
                 (or start the session from the desktop) first.",
                crate::claude::paths::machine_noun()
            ),
        ));
    }
    Ok(raw.to_string())
}

/// Whether the user already trusted `path` (as given, or canonical) in the
/// config directory of `home`: the folder, or the project it is a copy of
/// (the desktop made it from what they trust there).
fn is_trusted_cwd(home: &crate::claude::ClaudeHome, path: &Path, canonical: &Path) -> bool {
    let claude_json = home.claude_json();
    let projects = home.projects_dir();
    let project = crate::orchestration::copies::counts_as(&canonical.to_string_lossy());
    [path, canonical, Path::new(&project)]
        .iter()
        .any(|p| trusted_in(&claude_json, &projects, p))
}

/// `~/.claude.json` `projects[<dir or an ancestor>].hasTrustDialogAccepted`,
/// or transcripts recorded for exactly this directory.
///
/// Never for a path with a `.` or `..` part: it names where it leads, not
/// the folders it passes through. `/work/trusted/../clone` is `/work/clone`,
/// and the walk up to an ancestor would meet `/work/trusted` on the way — a
/// folder nobody trusted would borrow its neighbour's trust, and run its
/// project hooks and `.mcp.json` unasked. Who takes such a path asks about
/// where it leads (its canonical form), as [`launch_cwd`] does.
pub fn trusted_in(claude_json: &Path, projects_dir: &Path, dir: &Path) -> bool {
    if crate::claude::paths::has_dot_segments(&dir.to_string_lossy()) {
        return false;
    }
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct Global {
        projects: std::collections::HashMap<String, Project>,
    }
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct Project {
        has_trust_dialog_accepted: Option<bool>,
    }
    let global: Global = std::fs::File::open(claude_json)
        .ok()
        .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok())
        .unwrap_or_default();
    let mut cur: Option<&Path> = Some(dir);
    while let Some(d) = cur {
        let key = d.to_string_lossy();
        // On Windows Claude Code keys the folder `C:/Users/me/app`.
        let found =
            crate::claude::paths::find_path(global.projects.keys().map(String::as_str), &key);
        if found
            .and_then(|k| global.projects.get(k))
            .and_then(|p| p.has_trust_dialog_accepted)
            == Some(true)
        {
            return true;
        }
        cur = d.parent();
    }
    transcripts_recorded_in(projects_dir, dir)
}

/// Transcripts scanned per directory by [`transcripts_recorded_in`].
const TRUST_SCAN_FILES: usize = 200;
/// Lines read per transcript while looking for its `cwd`.
const TRUST_SCAN_LINES: usize = 200;

/// Whether Claude Code recorded a session in EXACTLY `dir`: a transcript
/// under `projects/<encoded dir>` whose records name `cwd == dir`. The
/// encoded name alone is not enough — `/x/app.v2`, `/x/app_v2` and
/// `/x/app v2` all encode like `/x/app-v2`, and trusting a freshly cloned
/// look-alike would run its project hooks and `.mcp.json` unasked.
pub fn transcripts_recorded_in(projects_dir: &Path, dir: &Path) -> bool {
    use std::io::BufRead as _;
    let wanted = dir.to_string_lossy();
    let wanted = crate::claude::paths::trim_end_separators(&wanted);
    let recorded = projects_dir.join(crate::claude::encode_cwd(wanted));
    let Ok(entries) = std::fs::read_dir(recorded) else {
        return false;
    };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .take(TRUST_SCAN_FILES)
        .any(|e| {
            let Ok(file) = std::fs::File::open(e.path()) else {
                return false;
            };
            // The first record that names a cwd decides for this file.
            std::io::BufReader::new(file)
                .lines()
                .take(TRUST_SCAN_LINES)
                .map_while(Result::ok)
                .find_map(|line| {
                    let v: serde_json::Value = serde_json::from_str(&line).ok()?;
                    // A Windows folder in any case, with either separator.
                    v.get("cwd")?
                        .as_str()
                        .map(|c| crate::claude::paths::same_path(c, wanted))
                })
                .unwrap_or(false)
        })
}

pub(crate) fn spawn_error(e: anyhow::Error) -> ApiError {
    // It lives on another computer, or is moving there (D1).
    if let Some(refusal) = e.downcast_ref::<crate::machines::lease::LeaseRefusal>() {
        return refusal.api_error();
    }
    let msg = format!("{e:#}");
    if msg.contains("already controlled") {
        ApiError::conflict("already_owned", msg)
    } else {
        ApiError::unprocessable("spawn_failed", msg)
    }
}

/// Map a control failure onto the API error envelope (CLI refusals are 422
/// with the CLI's own message and `errorCode`).
pub fn control_error(e: ControlError) -> ApiError {
    match e {
        ControlError::Cli(cli) => {
            let mut err = ApiError::unprocessable("cli_error", cli.message);
            if let Some(code) = cli.code {
                err = err.with("errorCode", code);
            }
            err
        }
        ControlError::Timeout(_) => ApiError::new(
            axum::http::StatusCode::GATEWAY_TIMEOUT,
            "cli_timeout",
            e.to_string(),
        ),
        ControlError::NotSupported(msg) => ApiError::conflict("not_supported", msg),
        ControlError::Switching => switching_account(),
        ControlError::Restarting => session_restarting(),
        ControlError::NotOwned(_) | ControlError::Closed | ControlError::Io(_) => {
            ApiError::conflict("owned_session_unavailable", e.to_string())
        }
    }
}

/// `409 switching_account`: the session is going on under another account
/// right now (docs/ACCOUNTS.md §15.1) — stopped, maybe moving, about to be
/// resumed — so nothing reaches it until that is done.
pub fn switching_account() -> ApiError {
    ApiError::conflict(
        "switching_account",
        "This session is switching to another account. Try again in a moment.",
    )
}

/// `409 session_restarting`: the session is being started again with other
/// settings right now (`claude::switch::Restart`: a role taken, bypass
/// permissions made available) — stopped, about to be resumed — so nothing
/// reaches it until that is done.
pub fn session_restarting() -> ApiError {
    ApiError::conflict(
        "session_restarting",
        "This session is restarting with other settings. Try again in a moment.",
    )
}

/// Spawn a new owned session as a caller without dangerous rights and with
/// desktop-level cwd freedom. Routes use [`spawn_as`].
pub async fn spawn(state: &AppState, req: SpawnRequest) -> ApiResult<String> {
    spawn_as(
        state,
        Caller {
            may_dangerous: false,
            desktop: true,
        },
        req,
    )
    .await
}

/// Spawn a new owned session on behalf of `caller`; returns its id.
pub async fn spawn_as(state: &AppState, caller: Caller, req: SpawnRequest) -> ApiResult<String> {
    validate_launch(
        req.effort.as_deref(),
        req.thinking.as_deref(),
        req.permission_mode.as_deref(),
    )?;
    let mode = launch_mode(req.permission_mode.as_deref(), caller)?;
    let (account, account_env) = launch_account(state, req.account.as_deref(), req.cwd.trim())?;
    let home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let cwd = launch_cwd(&home, &req.cwd, caller)?;
    let model = req.model.as_deref().map(validate_model).transpose()?;
    let images = validate_images(&req.images)?;
    let prompt = req.prompt.unwrap_or_default();
    if prompt.len() > MAX_TEXT_BYTES {
        return Err(ApiError::unprocessable(
            "message_too_long",
            "The prompt is too long.",
        ));
    }
    // Text or images: the first message it gets ([`ControlRegistry::spawn`]).
    let message = !prompt.trim().is_empty() || !images.is_empty();
    let opts = SpawnOptions {
        cwd,
        prompt,
        model,
        effort: req.effort,
        thinking: req.thinking,
        permission_mode: Some(mode),
        images,
        allow_bypass: caller.may_dangerous,
        caller_may_dangerous: caller.may_dangerous,
        account: Some(account),
        account_env,
        ..Default::default()
    };
    let id = state
        .control
        .spawn(state, opts)
        .await
        .map_err(spawn_error)?;
    // Someone started it: a usage pause leaves it alone.
    crate::claude::usage_guard::note_started(state, &id, message);
    Ok(id)
}

/// A message (or a continue's prompt) too long to carry what a pause held
/// for the session ([`crate::claude::usage_guard::went_on`]): nothing is
/// sent, and the pause keeps holding it.
pub fn too_long_with_held() -> ApiError {
    ApiError::unprocessable(
        "message_too_long",
        "This message is too long to go together with what the pause held for this session: \
         resume the session first, then send it.",
    )
}

/// How long a launch whose first message must not be lost waits for Claude
/// Code to take it ([`took_first_message`]).
pub const FIRST_MESSAGE_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

/// What became of a launch whose process ended before it took its first
/// message.
pub const ENDED_AT_START: &str = "Claude Code ended before it took the message.";

/// Whether the session just launched as `id` took its first message: it has
/// once Claude Code starts on it (`system/init`), not when its process ends
/// first (a resume it refused, a crash at startup; the reaper's notice says
/// why). Still starting after `within`: taken — the message waits in its
/// input, and a process that ends later says so itself.
pub async fn took_first_message(
    state: &AppState,
    id: &str,
    within: std::time::Duration,
) -> ApiResult<()> {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        match live_state(state, id) {
            Some(l) if l.started => return Ok(()),
            Some(l) if l.activity.kind != super::model::ActivityKind::Ended => {}
            _ => return Err(ApiError::unprocessable("spawn_failed", ENDED_AT_START)),
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Continue session `id` as an owned session; returns the (possibly new) id.
/// Uses the conservative caller of [`spawn`]; routes use [`continue_as`].
pub async fn continue_session(
    state: &AppState,
    id: &str,
    cwd: &str,
    req: ContinueRequest,
) -> ApiResult<String> {
    continue_as(
        state,
        Caller {
            may_dangerous: false,
            desktop: true,
        },
        id,
        cwd,
        req,
    )
    .await
}

/// Whether another process holds session `id` right now.
pub(crate) async fn live_elsewhere(state: &AppState, id: &str) -> bool {
    if state.live.get(id).is_some() {
        return true;
    }
    state.find_session(id).await.is_some_and(|s| s.live)
}

/// Whether a conversation is an API server's client's
/// (`bridge::claude_api`), also between its requests, when no process has it
/// open: that client goes on in it, and may delete it for good.
pub(crate) async fn is_an_api_clients(state: &AppState, id: &str) -> bool {
    let (st, id) = (state.clone(), id.to_string());
    tokio::task::spawn_blocking(move || crate::bridge::claude_api::admin::find(&st, &id).is_some())
        .await
        .unwrap_or(false)
}

/// Continue session `id` (running in `cwd`) on behalf of `caller`: fork when
/// asked, when it is live in another process or an API server's client's
/// (docs/CLAUDE-API.md: nothing else writes into one), else resume in place.
pub async fn continue_as(
    state: &AppState,
    caller: Caller,
    id: &str,
    cwd: &str,
    req: ContinueRequest,
) -> ApiResult<String> {
    if !is_uuid(id) {
        return Err(ApiError::unprocessable(
            "invalid_session_id",
            "Only Claude Code sessions (UUID ids) can be continued.",
        ));
    }
    // Between its stop and its resume under another account, or with other
    // settings, nothing holds it, and continuing it then would make two
    // writers.
    if let Some(e) = state.control.switches.holding(id) {
        return Err(e);
    }
    // Nor while it lives on another computer, or is moving there — unless
    // it is forked (a copy writes only its new id).
    if !req.fork.unwrap_or(false) {
        crate::machines::lease::require_here(state, id)?;
    }
    // The session's own account; one that ran with a token no account holds
    // is the Default's for every decision below (its chip says otherwise).
    let shown = crate::claude::summaries::session_account(state, id);
    let source = crate::claude::summaries::acting_account(state, id);
    // "Continue on B" forks, so it may start from a conversation Mother Claude
    // drives right now (the usual case: it stopped at A's limit); the original
    // keeps running as it was. Continuing on the same account is a message.
    let other_account = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .is_some_and(|a| a != source);
    if !other_account && (has_handle(state, id) || state.bridge.thread(id).await.is_some()) {
        return Err(ApiError::conflict(
            "already_owned",
            "This session is already driven by Mother Claude.",
        ));
    }
    validate_launch(
        req.effort.as_deref(),
        req.thinking.as_deref(),
        req.permission_mode.as_deref(),
    )?;
    // Where it continues on this machine (the account below follows it).
    let here = folder_here(state, cwd, req.folder.as_deref()).await?;
    let cwd = here.as_str();
    // Never inherit a mode on resume or fork: always explicit.
    let mode = launch_mode(req.permission_mode.as_deref(), caller)?;
    // The session's own account unless another one is asked for ("continue
    // on B"), which always forks: the original stays as it was. One that ran
    // with a token no account holds (or under a removed account) continues
    // under the project's account (or the default) unless one is named.
    let fallback = if shown == source && state.accounts.is_usable(&source) {
        source.clone()
    } else {
        state.accounts.account_for_cwd(cwd)
    };
    let target = req
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .unwrap_or(&fallback)
        .to_string();
    let (account, account_env) = launch_account(state, Some(&target), cwd)?;
    let source_home = state.accounts.home(&source);
    let target_home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let same_dir = source_home
        .as_ref()
        .is_none_or(|h| h.base() == target_home.base());
    // The cwd is checked before anything is copied.
    let cwd = launch_cwd(&target_home, cwd, caller)?;
    if !same_dir {
        // A directory account keeps its own data: the conversation is copied
        // there first (once the desktop allowed copies between the two),
        // then forked under it (docs/ACCOUNTS.md P3.3).
        copy_for_continue(state, &source, &account, id).await?;
    }
    let model = req.model.as_deref().map(validate_model).transpose()?;
    let images = validate_images(&req.images)?;
    let fork = req.fork.unwrap_or(false)
        || account != source
        || live_elsewhere(state, id).await
        || is_an_api_clients(state, id).await;
    let mut prompt = req.prompt.unwrap_or_default();
    if prompt.len() > MAX_TEXT_BYTES {
        return Err(ApiError::unprocessable(
            "message_too_long",
            "The prompt is too long.",
        ));
    }
    // Text or images: the first message it gets ([`ControlRegistry::spawn`]).
    let message = !prompt.trim().is_empty() || !images.is_empty();
    // Going on with a session a pause holds, with a message: the prompt says
    // what the pause stopped and carries the messages it held, as a message
    // to it would (`usage_guard::note_message`). A fork leaves them with the
    // original; a continue without a message leaves the pause holding it.
    let noted = if message && !fork {
        crate::claude::usage_guard::went_on(state, id)
    } else {
        None
    };
    if let Some(note) = &noted {
        if note.len() + 2 + prompt.len() > MAX_TEXT_BYTES {
            return Err(too_long_with_held());
        }
        prompt = format!("{note}\n\n{prompt}");
    }
    let opts = SpawnOptions {
        cwd,
        prompt,
        model,
        effort: req.effort,
        thinking: req.thinking,
        permission_mode: Some(mode),
        resume: Some(id.to_string()),
        fork,
        session_id: fork.then(|| uuid::Uuid::new_v4().to_string()),
        images,
        allow_bypass: caller.may_dangerous,
        caller_may_dangerous: caller.may_dangerous,
        account: Some(account),
        account_env,
        ..Default::default()
    };
    // Its turn is left alone from its start — the pauses let go of it only
    // once the message is in (below).
    let mark = if message && !fork {
        crate::claude::usage_guard::mark_message(state, id)
    } else {
        None
    };
    let new_id = match state.control.spawn(state, opts).await {
        Ok(new_id) => new_id,
        Err(e) => {
            crate::claude::usage_guard::unmark_message(state, id, mark);
            return Err(spawn_error(e));
        }
    };
    // What a pause held goes only with a message Claude Code took: one
    // whose process ends first leaves the pause holding everything.
    if noted.is_some() {
        if let Err(e) = took_first_message(state, &new_id, FIRST_MESSAGE_WAIT).await {
            crate::claude::usage_guard::unmark_message(state, id, mark);
            return Err(e);
        }
    }
    // Someone continued it: a usage pause leaves it alone (a pause by hand
    // only with a message). A message goes on with it, as one sent to it
    // does: the pauses let go of it (what they held went with it).
    crate::claude::usage_guard::note_started(state, &new_id, message);
    if message && !fork {
        crate::claude::usage_guard::note_message(state, id).await;
    }
    Ok(new_id)
}

/// [`send`] for a caller: a message a caller without the dangerous right
/// queues behind a running turn is remembered, so it can be taken back
/// before the session switches to a mode without approvals ([`set_mode`]).
pub async fn send_as(
    state: &AppState,
    may_dangerous: bool,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    // The first message after a take-over says what stopped with the old
    // process (`claude::takeover`).
    let noted = crate::claude::takeover::take_note(id)
        .map(|what| crate::claude::takeover::first_message(text, Some(&what)));
    let receipt = send(state, id, noted.as_deref().unwrap_or(text), images).await?;
    if !may_dangerous && receipt.delivery == Delivery::Queued {
        let mid = receipt.message_id.clone();
        state.control.update(id, move |l| {
            l.restricted_queued
                .retain(|q| l.queued.iter().any(|m| &m.id == q));
            l.restricted_queued.push(mid);
        });
    }
    Ok(receipt)
}

/// Send a user message (text + images) to an owned session. Returns the
/// delivery and the message id (cancel a queued one with [`cancel_queued`]).
pub async fn send(
    state: &AppState,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(ApiError::unprocessable(
            "message_too_long",
            "The message is too long.",
        ));
    }
    let images = validate_images(images)?;
    let over = || state.mcp.turns().count(id);
    let (message_id, delivery, after) = state
        .control
        .send_user(id, text, &images, over)
        .await
        .map_err(control_error)?;
    let queued = queued(state, id).len() as u32;
    ws::patch_session(state, id, |s| s.queued = queued).await;
    // A task another computer handed over runs again.
    crate::machines::work::tasks::turn_started(state, id);
    Ok(MessageReceipt {
        delivery,
        message_id,
        after: Some(after),
        session: None,
    })
}

/// Send a user message to an owned session (delivery only).
pub async fn send_message(
    state: &AppState,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<Delivery> {
    send(state, id, text, images).await.map(|r| r.delivery)
}

async fn request(state: &AppState, id: &str, request: Value) -> ApiResult<Value> {
    state
        .control
        .request(id, request, REQUEST_TIMEOUT)
        .await
        .map_err(control_error)
}

/// Interrupt the current turn (`interrupt`). Messages still queued behind it
/// keep their place (the CLI answers them next).
pub async fn interrupt(state: &AppState, id: &str) -> ApiResult<()> {
    request(state, id, json!({ "subtype": "interrupt" })).await?;
    Ok(())
}

/// What Send now did, as the CLI says (`send_now` of its answer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SendNow {
    /// It stopped the running turn: the message runs now.
    Stopped,
    /// The message is on its way in without a stop (the turn takes it at
    /// once, or no turn runs), or the CLI is making way for it.
    Delivering,
    /// Claude already had it: nothing was done.
    NothingWaiting,
}

/// Send now on a message waiting behind the running turn (`interrupt` with
/// `send_now`, the terminal's send-now key; CLI capability
/// `interrupt_send_now_v1`): the turn makes way for it at once — the CLI
/// moves what the turn waits on to the background, or stops the turn —
/// instead of Claude taking it after its current step. Not a Stop: nothing
/// queued is cancelled. A CLI without the capability treats it as a plain
/// interrupt, which also runs the message next.
pub async fn send_now(state: &AppState, id: &str, message_id: &str) -> ApiResult<SendNow> {
    if !is_uuid(message_id) {
        return Err(ApiError::not_found(
            "not_queued",
            "No such waiting message.",
        ));
    }
    if !queued(state, id).iter().any(|q| q.id == message_id) {
        return Err(ApiError::conflict(
            "already_delivered",
            "That message is no longer waiting: Claude already has it.",
        ));
    }
    let knows = live_state(state, id)
        .is_some_and(|l| l.capabilities.iter().any(|c| c == "interrupt_send_now_v1"));
    let resp = request(
        state,
        id,
        json!({ "subtype": "interrupt", "send_now": true, "message_uuid": message_id }),
    )
    .await?;
    Ok(match resp.get("send_now").and_then(Value::as_str) {
        Some("nothing_waiting") => SendNow::NothingWaiting,
        Some("delivering") => SendNow::Delivering,
        Some(_) => SendNow::Stopped,
        // An older CLI interrupted the turn.
        None if !knows => SendNow::Stopped,
        None => SendNow::Delivering,
    })
}

/// Switch model live (`set_model`).
pub async fn set_model(state: &AppState, id: &str, model: &str) -> ApiResult<()> {
    let model = validate_model(model)?;
    request(state, id, json!({ "subtype": "set_model", "model": model })).await?;
    state.control.update(id, |l| {
        l.model = Some(model.clone());
        l.asked_model = Some(model.clone());
        l.note_change(control::SettingChange::Model);
    });
    ws::patch_session(state, id, |s| {
        s.model = Some(ModelInfo {
            id: model.clone(),
            label: model.clone(),
            context_window: None,
        })
    })
    .await;
    // The applied effort and ultracode availability follow the model: not
    // known until the CLI answers again.
    publish_settings(state, id).await;
    state.control.refresh_settings(state, id).await;
    Ok(())
}

/// Whether owned session `id` was launched with bypass available
/// (`--allow-dangerously-skip-permissions`), so it can switch to
/// bypassPermissions live. Without it the mode route restarts it in place
/// (`switch::restart_for_bypass`).
pub fn bypass_available(state: &AppState, id: &str) -> bool {
    live_state(state, id).is_some_and(|l| l.bypass_available)
}

/// Switch permission mode live (`set_permission_mode`). The dangerous-mode
/// gate is the route's; a session launched without bypass available refuses
/// bypassPermissions here with a clear message.
pub async fn set_mode(state: &AppState, id: &str, mode: &str) -> ApiResult<()> {
    validate_launch(None, None, Some(mode))?;
    if mode == "bypassPermissions" {
        let available = live_state(state, id).is_some_and(|l| l.bypass_available);
        if !available {
            return Err(ApiError::unprocessable(
                "bypass_unavailable",
                "This session was started without bypass available; restart it from the \
                 desktop app to use bypassPermissions.",
            ));
        }
    }
    if is_dangerous_mode(Some(mode)) {
        withdraw_restricted_queued(state, id).await;
    }
    request(
        state,
        id,
        json!({ "subtype": "set_permission_mode", "mode": mode }),
    )
    .await?;
    state
        .control
        .update(id, |l| l.permission_mode = Some(mode.to_string()));
    let mode = mode.to_string();
    ws::patch_session(state, id, |s| s.permission_mode = Some(mode)).await;
    Ok(())
}

/// Take back the queued messages a caller without the dangerous right sent:
/// they were allowed because the session asked for approvals, which it is
/// about to stop doing.
async fn withdraw_restricted_queued(state: &AppState, id: &str) {
    let Some(live) = live_state(state, id) else {
        return;
    };
    let ids: Vec<String> = live
        .restricted_queued
        .iter()
        .filter(|q| live.queued.iter().any(|m| &m.id == *q))
        .cloned()
        .collect();
    let mut withdrawn = 0;
    for mid in &ids {
        match cancel_queued(state, id, mid).await {
            Ok(()) => withdrawn += 1,
            Err(e) => {
                tracing::debug!(session = %id, error = %e.message, "queued message not withdrawn")
            }
        }
    }
    state.control.update(id, |l| l.restricted_queued.clear());
    if withdrawn > 0 {
        ws::publish_notice(
            state,
            super::model::NoticeLevel::Warning,
            format!(
                "{withdrawn} queued message(s) from a device without the right to dangerous \
                 actions were withdrawn before the session stopped asking for approvals."
            ),
            Some(id),
        );
    }
}

/// Switch effort live (`apply_flag_settings {effortLevel}`, a session-only
/// flag layer — never `/effort`, which persists to the user's settings).
/// Ultracode rides along while it is on or requested
/// ([`OwnedLive::ultracode_wanted`]): an effort change without the key
/// turns it off.
pub async fn set_effort(state: &AppState, id: &str, effort: &str) -> ApiResult<()> {
    set_effort_level(state, id, Some(effort)).await
}

/// [`set_effort`], or back to the model's own (`None`).
pub async fn set_effort_level(state: &AppState, id: &str, effort: Option<&str>) -> ApiResult<()> {
    validate_launch(effort, None, None)?;
    let mut settings = json!({ "effortLevel": effort });
    if live_state(state, id).is_some_and(|l| l.ultracode_wanted()) {
        settings["ultracode"] = json!(true);
    }
    request(
        state,
        id,
        json!({ "subtype": "apply_flag_settings", "settings": settings }),
    )
    .await?;
    state.control.update(id, |l| {
        l.effort = effort.map(str::to_string);
        l.note_change(control::SettingChange::Effort);
    });
    // Shown as requested until `get_settings` says what the model actually
    // runs at (`max` is `high` without it).
    publish_settings(state, id).await;
    state.control.refresh_settings(state, id).await;
    Ok(())
}

/// Switch ultracode live (`apply_flag_settings {ultracode}`, session only),
/// then re-read what the CLI applies. The key goes alone: it leaves the
/// session's effort as it is (CLI 2.1.284), while an `effortLevel` — even
/// the reduced one `get_settings` reports, `high` for a requested `max` —
/// would set the session to that level. A model or workspace that cannot
/// run it leaves it requested but `unavailable`.
pub async fn set_ultracode(state: &AppState, id: &str, enabled: bool) -> ApiResult<()> {
    if live_state(state, id).is_none() {
        return Err(control_error(ControlError::NotOwned(id.to_string())));
    }
    request(
        state,
        id,
        json!({ "subtype": "apply_flag_settings", "settings": ultracode_settings(enabled) }),
    )
    .await?;
    state.control.update(id, |l| {
        l.ultracode_request = Some(enabled);
        l.note_change(control::SettingChange::Ultracode);
    });
    publish_settings(state, id).await;
    state.control.refresh_settings(state, id).await;
    Ok(())
}

/// The flag settings an ultracode switch sends: the `ultracode` key only.
fn ultracode_settings(enabled: bool) -> Value {
    json!({ "ultracode": enabled })
}

/// Switch thinking live (`set_max_thinking_tokens`: 0 = off, else on; the
/// budget is ignored by adaptive-capable models). Nothing reports thinking
/// back, so the new state is remembered here.
pub async fn set_thinking(state: &AppState, id: &str, enabled: bool) -> ApiResult<()> {
    let budget = if enabled { THINKING_ON_BUDGET } else { 0 };
    request(
        state,
        id,
        json!({ "subtype": "set_max_thinking_tokens", "max_thinking_tokens": budget }),
    )
    .await?;
    state.control.update(id, |l| {
        l.thinking = Some(if enabled {
            OwnedThinking::On(THINKING_ON_BUDGET)
        } else {
            OwnedThinking::Off
        })
    });
    publish_settings(state, id).await;
    Ok(())
}

/// Rename the session (`rename_session {title}`).
pub async fn rename(state: &AppState, id: &str, name: &str) -> ApiResult<()> {
    let title: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_string();
    if title.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_name",
            "Name must not be empty.",
        ));
    }
    request(
        state,
        id,
        json!({ "subtype": "rename_session", "title": title }),
    )
    .await?;
    ws::patch_session(state, id, |s| {
        s.name = title.clone();
        s.title = Some(title.clone());
    })
    .await;
    Ok(())
}

/// Stop one background task / subagent of an owned session (`stop_task`).
pub async fn stop_task(state: &AppState, id: &str, task_id: &str) -> ApiResult<()> {
    if !is_simple_id(task_id) {
        return Err(ApiError::unprocessable("invalid_task_id", "Not a task id."));
    }
    request(
        state,
        id,
        json!({ "subtype": "stop_task", "task_id": task_id }),
    )
    .await?;
    Ok(())
}

/// Take back a queued message (`cancel_async_message {message_uuid}`).
pub async fn cancel_queued(state: &AppState, id: &str, message_id: &str) -> ApiResult<()> {
    unqueue(state, id, message_id, Gone::TakenBack).await
}

/// The same for a pause, which hands the message over later
/// (`usage_guard`).
pub(crate) async fn hold_queued(state: &AppState, id: &str, message_id: &str) -> ApiResult<()> {
    unqueue(state, id, message_id, Gone::Held).await
}

async fn unqueue(state: &AppState, id: &str, message_id: &str, why: Gone) -> ApiResult<()> {
    if !is_uuid(message_id) {
        return Err(ApiError::not_found("not_queued", "No such queued message."));
    }
    if !queued(state, id).iter().any(|q| q.id == message_id) {
        return Err(ApiError::conflict(
            "already_delivered",
            "That message is no longer queued: Claude already has it.",
        ));
    }
    let resp = request(
        state,
        id,
        json!({ "subtype": "cancel_async_message", "message_uuid": message_id }),
    )
    .await?;
    if resp.get("cancelled").and_then(Value::as_bool) == Some(false) {
        return Err(ApiError::conflict(
            "already_delivered",
            "That message is no longer queued: Claude already has it.",
        ));
    }
    state.control.update(id, |l| {
        l.queued.retain(|q| q.id != message_id);
        // A session that asked with it (`session_ask`) waits for no answer.
        state.mcp.turns().gone(id, message_id, why);
    });
    let n = queued(state, id).len() as u32;
    ws::patch_session(state, id, |s| s.queued = n).await;
    Ok(())
}

/// The CLI's context usage breakdown (`get_context_usage`).
pub async fn context_usage(state: &AppState, id: &str) -> ApiResult<Value> {
    request(state, id, json!({ "subtype": "get_context_usage" })).await
}

/// The end of a background shell or Monitor task's output
/// (`get_task_output`: `{output, total_bytes, truncated}`, the last 8 KiB,
/// read-only, no model turn). A CLI that predates the request answers an
/// error.
pub async fn task_output(state: &AppState, id: &str, task_id: &str) -> ApiResult<Value> {
    request(
        state,
        id,
        json!({ "subtype": "get_task_output", "task_id": task_id }),
    )
    .await
}

/// MCP server status (`mcp_status`) → `{servers:[{name, status, scope?,
/// source?, error?, tools?}]}`.
pub async fn mcp_status(state: &AppState, id: &str) -> ApiResult<Value> {
    let resp = request(state, id, json!({ "subtype": "mcp_status" })).await?;
    let list = resp
        .get("mcpServers")
        .or_else(|| resp.get("servers"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(json!({ "servers": mcp_servers_view(&list) }))
}

/// What a session's MCP servers are, never their config (an environment
/// value or a header can hold a secret): name, status, where it comes from,
/// why it failed, how many tools it brings.
fn mcp_servers_view(list: &[Value]) -> Vec<Value> {
    let text = |s: &Value, k: &str, max: usize| -> Value {
        s.get(k)
            .and_then(Value::as_str)
            .map(|t| Value::String(t.chars().take(max).collect()))
            .unwrap_or(Value::Null)
    };
    list.iter()
        .filter(|s| s.get("name").and_then(Value::as_str).is_some())
        .map(|s| {
            let tools = s.get("toolCount").and_then(Value::as_u64).or_else(|| {
                s.get("tools")
                    .and_then(Value::as_array)
                    .map(|t| t.len() as u64)
            });
            json!({
                "name": text(s, "name", 200),
                "status": text(s, "status", 40),
                "scope": text(s, "scope", 40),
                "source": text(s, "source", 200),
                "error": text(s, "error", 500),
                "tools": tools,
            })
        })
        .collect()
}

/// How long a reconnect, a switch or a reload may take: a server may start
/// a program or dial out, and a reload reads every plugin again.
const PLUGIN_ACTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn check_server_name(name: &str) -> ApiResult<()> {
    if name.trim().is_empty() || name.len() > 200 || name.chars().any(char::is_control) {
        return Err(ApiError::unprocessable(
            "invalid_server",
            "That is not an MCP server's name.",
        ));
    }
    Ok(())
}

async fn request_long(state: &AppState, id: &str, request: Value) -> ApiResult<Value> {
    state
        .control
        .request(id, request, PLUGIN_ACTION_TIMEOUT)
        .await
        .map_err(control_error)
}

/// Connects an MCP server of the session again (`mcp_reconnect`) — one that
/// failed because what it talks to was not running yet — and says how its
/// servers are after.
pub async fn mcp_reconnect(state: &AppState, id: &str, server: &str) -> ApiResult<Value> {
    check_server_name(server)?;
    request_long(
        state,
        id,
        json!({ "subtype": "mcp_reconnect", "serverName": server }),
    )
    .await?;
    mcp_status(state, id).await
}

/// Turns an MCP server on or off for this session only (`mcp_toggle`).
pub async fn mcp_toggle(
    state: &AppState,
    id: &str,
    server: &str,
    enabled: bool,
) -> ApiResult<Value> {
    check_server_name(server)?;
    request_long(
        state,
        id,
        json!({ "subtype": "mcp_toggle", "serverName": server, "enabled": enabled }),
    )
    .await?;
    mcp_status(state, id).await
}

/// A plugin a session loaded, as `system/init` and `reload_plugins` name
/// it: `{name, source?, version?, path?}`.
pub(crate) fn plugin_view(p: &Value) -> Option<Value> {
    let text = |k: &str, max: usize| {
        p.get(k)
            .and_then(Value::as_str)
            .map(|t| t.chars().take(max).collect::<String>())
    };
    let name = text("name", 200)?;
    Some(json!({
        "name": name,
        "source": text("source", 200),
        "version": text("version", 60),
        "path": text("path", 1000),
    }))
}

/// What went wrong loading a plugin, in Claude Code's words.
pub(crate) fn plugin_error_text(e: &Value) -> Option<String> {
    let msg = ["message", "error", "reason"]
        .iter()
        .find_map(|k| e.get(*k).and_then(Value::as_str))
        .or_else(|| e.as_str())?;
    let who = ["plugin", "name", "source"]
        .iter()
        .find_map(|k| e.get(*k).and_then(Value::as_str));
    let line = match who {
        Some(w) if !msg.contains(w) => format!("{w}: {msg}"),
        _ => msg.to_string(),
    };
    Some(line.chars().take(500).collect())
}

/// The plugins an owned session loaded and the errors loading them (as of
/// its last turn's start or its last reload): `None` when Mother Claude
/// holds no process for it.
pub fn session_plugins(state: &AppState, id: &str) -> Option<Value> {
    // The folder of its own skills is no plugin to anybody but Claude Code.
    let own = crate::claude::skills::live::home_of(state, id);
    let is_own = |p: &Value| {
        let path = p.get("path").and_then(Value::as_str).map(Path::new);
        path.zip(own.as_deref())
            .is_some_and(|(p, own)| p.starts_with(own))
            || p["source"] == "session@inline"
    };
    live_state(state, id).map(|mut l| {
        l.plugins.retain(|p| !is_own(p));
        json!({
            "plugins": l.plugins,
            "errors": l.plugin_errors,
            "known": l.plugins_known,
        })
    })
}

/// Reads the session's plugins again from disk (`reload_plugins`), as
/// `/reload-plugins` does — refused while it works, so nothing changes
/// under a running turn. Without `force`, a reload that would make the
/// next message re-read the whole conversation (its tools change) is held
/// and answered as such (`held`, what would change), for the person to
/// decide. `add`: a plugin folder this session loads too (only it, until
/// it ends).
pub async fn reload_plugins(
    state: &AppState,
    id: &str,
    force: bool,
    add: Option<&Path>,
) -> ApiResult<Value> {
    let mut req = json!({ "subtype": "reload_plugins", "refuse_if_busy": true });
    if !force {
        req["hold_on_cache_impact"] = json!(true);
    }
    if let Some(dir) = add {
        req["add_plugins"] = json!([{ "type": "local", "path": dir.to_string_lossy() }]);
    }
    let resp = request_long(state, id, req).await?;
    let plugins: Vec<Value> = resp
        .get("plugins")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(plugin_view).collect())
        .unwrap_or_default();
    let held = resp.get("held").and_then(Value::as_bool).unwrap_or(false);
    if !held {
        let commands = control::protocol::commands_from(&resp);
        state.control.update(id, |l| {
            l.plugins = plugins.clone();
            l.plugins_known = true;
            if !commands.is_empty() {
                l.commands = commands;
            }
        });
    }
    let servers = resp
        .get("mcpServers")
        .and_then(Value::as_array)
        .map(|a| mcp_servers_view(a))
        .unwrap_or_default();
    let impact = resp.get("cache_impact").map(|c| {
        let names = |k: &str| -> Vec<String> {
            c.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .take(50)
                        .map(|s| s.chars().take(200).collect())
                        .collect()
                })
                .unwrap_or_default()
        };
        json!({
            "serversAdded": names("mcp_servers_added"),
            "serversRemoved": names("mcp_servers_removed"),
            "lspToolChange": c.get("lsp_tool_change").and_then(Value::as_bool).unwrap_or(false),
        })
    });
    Ok(json!({
        "held": held,
        "cacheImpact": impact,
        "plugins": plugins,
        "servers": servers,
        "errorCount": resp.get("error_count").and_then(Value::as_u64).unwrap_or(0),
        "commands": resp.get("commands").and_then(Value::as_array).map_or(0, Vec::len),
    }))
}

/// Makes the session read its skills again — its account's, its project's and
/// its own, once it was given those (`claude::skills`). At any time: it
/// changes nothing a turn is doing. One too old to know the request reads its
/// plugins again instead, which it does between turns.
pub async fn reload_skills(state: &AppState, id: &str) -> ApiResult<()> {
    let asked = request_long(state, id, json!({ "subtype": "reload_skills" })).await;
    match asked {
        Ok(_) => Ok(()),
        Err(e) if e.message.contains("Unsupported") => {
            reload_plugins(state, id, false, None).await.map(|_| ())
        }
        Err(e) => Err(e),
    }
}

/// A plugin folder a session may load: an existing folder on this computer
/// with a plugin manifest (`.claude-plugin/plugin.json`) or something a
/// plugin carries (skills, commands, agents, hooks, an MCP config).
pub fn check_plugin_folder(raw: &str) -> ApiResult<PathBuf> {
    let bad = |why: &str| ApiError::unprocessable("invalid_plugin_folder", why.to_string());
    let p = Path::new(raw.trim());
    if raw.trim().is_empty() || !p.is_absolute() {
        return Err(bad("Give the full path of the plugin's folder."));
    }
    let dir =
        dunce::canonicalize(p).map_err(|_| bad("There is no such folder on this computer."))?;
    if !dir.is_dir() {
        return Err(bad("That is not a folder."));
    }
    let looks_like_plugin = dir.join(".claude-plugin").join("plugin.json").is_file()
        || ["skills", "commands", "agents", "hooks"]
            .iter()
            .any(|d| dir.join(d).is_dir())
        || dir.join(".mcp.json").is_file();
    if !looks_like_plugin {
        return Err(bad(
            "That folder has no plugin in it: a plugin has .claude-plugin/plugin.json, or skills, \
             commands, agents or hooks folders.",
        ));
    }
    Ok(dir)
}

/// Slash commands the owned session offers (from `initialize`), else `None`
/// (the data route serves the static common list).
pub async fn commands(state: &AppState, id: &str) -> Option<Vec<CommandInfo>> {
    live_state(state, id)
        .filter(|l| l.driver == Driver::Stream && !l.commands.is_empty())
        .map(|l| l.commands)
}

/// Kill an owned session's process (SIGTERM, then SIGKILL).
pub async fn kill(state: &AppState, id: &str) -> ApiResult<()> {
    state
        .control
        .kill(id)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))
}

// ──────────────────────────── background sessions ─────────────────────────────

/// The SHORT job id `claude stop|respawn|rm|logs` understand for session `id`:
/// the summary's `jobId`, the live pidfile's `jobId`, else a
/// `jobs/<short>/state.json` whose `sessionId` is `id`. `None` for anything
/// that is not a background job.
pub async fn short_job_id(state: &AppState, id: &str) -> Option<String> {
    let candidates = [
        state.find_session(id).await.and_then(|s| s.job_id),
        state.live.get(id).and_then(|l| l.job_id),
    ];
    if let Some(short) = candidates
        .into_iter()
        .flatten()
        .find(|s| control::is_short_job_id(s))
    {
        return Some(short);
    }
    if !is_uuid(id) {
        return None;
    }
    // Every account's `jobs/` (docs/ACCOUNTS.md P2.5).
    let jobs: Vec<PathBuf> = state
        .accounts
        .homes()
        .into_iter()
        .map(|(_, h)| h.jobs_dir())
        .collect();
    let id = id.to_string();
    tokio::task::spawn_blocking(move || jobs.iter().find_map(|dir| job_for_session(dir, &id)))
        .await
        .ok()
        .flatten()
}

/// Scan `jobs/*/state.json` for the job whose `sessionId` is `session_id`.
pub fn job_for_session(jobs_dir: &Path, session_id: &str) -> Option<String> {
    #[derive(Deserialize, Default)]
    #[serde(default, rename_all = "camelCase")]
    struct JobState {
        session_id: Option<String>,
        daemon_short: Option<String>,
    }
    let entries = std::fs::read_dir(jobs_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !control::is_short_job_id(&name) {
            continue;
        }
        let path: PathBuf = entry.path().join("state.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(state) = serde_json::from_str::<JobState>(&text) else {
            tracing::debug!(path = %path.display(), "unreadable job state");
            continue;
        };
        if state.session_id.as_deref() == Some(session_id) {
            return Some(
                state
                    .daemon_short
                    .filter(|s| control::is_short_job_id(s))
                    .unwrap_or(name),
            );
        }
    }
    None
}

/// `422 not_a_background_session`.
pub fn not_background() -> ApiError {
    ApiError::unprocessable(
        "not_a_background_session",
        "Only background sessions (claude --bg) can be stopped, restarted or removed this \
         way. Interactive VS Code or terminal sessions have no job id.",
    )
}

/// Run `claude stop|respawn|rm <short>` for session `id`.
pub async fn lifecycle(state: &AppState, action: &str, id: &str) -> ApiResult<String> {
    let short = short_job_id(state, id).await.ok_or_else(not_background)?;
    let env = job_env(state, id)?;
    control::run_lifecycle_for(action, &short, &env)
        .await
        .map_err(|e| ApiError::unprocessable("lifecycle_failed", format!("{e:#}")))
}

/// The current screen of a background session (`claude logs <short>`),
/// rendered to plain text lines.
pub async fn background_screen(state: &AppState, id: &str) -> ApiResult<control::vt::Screen> {
    let short = short_job_id(state, id).await.ok_or_else(not_background)?;
    let env = job_env(state, id)?;
    control::logs_screen_for(&short, &env)
        .await
        .map_err(|e| ApiError::unprocessable("terminal_failed", format!("{e:#}")))
}

/// The environment a background job's lifecycle commands run with: the
/// account whose directory holds the job (docs/ACCOUNTS.md D5, P2.5). A job
/// of a token account the CLI found in the Default's directory needs no
/// token to be stopped or read, so only the directory matters.
fn job_env(state: &AppState, id: &str) -> ApiResult<crate::claude::accounts::AccountEnv> {
    use crate::claude::accounts::{AccountEnv, AccountKind};
    let home_account = state
        .live
        .job(id)
        .and_then(|j| j.account)
        .or_else(|| state.live.get(id).and_then(|l| l.home_account))
        .unwrap_or_else(|| crate::claude::accounts::DEFAULT_ID.to_string());
    match state.accounts.get(&home_account) {
        Some(a) if !a.is_default() && a.kind == AccountKind::Directory => {
            state.accounts.env(&home_account).map_err(account_error)
        }
        _ => Ok(AccountEnv::Inherit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_validation() {
        assert!(validate_launch(Some("high"), Some("on"), Some("plan")).is_ok());
        assert_eq!(
            validate_launch(Some("turbo"), None, None).unwrap_err().code,
            "invalid_effort"
        );
        assert_eq!(
            validate_launch(None, Some("maybe"), None).unwrap_err().code,
            "invalid_thinking"
        );
        assert_eq!(
            validate_launch(None, None, Some("yolo")).unwrap_err().code,
            "invalid_permission_mode"
        );
        assert!(is_dangerous_mode(Some("bypassPermissions")));
        assert!(!is_dangerous_mode(Some("plan")));
        assert!(!is_dangerous_mode(None));
    }

    #[test]
    fn launch_modes_are_explicit_and_gated() {
        let phone = Caller::default();
        let mac = Caller {
            may_dangerous: true,
            desktop: true,
        };
        assert_eq!(launch_mode(None, phone).unwrap(), "default");
        assert_eq!(launch_mode(Some("auto"), phone).unwrap(), "auto");
        assert_eq!(
            launch_mode(Some("bypassPermissions"), phone)
                .unwrap_err()
                .code,
            "dangerous_blocked"
        );
        assert_eq!(
            launch_mode(Some("dontAsk"), phone).unwrap_err().code,
            "dangerous_blocked"
        );
        assert_eq!(
            launch_mode(Some("bypassPermissions"), mac).unwrap(),
            "bypassPermissions"
        );
    }

    #[test]
    fn ids_and_models() {
        assert!(is_uuid("631b387d-a7e5-4e12-ab38-522cb612803b"));
        assert!(!is_uuid("631B387D-A7E5-4E12-AB38-522CB612803B"));
        assert!(!is_uuid("../../etc/passwd"));
        assert!(!is_uuid("631b387d"));
        assert!(is_simple_id("bldjmw3om"));
        assert!(is_simple_id("toolu_01ABC-x"));
        assert!(!is_simple_id("../x"));
        assert!(!is_simple_id(""));
        assert!(validate_model("claude-opus-5-5").is_ok());
        assert!(validate_model("claude-sonnet-5[1m]").is_ok());
        assert!(validate_model("us.anthropic.claude-haiku-4-5:0").is_ok());
        assert!(validate_model("--dangerously-skip-permissions").is_err());
        assert!(validate_model("opus; rm -rf").is_err());
        assert!(validate_model("").is_err());
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn images_are_verified() {
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0u8; 16]].concat();
        let ok = validate_images(&[ImageInput {
            media_type: "image/PNG".into(),
            data: format!("data:image/png;base64,{}", b64(&png)),
        }])
        .unwrap();
        assert_eq!(ok[0].media_type, "image/png");
        assert_eq!(ok[0].data, b64(&png));

        // Declared type must match the bytes.
        let err = validate_images(&[ImageInput {
            media_type: "image/jpeg".into(),
            data: b64(&png),
        }])
        .unwrap_err();
        assert_eq!(err.code, "invalid_image");
        // Unsupported types, bad base64, too many, too large.
        assert_eq!(
            validate_images(&[ImageInput {
                media_type: "image/svg+xml".into(),
                data: b64(b"<svg/>"),
            }])
            .unwrap_err()
            .code,
            "unsupported_image_type"
        );
        assert_eq!(
            validate_images(&[ImageInput {
                media_type: "image/gif".into(),
                data: "!!!".into(),
            }])
            .unwrap_err()
            .code,
            "invalid_image"
        );
        let many = vec![
            ImageInput {
                media_type: "image/png".into(),
                data: b64(&png),
            };
            11
        ];
        assert_eq!(validate_images(&many).unwrap_err().code, "too_many_images");
        let big = [b"GIF89a".as_slice(), &vec![0u8; MAX_IMAGE_BYTES]].concat();
        assert_eq!(
            validate_images(&[ImageInput {
                media_type: "image/gif".into(),
                data: b64(&big),
            }])
            .unwrap_err()
            .code,
            "image_too_large"
        );
        assert_eq!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
    }

    #[test]
    fn trust_from_claude_json_and_transcripts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let claude_json = root.join(".claude.json");
        let projects = root.join("projects");
        std::fs::write(
            &claude_json,
            r#"{"numStartups":3,"projects":{"/work/trusted":{"hasTrustDialogAccepted":true},
               "/work/no":{"hasTrustDialogAccepted":false}}}"#,
        )
        .unwrap();
        assert!(trusted_in(
            &claude_json,
            &projects,
            Path::new("/work/trusted")
        ));
        // Trust is inherited from a parent directory.
        assert!(trusted_in(
            &claude_json,
            &projects,
            Path::new("/work/trusted/sub/dir")
        ));
        assert!(!trusted_in(&claude_json, &projects, Path::new("/work/no")));
        assert!(!trusted_in(
            &claude_json,
            &projects,
            Path::new("/elsewhere")
        ));
        // A path that climbs out of a trusted folder is not inside it: it
        // borrows nothing from the folders it passes through.
        for climbing in [
            "/work/trusted/../clone",
            "/work/trusted/sub/../../clone",
            "/work/trusted/..",
            "/work/trusted/./sub",
        ] {
            assert!(
                !trusted_in(&claude_json, &projects, Path::new(climbing)),
                "{climbing}"
            );
        }
        // A directory with transcripts recorded in it counts as trusted.
        let enc = crate::claude::encode_cwd("/elsewhere");
        std::fs::create_dir_all(projects.join(&enc)).unwrap();
        assert!(!trusted_in(
            &claude_json,
            &projects,
            Path::new("/elsewhere")
        ));
        std::fs::write(projects.join(&enc).join("x.jsonl"), "{}").unwrap();
        assert!(
            !trusted_in(&claude_json, &projects, Path::new("/elsewhere")),
            "a transcript that names no cwd proves nothing"
        );
        std::fs::write(
            projects.join(&enc).join("x.jsonl"),
            "{\"type\":\"summary\"}\n{\"type\":\"user\",\"cwd\":\"/elsewhere\"}\n",
        )
        .unwrap();
        assert!(trusted_in(&claude_json, &projects, Path::new("/elsewhere")));
        assert!(trusted_in(
            &claude_json,
            &projects,
            Path::new("/elsewhere/")
        ));
        // A look-alike folder that encodes the same way is not trusted.
        let enc = crate::claude::encode_cwd("/x/app-v2");
        std::fs::create_dir_all(projects.join(&enc)).unwrap();
        std::fs::write(
            projects.join(&enc).join("s.jsonl"),
            "{\"type\":\"user\",\"cwd\":\"/x/app-v2\"}\n",
        )
        .unwrap();
        assert!(trusted_in(&claude_json, &projects, Path::new("/x/app-v2")));
        for twin in ["/x/app.v2", "/x/app_v2", "/x/app v2"] {
            assert_eq!(crate::claude::encode_cwd(twin), enc);
            assert!(
                !trusted_in(&claude_json, &projects, Path::new(twin)),
                "{twin}"
            );
        }
        // A Windows folder, as Claude Code keys and records it there: the
        // config with `/`, transcripts with `\` (VS Code's drive in lower case).
        std::fs::write(
            &claude_json,
            serde_json::json!({"projects": {"C:/Users/me/app": {"hasTrustDialogAccepted": true}}})
                .to_string(),
        )
        .unwrap();
        assert!(trusted_in(
            &claude_json,
            &projects,
            Path::new(r"C:\Users\me\app")
        ));
        assert!(!trusted_in(
            &claude_json,
            &projects,
            Path::new(r"C:\Users\me\app2")
        ));
        let enc = crate::claude::encode_cwd(r"C:\Users\me\web");
        std::fs::create_dir_all(projects.join(&enc)).unwrap();
        std::fs::write(
            projects.join(&enc).join("w.jsonl"),
            "{\"type\":\"user\",\"cwd\":\"c:\\\\Users\\\\me\\\\web\"}\n",
        )
        .unwrap();
        assert!(transcripts_recorded_in(
            &projects,
            Path::new(r"C:\Users\me\web")
        ));
        assert!(!transcripts_recorded_in(
            &projects,
            Path::new(r"C:\Users\me-web")
        ));
        // Missing or corrupt config is just "not trusted".
        std::fs::write(&claude_json, "{not json").unwrap();
        assert!(!trusted_in(
            &claude_json,
            &projects,
            Path::new("/work/trusted")
        ));
    }

    /// A folder is trusted by where it is, never by the folders its path
    /// passes through: `<trusted>/../<other>` is `<other>`. Somebody who is
    /// not at the desktop starts nothing there; a path that climbs and
    /// still leads into a trusted folder is that folder.
    #[test]
    fn a_path_that_climbs_borrows_no_folders_trust() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::claude::paths::canonical_or_given(dir.path());
        let (cfg, trusted, other) = (root.join("cfg"), root.join("trusted"), root.join("other"));
        for d in [&cfg, &trusted.join("sub"), &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        let s = |p: &Path| p.to_string_lossy().into_owned();
        std::fs::write(
            cfg.join(".claude.json"),
            serde_json::json!({"projects": {s(&trusted): {"hasTrustDialogAccepted": true}}})
                .to_string(),
        )
        .unwrap();
        let home = crate::claude::ClaudeHome::for_account_dir(&cfg);
        let phone = Caller {
            may_dangerous: false,
            desktop: false,
        };
        assert_eq!(launch_cwd(&home, &s(&trusted), phone).unwrap(), s(&trusted));
        let sub = s(&trusted.join("sub"));
        assert_eq!(launch_cwd(&home, &sub, phone).unwrap(), sub);
        assert_eq!(
            launch_cwd(&home, &s(&other), phone).unwrap_err().code,
            "untrusted_cwd"
        );
        // Through the trusted folder and out again: the other folder.
        for climbing in [
            format!("{}/../other", s(&trusted)),
            format!("{sub}/../../other"),
        ] {
            assert_eq!(
                launch_cwd(&home, &climbing, phone).unwrap_err().code,
                "untrusted_cwd",
                "{climbing}"
            );
            // The desktop starts where it likes, as before.
            let desktop = Caller {
                may_dangerous: true,
                desktop: true,
            };
            assert!(launch_cwd(&home, &climbing, desktop).is_ok(), "{climbing}");
        }
        // Climbing, and still inside: where it leads is trusted.
        assert!(launch_cwd(&home, &format!("{sub}/.."), phone).is_ok());
        assert!(launch_cwd(&home, &format!("{}/../trusted/sub", s(&trusted)), phone).is_ok());
    }

    #[test]
    fn job_state_scan_uses_short_ids_only() {
        let dir = tempfile::tempdir().unwrap();
        let jobs = dir.path();
        std::fs::create_dir_all(jobs.join("631b387d")).unwrap();
        std::fs::write(
            jobs.join("631b387d/state.json"),
            r#"{"state":"done","sessionId":"631b387d-a7e5-4e12-ab38-522cb612803b","daemonShort":"631b387d"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(jobs.join("not-a-job")).unwrap();
        std::fs::write(
            jobs.join("not-a-job/state.json"),
            r#"{"sessionId":"aaaaaaaa-a7e5-4e12-ab38-522cb612803b"}"#,
        )
        .unwrap();
        assert_eq!(
            job_for_session(jobs, "631b387d-a7e5-4e12-ab38-522cb612803b").as_deref(),
            Some("631b387d")
        );
        assert!(job_for_session(jobs, "aaaaaaaa-a7e5-4e12-ab38-522cb612803b").is_none());
        assert!(job_for_session(&jobs.join("missing"), "x").is_none());
    }

    #[test]
    fn control_errors_map_to_the_envelope() {
        let e = control_error(ControlError::Cli(control::CliError {
            message: "auto mode needs a newer model".into(),
            code: Some("auto_mode_model".into()),
        }));
        assert_eq!(e.status, axum::http::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(e.code, "cli_error");
        assert_eq!(e.body()["error"]["errorCode"], "auto_mode_model");
        assert_eq!(
            control_error(ControlError::Timeout(REQUEST_TIMEOUT)).status,
            axum::http::StatusCode::GATEWAY_TIMEOUT
        );
        assert_eq!(
            control_error(ControlError::Closed).code,
            "owned_session_unavailable"
        );
        // Closed for a switch, or for a restart: each says which.
        assert_eq!(
            control_error(ControlError::Switching).code,
            "switching_account"
        );
        let restarting = control_error(ControlError::Restarting);
        assert_eq!(
            (restarting.status, restarting.code.as_str()),
            (axum::http::StatusCode::CONFLICT, "session_restarting")
        );
    }

    fn applied(
        model: &str,
        effort: Option<&str>,
        requested: bool,
        available: bool,
    ) -> control::AppliedSettings {
        control::AppliedSettings {
            model: Some(model.into()),
            effort: effort.map(str::to_string),
            ultracode: requested && available,
            ultracode_requested: requested,
            ultracode_available: available,
        }
    }

    /// A live owned row as the data layer builds it (the transcript's
    /// effort already on it).
    fn owned_row() -> SessionSummary {
        SessionSummary {
            live: true,
            owned: true,
            effort: Some("xhigh".into()),
            effort_source: Some(EffortSource::Observed),
            control: super::super::caps::compute(&super::super::caps::CapsInput {
                owned: true,
                live: true,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_owned_session_on_a_model_without_effort_says_so() {
        let live = OwnedLive {
            applied: Some(applied("claude-haiku-4-5", None, false, false)),
            ..Default::default()
        };
        let mut s = owned_row();
        overlay_settings(&mut s, &live, None);
        assert_eq!(s.effort, None, "the transcript's level is gone");
        assert_eq!(s.effort_source, Some(EffortSource::Applied));
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["effortSource"], "applied");
        assert!(v.get("effort").is_none());
        assert_eq!(s.ultracode, Some(UltracodeState::Off));
        assert!(!s.control.set_ultracode && s.control.set_thinking);
    }

    #[test]
    fn what_was_asked_for_shows_until_the_cli_confirms_it() {
        let mut live = OwnedLive {
            applied: Some(applied("claude-opus-5-5", Some("high"), false, true)),
            effort: Some("high".into()),
            ..Default::default()
        };
        let mut s = owned_row();
        overlay_settings(&mut s, &live, None);
        assert_eq!(
            (s.effort.as_deref(), s.effort_source),
            (Some("high"), Some(EffortSource::Applied))
        );
        // `max` accepted, but the follow-up `get_settings` failed: the old
        // answer no longer speaks for the effort (every rebuild says so).
        live.effort = Some("max".into());
        live.note_change(control::SettingChange::Effort);
        for _ in 0..2 {
            overlay_settings(&mut s, &live, None);
            assert_eq!(
                (s.effort.as_deref(), s.effort_source),
                (Some("max"), Some(EffortSource::Requested))
            );
            assert_eq!(s.ultracode, Some(UltracodeState::Off));
            assert_eq!(s.ultracode_source, Some(UltracodeSource::Applied));
        }
        // An ultracode switch the CLI has not confirmed: on, as requested,
        // and still switchable.
        live.ultracode_request = Some(true);
        live.note_change(control::SettingChange::Ultracode);
        overlay_settings(&mut s, &live, None);
        assert_eq!(s.ultracode, Some(UltracodeState::On));
        assert_eq!(s.ultracode_source, Some(UltracodeSource::Requested));
        assert!(s.control.set_ultracode);
        // The answer to a request sent after both confirms them (max runs
        // as max here).
        let as_of = live.sync.changes;
        live.store_applied(applied("claude-opus-5-5", Some("max"), true, true), as_of);
        overlay_settings(&mut s, &live, None);
        assert_eq!(s.effort_source, Some(EffortSource::Applied));
        assert_eq!(s.ultracode_source, Some(UltracodeSource::Applied));
        assert_eq!(s.ultracode, Some(UltracodeState::On));

        // A model change not confirmed yet: the requested effort, ultracode
        // requested (whether it can run is unknown), thinking labelled for
        // the new model.
        live.model = Some("claude-haiku-4-5".into());
        live.thinking = Some(OwnedThinking::On(THINKING_ON_BUDGET));
        live.note_change(control::SettingChange::Model);
        overlay_settings(&mut s, &live, None);
        assert_eq!(s.effort_source, Some(EffortSource::Requested));
        assert_eq!(s.ultracode, Some(UltracodeState::On));
        assert_eq!(s.ultracode_source, Some(UltracodeSource::Requested));
        assert_eq!(
            s.thinking.map(|t| (t.mode, t.budget)),
            Some((ThinkingMode::On, Some(THINKING_ON_BUDGET))),
            "haiku has no adaptive thinking"
        );
        // Nothing requested: the new model's effort is unknown until then.
        live.effort = None;
        overlay_settings(&mut s, &live, None);
        assert_eq!((s.effort, s.effort_source), (None, None));
    }

    #[test]
    fn ultracode_switches_send_the_key_alone() {
        assert_eq!(ultracode_settings(true), json!({ "ultracode": true }));
        assert_eq!(ultracode_settings(false), json!({ "ultracode": false }));
    }
}
