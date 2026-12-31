//! ChatGPT and Claude together (docs/CHATGPT.md): a ChatGPT conversation
//! calls Mother Claude's own tools as itself, and nobody else does with its
//! secret; the two ask each other, once a person allows it; and it works in
//! the person's browser by the rules Claude's sessions do. Against the fake
//! Codex, the fake `claude` and a fake extension.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mother_claude_lib::chatgpt;
use mother_claude_lib::claude::owned;
use mother_claude_lib::mcp::{self, ToolCtx};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use super::{folder, Test};
use crate::extension::{next_of, paired, send, set_mode};

/// A Claude session that calls Mother Claude's tools.
pub const CLAUDE: &str = "a0ee0000-1111-4222-8333-444455556666";

impl Test {
    /// What `call` (`[mc …]`) of the conversation `id` came back with.
    async fn calls_tool(&self, id: &str, call: &str) -> Value {
        self.send(id, &format!("[mc {call}]")).await;
        self.done(id).await;
        let events = self.events(id).await;
        let result = events
            .iter()
            .rev()
            .find(|e| e["kind"] == "result")
            .unwrap_or_else(|| panic!("a result: {events:#?}"));
        result["result"].clone()
    }

    async fn tool_json(&self, id: &str, call: &str) -> Value {
        self.calls_tool(id, call).await;
        self.last_result(id).await
    }

    /// The last tool's result in it, read as JSON.
    async fn last_result(&self, id: &str) -> Value {
        let events = self.events(id).await;
        let last = events.iter().rev().find(|e| e["kind"] == "result");
        let r = last.unwrap_or_else(|| panic!("a result: {events:#?}"));
        let text = r["result"]["text"].as_str().unwrap_or("");
        serde_json::from_str(text).unwrap_or_else(|_| r.clone())
    }

    /// A Claude session Mother Claude runs, its first turn done.
    pub async fn claude(&self) -> (String, PathBuf) {
        let dir = folder();
        let body = json!({ "cwd": dir, "prompt": "hello" });
        let (code, v) = self.api(Method::POST, "/sessions", body).await;
        assert_eq!(code, StatusCode::CREATED, "{v}");
        let id = v["id"].as_str().unwrap().to_string();
        for _ in 0..400 {
            if owned::live_state(&self.st, &id).is_some_and(|l| l.started && !l.turn_active) {
                return (id, dir);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the Claude session does not answer");
    }

    /// Claude Code was used in `dir`, as its own settings say.
    fn trust(&self, dir: &Path) {
        let mut v = json!({ "projects": {} });
        v["projects"][dir.to_str().unwrap()] = json!({ "hasTrustDialogAccepted": true });
        std::fs::write(self.st.home.claude_json(), v.to_string()).unwrap();
    }

    /// The session [`CLAUDE`] calls a tool.
    pub fn claude_calls(&self, tool: &'static str, args: Value) -> tokio::task::JoinHandle<Value> {
        self.claude_calls_in(&std::env::temp_dir(), tool, args)
    }

    pub fn claude_calls_in(
        &self,
        cwd: &Path,
        tool: &'static str,
        args: Value,
    ) -> tokio::task::JoinHandle<Value> {
        let st = self.st.clone();
        let cwd = cwd.to_string_lossy().into_owned();
        tokio::spawn(async move {
            st.mark_owned(CLAUDE, &cwd, 1).await;
            let caller = mcp::Caller {
                session_id: Some(CLAUDE.into()),
                cwd: Some(cwd),
                owned: true,
                ..Default::default()
            };
            let ctx = ToolCtx { state: st, caller };
            let out = mcp::registry().call(tool, ctx, args).await.unwrap();
            serde_json::to_value(out).unwrap()
        })
    }

    /// The card on a session's page about another session.
    pub async fn asked(&self, id: &str) -> Value {
        for _ in 0..400 {
            let card = self.st.pending.list(id).into_iter().next();
            if let Some(card) = card {
                return serde_json::to_value(card).unwrap();
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no card on {id}");
    }

    /// The secret the conversation's last opening gave Codex.
    fn secret(&self, method: &str) -> String {
        let p = self.last_call(method);
        p["config"]["mcp_servers"]["mother_claude"]["http_headers"]["Authorization"]
            .as_str()
            .unwrap()
            .strip_prefix("Bearer ")
            .unwrap()
            .to_string()
    }
}

#[tokio::test]
async fn a_conversation_calls_mother_claudes_tools_as_itself() {
    let t = Test::on(json!({})).await;
    let one = t.talk("one").await;
    t.done(&one).await;
    let two = t.talk("two").await;
    t.done(&two).await;
    for id in [&one, &two] {
        let me = t.tool_json(id, "mc_session").await;
        assert_eq!(
            (&me["session"], &me["assistant"]),
            (&json!(id), &json!("chatgpt"))
        );
        assert_eq!(me["access"], "folder");
        assert!(me.get("account").is_none(), "{me}");
    }
    // It is shown as Claude's calls of them are.
    let events = t.events(&one).await;
    let tool = events.iter().find(|e| e["kind"] == "tool").unwrap();
    assert_eq!(
        tool["tool"]["name"],
        "mcp__plugin_mother-claude_mc__mc_session"
    );

    // Only the tools meant for ChatGPT are there.
    let offered = t.calls_tool(&one, "list").await;
    let offered = offered["text"].as_str().unwrap();
    assert!(offered.contains("mc_ping"));
    for not in ["machine_run", "team_template_propose", "task_create"] {
        assert!(!offered.contains(not), "{offered}");
    }
    let refused = t.calls_tool(&one, "machine_list").await;
    assert_eq!(refused["isError"], true, "{refused}");

    // Another process with its secret is nobody, and it opens nothing else.
    let secret = t.secret("thread/start");
    let call = |path: &str, method: Method| {
        t.http
            .request(method, format!("{}{path}", t.base))
            .bearer_auth(&secret)
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": "mc_ping", "arguments": {} } }))
            .send()
    };
    let r = call("/mcp", Method::POST).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        v["result"]["structuredContent"]["session"],
        Value::Null,
        "{v}"
    );
    for path in ["/api/sessions", "/api/chatgpt", "/hooks/event"] {
        let r = call(path, Method::GET).await.unwrap();
        assert!(!r.status().is_success(), "{path}: {}", r.status());
    }

    // However the secret is written, it names a ChatGPT conversation or
    // opens nothing: never a session of Claude's.
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let r = t.http.post(format!("{}/mcp", t.base)).json(&list);
    let r = r.header("authorization", format!("bearer  {secret}"));
    let v: Value = r.send().await.unwrap().json().await.unwrap();
    let tools = v["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|x| x["name"] == "session_list"));
    assert!(!tools.iter().any(|x| x["name"] == "machine_run"), "{v}");
    let r = t.http.post(format!("{}/mcp?token={secret}", t.base));
    let r = r.json(&list).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);

    // Letting go and taking up again: the same conversation, still itself.
    t.let_go().await;
    let me = t.tool_json(&one, "mc_session").await;
    assert_eq!(me["session"], json!(one));

    // Out of the list, its secret is nobody's.
    let gone = t.secret("thread/resume");
    t.api(Method::POST, &format!("/sessions/{one}/rm"), json!({}))
        .await;
    let r = t
        .http
        .post(format!("{}/mcp", t.base))
        .bearer_auth(&gone)
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn with_the_tools_off_a_conversation_has_none() {
    let t = Test::on(json!({})).await;
    t.st.mcp.set_enabled(false).unwrap();
    let id = t.talk("hello").await;
    t.done(&id).await;
    let p = t.last_call("thread/start");
    assert!(p["config"]["mcp_servers"].get("mother_claude").is_none());
}

/// The user messages the fake `claude` in `dir` read.
fn claude_heard(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("fake-claude.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|l| l["in"]["type"] == "user")
        .filter_map(|l| {
            l["in"]["message"]["content"][0]["text"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

#[tokio::test]
async fn chatgpt_asks_a_claude_session_once_the_person_allows_it() {
    let t =
        Test::on(json!({ "config": { "developer_instructions": "Answer in Vietnamese." } })).await;
    let (claude, dir) = t.claude().await;
    let id = t.talk("The launch post").await;
    t.done(&id).await;
    // It is told what the tools are for, after the person's own words.
    let told = t.last_call("thread/start")["developerInstructions"].clone();
    let told = told.as_str().unwrap();
    assert!(told.starts_with("Answer in Vietnamese.\n\n"), "{told}");
    assert!(told.contains("session_ask"), "{told}");

    let ask = |question: &str| {
        let args = json!({ "session": claude, "question": question, "timeout_s": 20 });
        format!("[mc session_ask {args}]")
    };
    t.send(&id, &ask("What is new?")).await;
    let card = t.card(&id).await;
    assert_eq!(
        (&card["source"], &card["toolName"]),
        (&json!("session"), &json!("session_ask"))
    );
    assert_eq!(card["input"]["fromAssistant"], "chatgpt");
    assert!(card["input"].get("assistant").is_none(), "Claude's: {card}");
    let detail = card["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("What Claude says there goes to ChatGPT (OpenAI)."),
        "{detail}"
    );
    t.respond(&id, &card, json!({ "decision": "allow" })).await;
    t.done(&id).await;
    let answer = t.last_result(&id).await;
    assert_eq!(answer["finished"], true, "{answer}");
    assert_eq!(answer["answer"], "You asked: What is new?");
    // Claude knows who asked.
    let heard = claude_heard(&dir).pop().unwrap();
    assert!(
        heard.starts_with("[Question from the ChatGPT conversation “The launch post”"),
        "{heard}"
    );
    assert!(
        heard.contains(&format!("session_send to {id} on")),
        "{heard}"
    );

    // A no is a no, and Claude hears nothing of it.
    t.send(&id, &ask("And the prices?")).await;
    let card = t.card(&id).await;
    let no = json!({ "decision": "deny", "message": "Not the prices" });
    t.respond(&id, &card, no).await;
    t.done(&id).await;
    let events = t.events(&id).await;
    let last = events.iter().rev().find(|e| e["kind"] == "result").unwrap();
    assert_eq!(last["result"]["isError"], true);
    let why = last["result"]["text"].as_str().unwrap();
    assert!(why.contains("Not the prices"), "{why}");
    assert!(!claude_heard(&dir).iter().any(|m| m.contains("prices")));
}

#[tokio::test]
async fn chatgpt_asks_before_it_sees_which_sessions_there_are() {
    let t = Test::on(json!({})).await;
    let (claude, dir) = t.claude().await;
    let id = t.talk("The launch post").await;
    t.done(&id).await;
    for allowed in [false, true] {
        t.send(&id, "[mc session_list {}]").await;
        let card = t.card(&id).await;
        assert_eq!(card["title"], "See which sessions you have");
        assert_eq!(card["input"]["action"], "list");
        let decision = if allowed { "allow" } else { "deny" };
        t.respond(&id, &card, json!({ "decision": decision })).await;
        t.done(&id).await;
        let v = t.last_result(&id).await;
        let rows = v["sessions"].as_array();
        assert_eq!(rows.is_some(), allowed, "{v}");
        let Some(rows) = rows else { continue };
        let row = rows.iter().find(|r| r["id"] == claude.as_str()).unwrap();
        // What it is called, never where it is.
        assert!(row.get("folder").is_none(), "{row}");
        assert!(row.get("assistant").is_none(), "Claude's: {row}");
        assert!(!v.to_string().contains(dir.to_str().unwrap()), "{v}");
        assert_eq!(v["you"]["id"], json!(id));
    }

    // Claude sees it in its own list, which asks nobody.
    let out = t.claude_calls("session_list", json!({})).await.unwrap();
    let rows = out["structuredContent"]["sessions"].as_array().unwrap();
    let row = rows.iter().find(|r| r["id"] == id.as_str()).unwrap();
    assert_eq!(
        (&row["assistant"], &row["reach"], &row["surface"]),
        (&json!("chatgpt"), &json!("owned"), &json!("chatgpt"))
    );
    assert!(row["folder"].is_string());
}

#[tokio::test]
async fn a_claude_session_asks_chatgpt_once_the_person_allows_it() {
    let t = Test::on(json!({})).await;
    let id = t.talk("The launch post").await;
    t.done(&id).await;
    let ask = |question: &str| {
        t.claude_calls(
            "session_ask",
            json!({ "session": id, "question": question, "timeout_s": 20 }),
        )
    };
    let call = ask("[think] [say Two short lines.]");
    let card = t.asked(CLAUDE).await;
    assert_eq!(
        card["title"],
        "Ask the ChatGPT conversation “The launch post”"
    );
    assert_eq!(card["input"]["assistant"], "chatgpt");
    assert!(card["detail"]
        .as_str()
        .unwrap()
        .starts_with("It goes to ChatGPT (OpenAI)."));
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(
        (&v["finished"], &v["answer"], &v["delivered"]),
        (&json!(true), &json!("Two short lines."), &json!("sent"))
    );
    let prompts = t.lines(&id, &["prompt"]).await;
    assert!(
        prompts[1].starts_with("prompt: [Question from the session “"),
        "{prompts:?}"
    );

    // What was said is read back.
    let call = t.claude_calls("session_read", json!({ "session": id, "last": 1 }));
    let card = t.asked(CLAUDE).await;
    assert_eq!(
        card["title"],
        "Read the ChatGPT conversation “The launch post”"
    );
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let out = call.await.unwrap();
    let read = out["content"][0]["text"].as_str().unwrap();
    assert!(
        read.starts_with("ChatGPT conversation “The launch post” ("),
        "{read}"
    );
    assert!(read.ends_with("Two short lines."), "{read}");

    // Stopped by the person: the one who asked hears that, at once.
    let call = ask("[wait]");
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    t.api(
        Method::POST,
        &format!("/sessions/{id}/interrupt"),
        json!({}),
    )
    .await;
    let v = call.await.unwrap()["structuredContent"].clone();
    assert!(v.get("answer").is_none(), "{v}");
    assert!(
        v["note"].as_str().unwrap().contains("It was stopped."),
        "{v}"
    );
}

#[tokio::test]
async fn an_answer_is_the_one_to_the_question() {
    // Opening the conversation again takes a moment.
    let t = Test::on(json!({ "slow": { "thread/resume": 0.3 } })).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    t.let_go().await;
    let ask = json!({ "session": id, "question": "[say The new one.]", "timeout_s": 20 });
    let call = t.claude_calls("session_ask", ask);
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    while t.calls("thread/resume") == 0 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // An earlier turn is over only now, before the question went in.
    let old = mcp::sessions::TurnEnd {
        count: t.st.mcp.turns().over(&id),
        text: Some("The old one.".into()),
        ..Default::default()
    };
    t.st.mcp.turns().note(&id, old);
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(v["answer"], "The new one.", "{v}");
}

#[tokio::test]
async fn two_that_ask_at_once_each_get_their_own_answer() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    let ask = |question: &str| {
        let ask = json!({ "session": id, "question": question, "timeout_s": 20 });
        t.claude_calls("session_ask", ask)
    };
    let allow = async || {
        let card = t.asked(CLAUDE).await;
        let yes = json!({ "decision": "allow" });
        t.respond(CLAUDE, &card, yes).await;
    };
    // The second goes into the turn that works on the first.
    let first = ask("[wait] [say For the first.]");
    allow().await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    let second = ask("[say For the second.]");
    allow().await;
    for (call, want) in [(first, "For the first."), (second, "For the second.")] {
        let v = call.await.unwrap()["structuredContent"].clone();
        assert_eq!(v["answer"], want, "{v}");
    }
    assert_eq!(t.calls("turn/start"), 2, "one turn took both");
}

#[tokio::test]
async fn chatgpt_hears_no_name_the_person_was_not_asked_about() {
    let t = Test::on(json!({})).await;
    // A project another session works on (one in a temporary folder is none).
    let place = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let dir = place.path().join("the-app");
    std::fs::create_dir(&dir).unwrap();
    let project = "the-app";
    let cwd = dir.to_string_lossy().into_owned();
    t.st.mark_owned(CLAUDE, &cwd, 1).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    let start = format!(r#"session_start {{"project":"{project}","prompt":"hi"}}"#);
    // Refused there, or started: it does not hear where it is.
    t.send(&id, &format!("[mc {start}]")).await;
    let card = t.asked(&id).await;
    t.respond(&id, &card, json!({ "decision": "allow" })).await;
    t.done(&id).await;
    let said = t.last_result(&id).await.to_string();
    assert!(said.contains("untrusted_cwd"), "{said}");
    assert!(!said.contains(&cwd), "{said}");
    t.trust(&dir);
    t.send(&id, &format!("[mc {start}]")).await;
    let card = t.asked(&id).await;
    t.respond(&id, &card, json!({ "decision": "allow" })).await;
    t.done(&id).await;
    let v = t.last_result(&id).await;
    assert_eq!(
        (&v["started"], &v["project"]),
        (&json!(true), &json!(project))
    );
    assert!(v.get("folder").is_none(), "{v}");
    // Nor which computers there are.
    let call = r#"session_send {"session":"x","computer":"Nowhere","message":"hi"}"#;
    let v = t.calls_tool(&id, call).await;
    let why = v["text"].as_str().unwrap();
    assert!(why.contains("No computer called \"Nowhere\""), "{why}");
}

#[tokio::test]
async fn a_closed_conversation_goes_on_with_a_message_unless_it_may_not() {
    let t = Test::on(json!({})).await;
    let id = t.talk("The launch post").await;
    t.done(&id).await;
    t.api(Method::POST, &format!("/sessions/{id}/stop"), json!({}))
        .await;
    let send = |start: bool| {
        t.claude_calls(
            "session_send",
            json!({ "session": id, "message": "One more line.", "start_if_ended": start }),
        )
    };
    let call = send(false);
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let out = call.await.unwrap();
    assert_eq!(out["isError"], true, "{out}");
    assert!(out["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("(ended)"));

    let call = send(true);
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(v["delivered"], "started", "{v}");
    assert_eq!(v["session"], json!(id), "the same conversation");
    t.done(&id).await;
}

#[tokio::test]
async fn a_claude_session_starts_a_conversation_and_gets_its_pictures() {
    let t = Test::on(json!({})).await;
    let dir = folder();
    // Somebody not at the desktop starts only where Claude Code was used.
    t.trust(&dir);
    let start = |assistant: &str| {
        let words = "Draw the launch picture. [picture A rocket] [say Here it is.]";
        t.claude_calls(
            "session_start",
            json!({ "folder": dir, "assistant": assistant, "prompt": words,
                    "wait": true, "timeout_s": 20 }),
        )
    };
    let out = start("gemini").await.unwrap();
    assert!(out["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("(invalid_arguments)"));

    let call = start("chatgpt");
    let card = t.asked(CLAUDE).await;
    assert_eq!(card["toolName"], "session_start");
    assert_eq!(card["input"]["assistant"], "chatgpt");
    let title = card["title"].as_str().unwrap();
    assert!(
        title.starts_with("Start a ChatGPT conversation in "),
        "{title}"
    );
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(
        (&v["assistant"], &v["finished"], &v["answer"]),
        (&json!("chatgpt"), &json!(true), &json!("Here it is.")),
        "{v}"
    );
    let picture = v["pictures"][0].as_str().unwrap();
    assert!(Path::new(picture).is_file(), "{picture}");
    let id = v["session"].as_str().unwrap();
    let s = t.session(id).await;
    assert_eq!(
        (&s["assistant"], &s["access"]),
        (&json!("chatgpt"), &json!("folder"))
    );
    // Named by what it was asked, not by who asked.
    assert!(
        s["name"]
            .as_str()
            .unwrap()
            .starts_with("Draw the launch picture."),
        "{s}"
    );

    // Off: said before anybody is asked.
    chatgpt::set_enabled(&t.st, false).await.unwrap();
    let out = start("chatgpt").await.unwrap();
    let why = out["content"][0]["text"].as_str().unwrap();
    assert!(why.contains("(chatgpt_off)"), "{why}");
}

#[tokio::test]
async fn once_remembered_the_two_talk_without_asking() {
    let t = Test::on(json!({})).await;
    let (claude, _) = t.claude().await;
    let id = t.talk("The launch post").await;
    t.done(&id).await;
    // Sessions may talk without asking, but nobody said Claude and ChatGPT.
    let (code, rule) = t
        .api(
            Method::POST,
            "/permissions",
            json!({ "kind": "sessions", "scope": "computer" }),
        )
        .await;
    assert_eq!(code, StatusCode::CREATED, "{rule}");
    t.send(&id, "[mc session_list {}]").await;
    let card = t.card(&id).await;
    assert_eq!(card["grant"]["crossing"], true, "{card}");
    let remember = json!({ "decision": "allow", "remember": { "scope": "session" } });
    t.respond(&id, &card, remember).await;
    t.done(&id).await;
    // From this conversation, from now on.
    let args = json!({ "session": claude, "question": "What is new?", "timeout_s": 20 });
    let v = t.tool_json(&id, &format!("session_ask {args}")).await;
    assert_eq!(v["answer"], "You asked: What is new?", "{v}");
    let by = v["approvedBy"].as_str().unwrap();
    assert!(by.contains("also between Claude and ChatGPT"), "{by}");

    // Not from a Claude session, until Settings says so for all.
    let ask = || {
        t.claude_calls(
            "session_ask",
            json!({ "session": id, "question": "[say Fine.]", "timeout_s": 20 }),
        )
    };
    let call = ask();
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "deny" }))
        .await;
    assert_eq!(call.await.unwrap()["isError"], true);
    let path = format!("/permissions/{}", rule["id"].as_str().unwrap());
    let (code, _) = t
        .api(Method::PATCH, &path, json!({ "crossing": true }))
        .await;
    assert_eq!(code, StatusCode::OK);
    let v = ask().await.unwrap()["structuredContent"].clone();
    assert_eq!(v["answer"], "Fine.", "{v}");
}

#[tokio::test]
async fn it_works_in_the_persons_browser_by_the_same_rules() {
    let t = Test::on(json!({})).await;
    let id = t.talk("Post it").await;
    t.done(&id).await;
    // The ChatGPT app's own browser stays off: this is its only one.
    let config = t.last_call("thread/start")["config"].clone();
    assert_eq!(
        config["plugins"]["browser@openai-bundled"]["enabled"],
        false
    );
    let none = t.calls_tool(&id, "browser_tabs {}").await;
    let why = none["text"].as_str().unwrap();
    assert!(why.contains("(no_browser)"), "{why}");

    // A tab group of its own, that says whose it is; a site nobody opened is
    // off for it too.
    let (mut ws, _, _) = paired(&t.base, &t.st).await;
    let go = r#"[mc browser_navigate {"url": "https://example.test/new"}]"#;
    t.send(&id, go).await;
    let open = next_of(&mut ws, "lease.open").await;
    assert_eq!(open["session"]["id"], json!(id));
    assert_eq!(open["session"]["title"], "ChatGPT · Post it");
    send(
        &mut ws,
        json!({ "type": "lease.opened", "id": open["id"], "lease": open["lease"], "groupId": 5 }),
    )
    .await;
    t.done(&id).await;
    let events = t.events(&id).await;
    let off = events.iter().rev().find(|e| e["kind"] == "result").unwrap();
    assert_eq!(off["result"]["isError"], true);
    let why = off["result"]["text"].as_str().unwrap();
    assert!(why.contains("(site_off)"), "{why}");

    // One that may be read.
    set_mode(&t.st, "https://example.test", "read").await;
    t.send(&id, "[mc browser_snapshot {}]").await;
    for data in [
        json!({ "tabs": [{ "tabId": 7, "url": "https://example.test/a", "title": "Example",
                           "active": true, "inLease": true }] }),
        json!({ "snapshot": "- main\n  - link \"Home\" [ref=e1]", "title": "Example",
                "url": "https://example.test/a", "truncated": false, "nodes": 1 }),
    ] {
        let cmd = next_of(&mut ws, "command").await;
        send(
            &mut ws,
            json!({ "type": "result", "id": cmd["id"], "ok": true, "data": data }),
        )
        .await;
    }
    let s = t.done(&id).await;
    let events = t.events(&id).await;
    let read = events.iter().rev().find(|e| e["kind"] == "result").unwrap();
    let text = read["result"]["text"].as_str().unwrap();
    assert!(text.contains("[ref=e1]"), "{text}");
    // Its page and the list show its tabs, as Claude's do.
    assert_eq!(s["browser"]["tabs"], 1, "{s:#}");
    // The side panel can connect it, and tells it with its own tools' names.
    let rows = {
        send(&mut ws, json!({ "type": "sessions", "id": "s1" })).await;
        next_of(&mut ws, "ok").await["data"]["sessions"].clone()
    };
    let row = &rows[0];
    assert_eq!(
        (
            &row["id"],
            &row["surface"],
            &row["hasTools"],
            &row["canTell"]
        ),
        (&json!(id), &json!("ChatGPT"), &json!(true), &json!(true))
    );
    // OpenAI refuses what was told from here: Claude goes on with it, and asks
    // before it does more than change files.
    let s = t.session(&id).await;
    let cwd = PathBuf::from(s["cwd"].as_str().unwrap());
    t.trust(&cwd);
    let tell = json!({ "type": "session.tell", "id": "t0", "session": id,
                       "message": "[limit] Post it." });
    send(&mut ws, tell).await;
    next_of(&mut ws, "ok").await;
    let mut log = String::new();
    for _ in 0..400 {
        log = std::fs::read_to_string(cwd.join("fake-claude.log")).unwrap_or_default();
        if log.contains("Post it.") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(log.contains("Post it.") && log.contains("acceptEdits"));
    assert!(!log.contains("bypassPermissions"), "{log}");
    // Its plan used up, Claude goes on with it, maybe without asking anybody:
    // nothing goes there from a browser.
    let full =
        json!({ "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 4_070_908_800_i64 });
    let limits = json!({ "rateLimits": { "limitId": "codex", "primary": full } });
    chatgpt::account::told(&t.st, "account/rateLimits/updated", &limits);
    send(&mut ws, json!({ "type": "sessions", "id": "s2" })).await;
    let rows = next_of(&mut ws, "ok").await["data"]["sessions"].clone();
    let its = |r: &&Value| r["id"] == json!(id);
    let row = rows.as_array().unwrap().iter().find(its).unwrap();
    assert_eq!(row["canTell"], false, "{rows}");
    let why = row["whyNot"].as_str().unwrap();
    assert!(why.starts_with("ChatGPT's plan is used up"), "{why}");
    let tell = json!({ "type": "session.tell", "id": "t1", "session": id, "message": "Post it." });
    send(&mut ws, tell).await;
    assert_eq!(next_of(&mut ws, "error").await["code"], "used_up");
}

/// OpenAI refuses it at 99 % of the plan's window: the session hears until when
/// there is none, and so does everybody else.
#[tokio::test]
async fn a_picture_that_is_refused_as_the_plan_is_used_up_says_until_when() {
    let t = Test::on(json!({})).await;
    let dir = folder();
    let call = t.claude_calls_in(
        &dir,
        "image_create",
        json!({ "prompt": "[limit] A rocket" }),
    );
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let out = call.await.unwrap();
    assert_eq!(out["isError"], true, "{out}");
    let why = out["content"][0]["text"].as_str().unwrap();
    assert!(why.contains("ChatGPT has used up its plan until "), "{why}");
    assert!(why.contains("(chatgpt_limit)"), "{why}");
    let v = t.status().await;
    assert_eq!(v["usedUp"], true, "{v:#}");
    // One it had made by then is there all the same.
    let t = Test::on(json!({})).await;
    let made = json!({ "prompt": "[picture A rocket] [limit]" });
    let call = t.claude_calls_in(&dir, "image_create", made);
    let card = t.asked(CLAUDE).await;
    t.respond(CLAUDE, &card, json!({ "decision": "allow" }))
        .await;
    let out = call.await.unwrap();
    assert_ne!(out["isError"], true, "{out}");
    let file = out["structuredContent"]["path"].as_str().unwrap();
    assert!(Path::new(file).is_file(), "{out}");
}

/// The size of the PNG a tool answered (`path`): its header says it.
fn size_of(answer: &Value) -> (u32, u32) {
    let file = std::fs::read(answer["path"].as_str().unwrap()).unwrap();
    let at = |i: usize| u32::from_be_bytes(file[i..i + 4].try_into().unwrap());
    (at(16), at(20))
}

#[tokio::test]
async fn a_claude_session_gets_a_picture_into_its_folder() {
    let t = Test::on(json!({ "config": { "mcp_servers": { "github": {} } } })).await;
    let dir = folder();
    std::fs::write(dir.join("logo.png"), b"\x89PNG\r\n\x1a\n logo").unwrap();
    std::fs::write(dir.join("notes.png"), "words").unwrap();
    let draw = |args: Value| t.claude_calls_in(&dir, "image_create", args);
    let refused = |out: &Value| {
        assert_eq!(out["isError"], true, "{out}");
        out["content"][0]["text"].as_str().unwrap().to_string()
    };

    // What cannot be is said before anybody is asked.
    for (args, code) in [
        (
            json!({ "prompt": "x", "folder": "../out" }),
            "invalid_folder",
        ),
        (
            json!({ "prompt": "x", "references": ["notes.png"] }),
            "invalid_reference",
        ),
        (
            json!({ "prompt": "x", "references": ["/etc/hosts"] }),
            "upload_refused",
        ),
        (json!({ "prompt": " " }), "invalid_arguments"),
    ] {
        let why = refused(&draw(args).await.unwrap());
        assert!(why.contains(&format!("({code})")), "{code}: {why}");
    }

    let args = json!({ "prompt": "[picture A rocket] over the sea", "name": "Launch day",
                       "references": ["logo.png"], "folder": "social/post" });
    let call = draw(args.clone());
    let card = t.asked(CLAUDE).await;
    assert_eq!(card["title"], "Make a picture with ChatGPT");
    assert_eq!(card["toolName"], "image_create");
    assert_eq!(card["input"]["action"], "picture");
    let says = card["input"]["message"].as_str().unwrap();
    assert!(says.ends_with("It is shown: logo.png"), "{says}");
    assert_eq!(t.calls("thread/start"), 0, "nothing left yet");
    let remember = json!({ "decision": "allow", "remember": { "scope": "session" } });
    t.respond(CLAUDE, &card, remember).await;
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(v["file"], "social/post/launch-day.png", "{v}");
    assert_eq!(v["madeFrom"], "A rocket");
    let saved = std::fs::read(v["path"].as_str().unwrap()).unwrap();
    assert!(saved.starts_with(b"\x89PNG"));

    // Made in a conversation that is kept nowhere, sees nothing and brings
    // nothing of the person's.
    let p = t.last_call("thread/start");
    assert_eq!(
        (&p["ephemeral"], &p["sandbox"], &p["approvalPolicy"]),
        (&json!(true), &json!("read-only"), &json!("never"))
    );
    assert_eq!(p["config"]["mcp_servers"]["github"]["enabled"], false);
    assert!(p["config"]["mcp_servers"].get("mother_claude").is_none());
    let sent = t.last_call("turn/start");
    assert!(sent["input"][1]["url"]
        .as_str()
        .unwrap()
        .starts_with("data:image/png;base64,"));
    let (_, list) = t.api(Method::GET, "/sessions?scope=all", json!({})).await;
    assert!(
        !list.to_string().contains("\"assistant\":\"chatgpt\""),
        "no session of it: {list}"
    );

    // Remembered: the next asks nobody, and is never written over the first.
    let v = draw(args).await.unwrap()["structuredContent"].clone();
    assert_eq!(v["file"], "social/post/launch-day-2.png", "{v}");
    assert!(!t.st.chatgpt.is_needed(), "Codex may end again");

    // Of a certain size: drawn in its proportions, and the file has it exactly.
    let args = json!({ "prompt": "[picture A sail]", "name": "sail", "size": "120 x 63" });
    let v = draw(args).await.unwrap()["structuredContent"].clone();
    assert_eq!(size_of(&v), (120, 63), "{v}");
    let said = t.last_call("turn/start")["input"][0]["text"].to_string();
    assert!(said.contains("landscape, 120 by 63 pixels"), "{said}");

    // None made: why, in ChatGPT's words.
    let out = draw(json!({ "prompt": "[say I can't draw that.]" }))
        .await
        .unwrap();
    let why = refused(&out);
    assert!(
        why.contains("ChatGPT made no picture: I can't draw that."),
        "{why}"
    );
    let out = draw(json!({ "prompt": "[nopicture]" })).await.unwrap();
    assert!(refused(&out).contains("(chatgpt_limit)"), "{out}");

    // It is there only while ChatGPT is turned on, and never for ChatGPT.
    assert!(mcp::sessions::listed(&t.st, "image_create"));
    assert!(!chatgpt::tools::offers("image_create"));
    chatgpt::set_enabled(&t.st, false).await.unwrap();
    assert!(!mcp::sessions::listed(&t.st, "image_create"));
    let out = draw(json!({ "prompt": "x" })).await.unwrap();
    assert!(refused(&out).contains("(chatgpt_off)"), "{out}");
}

#[tokio::test]
async fn a_picture_it_made_becomes_a_file_where_it_may_write() {
    let t = Test::on(json!({})).await;
    let cwd = folder();
    let start = json!({ "assistant": "chatgpt", "cwd": cwd, "access": "folder", "prompt": "hi" });
    let (code, v) = t.api(Method::POST, "/sessions", start).await;
    assert_eq!(code, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    t.done(&id).await;
    let offered = t.calls_tool(&id, "list").await;
    let names = offered["text"].as_str().unwrap();
    assert!(names.contains("image_save"), "{names}");
    assert!(
        !mcp::Caller::default().may_use("image_save"),
        "Claude has none"
    );

    // None yet; then the one it just made, in the same turn, under a name
    // from its words, into the usual folder. It may write there: no card.
    let none = t.calls_tool(&id, "image_save {}").await;
    assert!(
        none["text"].as_str().unwrap().contains("(no_picture)"),
        "{none}"
    );
    t.send(&id, "[picture A red kite][mc image_save {}]").await;
    t.done(&id).await;
    let v = t.last_result(&id).await;
    assert_eq!(v["file"], "pictures/a-red-kite.png", "{v}");
    let saved = std::fs::read(v["path"].as_str().unwrap()).unwrap();
    assert!(saved.starts_with(b"\x89PNG"));

    // An earlier one, in a later turn; a new version only over the old one
    // when it says so.
    t.send(&id, "[picture A blue boat]").await;
    t.done(&id).await;
    let v = t
        .tool_json(
            &id,
            r#"image_save {"which": 2, "name": "kite_v2.png", "folder": "art"}"#,
        )
        .await;
    assert_eq!(v["file"], "art/kite_v2.png", "{v}");
    let again = r#"image_save {"name": "kite_v2", "folder": "art"}"#;
    assert_eq!(t.tool_json(&id, again).await["file"], "art/kite_v2-2.png");
    let over = r#"image_save {"name": "kite_v2", "folder": "art", "replace": true}"#;
    assert_eq!(t.tool_json(&id, over).await["file"], "art/kite_v2.png");
    assert_eq!(std::fs::read_dir(cwd.join("art")).unwrap().count(), 2);
    // In the size it is needed in, whatever ChatGPT made.
    let sized = r#"image_save {"name": "cover", "folder": "art", "size": "64x32"}"#;
    let v = t.tool_json(&id, sized).await;
    assert_eq!(size_of(&v), (64, 32), "{v}");
    let told = v["size"].as_str().unwrap();
    assert!(told.starts_with("64x32: made from "), "{told}");
    for (args, code) in [
        (r#"{"which": 3}"#, "no_picture"),
        (r#"{"which": 0}"#, "invalid_arguments"),
        (r#"{"size": "large"}"#, "invalid_arguments"),
        (r#"{"folder": "../out"}"#, "invalid_folder"),
    ] {
        let out = t.calls_tool(&id, &format!("image_save {args}")).await;
        let why = out["text"].as_str().unwrap();
        assert!(why.contains(&format!("({code})")), "{args}: {why}");
    }
    // It looks at a file of its folder, however large, in a size it can take —
    // and at a part of it.
    let mut large = Vec::new();
    let mut encoder = png::Encoder::new(&mut large, 3000, 2000);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![90; 3000 * 2000 * 3]).unwrap();
    writer.finish().unwrap();
    std::fs::write(cwd.join("art/large.png"), &large).unwrap();
    assert!(names.contains("image_show"), "{names}");
    assert!(!mcp::Caller::default().may_use("image_show"), "nor this");
    let looks = |args: &str| {
        let call = format!("image_show {args}");
        let (t, id) = (&t, &id);
        async move { t.calls_tool(id, &call).await }
    };
    let out = looks(r#"{"file": "art/large.png"}"#).await;
    let said = out["text"].as_str().unwrap();
    assert!(
        said.contains("large.png is 3000 x 2000 pixels") && said.contains("shown at 1280 x 853"),
        "{out}"
    );
    let part =
        r#"{"file": "art/large.png", "part": {"x": 100, "y": 50, "width": 400, "height": 300}}"#;
    let out = looks(part).await;
    let said = out["text"].as_str().unwrap();
    assert!(
        said.contains("the part of 400 x 300 from 100, 50 on"),
        "{out}"
    );
    std::fs::write(cwd.join("notes.md"), "No picture.").unwrap();
    std::fs::write(cwd.parent().unwrap().join("beside.png"), &large).unwrap();
    for (args, code) in [
        (r#"{"file": "art/gone.png"}"#, "not_found"),
        (r#"{"file": "notes.md"}"#, "no_picture"),
        (r#"{"file": "../beside.png"}"#, "no_picture"),
        (
            r#"{"file": "art/large.png", "part": "left"}"#,
            "invalid_arguments",
        ),
        (r#"{}"#, "invalid_arguments"),
    ] {
        let out = looks(args).await;
        let why = out["text"].as_str().unwrap();
        assert!(why.contains(&format!("({code})")), "{args}: {why}");
    }
    // A place that is dangerous to change is the user's to allow.
    let sly = r#"[mc image_save {"folder": ".claude/skills/art"}]"#;
    t.send(&id, sly).await;
    let card = t.asked(&id).await;
    assert_eq!(card["dangerous"], true, "{card}");
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    t.done(&id).await;
    assert!(!cwd.join(".claude").exists());

    // One that may only read asks first, as for any change of a file.
    let (code, v) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/access"),
            json!({ "access": "read" }),
        )
        .await;
    assert_eq!(code, StatusCode::OK, "{v}");
    for (decision, there) in [("deny", false), ("allow", true)] {
        t.send(&id, r#"[mc image_save {"name": "boat"}]"#).await;
        let card = t.asked(&id).await;
        assert_eq!(card["title"], "ChatGPT wants to save a picture");
        assert_eq!(
            (&card["source"], &card["toolName"]),
            (&json!("chatgpt"), &json!("Write"))
        );
        let file = card["input"]["file_path"].as_str().unwrap();
        assert!(file.ends_with("pictures/boat.png"), "{card}");
        t.respond(&id, &card, json!({ "decision": decision })).await;
        t.done(&id).await;
        assert_eq!(cwd.join("pictures/boat.png").exists(), there);
    }
}
