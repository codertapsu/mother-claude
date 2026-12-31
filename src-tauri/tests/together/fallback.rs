//! ChatGPT's plan is used up (docs/CHATGPT.md "When its plan is used up"):
//! Claude — the fake `claude` — goes on with a conversation of the fake Codex.
//! (A role of a team: `teams.rs`.)

use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::chatgpt::{self, ChatGpt};
use mother_claude_lib::claude::registry::now_ms;
use mother_claude_lib::claude::schedule;
use mother_claude_lib::mcp::sessions::later;
use mother_claude_lib::server::monitor;
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::chatgpt::chatgpt_on;
use crate::codex::Fake;
use crate::two::{machine, sessions_run, Machine};

/// A computer with both, and a project on it.
struct Desk {
    m: Machine,
    codex: Fake,
    project: PathBuf,
}

async fn desk() -> Desk {
    sessions_run();
    let m = machine(&MemoryLookup::new()).await;
    let codex = chatgpt_on(&m, json!({})).await;
    let project = m.folder("shop");
    m.trusts(&project);
    Desk { m, codex, project }
}

impl Desk {
    /// A conversation in `folder` whose first turn is over.
    async fn talks(&self, folder: &Path, text: &str) -> String {
        let start = json!({ "assistant": "chatgpt", "cwd": folder, "prompt": text });
        let (s, v) = self.m.call("POST", "/sessions", Some(start)).await;
        assert!(s.is_success(), "{v}");
        let id = v["id"].as_str().unwrap().to_string();
        self.is(&id, "its first turn is over", |v| v["status"] == "idle")
            .await;
        id
    }

    async fn is(&self, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        self.m.wait(&format!("/sessions/{id}"), what, ok).await
    }

    async fn say(&self, id: &str, text: &str) -> Value {
        let path = format!("/sessions/{id}/message");
        let (s, v) = self
            .m
            .call("POST", &path, Some(json!({ "text": text })))
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        v
    }

    /// The Claude session conversation `id` went on in, once `ok` says so of what
    /// it shows of that.
    async fn went_on(&self, id: &str, what: &str, ok: impl Fn(&Value) -> bool) -> String {
        let s = self
            .is(id, what, |v| v["wentOn"].is_object() && ok(&v["wentOn"]))
            .await;
        s["wentOn"]["session"].as_str().unwrap().to_string()
    }

    /// ChatGPT has room again: a turn of another conversation ran to its end.
    async fn answers_again(&self) {
        let folder = self.m.folder("another");
        self.talks(&folder, "[say Yes.] Are you there?").await;
        assert!(self.m.st.chatgpt.account.used_up().is_none());
    }

    /// What the last `claude` in the project was started with as `session`.
    fn started_with(&self, session: &str) -> String {
        let argv = |l: Value| serde_json::from_value::<Vec<String>>(l["argv"].clone()).ok();
        let all = self.log().into_iter().filter_map(argv);
        let its = |a: &Vec<String>| a.iter().any(|x| x == session);
        let mut all: Vec<Vec<String>> = all.filter(its).collect();
        all.pop().expect("it was started").join(" ")
    }

    /// `method path` with the token a script on this computer has: nobody with a
    /// right to what asks no one.
    async fn script(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let r = reqwest::Client::new()
            .post(format!("{}/api{path}", self.m.url))
            .bearer_auth(&self.m.st.auth.script_token)
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    /// Until the Claude session `id` was told `n` things: those.
    async fn heard(&self, id: &str, n: usize) -> Vec<String> {
        for _ in 0..400 {
            let told = self.told(id);
            if told.len() >= n {
                return told;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("it was told only {:#?}", self.told(id));
    }

    /// The lines of the fake `claude`s in the project.
    fn log(&self) -> Vec<Value> {
        let log = std::fs::read_to_string(self.project.join("fake-claude.log"));
        let lines = log.unwrap_or_default();
        let lines = lines.lines().filter_map(|l| serde_json::from_str(l).ok());
        lines.collect()
    }

    /// What the Claude session `id` was told, in order.
    fn told(&self, id: &str) -> Vec<String> {
        let its = self.log().into_iter().filter(|l| l["session"] == id);
        let text = |v: Value| {
            let content = &v["in"]["message"]["content"];
            let first = content[0]["text"].as_str().or(content.as_str());
            first.map(str::to_string)
        };
        its.filter_map(text).collect()
    }

    /// How full its five hours are, as ChatGPT says it in passing.
    fn plan_at(&self, pct: u64) {
        self.plan_opens(pct, 3600);
    }

    /// … with a window that begins anew in so many seconds.
    fn plan_opens(&self, pct: u64, within: i64) {
        let soon = now_ms() / 1000 + within;
        let window = |pct: u64, mins: u64| json!({ "usedPercent": pct, "windowDurationMins": mins, "resetsAt": soon });
        let limits = json!({ "rateLimits": {
            "limitId": "codex", "primary": window(pct, 300), "secondary": window(4, 10_080),
        } });
        chatgpt::account::told(&self.m.st, "account/rateLimits/updated", &limits);
    }

    /// The Claude session `id` is stopped.
    async fn ends(&self, id: &str) {
        let stop = format!("/sessions/{id}/stop");
        let (s, v) = self.m.call("POST", &stop, None).await;
        assert!(s.is_success(), "{v}");
        while self.m.st.control.controls(id) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        monitor::refresh_once(&self.m.st).await;
    }

    fn turns(&self) -> usize {
        let called = self.codex.called();
        called.iter().filter(|m| *m == "turn/start").count()
    }

    /// Until `text` stands in conversation `id`.
    async fn says(&self, id: &str, text: &str) {
        for _ in 0..200 {
            if self.lines(id).await.contains(text) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("it does not say «{text}»: {}", self.lines(id).await);
    }

    async fn lines(&self, id: &str) -> String {
        let v = self
            .m
            .get(&format!("/sessions/{id}/transcript?limit=100"))
            .await;
        v["events"].to_string()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_goes_on_with_a_conversation_whose_plan_is_used_up() {
    let d = desk().await;
    let first = "[say It is called Kite.] What is its name?";
    let id = d.talks(&d.project, first).await;
    // OpenAI refuses the next turn, at 99 % of its window.
    let r = d.say(&id, "[limit] Write the post.").await;
    assert!(r.get("session").is_none(), "{r}");
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let s = d.m.get(&format!("/sessions/{id}")).await;
    assert!(s["wentOn"]["until"].is_i64() && s["wentOn"]["now"] == true);
    assert!(s.get("lastError").is_none(), "{s:#}");
    let told = d.told(&claudes);
    assert_eq!(told.len(), 1, "{told:#?}");
    for part in [
        "[Mother Claude · goes on from ChatGPT]",
        "ChatGPT: It is called Kite.",
        "You are asked now:\n\n[limit] Write the post.",
    ] {
        assert!(told[0].contains(part), "{part}: {}", told[0]);
    }
    let flags = d.started_with(&claudes);
    for flag in [
        "--model opus",
        "--effort max",
        "--permission-mode bypassPermissions",
    ] {
        assert!(flags.contains(flag), "{flag}: {flags}");
    }
    assert!(d
        .lines(&id)
        .await
        .contains("Claude goes on with this conversation"));
    assert_eq!(d.m.audited("chatgpt.fallback").len(), 1);

    // ── what is said to it meanwhile goes there ──
    let turns = d.turns();
    let r = d.say(&id, "And a title.").await;
    assert_eq!(r["session"], json!(claudes), "{r}");
    assert_eq!(d.heard(&claudes, 2).await[1], "And a title.");
    assert_eq!(d.turns(), turns, "ChatGPT was asked nothing more");

    // ── there is room again: it is ChatGPT's, as before ──
    d.answers_again().await;
    let s = d.m.get(&format!("/sessions/{id}")).await;
    assert_ne!(s["wentOn"]["now"], true, "{s:#}");
    let r = d.say(&id, "[say You are welcome.] Thanks.").await;
    assert!(r.get("session").is_none(), "{r}");
    d.is(&id, "ChatGPT answered", |v| {
        v["lastMessage"] == "You are welcome."
    })
    .await;
}

/// Known to be used up, ChatGPT is not asked first: the message goes with what
/// was said.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_message_to_a_chatgpt_without_room_takes_the_conversation_to_claude() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    let turns = d.turns();
    d.plan_at(100);
    let r = d.say(&id, "Write the post.").await;
    let claudes = r["session"].as_str().expect("Claude has it").to_string();
    assert_eq!(d.turns(), turns);
    let told = d.told(&claudes).remove(0);
    assert!(told.contains("ChatGPT: Kite."), "{told}");
    assert!(
        told.ends_with("You are asked now:\n\nWrite the post."),
        "{told}"
    );
    let s = d.m.get(&format!("/sessions/{id}")).await;
    assert_eq!(s["wentOn"]["session"], json!(claudes));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_waits_where_the_user_wants_that_or_claude_cannot_start() {
    let d = desk().await;
    let refused = |v: &Value| v["lastError"]["kind"] == "usageLimitExceeded";

    // Turned off: ChatGPT's own words, as ever.
    let set = json!({ "on": false, "model": "opus", "permissionMode": "default" });
    let set = json!({ "fallback": set });
    let (s, v) = d.m.call("PUT", "/chatgpt", Some(set)).await;
    assert_eq!((s, &v["fallback"]["on"]), (StatusCode::OK, &json!(false)));
    assert_eq!(d.m.audited("chatgpt.fallback.set").len(), 1);
    let id = d.talks(&d.project, "[limit]").await;
    let s = d.is(&id, "it was refused", refused).await;
    assert!(s.get("wentOn").is_none(), "{s:#}");
    assert!(d.log().is_empty(), "no Claude started");

    // A mode in which nothing would go on is none.
    let plans = json!({ "on": true, "model": "opus", "permissionMode": "plan" });
    let plans = json!({ "fallback": plans });
    let (s, v) = d.m.call("PUT", "/chatgpt", Some(plans)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // In a folder Claude Code does not trust its settings would run: said.
    let on = json!({ "on": true, "model": "opus", "permissionMode": "bypassPermissions" });
    let on = json!({ "fallback": on });
    let (s, _) = d.m.call("PUT", "/chatgpt", Some(on)).await;
    assert_eq!(s, StatusCode::OK);
    d.plan_at(20);
    let strange = d.m.folder("strange");
    let id = d.talks(&strange, "[limit] Write it.").await;
    let s = d.is(&id, "it was refused", refused).await;
    assert!(s.get("wentOn").is_none(), "{s:#}");
    d.says(&id, "Claude could not go on with it").await;
    let path = format!("/sessions/{id}/message");
    let (s, v) =
        d.m.call("POST", &path, Some(json!({ "text": "And?" })))
            .await;
    assert!(s.is_client_error(), "nor does it wait unsaid: {v}");

    // Once it can, what was asked first goes along with what is asked then.
    d.m.trusts(&strange);
    let claudes = d.say(&id, "Go on.").await["session"].clone();
    let log = std::fs::read_to_string(strange.join("fake-claude.log")).unwrap();
    assert!(log.contains(claudes.as_str().unwrap()));
    assert!(
        log.contains("You are asked now:\\n\\n[limit] Write it.\\n\\nGo on."),
        "{log}"
    );
}

/// Longer than what is told of a message that was answered, and with a picture.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_was_asked_reaches_claude_whole_and_once() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    let every = "Every word of it counts. ".repeat(600);
    let brief = format!("[limit] Write the post. {every}The end.");
    let picture = json!({ "mediaType": "image/png", "data": PNG });
    let body = json!({ "text": brief, "images": [picture] });
    let path = format!("/sessions/{id}/message");
    let (s, v) = d.m.call("POST", &path, Some(body)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let told = d.heard(&claudes, 1).await.remove(0);
    assert!(told.ends_with(&format!("You are asked now:\n\n{brief}")));
    assert_eq!(told.matches("[limit]").count(), 1);
    let its = |l: &Value| l["session"] == json!(claudes) && l["in"]["type"] == "user";
    let first = d.log().into_iter().find(its).unwrap();
    let content = &first["in"]["message"]["content"];
    assert_eq!(content[1]["type"], "image", "{}", content[1]);
    // It is told apart from the conversation by its name.
    let named = |v: &Value| {
        let name = v["title"].as_str().or(v["name"].as_str());
        name.is_some_and(|n| n.ends_with("What is its name? (Claude)"))
    };
    d.is(&claudes, "its name", named).await;
    // Kept, so that a restart in between changes nothing.
    let kept = d.m.dir.join("data");
    for _ in 0..100 {
        let again = ChatGpt::load(Some(&kept));
        let on = again.threads.get(&id).and_then(|k| k.went_on);
        if again.account.used_up().is_some() && on.is_some_and(|w| w.session == claudes) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("a restart would forget it");
}

/// 1 × 1 pixel.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// One Claude session has a conversation until ChatGPT answered in it again; then
/// another one goes on, which hears what was said since.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_claude_session_has_it_until_chatgpt_answers_again() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.say(&id, "[limit] Write the post.").await;
    let first = d.went_on(&id, "it went on", |_| true).await;
    // There was room, and it is refused again: who has it goes on with it.
    d.answers_again().await;
    let since = |v: &Value| v["wentOn"]["toldAt"].as_i64().unwrap_or(0);
    let before = since(&d.m.get(&format!("/sessions/{id}")).await);
    let r = d.say(&id, "[limit] And a title.").await;
    assert!(r.get("session").is_none(), "ChatGPT was asked: {r}");
    assert_eq!(d.heard(&first, 2).await[1], "[limit] And a title.");
    let v = d.is(&id, "it says so anew", |v| since(v) > before).await;
    assert!(v.get("lastError").is_none(), "{v:#}");
    // Closed here meanwhile, what is said to it goes there all the same.
    let stop = format!("/sessions/{id}/stop");
    let (s, v) = d.m.call("POST", &stop, None).await;
    assert!(s.is_success(), "{v}");
    let again = format!("/sessions/{id}/continue");
    let body = json!({ "prompt": "And a picture idea." });
    let (s, v) = d.m.call("POST", &again, Some(body)).await;
    assert_eq!((s, &v["id"]), (StatusCode::CREATED, &json!(first)), "{v}");
    assert_eq!(d.heard(&first, 3).await[2], "And a picture idea.");

    // ChatGPT answers in it again: that is over.
    d.answers_again().await;
    let (s, v) =
        d.m.call(
            "POST",
            &again,
            Some(json!({ "prompt": "[say Blue.] Which colour?" })),
        )
        .await;
    assert_eq!((s, &v["id"]), (StatusCode::CREATED, &json!(id)), "{v}");
    let over = |w: &Value| w["over"] == true && w["now"] != true;
    d.went_on(&id, "it is over", over).await;
    d.say(&id, "[limit] The next post.").await;
    let another = |w: &Value| w["session"] != json!(first);
    let second = d.went_on(&id, "it goes on anew", another).await;
    let told = d.heard(&second, 1).await.remove(0);
    assert!(told.contains("ChatGPT: Blue."), "{told}");
    let heard = format!("Another Claude session went on with it the last time, {first}:");
    assert!(told.contains(&heard), "{told}");
    assert_eq!(d.told(&first).len(), 3);
}

/// Whoever may not choose what asks nobody gets a Claude that asks, whoever set
/// the other one up; and no word of theirs reaches one that does not ask.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_may_not_choose_it_gets_a_claude_that_asks() {
    let d = desk().await;
    let start = json!({ "assistant": "chatgpt", "cwd": d.project, "prompt": "[limit] Write it." });
    let (s, v) = d.script("/sessions", start).await;
    assert!(s.is_success(), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let flags = d.started_with(&claudes);
    assert!(flags.contains("--permission-mode acceptEdits"), "{flags}");

    // A session is nobody who may either, once a person let it start one.
    d.answers_again().await;
    let m = std::sync::Arc::new(d.m);
    let session = m.session(&d.project).await;
    let (st, caller) = (m.clone(), session.clone());
    let mut call = tokio::spawn(async move {
        let args = json!({ "assistant": "chatgpt", "prompt": "[limit] Draw it." });
        st.tool(&caller, "session_start", args).await
    });
    let card = m.card_for(&mut call).await;
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    let id = v["session"].as_str().unwrap().to_string();
    let d = Desk {
        m: std::sync::Arc::into_inner(m).expect("nobody calls any more"),
        ..d
    };
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let flags = d.started_with(&claudes);
    assert!(flags.contains("--permission-mode acceptEdits"), "{flags}");

    // The desktop's asks nobody: what a script says to the conversation then is
    // refused, as it is for that session itself.
    d.answers_again().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.plan_at(100);
    let claudes = d.say(&id, "Write the post.").await["session"].clone();
    let claudes = claudes.as_str().unwrap();
    assert!(d.started_with(claudes).contains("bypassPermissions"));
    let path = format!("/sessions/{id}/message");
    let (s, v) = d.script(&path, json!({ "text": "Delete it." })).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "dangerous_blocked", "{v}");
    assert_eq!(d.told(claudes).len(), 1);
}

/// A phone that locks half-way: what it sent is with one Claude session, which the
/// conversation knows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_caller_who_goes_away_leaves_one_claude_that_has_it() {
    let d = desk().await;
    // (A Claude that starts slowly; and the model's own effort is none of ours.)
    let set = json!({ "on": true, "model": "fake-slow-start", "effort": null,
                      "permissionMode": "acceptEdits" });
    let (s, v) =
        d.m.call("PUT", "/chatgpt", Some(json!({ "fallback": set })))
            .await;
    assert_eq!(
        (s, &v["fallback"]["effort"]),
        (StatusCode::OK, &Value::Null)
    );
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.plan_at(100);
    let sent = reqwest::Client::new()
        .post(format!("{}/api/sessions/{id}/message", d.m.url))
        .bearer_auth(d.m.st.auth.token.clone())
        .json(&json!({ "text": "Write the post." }))
        .timeout(Duration::from_millis(1500))
        .send()
        .await;
    assert!(sent.is_err_and(|e| e.is_timeout()), "it was gone by then");
    std::fs::write(d.project.join("fake-slow-start.go"), "").unwrap();
    let claudes = d.went_on(&id, "its Claude is known", |_| true).await;
    let starts = d.log().into_iter().filter(|l| l["argv"].is_array()).count();
    assert_eq!(starts, 1);
    let flags = d.started_with(&claudes);
    assert!(!flags.contains("--effort"), "{flags}");
    assert_eq!(d.say(&id, "And a title.").await["session"], json!(claudes));
}

/// A session that asks ChatGPT hears Claude's answer, to its own question; and it
/// is asked for by the rules of the session that answers.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_asks_chatgpt_hears_what_claude_answers_to_that() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    let m = std::sync::Arc::new(d.m);
    let asker = m.session(&m.folder("asker")).await;
    let calls = |tool: &'static str, args: Value| {
        let (st, caller) = (m.clone(), asker.clone());
        tokio::spawn(async move { st.tool(&caller, tool, args).await })
    };
    let ask = |text: &str| json!({ "session": id, "question": text, "timeout_s": 30 });
    let mut call = calls("session_ask", ask("[limit] What is new?"));
    let card = m.card_for(&mut call).await;
    assert_ne!(
        card["dangerous"], true,
        "ChatGPT works in its folder: {card}"
    );
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    // (What the fake says to whatever goes on from ChatGPT.)
    assert_eq!(
        (&v["answer"], &v["finished"]),
        (&json!("ok"), &json!(true)),
        "{v}"
    );
    let s = m.get(&format!("/sessions/{id}")).await;
    let claudes = s["wentOn"]["session"].as_str().unwrap().to_string();
    let note = v["note"].as_str().unwrap_or_default();
    assert!(
        note.contains(&format!("Claude went on with it, in session {claudes}")),
        "{v}"
    );

    // The next question goes to that one, and so does the wait for the answer.
    let mut call = calls("session_ask", ask("What else is new?"));
    let card = m.card_for(&mut call).await;
    assert!(card["title"].to_string().contains("(Claude)"), "{card}");
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(v["answer"], "You asked: What else is new?", "{v}");
    assert_eq!(v["session"], json!(claudes), "{v}");

    // One the user goes on with asks nobody before it acts: a word to it is
    // dangerous, and goes there once somebody allowed that.
    let d = Desk {
        m: std::sync::Arc::into_inner(m).expect("nobody calls any more"),
        ..d
    };
    d.answers_again().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.plan_at(100);
    let claudes = d.say(&id, "Write the post.").await["session"].clone();
    let m = std::sync::Arc::new(d.m);
    let (st, caller) = (m.clone(), asker.clone());
    let mut call = tokio::spawn(async move {
        let ask = json!({ "session": id, "question": "And now?", "timeout_s": 30 });
        st.tool(&caller, "session_ask", ask).await
    });
    let card = m.card_for(&mut call).await;
    assert_eq!(card["dangerous"], true, "{card}");
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(
        (&v["answer"], &v["session"]),
        (&json!("You asked: And now?"), &claudes),
        "{v}"
    );
}

/// In the folder for conversations about no project Claude goes on without Claude
/// Code's trust, unless there is something Claude Code would run there.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn in_the_folder_for_no_project_only_what_claude_code_would_run_is_in_the_way() {
    let d = desk().await;
    let folder = d.m.dir.join("Mother Claude");
    let (s, v) =
        d.m.call("PUT", "/chatgpt", Some(json!({ "folder": folder })))
            .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let start = json!({ "assistant": "chatgpt", "prompt": "[limit] Write it." });
    let begin = || async {
        let (s, v) = d.m.call("POST", "/sessions", Some(start.clone())).await;
        assert!(s.is_success(), "{v}");
        v["id"].as_str().unwrap().to_string()
    };
    let id = begin().await;
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    d.answers_again().await;
    std::fs::create_dir_all(folder.join(".claude")).unwrap();
    d.says(&begin().await, "Claude could not go on with it")
        .await;
    // Nor does the one that was there before go on, though Claude Code trusts a
    // folder it has worked in.
    leaves_words(&d.m, &folder, &claudes);
    d.ends(&claudes).await;
    d.answers_again().await;
    let turns = d.turns();
    d.say(&id, "[limit] And a title.").await;
    d.says(&id, "ChatGPT may have written: Claude does not start there")
        .await;
    assert_eq!(d.turns(), turns + 1);
}

/// An answer ChatGPT asked for in the background comes to the Claude session that
/// goes on for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_chatgpt_waits_for_comes_to_the_claude_that_goes_on() {
    let d = desk().await;
    let other = crate::teams::claudes(&d.m, "library", "acceptEdits").await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    let args = json!({ "session": other, "question": "slow", "wait": false });
    d.say(&id, &format!("[mc session_ask {args}]")).await;
    let card = d.m.card().await;
    d.m.answer(&card, json!({ "decision": "allow" })).await;
    d.is(&id, "it has asked", |v| v["status"] == "idle").await;
    d.plan_at(100);
    let r = d.say(&id, "Write the post.").await;
    let claudes = r["session"].as_str().expect("Claude has it").to_string();
    let told = d.heard(&claudes, 2).await;
    assert!(
        told[1].starts_with("[Answer from the session "),
        "{told:#?}"
    );
    assert!(told[1].ends_with("You asked: slow"), "{told:#?}");
}

/// Claude Code's stand-in writes down no conversation: that of session `id` in
/// `folder`.
fn leaves_words(m: &Machine, folder: &Path, id: &str) {
    let cwd = folder.to_string_lossy().into_owned();
    let path = m.st.home.transcript_path(&cwd, id);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let user = json!({ "type": "user", "sessionId": id, "cwd": cwd, "uuid": "u-1",
        "timestamp": "2026-12-31T09:00:00.000Z",
        "message": { "role": "user", "content": "hello" } });
    std::fs::write(path, format!("{user}\n")).unwrap();
}

/// What somebody asked who may not write to a Claude that asks nobody waits, and
/// holds nobody else up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn who_may_not_write_to_claude_holds_nobody_up() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.say(&id, "[limit] Write the post.").await;
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    d.answers_again().await;
    // (To ChatGPT, which asks before it does something, they may write.)
    let path = format!("/sessions/{id}/message");
    let (s, v) = d
        .script(&path, json!({ "text": "[limit] Delete it." }))
        .await;
    assert!(s.is_success(), "{v}");
    d.says(&id, "whoever wrote this may not write to one").await;
    assert_eq!(d.say(&id, "And a title.").await["session"], json!(claudes));
    let told = d.heard(&claudes, 2).await;
    assert_eq!((told.len(), told[1].as_str()), (2, "And a title."));
}

/// ChatGPT had begun when it was refused: the Claude session that had the
/// conversation before knows nothing of that, so another one goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_chatgpt_did_in_between_is_told_whoever_goes_on() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.say(&id, "[limit] Write the post.").await;
    let first = d.went_on(&id, "it went on", |_| true).await;
    d.answers_again().await;
    d.say(&id, "[search kites] [limit] The next post.").await;
    let another = |w: &Value| w["session"] != json!(first);
    let second = d.went_on(&id, "it goes on anew", another).await;
    let told = d.heard(&second, 1).await.remove(0);
    assert!(told.contains("(ChatGPT did: "), "{told}");
    assert_eq!(d.told(&first).len(), 1);

    // A copy is a conversation of its own, whoever has the one it was made of.
    let path = format!("/sessions/{id}/continue");
    let (s, v) = d.m.call("POST", &path, Some(json!({ "fork": true }))).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let copy = v["id"].as_str().unwrap().to_string();
    let s = d.m.get(&format!("/sessions/{copy}")).await;
    assert!(s.get("wentOn").is_none(), "{s:#}");
    let its = d.say(&copy, "And for the copy?").await["session"].clone();
    assert!(its.is_string() && its != json!(second) && its != json!(first));
}

/// What is sent to the conversation at a time is judged by the Claude session that
/// gets it; and a pause of that one ends by what a person says.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scheduled_prompt_waits_while_claudes_session_is_paused() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.plan_at(100);
    let claudes = d.say(&id, "Write the post.").await["session"].clone();
    let claudes = claudes.as_str().unwrap().to_string();
    d.is(&claudes, "it is done", |v| v["status"] == "idle")
        .await;
    let pause = format!("/sessions/{claudes}/pause");
    let (s, v) = d.m.call("POST", &pause, Some(json!({}))).await;
    assert!(s.is_success(), "{v}");
    let at = now_ms() + 60_000;
    let prompt = json!({ "prompt": "What is new?", "repeat": { "kind": "once", "at": at } });
    let path = format!("/sessions/{id}/schedules");
    let (s, v) = d.m.call("POST", &path, Some(prompt)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(schedule::tick(&d.m.st, at + 1_000).await, 0);
    let v = d.m.get(&path).await;
    assert_eq!(v["schedules"][0]["waiting"]["why"], "held", "{v:#}");

    // Nor does what OpenAI refuses then go into it unasked.
    d.answers_again().await;
    d.say(&id, "[limit] And a title.").await;
    d.says(&id, "is paused: resume it first").await;
    assert_eq!(d.told(&claudes).len(), 1);
    let resume = format!("/sessions/{claudes}/resume");
    let (s, v) = d.m.call("POST", &resume, None).await;
    assert!(s.is_success(), "{v}");
    assert_eq!(schedule::tick(&d.m.st, at + 2_000).await, 1);
    let heard = |told: &[String]| told.iter().any(|t| t.ends_with("What is new?"));
    for _ in 0..200 {
        if heard(&d.told(&claudes)) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("it was not told: {:#?}", d.told(&claudes));
}

/// A conversation that only reads goes on with a Claude that asks before it
/// changes something; and while ChatGPT's own turn runs, that takes what is said.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_may_do_what_chatgpt_might() {
    let d = desk().await;
    let start = json!({ "assistant": "chatgpt", "cwd": d.project, "access": "read",
                        "prompt": "[limit] Look at it." });
    let (s, v) = d.m.call("POST", "/sessions", Some(start)).await;
    assert!(s.is_success(), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let flags = d.started_with(&claudes);
    assert!(flags.contains("--permission-mode default"), "{flags}");

    d.answers_again().await;
    d.say(&id, "[wait] [say Seen.] And that?").await;
    d.is(&id, "it works", |v| v["status"] == "working").await;
    d.plan_at(100);
    let s = d.m.get(&format!("/sessions/{id}")).await;
    assert_ne!(s["wentOn"]["now"], true, "{s:#}");
    let r = d.say(&id, "[say Seen.] Go on.").await;
    assert!(r.get("session").is_none(), "{r}");
    d.is(&id, "ChatGPT answered", |v| v["lastMessage"] == "Seen.")
        .await;
}

/// A session that starts ChatGPT and waits hears Claude's answer, as one that asks
/// does; also where the Claude that had the conversation is gone, and from a
/// question that was open as Mother Claude ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whoever_waits_for_chatgpt_hears_claude() {
    let d = desk().await;
    let project = d.project.clone();
    let m = std::sync::Arc::new(d.m);
    let asker = m.session(&project).await;
    let calls = |tool: &'static str, args: Value| {
        let (st, caller) = (m.clone(), asker.clone());
        tokio::spawn(async move { st.tool(&caller, tool, args).await })
    };
    let start = json!({ "assistant": "chatgpt", "prompt": "[limit] Hello?", "wait": true });
    let mut call = calls("session_start", start);
    let card = m.card_for(&mut call).await;
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(
        (&v["finished"], &v["answer"]),
        (&json!(true), &json!("ok")),
        "{v}"
    );
    let note = v["note"].as_str().unwrap_or_default();
    assert!(note.contains("Claude went on with it, in session"), "{v}");
    let id = v["session"].as_str().unwrap().to_string();

    // Deleted meanwhile, another one goes on.
    let gone = m.get(&format!("/sessions/{id}")).await["wentOn"]["session"].clone();
    let d = Desk {
        m: std::sync::Arc::into_inner(m).expect("nobody calls any more"),
        ..d
    };
    d.ends(gone.as_str().unwrap()).await;
    let m = std::sync::Arc::new(d.m);
    let (st, caller, of) = (m.clone(), asker.clone(), id.clone());
    let mut call = tokio::spawn(async move {
        let ask = json!({ "session": of, "question": "And now?", "timeout_s": 30 });
        st.tool(&caller, "session_ask", ask).await
    });
    let card = m.card_for(&mut call).await;
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(v["finished"], true, "{v}");
    let now = m.get(&format!("/sessions/{id}")).await["wentOn"]["session"].clone();
    assert!(now.is_string() && now != gone, "{now} {gone}");
    let note = v["note"].as_str().unwrap_or_default();
    assert!(note.contains("Claude went on with it, in session"), "{v}");

    // Claude had a question as Mother Claude ended: its answer is looked for there.
    let claudes = now.as_str().unwrap();
    let cwd = project.to_string_lossy().into_owned();
    let line = |role: &str, uuid: &str, text: &str| {
        let content = json!([{ "type": "text", "text": text }]);
        let message = json!({ "role": role, "content": content, "stop_reason": "end_turn" });
        json!({ "type": role, "sessionId": claudes, "cwd": cwd, "uuid": uuid,
                "timestamp": "2026-12-31T09:00:00.000Z", "message": message })
    };
    let asked = line("user", "u-1", "[Question ask_0123456789ab] Which colour?");
    let said = line("assistant", "a-1", "Blue.");
    let path = m.st.home.transcript_path(&cwd, claudes);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, format!("{asked}\n{said}\n")).unwrap();
    monitor::refresh_once(&m.st).await;
    let waits = crate::teams::claudes(&m, "library", "acceptEdits").await;
    let open: later::Open = serde_json::from_value(json!({
        "id": "ask_0123456789ab", "asker": waits, "askedAt": now_ms() - 60_000,
        "name": "Kite", "assistant": "chatgpt", "session": id, "claudes": claudes,
        "shows": true, "ours": true, "question": "Which colour?",
    }))
    .unwrap();
    m.st.mcp.asks().add(open.clone());
    later::resume(&m.st, vec![open]);
    let answer = |v: &Value| v["events"].to_string().contains("Blue.");
    let log = m.dir.join("library/fake-claude.log");
    for _ in 0..600 {
        let told = std::fs::read_to_string(&log).unwrap_or_default();
        if told.contains("Blue.") {
            assert!(told.contains("Claude went on with it"), "{told}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let _ = answer;
    panic!("nobody heard the answer: {:#?}", m.st.mcp.asks().all());
}

/// In the ChatGPT app its user went on with it meanwhile: the Claude session from
/// the time before knows nothing of that.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_the_chatgpt_app_did_meanwhile_is_told_too() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.plan_opens(100, 2);
    let first = d.say(&id, "Write the post.").await["session"].clone();
    let stop = format!("/sessions/{id}/stop");
    let (s, v) = d.m.call("POST", &stop, None).await;
    assert!(s.is_success(), "{v}");
    while d.m.st.chatgpt.account.used_up().is_some() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let file = d.codex.dir.join(format!("home/threads/{id}.json"));
    let mut kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let at = now_ms();
    let said = json!({ "type": "agentMessage", "id": "app-1", "text": "Done in the app.",
                       "phase": "final_answer", "startedAtMs": at, "completedAtMs": at });
    let its = json!({ "turnId": "app", "item": said, "startedAtMs": at, "completedAtMs": at });
    kept["items"].as_array_mut().unwrap().push(its);
    std::fs::write(&file, kept.to_string()).unwrap();
    d.plan_at(100);
    let second = d.say(&id, "And a title.").await["session"].clone();
    assert!(second.is_string() && second != first, "{second} {first}");
    let told = d.heard(second.as_str().unwrap(), 1).await.remove(0);
    assert!(told.contains("ChatGPT: Done in the app."), "{told}");
}

/// What ChatGPT had answered in the turn it was refused in is not asked again.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_chatgpt_answered_is_not_asked_again() {
    let d = desk().await;
    let start = json!({ "assistant": "chatgpt", "cwd": d.project,
                        "prompt": "[wait] [say Blue.] Which colour?" });
    let (s, v) = d.m.call("POST", "/sessions", Some(start)).await;
    assert!(s.is_success(), "{v}");
    let id = v["id"].as_str().unwrap().to_string();
    d.is(&id, "it works", |v| v["status"] == "working").await;
    d.say(&id, "[limit] And the title?").await;
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    let told = d.heard(&claudes, 1).await.remove(0);
    assert!(told.contains("ChatGPT: Blue."), "{told}");
    let asked = "You are asked now:\n\n[limit] And the title?";
    assert!(told.ends_with(asked), "{told}");
}

/// A session that is open in another app, which takes no message (its process is
/// any that lives).
struct Open {
    process: std::process::Child,
    pidfile: PathBuf,
}

impl Open {
    async fn of(d: &Desk, id: &str) -> Self {
        #[allow(clippy::disallowed_methods)]
        let process = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let its = json!({ "pid": process.id(), "sessionId": id, "cwd": d.project,
                          "status": "idle", "kind": "interactive", "entrypoint": "cli" });
        let pidfile = d.m.st.home.base().join("sessions");
        let pidfile = pidfile.join(format!("{}.json", process.id()));
        std::fs::write(&pidfile, its.to_string()).unwrap();
        monitor::refresh_once(&d.m.st).await;
        d.is(id, "it is open there", |v| v["live"] == true).await;
        Self { process, pidfile }
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_file(&self.pidfile);
    }
}

/// The Claude session that has it is open in another app, which takes no message:
/// another one goes on, whoever writes. One that has ended goes on itself, with
/// pictures too; and one that ends as it does has not got what was said.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claude_nobody_can_write_to_leaves_it_to_another() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.say(&id, "[limit] Write the post.").await;
    let first = d.went_on(&id, "it went on", |_| true).await;
    // (Without this folder a session that ended lately counts as one that runs.)
    std::fs::create_dir_all(d.m.st.home.base().join("sessions")).unwrap();
    leaves_words(&d.m, &d.project, &first);
    d.ends(&first).await;
    let open = Open::of(&d, &first).await;
    let path = format!("/sessions/{id}/message");
    let picture = json!([{ "mediaType": "image/png", "data": PNG }]);
    let body = json!({ "text": "Use this logo.", "images": picture });
    let (s, v) = d.m.call("POST", &path, Some(body.clone())).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let second = v["session"]
        .as_str()
        .expect("another one has it")
        .to_string();
    assert_ne!(second, first);
    assert!(d.heard(&second, 1).await[0].ends_with("Use this logo."));
    drop(open);

    // It has ended: it goes on with a picture as with words.
    leaves_words(&d.m, &d.project, &second);
    d.ends(&second).await;
    d.is(&second, "it has ended", |v| v["live"] == false).await;
    let (s, v) = d.m.call("POST", &path, Some(body)).await;
    assert_eq!((s, &v["session"]), (StatusCode::OK, &json!(second)), "{v}");
    let its = |l: &&Value| l["session"] == json!(second) && l["in"]["type"] == "user";
    d.heard(&second, 2).await;
    let last = d.log().iter().rfind(its).unwrap()["in"]["message"]["content"].clone();
    assert_eq!(last[1]["type"], "image", "{last}");
    d.ends(&second).await;
    let argv = |l: &Value| l["argv"].to_string().contains(&second);
    let starts = || d.log().into_iter().filter(argv).count();
    assert_eq!(starts(), 2);
    let body = json!({ "text": "exit-before-init The next post." });
    let (s, v) = d.m.call("POST", &path, Some(body)).await;
    assert!(!s.is_success(), "{v}");
    let why = v["error"]["message"].as_str().unwrap_or_default();
    assert!(why.contains("ended before it took the message"), "{v}");
    assert_eq!(starts(), 3, "it was tried");

    // Another session's message finds its way as a person's does.
    let open = Open::of(&d, &second).await;
    let m = std::sync::Arc::new(d.m);
    let asker = m.session(&m.folder("asker")).await;
    let (st, of) = (m.clone(), id.clone());
    let mut call = tokio::spawn(async move {
        let says = json!({ "session": of, "message": "The shop is open." });
        st.tool(&asker, "session_send", says).await
    });
    let card = m.card_for(&mut call).await;
    m.answer(&card, json!({ "decision": "allow" })).await;
    let v = call.await.unwrap().unwrap();
    drop(open);
    let third = v["session"].as_str().unwrap();
    assert!(third != id && third != second, "{v}");
    let now = m.get(&format!("/sessions/{id}")).await["wentOn"]["session"].clone();
    assert_eq!(now, json!(third));
}

/// Mother Claude was restarted while the Claude session was in a turn, which goes on
/// in its old process: nobody else goes on beside it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_claude_that_still_works_from_before_a_restart_is_waited_for() {
    let d = desk().await;
    let id = d.talks(&d.project, "[say Kite.] What is its name?").await;
    d.say(&id, "[limit] Write the post.").await;
    let claudes = d.went_on(&id, "it went on", |_| true).await;
    std::fs::create_dir_all(d.m.st.home.base().join("sessions")).unwrap();
    leaves_words(&d.m, &d.project, &claudes);
    d.ends(&claudes).await;
    let left = crate::teams::LeftOver::of(&d.m, &d.project, &claudes).await;
    let path = format!("/sessions/{id}/message");
    let body = json!({ "text": "And a title." });
    let (s, v) = d.m.call("POST", &path, Some(body)).await;
    assert_eq!(
        (s, &v["error"]["code"]),
        (StatusCode::CONFLICT, &json!("session_left_over")),
        "{v}"
    );
    drop(left);
    monitor::refresh_once(&d.m.st).await;
    d.is(&claudes, "it is over", |v| v["live"] == false).await;
    assert_eq!(d.say(&id, "And a title.").await["session"], json!(claudes));
}
