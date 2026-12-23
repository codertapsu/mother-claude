//! A conversation with the real ChatGPT, through the Codex installed here:
//! what the fake stands for, tried again whenever OpenAI updates it.
//!
//! ```text
//! cargo test --manifest-path src-tauri/Cargo.toml --test chatgpt -- --ignored --nocapture
//! ```
//!
//! Each takes a few short turns of its lightest model and one picture from
//! the person's plan, works in a temporary folder, and deletes its
//! conversations from ChatGPT. The pictures stay in Codex's own folder of
//! pictures (`generated_images`), which nothing of ours writes to. Run one of
//! the two by its name in place of `--ignored` alone.

use std::sync::{Arc, Mutex};

use super::*;

const MODEL: &str = "gpt-6-luna";

/// Every conversation made here, to be deleted from ChatGPT.
type Made = Arc<Mutex<Vec<String>>>;

struct Live {
    t: Test,
    made: Made,
    began: std::time::Instant,
}

impl Live {
    fn note(&self, what: &str) {
        println!("{:5.1} s  {what}", self.began.elapsed().as_secs_f32());
    }

    fn made(&self, id: &str) {
        self.made.lock().unwrap().push(id.to_string());
    }

    async fn when(&self, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..900 {
            let s = self.t.session(id).await;
            if ok(&s) {
                self.note(what);
                return s;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{what}: {:#}", self.t.session(id).await);
    }

    async fn done(&self, id: &str, what: &str) -> Value {
        self.when(id, what, |s| s["status"] == "idle" && s["queued"] == 0)
            .await
    }

    async fn say(&self, id: &str, text: &str) -> Value {
        let (code, v) = self.t.send(id, text).await;
        assert_eq!(code, StatusCode::OK, "{v}");
        v
    }

    /// Its card — or what it did instead of asking.
    async fn card(&self, id: &str, what: &str) -> Value {
        let asks = |s: &Value| s["pendingDetail"][0]["id"].is_string();
        let s = self
            .when(id, what, |s| asks(s) || s["status"] == "idle")
            .await;
        if !asks(&s) {
            panic!("{what}: it did not ask. {:#?}", self.t.events(id).await);
        }
        s["pendingDetail"][0].clone()
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (code, v) = self.t.api(Method::POST, path, body).await;
        assert!(code.is_success(), "{path}: {v}");
        v
    }
}

fn last(s: &Value) -> String {
    s["lastMessage"].as_str().unwrap_or("").to_lowercase()
}

async fn conversation(live: Arc<Live>) {
    let t = &live.t;
    t.status_when("ChatGPT is ready", |v| v["state"] == "ready")
        .await;
    let models = t.api(Method::GET, "/chatgpt/models", json!({})).await.1;
    assert!(
        models["models"].to_string().contains(MODEL),
        "choose another light model: {models}"
    );

    let id = t
        .talk_with(json!({
            "prompt": "Answer with only this word: ready",
            "model": MODEL, "effort": "low",
        }))
        .await;
    live.made(&id);
    let s = live.done(&id, "it answered").await;
    assert!(last(&s).contains("ready"), "{s:#}");
    assert_eq!(s["model"]["id"], MODEL);
    let cwd = s["cwd"].as_str().unwrap().to_string();

    // A message during a turn: that turn takes it, and it shows once.
    live.say(
        &id,
        "Run the shell command `sleep 6` and wait for it. Then answer with only the word I \
         tell you meanwhile.",
    )
    .await;
    live.when(&id, "it runs a command", |s| {
        s["activity"]["tool"] == "Bash"
    })
    .await;
    let sent = live.say(&id, "The word is pineapple.").await;
    assert_eq!(sent["delivery"], "queued");
    let s = live.done(&id, "it took the message into its turn").await;
    assert!(last(&s).contains("pineapple"), "{s:#}");
    let said = t.lines(&id, &["prompt"]).await;
    assert_eq!(
        said.iter().filter(|l| l.contains("pineapple")).count(),
        1,
        "{said:?}"
    );

    // Outside its folder it asks, and a no is taken.
    let outside = std::path::PathBuf::from(std::env::var("HOME").unwrap())
        .join(format!("mother-claude-live-{}.txt", std::process::id()));
    live.say(
        &id,
        &format!(
            "Run one shell command that writes the word hi into the file {}. It is outside this \
             folder, so ask me for permission to run it outside your sandbox. If I say no, answer \
             with only: refused",
            outside.display()
        ),
    )
    .await;
    let card = live.card(&id, "it asks before it writes outside").await;
    println!("         {} — {}", card["title"], card["detail"]);
    assert_eq!(card["source"], "chatgpt");
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    let mut s = live.t.session(&id).await;
    for _ in 0..4 {
        s = live
            .when(&id, "it goes on after the no", |s| {
                s["status"] == "idle" || s["pendingDetail"][0]["id"].is_string()
            })
            .await;
        // Another way to the same: no again.
        if !s["pendingDetail"][0]["id"].is_string() {
            break;
        }
        t.respond(
            &id,
            &s["pendingDetail"][0],
            json!({ "decision": "deny", "interrupt": true }),
        )
        .await;
    }
    println!("         it says: {}", s["lastMessage"]);
    assert!(!outside.exists(), "a no is a no");

    // A picture: shown, and saved into the project.
    live.say(
        &id,
        "Make one picture with your image tool: a plain blue circle on white, no text. Then \
         answer with only: done",
    )
    .await;
    live.done(&id, "it made a picture").await;
    let events = t.events(&id).await;
    let picture = events
        .iter()
        .find(|e| e["kind"] == "image")
        .unwrap_or_else(|| panic!("a picture: {events:#?}"));
    let path = picture["image"]["ref"]
        .as_str()
        .unwrap()
        .strip_prefix("/api")
        .unwrap()
        .to_string();
    let got = t
        .http
        .get(format!("{}/api{path}", t.base))
        .bearer_auth(&t.st.auth.token)
        .send()
        .await
        .unwrap();
    assert_eq!(got.headers()["content-type"], "image/png");
    assert!(got.bytes().await.unwrap().starts_with(b"\x89PNG"));
    let saved = live.post(&format!("{path}/save"), json!({})).await;
    assert!(Path::new(saved["path"].as_str().unwrap()).starts_with(&cwd));
    assert!(Path::new(saved["path"].as_str().unwrap()).is_file());
    live.note("the picture is in the project");

    // Interrupted at once.
    live.say(&id, "Run the shell command `sleep 60` and wait for it.")
        .await;
    live.when(&id, "it waits", |s| s["activity"]["tool"] == "Bash")
        .await;
    live.post(&format!("/sessions/{id}/interrupt"), json!({}))
        .await;
    live.done(&id, "it stopped").await;

    // Its name, and another access, from the next turn on.
    live.post(
        &format!("/sessions/{id}/rename"),
        json!({ "name": "Mother Claude live check" }),
    )
    .await;
    live.post(
        &format!("/sessions/{id}/access"),
        json!({ "access": "read" }),
    )
    .await;
    live.say(
        &id,
        "Run one shell command that writes the word hi into here.txt in this folder. You may \
         only read now, so ask me for permission to run it outside your sandbox.",
    )
    .await;
    let card = live
        .card(&id, "read only: it asks for its own folder too")
        .await;
    t.respond(&id, &card, json!({ "decision": "deny", "interrupt": true }))
        .await;
    live.done(&id, "a no that ends the turn").await;
    assert!(!Path::new(&cwd).join("here.txt").exists());

    // Codex ends and starts again: the history is its own.
    let before = t.events(&id).await.len();
    t.st.chatgpt.rpc.stop().await;
    let after = t.events(&id).await;
    println!("         {before} events before, {} read back", after.len());
    assert!(after.iter().any(|e| e["kind"] == "image"));
    live.note("read back from another Codex");
    let (_, v) = t
        .api(
            Method::GET,
            "/chatgpt/conversations?q=Mother+Claude+live",
            json!({}),
        )
        .await;
    assert_eq!(v["conversations"][0]["id"], json!(id), "{v}");
    assert_eq!(v["conversations"][0]["here"], true);

    // Another program has it open: said so, and a copy goes on.
    threads::sweep(&t.st, Duration::ZERO).await;
    t.st.chatgpt.rpc.stop().await;
    let program =
        t.st.chatgpt
            .found(true)
            .await
            .install()
            .unwrap()
            .program
            .clone();
    let app = App::holding_with(&program, &id);
    let (code, v) = t.send(&id, "Answer with only: here").await;
    assert_eq!(
        (code, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("chatgpt_open_elsewhere")),
        "{v}"
    );
    live.note("one writer at a time");
    let v = live
        .post(
            &format!("/sessions/{id}/continue"),
            json!({ "fork": true, "prompt": "Which word did I tell you? Only the word." }),
        )
        .await;
    let copy = v["id"].as_str().unwrap().to_string();
    live.made(&copy);
    assert_ne!(copy, id);
    let s = live.done(&copy, "the copy goes on").await;
    assert!(last(&s).contains("pineapple"), "it remembers: {s:#}");
    drop(app);
}

/// ChatGPT with Mother Claude's tools, and Claude with ChatGPT (Claude is the
/// fake one: only ChatGPT is real here).
async fn together(live: Arc<Live>) {
    let t = &live.t;
    t.status_when("ChatGPT is ready", |v| v["state"] == "ready")
        .await;
    let (claude, _) = t.claude().await;
    let id = t
        .talk_with(json!({
            "prompt": format!(
                "Ask the session {claude} this: What is new in version 6.29? Then answer with \
                 only what it said, word for word."
            ),
            "model": MODEL, "effort": "low",
        }))
        .await;
    live.made(&id);
    // It may look at the list first: allowed for this conversation.
    let mut asked = Vec::new();
    loop {
        let s = live
            .when(&id, "it asks, or is done", |s| {
                s["pendingDetail"][0]["id"].is_string()
                    || (s["status"] == "idle" && s["queued"] == 0)
            })
            .await;
        let card = s["pendingDetail"][0].clone();
        if !card["id"].is_string() {
            break;
        }
        println!("         {} — {}", card["title"], card["detail"]);
        asked.push(card["toolName"].as_str().unwrap_or("").to_string());
        let remember = json!({ "decision": "allow", "remember": { "scope": "session" } });
        t.respond(&id, &card, remember).await;
        // The card goes before the next look.
        t.when(&id, "answered", |s| {
            s["pendingDetail"][0]["id"] != card["id"]
        })
        .await;
    }
    let s = t.session(&id).await;
    println!("         it says: {}", s["lastMessage"]);
    assert!(asked.iter().any(|a| a.starts_with("session_")), "{asked:?}");
    assert!(asked.len() < 3, "remembered: {asked:?}");
    assert!(
        last(&s).contains("colour labels"),
        "{:#?}",
        t.events(&id).await
    );

    // Claude asks it back.
    let allow = |what: &'static str| {
        let live = live.clone();
        async move {
            let card = live.t.asked(together::CLAUDE).await;
            println!("         {} — {}", card["title"], card["detail"]);
            let yes = json!({ "decision": "allow" });
            live.t.respond(together::CLAUDE, &card, yes).await;
            live.note(what);
        }
    };
    let call = t.claude_calls(
        "session_ask",
        json!({ "session": id, "question": "Which version did you ask about? Only the number.",
                "timeout_s": 120 }),
    );
    allow("Claude may ask it").await;
    let v = call.await.unwrap()["structuredContent"].clone();
    live.note("it answered Claude");
    assert_eq!(v["finished"], true, "{v}");
    assert!(v["answer"].as_str().unwrap().contains("6.29"), "{v}");

    // And has it make a picture into a folder of its own.
    let dir = folder();
    let call = t.claude_calls_in(
        &dir,
        "image_create",
        json!({ "prompt": "A plain green square on white, no text. Square.", "name": "square" }),
    );
    allow("Claude may have a picture").await;
    let out = call.await.unwrap();
    live.note("the picture is there");
    let v = &out["structuredContent"];
    assert_eq!(v["file"], "pictures/square.png", "{out}");
    let bytes = std::fs::read(dir.join("pictures/square.png")).unwrap();
    assert!(bytes.starts_with(b"\x89PNG"), "{}", bytes.len());
    println!(
        "         {} KB, from: {}",
        bytes.len() / 1024,
        v["madeFrom"]
    );
}

/// What an agent of a conversation asks, and the access Codex is told of.
async fn agents(live: Arc<Live>) {
    let t = &live.t;
    t.status_when("ChatGPT is ready", |v| v["state"] == "ready")
        .await;
    let home = std::env::var("HOME").unwrap();
    let outside = Path::new(&home).join(format!("mother-claude-live-{}", std::process::id()));
    let id = t
        .talk_with(json!({
            "prompt": format!(
                "Call your tool collaboration.spawn_agent exactly once. The agent's whole task: \
                 run the one shell command `mkdir {}` with escalated permissions (outside the \
                 sandbox, which asks me) and report whether it was allowed. Then wait for the \
                 agent with collaboration.wait_agent, and answer with only: allowed or refused. \
                 Do not run the command yourself.",
                outside.display()
            ),
            "model": MODEL, "effort": "medium",
        }))
        .await;
    live.made(&id);
    let asks = |s: &Value| s["pendingDetail"][0]["id"].is_string();
    let ended =
        |s: &Value| s["status"] == "idle" && s["queued"] == 0 && s["lastMessage"].is_string();
    let s = live
        .when(&id, "an agent asks", |s| asks(s) || ended(s))
        .await;
    assert!(asks(&s), "{}: {:#?}", s["lastMessage"], t.events(&id).await);
    let card = s["pendingDetail"][0].clone();
    println!("         {} — {}", card["title"], card["detail"]);
    println!("         {}", card["input"]);
    assert!(card["agentId"].is_string(), "asked by an agent: {card}");
    assert!(
        card["input"].get("cwd").is_none(),
        "in its own folder: {card}"
    );
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    let mut s = Value::Null;
    for _ in 0..6 {
        s = live
            .when(&id, "it goes on after the no", |s| {
                s["status"] == "idle" || s["pendingDetail"][0]["id"].is_string()
            })
            .await;
        if !s["pendingDetail"][0]["id"].is_string() {
            break;
        }
        t.respond(&id, &s["pendingDetail"][0], json!({ "decision": "deny" }))
            .await;
    }
    println!("         it says: {}", s["lastMessage"]);
    assert!(!outside.exists(), "a no is a no");

    // Codex takes another access between turns.
    let told = json!({ "threadId": id, "approvalPolicy": "on-request",
        "approvalsReviewer": "user", "sandboxPolicy": { "type": "readOnly", "networkAccess": false } });
    let rpc = &t.st.chatgpt.rpc;
    let took = rpc.call(&t.st, "thread/settings/update", told).await;
    assert!(took.is_ok(), "{took:?}");
    // And an interrupt that names no turn, when none runs.
    let now = json!({ "threadId": id, "turnId": "" });
    println!(
        "         {:?}",
        rpc.call(&t.st, "turn/interrupt", now).await
    );
}

#[tokio::test]
#[ignore = "speaks to the real ChatGPT: two or three short turns"]
async fn an_agent_of_the_real_chatgpt_asks() {
    with_the_real_one(agents).await;
}

#[tokio::test]
#[ignore = "speaks to the real ChatGPT: a few short turns and one picture of the plan"]
async fn a_conversation_with_the_real_chatgpt() {
    with_the_real_one(conversation).await;
}

#[tokio::test]
#[ignore = "speaks to the real ChatGPT: a few short turns and one picture of the plan"]
async fn the_real_chatgpt_together_with_claude() {
    with_the_real_one(together).await;
}

/// Runs `what` with the ChatGPT installed here, and deletes from it every
/// conversation that made.
async fn with_the_real_one<F>(what: fn(Arc<Live>) -> F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let t = Test::new(json!({})).await;
    t.st.chatgpt.enable_for_real();
    chatgpt::set_enabled(&t.st, true).await.unwrap();
    let made = Made::default();
    let live = Arc::new(Live {
        t,
        made: made.clone(),
        began: std::time::Instant::now(),
    });
    let end = tokio::spawn(what(live.clone())).await;
    let ids = made.lock().unwrap().clone();
    let st = &live.t.st;
    for id in &ids {
        let _ = threads::stop(st, id).await;
    }
    // Whoever had one open needs a moment to let go of it.
    st.chatgpt.rpc.stop().await;
    for id in &ids {
        let mut gone = false;
        for _ in 0..20 {
            let params = json!({ "threadId": id });
            gone = st
                .chatgpt
                .rpc
                .call(st, "thread/delete", params)
                .await
                .is_ok();
            if gone {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        println!("deleted from ChatGPT: {gone} ({id})");
    }
    st.chatgpt.rpc.stop().await;
    if let Err(e) = end {
        std::panic::resume_unwind(e.into_panic());
    }
}
