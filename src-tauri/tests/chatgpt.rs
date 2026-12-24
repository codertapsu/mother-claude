//! ChatGPT in Mother Claude (`chatgpt/`, docs/CHATGPT.md) against a FAKE
//! `codex app-server` (`tests/fixtures/fake-codex.py`): finding it, turning
//! it on, the account and its limits, signing in, and what happens when
//! Codex ends, refuses, stays silent or says something unknown; and the
//! conversations (`chatgpt/conversations.rs`).
//!
//! Nothing here looks for the ChatGPT installed on this computer, touches
//! `~/.codex` or opens a browser.
#![cfg(unix)]

#[path = "support/codex.rs"]
mod codex;
#[path = "chatgpt/conversations.rs"]
mod conversations;
#[path = "support/extension.rs"]
mod extension;
#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use codex::Fake;
use mother_claude_lib::chatgpt::rpc::RpcError;
use mother_claude_lib::chatgpt::{self, FILE};
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::ws::ServerEvent;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

/// Claude's part of this program, once: a fake CLI, and a config directory
/// that is never the user's own.
fn setup() {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-claude.py");
        let _ = std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755));
        std::env::set_var("MOTHER_CLAUDE_CLI", &fake);
        std::env::remove_var("MOTHER_CLAUDE_SIDECAR");
        let unused = kept::tempdir().unwrap().keep().join("unused-config");
        std::env::set_var("CLAUDE_CONFIG_DIR", unused);
    });
}

struct Test {
    st: AppState,
    fake: Fake,
    base: String,
    http: reqwest::Client,
}

impl Test {
    async fn new(options: Value) -> Self {
        Self::with(options, Auth::ephemeral()).await
    }

    async fn with(options: Value, auth: Auth) -> Self {
        setup();
        let fake = Fake::new(options);
        let home = kept::tempdir().unwrap().keep();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let st = Inner::new(
            ClaudeHome::with_base(home),
            ServerConfig {
                host: "127.0.0.1".into(),
                port: addr.port(),
            },
            auth,
        );
        st.chatgpt.use_program(fake.program());
        let app = server::router(st.clone());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Self {
            st,
            fake,
            base: format!("http://{addr}"),
            http: reqwest::Client::new(),
        }
    }

    /// The same, turned on.
    async fn on(options: Value) -> Self {
        let t = Self::new(options).await;
        chatgpt::set_enabled(&t.st, true).await.unwrap();
        t
    }

    async fn api(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let r = self
            .http
            .request(method, format!("{}/api{path}", self.base))
            .bearer_auth(&self.st.auth.token)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = r.status();
        (status, r.json().await.unwrap_or(Value::Null))
    }

    async fn status(&self) -> Value {
        let (code, v) = self.api(Method::GET, "/chatgpt", json!({})).await;
        assert_eq!(code, StatusCode::OK);
        v
    }

    /// The status once `ok` says so.
    async fn status_when(&self, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let v = self.status().await;
            if ok(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{what}: {}", self.status().await);
    }
}

#[tokio::test]
async fn it_is_off_until_the_desktop_turns_it_on() {
    let t = Test::new(json!({})).await;
    let v = t.status().await;
    assert_eq!(v["enabled"], false);
    assert_eq!(v["state"], "off");
    assert_eq!(v["version"], "0.180.0-alpha.5");
    assert_eq!(v["place"], "setting");
    // Looking at it starts nothing.
    assert_eq!(t.fake.starts(), 0);
    let e =
        t.st.chatgpt
            .rpc
            .call(&t.st, "account/read", json!({}))
            .await;
    assert_eq!(e, Err(RpcError::Off));

    let mut bus = t.st.bus.subscribe();
    let (code, v) = t
        .api(Method::PUT, "/chatgpt", json!({ "enabled": true }))
        .await;
    assert_eq!((code, v["enabled"].clone()), (StatusCode::OK, json!(true)));
    let told = std::iter::from_fn(|| bus.try_recv().ok())
        .any(|e| serde_json::to_value(&*e).unwrap() == json!({"t": "chatgpt", "what": "status"}));
    assert!(told, "every client hears of it");

    let v = t
        .status_when("the account is read", |v| v["state"] == "ready")
        .await;
    assert_eq!(v["account"]["plan"], "plus");
    assert_eq!(v["account"]["email"], "someone@example.com");
    assert_eq!(v["images"], true);
    let windows = v["usage"]["windows"].as_array().unwrap();
    assert_eq!(windows[0]["key"], "five_hour");
    assert_eq!(windows[0]["pct"], 12.0);
    assert_eq!(windows[1]["key"], "seven_day");
    assert_eq!(t.fake.starts(), 1);

    // Off again: Codex ends, and nothing of the account stays.
    let (_, v) = t
        .api(Method::PUT, "/chatgpt", json!({ "enabled": false }))
        .await;
    assert_eq!(v["state"], "off");
    assert_eq!(v.get("account"), None);
    assert_eq!(v.get("usage"), None);
    assert!(!t.st.chatgpt.rpc.is_running());
}

#[tokio::test]
async fn only_the_desktop_turns_it_on_or_signs_in() {
    let t = Test::new(json!({})).await;
    let script = t.st.auth.script_token.clone();
    for (method, path) in [
        (Method::PUT, "/chatgpt"),
        (Method::POST, "/chatgpt/sign-in"),
        (Method::DELETE, "/chatgpt/sign-in"),
    ] {
        let r = t
            .http
            .request(method.clone(), format!("{}/api{path}", t.base))
            .bearer_auth(&script)
            .json(&json!({ "enabled": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert!(!t.st.chatgpt.is_on());
}

#[tokio::test]
async fn the_choice_is_kept() {
    let dir = kept::tempdir().unwrap().keep();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(dir.clone());
    let t = Test::with(json!({}), auth).await;
    chatgpt::set_enabled(&t.st, true).await.unwrap();
    let kept: Value = serde_json::from_slice(&std::fs::read(dir.join(FILE)).unwrap()).unwrap();
    assert_eq!(kept["enabled"], true);
    let mode = std::fs::metadata(dir.join(FILE))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(
        !chatgpt::ChatGpt::load(Some(&dir)).is_on(),
        "no program yet"
    );
    let again = chatgpt::ChatGpt::load(Some(&dir));
    again.use_program("/nowhere");
    assert!(again.is_on());
}

/// A conversation about no project has a folder of its own: the desktop
/// chooses it, never inside a configuration or our data, and it is made for
/// the first one.
#[tokio::test]
async fn a_conversation_without_a_project_has_a_folder() {
    let dir = kept::tempdir().unwrap().keep();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(dir.join("data"));
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let t = Test::with(json!({}), auth).await;
    chatgpt::set_enabled(&t.st, true).await.unwrap();
    let start = json!({ "assistant": "chatgpt", "prompt": "hi" });
    // No test ever works in the person's home.
    let (code, v) = t.api(Method::POST, "/sessions", start.clone()).await;
    assert_eq!(
        (code.as_u16(), &v["error"]["code"]),
        (422, &json!("invalid_folder"))
    );

    let choose = |folder: String| {
        let t = &t;
        async move {
            t.api(Method::PUT, "/chatgpt", json!({ "folder": folder }))
                .await
        }
    };
    let file = dir.join("notes.txt");
    std::fs::write(&file, "").unwrap();
    let base = t.st.home.base().to_path_buf();
    for bad in [
        "talks".to_string(),
        "/".to_string(),
        file.display().to_string(),
        base.join("talks").display().to_string(),
        dir.join("data").display().to_string(),
        dir.join("data/talks").display().to_string(),
    ] {
        let (code, v) = choose(bad.clone()).await;
        assert_eq!(code.as_u16(), 422, "{bad}: {v}");
        assert_eq!(v["error"]["field"], "folder");
    }
    let talks = dir.join("My talks");
    let (code, v) = choose(format!("{}/", talks.display())).await;
    assert_eq!((code, &v["folder"]), (StatusCode::OK, &json!(talks)));
    assert_eq!(v["enabled"], true, "nothing else changed");
    assert!(!talks.exists());
    let (code, v) = t.api(Method::POST, "/sessions", start).await;
    assert_eq!(code, StatusCode::CREATED, "{v}");
    assert!(talks.is_dir());
    let id = v["id"].as_str().unwrap();
    let (_, s) = t
        .api(Method::GET, &format!("/sessions/{id}"), json!({}))
        .await;
    assert_eq!(s["cwd"], json!(talks), "{s:#}");
    // Kept, and the desktop's alone to change.
    let again = chatgpt::ChatGpt::load(Some(&dir.join("data")));
    assert_eq!(again.folder(), Some(talks));
    let r = t
        .http
        .put(format!("{}/api/chatgpt", t.base))
        .bearer_auth(&t.st.auth.script_token)
        .json(&json!({ "folder": "" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn it_uses_the_plan_and_never_a_key() {
    for (key, value) in [
        ("OPENAI_API_KEY", "sk-must-not-leak"),
        ("CODEX_API_KEY", "must-not-leak"),
        ("ANTHROPIC_API_KEY", "must-not-leak"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "must-not-leak"),
        ("MOTHER_CLAUDE_TOKEN", "must-not-leak"),
        ("CODEX_THREAD_ID", "a-session-around-us"),
    ] {
        std::env::set_var(key, value);
    }
    let t = Test::on(json!({})).await;
    t.status_when("read", |v| v["state"] == "ready").await;
    let start = &t.fake.log("start")[0];
    let env = start["env"].as_object().unwrap();
    assert!(
        !env.values()
            .any(|v| v.as_str().unwrap().contains("must-not")),
        "{env:?}"
    );
    assert!(!env.contains_key("CODEX_THREAD_ID"));
    assert!(!env.contains_key("MOTHER_CLAUDE_OWNED"));
    assert_eq!(
        start["argv"],
        json!([
            "app-server",
            "--forced-login-method",
            "chatgpt",
            "-c",
            "thread_unload_delay_secs=2"
        ])
    );
    let hello = &t.fake.log("in")[0];
    assert_eq!(hello["method"], "initialize");
    assert_eq!(hello["params"]["clientInfo"]["name"], "mother_claude");
    assert_eq!(t.fake.log("in")[1], json!({ "method": "initialized" }));
}

#[tokio::test]
async fn what_it_does_not_know_is_passed_over() {
    let t = Test::on(json!({})).await;
    t.status_when("read", |v| v["state"] == "ready").await;
    // A line that is no JSON and an unknown notification changed nothing; an
    // unknown question was refused, not left waiting.
    let answer = t
        .fake
        .log("in")
        .into_iter()
        .find(|m| m["id"] == "q-1")
        .expect("answered");
    assert_eq!(answer["error"]["code"], -32601);
}

#[tokio::test]
async fn a_codex_that_ends_says_why_and_the_next_call_starts_another() {
    let t = Test::on(json!({ "crash": "account/rateLimits/read" })).await;
    let call = |method: &'static str| {
        let st = t.st.clone();
        async move { st.chatgpt.rpc.call(&st, method, json!({})).await }
    };
    let e = call("account/rateLimits/read").await.unwrap_err();
    assert_eq!(
        e,
        RpcError::Gone(Some(
            "Error: the fake ends at account/rateLimits/read".into()
        ))
    );
    t.fake.plays(json!({}));
    assert!(call("account/read").await.is_ok());
    assert_eq!(t.fake.starts(), 2);
    // Two calls at once start one process.
    t.st.chatgpt.rpc.stop().await;
    let (a, b) = tokio::join!(call("account/read"), call("account/read"));
    assert!(a.is_ok() && b.is_ok());
    assert_eq!(t.fake.starts(), 3);
}

#[tokio::test]
async fn a_codex_that_does_not_start_is_said() {
    let t = Test::on(json!({ "startError": "no such feature" })).await;
    let v = t
        .status_when("the failure shows", |v| v["state"] == "failed")
        .await;
    assert_eq!(v["error"], "Codex did not start: Error: no such feature");
    // Repaired: a look finds it well.
    t.fake.plays(json!({}));
    let (_, v) = t.api(Method::POST, "/chatgpt/refresh", json!({})).await;
    assert_eq!(v["state"], "ready");
    assert_eq!(v.get("error"), None);
}

#[tokio::test]
async fn an_old_codex_is_not_used() {
    let t = Test::new(json!({ "version": "0.150.2" })).await;
    let v = t.status().await;
    assert_eq!(v["state"], "tooOld");
    assert!(v["error"].as_str().unwrap().contains("0.150.2 is too old"));
    let (code, v) = t
        .api(Method::PUT, "/chatgpt", json!({ "enabled": true }))
        .await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "chatgpt_unavailable");
    assert!(!t.st.chatgpt.is_on());
}

#[tokio::test]
async fn a_refusal_is_codexs_own_words() {
    let t = Test::on(json!({ "refuse": { "account/read": "not today" } })).await;
    let e =
        t.st.chatgpt
            .rpc
            .call(&t.st, "account/read", json!({}))
            .await;
    assert_eq!(
        e,
        Err(RpcError::Refused {
            code: -32600,
            message: "not today".into()
        })
    );
}

#[tokio::test]
async fn a_call_it_never_answers_ends() {
    let t = Test::on(json!({ "silent": ["account/read"] })).await;
    let e =
        t.st.chatgpt
            .rpc
            .call_within(&t.st, "account/read", json!({}), Duration::from_millis(300))
            .await;
    assert_eq!(e, Err(RpcError::Timeout));
    // The others go on.
    assert!(t
        .st
        .chatgpt
        .rpc
        .call(&t.st, "modelProvider/capabilities/read", json!({}))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_limit_reached_is_known() {
    let used_up = json!({
        "ordinaryUsageAllowed": false,
        "rateLimits": {},
        "rateLimitsByLimitId": { "codex": {
            "limitId": "codex",
            "primary": { "usedPercent": 100, "windowDurationMins": 300, "resetsAt": 4102444800i64 },
            "secondary": { "usedPercent": 31, "windowDurationMins": 10080, "resetsAt": 4102444800i64 },
            "rateLimitReachedType": "rate_limit_reached",
        } },
    });
    let t = Test::on(json!({ "limits": used_up })).await;
    let v = t.status_when("read", |v| v["state"] == "ready").await;
    assert_eq!(v["usage"]["windows"][0]["pct"], 100.0);
    assert_eq!(
        t.st.chatgpt.account.used_up(),
        Some(Some(4_102_444_800_000))
    );
}

#[tokio::test]
async fn signing_in_opens_openais_page_and_reads_the_account() {
    let t = Test::on(json!({ "account": null, "login": "ok" })).await;
    t.status_when("signed out", |v| v["state"] == "signedOut")
        .await;
    let (code, v) = t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    assert_eq!(code, StatusCode::ACCEPTED);
    assert_eq!(v["signIn"]["state"], "waiting");
    let link = v["signIn"]["link"].as_str().unwrap().to_string();
    assert!(link.starts_with("https://auth.openai.com/oauth/authorize?"));
    let opened = t.st.opener.recorded();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].args.last().unwrap().to_str().unwrap(), link);

    let v = t.status_when("signed in", |v| v["state"] == "ready").await;
    assert_eq!(v["signIn"]["state"], "done");
    assert_eq!(v["signIn"].get("link"), None);
    assert_eq!(v["account"]["plan"], "plus");
}

#[tokio::test]
async fn a_sign_in_can_fail_be_cancelled_or_give_a_link_we_do_not_open() {
    let t = Test::on(json!({ "account": null, "login": "fail" })).await;
    t.status_when("signed out", |v| v["state"] == "signedOut")
        .await;
    t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    let v = t
        .status_when("failed", |v| v["signIn"]["state"] == "failed")
        .await;
    assert_eq!(v["signIn"]["error"], "The sign-in was refused.");
    assert_eq!(v["state"], "signedOut");
    let (code, v) = t.api(Method::DELETE, "/chatgpt/sign-in", json!({})).await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "sign_in_not_running");

    let t = Test::on(json!({ "account": null, "login": "wait" })).await;
    t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    // Asked again while it waits: the same page once more, no second run.
    t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    assert_eq!(t.st.opener.recorded().len(), 2);
    let runs = |f: &Fake| {
        f.called()
            .iter()
            .filter(|m| *m == "account/login/start")
            .count()
    };
    assert_eq!(runs(&t.fake), 1);
    assert!(t.st.chatgpt.is_needed(), "Codex stays for the browser");
    let (_, v) = t.api(Method::DELETE, "/chatgpt/sign-in", json!({})).await;
    assert_eq!(v["signIn"]["state"], "cancelled");
    assert!(t.fake.called().contains(&"account/login/cancel".into()));
    assert!(!t.st.chatgpt.is_needed());

    let t = Test::on(json!({ "account": null, "login": "badLink" })).await;
    let (code, v) = t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    assert_eq!(code, StatusCode::BAD_GATEWAY);
    assert_eq!(v["error"]["code"], "sign_in_link");
    assert!(t.st.opener.recorded().is_empty());
}

#[tokio::test]
async fn a_sign_in_ends_with_its_codex() {
    let t =
        Test::on(json!({ "account": null, "login": "wait", "crash": "account/rateLimits/read" }))
            .await;
    t.api(Method::POST, "/chatgpt/sign-in", json!({})).await;
    let _ =
        t.st.chatgpt
            .rpc
            .call(&t.st, "account/rateLimits/read", json!({}))
            .await;
    let v = t
        .status_when("it failed", |v| v["signIn"]["state"] == "failed")
        .await;
    assert!(v["signIn"]["error"]
        .as_str()
        .unwrap()
        .contains("Codex ended before"));
}

#[tokio::test]
async fn nothing_is_found_without_the_app_saying_so() {
    // As every other test's state: no program named, the real one not
    // looked for.
    let st = Inner::new(
        ClaudeHome::with_base(kept::tempdir().unwrap().keep()),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        Auth::ephemeral(),
    );
    let mut bus = st.bus.subscribe();
    chatgpt::set_enabled(&st, true).await.unwrap();
    assert!(matches!(
        &*bus.try_recv().unwrap(),
        ServerEvent::ChatGpt { .. }
    ));
    assert!(!st.chatgpt.is_on());
    assert_eq!(
        st.chatgpt.found(true).await,
        chatgpt::install::Found::Missing
    );
}
