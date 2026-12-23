//! What ChatGPT asks before it goes beyond what it may do, as cards
//! (docs/CHATGPT.md): a command outside its sandbox, a change outside its
//! folder, more access, a question of its own, an app's tool.
//!
//! Each becomes an item of `crate::pending` (`source: chat-gpt`), so the
//! dashboard, the phone, the saved permissions and the rules about dangerous
//! actions treat it as they treat Claude's. Nothing is allowed because it
//! could not be asked: a question nobody answers, or that this build does not
//! know, is refused.

use serde_json::{json, Value};

use super::events;
use super::rpc::Asked;
use crate::claude::model::{PendingItem, PendingKind, PendingSource, Question, QuestionOption};
use crate::pending::{self, Decision, WaitEnd};
use crate::state::AppState;

/// The name on the card of an ask for more access. Not a tool: no saved
/// permission answers it (`pending::rules`).
pub const ACCESS: &str = "Access";

/// Files a small card names; the full one shows them all.
const NAMED_MAX: usize = 5;

/// Why changing (`write`) or reading these paths is dangerous, the first
/// reason found.
fn danger_of(tool: &str, paths: &[String], cwd: Option<&str>) -> Option<String> {
    paths.iter().find_map(|p| {
        let one = PendingItem {
            tool_name: Some(tool.into()),
            input: Some(json!({ "file_path": p })),
            ..PendingItem::default()
        };
        pending::classify_dangerous(&one, cwd)
    })
}

/// What to answer Codex, for allowed and refused.
#[derive(Debug, Clone, PartialEq)]
enum Reply {
    /// `{decision}`: a command, a change.
    Decision,
    /// The access it asked for, for this turn.
    Access(Value),
    /// Answers by question id.
    Answers(Vec<(String, String)>),
    /// An app's or a server's own form.
    Form,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// A question of Codex as a card, and how its answer goes back. `None`: one
/// this build does not know.
fn item_for(
    method: &str,
    params: &Value,
    owner: &str,
    running: Option<&Value>,
    cwd: Option<&str>,
) -> Option<(PendingItem, Reply)> {
    let base = |kind: PendingKind, title: String| PendingItem {
        session_id: owner.to_string(),
        kind,
        source: PendingSource::ChatGpt,
        tool_use_id: text(params, "itemId").map(str::to_string),
        title,
        ..PendingItem::default()
    };
    let reason = text(params, "reason").map(|r| clip(r, 600));
    match method {
        "item/commandExecution/requestApproval" => {
            // It wants to reach a site from inside its sandbox.
            let host = params
                .get("networkApprovalContext")
                .and_then(|n| text(n, "host"));
            if let Some(host) = host {
                let mut item = base(
                    PendingKind::Permission,
                    format!("ChatGPT wants to reach {host}"),
                );
                item.tool_name = Some("WebFetch".into());
                item.input = Some(json!({
                    "url": format!("https://{host}/"), "description": reason,
                }));
                item.detail = reason.or_else(|| Some(host.to_string()));
                return Some((item, Reply::Decision));
            }
            let command = events::plain_command(text(params, "command").unwrap_or(""));
            let mut item = base(
                PendingKind::Permission,
                "ChatGPT wants to run a command".into(),
            );
            item.tool_name = Some("Bash".into());
            // What it would run, never only why: the small cards and the
            // phone's notification show nothing else.
            item.detail = Some(clip(&command, 600)).filter(|c| !c.is_empty());
            let mut input = json!({ "command": command });
            if let Some(why) = reason {
                input["description"] = json!(why);
            }
            item.input = Some(input);
            Some((item, Reply::Decision))
        }
        "item/fileChange/requestApproval" => {
            let changes: Vec<&Value> = running
                .and_then(|i| i.get("changes"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|c| text(c, "path").is_some())
                .collect();
            let paths: Vec<String> = changes
                .iter()
                .filter_map(|c| text(c, "path"))
                .chain(text(params, "grantRoot"))
                .map(str::to_string)
                .collect();
            let mut item = base(
                PendingKind::Permission,
                match paths.len() {
                    0 | 1 => "ChatGPT wants to change a file".into(),
                    n => format!("ChatGPT wants to change {n} files"),
                },
            );
            item.tool_name = Some("Edit".into());
            // A card is as dangerous as the worst file it changes.
            item.dangerous_reason = danger_of("Edit", &paths, cwd);
            item.dangerous = item.dangerous_reason.is_some();
            let mut named: Vec<String> = paths.iter().take(NAMED_MAX).cloned().collect();
            if paths.len() > NAMED_MAX {
                named.push(format!("… +{}", paths.len() - NAMED_MAX));
            }
            item.detail = Some(named.join("\n"))
                .filter(|d| !d.is_empty())
                .or(reason.clone());
            let shown: Vec<Value> = changes
                .iter()
                .map(|c| json!({ "path": text(c, "path"), "hunks": events::change_hunks(c) }))
                .collect();
            item.input = Some(json!({
                "file_path": paths.first(), "files": paths, "changes": shown,
                "description": reason,
            }));
            Some((item, Reply::Decision))
        }
        "item/permissions/requestApproval" => {
            let asked = params.get("permissions").cloned().unwrap_or(Value::Null);
            let paths = |key: &str| {
                asked
                    .get("fileSystem")
                    .and_then(|f| f.get(key))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            };
            let (write, read) = (paths("write"), paths("read"));
            let network = asked
                .get("network")
                .and_then(|n| n.get("enabled"))
                .and_then(Value::as_bool)
                == Some(true);
            let mut wants = Vec::new();
            if !write.is_empty() {
                wants.push(format!("change files in {}", write.join(", ")));
            }
            if !read.is_empty() {
                wants.push(format!("read {}", read.join(", ")));
            }
            if network {
                wants.push("use the network".into());
            }
            if wants.is_empty() {
                return None;
            }
            let mut item = base(
                PendingKind::Permission,
                "ChatGPT asks for more access for this answer".into(),
            );
            item.tool_name = Some(ACCESS.into());
            // The rules about sensitive places hold for each it names.
            item.dangerous_reason =
                danger_of("Edit", &write, cwd).or_else(|| danger_of("Read", &read, cwd));
            item.dangerous = item.dangerous_reason.is_some();
            item.detail = Some(clip(
                &match &reason {
                    Some(r) => format!("{}\n{r}", wants.join("; ")),
                    None => wants.join("; "),
                },
                600,
            ));
            item.input = Some(json!({
                "write": write, "read": read, "network": network,
                "description": reason,
            }));
            Some((item, Reply::Access(asked)))
        }
        "item/tool/requestUserInput" => {
            let questions: Vec<(String, Question)> = params
                .get("questions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|q| {
                    let id = text(q, "id")?.to_string();
                    Some((
                        id,
                        Question {
                            question: text(q, "question")?.to_string(),
                            header: text(q, "header").map(str::to_string),
                            options: q
                                .get("options")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(|o| {
                                    Some(QuestionOption {
                                        label: text(o, "label")?.to_string(),
                                        description: text(o, "description").map(str::to_string),
                                    })
                                })
                                .collect(),
                            multi_select: false,
                        },
                    ))
                })
                .collect();
            let first = questions.first()?.1.question.clone();
            let mut item = base(PendingKind::Question, clip(&first, 240));
            item.tool_name = Some("AskUserQuestion".into());
            let ids = questions
                .iter()
                .map(|(id, q)| (id.clone(), q.question.clone()))
                .collect();
            item.questions = Some(questions.into_iter().map(|(_, q)| q).collect());
            Some((item, Reply::Answers(ids)))
        }
        "mcpServer/elicitation/request" => {
            let server = text(params, "serverName").unwrap_or("An app");
            let message = text(params, "message").map(|m| clip(m, 600));
            let mode = text(params, "mode").unwrap_or("");
            // A page to open, or a check of who the person is: that is the
            // ChatGPT app's to do.
            if !matches!(mode, "form" | "openai/form" | "openaiForm") {
                return None;
            }
            let meta = params.get("_meta").unwrap_or(&Value::Null);
            let fields = params
                .get("requestedSchema")
                .and_then(|s| s.get("properties"))
                .and_then(Value::as_object)
                .map_or(0, serde_json::Map::len);
            // An app's tool waits for a yes: nothing to fill in. Only one that
            // says which tool it is is a permission: the yes may be kept, and
            // that is for this tool alone.
            let tool = text(meta, "tool_name")
                .or_else(|| text(meta, "tool_title"))
                .filter(|_| text(meta, "codex_approval_kind").is_some());
            if let Some(tool) = tool {
                let mut item = base(
                    PendingKind::Permission,
                    format!(
                        "ChatGPT wants to use {}",
                        text(meta, "connector_name").unwrap_or(server)
                    ),
                );
                item.tool_name = Some(format!("mcp__{server}__{tool}"));
                item.detail = message;
                item.input = Some(
                    meta.get("tool_params")
                        .filter(|p| p.is_object())
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                );
                return Some((item, Reply::Form));
            }
            // A form to fill in, or a plain yes or no: a question either way,
            // which no permission answers.
            let title = if fields == 0 {
                format!("{server} asks")
            } else {
                format!("{server} asks for input")
            };
            let mut item = base(PendingKind::Elicitation, title);
            item.detail = message.clone();
            item.input = Some(json!({
                "mcpServerName": server,
                "mode": "form",
                "message": message,
                "requestedSchema": params.get("requestedSchema").cloned().unwrap_or(Value::Null),
            }));
            Some((item, Reply::Form))
        }
        _ => None,
    }
}

/// The answer in Codex's words.
fn reply_of(reply: &Reply, decision: &Decision) -> Value {
    let yes = decision.is_allow();
    match reply {
        Reply::Decision => json!({ "decision": match (yes, decision.interrupt) {
            (true, _) => "accept",
            (false, false) => "decline",
            (false, true) => "cancel",
        } }),
        Reply::Access(asked) => {
            let mut granted = serde_json::Map::new();
            if yes {
                for key in ["network", "fileSystem"] {
                    if let Some(v) = asked.get(key).filter(|v| !v.is_null()) {
                        granted.insert(key.into(), v.clone());
                    }
                }
            }
            json!({ "permissions": granted, "scope": "turn" })
        }
        Reply::Answers(ids) => {
            let given = decision.answers.as_ref();
            let answers: serde_json::Map<String, Value> = ids
                .iter()
                .map(|(id, question)| {
                    let said = given
                        .and_then(|a| a.get(question))
                        .filter(|_| yes)
                        .cloned()
                        .or_else(|| decision.message.clone().filter(|m| !m.trim().is_empty()));
                    let said: Vec<String> = said.into_iter().collect();
                    (id.clone(), json!({ "answers": said }))
                })
                .collect();
            json!({ "answers": answers })
        }
        Reply::Form => {
            if yes {
                let content = decision
                    .content
                    .clone()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                json!({ "action": "accept", "content": content, "_meta": null })
            } else {
                json!({ "action": "decline", "content": null, "_meta": null })
            }
        }
    }
}

/// Codex asks something about a conversation. On the reader: the card waits
/// in a task of its own.
pub async fn asked(state: &AppState, asked: Asked, method: &str, params: Value) {
    let threads = &state.chatgpt.threads;
    let owner = params
        .get("threadId")
        .and_then(Value::as_str)
        .and_then(|t| threads.owner_of(t));
    let made = owner.as_deref().and_then(|id| {
        let running = text(&params, "itemId").and_then(|item| threads.running_item(id, item));
        item_for(
            method,
            &params,
            id,
            running.as_ref(),
            threads.cwd_of(id).as_deref(),
        )
    });
    let Some((item, reply)) = made else {
        tracing::debug!(
            method,
            "Codex asked something Mother Claude does not answer"
        );
        state
            .chatgpt
            .rpc
            .refuse(&asked, "Mother Claude does not answer this.")
            .await;
        return;
    };
    let state = state.clone();
    tokio::spawn(async move {
        let id = item.session_id.clone();
        let (guard, rx) = pending::raise(&state, item).await;
        state
            .chatgpt
            .threads
            .cards
            .put(&asked, guard.id().to_string());
        let decision = match pending::wait_end(rx, pending::DEFAULT_TIMEOUT).await {
            WaitEnd::Decided(d) => d,
            WaitEnd::TimedOut => {
                guard.expire();
                Decision::deny(None)
            }
            // Withdrawn: the turn ended, or Codex has its answer.
            WaitEnd::Closed => {
                state.chatgpt.threads.cards.take(&asked);
                return;
            }
        };
        state.chatgpt.threads.cards.take(&asked);
        state
            .chatgpt
            .rpc
            .answer(&asked, reply_of(&reply, &decision))
            .await;
        if decision.is_allow() || matches!(reply, Reply::Answers(_)) {
            return;
        }
        let said = if decision.interrupt {
            // Only a command's or a change's no ends the turn by itself.
            match reply {
                Reply::Decision => Ok(()),
                _ => super::threads::interrupt(&state, &id).await,
            }
        } else if let Some(why) = decision.message.filter(|m| !m.trim().is_empty()) {
            // Codex takes a no without a reason: the reason is a message to
            // the same turn.
            super::threads::send(&state, &id, &why, &[])
                .await
                .map(|_| ())
        } else {
            Ok(())
        };
        if let Err(e) = said {
            tracing::debug!(session = %id, code = %e.code, "what came with a no was not told");
        }
    });
}

/// `serverRequest/resolved`: Codex does not wait for this answer any more.
pub async fn resolved(state: &AppState, params: &Value) {
    let Some(request) = params.get("requestId") else {
        return;
    };
    if let Some(card) = state.chatgpt.threads.cards.take_request(request) {
        pending::withdraw(state, &card, "answered elsewhere").await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";

    fn made(method: &str, params: Value) -> (PendingItem, Reply) {
        item_for(method, &params, ID, None, Some("/work")).expect("a card")
    }

    #[test]
    fn a_command_is_asked_as_claudes_are() {
        let (item, reply) = made(
            "item/commandExecution/requestApproval",
            json!({ "itemId": "exec-1", "reason": "It needs the network.",
                "command": "/bin/zsh -lc 'curl -sI https://example.com | head -1'" }),
        );
        assert_eq!(item.tool_name.as_deref(), Some("Bash"));
        assert_eq!(item.source, PendingSource::ChatGpt);
        assert_eq!(item.tool_use_id.as_deref(), Some("exec-1"));
        let command = "curl -sI https://example.com | head -1";
        assert_eq!(item.detail.as_deref(), Some(command), "never only why");
        let input = item.input.unwrap();
        assert_eq!(input["command"], command);
        assert_eq!(input["description"], "It needs the network.");
        assert_eq!(
            reply_of(&reply, &Decision::allow()),
            json!({ "decision": "accept" })
        );
        assert_eq!(
            reply_of(&reply, &Decision::deny(None)),
            json!({ "decision": "decline" })
        );
        let stop = Decision {
            interrupt: true,
            ..Decision::deny(None)
        };
        assert_eq!(reply_of(&reply, &stop), json!({ "decision": "cancel" }));
    }

    #[test]
    fn a_site_is_asked_by_its_name() {
        let (item, _) = made(
            "item/commandExecution/requestApproval",
            json!({ "command": "curl x", "networkApprovalContext": { "host": "docs.rs", "protocol": "https" } }),
        );
        assert_eq!(item.title, "ChatGPT wants to reach docs.rs");
        assert_eq!(item.input.unwrap()["url"], "https://docs.rs/");
    }

    #[test]
    fn a_change_is_as_dangerous_as_its_worst_file() {
        let card = |second: &str| {
            let running = json!({ "changes": [
                { "path": "/work/a.txt", "kind": { "type": "add" }, "diff": "hello\n" },
                { "path": second } ] });
            item_for(
                "item/fileChange/requestApproval",
                &json!({ "itemId": "x" }),
                ID,
                Some(&running),
                Some("/work"),
            )
            .unwrap()
            .0
        };
        let item = card("/work/.git/hooks/pre-commit");
        assert_eq!(item.title, "ChatGPT wants to change 2 files");
        assert!(item.dangerous && item.dangerous_reason.is_some());
        let item = card("/work/b.txt");
        assert!(!item.dangerous);
        let input = item.input.unwrap();
        assert_eq!(item.detail.as_deref(), Some("/work/a.txt\n/work/b.txt"));
        assert_eq!(input["files"], json!(["/work/a.txt", "/work/b.txt"]));
        assert_eq!(input["changes"][0]["hunks"][0]["lines"], json!(["+hello"]));
    }

    #[test]
    fn more_access_is_given_as_asked_and_for_this_turn() {
        let asked = json!({ "network": { "enabled": true },
            "fileSystem": { "read": null, "write": ["/other"] } });
        let (item, reply) = made(
            "item/permissions/requestApproval",
            json!({ "permissions": asked, "reason": null }),
        );
        assert_eq!(item.tool_name.as_deref(), Some(ACCESS));
        assert!(!item.dangerous);
        assert_eq!(
            item.input.unwrap(),
            json!({ "write": ["/other"], "read": [], "network": true, "description": null })
        );
        assert!(item
            .detail
            .unwrap()
            .contains("change files in /other; use the network"));
        assert_eq!(
            reply_of(&reply, &Decision::allow()),
            json!({ "permissions": asked, "scope": "turn" })
        );
        assert_eq!(
            reply_of(&reply, &Decision::deny(None)),
            json!({ "permissions": {}, "scope": "turn" })
        );
        let (item, _) = made(
            "item/permissions/requestApproval",
            json!({ "permissions": { "fileSystem": { "write": ["/other", "/work/.git/hooks"] } } }),
        );
        assert!(item.dangerous, "as the worst folder it names");
        assert!(item_for(
            "item/permissions/requestApproval",
            &json!({ "permissions": {} }),
            ID,
            None,
            None
        )
        .is_none());
    }

    #[test]
    fn its_questions_are_answered_by_their_ids() {
        let (item, reply) = made(
            "item/tool/requestUserInput",
            json!({ "questions": [
                { "id": "q1", "header": "Tone", "question": "Which tone?", "isOther": true,
                  "options": [{ "label": "Warm", "description": "Friendly" }] },
                { "id": "q2", "question": "How long?", "options": null } ] }),
        );
        assert_eq!(item.kind, PendingKind::Question);
        assert_eq!(item.questions.as_ref().unwrap().len(), 2);
        let said = Decision {
            answers: Some([("Which tone?".to_string(), "Warm".to_string())].into()),
            ..Decision::allow()
        };
        assert_eq!(
            reply_of(&reply, &said),
            json!({ "answers": { "q1": { "answers": ["Warm"] }, "q2": { "answers": [] } } })
        );
    }

    #[test]
    fn an_apps_tool_is_a_yes_or_no() {
        let (item, reply) = made(
            "mcpServer/elicitation/request",
            json!({ "serverName": "codex_apps", "mode": "form", "message": "Create the issue?",
                "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "issue_create",
                    "connector_name": "GitHub", "tool_params": { "title": "x" } },
                "requestedSchema": { "type": "object", "properties": {} } }),
        );
        assert_eq!(item.kind, PendingKind::Permission);
        assert_eq!(item.title, "ChatGPT wants to use GitHub");
        assert_eq!(
            item.tool_name.as_deref(),
            Some("mcp__codex_apps__issue_create")
        );
        assert_eq!(reply_of(&reply, &Decision::allow())["action"], "accept");
        assert_eq!(reply_of(&reply, &Decision::deny(None))["action"], "decline");

        let (item, _) = made(
            "mcpServer/elicitation/request",
            json!({ "serverName": "x", "mode": "form", "message": "Which one?",
                "requestedSchema": { "type": "object", "properties": { "a": { "type": "string" } } } }),
        );
        assert_eq!(item.kind, PendingKind::Elicitation);
        assert_eq!(item.input.unwrap()["message"], "Which one?");

        // A plain yes or no is a question of its own each time: a permission
        // for one would answer every later one of that server unseen.
        for meta in [
            json!({}),
            json!({ "codex_approval_kind": "mcp_tool_call" }),
            json!({ "tool_name": "drop" }),
        ] {
            let (item, reply) = made(
                "mcpServer/elicitation/request",
                json!({ "serverName": "db", "mode": "form", "message": "Drop table users?",
                    "_meta": meta, "requestedSchema": { "type": "object", "properties": {} } }),
            );
            assert_eq!(item.kind, PendingKind::Elicitation);
            assert_eq!(item.tool_name, None);
            assert_eq!(item.title, "db asks");
            assert_eq!(item.detail.as_deref(), Some("Drop table users?"));
            assert_eq!(reply_of(&reply, &Decision::allow())["action"], "accept");
            assert_eq!(reply_of(&reply, &Decision::deny(None))["action"], "decline");
        }
    }

    #[test]
    fn what_it_does_not_know_is_no_card() {
        for (method, params) in [
            ("item/tool/call", json!({})),
            (
                "mcpServer/elicitation/request",
                json!({ "mode": "url", "url": "https://x" }),
            ),
            ("item/tool/requestUserInput", json!({ "questions": [] })),
            ("something/new", json!({})),
        ] {
            assert!(
                item_for(method, &params, ID, None, None).is_none(),
                "{method}"
            );
        }
    }
}
