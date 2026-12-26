//! Claude Code's plugins managed from Mother Claude (docs/PLUGINS.md):
//! reading what is installed, the marketplaces and the catalog, and the
//! desktop's changes — each one `claude plugin …` run by the FAKE `claude`
//! (`tests/fixtures/fake-claude.py`, selected with `MOTHER_CLAUDE_CLI`),
//! whose plugin state is one file in the temp directory
//! (`FAKE_PLUGINS_STATE`). Nothing touches `~/.claude`: the real CLI never
//! runs, but in the one test that says so (`live`), by hand and in a
//! configuration of its own.
// The fake is a Unix script; `live` runs everywhere.
#![cfg_attr(not(unix), allow(dead_code))]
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
        #[cfg(unix)]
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
            "PUT" => c.put(url),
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

    async fn send_file(&self, query: &str, bytes: Vec<u8>) -> (StatusCode, Value) {
        let url = format!("{}/api/plugins/extensions/file{query}", self.base);
        let r = reqwest::Client::new()
            .post(url)
            .bearer_auth(&self.st.auth.token)
            .body(bytes)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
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

#[cfg(unix)]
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

/// An `.mcpb` of *Acme Files* in this version (1.0.0: of something else the
/// same repository publishes).
fn bundle(version: &str) -> Vec<u8> {
    use std::io::Write as _;
    let (name, title, maker) = match version {
        "1.0.0" => ("@acme/clock", "Clock", "Someone"),
        _ => ("@acme/files", "Acme Files", "Acme"),
    };
    let manifest = json!({
        "manifest_version": "0.3", "name": name, "display_name": title,
        "version": version, "description": "Reads files", "author": {"name": maker},
        "server": {"type": "node", "entry_point": "server/index.js", "mcp_config": {
            "command": "node",
            "args": ["${__dirname}/server/index.js", "--root", "${user_config.root}"],
            "env": {"API_KEY": "${user_config.api_key}"}}},
        "tools": [{"name": "read_file", "description": "Reads one"}],
        "compatibility": {"runtimes": {"node": ">=30"}},
        "user_config": {
            "root": {"type": "directory", "title": "Folder", "default": "${HOME}/Documents"},
            "api_key": {"type": "string", "title": "API key", "sensitive": true, "required": true}}
    });
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    for (name, text) in [
        ("manifest.json", manifest.to_string()),
        ("server/index.js", format!("// {version}")),
    ] {
        z.start_file(name, o).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn sha256(bytes: &[u8]) -> String {
    mother_claude_lib::claude::secrets::sha256_hex(bytes)
}

/// Stands in for Anthropic's directory and for GitHub: its address.
async fn stand_in() -> String {
    use axum::extract::{Path, Query};
    use axum::response::{IntoResponse as _, Redirect};
    use std::collections::HashMap;
    let release = |v: &str, sha: String| {
        json!({"tag_name": format!("v{v}"), "assets": [
            {"name": "files.mcpb", "size": 700, "digest": format!("sha256:{sha}")},
            {"name": "files.zip", "size": 1}]})
    };
    let releases = json!([
        release("3.0.0", sha256(b"something else")),
        release("2.1.0", sha256(&bundle("2.1.0"))),
        release("2.0.0", sha256(&bundle("2.0.0"))),
        release("1.0.0", sha256(&bundle("1.0.0"))),
    ]);
    let app = axum::Router::new()
        .route(
            "/directory/servers",
            axum::routing::get(|Query(q): Query<HashMap<String, String>>| async move {
                axum::Json(directory(&q["type"]))
            }),
        )
        .route(
            "/repos/acme/files/releases",
            axum::routing::get(move || async move { axum::Json(releases) }),
        )
        // As GitHub does it: the file is somewhere else.
        .route(
            "/acme/files/releases/download/{tag}/files.mcpb",
            axum::routing::get(|Path(tag): Path<String>| async move {
                Redirect::temporary(&format!("/assets/{tag}")).into_response()
            }),
        )
        .route(
            "/assets/{tag}",
            axum::routing::get(|Path(tag): Path<String>| async move {
                bundle(tag.trim_start_matches('v'))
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
    let claude_app = a.data.with_file_name("Claude Extensions");
    a.st.extensions.reads.use_these(&base, &claude_app);
    a.st.machines
        .resources
        .use_programs(vec![mother_claude_lib::machines::resources::Program {
            name: "node".into(),
            label: "Node.js".into(),
            version: Some("24.18.0".into()),
            running: None,
        }]);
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
        ("POST", "/plugins/extensions"),
        ("POST", "/plugins/extensions/read"),
        ("POST", "/plugins/extensions/file"),
        ("GET", "/plugins/extensions/files"),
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

#[cfg(unix)]
#[tokio::test]
async fn a_desktop_extension_becomes_a_plugin_with_its_settings() {
    let _one = alone().await;
    let a = app_with_a_directory().await;
    let files = a.data.join("extensions/plugins/files");
    let read = |p: &str| std::fs::read_to_string(files.join(p)).unwrap_or_default();

    // Its developers publish it: the version the directory lists is marked.
    let v = ok(&a, "GET", &format!("/plugins/directory/{FILES}"), None).await;
    assert_eq!(v["extension"]["onGithub"], true);
    assert_eq!(v["extension"]["here"], Value::Null);
    let v = ok(
        &a,
        "GET",
        &format!("/plugins/directory/{FILES}/releases"),
        None,
    )
    .await;
    let tags: Vec<(&str, bool)> = v["releases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["tag"].as_str().unwrap(), r["listed"] == true))
        .collect();
    assert_eq!(
        tags,
        [
            ("v3.0.0", false),
            ("v2.1.0", false),
            ("v2.0.0", true),
            ("v1.0.0", false)
        ]
    );

    let github =
        |tag: &str| Some(json!({"from": "github", "id": FILES, "tag": tag, "file": "files.mcpb"}));
    // Not the file GitHub describes; none it names.
    assert_eq!(
        no(&a, "POST", "/plugins/extensions/read", github("v3.0.0")).await,
        "github_unreachable"
    );
    assert_eq!(
        no(&a, "POST", "/plugins/extensions/read", github("../x")).await,
        "release_not_found"
    );

    // Something else of the same repository is noticed.
    let other = ok(&a, "POST", "/plugins/extensions/read", github("v1.0.0")).await;
    assert_eq!(
        (other["title"].clone(), other["unlike"].clone()),
        (json!("Clock"), json!("Acme Files"))
    );

    // Shown before anything of it is added.
    let seen = ok(&a, "POST", "/plugins/extensions/read", github("v2.0.0")).await;
    assert_eq!(
        (seen["title"].clone(), seen["unlike"].clone()),
        (json!("Acme Files"), Value::Null)
    );
    assert_eq!(seen["line"], "node server/index.js --root <Folder>");
    assert_eq!(seen["tools"][0]["name"], "read_file");
    assert_eq!(seen["settings"][1]["secret"], false);
    assert_eq!(
        seen["need"],
        json!({"name": "node", "label": "Node.js", "wants": ">=30",
        "here": true, "version": "24.18.0", "enough": false})
    );
    assert_eq!(seen["replaces"], Value::Null);
    assert!(!files.exists());
    let id = seen["read"].as_str().unwrap();

    // What is missing is said, and nothing is written.
    let before = calls().len();
    let code = no(&a, "POST", "/plugins/extensions", Some(json!({"read": id}))).await;
    assert_eq!(code, "invalid_extension");
    let shared =
        json!({"read": id, "scope": "project", "project": a.data, "settings": {"api_key": "k"}});
    assert_eq!(
        no(&a, "POST", "/plugins/extensions", Some(shared)).await,
        "invalid_extension"
    );
    assert!(!files.exists());
    assert!(
        calls()[before..].iter().all(|c| c["argv"][1] == "list"),
        "nothing changed"
    );

    // Claude Code does not take the secret: nothing stays, nor is it shown.
    let refused = json!({"read": id, "settings": {"api_key": "refuse-s3cret"}});
    let (s, v) = a.call("POST", "/plugins/extensions", Some(refused)).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    assert_eq!(v["error"]["message"], "The store did not take …");
    assert!(!files.exists());
    let v = ok(&a, "GET", "/plugins", None).await;
    assert_eq!(v["installed"], json!([]));
    assert!(!v.to_string().contains("mother-claude-extensions"), "{v}");

    // Added: a plugin of Mother Claude's own marketplace, its secret with
    // Claude Code and nowhere else.
    let settings = json!({"api_key": "s3cret-1", "root": "/work"});
    let v = ok(
        &a,
        "POST",
        "/plugins/extensions",
        Some(json!({"read": id, "settings": settings})),
    )
    .await;
    assert_eq!(v["plugin"], "files@mother-claude-extensions");
    assert_eq!(v["check"], json!({"status": "connected"}));
    let plugin: Value = serde_json::from_str(&read(".claude-plugin/plugin.json")).unwrap();
    assert_eq!(
        plugin["mcpServers"]["server"],
        json!({"command": "node", "args": ["${CLAUDE_PLUGIN_ROOT}/bundle/server/index.js", "--root", "/work"],
               "env": {"API_KEY": "${user_config.api_key}"}})
    );
    assert_eq!(read("bundle/server/index.js"), "// 2.0.0");
    let state = std::fs::read_to_string(setup()).unwrap();
    let state: Value = serde_json::from_str(&state).unwrap();
    assert_eq!(
        state["options"]["files@mother-claude-extensions"]["api_key"],
        "s3cret-1"
    );
    assert!(
        !state["calls"].to_string().contains("s3cret-1"),
        "never an argument"
    );
    let kept = std::fs::read_to_string(a.data.join("extensions/extensions.json")).unwrap();
    assert!(!kept.contains("s3cret") && !plugin.to_string().contains("s3cret"));
    assert_eq!(
        no(&a, "POST", "/plugins/extensions", Some(json!({"read": id}))).await,
        "read_gone"
    );

    // Shown for what it is, and its marketplace as ours.
    let v = ok(&a, "GET", "/plugins", None).await;
    assert_eq!(
        v["installed"][0]["extension"],
        json!({"title": "Acme Files", "version": "2.0.0",
        "publisher": "Acme", "entry": FILES})
    );
    let ours = v["marketplaces"].as_array().unwrap().iter();
    assert!(ours
        .clone()
        .any(|m| m["name"] == "mother-claude-extensions" && m["ours"] == true));
    let v = ok(&a, "GET", "/plugins/available?q=acme", None).await;
    assert_eq!(v["total"], 1, "not offered a second time as a plugin: {v}");
    let code = no(
        &a,
        "DELETE",
        "/plugins/marketplaces/mother-claude-extensions",
        None,
    )
    .await;
    assert_eq!(code, "plugin_is_ours");

    // Its settings: the secret is only said to be there, and stays when it is
    // not given again.
    let v = ok(&a, "GET", "/plugins/extensions/files", None).await;
    assert_eq!(
        (v["values"].clone(), v["secrets"].clone()),
        (json!({"root": "/work"}), json!(["api_key"]))
    );
    assert!(!v.to_string().contains("s3cret"));
    let change = |v: Value| Some(json!({ "settings": v }));
    let v = ok(&a, "PUT", "/plugins/extensions/files", change(json!({}))).await;
    assert_eq!(v["check"]["status"], "connected");
    assert!(
        read(".claude-plugin/plugin.json").contains("/Documents"),
        "its default again"
    );
    // Claude Code does not take it: all of it stays as it was.
    let list = || std::fs::read_to_string(a.data.join("extensions/extensions.json")).unwrap();
    let was = (read(".claude-plugin/plugin.json"), list());
    let refused = change(json!({"api_key": "refuse-s3cret", "root": "/elsewhere"}));
    let code = no(&a, "PUT", "/plugins/extensions/files", refused).await;
    assert_eq!(code, "plugin_cli_failed");
    assert_eq!((read(".claude-plugin/plugin.json"), list()), was);
    ok(
        &a,
        "PUT",
        "/plugins/extensions/files",
        change(json!({"api_key": "s3cret-2"})),
    )
    .await;
    let state: Value = serde_json::from_str(&std::fs::read_to_string(setup()).unwrap()).unwrap();
    assert_eq!(
        state["options"]["files@mother-claude-extensions"]["api_key"],
        "s3cret-2"
    );

    // A newer version in its place, with the settings it had.
    let seen = ok(&a, "POST", "/plugins/extensions/read", github("v2.1.0")).await;
    assert_eq!(
        seen["replaces"],
        json!({"name": "files", "version": "2.0.0"})
    );
    let update = json!({"read": seen["read"], "settings": {"root": "/other"}});
    let v = ok(&a, "POST", "/plugins/extensions", Some(update)).await;
    assert_eq!(v["version"], "2.1.0");
    let verbs: Vec<String> = calls()
        .iter()
        .map(|c| c["argv"][1].as_str().unwrap().to_string())
        .collect();
    assert_eq!(verbs.iter().filter(|v| *v == "install").count(), 2);
    assert_eq!(verbs.iter().filter(|v| *v == "update").count(), 1);
    assert_eq!(read("bundle/server/index.js"), "// 2.1.0");

    // A file the person chose; one that is none.
    let (s, v) = a.send_file(&format!("?id={FILES}"), bundle("2.2.0")).await;
    assert_eq!(
        (s, v["from"].clone()),
        (StatusCode::OK, json!("file")),
        "{v}"
    );
    assert_eq!(v["replaces"]["version"], "2.1.0");
    let drop = format!("/plugins/extensions/read/{}", v["read"].as_str().unwrap());
    ok(&a, "DELETE", &drop, None).await;
    let (s, v) = a
        .send_file(&format!("?id={BLENDER}"), bundle("1.0.0"))
        .await;
    assert_eq!(
        (s, v["unlike"].clone()),
        (StatusCode::OK, json!("Blender")),
        "{v}"
    );
    let (s, v) = a.send_file("", b"no zip".to_vec()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");

    // Removed: its files and the marketplace go with the last of it.
    let gone = json!({"plugin": "files@mother-claude-extensions"});
    ok(&a, "POST", "/plugins/uninstall", Some(gone)).await;
    assert!(!files.exists());
    let v = ok(&a, "GET", "/plugins", None).await;
    assert!(!v.to_string().contains("mother-claude-extensions"), "{v}");
}

#[cfg(unix)]
#[tokio::test]
async fn an_extension_comes_from_the_claude_app_and_a_failure_undoes_itself() {
    let _one = alone().await;
    let a = app_with_a_directory().await;
    let id = |v: &Value| v["read"].as_str().unwrap().to_string();
    let from_app = || Some(json!({"from": "claudeApp", "id": BLENDER}));
    let v = ok(&a, "GET", &format!("/plugins/directory/{BLENDER}"), None).await;
    assert_eq!(v["extension"]["inApp"], Value::Null);
    assert_eq!(v["extension"]["onGithub"], false);
    assert_eq!(
        v["extension"]["appPage"],
        "https://claude.ai/desktop/directory/ant.dir.gh.blender.blender-mcp"
    );
    assert_eq!(
        no(&a, "POST", "/plugins/extensions/read", from_app()).await,
        "invalid_extension"
    );

    // The person installs it there: its folder is found and copied.
    let folder = a.data.with_file_name("Claude Extensions").join(BLENDER);
    std::fs::create_dir_all(folder.join("server")).unwrap();
    let manifest = |name: &str| {
        json!({"manifest_version": "0.4", "name": name, "version": "1.0.1",
               "server": {"type": "uv", "entry_point": "server/main.py"}})
    };
    let write = |name: &str| {
        std::fs::write(folder.join("manifest.json"), manifest(name).to_string()).unwrap()
    };
    write("broken");
    std::fs::write(folder.join("server/main.py"), "print()").unwrap();
    let v = ok(&a, "GET", &format!("/plugins/directory/{BLENDER}"), None).await;
    assert_eq!(v["extension"]["inApp"], "1.0.1");

    // Claude Code refuses it: nothing stays, and it can be tried again.
    let seen = ok(&a, "POST", "/plugins/extensions/read", from_app()).await;
    assert_eq!(
        (seen["from"].clone(), seen["downloads"].clone()),
        (json!("claudeApp"), json!(true))
    );
    let plugins = a.data.join("extensions/plugins");
    for _ in 0..2 {
        let code = no(
            &a,
            "POST",
            "/plugins/extensions",
            Some(json!({"read": id(&seen)})),
        )
        .await;
        assert_eq!(code, "plugin_cli_failed");
        assert!(!plugins.join("broken").exists());
    }
    let records = std::fs::read_to_string(a.data.join("extensions/extensions.json")).unwrap();
    assert!(!records.contains("broken"), "{records}");

    write("blender-mcp");
    let seen = ok(&a, "POST", "/plugins/extensions/read", from_app()).await;
    ok(
        &a,
        "POST",
        "/plugins/extensions",
        Some(json!({"read": id(&seen)})),
    )
    .await;
    let v = ok(&a, "GET", "/plugins", None).await;
    assert_eq!(
        v["installed"][0]["id"],
        "blender-mcp@mother-claude-extensions"
    );
    assert_eq!(v["installed"][0]["mcpServers"][0]["program"], "uv");
    assert_eq!(v["installed"][0]["extension"]["entry"], BLENDER);
    let v = ok(&a, "GET", &format!("/plugins/directory/{BLENDER}"), None).await;
    assert_eq!(
        v["extension"]["here"],
        json!({"name": "blender-mcp", "version": "1.0.1"})
    );
    assert!(
        folder.join("server/main.py").exists(),
        "the Claude app keeps its own"
    );

    // For a project too, only for this person: the same files, once.
    let project = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(project.path()).unwrap();
    let there = json!({"name": "blender-mcp", "scope": "local", "project": dir});
    ok(&a, "POST", "/plugins/extensions", Some(there)).await;
    let gone = |scope: Value| {
        let mut v = json!({"plugin": "blender-mcp@mother-claude-extensions"});
        v.as_object_mut()
            .unwrap()
            .extend(scope.as_object().unwrap().clone());
        Some(v)
    };
    ok(&a, "POST", "/plugins/uninstall", gone(json!({}))).await;
    assert!(
        plugins.join("blender-mcp").exists(),
        "the project still has it"
    );
    let local = json!({"scope": "local", "project": dir});
    ok(&a, "POST", "/plugins/uninstall", gone(local)).await;
    assert!(!plugins.join("blender-mcp").exists());
}

/// One that is on for a project only: Claude Code keeps its secrets, and
/// answers for them, in that project's folder alone.
#[cfg(unix)]
#[tokio::test]
async fn an_extension_of_one_project_keeps_its_secret_there() {
    let _one = alone().await;
    let a = app_with_a_directory().await;
    let project = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(project.path()).unwrap();
    let file = json!({"from": "github", "id": FILES, "tag": "v2.0.0", "file": "files.mcpb"});
    let seen = ok(&a, "POST", "/plugins/extensions/read", Some(file)).await;
    let add = json!({"read": seen["read"], "scope": "local", "project": dir,
                     "settings": {"api_key": "s3cret-1"}});
    let v = ok(&a, "POST", "/plugins/extensions", Some(add)).await;
    assert_eq!(v["check"], json!({"status": "connected"}));

    let v = ok(&a, "GET", "/plugins/extensions/files", None).await;
    assert_eq!(
        (v["installed"].clone(), v["secrets"].clone()),
        (json!(true), json!(["api_key"]))
    );
    let again = json!({"settings": {"api_key": "s3cret-2", "root": "/work"}});
    let v = ok(&a, "PUT", "/plugins/extensions/files", Some(again)).await;
    assert_eq!(v["check"]["status"], "connected");
    let state: Value = serde_json::from_str(&std::fs::read_to_string(setup()).unwrap()).unwrap();
    let options = &state["options"]["files@mother-claude-extensions"];
    assert_eq!(options, &json!({"api_key": "s3cret-2"}));
    let asked = calls();
    let mut asked = asked.iter().filter(|c| c["argv"][1] == "configure");
    assert!(asked.all(|c| c["cwd"] == dir.to_string_lossy().as_ref()));

    // The project is deleted: Claude Code takes it away only in its folder,
    // and an empty one in its place will do.
    let gone =
        json!({"plugin": "files@mother-claude-extensions", "scope": "local", "project": dir});
    std::fs::remove_dir_all(&dir).unwrap();
    let before = calls().len();
    let code = no(&a, "POST", "/plugins/uninstall", Some(gone.clone())).await;
    assert_eq!((code.as_str(), calls().len()), ("project_gone", before));
    std::fs::create_dir_all(&dir).unwrap();
    ok(&a, "POST", "/plugins/uninstall", Some(gone)).await;
    assert!(!a.data.join("extensions/plugins/files").exists());
}

/// A service with accounts, as small as one can be: it gives everybody who
/// comes to its page a token, and answers who has it. Its address.
async fn service_with_accounts() -> String {
    use axum::extract::Query;
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::response::{IntoResponse, Redirect, Response};
    use axum::routing::{get, post};
    use axum::Json;
    use std::collections::HashMap;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let own = json!({"resource": format!("{base}/mcp"), "authorization_servers": [base]});
    let server = json!({
        "issuer": base, "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"), "registration_endpoint": format!("{base}/register"),
        "response_types_supported": ["code"], "code_challenge_methods_supported": ["S256"],
        "grant_types_supported": ["authorization_code"],
        "token_endpoint_auth_methods_supported": ["none"]
    });
    let who = format!("Bearer resource_metadata=\"{base}/.well-known/oauth-protected-resource\"");
    let mcp = move |headers: HeaderMap, Json(m): Json<Value>| async move {
        if headers.get(header::AUTHORIZATION).map(|a| a.as_bytes()) != Some(b"Bearer good") {
            let ask = [(header::WWW_AUTHENTICATE, who)];
            return (StatusCode::UNAUTHORIZED, ask).into_response();
        }
        if m["id"].is_null() {
            return StatusCode::ACCEPTED.into_response();
        }
        let result = match m["method"].as_str() {
            Some("initialize") => json!({"protocolVersion": m["params"]["protocolVersion"],
                "capabilities": {"tools": {}}, "serverInfo": {"name": "t", "version": "1"}}),
            _ => json!({"tools": []}),
        };
        Json(json!({"jsonrpc": "2.0", "id": m["id"], "result": result})).into_response()
    };
    let authorize = |Query(q): Query<HashMap<String, String>>| async move {
        let back = format!("{}?code=abc&state={}", q["redirect_uri"], enc(&q["state"]));
        Redirect::to(&back).into_response()
    };
    let register = |Json(mut m): Json<Value>| async move {
        m["client_id"] = json!("client-1");
        (StatusCode::CREATED, Json(m)).into_response()
    };
    let token = || async { Json(json!({"access_token": "good", "token_type": "Bearer"})) };
    let said = move |v: Value| move || async move { Json(v) };
    let app = axum::Router::new()
        .route("/mcp", post(mcp))
        .route(
            "/.well-known/oauth-protected-resource",
            get(said(own.clone())),
        )
        .route("/.well-known/oauth-protected-resource/mcp", get(said(own)))
        .route("/.well-known/oauth-authorization-server", get(said(server)))
        .route("/authorize", get(authorize))
        .route("/register", post(register))
        .route("/token", post(token))
        .fallback(|| async {
            Response::builder()
                .status(404)
                .body(axum::body::Body::empty())
                .unwrap()
        });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

/// The entry Claude Code makes in a Mac's Keychain for a configuration of its
/// own: gone with the test.
struct Keychain(String);

impl Drop for Keychain {
    fn drop(&mut self) {
        if cfg!(target_os = "macos") {
            let _ = std::process::Command::new("/usr/bin/security")
                .args(["delete-generic-password", "-s", &self.0])
                .output();
        }
    }
}

/// `claude mcp login` as it is today: its page is read from the terminal, and
/// its end is noticed. No browser opens (`BROWSER=true` for this process).
async fn signs_in_with_the_real_claude_code(a: &App, config: &std::path::Path) {
    let base = service_with_accounts().await;
    let at = config.join(".claude.json");
    let mut c: Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    c["mcpServers"]["own"] = json!({"type": "http", "url": format!("{base}/mcp")});
    std::fs::write(&at, c.to_string()).unwrap();
    let _keychain = Keychain(format!(
        "Claude Code-credentials-{}",
        &sha256(config.to_string_lossy().as_bytes())[..8]
    ));
    let which = json!({"name": "own"});
    let v = ok(a, "POST", "/plugins/connectors/check", Some(which.clone())).await;
    assert_eq!(v["status"], "needsSignIn", "{v}");
    ok(
        a,
        "POST",
        "/plugins/connectors/sign-in",
        Some(which.clone()),
    )
    .await;
    let v = until(a, "waiting").await;
    println!("its page: {}", v["link"]);
    // The person signs in in the browser.
    let page = reqwest::get(v["link"].as_str().unwrap()).await.unwrap();
    println!("the page ends with {}", page.status());
    let v = until(a, "done").await;
    println!("signed in: {v}");
    let v = ok(a, "POST", "/plugins/connectors/check", Some(which.clone())).await;
    assert_eq!(v["status"], "connected", "{v}");
    // Another one, that nobody finishes.
    ok(
        a,
        "POST",
        "/plugins/connectors/sign-in",
        Some(which.clone()),
    )
    .await;
    until(a, "waiting").await;
    let v = ok(a, "DELETE", "/plugins/connectors/sign-in", None).await;
    assert_eq!(v["signIn"]["state"], "stopped");
    ok(a, "POST", "/plugins/connectors/remove", Some(which)).await;
}

/// The real Claude Code in a configuration of its own, Anthropic's directory
/// and GitHub as they are today: what was asked for is found, an extension
/// from GitHub starts, a connector without an account answers, and nothing of
/// either is left. No message goes to Claude.
///
/// By hand: `cargo test --test plugins -- --ignored live --nocapture`
#[tokio::test]
#[ignore = "runs the real `claude`, and asks Anthropic's directory, GitHub and a service"]
async fn live_an_extension_and_a_connector_work_in_claude_code() {
    let dir = kept::tempdir().unwrap();
    let dir = dunce::canonicalize(dir.path()).unwrap();
    let (config, project) = (dir.join("config"), dir.join("project"));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    // As Claude Code writes a trusted folder on each system.
    let mut trusted = serde_json::Map::new();
    let key = project.to_string_lossy().replace('\\', "/");
    trusted.insert(key, json!({"hasTrustDialogAccepted": true}));
    let settings = json!({"hasCompletedOnboarding": true, "projects": trusted});
    std::fs::write(config.join(".claude.json"), settings.to_string()).unwrap();
    std::env::set_var("MOTHER_CLAUDE_CLI", "claude");
    std::env::set_var("CLAUDE_CONFIG_DIR", &config);
    std::env::set_var("BROWSER", "true");
    let a = app_with(config.clone()).await;
    signs_in_with_the_real_claude_code(&a, &config).await;
    a.st.plugin_directory.enable_for_real();
    a.st.extensions.reads.enable_for_real();
    a.st.machines.resources.enable_for_real();

    let v = ok(&a, "GET", "/plugins/available?q=blender", None).await;
    println!("blender: {} in all; first: {}", v["total"], v["plugins"][0]);
    assert_eq!(v["plugins"][0]["name"], "Blender");
    let v = ok(&a, "GET", "/plugins/available?q=", None).await;
    println!("everything: {} {}", v["catalog"], v["kinds"]);
    assert!(v["kinds"]["connector"].as_u64().unwrap() > 1000);
    assert!(v["kinds"]["extension"].as_u64().unwrap() > 100);
    let v = ok(&a, "GET", &format!("/plugins/directory/{BLENDER}"), None).await;
    println!("Blender: {}", v["extension"]);

    // An extension of plain Node.js without settings.
    let id = "ant.dir.gh.ondata.ckan-mcp-server";
    let v = ok(
        &a,
        "GET",
        &format!("/plugins/directory/{id}/releases"),
        None,
    )
    .await;
    let r = &v["releases"][0];
    println!("newest on GitHub: {r}");
    let source =
        json!({"from": "github", "id": id, "tag": r["tag"], "file": r["files"][0]["name"]});
    let seen = ok(&a, "POST", "/plugins/extensions/read", Some(source)).await;
    println!(
        "{} {} runs {} needs {}",
        seen["title"], seen["version"], seen["line"], seen["need"]
    );
    let add = json!({"read": seen["read"], "settings": {}});
    let v = ok(&a, "POST", "/plugins/extensions", Some(add)).await;
    println!("added: {v}");
    assert_eq!(v["check"]["status"], "connected");
    let plugin = v["plugin"].clone();
    let v = ok(&a, "GET", "/plugins", None).await;
    let mine = v["installed"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == plugin);
    println!("installed: {}", mine.expect("installed"));
    ok(
        &a,
        "POST",
        "/plugins/uninstall",
        Some(json!({"plugin": plugin})),
    )
    .await;
    let left = std::fs::read_dir(a.data.join("extensions/plugins"))
        .unwrap()
        .count();
    assert_eq!(left, 0, "its files went with it");

    // A service that asks for no account.
    let v = ok(
        &a,
        "GET",
        "/plugins/available?q=excalidraw&kind=connector",
        None,
    )
    .await;
    let add = json!({"id": v["plugins"][0]["id"]});
    let v = ok(&a, "POST", "/plugins/connectors", Some(add)).await;
    println!("connector: {v}");
    let which = json!({"name": v["name"]});
    let v = ok(&a, "POST", "/plugins/connectors/check", Some(which.clone())).await;
    println!("it answers: {v}");
    assert_eq!(v["status"], "connected");
    ok(&a, "POST", "/plugins/connectors/remove", Some(which)).await;
    let v = ok(&a, "GET", "/plugins", None).await;
    assert_eq!(
        (
            v["connectors"].clone(),
            v["installed"].to_string().contains("ckan")
        ),
        (json!([]), false)
    );
}
