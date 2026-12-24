//! Several Mother Claudes in one process: each with its own data folder,
//! Claude home and network endpoint, paired through the real dashboard API.
//!
//! `claude` is a stub that only answers `--version` and `auth status`, and
//! `CLAUDE_CONFIG_DIR` points every `.claude.json` read into a test folder:
//! nothing reads or writes the real `~/.claude`.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iroh::address_lookup::MemoryLookup;
use mother_claude_lib::claude::{AuthStatus, ClaudeHome};
use mother_claude_lib::machines;
use mother_claude_lib::server::{self, auth::Auth};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};

/// The process-wide part, once.
fn isolate() {
    static ONCE: OnceLock<PathBuf> = OnceLock::new();
    ONCE.get_or_init(|| {
        let dir = super::kept::tempdir().unwrap().keep();
        let (name, script) = if cfg!(windows) {
            (
                "claude-stub.cmd",
                "@echo off\r\nif \"%~1\"==\"--version\" goto version\r\nif \"%~1\"==\"auth\" goto auth\r\nexit /b 1\r\n:version\r\necho 2.1.330 (Claude Code)\r\nexit /b 0\r\n:auth\r\necho {\"loggedIn\":true,\"authMethod\":\"claude.ai\"}\r\nexit /b 0\r\n",
            )
        } else {
            (
                "claude-stub.sh",
                "#!/bin/sh\ncase \"$1\" in\n  --version) echo '2.1.330 (Claude Code)';;\n  auth) echo '{\"loggedIn\":true,\"authMethod\":\"claude.ai\"}';;\n  *) exit 1;;\nesac\n",
            )
        };
        let stub = dir.join(name);
        std::fs::write(&stub, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::env::set_var("MOTHER_CLAUDE_CLI", &stub);
        std::env::set_var("CLAUDE_CONFIG_DIR", dir.join("unused-config"));
        dir
    });
}

/// One of the user's computers.
pub struct Machine {
    pub st: AppState,
    pub url: String,
    pub dir: PathBuf,
}

/// A computer that finds the others of its test through `lookup`.
pub async fn machine(lookup: &MemoryLookup) -> Machine {
    isolate();
    let dir = super::kept::tempdir().unwrap().keep();
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(dir.join("data"));
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let st = Inner::new(
        ClaudeHome::with_base(dir.join("home")),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: addr.port(),
        },
        auth,
    );
    st.machines.use_test_lookup(lookup.clone());
    st.accounts.runtime.set_auth(
        "default",
        AuthStatus {
            logged_in: true,
            ..AuthStatus::default()
        },
    );
    let app = server::router(st.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Machine {
        st,
        url: format!("http://{addr}"),
        dir,
    }
}

impl Machine {
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let method = reqwest::Method::from_bytes(method.as_bytes()).unwrap();
        let req = reqwest::Client::new()
            .request(method, format!("{}/api{path}", self.url))
            .bearer_auth(self.st.auth.token.clone());
        let req = match body {
            Some(b) => req.json(&b),
            None => req,
        };
        let resp = req.send().await.unwrap();
        let status = resp.status();
        (status, resp.json().await.unwrap_or(Value::Null))
    }

    pub async fn get(&self, path: &str) -> Value {
        let (s, v) = self.call("GET", path, None).await;
        assert_eq!(s, StatusCode::OK, "GET {path}: {v}");
        v
    }

    /// Polls `GET path` until `pred` holds (45 s at most).
    pub async fn wait(&self, path: &str, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            let v = self.get(path).await;
            if pred(&v) {
                return v;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {what}: {v:#}"
            );
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub fn id(&self) -> String {
        machines::machine_info(&self.st).id
    }

    /// A folder of this computer (created).
    pub fn folder(&self, name: &str) -> PathBuf {
        let p = self.dir.join(name);
        std::fs::create_dir_all(&p).unwrap();
        dunce::canonicalize(&p).unwrap()
    }

    /// What this computer lets `other` do on it: these, everywhere.
    pub async fn allows(&self, other: &Machine, grants: &[&str]) {
        let (s, v) = self
            .call(
                "PATCH",
                &format!("/machines/{}", other.id()),
                Some(json!({ "grants": granting(grants) })),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        // The other one hears of it.
        machines::greet(
            self.st.clone(),
            other.id(),
            machines::machine_info(&other.st).key,
        )
        .await;
    }

    /// Nothing of `text` was written anywhere below its data folder.
    pub fn never_wrote(&self, text: &str) {
        fn look(dir: &Path, text: &str) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    look(&p, text);
                } else if let Ok(bytes) = std::fs::read(&p) {
                    let kept = String::from_utf8_lossy(&bytes);
                    assert!(!kept.contains(text), "{} is in {}", text, p.display());
                }
            }
        }
        look(&self.dir.join("data"), text);
    }
}

/// These grants, on the local network and over the internet; no others.
pub fn granting(grants: &[&str]) -> Value {
    let mut all = serde_json::Map::new();
    for g in ["view", "control", "move", "run", "dangerous"] {
        let on = grants.contains(&g);
        all.insert(g.into(), json!({ "lan": on, "internet": on }));
    }
    Value::Object(all)
}

/// Pairs `a` (host) and `b` (joiner), each giving the other `grants`, and
/// turns Computers on on both.
pub async fn pair(a: &Machine, b: &Machine, grants: &[&str]) {
    let state_of = |v: &Value| v["pairing"]["state"].as_str().unwrap_or("").to_string();
    let (s, v) = a.call("POST", "/machines/pair", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let code = v["pairing"]["code"].as_str().expect("a code").to_string();
    let join = json!({ "code": code, "name": "Joiner" });
    let (s, v) = b.call("POST", "/machines/join", Some(join)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    for m in [b, a] {
        m.wait("/machines", "the digits", |v| state_of(v) == "confirm")
            .await;
    }
    for m in [b, a] {
        let body = json!({ "grants": granting(grants) });
        let (s, v) = m.call("POST", "/machines/confirm", Some(body)).await;
        assert_eq!(s, StatusCode::OK, "{v}");
    }
    for m in [b, a] {
        m.wait("/machines", "the other one online", |v| {
            v["peers"][0]["online"] == true
        })
        .await;
        m.st.machines.store_write(|f| f.enabled = true);
    }
}
