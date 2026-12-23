//! Conversations of the ChatGPT app: finding one, bringing it in, and going
//! on in a copy (docs/CHATGPT.md). Mother Claude lists only the ones it runs;
//! these are looked up when a person asks.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};

use super::routes::rpc_error;
use super::threads::{self, Kept};
use crate::claude::model::Access;
use crate::claude::owned::{launch_cwd, Caller};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Conversations per page.
const PAGE: usize = 30;

/// A conversation in the ChatGPT app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Elsewhere {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub updated_at: i64,
    /// It is in Mother Claude's list already.
    pub here: bool,
    /// Its folder is on this computer.
    pub folder_here: bool,
}

/// A page of them, the most recent first.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub conversations: Vec<Elsewhere>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn clip(s: &str, max: usize) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() <= max {
        return line.to_string();
    }
    let mut out: String = line.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// One of `thread/list`. `None`: an agent's own thread, or one without an id
/// or a folder.
fn parse(thread: &Value) -> Option<Elsewhere> {
    let id = text(thread, "id").filter(|id| crate::claude::ids::is_session_id(id))?;
    if text(thread, "parentThreadId").is_some() {
        return None;
    }
    let name = text(thread, "name")
        .or_else(|| text(thread, "preview"))
        .map(|n| clip(n, 120))?;
    Some(Elsewhere {
        id: id.to_string(),
        name,
        cwd: text(thread, "cwd")?.to_string(),
        updated_at: ["recencyAt", "updatedAt", "createdAt"]
            .iter()
            .find_map(|k| thread.get(k).and_then(Value::as_i64))
            .unwrap_or(0)
            .saturating_mul(1000),
        here: false,
        folder_here: false,
    })
}

/// The ChatGPT app's conversations, those with `search` in them when it is
/// given.
pub async fn list(state: &AppState, search: Option<&str>, after: Option<&str>) -> ApiResult<Page> {
    let mut params = json!({ "limit": PAGE, "archived": false });
    if let Some(q) = search.map(str::trim).filter(|q| !q.is_empty()) {
        params["searchTerm"] = json!(q.chars().take(200).collect::<String>());
    }
    if let Some(c) = after.filter(|c| c.len() <= 4096) {
        params["cursor"] = json!(c);
    }
    let answer = state
        .chatgpt
        .rpc
        .call(state, "thread/list", params)
        .await
        .map_err(rpc_error)?;
    let mut conversations: Vec<Elsewhere> = answer
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse)
        .collect();
    for c in &mut conversations {
        c.here = state.chatgpt.threads.has(&c.id);
        c.folder_here = Path::new(&c.cwd).is_dir();
    }
    Ok(Page {
        conversations,
        next: text(&answer, "nextCursor").map(str::to_string),
    })
}

/// Bring one in: it stays the same conversation, in the ChatGPT app and
/// here. `folder`: where it works from now on, when its own is not here.
pub async fn bring(
    state: &AppState,
    caller: Caller,
    id: &str,
    access: Access,
    folder: Option<&str>,
) -> ApiResult<()> {
    crate::claude::ids::require_session_id(id)?;
    if state.chatgpt.threads.has(id) {
        return threads::reopen(state, id).await;
    }
    let answer = state
        .chatgpt
        .rpc
        .call(state, "thread/read", json!({ "threadId": id }))
        .await
        .map_err(rpc_error)?;
    let found = answer.get("thread").and_then(parse).ok_or_else(|| {
        ApiError::not_found(
            "no_conversation",
            "ChatGPT has no such conversation on this computer.",
        )
    })?;
    let cwd = folder
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .unwrap_or(&found.cwd);
    if !Path::new(cwd).is_dir() {
        return Err(ApiError::conflict(
            "folder_elsewhere",
            format!("{cwd} is not on this computer. Choose the folder it works in here."),
        )
        .with("recorded", cwd.to_string()));
    }
    let cwd = launch_cwd(&state.home, cwd, caller)?;
    threads::add(
        state,
        Kept {
            id: found.id,
            cwd,
            name: Some(found.name),
            access,
            created_at: answer
                .get("thread")
                .and_then(|t| t.get("createdAt"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .saturating_mul(1000),
            active_at: chrono::Utc::now().timestamp_millis(),
            open: true,
            brought: true,
            ..Kept::default()
        },
    )
    .await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";

    #[test]
    fn a_conversation_is_named_and_agents_are_left_out() {
        let found = parse(
            &json!({ "id": ID, "name": null, "preview": "\nWrite a post\nabout",
            "cwd": "/work", "recencyAt": null, "updatedAt": 17 }),
        )
        .unwrap();
        assert_eq!(
            (found.name.as_str(), found.updated_at),
            ("Write a post", 17_000)
        );
        for other in [
            json!({ "id": ID, "preview": "x", "cwd": "/w", "parentThreadId": "p" }),
            json!({ "id": "../x", "preview": "x", "cwd": "/w" }),
            json!({ "id": ID, "preview": "", "cwd": "/w" }),
            json!({ "id": ID, "preview": "x" }),
        ] {
            assert_eq!(parse(&other), None);
        }
    }
}
