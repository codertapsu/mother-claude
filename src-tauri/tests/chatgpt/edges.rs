//! ChatGPT conversations when things come at the wrong moment: somebody
//! without the right writes while nobody is asked, a turn does not take its
//! message, agents ask, whoever waited goes away, or one Codex ends while
//! another runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mother_claude_lib::chatgpt::draw::{self, Ask};
use mother_claude_lib::chatgpt::{account, threads};
use mother_claude_lib::server::ws::ServerEvent;
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use super::together::CLAUDE;
use super::{folder, Test};

impl Test {
    /// Posts as a caller without the dangerous right (a local script).
    async fn as_script(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let r = self
            .http
            .post(format!("{}/api{path}", self.base))
            .bearer_auth(&self.st.auth.script_token)
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }

    /// Asks as somebody who does not wait for the answer.
    async fn and_goes_away(&self, method: Method, path: &str, body: Value, after: u64) {
        let r = self
            .http
            .request(method, format!("{}/api{path}", self.base))
            .bearer_auth(&self.st.auth.token)
            .json(&body)
            .timeout(Duration::from_millis(after))
            .send()
            .await;
        assert!(r.is_err_and(|e| e.is_timeout()), "{path} was not slow");
    }

    async fn set_access(&self, id: &str, access: &str) {
        let body = json!({ "access": access });
        let (code, v) = self
            .api(Method::POST, &format!("/sessions/{id}/access"), body)
            .await;
        assert_eq!(code, StatusCode::OK, "{v}");
    }

    async fn works(&self, id: &str) {
        self.when(id, "it works", |s| s["status"] == "working")
            .await;
    }

    async fn until(&self, what: &str, ok: impl Fn() -> bool) {
        for _ in 0..300 {
            if ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{what}: {:#?}", self.fake.called());
    }

    /// What Mother Claude answered to Codex's questions.
    fn answers(&self) -> Vec<Value> {
        let said = self.fake.log("in").into_iter();
        said.filter(|m| m["method"].is_null())
            .map(|m| m.get("result").cloned().unwrap_or(m["error"].clone()))
            .collect()
    }

    fn go_on(&self) -> PathBuf {
        let file = self.fake.dir.join("go-on");
        std::fs::write(&file, "").unwrap();
        file
    }
}

/// Whether every screen was told `what` since `bus` was listened to.
fn noticed(bus: &mut broadcast::Receiver<Arc<ServerEvent>>, what: &str) -> bool {
    std::iter::from_fn(|| bus.try_recv().ok())
        .map(|e| serde_json::to_value(&*e).unwrap())
        .any(|e| e["t"] == "notice" && e.to_string().contains(what))
}

#[tokio::test]
async fn a_turn_keeps_the_access_it_began_with() {
    let t = Test::on(json!({})).await;
    let id = t
        .talk_with(json!({ "access": "full", "prompt": "[wait] go" }))
        .await;
    t.works(&id).await;
    t.set_access(&id, "folder").await;
    // Chosen for the next one: this one still asks nobody, so nobody
    // without the right may write into it.
    let s = t.session(&id).await;
    assert_eq!(s["access"], "folder");
    assert_eq!(s["permissionMode"], "bypassPermissions");
    let message = format!("/sessions/{id}/message");
    let (code, v) = t.as_script(&message, json!({ "text": "x" })).await;
    assert_eq!(code, StatusCode::FORBIDDEN, "{v}");
    // Looked at when it goes in, not only when it comes.
    let e = threads::send(&t.st, false, &id, "x", &[])
        .await
        .unwrap_err();
    assert_eq!(e.code, "dangerous_blocked");
    assert_eq!(t.calls("turn/steer"), 0);

    // Codex knows at once, for a turn it begins by itself.
    t.until("Codex is told", || t.calls("thread/settings/update") == 1)
        .await;
    let told = t.last_call("thread/settings/update");
    assert_eq!(told["sandboxPolicy"]["type"], "workspaceWrite");
    assert_eq!(told["approvalPolicy"], "on-request");

    let (code, _) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/interrupt"),
            json!({}),
        )
        .await;
    assert_eq!(code, StatusCode::OK);
    let s = t.done(&id).await;
    assert_eq!(s["permissionMode"], Value::Null);
    let (code, v) = t.as_script(&message, json!({ "text": "hello" })).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let s = t.done(&id).await;
    assert_eq!(s["lastMessage"], "You said: hello");
}

#[tokio::test]
async fn what_waits_without_the_right_goes_when_nobody_is_asked_any_more() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[busy] first").await;
    t.works(&id).await;
    let message = format!("/sessions/{id}/message");
    let (code, _) = t
        .as_script(&message, json!({ "text": "from a script" }))
        .await;
    assert_eq!(code, StatusCode::OK);
    t.send(&id, "from the desktop").await;
    let waits = |n: usize| {
        move |s: &Value| {
            let queue = s["queuedMessages"].as_array().unwrap();
            queue.len() == n && queue.iter().all(|q| q["cancellable"] == true)
        }
    };
    t.when(&id, "both wait", waits(2)).await;
    let mut bus = t.st.bus.subscribe();
    t.set_access(&id, "full").await;
    let s = t.when(&id, "one is left", waits(1)).await;
    assert_eq!(s["queuedMessages"][0]["text"], "from the desktop");
    assert!(noticed(&mut bus, "were withdrawn"), "the desktop is told");
    t.go_on();
    t.done(&id).await;
    let said = t.lines(&id, &["prompt"]).await;
    assert_eq!(said, ["prompt: [busy] first", "prompt: from the desktop"]);
}

#[tokio::test]
async fn a_question_taken_back_gets_no_answer() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[busy] first").await;
    t.works(&id).await;
    let ask = json!({ "session": id, "question": "Which name?", "timeout_s": 20 });
    let call = t.claude_calls("session_ask", ask);
    let card = t.asked(CLAUDE).await;
    let yes = json!({ "decision": "allow" });
    t.respond(CLAUDE, &card, yes).await;
    let waits = |s: &Value| s["queuedMessages"][0]["cancellable"] == true;
    let s = t.when(&id, "the question waits", waits).await;
    let message = s["queuedMessages"][0]["id"].as_str().unwrap();
    let path = format!("/sessions/{id}/queue/{message}");
    let (code, v) = t.api(Method::DELETE, &path, json!({})).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    // Told at once, and never what that turn says in the end.
    let v = call.await.unwrap()["structuredContent"].clone();
    assert_eq!(
        (&v["finished"], &v["answer"]),
        (&json!(false), &json!(null))
    );
    let note = v["note"].as_str().unwrap();
    assert!(note.contains("taken back before it was read"), "{v}");
    t.go_on();
    t.done(&id).await;
}

#[tokio::test]
async fn a_message_no_turn_takes_waits_for_the_person() {
    let t = Test::on(json!({})).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    t.send(&id, "[deaf] psst").await;
    let waits = |s: &Value| s["status"] == "idle" && s["queuedMessages"][0]["cancellable"] == true;
    let s = t
        .when(&id, "it waits", |s| waits(s) && t.calls("turn/start") == 3)
        .await;
    let message = s["queuedMessages"][0]["id"].as_str().unwrap().to_string();
    // Twice, and not for ever; and it says so.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t.calls("turn/start"), 3);
    let said = t.lines(&id, &["notice"]).await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("did not take this message") && said[0].contains("[deaf] psst"));

    // Others go past it, and what a person asks for is tried anew.
    t.send(&id, "next").await;
    t.when(&id, "the next is answered", |s| {
        s["lastMessage"] == "You said: next" && waits(s)
    })
    .await;
    assert_eq!(t.calls("turn/start"), 4);
    let queue = format!("/sessions/{id}/queue/{message}");
    let (code, _) = t
        .api(Method::POST, &format!("{queue}/send-now"), json!({}))
        .await;
    assert_eq!(code, StatusCode::OK);
    t.when(&id, "tried twice more", |s| {
        waits(s) && t.calls("turn/start") == 6
    })
    .await;
    // It keeps nothing open.
    threads::sweep(&t.st, Duration::ZERO).await;
    assert!(!t.st.chatgpt.threads.any_open());
    let (code, _) = t.api(Method::DELETE, &queue, json!({})).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(t.session(&id).await["queued"], 0);
}

#[tokio::test]
async fn a_message_sent_now_is_not_lost_when_the_page_closes() {
    let t = Test::on(json!({ "slow": { "thread/resume": 0.4 } })).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    // One that waits for a person, in a conversation Codex let go of.
    t.send(&id, "[deaf] psst").await;
    let waits = |s: &Value| s["status"] == "idle" && s["queuedMessages"][0]["cancellable"] == true;
    let s = t
        .when(&id, "it waits", |s| waits(s) && t.calls("turn/start") == 3)
        .await;
    let message = s["queuedMessages"][0]["id"].as_str().unwrap();
    threads::sweep(&t.st, Duration::ZERO).await;
    let now = format!("/sessions/{id}/queue/{message}/send-now");
    t.and_goes_away(Method::POST, &now, json!({}), 100).await;
    t.when(&id, "it was sent all the same, and waits again", |s| {
        waits(s) && t.calls("turn/start") == 5
    })
    .await;
}

#[tokio::test]
async fn a_turn_given_up_on_counts_once() {
    let refuse = json!({ "turn/interrupt": "no active turn to interrupt" });
    let t = Test::on(json!({ "refuse": refuse })).await;
    let id = t.talk("[busy] first").await;
    t.works(&id).await;
    // Codex says that no turn runs, and nothing of this one's end.
    threads::interrupt(&t.st, &id).await.unwrap();
    assert_eq!(t.session(&id).await["status"], "idle");
    assert_eq!(t.st.mcp.turns().count(&id), 1);
    t.go_on();
    t.until("it says so later", || {
        let told = t.fake.log("out").into_iter();
        told.filter(|m| m["method"] == "turn/completed").count() == 1
    })
    .await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(t.st.mcp.turns().count(&id), 1);
}

#[tokio::test]
async fn a_note_with_a_no_has_the_right_of_who_wrote_it() {
    let t = Test::on(json!({})).await;
    let over = |s: &Value| s["lastMessage"].as_str().is_some_and(|m| m == "over");
    let ask = async || {
        let id = t.talk("[later make release] [say over]").await;
        t.when(&id, "its own turn is over", over).await;
        let card = t.card(&id).await;
        (id, card)
    };
    // Nobody is asked any more, and somebody without the right writes a note.
    let (id, card) = ask().await;
    t.set_access(&id, "full").await;
    let mut bus = t.st.bus.subscribe();
    let no = json!({ "requestId": card["id"], "decision": "deny", "message": "run it in /tmp" });
    let respond = format!("/sessions/{id}/respond");
    let (code, v) = t.as_script(&respond, no.clone()).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    t.until("the agent has its no", || {
        t.answers().contains(&json!({ "decision": "decline" }))
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(t.calls("turn/start"), 1, "it starts nothing");
    let lost = "the rest of the answer did not reach it";
    assert!(noticed(&mut bus, lost), "and nothing is lost unsaid");
    // The person's own says what it is about.
    let (id, mut card) = ask().await;
    card["message"] = json!("run it in /tmp");
    let answer = json!({ "decision": "deny", "message": "run it in /tmp" });
    t.respond(&id, &card, answer).await;
    t.when(&id, "it hears of it", |s| {
        let said = s["lastPrompt"].as_str().unwrap_or("");
        said.starts_with("About what an agent of yours asked (“make release”)")
    })
    .await;
}

#[tokio::test]
async fn an_agents_question_is_its_conversations() {
    let t = Test::on(json!({})).await;
    // One the call that started it names, and one nobody names.
    for how in ["agent", "stray"] {
        let id = t.talk(&format!("[{how} make release]")).await;
        let card = t.card(&id).await;
        assert_eq!(card["input"]["command"], "make release");
        assert!(card["agentId"].is_string());
        t.respond(&id, &card, json!({ "decision": "allow" })).await;
        t.done(&id).await;
    }
    let yes = json!({ "decision": "accept" });
    assert_eq!(t.answers()[1..], [yes.clone(), yes]);
    let id = t.talk("[agentpatch /tmp/a-post.md]").await;
    let card = t.card(&id).await;
    assert_eq!(card["detail"], "/tmp/a-post.md", "it names the file");
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    t.done(&id).await;
}

#[tokio::test]
async fn an_agent_asks_on_after_its_conversations_turn() {
    let t = Test::on(json!({})).await;
    let over = |s: &Value| s["lastMessage"].as_str().is_some_and(|m| m == "over");
    let id = t.talk("[later make release] [say over]").await;
    t.when(&id, "its own turn is over", over).await;
    let card = t.card(&id).await;
    t.respond(&id, &card, json!({ "decision": "allow" })).await;
    t.until("the agent has its answer", || {
        t.answers().contains(&json!({ "decision": "accept" }))
    })
    .await;
    // One whose own turn ends waits for no answer any more.
    let id = t.talk("[leave make clean] [say over]").await;
    t.when(&id, "its own turn is over", over).await;
    let card = t.card(&id).await;
    t.go_on();
    t.done(&id).await;
    let (code, _) = t
        .api(
            Method::POST,
            &format!("/sessions/{id}/respond"),
            json!({ "requestId": card["id"], "decision": "allow" }),
        )
        .await;
    assert_ne!(code, StatusCode::OK);
}

#[tokio::test]
async fn stopping_a_conversation_stops_its_agents() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[later make release] [say over]").await;
    t.card(&id).await;
    let (code, _) = t
        .api(Method::POST, &format!("/sessions/{id}/stop"), json!({}))
        .await;
    assert_eq!(code, StatusCode::OK);
    let s = t.session(&id).await;
    assert_eq!((&s["status"], &s["live"]), (&json!("ended"), &json!(false)));
    assert_eq!(s["pendingDetail"], json!([]));
    assert_eq!(t.calls("thread/unsubscribe"), 2, "the agent's thread too");
    assert_eq!(t.last_call("turn/interrupt")["turnId"], "");
}

#[tokio::test]
async fn a_card_names_where_a_command_runs_and_where_a_file_goes() {
    let t = Test::on(json!({})).await;
    let other = folder();
    let id = t.talk(&format!("[runin {} make]", other.display())).await;
    let card = t.card(&id).await;
    assert_eq!(card["input"]["cwd"], other.to_str().unwrap());
    let detail = card["detail"].as_str().unwrap();
    assert_eq!(detail, format!("make\nIn {}", other.display()));
    // *Allow for this project* is that folder's, not the conversation's.
    assert_eq!(card["grant"]["project"], other.to_str().unwrap());
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    t.done(&id).await;

    let cwd = t.session(&id).await["cwd"].as_str().unwrap().to_string();
    let hook = format!("{cwd}/.git/hooks/pre-commit");
    t.send(&id, &format!("[askmove {cwd}/notes.txt,{hook}]"))
        .await;
    let card = t.card(&id).await;
    assert_eq!(card["dangerous"], true, "{card}");
    assert_eq!(card["input"]["changes"][0]["to"], hook);
    t.respond(&id, &card, json!({ "decision": "deny" })).await;
    t.done(&id).await;
}

#[tokio::test]
async fn who_goes_away_while_it_loads_leaves_nothing_half_read() {
    let slow = json!({ "thread/items/list": 0.4, "account/read": 0.4 });
    let t = Test::on(json!({ "slow": slow })).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    // Its history here is dropped, and read again for a page that closes.
    threads::sweep(&t.st, Duration::ZERO).await;
    let page = format!("/sessions/{id}/transcript");
    t.and_goes_away(Method::GET, &page, json!({}), 100).await;
    let said = t.lines(&id, &["prompt", "text"]).await;
    assert_eq!(said, ["prompt: hello", "text: You said: hello"]);

    let read = |v: &Value| v["state"] == "ready" && v["refreshing"] == false;
    t.status_when("read once", read).await;
    t.and_goes_away(Method::POST, "/chatgpt/refresh", json!({}), 100)
        .await;
    t.status_when("read again", read).await;
}

#[tokio::test]
async fn who_goes_away_while_codex_starts_leaves_one_that_is_looked_after() {
    let t = Test::on(json!({ "slow": { "initialize": 0.4 } })).await;
    t.and_goes_away(Method::GET, "/chatgpt/models", json!({}), 100)
        .await;
    let (code, v) = t.api(Method::GET, "/chatgpt/models", json!({})).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(t.fake.starts(), 1);
    t.st.chatgpt.rpc.stop().await;
    assert!(!t.st.chatgpt.rpc.is_running());
}

#[tokio::test]
async fn who_goes_away_in_the_middle_of_a_message_does_not_cut_the_line() {
    let t = Test::on(json!({})).await;
    let id = t.talk("[nap 0.6] first").await;
    // More than the pipe holds, while Codex reads nothing.
    let long = "x".repeat(400_000);
    let body = json!({ "text": long });
    t.and_goes_away(Method::POST, &format!("/sessions/{id}/message"), body, 200)
        .await;
    let (code, v) = t.send(&id, "after it").await;
    assert_eq!(code, StatusCode::OK, "{v}");
    t.when(&id, "it is answered", |s| {
        s["lastMessage"] == "You said: after it" && s["queued"] == 0
    })
    .await;
    let whole = t.fake.log("in").iter().any(|m| {
        let input = &m["params"]["input"][0]["text"];
        input.as_str().is_some_and(|x| x.len() == long.len())
    });
    assert!(whole, "the long one arrived in one piece");
}

#[tokio::test]
async fn a_stop_waits_for_the_message_on_its_way() {
    let t = Test::on(json!({ "slow": { "turn/start": 0.3 } })).await;
    let id = t.talk("hello").await;
    t.done(&id).await;
    let st = t.st.clone();
    let to = id.clone();
    let sends =
        tokio::spawn(async move { threads::send(&st, true, &to, "[wait] more", &[]).await });
    t.until("it is on its way", || t.calls("turn/start") == 2)
        .await;
    threads::stop(&t.st, &id).await.unwrap();
    sends.await.unwrap().unwrap();
    let s = t.session(&id).await;
    assert_eq!((&s["status"], &s["live"]), (&json!("ended"), &json!(false)));
    assert!(!t.st.chatgpt.threads.any_open(), "let go of");
    assert_eq!(t.calls("turn/interrupt"), 1);
}

#[tokio::test]
async fn a_codex_that_ends_takes_only_its_own_with_it() {
    let t = Test::on(json!({ "login": "wait" })).await;
    let id = t.talk("[wait] go").await;
    t.works(&id).await;
    account::sign_in(&t.st).await.unwrap();
    // An earlier one is only now over.
    let running = t.st.chatgpt.rpc.process().unwrap();
    threads::codex_ended(&t.st, running + 7, Some("late")).await;
    account::ended(&t.st, running + 7, Some("late"));
    assert_eq!(t.session(&id).await["status"], "working");
    assert!(t.st.chatgpt.account.is_signing_in());
    threads::codex_ended(&t.st, running, Some("now")).await;
    account::ended(&t.st, running, Some("now"));
    let s = t.session(&id).await;
    assert_eq!(s["status"], "idle");
    assert!(s["lastError"]["text"].as_str().unwrap().contains("now"));
    assert!(!t.st.chatgpt.account.is_signing_in());
}

#[tokio::test]
async fn a_picture_nobody_waits_for_is_stopped() {
    let t = Test::on(json!({})).await;
    let st = t.st.clone();
    let ask = Ask {
        prompt: "[wait] a circle".into(),
        references: Vec::new(),
    };
    let job = tokio::spawn(async move { draw::draw(&st, ask).await.map(|_| ()) });
    t.until("it is made", || t.calls("turn/start") == 1).await;
    assert!(t.st.chatgpt.is_needed());
    job.abort();
    t.until("Codex is told", || t.calls("thread/unsubscribe") == 1)
        .await;
    assert_eq!(t.calls("turn/interrupt"), 1);
    assert!(!t.st.chatgpt.is_needed(), "Codex may end");
}
