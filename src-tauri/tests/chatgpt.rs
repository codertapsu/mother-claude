//! ChatGPT in Mother Claude (`chatgpt/`) against a FAKE `codex app-server`
//! (`tests/fixtures/fake-codex.py`): speaking to it, and what happens when
//! it ends, refuses, stays silent or says something unknown.
//!
//! Nothing here looks for the ChatGPT installed on this computer or touches
//! `~/.codex`.
#![cfg(unix)]

#[path = "support/kept.rs"]
mod kept;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mother_claude_lib::chatgpt::rpc::RpcError;
use mother_claude_lib::chatgpt::{self, FILE};
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use serde_json::{json, Value};

/// A fake Codex with a folder of its own.
struct Fake {
    dir: PathBuf,
}

impl Fake {
    fn new(options: Value) -> Self {
        let dir = kept::tempdir().unwrap().keep();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-codex.py");
        let program = dir.join("codex");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nFAKE_CODEX_DIR='{}' exec python3 '{}' \"$@\"\n",
                dir.display(),
                fixture.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let fake = Self { dir };
        fake.plays(options);
        fake
    }

    /// What its next start plays.
    fn plays(&self, options: Value) {
        std::fs::write(self.dir.join("options.json"), options.to_string()).unwrap();
    }

    fn program(&self) -> PathBuf {
        self.dir.join("codex")
    }

    fn log(&self, key: &str) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.get(key).cloned())
            .collect()
    }

    fn starts(&self) -> usize {
        self.log("start").len()
    }
}

struct Test {
    st: AppState,
    fake: Fake,
}

impl Test {
    fn with(options: Value, auth: Auth) -> Self {
        let fake = Fake::new(options);
        let home = kept::tempdir().unwrap().keep();
        let st = Inner::new(
            ClaudeHome::with_base(home),
            ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            auth,
        );
        st.chatgpt.use_program(fake.program());
        Self { st, fake }
    }

    /// Turned on.
    async fn on(options: Value) -> Self {
        let t = Self::with(options, Auth::ephemeral());
        chatgpt::set_enabled(&t.st, true).await.unwrap();
        t
    }

    async fn call(&self, method: &str) -> Result<Value, RpcError> {
        self.st.chatgpt.rpc.call(&self.st, method, json!({})).await
    }
}

#[tokio::test]
async fn nothing_of_it_runs_until_it_is_turned_on() {
    let t = Test::with(json!({}), Auth::ephemeral());
    assert_eq!(t.call("account/read").await, Err(RpcError::Off));
    assert_eq!(t.fake.starts(), 0);
    chatgpt::set_enabled(&t.st, true).await.unwrap();
    assert_eq!(t.fake.starts(), 0, "nor by turning it on");
    let v = t.call("account/read").await.unwrap();
    assert_eq!(v["account"]["planType"], "plus");
    assert!(t.st.chatgpt.rpc.is_running());
    assert_eq!(
        t.st.chatgpt.rpc.home().as_deref(),
        Some(t.fake.dir.join("home").as_path())
    );
    // Off again: it ends.
    chatgpt::set_enabled(&t.st, false).await.unwrap();
    assert!(!t.st.chatgpt.rpc.is_running());
    assert_eq!(t.call("account/read").await, Err(RpcError::Off));
}

#[tokio::test]
async fn the_choice_is_kept() {
    let dir = kept::tempdir().unwrap().keep();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(dir.clone());
    let t = Test::with(json!({}), auth);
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
    t.call("account/read").await.unwrap();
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
        json!(["app-server", "--forced-login-method", "chatgpt"])
    );
    let hello = &t.fake.log("in")[0];
    assert_eq!(hello["method"], "initialize");
    assert_eq!(hello["params"]["clientInfo"]["name"], "mother_claude");
    assert_eq!(t.fake.log("in")[1], json!({ "method": "initialized" }));
}

#[tokio::test]
async fn what_it_does_not_know_is_passed_over() {
    let t = Test::on(json!({})).await;
    t.call("account/read").await.unwrap();
    // After its questions: the reader takes them in order.
    t.call("account/read").await.unwrap();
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
async fn a_codex_that_does_not_start_or_is_too_old_is_said() {
    let t = Test::on(json!({ "startError": "no such feature" })).await;
    assert_eq!(
        t.call("account/read").await,
        Err(RpcError::Start("Error: no such feature".into()))
    );
    let t = Test::on(json!({ "version": "0.150.2" })).await;
    let e = t.call("account/read").await.unwrap_err();
    assert!(e.to_string().contains("0.150.2 is too old"), "{e}");
    assert_eq!(t.fake.starts(), 0);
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
    chatgpt::set_enabled(&st, true).await.unwrap();
    assert!(!st.chatgpt.is_on());
    assert_eq!(
        st.chatgpt.found(true).await,
        chatgpt::install::Found::Missing
    );
}
