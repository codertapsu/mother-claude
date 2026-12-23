//! ChatGPT and Claude together (docs/CHATGPT.md): a ChatGPT conversation
//! calls Mother Claude's own tools as itself, and nobody else does with its
//! secret.

use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use super::Test;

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

    // Letting go and taking up again: the same conversation, still itself.
    mother_claude_lib::chatgpt::threads::sweep(&t.st, std::time::Duration::ZERO).await;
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
