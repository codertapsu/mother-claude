//! ChatGPT conversations (`chatgpt::threads` and around it) through the
//! dashboard's own API, against the fake Codex: a turn and what shows of it,
//! messages while one runs, approvals, pictures, settings, and what happens
//! when Codex ends, Mother Claude restarts or the ChatGPT app has the
//! conversation open.

use std::path::PathBuf;
use std::time::Duration;

use mother_claude_lib::server::ws::ServerEvent;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use super::{kept, Test};

/// A project folder.
fn folder() -> PathBuf {
    let dir = kept::tempdir().unwrap().keep();
    std::fs::canonicalize(dir).unwrap()
}

impl Test {
    /// Starts a conversation that says `prompt`; its id.
    async fn talk(&self, prompt: &str) -> String {
        self.talk_with(json!({ "prompt": prompt })).await
    }

    async fn talk_with(&self, more: Value) -> String {
        let mut body = json!({ "assistant": "chatgpt", "cwd": folder() });
        for (k, v) in more.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (code, v) = self.api(Method::POST, "/sessions", body).await;
        assert_eq!(code, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    /// The session once it is in the list and `ok` says so.
    async fn when(&self, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let path = format!("/sessions/{id}");
        let mut last = Value::Null;
        for _ in 0..300 {
            let (code, v) = self.api(Method::GET, &path, json!({})).await;
            if code == StatusCode::OK && ok(&v) {
                return v;
            }
            last = v;
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{what}: {last:#}");
    }

    /// The session once its turn is over.
    async fn done(&self, id: &str) -> Value {
        self.when(id, "the turn ends", |s| {
            s["status"] == "idle" && s["queued"] == 0
        })
        .await
    }

    async fn send(&self, id: &str, text: &str) -> (StatusCode, Value) {
        self.api(
            Method::POST,
            &format!("/sessions/{id}/message"),
            json!({ "text": text }),
        )
        .await
    }

    async fn events(&self, id: &str) -> Vec<Value> {
        let (code, v) = self
            .api(
                Method::GET,
                &format!("/sessions/{id}/transcript"),
                json!({}),
            )
            .await;
        assert_eq!(code, StatusCode::OK, "{v}");
        v["events"].as_array().unwrap().clone()
    }

    /// `kind: text` of each event of these kinds.
    async fn lines(&self, id: &str, kinds: &[&str]) -> Vec<String> {
        self.events(id)
            .await
            .iter()
            .filter(|e| kinds.contains(&e["kind"].as_str().unwrap()))
            .map(|e| {
                format!(
                    "{}: {}",
                    e["kind"].as_str().unwrap(),
                    e["text"].as_str().unwrap_or("")
                )
            })
            .collect()
    }

    /// The params Codex was last called `method` with.
    fn last_call(&self, method: &str) -> Value {
        self.fake
            .log("in")
            .into_iter()
            .rfind(|m| m["method"] == method)
            .unwrap_or_else(|| panic!("{method} was not called"))["params"]
            .clone()
    }

    fn calls(&self, method: &str) -> usize {
        self.fake.called().iter().filter(|m| *m == method).count()
    }
}

#[tokio::test]
async fn a_conversation_starts_answers_and_shows_like_a_session() {
    let t = Test::on(json!({})).await;
    let cwd = folder();
    let id = t
        .talk_with(json!({ "cwd": cwd, "prompt": "[think] Write a post", "model": "gpt-6-luna", "effort": "low" }))
        .await;
    let s = t.done(&id).await;
    assert_eq!(s["assistant"], "chatgpt");
    assert_eq!(s["access"], "folder");
    assert_eq!(s["name"], "[think] Write a post");
    assert_eq!(s["cwd"], cwd.to_str().unwrap());
    assert_eq!((&s["owned"], &s["live"]), (&json!(true), &json!(true)));
    assert_eq!(s["model"]["id"], "gpt-6-luna");
    assert_eq!(s["effort"], "low");
    assert_eq!(s["lastMessage"], "You said: [think] Write a post");
    assert_eq!(s["messageCount"], 2);
    assert_eq!(s["context"]["window"], 272000);
    assert_eq!(s["usage"]["cacheRead"], 9000);

    let events = t.events(&id).await;
    let kinds: Vec<_> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["prompt", "thinking", "text"]);
    assert_eq!(events[0]["text"], "[think] Write a post");

    // It asks the person, may write in its folder only, brings no hands of
    // its own, and leaves the person's Codex settings alone.
    let p = t.last_call("thread/start");
    assert_eq!(p["approvalsReviewer"], "user");
    assert_eq!(p["approvalPolicy"], "on-request");
    assert_eq!(p["sandbox"], "workspace-write");
    let config = &p["config"];
    assert_eq!(
        config["projects"][cwd.to_str().unwrap()]["trust_level"],
        "untrusted"
    );
    assert_eq!(
        config["plugins"]["browser@openai-bundled"]["enabled"],
        false
    );
    assert_eq!(
        config["mcp_servers"],
        json!({ "node_repl": { "enabled": false } })
    );

    // It is in the list beside Claude's.
    let (_, v) = t.api(Method::GET, "/sessions", json!({})).await;
    let row = &v["sessions"][0];
    assert_eq!(
        (&row["id"], &row["assistant"]),
        (&json!(id), &json!("chatgpt"))
    );
    for (find, n) in [
        ("q=write+a+post", 1),
        ("surface=chatgpt", 1),
        ("surface=mother-claude", 0),
    ] {
        let (_, v) = t
            .api(Method::GET, &format!("/sessions?{find}"), json!({}))
            .await;
        assert_eq!(v["sessions"].as_array().unwrap().len(), n, "{find}");
    }
}

#[tokio::test]
async fn who_watches_sees_it_written() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    let (_, page) = t
        .api(
            Method::GET,
            &format!("/sessions/{id}/transcript"),
            json!({}),
        )
        .await;
    let tail = page["tail"].as_str().unwrap().to_string();

    let mut bus = t.st.bus.subscribe();
    t.send(&id, "[free ls] and again").await;
    t.done(&id).await;
    let frames: Vec<Value> = std::iter::from_fn(|| bus.try_recv().ok())
        .filter(|e| {
            matches!(
                &**e,
                ServerEvent::Stream { .. } | ServerEvent::Transcript { .. }
            )
        })
        .map(|e| serde_json::to_value(&*e).unwrap())
        .collect();
    let live: String = frames
        .iter()
        .filter(|f| f["t"] == "stream" && f["kind"] == "text")
        .map(|f| f["delta"].as_str().unwrap())
        .collect();
    assert_eq!(live, "You said: [free ls] and again");
    assert!(frames
        .iter()
        .any(|f| f["kind"] == "tool" && f["tool"]["summary"] == "ls"));
    // Each append has the cursor the next one goes on from.
    let appended: Vec<&Value> = frames.iter().filter(|f| f["t"] == "transcript").collect();
    let kinds: Vec<&str> = appended
        .iter()
        .flat_map(|f| f["events"].as_array().unwrap())
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["prompt", "tool", "result", "text"]);

    let (_, after) = t
        .api(
            Method::GET,
            &format!("/sessions/{id}/transcript?after={tail}"),
            json!({}),
        )
        .await;
    assert_eq!(after["events"].as_array().unwrap().len(), 4);
    assert_eq!(after["tail"], appended.last().unwrap()["tail"]);
    // A cursor of another reading starts over.
    let (_, after) = t
        .api(
            Method::GET,
            &format!("/sessions/{id}/transcript?after=12"),
            json!({}),
        )
        .await;
    assert_eq!(after["reset"], true);
}

#[tokio::test]
async fn a_turn_that_fails_says_why() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[fail You have reached your limit.]").await;
    let s = t.done(&id).await;
    assert_eq!(s["lastError"]["text"], "You have reached your limit.");
    assert_eq!(s["lastError"]["kind"], "usageLimitExceeded");
    assert_eq!(
        t.lines(&id, &["error"]).await,
        ["error: You have reached your limit."]
    );
    // The next turn that works clears it.
    t.send(&id, "again").await;
    let s = t.done(&id).await;
    assert_eq!(s.get("lastError"), None);
}

#[tokio::test]
async fn a_codex_that_ends_in_a_turn_is_said_and_the_conversation_goes_on() {
    let t = Test::on(json!({})).await;
    let id = t.talk("before").await;
    t.done(&id).await;
    t.send(&id, "[crash]").await;
    let s = t
        .when(&id, "it is said", |s| s["lastError"]["kind"] == "stopped")
        .await;
    assert_eq!(s["status"], "idle");
    assert!(s["lastError"]["text"]
        .as_str()
        .unwrap()
        .contains("the fake ends in a turn"));
    let (code, _) = t.send(&id, "after").await;
    assert_eq!(code, StatusCode::OK);
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: after");
    assert_eq!(t.fake.starts(), 2);
    assert_eq!(t.calls("thread/resume"), 1);
}

#[tokio::test]
async fn it_starts_only_where_the_caller_may_work() {
    let t = Test::on(json!({})).await;
    let r = t
        .http
        .post(format!("{}/api/sessions", t.base))
        .bearer_auth(&t.st.auth.script_token)
        .json(&json!({ "assistant": "chatgpt", "cwd": folder(), "prompt": "x" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["error"]["code"], "untrusted_cwd");
    for bad in [json!("relative"), json!("/no/such/folder")] {
        let (code, _) = t
            .api(
                Method::POST,
                "/sessions",
                json!({ "assistant": "chatgpt", "cwd": bad, "prompt": "x" }),
            )
            .await;
        assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(t.calls("thread/start"), 0);
}
