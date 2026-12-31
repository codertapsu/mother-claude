//! ChatGPT from the user's other computers (docs/CHATGPT.md "From your other
//! computers"): one computer has it — a fake Codex —, the other uses it.

use std::sync::Arc;

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::machines::protocol::CAPABILITIES;
use mother_claude_lib::{chatgpt, machines};
use reqwest::StatusCode;
use serde_json::{json, Value};

use crate::codex::Fake;
use crate::two::{machine, outside_temp, pair, sessions_run, Called, Machine};

/// `without` has no ChatGPT; `with` has one that is ready.
struct Two {
    without: Arc<Machine>,
    with: Machine,
    codex: Fake,
}

/// ChatGPT on `m`, turned on and read.
pub async fn chatgpt_on(m: &Machine, plays: Value) -> Fake {
    let codex = Fake::new(plays);
    m.st.chatgpt.use_program(codex.program());
    chatgpt::set_enabled(&m.st, true).await.unwrap();
    m.wait("/chatgpt", "its account", |v| v["state"] != "checking")
        .await;
    codex
}

async fn two(plays: Value, grants: &[&str]) -> Two {
    let lookup = MemoryLookup::new();
    let (without, with) = (machine(&lookup).await, machine(&lookup).await);
    let codex = chatgpt_on(&with, plays).await;
    let folder = with.dir.join("Mother Claude");
    let (s, v) = with
        .call("PUT", "/chatgpt", Some(json!({ "folder": folder })))
        .await;
    assert_eq!((s, &v["folder"]), (StatusCode::OK, &json!(folder)), "{v}");
    pair(&without, &with, grants).await;
    // What the other one has is known.
    without
        .wait("/machines/resources", "what the other one has", |v| {
            v["machines"][0]["has"].is_object()
        })
        .await;
    Two {
        without: Arc::new(without),
        with,
        codex,
    }
}

impl Two {
    /// `session` of the computer without ChatGPT calls a tool.
    fn calls(&self, session: &str, tool: &'static str, args: Value) -> Called {
        let (m, session) = (self.without.clone(), session.to_string());
        tokio::spawn(async move { m.tool(&session, tool, args).await })
    }

    /// … asks for a picture.
    fn draws(&self, session: &str, args: Value) -> Called {
        self.calls(session, "image_create", args)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_session_gets_its_picture_from_the_computer_that_has_chatgpt() {
    let t = two(json!({}), &["view", "control"]).await;
    let project = t.without.folder("app");
    std::fs::write(project.join("logo.png"), b"\x89PNG\r\n\x1a\n logo").unwrap();
    let session = t.without.session(&project).await;
    // The tool is there, though this computer has no ChatGPT.
    let tools = t.without.tools(&session).await;
    assert!(tools.contains(&"image_create".to_string()), "{tools:?}");

    let mut call = t.draws(
        &session,
        json!({ "prompt": "[picture A rocket] over the sea", "name": "Launch",
                "references": ["logo.png"] }),
    );
    // Asked here, saying whose ChatGPT it is; nothing went anywhere yet.
    let card = t.without.card_for(&mut call).await;
    let there = t.with.name();
    assert_eq!(
        card["title"],
        format!("Make a picture with ChatGPT on {there}")
    );
    assert_eq!(card["input"]["computer"], json!(there));
    assert_eq!(card["input"]["here"], false);
    assert_eq!(t.codex.starts(), 1, "only its account was read");
    assert!(!t.codex.called().contains(&"thread/start".to_string()));
    t.without
        .answer(
            &card,
            json!({ "decision": "allow", "remember": { "scope": "session" } }),
        )
        .await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(v["file"], "pictures/Launch.png", "{v}");
    assert_eq!(v["madeOn"], json!(there));
    let saved = std::fs::read(project.join("pictures/Launch.png")).unwrap();
    assert!(saved.starts_with(b"\x89PNG"));
    // The reference went with it.
    let sent = t
        .codex
        .log("in")
        .into_iter()
        .rfind(|m| m["method"] == "turn/start")
        .unwrap();
    let shown = sent["params"]["input"][1]["url"].as_str().unwrap();
    assert!(shown.starts_with("data:image/png;base64,"));

    // Written down on both: there by the asking computer's name, the
    // description only as a hash.
    let line = &t.with.audited("chatgpt.picture")[0];
    assert_eq!(line["deviceId"], json!(t.without.id()), "{line}");
    assert_eq!(line["detail"]["made"], true);
    assert!(!line.to_string().contains("rocket"));
    assert_eq!(t.without.audited("image.create").len(), 1);

    // ChatGPT's own reason comes back when it makes none.
    let none = t
        .draws(&session, json!({ "prompt": "[say I can't draw that.]" }))
        .await
        .unwrap()
        .unwrap_err();
    assert!(none.contains("I can't draw that."), "{none}");
    assert_eq!(
        t.with.audited("chatgpt.picture")[1]["detail"]["made"],
        false
    );

    // This computer's own comes first once it has one.
    let own = chatgpt_on(&t.without, json!({})).await;
    let v = t
        .draws(&session, json!({ "prompt": "[picture A kite]" }))
        .await
        .unwrap()
        .unwrap();
    assert!(v.get("madeOn").is_none(), "{v}");
    assert!(own.called().contains(&"thread/start".to_string()));
    // Unless the user names the other computer.
    let v = t
        .draws(
            &session,
            json!({ "prompt": "[picture A kite]", "computer": there }),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v["madeOn"], json!(there), "{v}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_takes_the_permission_to_drive_that_computer_and_a_chatgpt_that_can() {
    let t = two(json!({}), &["view", "control"]).await;
    let project = t.without.folder("app");
    let session = t.without.session(&project).await;
    let refused = |args: Value| {
        let call = t.draws(&session, args);
        async move { call.await.unwrap().unwrap_err() }
    };
    let offered = || async {
        let tools = t.without.tools(&session).await;
        tools.contains(&"image_create".to_string())
    };
    assert!(offered().await);

    // Without the permission: not offered, not from here, and refused there
    // whatever this computer thinks.
    t.with.allows(&t.without, &["view"]).await;
    t.without
        .wait("/machines", "its permission", |v| {
            v["peers"][0]["theirGrants"]["control"]["lan"] == false
        })
        .await;
    assert!(!offered().await);
    let why = refused(json!({ "prompt": "x" })).await;
    assert!(why.contains("(chatgpt_off)"), "{why}");
    let why = refused(json!({ "prompt": "x", "computer": t.with.name() })).await;
    assert!(why.contains("Drive permission"), "{why}");
    let (status, v) = machines::transport::request(
        &t.without.st,
        &t.with.id(),
        "POST",
        "/peer/chatgpt/picture",
        Some(json!({ "prompt": "x" })),
        std::time::Duration::from_secs(10),
    )
    .await
    .unwrap();
    assert_eq!(status, StatusCode::FORBIDDEN.as_u16(), "{v}");
    assert_eq!(v["error"]["code"], "grant_missing");
    t.with.allows(&t.without, &["view", "control"]).await;

    // Turned off there: said, not tried.
    chatgpt::set_enabled(&t.with.st, false).await.unwrap();
    t.without
        .wait("/machines/resources", "it is off there", |v| {
            v["machines"][0]["has"]["chatgpt"]["state"] == "off"
        })
        .await;
    assert!(!offered().await);
    let why = refused(json!({ "prompt": "x", "computer": t.with.name() })).await;
    assert!(why.contains("is not turned on"), "{why}");
    let why = refused(json!({ "prompt": "x" })).await;
    assert!(why.contains("No paired computer"), "{why}");
    chatgpt::set_enabled(&t.with.st, true).await.unwrap();

    // An older Mother Claude there makes none for others.
    let older = CAPABILITIES
        .iter()
        .filter(|c| **c != chatgpt::elsewhere::SHARED)
        .map(|c| c.to_string())
        .collect();
    t.with.st.machines.advertise_capabilities(Some(older));
    t.with.allows(&t.without, &["view", "control"]).await;
    assert!(!offered().await);
    let why = refused(json!({ "prompt": "x", "computer": t.with.name() })).await;
    assert!(why.contains("update it there"), "{why}");
    assert!(!t.codex.called().contains(&"thread/start".to_string()));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_starts_where_chatgpt_is() {
    let t = two(json!({}), &["view", "control"]).await;
    // The same project on both, each where its computer has it.
    let real = outside_temp();
    let (project, there) = (t.without.folder("app"), real.path().join("app"));
    std::fs::create_dir(&there).unwrap();
    let there = dunce::canonicalize(there).unwrap();
    t.with.trusts(&there);
    let session = t.without.session(&project).await;

    let ask = json!({ "assistant": "chatgpt", "prompt": "[say Hello from there.]", "wait": true });
    let mut call = t.calls(&session, "session_start", ask);
    let card = t.without.card_for(&mut call).await;
    let on = t.with.name();
    assert_eq!(
        card["title"],
        format!("Start a ChatGPT conversation in app on {on}")
    );
    assert_eq!(card["input"]["folder"], json!(there));
    t.without
        .answer(
            &card,
            json!({ "decision": "allow", "remember": { "scope": "session" } }),
        )
        .await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(
        (&v["computer"], &v["assistant"]),
        (&json!(on), &json!("chatgpt")),
        "{v}"
    );
    assert_eq!(v["finished"], true, "{v}");
    assert_eq!(v["answer"], "Hello from there.");
    // It is that computer's conversation, in its own folder.
    let id = v["session"].as_str().unwrap();
    let kept = t.with.get(&format!("/sessions/{id}")).await;
    assert_eq!(kept["cwd"], json!(there), "{kept:#}");

    // From a project that computer does not have: in its folder for those.
    let elsewhere = t.with.dir.join("Mother Claude");
    assert!(!elsewhere.exists(), "none is made before it is needed");
    let other = t.without.session(&t.without.folder("shop")).await;
    let ask = json!({ "assistant": "chatgpt", "prompt": "[say Hello.]", "wait": true });
    let mut call = t.calls(&other, "session_start", ask);
    let card = t.without.card_for(&mut call).await;
    assert_eq!(
        card["title"],
        format!("Start a ChatGPT conversation in Mother Claude on {on}")
    );
    assert!(card["input"].get("folder").is_none(), "{card}");
    t.without
        .answer(&card, json!({ "decision": "allow" }))
        .await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(
        (&v["project"], &v["answer"]),
        (&json!("Mother Claude"), &json!("Hello.")),
        "{v}"
    );
    let id = v["session"].as_str().unwrap();
    let kept = t.with.get(&format!("/sessions/{id}")).await;
    assert_eq!(kept["cwd"], json!(elsewhere), "{kept:#}");
    assert!(elsewhere.is_dir(), "made for the first one");

    // A folder of this computer's is that computer's folder of the same
    // project; one it has nothing for is said before anybody is asked.
    let named = json!({ "assistant": "chatgpt", "prompt": "[say Here.]", "folder": project,
                        "wait": true });
    let v = t.calls(&session, "session_start", named).await.unwrap();
    let v = v.unwrap_or_else(|e| panic!("{e}"));
    let id = v["session"].as_str().unwrap();
    let kept = t.with.get(&format!("/sessions/{id}")).await;
    assert_eq!(kept["cwd"], json!(there), "{kept:#}");
    let own = t.without.folder("only-here");
    let named = json!({ "assistant": "chatgpt", "prompt": "x", "folder": own });
    let why = t.calls(&session, "session_start", named).await.unwrap();
    let why = why.unwrap_err();
    assert!(
        why.contains("(folder_not_there)") && why.contains(&on),
        "{why}"
    );

    // Here, when the user says here: there is none, and it says so.
    let here = json!({ "assistant": "chatgpt", "prompt": "x", "computer": "here" });
    let why = t
        .calls(&session, "session_start", here)
        .await
        .unwrap()
        .unwrap_err();
    assert!(why.contains("(chatgpt_off)"), "{why}");
    // A project it does not have there, by name: named with what it has.
    let other = json!({ "assistant": "chatgpt", "prompt": "x", "project": "shop" });
    let why = t
        .calls(&session, "session_start", other)
        .await
        .unwrap()
        .unwrap_err();
    assert!(
        why.contains("(unknown_project)") && why.contains("app"),
        "{why}"
    );
    // Claude's sessions start here as ever: no computer is looked for.
    let lost = t.without.session(&t.without.folder("app")).await;
    let mut call = t.calls(&lost, "session_start", json!({ "prompt": "x" }));
    let card = t.without.card_for(&mut call).await;
    assert_eq!(card["title"], "Start a session in app");
    t.without.answer(&card, json!({ "decision": "deny" })).await;
    call.await.unwrap().unwrap_err();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pictures_of_an_answer_there_come_here() {
    let t = two(json!({}), &["view", "control"]).await;
    let (project, there) = (t.without.folder("app"), t.with.folder("app"));
    t.with.trusts(&there);
    let session = t.without.session(&project).await;
    let start = json!({ "assistant": "chatgpt", "prompt": "[picture A sun] [say Drawn.]",
                        "computer": t.with.name(), "folder": there, "wait": true });
    let mut call = t.calls(&session, "session_start", start);
    let card = t.without.card_for(&mut call).await;
    t.without
        .answer(
            &card,
            json!({ "decision": "allow", "remember": { "scope": "session" } }),
        )
        .await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(v["answer"], "Drawn.", "{v}");
    let file = |v: &Value, n: usize| {
        let path = v["pictures"][n].as_str().unwrap_or_else(|| panic!("{v}"));
        std::path::PathBuf::from(path)
    };
    // In Mother Claude's own folder here, not in the project unasked.
    let first = file(&v, 0);
    assert!(std::fs::read(&first).unwrap().starts_with(b"\x89PNG"));
    assert!(
        first.starts_with(t.without.dir.join("data/pictures")),
        "{first:?}"
    );
    assert!(v.get("note").is_none(), "{v}");
    assert!(std::fs::read_dir(&project).unwrap().next().is_none());

    // So do those of a later answer; the first one stays.
    let id = v["session"].clone();
    let ask = json!({ "session": id, "question": "[picture A moon] [picture A star] [say Two.]" });
    let v = t
        .calls(&session, "session_ask", ask)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(v["answer"], "Two.", "{v}");
    assert!(file(&v, 1).is_file() && file(&v, 0) != file(&v, 1));
    assert!(first.is_file());

    // A week later they go, and with a computer that is not paired any more
    // all of them.
    let week = std::time::Duration::from_secs(8 * 24 * 60 * 60);
    let old = std::fs::File::options().write(true).open(&first).unwrap();
    old.set_modified(std::time::SystemTime::now() - week)
        .unwrap();
    chatgpt::elsewhere::sweep(&t.without.st).await;
    assert!(!first.exists() && file(&v, 0).is_file());
    let path = format!("/machines/{}", t.with.id());
    let (s, gone) = t.without.call("DELETE", &path, None).await;
    assert!(s.is_success(), "{gone}");
    let kept = t.without.dir.join("data/pictures").join(t.with.id());
    assert!(!kept.exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_that_does_not_answer_here_leaves_it_to_the_other_computer() {
    let t = two(json!({}), &["view", "control"]).await;
    let session = t.without.session(&t.without.folder("app")).await;
    // Turned on here, and there is no Codex any more.
    let gone = t.without.dir.join("gone/codex");
    t.without.st.chatgpt.use_program(gone);
    chatgpt::set_enabled(&t.without.st, true).await.unwrap();
    let draw = || t.draws(&session, json!({ "prompt": "[picture A kite]" }));
    let mut call = draw();
    let card = t.without.card_for(&mut call).await;
    assert_eq!(card["input"]["computer"], json!(t.with.name()));
    let always = json!({ "decision": "allow", "remember": { "scope": "session" } });
    t.without.answer(&card, always).await;
    let v = call.await.unwrap().unwrap();
    assert_eq!(v["madeOn"], json!(t.with.name()), "{v}");

    // One that waits for nobody any more is written down there too.
    let gone = machines::transport::request(
        &t.without.st,
        &t.with.id(),
        "POST",
        "/peer/chatgpt/picture",
        Some(json!({ "prompt": "[wait]" })),
        std::time::Duration::from_secs(1),
    )
    .await;
    assert!(gone.is_err(), "{gone:?}");
    for _ in 0..200 {
        if t.with.audited("chatgpt.picture").len() == 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let line = &t.with.audited("chatgpt.picture")[1];
    assert_eq!(line["detail"]["error"], "not_waited_for", "{line}");

    // With nobody else to turn to, trying says what is wrong here.
    chatgpt::set_enabled(&t.with.st, false).await.unwrap();
    t.without
        .wait("/machines/resources", "it is off there", |v| {
            v["machines"][0]["has"]["chatgpt"]["state"] == "off"
        })
        .await;
    let why = draw().await.unwrap().unwrap_err();
    assert!(why.contains("(chatgpt_unavailable)"), "{why}");
}

/// Claude goes on there where ChatGPT's plan is used up: who asked from here hears
/// what it answers, and that it is Claude's; not what ChatGPT had said by then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_claude_answers_for_chatgpt_there_comes_here() {
    sessions_run();
    let t = two(json!({}), &["view", "control"]).await;
    let (project, there) = (t.without.folder("app"), t.with.folder("app"));
    t.with.trusts(&there);
    let session = t.without.session(&project).await;
    let start = json!({ "assistant": "chatgpt", "prompt": "[ask] [limit] Which colour?",
                        "computer": t.with.name(), "folder": there, "wait": true });
    let mut call = t.calls(&session, "session_start", start);
    let card = t.without.card_for(&mut call).await;
    t.without
        .answer(
            &card,
            json!({ "decision": "allow", "remember": { "scope": "session" } }),
        )
        .await;
    // (ChatGPT asks its user something, and says what that was.)
    let card = t.with.card().await;
    let id = card["sessionId"].as_str().unwrap().to_string();
    let answers = json!({ "decision": "allow", "answers": { "Which tone?": "Warm" } });
    t.with.answer(&card, answers).await;
    let went = |v: &Value| v["wentOn"]["session"].is_string();
    let path = format!("/sessions/{id}");
    let s = t.with.wait(&path, "Claude has it", went).await;
    let claudes = s["wentOn"]["session"].as_str().unwrap().to_string();
    // What it was told, and says: Claude Code's stand-in writes nothing down.
    let log = std::fs::read_to_string(there.join("fake-claude.log")).unwrap();
    let lines = log.lines().map(|l| serde_json::from_str(l).unwrap());
    let its = |l: &Value| l["session"] == json!(claudes) && l["in"]["type"] == "user";
    let told = lines.into_iter().find(its).unwrap()["in"]["message"]["content"].clone();
    let cwd = there.to_string_lossy().into_owned();
    let line = |role: &str, uuid: &str, content: Value| {
        let message = json!({ "role": role, "content": content, "stop_reason": "end_turn" });
        json!({ "type": role, "sessionId": claudes, "cwd": cwd, "uuid": uuid,
                "timestamp": "2026-12-31T09:00:00.000Z", "message": message })
    };
    let says = json!([{ "type": "text", "text": "Blue." }]);
    let all = [line("user", "u-1", told), line("assistant", "a-1", says)];
    let file = t.with.st.home.transcript_path(&cwd, &claudes);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, format!("{}\n{}\n", all[0], all[1])).unwrap();

    let v = call.await.unwrap().unwrap();
    assert_eq!(v["answer"], "Blue.", "{v}");
    let note = v["note"].as_str().unwrap_or_default();
    let who = format!("Claude went on with it, in session {claudes}");
    assert!(note.contains(&who), "{v}");

    // Refused once more while that one is paused, the question waits there: whoever
    // asked does not wait for an answer that nobody gives.
    let another = json!({ "assistant": "chatgpt", "cwd": there, "prompt": "[say Yes.] Hello?" });
    let (s, v) = t.with.call("POST", "/sessions", Some(another)).await;
    assert!(s.is_success(), "{v}");
    let other = format!("/sessions/{}", v["id"].as_str().unwrap());
    let done = |v: &Value| v["lastMessage"] == "Yes.";
    t.with.wait(&other, "ChatGPT has room", done).await;
    let pause = format!("/sessions/{claudes}/pause");
    let (s, v) = t.with.call("POST", &pause, Some(json!({}))).await;
    assert!(s.is_success(), "{v}");
    let asks = json!({ "session": id, "computer": t.with.name(), "timeout_s": 90,
                       "question": "[limit] And the size?" });
    let v = t
        .calls(&session, "session_ask", asks)
        .await
        .unwrap()
        .unwrap();
    assert!(v["waitedSeconds"].as_u64().is_some_and(|s| s < 60), "{v}");
    let note = v["note"].as_str().unwrap_or_default();
    assert!(!note.contains("Claude went on with it"), "{v}");
}
