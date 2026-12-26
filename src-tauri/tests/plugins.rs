//! Claude Code's plugins managed from Mother Claude (docs/PLUGINS.md):
//! reading what is installed, the marketplaces and the catalog, and the
//! desktop's changes — each one `claude plugin …` run by the FAKE `claude`
//! (`tests/fixtures/fake-claude.py`, selected with `MOTHER_CLAUDE_CLI`),
//! whose plugin state is one file in the temp directory
//! (`FAKE_PLUGINS_STATE`). Nothing touches `~/.claude`: the real CLI never
//! runs.
#![cfg(unix)]
// Tests start their programs directly; the app's own code goes through
// `proc`, which keeps console windows from flashing up on Windows.
#![allow(clippy::disallowed_methods)]

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::OnceLock;

use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server::{self, auth::Auth};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};

/// The fake, and the one file its plugin state lives in.
fn setup() -> PathBuf {
    static ONCE: OnceLock<PathBuf> = OnceLock::new();
    ONCE.get_or_init(|| {
        let dir = kept::tempdir().unwrap().keep();
        let fake = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-claude.py");
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755));
        }
        std::env::set_var("MOTHER_CLAUDE_CLI", &fake);
        std::env::set_var("CLAUDE_CONFIG_DIR", dir.join("config"));
        let state = dir.join("plugins.json");
        std::env::set_var("FAKE_PLUGINS_STATE", &state);
        state
    })
    .clone()
}

/// The fake's plugin state is one file for the whole binary: one test at a
/// time, each beginning with none.
async fn alone() -> tokio::sync::MutexGuard<'static, ()> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let one = ONE.lock().await;
    let _ = std::fs::remove_file(setup());
    let _ = std::fs::remove_dir_all(config());
    one
}

/// The configuration the fake (and so the app's Default account) has.
fn config() -> PathBuf {
    setup().with_file_name("config")
}

struct App {
    st: AppState,
    base: String,
    /// The app's data folder.
    data: PathBuf,
    _home: tempfile::TempDir,
}

async fn app() -> App {
    setup();
    app_with(config()).await
}

/// The app with its Default account's configuration in `config`.
async fn app_with(config: PathBuf) -> App {
    let home = kept::tempdir().unwrap();
    let data = home.path().join("app data");
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(data.clone());
    let st = Inner::new(
        ClaudeHome::with_base(config),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        auth,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = server::router(st.clone());
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    App {
        st,
        base: format!("http://{addr}"),
        data,
        _home: home,
    }
}

impl App {
    async fn call_as(
        &self,
        token: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let c = reqwest::Client::new();
        let url = format!("{}/api{path}", self.base);
        let req = match method {
            "GET" => c.get(url),
            "POST" => c.post(url),
            "DELETE" => c.delete(url),
            m => panic!("{m}"),
        }
        .bearer_auth(token);
        let req = match body {
            Some(b) => req.json(&b),
            None => req,
        };
        let r = req.send().await.unwrap();
        let s = r.status();
        (s, r.json().await.unwrap_or(Value::Null))
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let token = self.st.auth.token.clone();
        self.call_as(&token, method, path, body).await
    }
}

fn calls() -> Vec<Value> {
    let state: Value = serde_json::from_str(&std::fs::read_to_string(setup()).unwrap_or_default())
        .unwrap_or_default();
    state["calls"].as_array().cloned().unwrap_or_default()
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[tokio::test]
async fn plugins_are_managed_through_claude_code_from_the_desktop_only() {
    let _one = alone().await;
    let a = app().await;

    // Nothing installed yet; the official marketplace is known.
    let (s, v) = a.call("GET", "/plugins", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["installed"], json!([]));
    assert_eq!(v["marketplaces"][0]["name"], "claude-plugins-official");
    assert_eq!(
        v["marketplaces"][0]["location"],
        "anthropics/claude-plugins-official"
    );

    // The catalog, searched: by name first.
    let (s, v) = a.call("GET", "/plugins/available?q=figma", None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["plugins"][0]["id"], "figma@claude-plugins-official");
    assert_eq!(v["total"], 1);
    assert_eq!(v["catalog"], 3);

    // Installed everywhere, through Claude Code; its server named without
    // the header that carries a token.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/install",
            Some(json!({ "plugin": "figma@claude-plugins-official" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let last = calls().last().cloned().unwrap();
    assert_eq!(
        last["argv"],
        json!([
            "plugin",
            "install",
            "figma@claude-plugins-official",
            "--scope",
            "user",
            "--json"
        ])
    );
    let (_, v) = a.call("GET", "/plugins", None).await;
    let text = v.to_string();
    assert!(!text.contains("t0ken"), "{text}");
    assert_eq!(v["installed"][0]["scope"], "user");
    assert_eq!(
        v["installed"][0]["mcpServers"],
        json!([{ "name": "srv", "kind": "http", "host": "mcp.example.com" }])
    );

    // A marketplace that installs by running a command: shown first, then
    // run only once the person accepted that exact command.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/install",
            Some(json!({ "plugin": "needs-command@claude-plugins-official" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["error"]["code"], "confirm_command");
    assert_eq!(
        v["error"]["command"],
        "npx needs-command-installer --global"
    );
    let sha = v["error"]["sha256"].as_str().unwrap().to_string();
    let (s, v) = a
        .call(
            "POST",
            "/plugins/install",
            Some(
                json!({ "plugin": "needs-command@claude-plugins-official", "acceptCommand": sha }),
            ),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // For one project, only for me: run in that project's folder.
    let project = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(project.path()).unwrap();
    let dir_s = dir.to_string_lossy().into_owned();
    let (s, v) = a
        .call(
            "POST",
            "/plugins/install",
            Some(json!({ "plugin": "postman@claude-plugins-official", "scope": "local", "project": dir_s })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(calls().last().unwrap()["cwd"], dir_s.as_str());
    let postman_in = |v: &Value| {
        v["installed"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "postman")
            .cloned()
            .expect("the project's plugin")
    };
    // Listed anywhere with its project; whether it is on, only there.
    let (_, everywhere) = a.call("GET", "/plugins", None).await;
    let postman = postman_in(&everywhere);
    assert_eq!(postman["project"], dir_s.as_str());
    assert_eq!(postman["enabledKnown"], false);
    let (_, there) = a
        .call("GET", &format!("/plugins?project={}", enc(&dir_s)), None)
        .await;
    let postman = postman_in(&there);
    assert_eq!(postman["scope"], "local");
    assert_eq!(postman["enabledKnown"], true);
    assert_eq!(postman["enabled"], true);
    assert_eq!(postman["projectEnabled"], true);
    // Turned off there, in its folder.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/enabled",
            Some(
                json!({ "plugin": "postman@claude-plugins-official", "enabled": false,
                         "scope": "local", "project": dir_s }),
            ),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(calls().last().unwrap()["cwd"], dir_s.as_str());
    let (s, v) = a
        .call(
            "POST",
            "/plugins/install",
            Some(json!({ "plugin": "postman@claude-plugins-official", "scope": "project" })),
        )
        .await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "a project scope needs one: {v}"
    );

    // Off, then removed.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/enabled",
            Some(json!({ "plugin": "figma@claude-plugins-official", "enabled": false })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, v) = a.call("GET", "/plugins", None).await;
    let figma = v["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "figma")
        .cloned()
        .unwrap();
    assert_eq!(figma["enabled"], false);
    let (s, v) = a
        .call(
            "POST",
            "/plugins/uninstall",
            Some(json!({ "plugin": "figma@claude-plugins-official" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = a
        .call(
            "POST",
            "/plugins/uninstall",
            Some(json!({ "plugin": "figma@claude-plugins-official" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        v["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not installed"),
        "{v}"
    );

    // Mother Claude's own plugin has its own place; nothing reads as an
    // option.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/uninstall",
            Some(json!({ "plugin": "mother-claude@mother-claude-local" })),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["error"]["code"], "plugin_is_ours");
    let before = calls().len();
    let (s, _) = a
        .call("POST", "/plugins/install", Some(json!({ "plugin": "-y" })))
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    let (s, _) = a
        .call(
            "POST",
            "/plugins/marketplaces",
            Some(json!({ "source": "--scope=project" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(calls().len(), before, "refused before Claude Code ran");

    // A marketplace of one's own, then gone.
    let (s, v) = a
        .call(
            "POST",
            "/plugins/marketplaces",
            Some(json!({ "source": "acme/team-plugins" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, v) = a.call("GET", "/plugins", None).await;
    assert!(v["marketplaces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["name"] == "team-plugins"));
    let (s, v) = a
        .call("DELETE", "/plugins/marketplaces/team-plugins", None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let private = json!({ "source": "https://me:t0ken@git.example.com/team/private.git" });
    ok(&a, "POST", "/plugins/marketplaces", Some(private)).await;
    let told = audit(&a);
    assert!(told.contains("https://git.example.com/team/private.git"));
    assert!(!told.contains("t0ken"), "{told}");
    let (s, _) = a
        .call("DELETE", "/plugins/marketplaces/mother-claude-local", None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // A local script reads, never changes.
    let script = a.st.auth.script_token.clone();
    let (s, _) = a.call_as(&script, "GET", "/plugins", None).await;
    assert_eq!(s, StatusCode::OK);
    let before = calls().len();
    let (s, _) = a
        .call_as(
            &script,
            "POST",
            "/plugins/install",
            Some(json!({ "plugin": "figma@claude-plugins-official" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(calls().len(), before);

    // Nothing ran under another directory than the one the app runs with.
    for c in calls() {
        assert_eq!(
            c["configDir"],
            std::env::var("CLAUDE_CONFIG_DIR").unwrap().as_str(),
            "{c}"
        );
    }

    // Every session it runs reads its plugins again (none run here).
    let (s, v) = a.call("POST", "/plugins/reload", Some(json!({}))).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({ "reloaded": 0, "held": 0, "busy": 0, "failed": 0 })
    );
}

// ─────────────────────────────── the directory ───────────────────────────────

const SLACK: &str = "597f662f-36de-437e-836e-5a81013cbfbe";
const BLENDER: &str = "ant.dir.gh.blender.blender-mcp";
const FILES: &str = "ant.dir.gh.acme.files";

fn directory(kind: &str) -> Value {
    let connector = |id: &str, name: &str, works: &str, remote: Value| {
        json!({"id": id, "name": name, "one_liner": format!("{name} for Claude"),
               "works_with": ["claude", works], "popularity_score": 9000, "remote": remote})
    };
    if kind == "local" {
        return json!({ "servers": [
            {"id": BLENDER, "name": "Blender", "one_liner": "Blender's Python API", "popularity_score": 9875,
             "author": {"name": "Blender Lab", "url": "https://www.blender.org/lab/"},
             "local": {"version": "1.0.1", "size": 5553493, "platforms": [],
                       "repository_url": "https://projects.blender.org/lab/blender_mcp"}},
            {"id": FILES, "name": "Acme Files", "one_liner": "Reads files", "popularity_score": 10,
             "author": {"name": "Acme"},
             "local": {"version": "2.0.0", "size": 100, "platforms": ["darwin", "linux", "win32"],
                       "repository_url": "https://github.com/acme/files"}},
        ]});
    }
    let mut slack = connector(
        SLACK,
        "Slack",
        "claude-code",
        json!({"url": "https://mcp.slack.com/mcp", "is_authless": false}),
    );
    slack["claude_code_copy_text"] = json!(
        "claude mcp add --transport http --client-id 1601.8899 --callback-port 3118 slack-signs-in \
         https://mcp.slack.com/mcp"
    );
    json!({ "servers": [
        slack,
        connector("dd", "Datadog", "claude-code", json!({"is_authless": true, "url_options": [
            {"url": "https://mcp.datadoghq.com/mcp", "label": "US1"},
            {"url": "https://mcp.us3.datadoghq.com/mcp", "label": "US3"}]})),
        connector("sf", "Snowflake down", "claude-code", json!({"is_authless": false,
            "url_regex": "^https://[a-z0-9.-]+\\.snowflakecomputing\\.com/",
            "required_fields": [{"field": "url", "source_url": "https://docs.snowflake.com/a"},
                {"field": "custom_oauth_client_id", "required": true},
                {"field": "custom_oauth_client_secret"}]})),
        connector("at", "Airtable", "claude-api", json!({"url": "https://mcp.airtable.com/mcp"})),
        connector("no", "Denied", "claude-code", json!({"url": "https://mcp.denied.example/mcp"})),
        connector("wt", "Waits", "claude-code", json!({"url": "https://mcp.waits.example/mcp"})),
    ]})
}

fn sha256(bytes: &[u8]) -> String {
    mother_claude_lib::claude::secrets::sha256_hex(bytes)
}

/// Stands in for Anthropic's directory: its address.
async fn stand_in() -> String {
    use axum::extract::Query;
    use std::collections::HashMap;
    let app = axum::Router::new().route(
        "/directory/servers",
        axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
            axum::Json(directory(&q["type"]))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn app_with_a_directory() -> App {
    let a = app().await;
    let base = stand_in().await;
    a.st.plugin_directory.use_base(&format!("{base}/directory"));
    a
}

/// A call that has to work: its answer.
async fn ok(a: &App, method: &str, path: &str, body: Option<Value>) -> Value {
    let (s, v) = a.call(method, path, body).await;
    assert_eq!(s, StatusCode::OK, "{method} {path}: {v}");
    v
}

/// A call that has to be refused, and with what code.
async fn no(a: &App, method: &str, path: &str, body: Option<Value>) -> String {
    let (s, v) = a.call(method, path, body).await;
    assert!(s.is_client_error(), "{method} {path}: {s} {v}");
    v["error"]["code"].as_str().unwrap_or_default().to_string()
}

fn last_argv() -> String {
    let argv = calls().last().unwrap()["argv"].clone();
    let words: Vec<&str> = argv
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    words.join(" ")
}

#[cfg(unix)]
#[tokio::test]
async fn connectors_are_found_added_signed_in_and_removed() {
    let _one = alone().await;
    let a = app_with_a_directory().await;

    // What the person asked for: found here, though no marketplace has it.
    let v = ok(&a, "GET", "/plugins/available?q=blender", None).await;
    assert_eq!(v["plugins"][0]["name"], "Blender");
    assert_eq!(v["plugins"][0]["kind"], "extension");
    assert_eq!(v["directory"], "read");
    assert_eq!(
        v["kinds"],
        json!({"plugin": 0, "connector": 0, "extension": 1})
    );
    let v = ok(&a, "GET", "/plugins/available?kind=connector", None).await;
    assert_eq!(
        (v["total"].clone(), v["catalog"].clone()),
        (json!(6), json!(11))
    );

    // One with an OAuth client of its own, for every session.
    let v = ok(&a, "GET", &format!("/plugins/directory/{SLACK}"), None).await;
    assert_eq!(v["connector"]["host"], "mcp.slack.com");
    let v = ok(
        &a,
        "POST",
        "/plugins/connectors",
        Some(json!({"id": SLACK})),
    )
    .await;
    assert_eq!(
        v,
        json!({"name": "slack-signs-in", "title": "Slack", "signsIn": true})
    );
    assert_eq!(
        last_argv(),
        "mcp add --transport http --scope user --client-id 1601.8899 --callback-port 3118 \
         slack-signs-in https://mcp.slack.com/mcp"
    );
    let v = ok(&a, "GET", "/plugins", None).await;
    assert_eq!(
        v["connectors"],
        json!([{"name": "slack-signs-in", "scope": "user", "host": "mcp.slack.com",
                "entry": SLACK, "title": "Slack", "signsIn": true}])
    );
    let code = no(
        &a,
        "POST",
        "/plugins/connectors",
        Some(json!({"id": SLACK})),
    )
    .await;
    assert_eq!(code, "connector_exists");

    // One of several addresses, for one project and only this person.
    let project = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(project.path()).unwrap();
    let dir = dir.to_string_lossy().into_owned();
    let datadog = |url: &str| json!({"id": "dd", "url": url, "scope": "local", "project": dir});
    let us3 = "https://mcp.us3.datadoghq.com/mcp";
    let elsewhere = Some(datadog("https://evil.example.com/mcp"));
    let before = calls().len();
    let code = no(&a, "POST", "/plugins/connectors", elsewhere).await;
    assert_eq!((code.as_str(), calls().len()), ("invalid_address", before));
    ok(&a, "POST", "/plugins/connectors", Some(datadog(us3))).await;
    assert_eq!(calls().last().unwrap()["cwd"], dir.as_str());
    let v = ok(&a, "GET", &format!("/plugins?project={}", enc(&dir)), None).await;
    assert_eq!(v["connectors"][0]["name"], "datadog");
    assert_eq!(v["connectors"][0]["scope"], "local");

    // One's own address and OAuth client; its secret is no argument.
    let own = json!({"id": "sf", "url": "https://org.snowflakecomputing.com/api/mcp",
                     "clientId": "me", "clientSecret": "s3cret"});
    let missing = Some(json!({"id": "sf", "url": own["url"]}));
    assert_eq!(
        no(&a, "POST", "/plugins/connectors", missing).await,
        "invalid_client"
    );
    ok(&a, "POST", "/plugins/connectors", Some(own)).await;
    assert_eq!(
        last_argv(),
        "mcp add --transport http --scope user --client-id me --client-secret snowflake-down \
         https://org.snowflakecomputing.com/api/mcp"
    );
    assert_eq!(calls().last().unwrap()["secret"], sha256(b"s3cret"));

    // Only for the Claude apps, or in no directory.
    for (id, why) in [
        ("at", "connector_elsewhere"),
        ("zz", "connector_not_found"),
        (BLENDER, "invalid_connector"),
    ] {
        assert_eq!(
            no(&a, "POST", "/plugins/connectors", Some(json!({ "id": id }))).await,
            why
        );
    }

    // How they stand.
    let check = |name: &str| Some(json!({ "name": name }));
    let v = ok(
        &a,
        "POST",
        "/plugins/connectors/check",
        check("slack-signs-in"),
    )
    .await;
    assert_eq!(v, json!({"status": "needsSignIn"}));
    let v = ok(
        &a,
        "POST",
        "/plugins/connectors/check",
        check("snowflake-down"),
    )
    .await;
    assert_eq!(
        v,
        json!({"status": "failed", "issue": "ECONNREFUSED: nobody is there"})
    );

    // Signed in, in a terminal nobody sees; the page's address to copy.
    let v = ok(
        &a,
        "POST",
        "/plugins/connectors/sign-in",
        check("slack-signs-in"),
    )
    .await;
    assert_eq!(
        (v["name"].clone(), v["state"].clone()),
        (json!("slack-signs-in"), json!("starting"))
    );
    let v = until(&a, "done").await;
    assert_eq!(
        v["link"],
        "https://auth.example.com/authorize?state=slack-signs-in"
    );
    let v = ok(
        &a,
        "POST",
        "/plugins/connectors/check",
        check("slack-signs-in"),
    )
    .await;
    assert_eq!(v["status"], "connected");

    // Refused by the service; then one nobody finishes, which is stopped.
    for name in ["denied", "waits"] {
        let id = if name == "denied" { "no" } else { "wt" };
        ok(&a, "POST", "/plugins/connectors", Some(json!({ "id": id }))).await;
    }
    // (The fake knows by the name; the real one by the service.)
    let json_at = config().join(".claude.json");
    let mut c: Value = serde_json::from_slice(&std::fs::read(&json_at).unwrap()).unwrap();
    for name in ["denied", "waits"] {
        let v = c["mcpServers"][name].take();
        c["mcpServers"][format!("x-{name}")] = v;
    }
    std::fs::write(&json_at, c.to_string()).unwrap();
    ok(&a, "POST", "/plugins/connectors/sign-in", check("x-denied")).await;
    let v = until(&a, "failed").await;
    assert_eq!(v["error"], "OAuth error: access_denied - no thanks");
    ok(&a, "POST", "/plugins/connectors/sign-in", check("x-waits")).await;
    until(&a, "waiting").await;
    let code = no(&a, "POST", "/plugins/connectors/sign-in", check("x-denied")).await;
    assert_eq!(code, "sign_in_running");
    let v = ok(&a, "DELETE", "/plugins/connectors/sign-in", None).await;
    assert_eq!(v["signIn"]["state"], "stopped");

    // Gone, where it was.
    let gone = json!({"name": "datadog", "scope": "local", "project": dir});
    ok(&a, "POST", "/plugins/connectors/remove", Some(gone)).await;
    assert_eq!(last_argv(), "mcp remove --scope local datadog");
    let v = ok(&a, "GET", &format!("/plugins?project={}", enc(&dir)), None).await;
    assert!(!v["connectors"].to_string().contains("datadog"), "{v}");
    let option = no(&a, "POST", "/plugins/connectors/remove", check("--all")).await;
    assert_eq!(option, "invalid_connector");

    // Nobody but the desktop, and nothing of it in the audit.
    let script = a.st.auth.script_token.clone();
    let before = calls().len();
    for (method, path) in [
        ("POST", "/plugins/connectors"),
        ("POST", "/plugins/connectors/remove"),
        ("POST", "/plugins/connectors/sign-in"),
        ("GET", "/plugins/connectors/sign-in"),
    ] {
        let body = (method != "GET").then(|| json!({ "id": SLACK, "name": "x" }));
        let (s, v) = a.call_as(&script, method, path, body).await;
        assert_eq!(s, StatusCode::FORBIDDEN, "{method} {path}: {v}");
    }
    assert_eq!(calls().len(), before);
    let told = audit(&a);
    assert!(told.contains("plugins.connector.add"), "{told}");
    for never in ["s3cret", "snowflakecomputing", dir.as_str()] {
        assert!(!told.contains(never), "{never}: {told}");
    }
}

/// One name is one server: a program of the person's own keeps its name, and
/// a project's connector is not called as one that is on everywhere.
#[cfg(unix)]
#[tokio::test]
async fn a_connector_gets_a_name_nobody_has() {
    let _one = alone().await;
    let a = app_with_a_directory().await;
    let mine = json!({"mcpServers": {"datadog": {"command": "my-datadog", "args": []}}});
    std::fs::create_dir_all(config()).unwrap();
    std::fs::write(config().join(".claude.json"), mine.to_string()).unwrap();
    let us1 = json!({"id": "dd", "url": "https://mcp.datadoghq.com/mcp"});
    let v = ok(&a, "POST", "/plugins/connectors", Some(us1.clone())).await;
    assert_eq!(v["name"], "datadog-2");

    let project = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(project.path()).unwrap();
    let mut there = us1;
    there["scope"] = json!("project");
    there["project"] = json!(dir);
    let v = ok(&a, "POST", "/plugins/connectors", Some(there)).await;
    assert_eq!(v["name"], "datadog-3");
    std::fs::remove_dir_all(&dir).unwrap();
    let gone = json!({"name": "datadog-3", "scope": "project", "project": dir});
    let code = no(&a, "POST", "/plugins/connectors/remove", Some(gone)).await;
    assert_eq!(code, "project_gone");
    let kept = std::fs::read_to_string(config().join(".claude.json")).unwrap();
    assert!(kept.contains("my-datadog"), "{kept}");
}

/// Everything the audit has.
fn audit(a: &App) -> String {
    let files = std::fs::read_dir(&a.data).unwrap().flatten();
    files
        .filter(|e| e.file_name().to_string_lossy().contains("audit"))
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect()
}

/// Wait until the sign-in is in `state`.
async fn until(a: &App, state: &str) -> Value {
    for _ in 0..200 {
        let v = ok(a, "GET", "/plugins/connectors/sign-in", None).await["signIn"].take();
        if v["state"] == state {
            return v;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let v = ok(a, "GET", "/plugins/connectors/sign-in", None).await;
    panic!("never {state}: {v}");
}
