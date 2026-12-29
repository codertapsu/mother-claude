//! The Claude API on an API server (docs/CLAUDE-API.md), offline: a fake Node
//! host (`tests/fixtures/fake-bridge-host.js`) answers bare conversations with
//! the API's own stream events. Requests go over HTTP exactly as a client of
//! the Claude API sends them; nothing runs Claude or binds 5612.

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use mother_claude_lib::bridge::claude_api::{purge, routes, sweep};
use mother_claude_lib::bridge::control::{self, BridgeDefaults};
use mother_claude_lib::bridge::{BridgeConfig, TokenPolicy};
use mother_claude_lib::claude::secrets::Secret;
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::header::HeaderMap;
use reqwest::StatusCode;
use serde_json::{json, Value};

fn host_log() -> PathBuf {
    static LOG: OnceLock<PathBuf> = OnceLock::new();
    LOG.get_or_init(|| {
        let dir = kept::tempdir().unwrap().keep();
        let log = dir.join("host.log");
        let fake =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-bridge-host.js");
        std::env::set_var("MOTHER_CLAUDE_BRIDGE_HOST_PATH", &fake);
        std::env::set_var("FAKE_BRIDGE_LOG", &log);
        log
    })
    .clone()
}

/// What the host was sent, `op` for `id`.
fn host_ops(op: &str, id: &str) -> Vec<Value> {
    std::fs::read_to_string(host_log())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["op"] == op && r["sessionId"] == id)
        .collect()
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{addr}")
}

struct Fixture {
    st: AppState,
    /// The dashboard (main app port).
    app: String,
    _home: tempfile::TempDir,
    scratch: tempfile::TempDir,
}

async fn boot() -> Fixture {
    host_log();
    let home = kept::tempdir().unwrap();
    let scratch = kept::tempdir().unwrap();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(scratch.path().join("app-data"));
    let st = Inner::with_bridge_config(
        ClaudeHome::with_base(home.path()),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        auth,
        BridgeConfig {
            enabled: true,
            port: Some(0),
            token: TokenPolicy::Local,
            api_key: None,
            allowed_origins: Vec::new(),
        },
    );
    let app = serve(mother_claude_lib::server::router(st.clone())).await;
    Fixture {
        st,
        app,
        _home: home,
        scratch,
    }
}

impl Fixture {
    async fn start(&self, defaults: BridgeDefaults) -> String {
        control::start(&self.st, defaults).await.unwrap();
        let port = self.st.bridge.main().bound_port().unwrap();
        format!("http://127.0.0.1:{port}")
    }

    fn desktop(&self) -> String {
        self.st.auth.token.clone()
    }
}

/// A Claude API call as an SDK makes it: `anthropic-version`, an
/// `x-api-key` (any; Mother Claude never uses it), more `headers`.
async fn messages(
    api: &str,
    body: Value,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Value) {
    let mut r = reqwest::Client::new()
        .post(format!("{api}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json");
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("x-api-key"))
    {
        r = r.header("x-api-key", "not-a-real-anthropic-key");
    }
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let resp = r.json(&body).send().await.unwrap();
    let status = resp.status();
    let h = resp.headers().clone();
    let text = resp.text().await.unwrap_or_default();
    (
        status,
        h,
        serde_json::from_str(&text).unwrap_or(Value::Null),
    )
}

/// The phases an answer's `Server-Timing` header names, in order.
fn phases(h: &HeaderMap) -> Vec<String> {
    h.get("server-timing")
        .map(|v| {
            v.to_str()
                .unwrap()
                .split(", ")
                .map(|p| p.split(';').next().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn conversation(h: &HeaderMap) -> String {
    h.get("x-conversation-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

fn text_of(message: &Value) -> String {
    message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| b["text"].as_str())
        .collect()
}

async fn dashboard(
    f: &Fixture,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let c = reqwest::Client::new();
    let url = format!("{}{path}", f.app);
    let mut r = match method {
        "GET" => c.get(url),
        "DELETE" => c.delete(url),
        _ => c.post(url),
    }
    .bearer_auth(f.desktop());
    if let Some(b) = body {
        r = r.json(&b);
    }
    let resp = r.send().await.unwrap();
    let s = resp.status();
    let text = resp.text().await.unwrap_or_default();
    (s, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// A whole exchange as a client of the Claude API has it: an answer, the
/// history sent back continuing the same conversation, a stream, a
/// conversation named with only its next message, and an edited history
/// branching off.
#[tokio::test]
async fn the_messages_api_answers_and_conversations_go_on() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;

    let first = json!({ "role": "user", "content": "Hello" });
    let (s, h, a1) = messages(
        &api,
        json!({ "model": "claude-sonnet-5-5", "max_tokens": 256, "messages": [first.clone()] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a1}");
    assert_eq!(a1["type"], "message");
    assert_eq!(a1["role"], "assistant");
    assert_eq!(a1["model"], "claude-sonnet-5-5");
    assert_eq!(text_of(&a1), "Echo (turn 1): Hello");
    assert_eq!(a1["stop_reason"], "end_turn");
    assert_eq!(a1["usage"]["input_tokens"], 10);
    assert_eq!(a1["usage"]["output_tokens"], 5);
    assert!(a1["id"].as_str().unwrap().starts_with("msg_"));
    assert!(h["request-id"].to_str().unwrap().starts_with("req_mc"));
    let id = conversation(&h);
    assert_eq!(id.len(), 36);
    // Where its time went: a new conversation started Claude Code.
    assert_eq!(
        phases(&h),
        ["mc", "open", "start", "ttft", "gen", "total"],
        "{:?}",
        h.get("server-timing")
    );
    // The model alone: the client's system prompt (none), no Claude Code
    // tools, max_tokens as the output cap.
    let created = &host_ops("session.create", &id)[0];
    assert_eq!(created["bare"], true);
    assert_eq!(created["systemPrompt"], "");
    assert_eq!(created["maxOutputTokens"], 256);
    // `thinking` left out: what the API does for the model (adaptive on the
    // Claude 5 models).
    assert_eq!(created["thinkingConfig"], json!({ "type": "adaptive" }));

    // The history sent back (as an SDK re-serialises it) goes on in it.
    let mut echoed = a1.clone();
    echoed["content"][0]["citations"] = Value::Null;
    let second = json!({ "role": "user", "content": [{ "type": "text", "text": "Again" }] });
    let (s, h, a2) = messages(
        &api,
        json!({
            "model": "claude-sonnet-5-5", "max_tokens": 256,
            "messages": [first.clone(), { "role": "assistant", "content": echoed["content"] }, second.clone()],
        }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a2}");
    assert_eq!(conversation(&h), id);
    assert_eq!(text_of(&a2), "Echo (turn 2): Again");
    assert_eq!(host_ops("session.create", &id).len(), 1, "one session");
    // Its process was open already.
    assert_eq!(phases(&h), ["mc", "start", "ttft", "gen", "total"]);

    // Streamed: the API's events, in order.
    let resp = reqwest::Client::new()
        .post(format!("{api}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "claude-sonnet-5-5", "max_tokens": 256, "stream": true,
            "messages": [
                first.clone(), { "role": "assistant", "content": a1["content"] },
                second.clone(), { "role": "assistant", "content": a2["content"] },
                { "role": "user", "content": "Third" },
            ],
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(conversation(resp.headers()), id);
    // A stream's header goes out with its first event.
    assert_eq!(phases(resp.headers()), ["mc", "start", "ttft"]);
    assert!(resp.headers()["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/event-stream"));
    let body = resp.text().await.unwrap();
    let names: Vec<&str> = body
        .lines()
        .filter_map(|l| l.strip_prefix("event: "))
        .collect();
    assert_eq!(names.first(), Some(&"message_start"));
    assert_eq!(names.last(), Some(&"message_stop"));
    assert!(names.contains(&"content_block_delta"));
    let streamed: String = body
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str::<Value>(d).ok())
        .filter_map(|v| v["delta"]["text"].as_str().map(str::to_string))
        .collect();
    assert_eq!(streamed, "Echo (turn 3): Third");

    // Named, with only its next message: the conversation keeps the history.
    let (s, h, a4) = messages(
        &api,
        json!({ "model": "claude-sonnet-5-5", "max_tokens": 256,
                "messages": [{ "role": "user", "content": "Fourth" }] }),
        &[("x-conversation-id", id.as_str())],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a4}");
    assert_eq!(conversation(&h), id);
    assert_eq!(text_of(&a4), "Echo (turn 4): Fourth");

    // An edited history is a branch of its own, begun with that history.
    let (s, h, b1) = messages(
        &api,
        json!({
            "model": "claude-sonnet-5-5", "max_tokens": 256,
            "messages": [
                { "role": "user", "content": "Hello, edited" },
                { "role": "assistant", "content": "Hi" },
                { "role": "user", "content": "Branch" },
            ],
        }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{b1}");
    assert_ne!(conversation(&h), id);
    assert_eq!(text_of(&b1), "Echo (turn 1, seeded): Branch");

    // Other settings for the same history: a fork, the transcript carried
    // over (here none was written, so the history is written in).
    let (s, h, _) = messages(
        &api,
        json!({
            "model": "claude-sonnet-5-5", "max_tokens": 512, "system": "Be brief.",
            "messages": [first.clone(), { "role": "assistant", "content": a1["content"] },
                         { "role": "user", "content": "Other settings" }],
        }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let forked = conversation(&h);
    assert_ne!(forked, id);
    assert_eq!(
        host_ops("session.create", &forked)[0]["systemPrompt"],
        "Be brief."
    );

    // Client-facing: the conversations, newest first; one with its messages.
    let list: Value = reqwest::Client::new()
        .get(format!("{api}/v1/conversations"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let ids: Vec<&str> = list["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 3, "{list}");
    assert!(ids.contains(&id.as_str()));
    let one: Value = reqwest::Client::new()
        .get(format!("{api}/v1/conversations/{id}"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(one["type"], "conversation");
    assert_eq!(one["message_count"], 8);
    assert_eq!(one["messages"][7]["role"], "assistant");
}

/// The API's own errors: in its envelope, with its types and statuses.
#[tokio::test]
async fn errors_come_as_the_api_sends_them() {
    let f = boot().await;
    // Not started: the API's envelope, not the bridge's.
    control::start(&f.st, BridgeDefaults::default())
        .await
        .unwrap();
    let api = format!(
        "http://127.0.0.1:{}",
        f.st.bridge.main().bound_port().unwrap()
    );
    control::stop(&f.st).await.unwrap();
    let app_api = format!("{}/v1", f.app);
    let resp = reqwest::Client::new()
        .post(format!("{app_api}/messages"))
        .bearer_auth(f.desktop())
        .json(&json!({ "model": "m", "max_tokens": 1, "messages": [] }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(v["type"], "error");
    assert_eq!(v["error"]["type"], "api_error");
    assert!(v["request_id"].as_str().unwrap().starts_with("req_"));

    let api = {
        let _ = api;
        f.start(BridgeDefaults::default()).await
    };
    let (s, _, v) = messages(
        &api,
        json!({ "max_tokens": 1, "messages": [{ "role": "user", "content": "x" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(
        v["error"],
        json!({ "type": "invalid_request_error", "message": "model: Field required" })
    );

    // A prefill cannot be answered by Claude Code.
    let (s, _, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 5, "messages": [
            { "role": "user", "content": "x" }, { "role": "assistant", "content": "{" },
        ]}),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");

    // Not JSON.
    let resp = reqwest::Client::new()
        .post(format!("{api}/v1/messages"))
        .header("content-type", "application/json")
        .body("{nope")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(v["error"]["type"], "invalid_request_error");

    // A conversation named that is not there.
    let (s, _, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": "x" }] }),
        &[("x-conversation-id", "00000000-0000-4000-8000-000000000000")],
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["error"]["type"], "not_found_error");

    // max_tokens 0 warms a cache: nothing generated, no conversation.
    let (s, h, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 0, "messages": [{ "role": "user", "content": "x" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["content"], json!([]));
    assert!(h.get("x-conversation-id").is_none());

    // Sign-in trouble is the API's authentication error.
    let (s, _, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": "AUTHFAIL" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");
    assert_eq!(v["error"]["type"], "authentication_error");

    // Fields Claude Code cannot honour are named, not refused.
    let (s, h, _) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 5, "temperature": 0.3,
                "messages": [{ "role": "user", "content": "x" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["x-mother-claude-ignored"], "temperature");
}

/// A client's tool: the model's call ends the answer with `tool_use`; the
/// next request's `tool_result` goes to the turn that waits for it.
#[tokio::test]
async fn client_tools_go_to_the_client_and_back() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;
    let tools = json!([{
        "name": "get_weather",
        "description": "The weather in a city",
        "input_schema": { "type": "object", "properties": { "city": { "type": "string" } } },
    }]);
    let ask = json!({ "role": "user", "content": "TOOL: what is the weather?" });
    let (s, h, a1) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 100, "tools": tools, "messages": [ask.clone()] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a1}");
    assert_eq!(a1["stop_reason"], "tool_use");
    let call = &a1["content"][0];
    assert_eq!(call["type"], "tool_use");
    assert_eq!(call["name"], "get_weather", "the client's name, no prefix");
    assert_eq!(call["input"], json!({ "city": "Paris" }));
    let id = conversation(&h);
    assert_eq!(
        host_ops("session.create", &id)[0]["clientTools"],
        json!(["get_weather"])
    );

    // Without the result: the API's own complaint.
    let (s, _, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 100, "tools": tools, "messages": [
            ask.clone(), { "role": "assistant", "content": a1["content"] },
            { "role": "user", "content": "never mind" },
        ]}),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    assert!(v["error"]["message"]
        .as_str()
        .unwrap()
        .contains("tool_result"));

    let (s, h, a2) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 100, "tools": tools, "messages": [
            ask, { "role": "assistant", "content": a1["content"] },
            { "role": "user", "content": [{
                "type": "tool_result", "tool_use_id": call["id"], "content": "sunny, 21°C",
            }]},
        ]}),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a2}");
    assert_eq!(conversation(&h), id);
    assert_eq!(text_of(&a2), "It is known in Paris: sunny, 21°C");
    assert_eq!(a2["stop_reason"], "end_turn");
}

/// `output_config.format`: Claude Code answers through its StructuredOutput
/// tool; the client gets the API's answer, a text block of the JSON
/// (`end_turn`) — whole or streamed, words before it left out, an output
/// the schema refused tried again within the same message.
#[tokio::test]
async fn structured_outputs_answer_as_the_api_does() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;
    let format = json!({ "format": { "type": "json_schema", "schema": {
        "type": "object", "properties": { "reply": { "type": "string" } },
        "required": ["reply"], "additionalProperties": false,
    }}});
    let (s, h, v) = messages(
        &api,
        json!({ "model": "claude-opus-5-5", "max_tokens": 1000, "output_config": format,
                "messages": [{ "role": "user", "content": "PREAMBLE Hello" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["stop_reason"], "end_turn", "{v}");
    let content = v["content"].as_array().unwrap();
    assert_eq!(content.len(), 1, "{v}");
    assert_eq!(content[0]["type"], "text");
    let answer: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(answer, json!({ "reply": "Echo (turn 1): PREAMBLE Hello" }));
    let created = &host_ops("session.create", &conversation(&h))[0];
    assert_eq!(created["outputFormat"]["type"], "json_schema");

    // Streamed, with a first output the schema refused: one message.
    let resp = reqwest::Client::new()
        .post(format!("{api}/v1/messages"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": "claude-opus-5-5", "max_tokens": 1000, "stream": true, "output_config": format,
            "messages": [{ "role": "user", "content": "SORETRY Bonjour" }],
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = resp.text().await.unwrap();
    let names: Vec<&str> = body
        .lines()
        .filter_map(|l| l.strip_prefix("event: "))
        .filter(|n| *n != "ping")
        .collect();
    assert_eq!(
        names.iter().filter(|n| **n == "message_start").count(),
        1,
        "{body}"
    );
    assert_eq!(names.last(), Some(&"message_stop"), "{body}");
    let data: Vec<Value> = body
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter_map(|d| serde_json::from_str(d).ok())
        .collect();
    assert!(
        !data
            .iter()
            .any(|d| d["content_block"]["type"] == "tool_use"),
        "{body}"
    );
    let text: String = data
        .iter()
        .filter_map(|d| d.pointer("/delta/text").and_then(Value::as_str))
        .collect();
    let answer: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(answer, json!({ "reply": "Echo (turn 1): SORETRY Bonjour" }));
    assert!(data
        .iter()
        .any(|d| d["type"] == "message_delta" && d["delta"]["stop_reason"] == "end_turn"));
}

/// A stop sequence cuts the answer where it begins, and the turn that went
/// on is interrupted.
#[tokio::test]
async fn stop_sequences_cut_the_answer() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;
    let (s, h, v) = messages(
        &api,
        json!({ "model": "m", "max_tokens": 100, "stop_sequences": ["STOP"],
                "messages": [{ "role": "user", "content": "STOPTEST" }] }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(text_of(&v), "alpha ");
    assert_eq!(v["stop_reason"], "stop_sequence");
    assert_eq!(v["stop_sequence"], "STOP");
    let id = conversation(&h);
    for _ in 0..1000 {
        if !host_ops("session.interrupt", &id).is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the turn was not interrupted");
}

/// The key a server is started with: every request carries it, as the
/// Claude API takes one (`x-api-key` or a bearer token), from this computer
/// too; kept in the secret store (never in a file), so it holds after a
/// relaunch; blank at the next start, no authentication.
#[tokio::test]
async fn a_server_takes_the_key_it_is_started_with() {
    let f = boot().await;
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "defaults": { "groupClientsBy": "key" }, "key": "service-key-0123" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["keyHint"], "…0123");
    let api = format!(
        "http://127.0.0.1:{}",
        f.st.bridge.main().bound_port().unwrap()
    );
    let body =
        json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": "hi" }] });
    let (s, _, v) = messages(&api, body.clone(), &[("x-api-key", "")]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");
    assert_eq!(v["error"]["type"], "authentication_error");
    assert_eq!(v["error"]["code"], "api_key_required");
    let (s, _, v) = messages(&api, body.clone(), &[("x-api-key", "wrong-key")]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["error"]["code"], "invalid_api_key");
    let (s, _, _) = messages(&api, body.clone(), &[("x-api-key", "service-key-0123")]).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _, _) = messages(
        &api,
        body.clone(),
        &[
            ("x-api-key", ""),
            ("authorization", "Bearer service-key-0123"),
        ],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // The bridge's own routes too.
    let resp = reqwest::get(format!("{api}/threads")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    // The key is the client: its folder by the key's hash.
    let folders: Vec<String> =
        std::fs::read_dir(f.scratch.path().join("app-data").join("claude-api"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
    assert!(folders.iter().any(|n| n.starts_with("key-")), "{folders:?}");

    // Never in a file of ours; its hint is.
    let data = f.scratch.path().join("app-data");
    let servers = std::fs::read_to_string(data.join("api-servers.json")).unwrap();
    assert!(!servers.contains("service-key-0123"));
    assert!(servers.contains("…0123"));

    // A relaunch on the same data: the key holds.
    let next = relaunch(&f);
    control::start(&next, BridgeDefaults::default())
        .await
        .unwrap();
    let next_api = format!(
        "http://127.0.0.1:{}",
        next.bridge.main().bound_port().unwrap()
    );
    let (s, _, _) = messages(&next_api, body.clone(), &[("x-api-key", "")]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = messages(
        &next_api,
        body.clone(),
        &[("x-api-key", "service-key-0123")],
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    control::stop(&next).await.unwrap();

    // Blank: no authentication. (A test server restarts on a new port.)
    let (s, v) = dashboard(&f, "POST", "/api/bridge/start", Some(json!({ "key": "" }))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v.get("keyHint").is_none());
    let api = format!(
        "http://127.0.0.1:{}",
        f.st.bridge.main().bound_port().unwrap()
    );
    let (s, _, _) = messages(&api, body, &[("x-api-key", "")]).await;
    assert_eq!(s, StatusCode::OK);
    // A key with a space is no key.
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "key": "two words" })),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["field"], "key");
}

/// The app again on the same data (a relaunch).
fn relaunch(f: &Fixture) -> AppState {
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(f.scratch.path().join("app-data"));
    Inner::with_bridge_config(
        ClaudeHome::with_base(f._home.path()),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        auth,
        BridgeConfig {
            enabled: true,
            port: Some(0),
            token: TokenPolicy::Local,
            api_key: None,
            allowed_origins: Vec::new(),
        },
    )
}

/// Clients told apart by a header, each in its folder under the folder
/// chosen at the start; the dashboard lists them and deletes a
/// conversation, several, or all of a client's data.
#[tokio::test]
async fn clients_are_kept_apart_and_can_be_deleted() {
    let f = boot().await;
    let root = f.scratch.path().join("claude-api");
    let api = f
        .start(BridgeDefaults {
            api_data_dir: Some(root.to_string_lossy().into_owned()),
            group_clients_by: Some("header".into()),
            ..Default::default()
        })
        .await;
    let ask = |text: &str| json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": text }] });
    let (_, h, _) = messages(&api, ask("one"), &[("x-client-id", "Alpha")]).await;
    let alpha1 = conversation(&h);
    let (_, h, _) = messages(&api, ask("two"), &[("x-client-id", "Alpha")]).await;
    let alpha2 = conversation(&h);
    let (_, h, _) = messages(&api, ask("three"), &[("x-client-id", "Beta")]).await;
    let beta = conversation(&h);
    let alpha_dir = root.join("alpha");
    assert!(alpha_dir.join("client.json").is_file());
    assert!(alpha_dir
        .join("conversations")
        .join(format!("{alpha1}.json"))
        .is_file());

    // A client sees its own conversations only.
    let list = |client: &'static str| {
        let api = api.clone();
        async move {
            let v: Value = reqwest::Client::new()
                .get(format!("{api}/v1/conversations"))
                .header("x-client-id", client)
                .send()
                .await
                .unwrap()
                .json()
                .await
                .unwrap();
            v["data"].as_array().unwrap().len()
        }
    };
    assert_eq!(list("Alpha").await, 2);
    assert_eq!(list("Beta").await, 1);
    let resp = reqwest::Client::new()
        .get(format!("{api}/v1/conversations/{beta}"))
        .header("x-client-id", "Alpha")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let (s, v) = dashboard(&f, "GET", "/api/bridge/clients", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ours = v["roots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == root.to_string_lossy().as_ref())
        .expect("the chosen folder is listed");
    let clients: Vec<&str> = ours["clients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(clients.len(), 2);
    assert!(clients.contains(&"alpha") && clients.contains(&"beta"));
    let q = format!("?root={}", urlencode(&root.to_string_lossy()));
    let (s, v) = dashboard(&f, "GET", &format!("/api/bridge/clients/alpha{q}"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["conversations"].as_array().unwrap().len(), 2);
    let (s, v) = dashboard(
        &f,
        "GET",
        &format!("/api/bridge/api-conversations/{alpha1}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["messageList"].as_array().unwrap().len(), 2);

    // One, then the client's whole data.
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/api-conversations/delete",
        Some(json!({ "ids": [alpha1] })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["deleted"], json!([alpha1]));
    assert!(!alpha_dir
        .join("conversations")
        .join(format!("{alpha1}.json"))
        .exists());
    assert_eq!(list("Alpha").await, 1);
    let (s, v) = dashboard(&f, "DELETE", &format!("/api/bridge/clients/alpha{q}"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["deleted"], json!([alpha2]));
    assert!(!alpha_dir.exists());
    assert_eq!(list("Beta").await, 1);

    // A client forgets its own.
    let resp = reqwest::Client::new()
        .delete(format!("{api}/v1/conversations/{beta}"))
        .header("x-client-id", "Beta")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(list("Beta").await, 0);
}

/// Claude Code's own files of a conversation, as its process leaves them:
/// the transcript and, among its temporary files, a copy of each picture.
struct Files {
    transcript: PathBuf,
    pictures: PathBuf,
}

impl Files {
    fn of(f: &Fixture, id: &str) -> Self {
        let temp = f.scratch.path().join("claude-temp");
        f.st.claude_temp.use_roots(vec![temp.clone()]);
        let transcripts = f._home.path().join("projects/-api-client");
        let files = Self {
            transcript: transcripts.join(format!("{id}.jsonl")),
            pictures: temp.join("-api-client").join(id).join("images"),
        };
        files.write("sdk-ts");
        files
    }

    /// What a process that calls itself `by` writes (the transcript's lines
    /// say which one did).
    fn write(&self, by: &str) {
        use std::io::Write as _;
        std::fs::create_dir_all(self.transcript.parent().unwrap()).unwrap();
        std::fs::create_dir_all(&self.pictures).unwrap();
        std::fs::write(self.pictures.join("1.jpg"), "a board").unwrap();
        let line = json!({ "type": "user", "entrypoint": by, "cwd": "/api/client",
            "message": { "role": "user", "content": "look" } });
        let mut open = std::fs::OpenOptions::new();
        let mut to = (open.create(true).append(true))
            .open(&self.transcript)
            .unwrap();
        writeln!(to, "{line}").unwrap();
    }

    /// Whether the transcript and the pictures are there.
    fn there(&self) -> (bool, bool) {
        (self.transcript.exists(), self.pictures.exists())
    }

    async fn go(&self) {
        for _ in 0..2000 {
            if self.there() == (false, false) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("still there: {:?}", self.there());
    }

    /// Gone, and nothing more to do.
    async fn are_gone(&self, st: &AppState) {
        self.go().await;
        for _ in 0..500 {
            if st.bridge.api.purges.waiting().is_empty() {
                assert_eq!(self.there(), (false, false), "for good");
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("still on the list: {:?}", st.bridge.api.purges.waiting());
    }

    async fn stay(&self) {
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(self.there(), (true, true));
    }
}

/// One message of a conversation of its own.
fn one_message(text: &str) -> Value {
    json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": text }] })
}

/// A conversation's id: `text` answered, on `api`.
async fn asked(api: &str, text: &str) -> String {
    let (s, h, v) = messages(api, one_message(text), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    conversation(&h)
}

/// `DELETE /v1/conversations/{id}` as a client sends it.
async fn delete_one(api: &str, id: &str, headers: &[(&str, &str)]) -> (StatusCode, Value) {
    let mut r = reqwest::Client::new().delete(format!("{api}/v1/conversations/{id}"));
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let resp = r.send().await.unwrap();
    (resp.status(), resp.json().await.unwrap())
}

/// A server that deletes for good, which is sure of it after a moment.
async fn deleting(f: &Fixture) -> String {
    f.st.bridge.api.purges.set_sure(Duration::from_millis(400));
    f.start(BridgeDefaults {
        delete_files: true,
        ..Default::default()
    })
    .await
}

/// What a client deletes stays on this computer until it is deleted in
/// Mother Claude — unless the server says it goes for good: the transcript,
/// the copies of its pictures, and no undo copy; also what its process
/// writes while it ends, and one that never answered.
#[tokio::test]
async fn what_a_client_deletes_goes_for_good_where_the_server_says_so() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;
    let id = asked(&api, "one").await;
    let kept = Files::of(&f, &id);
    let (s, answer) = delete_one(&api, &id, &[]).await;
    assert_eq!(s, StatusCode::OK, "{answer}");
    kept.stay().await;

    let api = deleting(&f).await;
    let (_, v) = dashboard(&f, "GET", "/api/bridge", None).await;
    assert_eq!(v["defaults"]["deleteFiles"], true);
    let id = asked(&api, "two").await;
    let files = Files::of(&f, &id);
    let other = Files::of(&f, "aaaaaaaa-2222-4333-8444-555555555555");
    let (_, mut same) = delete_one(&api, &id, &[]).await;
    same["id"] = answer["id"].clone();
    assert_eq!(same, answer, "the client reads the same answer");
    // Claude Code writes the whole conversation again while it ends.
    files.go().await;
    files.write("sdk-ts");
    files.are_gone(&f.st).await;
    other.stay().await;
    kept.stay().await;
    let data = f.scratch.path().join("app-data");
    let undo = std::fs::read_dir(data.join("undo")).map(|d| d.count());
    assert_eq!(undo.unwrap_or(0), 0, "no copy is kept");
    assert!(!data.join(purge::FILE).exists());

    // Right after its last answer, whose turn still ends.
    let id = asked(&api, "LINGERS a little").await;
    assert_eq!(f.st.bridge.api.state_of(&id), Some((true, false)));
    let files = Files::of(&f, &id);
    let (s, v) = delete_one(&api, &id, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    files.are_gone(&f.st).await;

    // So for a client that hangs up before that: it does not ask again.
    let id = asked(&api, "LINGERS again").await;
    let files = Files::of(&f, &id);
    let hung_up = reqwest::Client::new()
        .delete(format!("{api}/v1/conversations/{id}"))
        .timeout(Duration::from_millis(100))
        .send()
        .await;
    assert!(hung_up.unwrap_err().is_timeout());
    assert_eq!(f.st.bridge.api.state_of(&id), Some((true, false)));
    files.are_gone(&f.st).await;

    // And while one more answer is on its way: it goes out first.
    let id = asked(&api, "one more").await;
    let next = tokio::spawn({
        let (api, id) = (api.clone(), id.clone());
        let named = async move |text: &str| {
            messages(&api, one_message(text), &[("x-conversation-id", &id)]).await
        };
        async move { named("LATER").await }
    });
    for _ in 0..4000 {
        if f.st.bridge.api.state_of(&id) == Some((true, false)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let files = Files::of(&f, &id);
    let (s, v) = delete_one(&api, &id, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, _, v) = next.await.unwrap();
    assert_eq!(
        (s, text_of(&v)),
        (StatusCode::OK, "Echo (turn 2): LATER".into())
    );
    files.are_gone(&f.st).await;

    // Never answered: nobody can name it. So a fork that goes on from
    // another's history, which stays as it was.
    let (s, ..) = messages(&api, one_message("APIERR:overloaded"), &[]).await;
    assert_eq!(s.as_u16(), 529);
    let source = asked(&api, "a source").await;
    let other_settings = json!({ "model": "m", "max_tokens": 5, "system": "Another.",
        "messages": [{ "role": "user", "content": "APIERR:overloaded" }] });
    let (s, ..) = messages(&api, other_settings, &[("x-conversation-id", &source)]).await;
    assert_eq!(s.as_u16(), 529);
    let list = reqwest::get(format!("{api}/v1/conversations"));
    let list: Value = list.await.unwrap().json().await.unwrap();
    let ids: Vec<&str> = (list["data"].as_array().unwrap().iter())
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [source.as_str()]);
    let log = data.join("audit.jsonl");
    let deleted = || {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        log.lines()
            .filter(|l| l.contains("apiConversation"))
            .count()
    };
    for _ in 0..1000 {
        if deleted() == 6 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(deleted(), 6, "each with its audit line, once");
}

/// Its files wait for its process to end, and are not forgotten when Mother
/// Claude stops in between — nor are those of a conversation it stopped in
/// before the first answer. One that somebody went on with stays.
#[tokio::test]
async fn deletions_outlive_a_restart_and_spare_somebodys_work() {
    let f = boot().await;
    let api = deleting(&f).await;
    let data = f.scratch.path().join("app-data");
    let id = asked(&api, "one").await;
    let files = Files::of(&f, &id);
    let sessions = f._home.path().join("sessions");
    std::fs::create_dir_all(&sessions).unwrap();
    let pidfile = sessions.join(format!("{}.json", std::process::id()));
    let runs = json!({ "pid": std::process::id(), "sessionId": id });
    std::fs::write(&pidfile, runs.to_string()).unwrap();
    delete_one(&api, &id, &[]).await;
    files.stay().await;
    let (_, v) = dashboard(&f, "GET", "/api/bridge", None).await;
    assert_eq!(v["deletions"]["waiting"], 1, "{v}");
    assert_eq!(relaunch(&f).bridge.api.purges.waiting(), [id]);
    std::fs::remove_file(&pidfile).unwrap();
    files.are_gone(&f.st).await;
    let (_, v) = dashboard(&f, "GET", "/api/bridge", None).await;
    assert!(v.get("deletions").is_none(), "{v}");

    // A first answer is awaited: kept on the list until it is there.
    let waits = tokio::spawn({
        let api = api.clone();
        async move { asked(&api, "LATER").await }
    });
    let list = || std::fs::read_to_string(data.join(purge::FILE)).unwrap_or_default();
    for _ in 0..4000 {
        if list().contains("begun") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(list().contains("begun"), "{}", list());
    let answered = waits.await.unwrap();
    for _ in 0..4000 {
        if list().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(list(), "", "it has its record now");

    // Mother Claude stopped: one that was to go, one it never answered, one
    // it did and one somebody went on with in a terminal.
    let ids = ["b", "c", "d"].map(|x| format!("{}-2222-4333-8444-555555555555", x.repeat(8)));
    let [gone, unanswered, theirs] = [0, 1, 2].map(|i| Files::of(&f, &ids[i]));
    let known = Files::of(&f, &answered);
    theirs.write("cli");
    let left = json!({
        "conversations": { (ids[0].clone()): 1, (ids[2].clone()): 1 },
        "begun": { (ids[1].clone()): 1, (answered): 1 },
    });
    std::fs::write(data.join(purge::FILE), left.to_string()).unwrap();
    let again = relaunch(&f);
    let temp = f.scratch.path().join("claude-temp");
    again.claude_temp.use_roots(vec![temp]);
    let purges = &again.bridge.api.purges;
    purges.set_sure(Duration::from_millis(200));
    mother_claude_lib::bridge::autostart(again.clone()).await;
    gone.are_gone(&again).await;
    unanswered.are_gone(&again).await;
    known.stay().await;
    theirs.stay().await;
    assert!(!data.join(purge::FILE).exists());
}

/// Who may delete for good: a program with the server's key, wherever it
/// calls from, or one on this computer where there is none — not a web page
/// of another site, nor a device or script without the dangerous right. Who
/// may not changes nothing.
#[tokio::test]
async fn who_deletes_for_good() {
    let f = boot().await;
    let api = deleting(&f).await;
    let id = asked(&api, "one").await;
    let files = Files::of(&f, &id);
    let page = [("origin", "https://elsewhere.example")];
    let (s, v) = delete_one(&api, &id, &page).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["type"], "permission_error", "{v}");
    files.stay().await;
    let (s, v) = delete_one(&api, &id, &[]).await;
    assert_eq!(s, StatusCode::OK, "its own app still can: {v}");
    files.are_gone(&f.st).await;

    let key = "mck-a-key-for-this-test-0123456789";
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "defaults": { "deleteFiles": true }, "key": key })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let port = f.st.bridge.main().bound_port().unwrap();
    let api = format!("http://127.0.0.1:{port}");
    let keyed = [("x-api-key", key), ("origin", "https://app.example")];
    let (s, h, v) = messages(&api, one_message("one"), &keyed).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let id = conversation(&h);
    let files = Files::of(&f, &id);
    let (s, _) = delete_one(&api, &id, &[("x-api-key", "wrong")]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    // A user of Mother Claude passes without the key, to read.
    let script = format!("Bearer {}", f.st.auth.script_token);
    let (s, v) = delete_one(&f.app, &id, &[("authorization", &script)]).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    files.stay().await;
    let (s, v) = delete_one(&api, &id, &keyed).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    files.are_gone(&f.st).await;
}

/// An added server started with `defaults`: where it listens.
async fn add_and_start(f: &Fixture, name: &str, defaults: BridgeDefaults) -> String {
    let server = control::add_server(&f.st, name, Some(0), defaults).await;
    let id = server.unwrap().id.clone();
    let started = control::start_server(&f.st, &id, None, TokenPolicy::Local).await;
    let port = started.unwrap().bound_port().unwrap();
    format!("http://127.0.0.1:{port}")
}

/// Servers keep their clients in one folder unless told otherwise. One that
/// runs as one account shows its own conversations only: another account's
/// does not exist there, to read or to delete.
#[tokio::test]
async fn a_server_for_one_account_shows_only_its_own() {
    let f = boot().await;
    let main = f.start(BridgeDefaults::default()).await;
    let theirs = asked(&main, "one").await;
    let secret = Secret::new("sk-ant-oat01-another-account-of-this-test");
    let work =
        f.st.accounts
            .add_token("Work", Some(&secret), None)
            .unwrap();
    let only = BridgeDefaults {
        account: Some(work.id.clone()),
        account_only: true,
        ..Default::default()
    };
    let only = add_and_start(&f, "Work only", only).await;
    let mine = asked(&only, "one").await;
    let list = |api: &str| {
        let list = reqwest::get(format!("{api}/v1/conversations"));
        async move {
            let list: Value = list.await.unwrap().json().await.unwrap();
            let mut ids: Vec<String> = (list["data"].as_array().unwrap().iter())
                .map(|c| c["id"].as_str().unwrap().to_string())
                .collect();
            ids.sort();
            ids
        }
    };
    assert_eq!(list(&only).await, [mine.as_str()]);
    let there = reqwest::get(format!("{only}/v1/conversations/{theirs}")).await;
    assert_eq!(there.unwrap().status(), StatusCode::NOT_FOUND);
    let (s, _) = delete_one(&only, &theirs, &[]).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let mut both = vec![theirs, mine];
    both.sort();
    assert_eq!(list(&main).await, both, "one for any account shows both");
}

/// What a client deletes goes by the server it was held on, never by the
/// setting of another one that shares its folder.
#[tokio::test]
async fn a_conversation_goes_by_the_server_it_was_held_on() {
    let f = boot().await;
    let main = deleting(&f).await;
    let keeps = add_and_start(&f, "Keeps", BridgeDefaults::default()).await;
    let theirs = asked(&keeps, "one").await;
    let files = Files::of(&f, &theirs);
    let (s, v) = delete_one(&main, &theirs, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    files.stay().await;
    assert!(f.st.bridge.api.purges.waiting().is_empty());

    let ours = asked(&main, "one").await;
    let files = Files::of(&f, &ours);
    let (s, v) = delete_one(&keeps, &ours, &[]).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    files.stay().await;
    let (s, v) = delete_one(&main, &ours, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    files.are_gone(&f.st).await;
}

/// "Deleted" is a promise: when it cannot be written down, the client hears
/// so, and the conversation is as it was.
#[cfg(unix)]
#[tokio::test]
async fn a_deletion_that_cannot_be_kept_is_not_promised() {
    use std::os::unix::fs::PermissionsExt;
    let f = boot().await;
    let api = deleting(&f).await;
    let id = asked(&api, "one").await;
    let files = Files::of(&f, &id);
    let data = f.scratch.path().join("app-data");
    let mode = |m| std::fs::set_permissions(&data, PermissionsExt::from_mode(m)).unwrap();
    mode(0o500);
    let (s, v) = delete_one(&api, &id, &[]).await;
    mode(0o700);
    assert_eq!(s, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
    files.stay().await;
    let next = messages(&api, one_message("two"), &[("x-conversation-id", &id)]).await;
    assert_eq!(
        (next.0, conversation(&next.1)),
        (StatusCode::OK, id.clone())
    );
    let (s, v) = delete_one(&api, &id, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    files.are_gone(&f.st).await;
}

/// Having them go for good is the desktop's to turn on, and so is another
/// key for such a server, which lets its holder delete; a server that has it
/// keeps it, whoever starts it.
#[tokio::test]
async fn deleting_for_good_is_the_desktops_to_turn_on() {
    let f = boot().await;
    let start = |token: String, on: bool, key: Option<&str>| {
        let mut body = json!({ "defaults": { "deleteFiles": on } });
        if let Some(key) = key {
            body["key"] = json!(key);
        }
        let r = reqwest::Client::new()
            .post(format!("{}/api/bridge/start", f.app))
            .bearer_auth(token)
            .json(&body);
        async move {
            let resp = r.send().await.unwrap();
            (resp.status(), resp.json::<Value>().await.unwrap())
        }
    };
    let refused = |(s, v): (StatusCode, Value), field: &str| {
        assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
        let e = &v["error"];
        assert_eq!(
            (&e["code"], &e["field"]),
            (&json!("desktop_only"), &json!(field)),
            "{v}"
        );
    };
    let script = f.st.auth.script_token.clone();
    refused(start(script.clone(), true, None).await, "deleteFiles");
    let (s, v) = start(f.desktop(), true, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = start(script.clone(), true, None).await;
    assert_eq!(s, StatusCode::OK, "as it is: {v}");
    refused(
        start(script.clone(), true, Some("a-key-of-my-own")).await,
        "key",
    );
    // Off is anyone's.
    let (s, v) = start(script, false, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, v) = dashboard(&f, "GET", "/api/bridge", None).await;
    assert!(v["defaults"].get("deleteFiles").is_none(), "{v}");
}

/// An application chooses its own folders with `X-Client-Id`
/// (`app/device/day`), and `x-conversation-id: latest` keeps one
/// conversation going in each: the day's for a device (another model goes on
/// in it), another for other settings, a new one on the next day. The
/// dashboard lists such clients by their path, and deleting one leaves no
/// empty folders behind.
#[tokio::test]
async fn an_application_chooses_its_folders_and_goes_on_in_the_latest() {
    let f = boot().await;
    let root = f.scratch.path().join("mother-claude-api");
    let api = f
        .start(BridgeDefaults {
            api_data_dir: Some(root.to_string_lossy().into_owned()),
            group_clients_by: Some("header".into()),
            ..Default::default()
        })
        .await;
    let ask = |model: &str, text: &str| json!({ "model": model, "max_tokens": 50, "messages": [{ "role": "user", "content": text }] });
    let ask_longer = |text: &str| json!({ "model": "m", "max_tokens": 900, "messages": [{ "role": "user", "content": text }] });
    let today = "xiangqi-solver/Device-1/2026-11-18";
    let latest = |client: &'static str| [("x-client-id", client), ("x-conversation-id", "latest")];

    // The first request of the day: none yet, a new conversation.
    let (s, h, a) = messages(&api, ask("m", "board one"), &latest(today)).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    let first = conversation(&h);
    let day = root
        .join("xiangqi-solver")
        .join("device-1")
        .join("2026-11-18");
    assert!(day.join("client.json").is_file());
    assert!(day
        .join("conversations")
        .join(format!("{first}.json"))
        .is_file());
    // Its conversations run in that folder.
    let created = &host_ops("session.create", &first)[0];
    assert_eq!(
        created["cwd"].as_str().map(PathBuf::from),
        Some(day.clone())
    );

    // The next one goes on in it, with only its own message.
    let (s, h, a) = messages(&api, ask("m", "board two"), &latest(today)).await;
    assert_eq!(s, StatusCode::OK, "{a}");
    assert_eq!(conversation(&h), first);
    assert_eq!(text_of(&a), "Echo (turn 2): board two");

    // A one-off in the same folder (sent without x-conversation-id, as a
    // client does after a 409) is a conversation of its own, and `latest`
    // leaves it be.
    let (s, h, a) = messages(
        &api,
        ask("m", "a second opinion"),
        &[("x-client-id", today)],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{a}");
    let one_off = conversation(&h);
    assert_ne!(one_off, first);
    let (_, h, a) = messages(&api, ask("m", "board two and a half"), &latest(today)).await;
    assert_eq!(conversation(&h), first, "not the one-off");
    assert_eq!(text_of(&a), "Echo (turn 3): board two and a half");

    // Another model (a re-read on a stronger one) goes on in the same
    // conversation: the model is switched for that turn.
    let (_, h, a) = messages(&api, ask("strong", "board two again"), &latest(today)).await;
    assert_eq!(conversation(&h), first);
    assert_eq!(text_of(&a), "Echo (turn 4): board two again");
    assert_eq!(a["model"], "strong");
    assert_eq!(host_ops("session.setModel", &first).len(), 1);

    // Other settings (here max_tokens): one of their own, and `latest`
    // keeps each.
    let (_, h, _) = messages(&api, ask_longer("board three"), &latest(today)).await;
    let longer = conversation(&h);
    assert_ne!(longer, first);
    let (_, h, a) = messages(&api, ask("m", "board four"), &latest(today)).await;
    assert_eq!(conversation(&h), first);
    assert_eq!(text_of(&a), "Echo (turn 5): board four");
    let (_, h, _) = messages(&api, ask_longer("board four again"), &latest(today)).await;
    assert_eq!(conversation(&h), longer);

    // The next day: another folder, a new conversation.
    let tomorrow = "xiangqi-solver/Device-1/2026-11-19";
    let (_, h, a) = messages(&api, ask("m", "board five"), &latest(tomorrow)).await;
    assert_ne!(conversation(&h), first);
    assert_eq!(text_of(&a), "Echo (turn 1): board five");

    // `latest` is no other word: anything else that is not an id is refused.
    let (s, _, e) = messages(
        &api,
        ask("m", "x"),
        &[("x-client-id", today), ("x-conversation-id", "newest")],
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{e}");

    // The dashboard lists the days by their path, and reads one.
    let (s, v) = dashboard(&f, "GET", "/api/bridge/clients", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ours = v["roots"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == root.to_string_lossy().as_ref())
        .expect("the chosen folder is listed")
        .clone();
    let mut ids: Vec<&str> = ours["clients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "xiangqi-solver/device-1/2026-11-18",
            "xiangqi-solver/device-1/2026-11-19",
        ]
    );
    let q = format!("?root={}", urlencode(&root.to_string_lossy()));
    let id = urlencode("xiangqi-solver/device-1/2026-11-18");
    let (s, v) = dashboard(&f, "GET", &format!("/api/bridge/clients/{id}{q}"), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["conversations"].as_array().unwrap().len(), 3);
    assert_eq!(v["client"]["label"], today);

    // Deleting both days leaves the clients' folder as it was.
    for day in ["2026-11-18", "2026-11-19"] {
        let id = urlencode(&format!("xiangqi-solver/device-1/{day}"));
        let (s, v) = dashboard(&f, "DELETE", &format!("/api/bridge/clients/{id}{q}"), None).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    assert!(
        !root.join("xiangqi-solver").exists(),
        "no empty folders left"
    );
    assert!(root.is_dir());
}

/// `GET /v1/models` in the API's shape for a client of the API (the
/// bridge's own shape otherwise), and an estimated `count_tokens`.
#[tokio::test]
async fn models_and_token_counts() {
    let f = boot().await;
    let api = f.start(BridgeDefaults::default()).await;
    let v: Value = reqwest::Client::new()
        .get(format!("{api}/v1/models"))
        .header("anthropic-version", "2023-06-01")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(v["has_more"].is_boolean(), "{v}");
    for m in v["data"].as_array().unwrap() {
        assert_eq!(m["type"], "model");
        assert!(m["id"].is_string() && m["display_name"].is_string());
    }
    let bridge: Value = reqwest::get(format!("{api}/v1/models"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(bridge.get("has_more").is_none());
    assert!(bridge["source"].is_string());

    let resp = reqwest::Client::new()
        .post(format!("{api}/v1/messages/count_tokens"))
        .header("anthropic-version", "2023-06-01")
        .json(&json!({ "model": "m", "messages": [{ "role": "user", "content": "Hello there, Claude" }] }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["x-mother-claude-estimate"], "true");
    let v: Value = resp.json().await.unwrap();
    assert!(v["input_tokens"].as_u64().unwrap() > 0);
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[allow(dead_code)]
fn _unused(_: &Path) {}

/// "Start when Mother Claude opens": the desktop turns it on (a script may
/// only turn it off); the main server's defaults are saved with it, and the
/// next launch on the same data starts it with them — its key too.
#[tokio::test]
async fn a_server_can_start_when_mother_claude_opens() {
    let f = boot().await;
    let data = f.scratch.path().join("app-data");

    let resp = reqwest::Client::new()
        .post(format!("{}/api/bridge/autostart", f.app))
        .bearer_auth(&f.st.auth.script_token)
        .json(&json!({ "on": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/autostart",
        Some(json!({ "on": true })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["autostart"], true);
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "defaults": { "groupClientsBy": "ip" }, "key": "launch-key-42" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(data.join("api-servers.json")).unwrap())
            .unwrap();
    assert_eq!(file["main"]["autostart"], true);
    assert_eq!(file["main"]["defaults"]["groupClientsBy"], "ip");
    assert_eq!(file["main"]["keyHint"], "…y-42");

    // The next launch.
    let next = relaunch(&f);
    assert!(!next.bridge.main().is_running());
    mother_claude_lib::bridge::autostart_saved(&next).await;
    assert!(next.bridge.main().is_running());
    let d = next.bridge.main().defaults();
    assert_eq!(d.group_clients_by.as_deref(), Some("ip"));
    let api = format!(
        "http://127.0.0.1:{}",
        next.bridge.main().bound_port().unwrap()
    );
    let ask =
        json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": "hi" }] });
    let (s, _, _) = messages(&api, ask.clone(), &[("x-api-key", "")]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _, _) = messages(&api, ask, &[("x-api-key", "launch-key-42")]).await;
    assert_eq!(s, StatusCode::OK);
    control::stop(&next).await.unwrap();

    // Off: nothing of the main server is written but its key's hint.
    let resp = reqwest::Client::new()
        .post(format!("{}/api/bridge/autostart", f.app))
        .bearer_auth(&f.st.auth.script_token)
        .json(&json!({ "on": false }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let file: Value =
        serde_json::from_str(&std::fs::read_to_string(data.join("api-servers.json")).unwrap())
            .unwrap();
    assert!(file["main"].get("autostart").is_none(), "{file}");
    assert!(file["main"].get("defaults").is_none(), "{file}");
    assert_eq!(file["main"]["keyHint"], "…y-42");
}

/// A free port below those systems hand out by themselves: one of theirs may
/// be another program's by the time the server binds it.
async fn free_port() -> u16 {
    loop {
        let port = 20_000 + (uuid::Uuid::new_v4().as_u128() % 10_000) as u16;
        if tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return port;
        }
    }
}

/// Beyond this computer (`access`): the desktop opens a server to the local
/// network or anywhere. Its listeners there serve the server's routes over
/// plain HTTP, read no Mother Claude token, and without a key answer the
/// Claude API alone; with the key, everything. Through a tunnel (a proxied
/// request to the loopback port) the same holds once it is reachable from
/// anywhere. The main server's port can be chosen.
#[tokio::test]
async fn a_server_can_be_reached_beyond_this_computer() {
    let f = boot().await;

    // Only the desktop opens it.
    let resp = reqwest::Client::new()
        .post(format!("{}/api/bridge/start", f.app))
        .bearer_auth(&f.st.auth.script_token)
        .json(&json!({ "defaults": { "access": "all" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    let port = free_port().await;
    let (s, v) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "defaults": { "access": "all" }, "port": port })),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["networkUrls"].is_array(), "{v}");
    assert_eq!(v["defaults"]["access"], "all");
    assert_eq!(v["port"], port, "the chosen port");
    let api = format!("http://127.0.0.1:{port}");
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(f.scratch.path().join("app-data").join("api-servers.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(file["main"]["port"], port);
    // A device keeps it open on a restart.
    let resp = reqwest::Client::new()
        .post(format!("{}/api/bridge/start", f.app))
        .bearer_auth(&f.st.auth.script_token)
        .json(&json!({ "defaults": { "access": "all" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // A listener beyond this computer, served here on a loopback port: the
    // ingress is what counts.
    let net_port = free_port().await;
    let net = mother_claude_lib::bridge::claude_api::network::start(
        f.st.clone(),
        "main".into(),
        net_port,
        |_| vec!["127.0.0.1".parse().unwrap()],
    );
    let base = format!("http://127.0.0.1:{net_port}");
    let mut up = false;
    for _ in 0..1000 {
        if net.urls() == vec![base.clone()] {
            up = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(up, "the listener did not come up");

    let ask =
        json!({ "model": "m", "max_tokens": 5, "messages": [{ "role": "user", "content": "hi" }] });
    // No key: the Claude API answers…
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&ask)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = reqwest::get(format!("{base}/v1/models")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    // …the rest does not, and a Mother Claude token opens nothing there.
    for path in ["/v1/threads", "/threads", "/v1/requests"] {
        let resp = reqwest::Client::new()
            .get(format!("{base}{path}"))
            .bearer_auth(f.desktop())
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    // A client's conversations: only with the key.
    let resp = reqwest::get(format!("{base}/v1/conversations"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Through a tunnel: a proxied request to the loopback port.
    let proxied = |path: &str| {
        reqwest::Client::new()
            .post(format!("{api}{path}"))
            .header("x-forwarded-for", "203.0.113.9")
            .json(&ask)
    };
    assert_eq!(
        proxied("/v1/messages").send().await.unwrap().status(),
        StatusCode::OK
    );
    let resp = proxied("/threads").send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // With a key: everything, from anywhere — with it only.
    let (s, _) = dashboard(
        &f,
        "POST",
        "/api/bridge/start",
        Some(json!({ "defaults": { "access": "all" }, "key": "net-key-9876" })),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let resp = reqwest::Client::new()
        .post(format!("{base}/v1/messages"))
        .json(&ask)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let resp = reqwest::Client::new()
        .get(format!("{base}/v1/threads"))
        .header("x-api-key", "net-key-9876")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = reqwest::Client::new()
        .get(format!("{base}/v1/conversations"))
        .header("x-api-key", "net-key-9876")
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    // Only the desktop takes the key off a server that is open.
    let resp = reqwest::Client::new()
        .post(format!("{}/api/bridge/start", f.app))
        .bearer_auth(&f.st.auth.script_token)
        .json(&json!({ "defaults": { "access": "all" }, "key": "" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Kept to this computer: a tunnel gets nothing without a key.
    let (s, _) = dashboard(&f, "POST", "/api/bridge/start", Some(json!({ "key": "" }))).await;
    assert_eq!(s, StatusCode::OK);
    let resp = proxied("/v1/messages").send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    let v: Value = resp.json().await.unwrap();
    assert_eq!(v["error"]["code"], "tunneled_request_requires_token");

    // Stopped: the port closes.
    net.stop();
    let mut closed = false;
    for _ in 0..1000 {
        if reqwest::get(format!("{base}/v1/models")).await.is_err() {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(closed, "the listener did not close");
    assert!(net.urls().is_empty());

    // The chosen port holds after a relaunch.
    let next = relaunch(&f);
    assert_eq!(next.bridge.main().port(), Some(port));
}

/// What the host was sent, `op`, for requests whose system prompt is
/// `system` (each test below has its own).
fn host_ops_for(op: &str, system: &str) -> Vec<Value> {
    std::fs::read_to_string(host_log())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|r| r["op"] == op && r["systemPrompt"] == system)
        .collect()
}

/// The processes kept ready, once there are `n` (they start in the
/// background).
async fn parked(f: &Fixture, n: usize) -> Vec<String> {
    for _ in 0..1000 {
        let ids = f.st.bridge.api.spares.parked_ids();
        if ids.len() == n {
            return ids;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!(
        "expected {n} ready processes, have {:?}",
        f.st.bridge.api.spares.parked_ids()
    );
}

fn ask(system: &str, text: &str) -> Value {
    json!({
        "model": "claude-sonnet-5-5", "max_tokens": 256, "system": system,
        "messages": [{ "role": "user", "content": text }],
    })
}

/// Settings a client asks for again get a Claude Code process kept ready,
/// and the next new conversation with them starts in it (its id is the
/// process's); other settings start as before and leave it be.
#[tokio::test]
async fn new_conversations_start_in_a_process_kept_ready() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(2);
    let api = f.start(BridgeDefaults::default()).await;
    let system = "Read boards (ready).";

    // Asked once: nothing is kept for one request.
    let (s, _, v) = messages(&api, ask(system, "one"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(host_ops_for("spare.prewarm", system).is_empty());

    // Asked again (a new conversation of its own): one is kept, with the
    // conversation's settings and a folder of ours to wait in.
    let (s, _, v) = messages(&api, ask(system, "two"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ready = parked(&f, 1).await;
    let started = &host_ops("spare.prewarm", &ready[0])[0];
    assert_eq!(started["systemPrompt"], system);
    assert_eq!(started["model"], "claude-sonnet-5-5");
    assert_eq!(started["maxOutputTokens"], 256);
    assert_eq!(
        started["cwd"],
        Value::Null,
        "the folder comes with the claim"
    );
    let park = started["parkDir"].as_str().unwrap();
    assert!(park.ends_with("api-spares"), "{park}");
    assert!(Path::new(park).is_dir());

    // The next new conversation starts in it, under its id.
    let (s, h, v) = messages(&api, ask(system, "three"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), ready[0]);
    assert_eq!(text_of(&v), "Echo (turn 1): three");
    let created = &host_ops("session.create", &ready[0])[0];
    assert_eq!(created["spare"], true);
    assert_eq!(created["systemPrompt"], system);
    assert!(created["cwd"]
        .as_str()
        .is_some_and(|c| c.contains("claude-api")));
    let timing = h["server-timing"].to_str().unwrap();
    assert!(timing.contains("desc=\"a ready Claude Code\""), "{timing}");
    // …and another is kept for the one after it.
    let next = parked(&f, 1).await;
    assert_ne!(next, ready);

    // It goes on as any conversation does.
    let (s, h, v) = messages(
        &api,
        json!({
            "model": "claude-sonnet-5-5", "max_tokens": 256, "system": system,
            "messages": [
                { "role": "user", "content": "three" },
                { "role": "assistant", "content": v["content"] },
                { "role": "user", "content": "four" },
            ],
        }),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), ready[0]);
    assert_eq!(text_of(&v), "Echo (turn 2): four");

    // Other settings start as before and leave the ready one be.
    let (s, h, v) = messages(&api, ask("Something else (ready).", "five"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let other = conversation(&h);
    assert!(!next.contains(&other));
    assert_eq!(host_ops("session.create", &other)[0]["spare"], false);
    let timing = h["server-timing"].to_str().unwrap();
    assert!(timing.contains("desc=\"starting Claude Code\""), "{timing}");
    assert_eq!(f.st.bridge.api.spares.parked_ids(), next);

    // Past the limit, the one whose settings were asked for longest ago
    // goes.
    f.st.bridge.api.spares.set_limit(1);
    let (s, _, _) = messages(&api, ask("Something else (ready).", "six"), &[]).await;
    assert_eq!(s, StatusCode::OK);
    let replaced = parked(&f, 1).await;
    assert_ne!(replaced, next);
    assert_eq!(
        host_ops("spare.prewarm", &replaced[0])[0]["systemPrompt"],
        "Something else (ready)."
    );
    for _ in 0..1000 {
        if !host_ops("spare.close", &next[0]).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(host_ops("spare.close", &next[0]).len(), 1, "let go");
}

/// A process that could not start is not tried again for a while, one that
/// died is forgotten, and none is kept while they are off: the
/// conversations start as before.
#[tokio::test]
async fn ready_processes_that_fail_die_or_are_off_are_not_used() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(2);
    let api = f.start(BridgeDefaults::default()).await;

    let failing = "SPAREFAIL (ready).";
    for text in ["a", "b", "c", "d"] {
        let (s, _, v) = messages(&api, ask(failing, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(
        host_ops_for("spare.prewarm", failing).len(),
        1,
        "tried once"
    );
    assert!(f.st.bridge.api.spares.parked_ids().is_empty());

    let dying = "SPAREDIES (ready).";
    for text in ["a", "b"] {
        let (s, _, v) = messages(&api, ask(dying, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let mut died = None;
    for _ in 0..1000 {
        if let Some(op) = host_ops_for("spare.prewarm", dying).first() {
            died = op["sessionId"].as_str().map(str::to_string);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let died = died.expect("one was started");
    // (There for a moment, then gone: how soon that is heard of depends on how
    // busy the computer is.)
    let mut none = 0;
    for _ in 0..1000 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let gone = f.st.bridge.api.spares.parked_ids().is_empty();
        none = if gone { none + 1 } else { 0 };
        if none == 15 {
            break;
        }
    }
    assert_eq!(none, 15, "it died");
    let (s, h, v) = messages(&api, ask(dying, "c"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_ne!(conversation(&h), died);
    assert_eq!(
        host_ops("session.create", &conversation(&h))[0]["spare"],
        false
    );

    f.st.bridge.api.spares.set_limit(0);
    let off = "Off (ready).";
    for text in ["a", "b", "c"] {
        let (s, h, v) = messages(&api, ask(off, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(
            host_ops("session.create", &conversation(&h))[0]["spare"],
            false
        );
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(host_ops_for("spare.prewarm", off).is_empty());
}

/// An account whose sign-in fails has its ready processes let go, and gets
/// none until a turn of it works again.
#[tokio::test]
async fn a_failed_sign_in_lets_its_ready_processes_go() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(2);
    let api = f.start(BridgeDefaults::default()).await;
    let system = "Signed in (ready).";
    for text in ["a", "b"] {
        let (s, _, v) = messages(&api, ask(system, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let ready = parked(&f, 1).await;

    let (s, _, v) = messages(&api, ask("Another (ready).", "AUTHFAIL"), &[]).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED, "{v}");
    parked(&f, 0).await;
    for _ in 0..1000 {
        if !host_ops("spare.close", &ready[0]).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(host_ops("spare.close", &ready[0]).len(), 1, "let go");

    // Held: this request's turn works, but none was started before it did
    // (its answer comes after the request asked for one).
    let (s, _, v) = messages(&api, ask(system, "c LATER"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(host_ops_for("spare.prewarm", system).len(), 1);
    // A turn worked: the next request keeps one again.
    let (s, _, v) = messages(&api, ask(system, "d"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let again = parked(&f, 1).await;
    assert_ne!(again, ready);
}

/// A client folder named to keep one ready has a process of its own from
/// its first request, apart from the limit: a new conversation that takes it
/// gets the next one at once, it is never closed for being idle, a request
/// from inside the folder with other settings replaces it (never two), and
/// it is back as soon as its server starts again after a relaunch.
#[tokio::test]
async fn a_client_folder_keeps_one_ready_of_its_own() {
    let f = boot().await;
    // Off for everyone else: what the folder keeps counts apart.
    f.st.bridge.api.spares.set_limit(0);
    f.st.bridge.api.spares.set_kept_folders(&["xiangqi-solver"]);
    let defaults = BridgeDefaults {
        group_clients_by: Some("header".into()),
        ..BridgeDefaults::default()
    };
    let api = f.start(defaults.clone()).await;
    let system = "Read boards (kept).";
    let from = |client: &'static str| [("x-client-id", client)];

    // Its first request is enough.
    let (s, h, v) = messages(
        &api,
        ask(system, "one"),
        &from("xiangqi-solver/pc-1/2026-12-20"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let first = conversation(&h);
    assert_eq!(host_ops("session.create", &first)[0]["spare"], false);
    let ready = parked(&f, 1).await;
    assert_ne!(ready[0], first);
    assert_eq!(
        host_ops("spare.prewarm", &ready[0])[0]["systemPrompt"],
        system
    );

    // Another device's first read starts in it, and the next one starts at
    // once.
    let (s, h, v) = messages(
        &api,
        ask(system, "two"),
        &from("xiangqi-solver/pc-2/2026-12-20"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), ready[0]);
    assert_eq!(host_ops("session.create", &ready[0])[0]["spare"], true);
    let next = parked(&f, 1).await;
    assert_ne!(next, ready);

    // Never closed for being idle.
    f.st.bridge.api.spares.sweep(
        &f.st,
        std::time::Instant::now() + Duration::from_secs(3 * 60 * 60),
    );
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(f.st.bridge.api.spares.parked_ids(), next);
    assert!(host_ops("spare.close", &next[0]).is_empty());

    // A folder beside it, not inside it, keeps nothing.
    let lab = "Read boards (lab).";
    for text in ["a", "b"] {
        let (s, _, v) = messages(&api, ask(lab, text), &from("xiangqi-solver-lab/pc")).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(host_ops_for("spare.prewarm", lab).is_empty());
    assert_eq!(f.st.bridge.api.spares.parked_ids(), next);

    // Its settings change: the new ones are kept instead, never two.
    let medium = "Read boards (kept, medium).";
    let (s, _, v) = messages(
        &api,
        ask(medium, "three"),
        &from("xiangqi-solver/pc-1/2026-12-20"),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let changed = parked(&f, 1).await;
    assert_ne!(changed, next);
    let started = &host_ops("spare.prewarm", &changed[0])[0];
    assert_eq!(started["systemPrompt"], medium);
    for _ in 0..1000 {
        if !host_ops("spare.close", &next[0]).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(host_ops("spare.close", &next[0]).len(), 1, "let go");

    // What it keeps is saved, for the owner only.
    let park = Path::new(started["parkDir"].as_str().unwrap());
    let file = park.parent().unwrap().join("api-keep-ready.json");
    let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(kept["kept"].as_array().unwrap().len(), 1);
    assert_eq!(kept["kept"][0]["folder"], "xiangqi-solver");
    assert_eq!(kept["kept"][0]["options"]["systemPrompt"], medium);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // After a relaunch it is back once its server starts, before any
    // request.
    let again = relaunch(&f);
    again
        .bridge
        .api
        .spares
        .set_kept_folders(&["xiangqi-solver"]);
    control::start(&again, defaults).await.unwrap();
    let mut back = Vec::new();
    for _ in 0..1000 {
        back = again.bridge.api.spares.parked_ids();
        if !back.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(back.len(), 1, "back after the relaunch");
    assert_eq!(
        host_ops("spare.prewarm", &back[0])[0]["systemPrompt"],
        medium
    );
}

/// A client folder may keep its idle conversations open a time of its own;
/// the others' close after ten minutes, as before.
#[tokio::test]
async fn a_client_folder_keeps_its_idle_conversations_open_longer() {
    let f = boot().await;
    f.st.bridge.api.set_idle_close("xiangqi-solver=30m");
    let api = f
        .start(BridgeDefaults {
            group_clients_by: Some("header".into()),
            ..BridgeDefaults::default()
        })
        .await;
    let (s, h, v) = messages(
        &api,
        ask("Idle (kept).", "one"),
        &[("x-client-id", "xiangqi-solver/pc/2026-12-20")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let kept = conversation(&h);
    let (s, h, v) = messages(
        &api,
        ask("Idle (other).", "one"),
        &[("x-client-id", "elsewhere/pc")],
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let other = conversation(&h);
    // Both free (their turns ended).
    for _ in 0..1000 {
        let free = |id: &str| f.st.bridge.api.state_of(id) == Some((false, false));
        if free(&kept) && free(&other) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let open = |id: &str| f.st.bridge.api.with(id, |c| c.open).unwrap_or(false);
    assert!(open(&kept) && open(&other));

    let now = std::time::Instant::now();
    sweep::sweep(&f.st, now + Duration::from_secs(11 * 60)).await;
    assert!(open(&kept), "30 minutes for its folder");
    assert!(!open(&other), "ten for the others");
    sweep::sweep(&f.st, now + Duration::from_secs(31 * 60)).await;
    assert!(!open(&kept));
}

/// A server told to keep fewer conversations open closes its one used
/// longest ago sooner.
#[tokio::test]
async fn a_server_may_keep_fewer_conversations_open() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(0);
    f.st.bridge.api.set_max_open(2);
    let api = f.start(BridgeDefaults::default()).await;
    let mut ids = Vec::new();
    for i in 0..3 {
        let (s, h, v) = messages(&api, ask("Rooms (fewer).", &format!("read {i}")), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        ids.push(conversation(&h));
    }
    let open: Vec<String> =
        f.st.bridge
            .api
            .open_ones("main")
            .into_iter()
            .map(|(id, _)| id)
            .collect();
    assert_eq!(open.len(), 2, "{open:?}");
    assert!(!open.contains(&ids[0]));
    assert_eq!(host_ops("session.close", &ids[0]).len(), 1);
}

/// A client that hangs up while its conversation still opens leaves nothing
/// behind: Claude is asked nothing, a new conversation is closed and its files
/// go, and one there was is free for the next request.
#[tokio::test]
async fn a_client_that_hangs_up_as_its_conversation_opens_leaves_nothing_behind() {
    let f = boot().await;
    let api = deleting(&f).await;
    f.st.bridge.api.spares.set_limit(0);
    let system = "OPENS SLOWLY (hangs up).";
    let hangs_up = async |body: Value, id: &str| {
        let r = reqwest::Client::new()
            .post(format!("{api}/v1/messages"))
            .header("anthropic-version", "2023-06-01")
            .header("x-conversation-id", id)
            .timeout(Duration::from_millis(100));
        let r = r.json(&body).send().await;
        assert!(r.unwrap_err().is_timeout());
    };
    let until = async |what: &str, is: &dyn Fn() -> bool| {
        for _ in 0..1000 {
            if is() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("never: {what}");
    };

    for stream in [false, true] {
        let mut body = ask(system, "a board");
        body["stream"] = json!(stream);
        hangs_up(body, "").await;
    }
    let opened = || host_ops_for("session.create", system);
    until("both opened", &|| opened().len() == 2).await;
    for c in opened() {
        let id = c["sessionId"].as_str().unwrap();
        until("its process is closed", &|| {
            host_ops("session.close", id).len() == 1
        })
        .await;
        assert!(host_ops("session.input", id).is_empty());
        assert_eq!(f.st.bridge.api.state_of(id), None);
    }
    assert_eq!(f.st.bridge.api.open_ids(), Vec::<String>::new());
    let list = f.scratch.path().join("app-data").join(purge::FILE);
    until("its files are gone", &|| !list.exists()).await;

    let (s, h, v) = messages(&api, ask(system, "one"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let id = conversation(&h);
    let free = || f.st.bridge.api.state_of(&id) == Some((false, false));
    until("its turn ends", &free).await;
    routes::close_conversation(&f.st, &id).await;
    hangs_up(ask(system, "two"), &id).await;
    let again = || host_ops("session.create", &id).len() == 2;
    until("it opened again and is free", &|| again() && free()).await;
    let named = [("x-conversation-id", id.as_str())];
    let (s, _, v) = messages(&api, ask(system, "three"), &named).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(text_of(&v).ends_with(": three"), "{v}");
    assert_eq!(host_ops("session.input", &id).len(), 2, "never the second");

    // A conversation of the bridge's own is there to be seen, and closed.
    let known = f.st.bridge.threads().await.len();
    let body = json!({ "cwd": f.scratch.path(), "system_prompt_append": system });
    let r = reqwest::Client::new()
        .post(format!("{api}/v1/threads"))
        .timeout(Duration::from_millis(100));
    let r = r.json(&body).send().await;
    assert!(r.unwrap_err().is_timeout());
    for _ in 0..1000 {
        if f.st.bridge.threads().await.len() > known {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("nobody knows of the session it opened");
}

/// `speed: "fast"` runs the conversation in Claude Code's fast mode (the
/// Agent SDK's opt-in, `fastMode`), and it is one of the settings: the same
/// history at standard speed goes on in a conversation of its own, and a
/// process kept ready for the fast settings starts with it.
#[tokio::test]
async fn fast_mode_is_asked_for_with_speed() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(1);
    let api = f.start(BridgeDefaults::default()).await;
    let system = "Read boards (fast).";
    let fast = |text: &str| {
        let mut b = ask(system, text);
        b["speed"] = json!("fast");
        b
    };

    let (s, h, a1) = messages(&api, fast("one"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{a1}");
    assert!(h.get("x-mother-claude-ignored").is_none(), "{h:?}");
    let first = conversation(&h);
    assert_eq!(host_ops("session.create", &first)[0]["fastMode"], true);

    // Asked again: the process kept ready has fast mode too.
    let (s, _, v) = messages(&api, fast("two"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let ready = parked(&f, 1).await;
    assert_eq!(host_ops("spare.prewarm", &ready[0])[0]["fastMode"], true);

    // The same history at standard speed: other settings.
    let mut again = ask(system, "one");
    again["messages"] = json!([
        { "role": "user", "content": "one" },
        { "role": "assistant", "content": a1["content"] },
        { "role": "user", "content": "again" },
    ]);
    let (s, h, v) = messages(&api, again, &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let standard = conversation(&h);
    assert_ne!(standard, first);
    assert_eq!(host_ops("session.create", &standard)[0]["fastMode"], false);
}

/// Claude refusing the account itself (a subscription with a payment past
/// due: `oauth_org_not_allowed`) is the API's 403 in Claude Code's words,
/// with no code. The account keeps it, in its view, and its ready processes
/// go, until a turn of it works; no request is refused because of it.
#[tokio::test]
async fn a_refused_account_is_a_403_kept_until_a_turn_works() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(2);
    let api = f.start(BridgeDefaults::default()).await;
    let system = "Refused (ready).";
    for text in ["a", "b"] {
        let (s, _, v) = messages(&api, ask(system, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let ready = parked(&f, 1).await;

    let (s, _, v) = messages(
        &api,
        ask("Another (ready).", "APIERR:oauth_org_not_allowed"),
        &[],
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["type"], "permission_error");
    assert_eq!(
        v["error"]["message"],
        "Claude Code says oauth_org_not_allowed"
    );
    assert!(v["error"].get("code").is_none(), "{v}");

    // Kept on the account and shown in its view.
    let (s, account) = dashboard(&f, "GET", "/api/accounts/default", None).await;
    assert_eq!(s, StatusCode::OK, "{account}");
    assert_eq!(account["refused"]["kind"], "oauth_org_not_allowed");
    assert_eq!(
        account["refused"]["message"],
        "Claude Code says oauth_org_not_allowed"
    );
    assert!(account["refused"]["at"].as_i64().unwrap() > 0);
    // Its ready processes go.
    parked(&f, 0).await;
    for _ in 0..1000 {
        if !host_ops("spare.close", &ready[0]).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(host_ops("spare.close", &ready[0]).len(), 1, "let go");

    // A turn of another kind of trouble says nothing of the account.
    let (s, _, v) = messages(&api, ask(system, "APIERR:overloaded"), &[]).await;
    assert_eq!(s.as_u16(), 529, "{v}");
    assert_eq!(v["error"]["type"], "overloaded_error");
    let (_, account) = dashboard(&f, "GET", "/api/accounts/default", None).await;
    assert_eq!(account["refused"]["kind"], "oauth_org_not_allowed");

    // Nothing is refused because of it, and a turn that works clears it.
    let (s, _, v) = messages(&api, ask(system, "c"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, account) = dashboard(&f, "GET", "/api/accounts/default", None).await;
    assert!(account.get("refused").is_none(), "{account}");
}

/// An added API server on a free port of its own, started with the
/// defaults it was added with: its id and its address.
async fn other_server(f: &Fixture, name: &str) -> (String, String) {
    let server = control::add_server(&f.st, name, Some(0), BridgeDefaults::default())
        .await
        .unwrap();
    control::start_server(&f.st, &server.id, None, TokenPolicy::Local)
        .await
        .unwrap();
    let port = server.bound_port().unwrap();
    (server.id.clone(), format!("http://127.0.0.1:{port}"))
}

/// Each API server keeps its own ready processes: the same settings asked
/// of two servers get one each, the limit is each server's, a new
/// conversation takes only its own server's, and a server that stops lets
/// its own go.
#[tokio::test]
async fn each_server_keeps_its_own_ready_processes() {
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(1);
    let main = f.start(BridgeDefaults::default()).await;
    let (other_id, other) = other_server(&f, "Other services").await;
    let system = "Two rooms (ready).";

    for text in ["m1", "m2"] {
        let (s, _, v) = messages(&main, ask(system, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let mains = parked(&f, 1).await;

    // The same settings asked of the other server: one of its own, and the
    // main server's stays (one each).
    for text in ["o1", "o2"] {
        let (s, _, v) = messages(&other, ask(system, text), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    let both = parked(&f, 2).await;
    assert!(both.contains(&mains[0]), "{both:?}");
    let others: Vec<String> = both.into_iter().filter(|id| *id != mains[0]).collect();

    // A new conversation takes its own server's.
    let (s, h, v) = messages(&other, ask(system, "o3"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), others[0]);
    let (s, h, v) = messages(&main, ask(system, "m3"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), mains[0]);

    // Each keeps one again; the other server stops and lets its own go.
    let again = parked(&f, 2).await;
    control::stop_server(&f.st, &other_id).await.unwrap();
    let left = parked(&f, 1).await;
    let gone: Vec<&String> = again.iter().filter(|id| !left.contains(id)).collect();
    assert_eq!(gone.len(), 1, "{again:?} {left:?}");
    for _ in 0..1000 {
        if !host_ops("spare.close", gone[0]).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(host_ops("spare.close", gone[0]).len(), 1, "let go");
    // The one left is the main server's.
    let (s, h, v) = messages(&main, ask(system, "m4"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(conversation(&h), left[0]);
}

/// Each API server has its own room of open conversations: past its limit
/// a server closes its own one used longest ago, never another server's.
#[tokio::test]
async fn one_servers_clients_never_close_another_servers_conversations() {
    use mother_claude_lib::bridge::claude_api::routes::MAX_OPEN;
    let f = boot().await;
    f.st.bridge.api.spares.set_limit(0);
    let main = f.start(BridgeDefaults::default()).await;
    let (other_id, other) = other_server(&f, "Other services").await;
    let system = "Rooms (open).";
    let open = |server: &str| -> Vec<String> {
        let mut ids: Vec<String> =
            f.st.bridge
                .api
                .open_ones(server)
                .into_iter()
                .map(|(id, _)| id)
                .collect();
        ids.sort();
        ids
    };

    let mut mains = Vec::new();
    for i in 0..MAX_OPEN {
        let (s, h, v) = messages(&main, ask(system, &format!("main {i}")), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        mains.push(conversation(&h));
    }
    let mut all_mains = mains.clone();
    all_mains.sort();
    assert_eq!(open("main"), all_mains);

    // The other server's clients open more than its limit: it closes its
    // own one used longest ago, and every one of the main server's stays.
    let mut others = Vec::new();
    for i in 0..=MAX_OPEN {
        let (s, h, v) = messages(&other, ask(system, &format!("other {i}")), &[]).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        others.push(conversation(&h));
    }
    assert_eq!(open("main"), all_mains);
    let open_others = open(&other_id);
    assert_eq!(open_others.len(), MAX_OPEN);
    assert!(!open_others.contains(&others[0]));
    assert_eq!(host_ops("session.close", &others[0]).len(), 1);

    // The main server's next one closes its own.
    let (s, _, v) = messages(&main, ask(system, "main more"), &[]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let open_mains = open("main");
    assert_eq!(open_mains.len(), MAX_OPEN);
    assert!(!open_mains.contains(&mains[0]));
    assert_eq!(open(&other_id), open_others);
}
