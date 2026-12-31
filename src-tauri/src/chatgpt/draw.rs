//! One picture for a Claude session (`image_create`, docs/CHATGPT.md
//! "Pictures for Claude"): made by ChatGPT in a conversation of its own that
//! is kept nowhere and does nothing else.
//!
//! * It may look at nothing and change nothing: no folder of the person's,
//!   no shell and no other way to open a file ([`NO_EYES`]: Codex's
//!   read-only sandbox would still let it read the whole disk), no other
//!   server, app or hand, and no question to anybody (`never`; one Codex
//!   asks all the same is refused, [`super::approvals`]).
//! * Codex saves what it makes in its own folder of pictures, where it stays
//!   (nothing of ours deletes there); the caller gets the bytes.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::sync::oneshot;

use super::routes::rpc_error;
use super::rpc::RpcError;
use super::{account, elsewhere, events, images, threads};
use crate::claude::model::ImageInput;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The longest one picture may take.
const LIMIT: Duration = Duration::from_secs(5 * 60);
/// The longest description.
pub const PROMPT_MAX: usize = 20_000;
/// The reason ChatGPT gave instead of a picture, at most this long.
const WHY_MAX: usize = 600;

/// What the conversation is for.
const ONLY_A_PICTURE: &str = "\
Make exactly one picture with your image generation tool from the user's description, using the \
pictures they attach as the starting point or as references, and do nothing else: no other tool, \
no questions. Keep to the description, including the words to put in the picture, letter for \
letter, and its shape. If you cannot make it, say why in one sentence.";

/// What Codex could open a file with, off in this conversation: without
/// them it has no command to run and no picture to look at but the ones it
/// was shown, and neither has a helper agent it starts (seen with Codex
/// 0.180.0-alpha.5, against a model server that lists the tools it is
/// offered).
const NO_EYES: [&str; 3] = ["shell_tool", "unified_exec", "view_image"];

/// How the conversation ended.
#[derive(Debug, Default)]
struct End {
    /// Its last picture (Codex's item).
    picture: Option<Value>,
    /// What it said last.
    said: Option<String>,
    /// Why the turn failed.
    error: Option<String>,
    /// OpenAI refused it, as the plan is used up.
    used_up: bool,
}

#[derive(Debug)]
struct Job {
    /// The Codex process it is made in.
    process: u64,
    end: End,
    done: Option<oneshot::Sender<End>>,
}

/// The pictures being made, by conversation (`state.chatgpt.drawing`).
#[derive(Debug, Default)]
pub struct Drawing {
    jobs: Mutex<HashMap<String, Job>>,
}

impl Drawing {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Job>> {
        self.jobs.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Codex must keep running.
    pub(super) fn any(&self) -> bool {
        !self.lock().is_empty()
    }

    /// One of these is made in conversation `id`.
    pub(super) fn has(&self, id: &str) -> bool {
        self.lock().contains_key(id)
    }

    fn begin(&self, process: u64, id: &str) -> oneshot::Receiver<End> {
        let (done, wait) = oneshot::channel();
        let job = Job {
            process,
            end: End::default(),
            done: Some(done),
        };
        self.lock().insert(id.to_string(), job);
        wait
    }

    fn forget(&self, id: &str) {
        self.lock().remove(id);
    }

    /// A Codex process ended: who waits for one of its pictures hears
    /// nothing more.
    pub(super) fn clear(&self, process: u64) {
        self.lock().retain(|_, job| job.process != process);
    }

    /// Something happened in a conversation: whether it was one of these.
    pub(super) fn told(&self, method: &str, params: &Value) -> bool {
        let Some(id) = params.get("threadId").and_then(Value::as_str) else {
            return false;
        };
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(id) else {
            return false;
        };
        match method {
            "item/completed" => {
                let item = params.get("item").unwrap_or(&Value::Null);
                match events::kind_of(item) {
                    "imageGeneration" => job.end.picture = Some(item.clone()),
                    "agentMessage" => {
                        job.end.said = item.get("text").and_then(Value::as_str).map(str::to_string);
                    }
                    _ => {}
                }
            }
            "turn/completed" => {
                let turn = params.get("turn").unwrap_or(&Value::Null);
                job.end.used_up = threads::is_used_up(turn);
                job.end.error = turn
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(done) = job.done.take() {
                    let _ = done.send(std::mem::take(&mut job.end));
                }
            }
            _ => {}
        }
        true
    }
}

/// The settings of the conversation: nothing of the person's own takes part
/// (their other servers would only be started for it).
fn config(own: &Value) -> Value {
    let off = json!({ "enabled": false });
    let all_off = |table: &str| -> Map<String, Value> {
        own.get(table)
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(Map::keys)
            .map(|k| (k.clone(), off.clone()))
            .collect()
    };
    let mut plugins = all_off("plugins");
    for p in threads::OWN_HANDS {
        plugins.insert(p.to_string(), off.clone());
    }
    json!({
        "plugins": plugins,
        "mcp_servers": all_off("mcp_servers"),
        "apps": { "_default": { "enabled": false } },
        "features": NO_EYES.map(|f| (f, false)).into_iter().collect::<HashMap<_, _>>(),
        "web_search": "disabled",
        // The picture is the image model's; this one only asks for it.
        "model_reasoning_effort": "low",
    })
}

/// What `draw` asks.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    pub prompt: String,
    /// Pictures to start from or to keep to.
    pub references: Vec<ImageInput>,
}

/// The conversation of one picture, for as long as somebody wants it. When
/// nobody does any more — it is made, or the session that asked was
/// stopped — what still runs in it is stopped and Codex lets go of it.
struct Making {
    state: AppState,
    process: u64,
    id: String,
    /// Its turn is over.
    done: bool,
}

impl Drop for Making {
    fn drop(&mut self) {
        self.state.chatgpt.drawing.forget(&self.id);
        let Ok(tasks) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (state, process, done) = (self.state.clone(), self.process, self.done);
        let id = std::mem::take(&mut self.id);
        tasks.spawn(async move {
            let rpc = &state.chatgpt.rpc;
            if !done {
                // Whichever turn runs.
                let stop = json!({ "threadId": id, "turnId": "" });
                let _ = rpc.call_in(process, "turn/interrupt", stop).await;
            }
            let _ = rpc
                .call_in(process, "thread/unsubscribe", json!({ "threadId": id }))
                .await;
        });
    }
}

/// Have ChatGPT make a picture.
pub async fn draw(state: &AppState, ask: Ask) -> ApiResult<images::Bytes> {
    let references = crate::claude::owned::validate_images(&ask.references)?;
    if ask.prompt.trim().is_empty() || ask.prompt.len() > PROMPT_MAX {
        return Err(ApiError::unprocessable(
            "invalid_prompt",
            format!("Describe the picture, in at most {PROMPT_MAX} bytes."),
        ));
    }
    // Nowhere: it has no folder to look at.
    let nowhere = std::env::temp_dir().join("mother-claude-pictures");
    let made = tokio::fs::create_dir_all(&nowhere).await;
    made.map_err(|e| ApiError::internal(format!("No folder for the picture: {e}")))?;
    let cwd = nowhere.to_string_lossy().into_owned();
    let rpc = &state.chatgpt.rpc;
    let own = rpc
        .call(
            state,
            "config/read",
            json!({ "cwd": cwd, "excludeOrigins": true }),
        )
        .await
        .map_err(rpc_error)?;
    let params = json!({
        "cwd": cwd,
        "ephemeral": true,
        "approvalPolicy": "never",
        "approvalsReviewer": "user",
        "sandbox": "read-only",
        "serviceName": "mother_claude",
        "developerInstructions": ONLY_A_PICTURE,
        "config": config(own.get("config").unwrap_or(&Value::Null)),
    });
    let (process, answer) = rpc
        .call_at(state, "thread/start", params)
        .await
        .map_err(rpc_error)?;
    let id = threads::thread_id(&answer)?;
    let wait = state.chatgpt.drawing.begin(process, &id);
    let mut making = Making {
        state: state.clone(),
        process,
        id: id.clone(),
        done: false,
    };
    let end = turn(state, process, &id, &ask.prompt, &references, wait).await;
    making.done = end.is_ok();
    drop(making);
    if end.as_ref().is_ok_and(|e| e.used_up) {
        account::refused(state, None);
        // (What it made before that is there.)
        if end.as_ref().is_ok_and(|e| e.picture.is_none()) {
            let until = state.chatgpt.account.used_up().flatten();
            let why = elsewhere::used_up(until, super::now_ms());
            return Err(ApiError::conflict(
                "chatgpt_limit",
                format!("ChatGPT {why}"),
            ));
        }
    }
    let root = images::made_in(state);
    let made = tokio::task::spawn_blocking(move || picture_of(end?, root.as_deref()));
    made.await.map_err(|e| ApiError::internal(e.to_string()))?
}

/// Its one turn.
async fn turn(
    state: &AppState,
    process: u64,
    id: &str,
    prompt: &str,
    references: &[ImageInput],
    wait: oneshot::Receiver<End>,
) -> ApiResult<End> {
    let rpc = &state.chatgpt.rpc;
    let input = threads::input_of(prompt, references);
    rpc.call_in(
        process,
        "turn/start",
        json!({ "threadId": id, "input": input }),
    )
    .await
    .map_err(rpc_error)?;
    match tokio::time::timeout(LIMIT, wait).await {
        Ok(Ok(end)) => Ok(end),
        Ok(Err(_)) => Err(rpc_error(RpcError::Gone(None))),
        Err(_) => Err(ApiError::new(
            axum::http::StatusCode::GATEWAY_TIMEOUT,
            "chatgpt_timeout",
            "ChatGPT did not finish the picture in five minutes.",
        )),
    }
}

/// The picture of an end, or why there is none.
fn picture_of(end: End, root: Option<&std::path::Path>) -> ApiResult<images::Bytes> {
    let none = |why: String| ApiError::conflict("no_picture", why);
    let Some(item) = end.picture else {
        let why = end.error.or(end.said).unwrap_or_default();
        let why: String = why.trim().chars().take(WHY_MAX).collect();
        return Err(none(if why.is_empty() {
            "ChatGPT made no picture.".into()
        } else {
            format!("ChatGPT made no picture: {why}")
        }));
    };
    let failure = item.get("failure").filter(|f| !f.is_null());
    if failure.and_then(|f| f.get("type")).and_then(Value::as_str) == Some("usageLimitExceeded") {
        return Err(ApiError::conflict(
            "chatgpt_limit",
            "The limit for pictures of the user's ChatGPT plan is reached for now (the Accounts \
             page says until when).",
        ));
    }
    let said = failure
        .and_then(|f| f.get("message"))
        .and_then(Value::as_str);
    images::picture_from(&item, 0, root).ok_or_else(|| {
        none(match said {
            Some(why) => format!("ChatGPT could not make the picture: {why}"),
            None => "The picture could not be read from ChatGPT.".into(),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";

    fn told(d: &Drawing, method: &str, more: Value) -> bool {
        let mut params = json!({ "threadId": ID });
        for (k, v) in more.as_object().unwrap() {
            params[k] = v.clone();
        }
        d.told(method, &params)
    }

    #[test]
    fn a_picture_is_heard_of_until_its_turn_ends() {
        let d = Drawing::default();
        let item = json!({ "item": { "type": "agentMessage", "id": "m", "text": "Here." } });
        assert!(!told(&d, "item/completed", item.clone()), "nobody's");
        let mut wait = d.begin(1, ID);
        assert!(d.any() && d.has(ID));
        d.clear(0);
        assert!(d.any(), "another Codex ended");
        let picture = json!({ "type": "imageGeneration", "id": "i", "savedPath": "/x.png" });
        assert!(told(&d, "item/completed", json!({ "item": picture })));
        assert!(told(&d, "item/completed", item));
        assert!(wait.try_recv().is_err(), "not yet");
        assert!(told(
            &d,
            "turn/completed",
            json!({ "turn": { "error": null } })
        ));
        let end = wait.try_recv().unwrap();
        assert_eq!(end.said.as_deref(), Some("Here."));
        assert_eq!(end.picture.unwrap()["savedPath"], "/x.png");
        d.clear(1);
        assert!(!d.any());
    }

    #[test]
    fn without_one_it_says_why() {
        let why = |end: End| {
            let e = picture_of(end, None).unwrap_err();
            (e.code, e.message)
        };
        let said = End {
            said: Some(" I can't draw that. ".into()),
            ..End::default()
        };
        let (code, m) = why(said);
        assert_eq!(code, "no_picture");
        assert_eq!(m, "ChatGPT made no picture: I can't draw that.");
        let limit = json!({ "type": "imageGeneration", "id": "i",
            "failure": { "type": "usageLimitExceeded", "message": "x" } });
        let reached = End {
            picture: Some(limit),
            ..End::default()
        };
        assert_eq!(why(reached).0, "chatgpt_limit");
        assert_eq!(why(End::default()).1, "ChatGPT made no picture.");
    }

    #[test]
    fn nothing_of_the_persons_own_takes_part() {
        let c = config(&json!({ "mcp_servers": { "github": {}, "node_repl": {} },
            "plugins": { "mail@x": {} } }));
        for server in ["github", "node_repl"] {
            assert_eq!(c["mcp_servers"][server]["enabled"], false);
        }
        assert_eq!(c["plugins"]["mail@x"]["enabled"], false);
        assert_eq!(c["plugins"]["browser@openai-bundled"]["enabled"], false);
        assert!(c["mcp_servers"].get(super::super::tools::SERVER).is_none());
        // Nor can it look at a file of theirs: the sandbox alone would let
        // it read any.
        for eye in ["shell_tool", "unified_exec", "view_image"] {
            assert_eq!(c["features"][eye], false, "{eye}");
        }
    }
}
