//! ChatGPT conversations (`chatgpt::threads` and around it) through the
//! dashboard's own API, against the fake Codex: a turn and what shows of it,
//! messages while one runs, approvals, pictures, settings, and what happens
//! when Codex ends, Mother Claude restarts or the ChatGPT app has the
//! conversation open.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mother_claude_lib::chatgpt::{self, threads};
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::ws::ServerEvent;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use super::{kept, Fake, Test};

mod edges;
mod live;
mod together;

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

    async fn session(&self, id: &str) -> Value {
        let (code, v) = self
            .api(Method::GET, &format!("/sessions/{id}"), json!({}))
            .await;
        assert_eq!(code, StatusCode::OK, "{v}");
        v
    }

    /// Every conversation is let go of, as nobody uses one. (One whose turn
    /// ended this very moment is still looked through for messages that wait:
    /// it goes at the next look.)
    async fn let_go(&self) {
        for _ in 0..1000 {
            threads::sweep(&self.st, Duration::ZERO).await;
            if !self.st.chatgpt.threads.any_open() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("a conversation nobody uses is held on to");
    }

    /// The session once it is in the list and `ok` says so.
    async fn when(&self, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        let path = format!("/sessions/{id}");
        let mut last = Value::Null;
        for _ in 0..1000 {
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

    /// Its card, once it is there.
    async fn card(&self, id: &str) -> Value {
        let s = self
            .when(id, "a card", |s| {
                s["pendingDetail"].as_array().is_some_and(|p| !p.is_empty())
            })
            .await;
        assert_eq!(s["status"], "waiting");
        s["pendingDetail"][0].clone()
    }

    async fn respond(&self, id: &str, card: &Value, answer: Value) {
        let mut body = json!({ "requestId": card["id"] });
        for (k, v) in answer.as_object().unwrap() {
            body[k] = v.clone();
        }
        let (code, v) = self
            .api(Method::POST, &format!("/sessions/{id}/respond"), body)
            .await;
        assert_eq!(code, StatusCode::OK, "{v}");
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
    let mut servers = config["mcp_servers"].clone();
    let ours = servers.as_object_mut().unwrap().remove("mother_claude");
    assert!(ours.is_some(), "Mother Claude's tools (together.rs)");
    assert_eq!(servers, json!({ "node_repl": { "enabled": false } }));

    // None of Claude's accounts runs it.
    let counts = mother_claude_lib::claude::accounts::view::live_counts(&t.st).await;
    assert!(counts.is_empty(), "{counts:?}");

    // It is in the list beside Claude's.
    let (_, v) = t.api(Method::GET, "/sessions", json!({})).await;
    let row = &v["sessions"][0];
    assert_eq!(
        (&row["id"], &row["assistant"]),
        (&json!(id), &json!("chatgpt"))
    );
    // *Select all* is for Claude Code's files.
    let (_, v) = t.api(Method::GET, "/sessions?view=ids", json!({})).await;
    assert_eq!(v["ids"], json!([]));
    for (find, n) in [
        ("q=write+a+post", 1),
        ("q=ChatGPT", 1),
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
async fn a_message_during_a_turn_goes_into_it() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[wait] first").await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    let (code, v) = t.send(&id, "second").await;
    assert_eq!((code, &v["delivery"]), (StatusCode::OK, &json!("queued")));
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: second");
    assert_eq!(t.calls("turn/start"), 1, "one turn took both");
    assert_eq!(
        t.lines(&id, &["prompt", "text"]).await,
        [
            "prompt: [wait] first",
            "text: You said: [wait] first",
            "prompt: second",
            "text: You said: second"
        ]
    );
}

#[tokio::test]
async fn a_turn_that_takes_nothing_gets_it_afterwards() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[busy] first").await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    t.send(&id, "taken back").await;
    t.send(&id, "second").await;
    // Each is given to the turn first; it refuses both.
    let s = t
        .when(&id, "both wait here", |s| {
            let queue = s["queuedMessages"].as_array().unwrap();
            queue.len() == 2 && queue.iter().all(|q| q["cancellable"] == true)
        })
        .await;
    let queue = s["queuedMessages"].as_array().unwrap();
    assert_eq!(queue[0]["text"], "taken back");
    let first = queue[0]["id"].as_str().unwrap();
    let (code, _) = t
        .api(
            Method::DELETE,
            &format!("/sessions/{id}/queue/{first}"),
            json!({}),
        )
        .await;
    assert_eq!(code, StatusCode::OK);
    std::fs::write(t.fake.dir.join("go-on"), "").unwrap();
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: second");
    assert_eq!(t.calls("turn/start"), 2);
    let said = t.lines(&id, &["prompt"]).await;
    assert_eq!(said, ["prompt: [busy] first", "prompt: second"]);
}

#[tokio::test]
async fn an_interrupt_loses_no_message_and_send_now_is_one() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[wait] [wait] first").await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    // The first ends the first wait; the second is not read before the
    // interrupt.
    t.send(&id, "one").await;
    let (_, two) = t.send(&id, "two").await;
    let message = two["messageId"].as_str().unwrap();
    let (code, v) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/queue/{message}/send-now"),
            json!({}),
        )
        .await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: two");
    let said = t.lines(&id, &["prompt"]).await;
    assert_eq!(said.last().unwrap(), "prompt: two");
    assert_eq!(said.iter().filter(|l| *l == "prompt: one").count(), 1);
    assert_eq!(said.iter().filter(|l| *l == "prompt: two").count(), 1);

    // Interrupt alone just stops it.
    t.send(&id, "[wait] long").await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    let (code, _) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/interrupt"),
            json!({}),
        )
        .await;
    assert_eq!(code, StatusCode::OK);
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: two");
}

#[tokio::test]
async fn what_goes_beyond_is_asked_as_a_card() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[run npm publish] done").await;
    let card = t.card(&id).await;
    assert_eq!(card["source"], "chatgpt");
    assert_eq!(card["toolName"], "Bash");
    assert_eq!(card["title"], "ChatGPT wants to run a command");
    assert_eq!(card["input"]["command"], "npm publish");
    // The inbox has it too.
    let (_, inbox) = t.api(Method::GET, "/inbox", json!({})).await;
    assert!(inbox.to_string().contains("npm publish"));
    t.respond(&id, &card, json!({ "decision": "allow" })).await;
    t.done(&id).await;
    let events = t.events(&id).await;
    let result = events.iter().find(|e| e["kind"] == "result").unwrap();
    assert_eq!(result["result"]["text"], "ran npm publish\n");

    // A no with a reason: the reason reaches ChatGPT.
    t.send(&id, "[run rm -r build]").await;
    let card = t.card(&id).await;
    t.respond(
        &id,
        &card,
        json!({ "decision": "deny", "message": "Keep the build." }),
    )
    .await;
    t.done(&id).await;
    let lines = t.lines(&id, &["prompt"]).await;
    assert_eq!(lines.last().unwrap(), "prompt: Keep the build.");
    let events = t.events(&id).await;
    assert!(events
        .iter()
        .any(|e| e["result"]["text"] == "Not allowed." && e["result"]["isError"] == true));
}

#[tokio::test]
async fn a_saved_permission_answers_for_the_person() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[run npm test]").await;
    let card = t.card(&id).await;
    t.respond(
        &id,
        &card,
        json!({ "decision": "allow", "remember": { "scope": "session", "patterns": ["npm test"] } }),
    )
    .await;
    t.done(&id).await;
    t.send(&id, "[run npm test -- --all] fine").await;
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: [run npm test -- --all] fine");
    // One it does not cover is still asked, and an interrupt takes the card.
    t.send(&id, "[run npm publish]").await;
    t.card(&id).await;
    t.api(
        Method::POST,
        &format!("/sessions/{id}/interrupt"),
        json!({}),
    )
    .await;
    let s = t.done(&id).await;
    assert!(s["pendingDetail"].as_array().unwrap().is_empty());

    // A change of several files is allowed when each of them is.
    t.send(&id, "[askpatch social/one.md]").await;
    let card = t.card(&id).await;
    assert_eq!(card["grant"]["suggested"], json!(["social/**"]));
    t.respond(
        &id,
        &card,
        json!({ "decision": "allow", "remember": { "scope": "session", "patterns": ["social/**"] } }),
    )
    .await;
    t.done(&id).await;
    t.send(&id, "[askpatch social/two.md,social/three.md] fine")
        .await;
    let s = t.done(&id).await;
    assert_eq!(
        s["lastMessage"],
        "You said: [askpatch social/two.md,social/three.md] fine"
    );
    t.send(&id, "[askpatch social/four.md,app/main.rs]").await;
    let card = t.card(&id).await;
    assert_eq!(card["title"], "ChatGPT wants to change 2 files");
    assert_eq!(
        card["grant"]["suggested"],
        json!(["social/**", "app/**"]),
        "what it offers names both"
    );
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    t.done(&id).await;
}

#[tokio::test]
async fn sites_files_access_questions_and_apps_are_cards_too() {
    let t = Test::on(json!({})).await;
    let id = t
        .talk("[net docs.rs] [askpatch /work/.git/hooks/pre-commit] [access /other] [ask] [app]")
        .await;
    let card = t.card(&id).await;
    assert_eq!(card["title"], "ChatGPT wants to reach docs.rs");
    t.respond(&id, &card, json!({ "decision": "allow" })).await;

    let next = |before: Value| {
        let (t, id) = (&t, &id);
        async move {
            t.when(id, "the next card", |s| {
                s["pendingDetail"][0]["id"].is_string() && s["pendingDetail"][0]["id"] != before
            })
            .await["pendingDetail"][0]
                .clone()
        }
    };
    let card = next(card["id"].clone()).await;
    assert_eq!(card["toolName"], "Edit");
    assert_eq!(card["dangerous"], true, "a git hook: {card}");
    t.respond(&id, &card, json!({ "decision": "deny" })).await;

    let card = next(card["id"].clone()).await;
    assert!(card["detail"]
        .as_str()
        .unwrap()
        .contains("change files in /other"));
    assert!(card["grant"].is_null(), "each ask for more is its own");
    t.respond(&id, &card, json!({ "decision": "allow" })).await;

    let card = next(card["id"].clone()).await;
    assert_eq!(card["kind"], "question");
    assert_eq!(card["questions"][0]["options"][0]["label"], "Warm");
    t.respond(
        &id,
        &card,
        json!({ "decision": "allow", "answers": { "Which tone?": "Warm" } }),
    )
    .await;

    let card = next(card["id"].clone()).await;
    assert_eq!(card["title"], "ChatGPT wants to use GitHub");
    t.respond(&id, &card, json!({ "decision": "deny" })).await;

    t.done(&id).await;
    let said = t.lines(&id, &["text"]).await;
    assert!(said[0].contains("\"write\": [\"/other\"]"), "{said:?}");
    assert_eq!(said[1], "text: The tone is ['Warm'].");
    assert_eq!(said[2], "text: The app: decline.");
}

#[tokio::test]
async fn full_access_asks_nobody_and_needs_the_right_to_give_it() {
    let t = Test::on(json!({})).await;
    let as_script = |path: String, body: Value| {
        let (http, base, token) = (
            t.http.clone(),
            t.base.clone(),
            t.st.auth.script_token.clone(),
        );
        async move {
            http.post(format!("{base}/api{path}"))
                .bearer_auth(token)
                .json(&body)
                .send()
                .await
                .unwrap()
                .status()
        }
    };
    let full = json!({ "assistant": "chatgpt", "cwd": folder(), "access": "full", "prompt": "hi" });
    assert_eq!(
        as_script("/sessions".into(), full).await,
        StatusCode::FORBIDDEN
    );
    let id = t.talk("hello").await;
    t.done(&id).await;
    let path = format!("/sessions/{id}/access");
    assert_eq!(
        as_script(path.clone(), json!({ "access": "full" })).await,
        StatusCode::FORBIDDEN
    );
    let (code, _) = t
        .api(Method::POST, &path, json!({ "access": "full" }))
        .await;
    assert_eq!(code, StatusCode::OK);
    let s = t.session(&id).await;
    assert_eq!(s["access"], "full");
    assert_eq!(s["permissionMode"], "bypassPermissions");
    // Nor may a caller without the right write to it now.
    let status = as_script(format!("/sessions/{id}/message"), json!({ "text": "x" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    t.send(&id, "[run make] done").await;
    t.done(&id).await;
    let p = t.last_call("turn/start");
    assert_eq!(p["approvalPolicy"], "never");
    assert_eq!(p["sandboxPolicy"]["type"], "dangerFullAccess");
}

#[tokio::test]
async fn pictures_show_and_are_saved_into_the_project() {
    let t = Test::on(json!({})).await;
    let cwd = folder();
    let id = t
        .talk_with(json!({ "cwd": cwd, "prompt": "[picture A blue circle] [nopicture] ready" }))
        .await;
    t.done(&id).await;
    let events = t.events(&id).await;
    let tools: Vec<&str> = events
        .iter()
        .filter_map(|e| e["tool"]["name"].as_str())
        .collect();
    assert_eq!(tools, ["ImageGeneration", "ImageGeneration"]);
    let pictures: Vec<&Value> = events.iter().filter(|e| e["kind"] == "image").collect();
    assert_eq!(
        pictures.len(),
        1,
        "the one that was refused shows why instead"
    );
    assert!(events.iter().any(|e| e["result"]["text"]
        .as_str()
        .is_some_and(|t| t.contains("limit for pictures"))));
    let shown = pictures[0]["image"]["ref"].as_str().unwrap().to_string();

    let get = |path: String| {
        let (http, base, token) = (t.http.clone(), t.base.clone(), t.st.auth.token.clone());
        async move {
            http.get(format!("{base}{path}"))
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
        }
    };
    let r = get(shown.clone()).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["content-type"], "image/png");
    assert_eq!(r.headers()["x-content-type-options"], "nosniff");
    assert!(r.bytes().await.unwrap().starts_with(b"\x89PNG"));
    // Without a token there is none, nor for another item.
    let r = t
        .http
        .get(format!("{}{shown}", t.base))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    let other = shown.replace("exec-", "exex-");
    assert_eq!(get(other).await.status(), StatusCode::NOT_FOUND);

    let save = shown.strip_prefix("/api").unwrap().to_string() + "/save";
    let (code, v) = t.api(Method::POST, &save, json!({})).await;
    assert_eq!(
        (code, &v["file"]),
        (StatusCode::OK, &json!("pictures/a-blue-circle.png"))
    );
    let (_, v) = t
        .api(
            Method::POST,
            &save,
            json!({ "folder": "social", "name": "Launch day" }),
        )
        .await;
    assert_eq!(v["file"], "social/launch-day.png");
    assert!(cwd.join("social/launch-day.png").is_file());
    let (code, _) = t
        .api(Method::POST, &save, json!({ "folder": "../out" }))
        .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn its_settings_hold_from_the_next_turn() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    for (path, body) in [
        ("model", json!({ "model": "gpt-6-luna" })),
        ("effort", json!({ "effort": "ultra" })),
        ("access", json!({ "access": "read" })),
        ("rename", json!({ "name": "  Launch   post " })),
    ] {
        let (code, v) = t
            .api(Method::POST, &format!("/sessions/{id}/{path}"), body)
            .await;
        assert_eq!(code, StatusCode::OK, "{path}: {v}");
    }
    let s = t.session(&id).await;
    assert_eq!(s["name"], "Launch post");
    assert_eq!(
        (&s["effort"], &s["access"]),
        (&json!("ultra"), &json!("read"))
    );
    assert_eq!(t.last_call("thread/name/set")["name"], "Launch post");
    t.send(&id, "again").await;
    t.done(&id).await;
    let p = t.last_call("turn/start");
    assert_eq!(
        (&p["model"], &p["effort"]),
        (&json!("gpt-6-luna"), &json!("ultra"))
    );
    assert_eq!(p["sandboxPolicy"]["type"], "readOnly");
    // A Claude mode is not one of its settings.
    let (code, v) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/mode"),
            json!({ "mode": "plan" }),
        )
        .await;
    assert_eq!(
        (code, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("not_supported"))
    );

    let (_, v) = t.api(Method::GET, "/chatgpt/models", json!({})).await;
    let names: Vec<&str> = v["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["GPT-6.3-Astra", "GPT-6-Luna"], "no hidden one");
    assert_eq!(t.session(&id).await["model"]["label"], "gpt-6-luna");
    t.send(&id, "once more").await;
    let s = t.done(&id).await;
    assert_eq!(s["model"]["label"], "GPT-6-Luna");

    // An effort the next model does not have is not asked of it.
    for (path, body) in [
        ("model", json!({ "model": "gpt-6.3-astra" })),
        ("effort", json!({ "effort": "ultra" })),
        ("model", json!({ "model": "gpt-6-luna" })),
    ] {
        let path = format!("/sessions/{id}/{path}");
        let (code, _) = t.api(Method::POST, &path, body).await;
        assert_eq!(code, StatusCode::OK);
    }
    t.send(&id, "and again").await;
    t.done(&id).await;
    let p = t.last_call("turn/start");
    assert_eq!(
        (&p["model"], &p["effort"]),
        (&json!("gpt-6-luna"), &json!("low")),
        "its usual one"
    );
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
async fn a_restart_of_mother_claude_keeps_the_conversations() {
    let dir = kept::tempdir().unwrap().keep();
    let auth = || {
        let mut a = Auth::ephemeral();
        a.config_dir = Some(dir.clone());
        a
    };
    let t = Test::with(json!({}), auth()).await;
    chatgpt::set_enabled(&t.st, true).await.unwrap();
    let id = t.talk("[picture A sun] remember me").await;
    t.done(&id).await;
    t.api(
        Method::POST,
        &format!("/sessions/{id}/rename"),
        json!({ "name": "Kept" }),
    )
    .await;
    t.st.chatgpt.save_now();
    t.st.chatgpt.rpc.stop().await;
    let kept: Value =
        serde_json::from_slice(&std::fs::read(dir.join(chatgpt::FILE)).unwrap()).unwrap();
    assert_eq!(kept["conversations"][0]["name"], "Kept");
    assert!(
        !kept
            .to_string()
            .contains("You said: [picture A sun] remember me [")
            && kept["conversations"][0].get("items").is_none(),
        "what was said stays with Codex: {kept}"
    );

    let again = Test::with(json!({}), auth()).await;
    again.st.chatgpt.use_program(t.fake.program());
    mother_claude_lib::server::monitor::refresh_once(&again.st).await;
    let s = again
        .when(&id, "it is there", |s| s["name"] == "Kept")
        .await;
    assert_eq!(s["live"], true);
    assert_eq!(t.fake.starts(), 1, "listing it starts nothing");
    // Its history is read from Codex, the picture with it.
    let kinds: Vec<String> = again
        .events(&id)
        .await
        .iter()
        .map(|e| e["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(kinds, ["prompt", "tool", "result", "image", "text"]);
    assert_eq!(t.fake.starts(), 2);
    again.send(&id, "still there?").await;
    let s = again.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: still there?");
    assert_eq!(again.events(&id).await.len(), 7);
}

/// Another Codex with the same data, as the ChatGPT app's is.
struct App(std::process::Child);

impl App {
    fn holding(fake: &Fake, id: &str) -> Self {
        Self::holding_with(&fake.program(), id)
    }

    #[allow(clippy::disallowed_methods)]
    fn holding_with(program: &Path, id: &str) -> Self {
        use std::io::{BufRead, BufReader, Write};
        let mut child = std::process::Command::new(program)
            .arg("app-server")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        for m in [
            json!({ "id": 1, "method": "initialize",
                "params": { "clientInfo": { "name": "app", "version": "1" } } }),
            json!({ "id": 2, "method": "thread/resume", "params": { "threadId": id } }),
        ] {
            writeln!(stdin, "{m}").unwrap();
        }
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert!(lines.any(|l| {
            let m: Value = serde_json::from_str(&l.unwrap()).unwrap_or_default();
            m["id"] == 2 && m.get("result").is_some()
        }));
        // It goes on holding it while its input stays open.
        child.stdin = Some(stdin);
        Self(child)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn one_the_chatgpt_app_has_open_is_read_and_goes_on_in_a_copy() {
    let t = Test::on(json!({})).await;
    let id = t.talk("shared").await;
    t.done(&id).await;
    // Nobody uses it here for a while: it is let go.
    t.let_go().await;
    let app = App::holding(&t.fake, &id);
    let (code, v) = t.send(&id, "from here").await;
    assert_eq!(
        (code, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("chatgpt_open_elsewhere"))
    );
    assert_eq!(t.events(&id).await.len(), 2, "still read");
    let (code, v) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/continue"),
            json!({ "fork": true, "prompt": "in a copy" }),
        )
        .await;
    assert_eq!((code, &v["forked"]), (StatusCode::CREATED, &json!(true)));
    let copy = v["id"].as_str().unwrap();
    let s = t.done(copy).await;
    assert_eq!(s["name"], "shared (copy)");
    assert_eq!(
        t.lines(copy, &["prompt"]).await,
        ["prompt: shared", "prompt: in a copy"]
    );
    // The app closed it: it goes on here.
    drop(app);
    let (code, _) = t.send(&id, "from here").await;
    assert_eq!(code, StatusCode::OK);
    t.done(&id).await;
}

#[tokio::test]
async fn stopping_one_lets_it_go_and_a_message_takes_it_up_again() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[wait] long").await;
    t.when(&id, "it works", |s| s["status"] == "working").await;
    let writer = t.fake.dir.join("home/writers").join(&id);
    assert!(writer.exists());
    let (code, _) = t
        .api(Method::POST, &format!("/sessions/{id}/stop"), json!({}))
        .await;
    assert_eq!(code, StatusCode::OK);
    let s = t.session(&id).await;
    assert_eq!((&s["status"], &s["live"]), (&json!("ended"), &json!(false)));
    assert!(!writer.exists(), "the ChatGPT app may write in it");
    assert!(!t.st.chatgpt.is_needed());
    t.send(&id, "again").await;
    let s = t.done(&id).await;
    assert_eq!(s["live"], true);
}

#[tokio::test]
async fn a_scheduled_prompt_reaches_it_even_closed() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    let hour = chrono::Utc::now().timestamp_millis() + 3_600_000;
    let (code, v) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/schedules"),
            json!({ "prompt": "the nightly post", "repeat": { "kind": "once", "at": hour } }),
        )
        .await;
    assert_eq!(code, StatusCode::CREATED, "{v}");
    t.api(Method::POST, &format!("/sessions/{id}/stop"), json!({}))
        .await;
    assert_eq!(t.session(&id).await["scheduled"]["count"], 1);
    let run = format!("/sessions/{id}/schedules/{}/run", v["id"].as_str().unwrap());
    let (code, v) = t.api(Method::POST, &run, json!({})).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(v["last"]["outcome"], "sent", "{v}");
    let s = t
        .when(&id, "it answers", |s| {
            s["lastMessage"] == "You said: the nightly post"
        })
        .await;
    assert_eq!(s["live"], true);
}

#[tokio::test]
async fn a_conversation_of_the_app_is_brought_in() {
    let t = Test::on(json!({})).await;
    // One that Mother Claude forgot is one of the app's.
    let cwd = folder();
    let id = t
        .talk_with(json!({ "cwd": cwd, "prompt": "Plan the launch" }))
        .await;
    t.done(&id).await;
    let other = t.talk("Something else").await;
    t.done(&other).await;
    t.let_go().await;
    threads::forget(&t.st, &id).await;
    let (code, _) = t
        .api(Method::GET, &format!("/sessions/{id}"), json!({}))
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    let (_, v) = t
        .api(Method::GET, "/chatgpt/conversations", json!({}))
        .await;
    assert_eq!(v["conversations"].as_array().unwrap().len(), 2);
    let (_, v) = t
        .api(Method::GET, "/chatgpt/conversations?q=launch", json!({}))
        .await;
    let found = &v["conversations"][0];
    assert_eq!(found["name"], "Plan the launch");
    assert_eq!(
        (&found["here"], &found["folderHere"]),
        (&json!(false), &json!(true))
    );

    let bring = format!("/chatgpt/conversations/{id}/bring");
    let (code, v) = t
        .api(Method::POST, &bring, json!({ "access": "read" }))
        .await;
    assert_eq!((code, &v["id"]), (StatusCode::CREATED, &json!(id)));
    let s = t.session(&id).await;
    assert_eq!(
        (&s["name"], &s["access"]),
        (&json!("Plan the launch"), &json!("read"))
    );
    assert_eq!(t.events(&id).await.len(), 2);
    t.send(&id, "go on").await;
    t.done(&id).await;
    // Again: it is here already.
    let (code, _) = t.api(Method::POST, &bring, json!({})).await;
    assert_eq!(code, StatusCode::CREATED);
    let nobody = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";
    let (code, _) = t
        .api(
            Method::POST,
            &format!("/chatgpt/conversations/{nobody}/bring"),
            json!({}),
        )
        .await;
    assert_eq!(code, StatusCode::UNPROCESSABLE_ENTITY);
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

#[tokio::test]
async fn what_is_for_claudes_sessions_only_says_so() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    for (path, body) in [
        ("pause", json!({})),
        ("account", json!({ "account": "default" })),
        ("take-over", json!({})),
        ("thinking", json!({ "enabled": true })),
        ("ultracode", json!({ "enabled": true })),
        ("move", json!({ "to": "6c229c70ddb9ad261a5e15885f45f62a" })),
    ] {
        let (code, v) = t
            .api(Method::POST, &format!("/sessions/{id}/{path}"), body)
            .await;
        assert_eq!(code, StatusCode::CONFLICT, "{path}: {v}");
    }
    // It is as it was.
    assert_eq!(t.session(&id).await["status"], "idle");
    assert!(!Path::new(&t.st.home.projects_dir()).exists());
}
