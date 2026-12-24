//! The Claude HTTP bridge.
//!
//! A programmatic HTTP surface over Claude on this machine — conversations,
//! turns, live event streams, steering, interruption, tool-approval callbacks,
//! image and document input, and a direct Messages API path — modelled on the
//! Codex HTTP bridge so a client written for that service can be repointed here
//! with only a base URL change.
//!
//! ## Two backends, one surface
//!
//! * **Agent SDK** (`/threads`, `/turns`, `/run`, `/requests`) — a real Claude
//!   Code conversation with file access, bash, MCP servers and human-in-the-loop
//!   tool approval, driven through the long-lived Node host in [`host`].
//! * **Messages API** (`/messages`, `/files`) — `api.anthropic.com` directly,
//!   for the model-level features the Agent SDK does not expose: the Files API,
//!   programmatic tool calling, server tools, and coordinate-safe vision. Needs
//!   an API key, so it is off unless one is configured.
//!
//! ## Where it listens
//!
//! Mounted at `/v1` on the main server (so it inherits TLS on LAN binds), and —
//! unless disabled — additionally on its own loopback-only port, where the same
//! routes are served at both `/` and `/v1`. That port is the ergonomic one: it
//! is what `http://127.0.0.1:5612/threads` talks to.
//!
//! ## Several API servers
//!
//! That is the **main** API server. Others can be added, each with its own
//! loopback port, defaults (one account only, if asked), conversation that
//! unaddressed messages join, token policy and started gate
//! ([`servers`], docs/ACCOUNTS.md §13.5). Every server is also reachable
//! through the main ones: `/servers/<id>/` and `/servers/<id>/v1/` on the
//! main API port, `/servers/<id>/v1/` on the main app port (a token always),
//! each with the target server's rules while the port a request arrived on
//! decides whether a tunnel points at it. Conversations are one store, served
//! by one Node host.

pub mod assets;
pub mod claude_api;
pub mod control;
pub mod error;
pub mod events;
pub mod host;
pub mod inputs;
pub mod messages;
pub mod openapi;
pub mod ops;
pub mod routes;
pub mod servers;

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::response::IntoResponse;
use axum::routing::{any, delete, get, post};
use axum::Router;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::RwLock;

use crate::state::AppState;
use host::RuntimeHost;
use messages::MessagesClient;
use ops::OperationRegistry;
pub use servers::{ApiServer, Mount, MountPolicy, MAIN_ID};

/// Default loopback port for the dedicated bridge listener.
pub const DEFAULT_BRIDGE_PORT: u16 = 5612;

/// Largest accepted request body. Matches the Messages API's own 32 MB cap, so
/// an inline image that Anthropic would accept is never rejected by us first.
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

/// How long `POST /threads/{id}/run` waits for a turn before handing back a
/// 504 and leaving the operation running for polling or replay.
pub const RUN_TIMEOUT_SECS: u64 = 1800;

/// Bridge configuration, all from the environment.
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    /// Serve the bridge at all. `MOTHER_CLAUDE_BRIDGE=0` turns it off.
    pub enabled: bool,
    /// Dedicated loopback port, or `None` to only serve `/v1` on the main port.
    pub port: Option<u16>,
    /// Who may call the dedicated loopback port without a token
    /// (`MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN`, see [`TokenPolicy`]).
    ///
    /// **Clients on this machine, by default**, so `curl
    /// http://127.0.0.1:5612/capabilities` works with no setup — the point of
    /// a local bridge is that local tools can simply call it. The `/v1` mount
    /// on the main, LAN-reachable server always requires a token regardless
    /// of this setting.
    pub token: TokenPolicy,
    /// Anthropic API key for the direct Messages API path, if one is available.
    pub api_key: Option<String>,
    /// Browser origins allowed to call the bridge. **Empty means any origin**,
    /// so a page you are developing can call the bridge without ceremony;
    /// naming even one origin switches to strict allowlisting.
    pub allowed_origins: Vec<String>,
}

impl BridgeConfig {
    /// Whether a browser `Origin` may call the bridge, given the `Host` it
    /// addressed.
    ///
    /// With no allowlist configured this is open: any page may call the bridge,
    /// which is what makes "fetch from the site I am building" work without
    /// setup. Naming any origin in `MOTHER_CLAUDE_BRIDGE_ORIGINS` turns it into
    /// a strict allowlist — plus same-origin, so the bundled reference and
    /// console keep working on whichever listener and scheme served them.
    ///
    /// Neither header can be forged by a page: the browser sets `Origin`, and
    /// `Host` describes the server being addressed.
    pub fn origin_allowed(&self, origin: &str, host: Option<&str>) -> bool {
        if self.allowed_origins.is_empty() {
            return true;
        }
        if self.allowed_origins.iter().any(|o| o == origin) {
            return true;
        }
        let Some(host) = host else { return false };
        let origin_host = origin
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(origin);
        origin_host == host
    }
}

/// Who may call the dedicated loopback port without a token
/// (`MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN`). Whatever it says, the `/v1` mount on
/// the main, LAN-reachable server always requires one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenPolicy {
    /// `1`, or any value not listed below: every API route needs a token.
    Required,
    /// The default — unset, `0`, `false`, `off` or `no`: no token for a client
    /// on this machine. A request through a proxy or tunnel needs one, and
    /// while a detected tunnel points at the port, every request does.
    Local,
    /// `never`, or the API screen's "Open to tunnels" switch: no token for
    /// anyone who reaches the port, through a tunnel too — an explicit opt-in
    /// that publishes the API to whoever finds the tunnel's URL. Dangerous actions stay with callers provably on this
    /// machine; while a tunnel points at the port no tokenless request is (a
    /// raw TCP tunnel adds no headers and lets its caller name a loopback
    /// `Host`), so then only a token holder has them.
    Never,
}

impl TokenPolicy {
    /// Read a `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN` value. Anything not
    /// recognised requires the token, so a typo can never open the port.
    pub fn parse(value: Option<&str>) -> Self {
        let Some(value) = value else {
            return Self::Local;
        };
        match value.trim().to_ascii_lowercase().as_str() {
            "never" => Self::Never,
            "0" | "false" | "off" | "no" => Self::Local,
            _ => Self::Required,
        }
    }

    /// Every API route needs a token.
    pub fn requires_token(self) -> bool {
        self == Self::Required
    }

    /// This policy with the port closed to tokenless tunnels again: what the
    /// API screen's "open to tunnels" switch means when it is off.
    pub fn closed(self) -> Self {
        match self {
            Self::Never => Self::Local,
            other => other,
        }
    }
}

fn env_flag(name: &str, default: bool) -> bool {
    match std::env::var(name) {
        Ok(v) => {
            let v = v.trim().to_ascii_lowercase();
            !(v == "0" || v == "false" || v == "off" || v == "no")
        }
        Err(_) => default,
    }
}

impl BridgeConfig {
    pub fn from_env() -> Self {
        let port = match std::env::var("MOTHER_CLAUDE_BRIDGE_PORT") {
            Ok(v) => match v.trim().parse::<u16>() {
                // An explicit 0 means "no dedicated port".
                Ok(0) => None,
                Ok(p) => Some(p),
                Err(_) => Some(DEFAULT_BRIDGE_PORT),
            },
            Err(_) => Some(DEFAULT_BRIDGE_PORT),
        };
        Self {
            enabled: env_flag("MOTHER_CLAUDE_BRIDGE", true),
            port,
            token: TokenPolicy::parse(
                std::env::var("MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN")
                    .ok()
                    .as_deref(),
            ),
            api_key: std::env::var("ANTHROPIC_API_KEY")
                .ok()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty()),
            allowed_origins: std::env::var("MOTHER_CLAUDE_BRIDGE_ORIGINS")
                .unwrap_or_default()
                .split(',')
                .map(|o| o.trim().trim_end_matches('/').to_string())
                .filter(|o| !o.is_empty())
                .collect(),
        }
    }

    #[cfg(test)]
    pub fn for_test() -> Self {
        Self {
            enabled: true,
            port: None,
            token: TokenPolicy::Required,
            api_key: None,
            allowed_origins: Vec::new(),
        }
    }
}

/// A conversation the bridge knows about.
///
/// The Agent SDK has no notion of an "empty conversation": no transcript exists
/// until the first turn runs, so — exactly as the Codex bridge does — a created
/// thread lives here in memory until then, and does not survive a restart.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub struct ThreadRecord {
    pub thread_id: String,
    pub cwd: String,
    pub created_at: i64,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: String,
    pub title: Option<String>,
    /// False until the first turn has run and a transcript exists on disk.
    pub persisted: bool,
    /// The turn currently running, if any.
    pub active_turn: Option<String>,
    /// The Claude account it runs under (docs/ACCOUNTS.md §5.5). Left out
    /// for the Default's, so with only the Default every answer is what it
    /// was before accounts: absent means `default`.
    #[serde(skip_serializing_if = "is_default_account")]
    pub account: String,
    /// The API server that made it or last resumed it (docs/ACCOUNTS.md
    /// §13.5). Left out for the main one, so with only the main server every
    /// answer is what it was before: absent means `main`.
    #[serde(skip_serializing_if = "is_main_server")]
    pub server: String,
}

fn is_default_account(account: &str) -> bool {
    account == crate::claude::accounts::DEFAULT_ID
}

fn is_main_server(server: &str) -> bool {
    server == MAIN_ID
}

/// Everything the bridge owns, hung off [`crate::state::Inner`].
#[derive(Debug)]
pub struct BridgeState {
    pub config: BridgeConfig,
    pub ops: OperationRegistry,
    pub host: RuntimeHost,
    pub messages: MessagesClient,
    threads: RwLock<HashMap<String, ThreadRecord>>,
    /// The API servers, the main one first (docs/ACCOUNTS.md §13.5): each
    /// with its listener, defaults, active conversation, token policy and
    /// started gate.
    pub servers: servers::Servers,
    /// Each live conversation's account, for sync lookups (session rows).
    accounts: std::sync::Mutex<HashMap<String, String>>,
    /// The options each live conversation was opened with in the host (its
    /// account's environment left out): switching its account opens it
    /// again with them (docs/ACCOUNTS.md §15.1).
    options: std::sync::Mutex<HashMap<String, Value>>,
    /// The Claude API's conversations and clients (docs/CLAUDE-API.md).
    pub api: claude_api::store::Store,
}

impl BridgeState {
    /// The bridge with only its main server (nothing read or written).
    pub fn new(config: BridgeConfig) -> Self {
        Self::load(config, None)
    }

    /// The bridge with the API servers saved in `data_dir`
    /// (`api-servers.json`) besides the main one.
    pub fn load(config: BridgeConfig, data_dir: Option<&std::path::Path>) -> Self {
        let messages = MessagesClient::new(config.api_key.clone());
        let main = ApiServer::new(
            MAIN_ID,
            servers::MAIN_NAME,
            config.port,
            control::BridgeDefaults::default(),
            config.token,
        );
        let servers = servers::Servers::load(main, data_dir, config.token);
        Self {
            config,
            ops: OperationRegistry::default(),
            host: RuntimeHost::new(),
            messages,
            threads: RwLock::new(HashMap::new()),
            servers,
            accounts: std::sync::Mutex::new(HashMap::new()),
            options: std::sync::Mutex::new(HashMap::new()),
            api: claude_api::store::Store::new(data_dir),
        }
    }

    /// The main API server: the one there always was.
    pub fn main(&self) -> Arc<ApiServer> {
        self.servers.main()
    }

    /// An API server by id.
    pub fn server(&self, id: &str) -> Option<Arc<ApiServer>> {
        self.servers.get(id)
    }

    /// The account a live conversation runs under (sync).
    pub fn account_of(&self, id: &str) -> Option<String> {
        self.accounts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// The main server's token policy for its current (or last) run: the
    /// configured one (`MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN`) until the API
    /// screen starts it with the "open to tunnels" switch set either way.
    pub fn token_policy(&self) -> TokenPolicy {
        self.main().token_policy()
    }

    /// Whether the main server is serving.
    pub async fn is_running(&self) -> bool {
        self.main().is_running()
    }

    /// The main server's defaults in force.
    pub async fn defaults(&self) -> control::BridgeDefaults {
        self.main().defaults()
    }

    pub async fn update_defaults<F: FnOnce(&mut control::BridgeDefaults)>(&self, f: F) {
        self.main().update_defaults(f);
    }

    /// Remember the conversation the main server's unaddressed messages join.
    pub async fn set_active_thread(&self, thread_id: Option<String>) {
        self.main().set_active_thread(thread_id);
    }

    /// Every port of every API server — configured or bound — for tunnel
    /// detection.
    pub fn server_ports(&self) -> Vec<u16> {
        let mut out: Vec<u16> = Vec::new();
        for server in self.servers.all() {
            for port in server.ports() {
                if !out.contains(&port) {
                    out.push(port);
                }
            }
        }
        out
    }

    /// The API server that listens (or would) on `port`.
    pub fn server_for_port(&self, port: u16) -> Option<Arc<ApiServer>> {
        self.servers
            .all()
            .into_iter()
            .find(|s| s.ports().contains(&port))
    }

    pub async fn insert_thread(&self, record: ThreadRecord) {
        self.accounts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(record.thread_id.clone(), record.account.clone());
        self.threads
            .write()
            .await
            .insert(record.thread_id.clone(), record);
    }

    pub async fn thread(&self, id: &str) -> Option<ThreadRecord> {
        self.threads.read().await.get(id).cloned()
    }

    pub async fn threads(&self) -> Vec<ThreadRecord> {
        let mut out: Vec<ThreadRecord> = self.threads.read().await.values().cloned().collect();
        out.sort_by_key(|t| std::cmp::Reverse(t.created_at));
        out
    }

    /// Record that a turn started (or finished, with `None`).
    pub async fn set_active_turn(&self, id: &str, turn: Option<String>) {
        if let Some(record) = self.threads.write().await.get_mut(id) {
            if turn.is_some() {
                record.persisted = true;
            }
            record.active_turn = turn;
        }
    }

    pub async fn update_thread<F: FnOnce(&mut ThreadRecord)>(&self, id: &str, f: F) {
        if let Some(record) = self.threads.write().await.get_mut(id) {
            f(record);
        }
    }

    /// The conversations of a removed server now show as the main one's.
    pub(crate) async fn reassign_threads(&self, from: &str, to: &str) {
        for record in self.threads.write().await.values_mut() {
            if record.server == from {
                record.server = to.to_string();
            }
        }
    }

    /// Drop a conversation the host has closed. If it was the one unaddressed
    /// messages joined on any server, stop pointing at it — the next message
    /// should open a fresh conversation rather than fail against a dead id.
    pub async fn forget_thread(&self, id: &str) {
        self.take_thread(id).await;
        self.options
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        for server in self.servers.all() {
            server.forget_active(id);
        }
    }

    /// Take a conversation out of the live ones while its account is
    /// switched (the host closed it; it opens again under the same id): the
    /// API servers keep pointing at it, and what it was opened with stays.
    pub(crate) async fn take_thread(&self, id: &str) -> Option<ThreadRecord> {
        self.accounts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.threads.write().await.remove(id)
    }

    /// Remember what a conversation was opened with in the host, its
    /// account's environment left out (that is the account's, never kept
    /// here).
    pub(crate) fn remember_options(&self, id: &str, options: &Value) {
        let mut options = options.clone();
        if let Some(o) = options.as_object_mut() {
            o.remove("env");
        }
        self.options
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), options);
    }

    /// What a live conversation was opened with (no environment).
    pub(crate) fn options_of(&self, id: &str) -> Option<Value> {
        self.options
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    /// Bridge conversations as owned-session metadata for the registry.
    ///
    /// Without this a conversation created through the API disappears from the
    /// dashboard on the next monitor sweep — the synthetic row `mark_owned`
    /// inserted is replaced by a rebuild that has never heard of it, because it
    /// has no transcript until its first turn.
    pub async fn live_sessions(&self) -> Vec<crate::claude::OwnedSessionMeta> {
        self.threads
            .read()
            .await
            .values()
            .map(|t| crate::claude::OwnedSessionMeta {
                id: t.thread_id.clone(),
                cwd: t.cwd.clone(),
                started_at: t.created_at,
            })
            .collect()
    }
}

/// Conversations deleted from disk (docs/ACCOUNTS.md §14.3): no API server
/// joins one any more or names one as its default; an added server's saved
/// defaults are written again without it.
pub async fn forget_deleted(state: &AppState, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    let _admin = state.bridge.servers.admin.lock().await;
    let mut save = false;
    for server in state.bridge.servers.all() {
        for id in ids {
            save |= server.forget_conversation(id);
        }
    }
    if save {
        if let Err(e) = state.bridge.servers.save() {
            tracing::warn!(error = %e.message, "could not save the API servers after a delete");
        }
    }
}

/// End a bridge conversation from outside the bridge's own routes — the
/// dashboard's Stop button, which would otherwise report success while the
/// conversation carried on (there is no `ControlRegistry` handle for it).
pub async fn close_thread(state: &AppState, thread_id: &str) -> bool {
    if state.bridge.thread(thread_id).await.is_none() {
        return false;
    }
    let result = state
        .bridge
        .host
        .call_if_running(
            state,
            "session.close",
            serde_json::json!({ "sessionId": thread_id }),
            std::time::Duration::from_secs(30),
        )
        .await;
    if let Err(e) = result {
        tracing::warn!(error = %e, thread_id, "could not close a bridge conversation");
    }
    state.bridge.forget_thread(thread_id).await;
    state.unmark_owned(thread_id).await;
    true
}

/// Close a conversation in the host for an account switch
/// (docs/ACCOUNTS.md §15.1). `Ok(true)`: its stream is still to end — the
/// host reports that with a `session` frame, and only then may the same id
/// be opened again (the host forgets a conversation by id when its stream
/// ends); `Ok(false)`: nothing was open there.
pub(crate) async fn close_for_switch(
    state: &AppState,
    thread_id: &str,
) -> error::BridgeResult<bool> {
    match state
        .bridge
        .host
        .call_if_running(
            state,
            "session.close",
            serde_json::json!({ "sessionId": thread_id }),
            std::time::Duration::from_secs(30),
        )
        .await
    {
        Ok(v) => Ok(v.get("alreadyClosed").and_then(Value::as_bool) != Some(true)),
        Err(e) if e.code == "runtime_unavailable" => Ok(false),
        Err(e) => Err(e),
    }
}

/// Open a conversation closed for an account switch again, under the same id,
/// with `account`'s environment and the options it was opened with — its
/// model, effort, permission mode and title as the record has them now.
/// `resume`: it has a transcript to go on from (else it opens as it was
/// opened, a fork that has not run yet forking again). It is then live, and
/// the account's, as before.
pub(crate) async fn reopen_thread(
    state: &AppState,
    record: &ThreadRecord,
    options: Option<Value>,
    account: &str,
    env: &crate::claude::accounts::AccountEnv,
    resume: bool,
) -> error::BridgeResult<()> {
    use serde_json::json;
    let mut options = match options {
        Some(o) if o.is_object() => o,
        // Opened before its options were kept: what a resume from disk gets.
        _ => {
            let mut o = json!({ "includePartialMessages": true });
            if let Some(server) = state.bridge.server(&record.server) {
                let d = server.defaults();
                if let Some(t) = d.thinking {
                    o["thinking"] = json!(t);
                }
                if let Some(a) = d.system_prompt_append {
                    o["systemPromptAppend"] = json!(a);
                }
                if let Some(s) = d.setting_sources {
                    o["settingSources"] = json!(s);
                }
            }
            o
        }
    };
    let id = record.thread_id.as_str();
    if let Some(o) = options.as_object_mut() {
        o.insert("cwd".into(), json!(record.cwd));
        o.insert("permissionMode".into(), json!(record.permission_mode));
        for (key, value) in [("model", &record.model), ("effort", &record.effort)] {
            match value {
                Some(v) => o.insert(key.into(), json!(v)),
                None => o.remove(key),
            };
        }
        if let Some(title) = &record.title {
            o.insert("title".into(), json!(title));
        }
        if resume {
            o.insert("resume".into(), json!(id));
            o.remove("forkSession");
        }
        o.remove("env");
        if !env.is_inherit() {
            o.insert("env".into(), json!(env.overrides()));
        }
    }
    state
        .bridge
        .host
        .call(
            state,
            "session.create",
            json!({ "sessionId": id, "options": options }),
            host::CREATE_TIMEOUT,
        )
        .await?;
    state.bridge.remember_options(id, &options);
    state
        .bridge
        .insert_thread(ThreadRecord {
            account: account.to_string(),
            active_turn: None,
            ..record.clone()
        })
        .await;
    state.mark_owned(id, &record.cwd, record.created_at).await;
    Ok(())
}

/// Send a dashboard instruction to a bridge conversation by starting a turn.
///
/// Bridge conversations are marked owned so they appear in the dashboard, but
/// they are driven through the host rather than a `ControlRegistry` stdin pipe,
/// so the dashboard's normal inject path has nothing to write to.
pub async fn send_message(
    state: &AppState,
    thread_id: &str,
    text: &str,
) -> error::BridgeResult<()> {
    // A conversation of the Claude API is its client's: a turn from here
    // would add an exchange the client never sees (docs/CLAUDE-API.md).
    if state.bridge.api.with(thread_id, |_| ()).is_some() {
        return Err(error::BridgeError::conflict(
            "claude_api_conversation",
            "This is a conversation of the Claude API: its HTTP client sends its messages. Its \
             transcript can be read.",
        )
        .with("thread_id", thread_id.to_string()));
    }
    routes::turns::begin_turn(
        state,
        thread_id,
        &routes::turns::TurnBody {
            input: serde_json::Value::String(text.to_string()),
            priority: None,
        },
    )
    .await
    .map(|_| ())
}

/// The main server's routes under a fixed token policy, root-mounted, with
/// no port to watch for tunnels: the `/v1` mount on the main app port
/// passes [`TokenPolicy::Required`], because that listener is reachable from
/// the LAN. Documentation, the OpenAPI document, the JS client and the example
/// page are public either way — they are static assets and reveal no token.
pub fn router(state: AppState, token: TokenPolicy) -> Router<AppState> {
    mount_routes(state, Mount::new(MAIN_ID, Some(token), None))
}

/// The bridge's routes for one entry point: the server, token policy and
/// arrival port `mount` names.
pub fn mount_routes(state: AppState, mount: Mount) -> Router<AppState> {
    routes(state).layer(axum::Extension(mount))
}

/// The bridge's routes for whichever server the request's [`Mount`] names:
/// an entry point puts one in the extensions — without one, the main server
/// with a token always (fail closed).
fn routes(state: AppState) -> Router<AppState> {
    // Discovery stays available whether or not the bridge has been started —
    // "is it running?" has to be answerable when the answer is no.
    let meta = Router::new()
        .route("/health", get(routes::meta::health))
        .route("/capabilities", get(routes::meta::capabilities))
        .route("/metadata", get(routes::meta::metadata))
        .route("/models", get(routes::meta::models))
        .route("/models/{model_id}", get(claude_api::extras::model))
        .route("/auth", get(routes::meta::auth))
        .route("/auth/login", post(routes::meta::auth_login));

    // Everything that can spend tokens or touch the filesystem is gated on the
    // request's server having been started from the app.
    let api = Router::new()
        .route(
            "/threads",
            get(routes::threads::list).post(routes::threads::create),
        )
        .route(
            "/threads/{thread_id}",
            get(routes::threads::read).delete(routes::threads::close),
        )
        .route(
            "/threads/{thread_id}/messages",
            get(routes::threads::messages),
        )
        .route(
            "/threads/{thread_id}/context",
            get(routes::threads::context),
        )
        .route("/threads/{thread_id}/name", post(routes::threads::rename))
        .route("/threads/{thread_id}/fork", post(routes::threads::fork))
        .route(
            "/threads/{thread_id}/model",
            post(routes::threads::set_model),
        )
        .route(
            "/threads/{thread_id}/permission-mode",
            post(routes::threads::set_permission_mode),
        )
        .route("/threads/{thread_id}/turns", post(routes::turns::start))
        .route("/threads/{thread_id}/run", post(routes::turns::run))
        .route(
            "/threads/{thread_id}/turns/{turn_id}/steer",
            post(routes::turns::steer),
        )
        .route(
            "/threads/{thread_id}/turns/{turn_id}/interrupt",
            post(routes::turns::interrupt),
        )
        .route("/chat", post(routes::turns::chat))
        .route("/operations/{operation_id}", get(routes::turns::operation))
        .route(
            "/operations/{operation_id}/events",
            get(routes::turns::operation_events),
        )
        .route("/events", get(routes::turns::global_events))
        .route("/requests", get(routes::requests::list))
        .route(
            "/requests/{request_id}/respond",
            post(routes::requests::respond),
        )
        // The Claude API (docs/CLAUDE-API.md): Claude Code answers, or the
        // Anthropic API with `messagesBackend: anthropic`.
        .route("/messages", post(claude_api::routes::create))
        .route(
            "/messages/count_tokens",
            post(claude_api::extras::count_tokens),
        )
        .route(
            "/conversations",
            get(claude_api::extras::list_conversations),
        )
        .route(
            "/conversations/{conversation_id}",
            get(claude_api::extras::get_conversation)
                .delete(claude_api::extras::delete_conversation),
        )
        .route(
            "/files",
            get(routes::messages::list_files).post(routes::messages::upload_file),
        )
        .route("/files/{file_id}", delete(routes::messages::delete_file))
        .route(
            "/files/{file_id}/content",
            get(routes::messages::file_content),
        )
        .route_layer(axum::middleware::from_fn(require_started));

    // Authentication runs on every mount: the token is always required on
    // `/v1` of the main app port, and on an API port the tokenless mode
    // applies only to requests genuinely from this machine (design §2.3) —
    // unless the operator opted into `TokenPolicy::Never`.
    let api = meta
        .merge(api)
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_bridge_auth,
        ));

    let public = Router::new()
        .route("/openapi.json", get(routes::meta::openapi))
        // A bare `/docs` must redirect rather than render: the page's assets are
        // relative, so serving it at a path with no trailing slash resolves
        // every one of them a level too high and the reference comes up blank.
        .route("/docs", get(assets::redirect_to_slash))
        .route("/docs/", get(assets::docs_index))
        .route("/docs/{*path}", get(assets::docs_asset))
        .route("/client.mjs", get(assets::client_module))
        .route("/example", get(assets::redirect_to_slash))
        .route("/example/", get(assets::example_index))
        .route("/example/{*path}", get(assets::example_asset));

    api.merge(public)
        // Unknown paths and wrong methods get the same envelope as everything
        // else, so a client never has to parse two error formats.
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        // A request that speaks the Claude API gets that API's errors.
        .layer(axum::middleware::from_fn(claude_api::envelope))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            resolve_mount,
        ))
        .layer(axum::middleware::from_fn_with_state(state, guard_origin))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// Resolve the request's [`Mount`] into its [`MountPolicy`]: the server
/// (`404 server_not_found` once it is gone), its token policy unless the
/// mount fixes one, whether a tunnel points at the port the request arrived
/// on, and the server's defaults.
async fn resolve_mount(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let mount = req
        .extensions()
        .get::<Mount>()
        .cloned()
        .unwrap_or_else(Mount::fail_closed);
    let Some(server) = state.bridge.server(&mount.server) else {
        return servers::server_not_found(&mount.server).into_response();
    };
    let token = mount.token.unwrap_or_else(|| server.token_policy());
    let exposed = match mount.port {
        Some(port) => state.remote.port_exposed(port),
        // No port to go by (a router built without one): a tunnel to any API
        // port counts.
        None => state.remote.bridge_exposed(),
    };
    let defaults = server.defaults();
    req.extensions_mut().insert(MountPolicy {
        server,
        token,
        port: mount.port,
        exposed,
        defaults,
    });
    next.run(req).await
}

/// Refuse work until the request's server has been started from the app.
///
/// Opening Mother Claude does not publish this API; starting it is a deliberate
/// act, because the port can drive Claude with the user's account. Discovery
/// routes stay open so a client can tell "not started" from "not there".
async fn require_started(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let server = req
        .extensions()
        .get::<MountPolicy>()
        .map(|m| m.server.clone());
    if server.as_ref().is_some_and(|s| s.is_running()) {
        return next.run(req).await;
    }
    let message = match server.filter(|s| !s.is_main()) {
        Some(s) => format!(
            "The API server \"{}\" has not been started. Open Mother Claude and start it on \
             the HTTP API page.",
            s.name()
        ),
        None => "The Claude bridge has not been started. Open Mother Claude, choose the \
                 defaults you want on the HTTP API page, and press Start."
            .to_string(),
    };
    error::BridgeError::new(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "bridge_not_started",
        message,
    )
    .into_response()
}

/// Authentication with the bridge's error envelope (design §2.3, §10 B1),
/// under the request's server's key, reach and token policy
/// ([`MountPolicy`], docs/CLAUDE-API.md "Access").
///
/// * A desktop, local-script or paired-device credential always passes where
///   Mother Claude reads one (never on the plain-HTTP network listeners).
/// * **The server's key**, when it has one: every other request carries it
///   (`x-api-key: <key>` or `Authorization: Bearer <key>`), from this machine
///   too. While a tunnel points at the port, its holder is not taken for this
///   machine.
/// * **No key**: on a tokenless mount (an API port with
///   `MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN` unset) a **machine-local** request —
///   loopback peer, exactly one loopback `Host`, no proxy/tunnel headers —
///   passes, whatever its `Origin` (local tools, Postman, Swagger and pages on
///   other websites keep working; dangerous actions still need a local or
///   absent `Origin`).
/// * **From beyond this machine, no key**: on the server's own ports — its
///   network listeners (`access: lan|all`), or the loopback port through a
///   proxy or tunnel when it is reachable from anywhere (`access: all`) — the
///   Claude API's routes answer (its conversations have no tools); the rest
///   needs the key. Never on the app port's `/v1`, which always needs a token.
/// * While tunnel detection sees a tunnel whose upstream is the port the
///   request arrived on, the tokenless mode is off there for the rest
///   (`bridge_exposed_requires_token`): a raw TCP tunnel is invisible to
///   header checks. A tunnel to another server's port changes nothing here.
/// * With [`TokenPolicy::Never`] (*Open to tunnels*) every request passes
///   without a key, from anywhere — but while a tunnel points at the port it
///   arrived on, a tokenless request counts as remote (not `local`, not
///   `on_machine`). Dangerous actions, which an anonymous caller only has when
///   `local`, stay with token holders.
/// * Anything else is `401`.
async fn require_bridge_auth(
    axum::extract::State(state): axum::extract::State<AppState>,
    policy: MountPolicy,
    ctx: crate::server::context::ClientContext,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use crate::server::context::Ingress;
    // A caller that only looks like this machine (a raw TCP tunnel to the
    // port) never has what a local one has.
    let remote_ctx = |ctx: &crate::server::context::ClientContext| {
        let mut remote = ctx.clone();
        remote.local = false;
        remote.on_machine = false;
        remote
    };
    if ctx.principal.is_user() {
        if let Some(id) = ctx.device_id() {
            return run_until_revoked(state, id.to_string(), req, next).await;
        }
        return next.run(req).await;
    }
    if policy.server.has_key() {
        return match claude_api::access::presented(req.headers()) {
            Some(k) if policy.server.key_matches(&k) => {
                if policy.exposed && (ctx.local || ctx.on_machine) {
                    req.extensions_mut().insert(remote_ctx(&ctx));
                }
                next.run(req).await
            }
            Some(_) => error::BridgeError::new(
                axum::http::StatusCode::UNAUTHORIZED,
                "invalid_api_key",
                "That is not this API server's key.",
            )
            .into_response(),
            None => error::BridgeError::new(
                axum::http::StatusCode::UNAUTHORIZED,
                "api_key_required",
                "This API server takes requests with its key: send it as `x-api-key: <key>` or \
                 `Authorization: Bearer <key>`.",
            )
            .into_response(),
        };
    }
    if policy.token == TokenPolicy::Never {
        if policy.exposed && (ctx.local || ctx.on_machine) {
            req.extensions_mut().insert(remote_ctx(&ctx));
        }
        return next.run(req).await;
    }
    let network = ctx.ingress == Ingress::ApiNetwork;
    let dev_proxy =
        crate::server::context::is_local_dev_proxy(ctx.ingress, ctx.peer, req.headers());
    let here = (ctx.on_machine || dev_proxy) && !policy.exposed && !network;
    // The Claude API, from beyond this machine, on the server's own ports.
    let anywhere = claude_api::access::Access::parse(policy.defaults.access.as_deref())
        == claude_api::access::Access::All;
    let reachable = network || (ctx.ingress == Ingress::BridgeLoopback && anywhere && !here);
    if reachable && !policy.require_token() && claude_api::access::is_api_path(req.uri().path()) {
        if ctx.local || ctx.on_machine {
            req.extensions_mut().insert(remote_ctx(&ctx));
        }
        return next.run(req).await;
    }
    if network {
        return error::BridgeError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "api_key_required",
            "From the network, an API server without a key answers the Claude API only. Give \
             it a key in Mother Claude (HTTP API › Access) to use the rest from here.",
        )
        .into_response();
    }
    if !policy.require_token() {
        if policy.exposed {
            return error::BridgeError::new(
                axum::http::StatusCode::UNAUTHORIZED,
                "bridge_exposed_requires_token",
                "A tunnel points at this port, so tokenless access is switched off until it \
                 stops (the Claude API still answers when the server is reachable from \
                 anywhere). Give the server a key in Mother Claude (HTTP API › Access), stop \
                 the tunnel, or send a Mother Claude token as `Authorization: Bearer <token>`.",
            )
            .into_response();
        }
        // A development server or reverse proxy on this machine (all its
        // X-Forwarded-For hops loopback, nothing a tunnel adds) is a local
        // tool too.
        if ctx.on_machine || dev_proxy {
            return next.run(req).await;
        }
        return error::BridgeError::new(
            axum::http::StatusCode::UNAUTHORIZED,
            "tunneled_request_requires_token",
            "This request came through a proxy or tunnel; without a key this server takes \
             requests from this machine only. In Mother Claude (HTTP API › Access) make it \
             reachable from anywhere (the Claude API then answers without a key) or give it a \
             key; or use a paired device's token.",
        )
        .into_response();
    }
    error::BridgeError::unauthorized(
        "This endpoint requires a Mother Claude token or the server's key. Send it as \
         `Authorization: Bearer <token>` (a paired device's token, or the desktop token \
         from this machine).",
    )
    .into_response()
}

fn device_revoked() -> error::BridgeError {
    error::BridgeError::new(
        axum::http::StatusCode::UNAUTHORIZED,
        "device_revoked",
        "This device was unpaired on the Mother Claude desktop app.",
    )
}

/// Serve a paired device's request, but never past the device's revocation:
/// a long-running handler (a run, a chat) answers `401 device_revoked`, and an
/// event stream ends with a terminal `bridge/error` frame. (Revoking already
/// closes the device's WebSockets; this covers `/v1`.)
async fn run_until_revoked(
    state: AppState,
    id: String,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use futures_util::StreamExt as _;

    let response = {
        let state = state.clone();
        let id = id.clone();
        tokio::select! {
            r = next.run(req) => r,
            _ = async move { state.devices.until_revoked(&id).await } => {
                return device_revoked().into_response();
            }
        }
    };
    let streaming = response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|c| c.starts_with("text/event-stream"));
    if !streaming {
        return response;
    }
    let (parts, body) = response.into_parts();
    let revoked: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> =
        Box::pin(async move { state.devices.until_revoked(&id).await });
    let frame = format!(
        "data: {}\n\n",
        serde_json::json!({
            "method": "bridge/error",
            "params": { "status": "failed", "error": device_revoked().body()["error"] },
        })
    );
    let stream = futures_util::stream::unfold(
        (body.into_data_stream(), Some(revoked)),
        move |(mut body, revoked)| {
            let frame = frame.clone();
            async move {
                let mut revoked = revoked?;
                tokio::select! {
                    item = body.next() => item.map(|i| (i, (body, Some(revoked)))),
                    _ = &mut revoked => Some((Ok(axum::body::Bytes::from(frame)), (body, None))),
                }
            }
        },
    );
    axum::response::Response::from_parts(parts, axum::body::Body::from_stream(stream))
}

/// Reject cross-origin browser requests from pages we do not trust.
///
/// CORS alone is not enough. A "simple" cross-origin POST is *sent* even when
/// the response cannot be read, so a page on the open web could fire commands
/// at a tokenless loopback bridge and never need to see the answer. Checking
/// `Origin` server-side is what actually stops that; the JSON content-type
/// requirement is the second lock on the same door.
///
/// A genuinely local request (`ClientContext::local`: this machine, no proxy,
/// and a local or absent `Origin`) always passes — its origin is the desktop
/// webview or a page served from localhost.
async fn guard_origin(
    axum::extract::State(state): axum::extract::State<AppState>,
    ctx: crate::server::context::ClientContext,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if ctx.local {
        return next.run(req).await;
    }
    let origin = req
        .headers()
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let host = req
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    match origin {
        // No Origin header: curl, a native client, or a same-origin navigation.
        None => next.run(req).await,
        Some(origin) if state.bridge.config.origin_allowed(&origin, host.as_deref()) => {
            next.run(req).await
        }
        Some(origin) => error::BridgeError::forbidden(
            "origin_not_allowed",
            format!(
                "Origin {origin} is not allowed. Set MOTHER_CLAUDE_BRIDGE_ORIGINS                  to a comma-separated allowlist to permit it."
            ),
        )
        .with("origin", origin)
        .into_response(),
    }
}

async fn not_found(uri: axum::http::Uri) -> axum::response::Response {
    error::BridgeError::not_found("not_found", format!("No such endpoint: {}", uri.path()))
        .into_response()
}

async fn method_not_allowed(
    method: axum::http::Method,
    uri: axum::http::Uri,
) -> axum::response::Response {
    error::BridgeError::new(
        axum::http::StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        format!("{method} is not supported on {}.", uri.path()),
    )
    .into_response()
}

/// The CORS layer of an API port. It mirrors `origin_allowed`: open unless an
/// allowlist is configured, so a browser app can call the bridge out of the
/// box and a deployment that wants it locked down gets exactly that by naming
/// its origins.
fn api_port_cors(config: &BridgeConfig) -> tower_http::cors::CorsLayer {
    let mut cors = tower_http::cors::CorsLayer::new()
        .allow_methods(tower_http::cors::Any)
        .allow_headers(tower_http::cors::Any)
        .expose_headers([axum::http::HeaderName::from_static("x-operation-id")]);
    if config.allowed_origins.is_empty() {
        cors = cors.allow_origin(tower_http::cors::Any);
    } else {
        for origin in &config.allowed_origins {
            match origin.parse::<axum::http::HeaderValue>() {
                Ok(value) => cors = cors.allow_origin(value),
                Err(_) => tracing::warn!(%origin, "ignoring an unparsable bridge origin"),
            }
        }
    }
    cors
}

/// The main server's dedicated loopback port under a fixed token policy, with
/// no port to watch for tunnels (a tunnel to any API port counts): the same
/// routes at `/` (so `http://127.0.0.1:5612/threads` works) and under `/v1`
/// (so one client base URL works against either listener), and every other
/// server under `/servers/<id>/`. Tests and embedders; the app serves
/// [`server_listener_router`].
pub fn listener_router(state: AppState, token: TokenPolicy) -> Router {
    port_router(state, Mount::new(MAIN_ID, Some(token), None))
}

/// The app an API server's own loopback port serves: its routes at `/` and
/// `/v1` under its own run's token policy, and on the main server's port
/// every server under `/servers/<id>/` and `/servers/<id>/v1/` with that
/// server's rules (docs/ACCOUNTS.md §13.5). `port` is the one bound: a
/// tunnel to it switches its tokenless mode off.
///
/// Loopback only, always: the bridge can drive a coding agent with filesystem
/// write access, and its tokenless mode must never be reachable from the
/// network. LAN clients use the `/v1` mounts on the main (TLS + token) server.
pub fn server_listener_router(state: AppState, server: &str, port: u16) -> Router {
    port_router(state, Mount::new(server, None, Some(port)))
}

fn port_router(state: AppState, mount: Mount) -> Router {
    let cors = api_port_cors(&state.bridge.config);
    let mut app = Router::new()
        .merge(mount_routes(state.clone(), mount.clone()))
        .nest("/v1", mount_routes(state.clone(), mount.clone()));
    if mount.server == MAIN_ID {
        app = app.merge(port_prefixes(state.clone(), mount.port));
    }
    let app = app.layer(cors).with_state(state.clone());
    crate::server::context::layer(app, state, crate::server::context::Ingress::BridgeLoopback)
}

/// An API server's own routes for its listeners beyond this computer
/// (docs/CLAUDE-API.md "Access", [`claude_api::network`]): at `/` and `/v1`,
/// under the server's own rules, with the `ApiNetwork` ingress — never
/// local, no Mother Claude token read (plain HTTP). Never the other servers'
/// `/servers/<id>/` prefixes: a server kept to this computer is not reached
/// through another's network port.
pub fn network_router(state: AppState, server: &str, port: u16) -> Router {
    let cors = api_port_cors(&state.bridge.config);
    let mount = Mount::new(server, None, Some(port));
    let app = Router::new()
        .merge(mount_routes(state.clone(), mount.clone()))
        .nest("/v1", mount_routes(state.clone(), mount))
        .layer(cors)
        .with_state(state.clone());
    crate::server::context::layer(app, state, crate::server::context::Ingress::ApiNetwork)
}

/// `/servers/<id>/…` and `/servers/<id>/v1/…` on the main API port: one
/// tunnel to it reaches every server, each with its own rules — token
/// policy, account, whether it is started — while `port`, the port the
/// request arrived on, decides whether a tunnel points at it.
fn port_prefixes(state: AppState, port: Option<u16>) -> Router<AppState> {
    let inner: Router = Router::new()
        .merge(routes(state.clone()))
        .nest("/v1", routes(state.clone()))
        .with_state(state.clone());
    prefixes(
        state,
        inner,
        None,
        port,
        &[
            "/servers/{server}",
            "/servers/{server}/",
            "/servers/{server}/{*rest}",
        ],
    )
}

/// `/servers/<id>/v1/…` on the main app port (and so on its LAN mount): a
/// token always, as on `/v1` there; the target server's account and started
/// gate. Not on the tunnel listener, which serves no bridge at all.
pub fn app_prefixes(state: AppState) -> Router<AppState> {
    let inner: Router = Router::new()
        .nest("/v1", routes(state.clone()))
        .fallback(not_found)
        .with_state(state.clone());
    prefixes(
        state,
        inner,
        Some(TokenPolicy::Required),
        None,
        &[
            "/servers/{server}/v1",
            "/servers/{server}/v1/",
            "/servers/{server}/v1/{*rest}",
        ],
    )
}

fn prefixes(
    state: AppState,
    inner: Router,
    token: Option<TokenPolicy>,
    port: Option<u16>,
    paths: &[&str],
) -> Router<AppState> {
    let handler = move |req: axum::extract::Request| {
        let (state, inner) = (state.clone(), inner.clone());
        async move { dispatch(state, inner, token, port, req).await }
    };
    paths.iter().fold(Router::new(), |router, path| {
        router.route(path, any(handler.clone()))
    })
}

fn copy_extension<T: Clone + Send + Sync + 'static>(
    from: &axum::http::Extensions,
    to: &mut axum::http::Extensions,
) {
    if let Some(value) = from.get::<T>() {
        to.insert(value.clone());
    }
}

/// Serve a `/servers/<id>/…` request: the rest of its path, on `inner`, for
/// the server `<id>` (`404 server_not_found` when there is none).
async fn dispatch(
    state: AppState,
    mut inner: Router,
    token: Option<TokenPolicy>,
    port: Option<u16>,
    req: axum::extract::Request,
) -> axum::response::Response {
    let (mut parts, body) = req.into_parts();
    let path = parts.uri.path().to_string();
    let rest = path.strip_prefix("/servers/").unwrap_or_default();
    let (id, tail) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if state.bridge.server(id).is_none() {
        return servers::server_not_found(id).into_response();
    }
    let target = match parts.uri.query() {
        Some(query) => format!("{tail}?{query}"),
        None => tail.to_string(),
    };
    let Ok(uri) = target.parse::<axum::http::Uri>() else {
        return error::BridgeError::not_found("not_found", format!("No such endpoint: {path}"))
            .into_response();
    };
    // Fresh extensions: the outer route's path parameters must never reach
    // the inner routes' extractors. What the request carried about its
    // caller goes along, and its original URI (the OpenAPI document names it).
    let mut extensions = axum::http::Extensions::new();
    copy_extension::<crate::server::context::ClientContext>(&parts.extensions, &mut extensions);
    copy_extension::<AppState>(&parts.extensions, &mut extensions);
    copy_extension::<axum::extract::ConnectInfo<std::net::SocketAddr>>(
        &parts.extensions,
        &mut extensions,
    );
    copy_extension::<crate::server::context::Ingress>(&parts.extensions, &mut extensions);
    let original = parts
        .extensions
        .get::<axum::extract::OriginalUri>()
        .cloned()
        .unwrap_or_else(|| axum::extract::OriginalUri(parts.uri.clone()));
    extensions.insert(original);
    extensions.insert(Mount::new(id, token, port));
    parts.uri = uri;
    parts.extensions = extensions;
    let req = axum::extract::Request::from_parts(parts, body);
    if let Err(never) = std::future::poll_fn(|cx| {
        tower::Service::<axum::extract::Request>::poll_ready(&mut inner, cx)
    })
    .await
    {
        match never {}
    }
    match tower::Service::<axum::extract::Request>::call(&mut inner, req).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

/// Find a stored conversation by id, reading `~/.claude` through the adapter.
///
/// Deliberately not a runtime call: "is there such a conversation?" must be
/// answerable without starting a Node process, so that naming a nonexistent id
/// is a 404 about the id rather than a 502 about a runtime that was only
/// spawned to say no.
async fn stored_thread(
    state: &AppState,
    thread_id: &str,
) -> Option<crate::claude::TranscriptSummary> {
    let state = state.clone();
    let id = thread_id.to_string();
    tokio::task::spawn_blocking(move || {
        crate::claude::registry::stored_transcript_in(&state.index, &state.accounts.homes(), &id)
    })
    .await
    .ok()
    .flatten()
}

/// Whether a conversation exists at all — live in the host, or on disk.
///
/// Used before nominating one as the default, so a stale pick fails on the
/// button that made it rather than on the first message sent afterwards.
pub async fn thread_exists(state: &AppState, thread_id: &str) -> bool {
    state.bridge.thread(thread_id).await.is_some()
        || stored_thread(state, thread_id).await.is_some()
}

/// Make sure a conversation is live in the host, resuming it from disk if it
/// is not.
///
/// This is what lets a client name any past conversation — or nominate one as
/// the default before the bridge has ever run it — and simply keep talking.
/// `ctx` is the caller: resuming into a default permission mode that removes
/// the human from the loop (bypassPermissions / dontAsk) is refused for a
/// caller that may not perform dangerous actions (design G1). `account` is
/// the one the caller named, already checked to be the conversation's own
/// ([`crate::claude::summaries::acting_account`]). `mount` is the API server
/// the request came through: its defaults apply, and the conversation is
/// recorded as its.
pub async fn ensure_thread_live(
    state: &AppState,
    ctx: &crate::server::context::ClientContext,
    mount: &MountPolicy,
    thread_id: &str,
    account: Option<&str>,
) -> error::BridgeResult<()> {
    if state.bridge.thread(thread_id).await.is_some() {
        return Ok(());
    }
    let stored = stored_thread(state, thread_id)
        .await
        .ok_or_else(|| error::BridgeError::thread_not_found(thread_id))?;
    // Never resume a session another process still runs (or Mother Claude
    // already drives): two writers on one transcript, and marking it owned
    // would silence its hooks. Silently forking would break a caller that
    // keeps using this id, so say how to fork.
    if routes::threads::takeover(state, thread_id).await? == routes::threads::Takeover::Fork {
        return Err(error::BridgeError::conflict(
            "thread_live_elsewhere",
            "That conversation is running in another window. Fork it with POST /threads \
             {\"resume\": \"<id>\", \"fork\": true} and talk to the fork.",
        )
        .with("thread_id", thread_id.to_string()));
    }

    let defaults = &mount.defaults;
    if crate::claude::owned::is_dangerous_mode(defaults.permission_mode.as_deref())
        && !ctx.may_dangerous()
    {
        return Err(error::BridgeError::forbidden(
            "dangerous_blocked",
            "The bridge's default permission mode skips approvals, so resuming a \
             conversation with it is restricted to local clients.",
        ));
    }
    // Resume where the conversation actually lived. Reopening it somewhere else
    // would silently change which files it can see.
    let cwd = stored
        .cwd
        .clone()
        .or_else(|| defaults.cwd.clone())
        .unwrap_or_else(routes::threads::default_cwd);

    // It continues under the account the caller named, else the one whose
    // directory holds it (one that ran with a token no account holds, under
    // the bridge's).
    let own = crate::claude::summaries::session_account(state, thread_id);
    let account = match account {
        Some(asked) => asked.to_string(),
        None if state.accounts.is_usable(&own) => own,
        None => state.accounts.account_for_bridge(&cwd),
    };
    let env = state
        .accounts
        .env(&account)
        .map_err(routes::threads::account_error)?;
    let mut options = serde_json::json!({
        "cwd": cwd,
        "resume": thread_id,
        "permissionMode": defaults.permission_mode.clone().unwrap_or_else(|| "default".into()),
        "includePartialMessages": true,
    });
    if !env.is_inherit() {
        options["env"] = serde_json::json!(env.overrides());
    }
    for (key, value) in [
        ("model", defaults.model.clone()),
        ("effort", defaults.effort.clone()),
        ("thinking", defaults.thinking.clone()),
        ("systemPromptAppend", defaults.system_prompt_append.clone()),
    ] {
        if let Some(v) = value {
            options[key] = serde_json::json!(v);
        }
    }
    if let Some(sources) = &defaults.setting_sources {
        options["settingSources"] = serde_json::json!(sources);
    }

    state
        .bridge
        .host
        .call(
            state,
            "session.create",
            serde_json::json!({ "sessionId": thread_id, "options": options }),
            host::CREATE_TIMEOUT,
        )
        .await?;
    state.bridge.remember_options(thread_id, &options);

    let record = ThreadRecord {
        thread_id: thread_id.to_string(),
        cwd: cwd.clone(),
        created_at: crate::claude::registry::now_ms(),
        model: defaults.model.clone(),
        effort: defaults.effort.clone(),
        permission_mode: defaults
            .permission_mode
            .clone()
            .unwrap_or_else(|| "default".into()),
        title: stored.title.clone(),
        persisted: true,
        active_turn: None,
        account,
        server: mount.server_id().to_string(),
    };
    state.bridge.insert_thread(record.clone()).await;
    state.mark_owned(thread_id, &cwd, record.created_at).await;
    Ok(())
}

/// The permission mode an approval result switches its session to: the
/// last `setMode` update (destination `session` or `cliArg`) of an allow.
pub fn mode_set_by(result: &Value) -> Option<String> {
    if result.get("behavior").and_then(Value::as_str) != Some("allow") {
        return None;
    }
    result
        .get("updatedPermissions")
        .and_then(Value::as_array)?
        .iter()
        .filter(|u| u.get("type").and_then(Value::as_str) == Some("setMode"))
        .filter(|u| {
            matches!(
                u.get("destination").and_then(Value::as_str),
                None | Some("session") | Some("cliArg")
            )
        })
        .filter_map(|u| u.get("mode").and_then(Value::as_str))
        .map(str::to_string)
        .next_back()
}

/// A conversation now runs in `mode` (the host reported it, or an approval
/// switched it): keep the bridge record, the dashboard's mode note and the
/// summary in step, so the "no unapproved execution" gates see it.
pub async fn note_thread_mode(state: &AppState, thread_id: &str, mode: &str) {
    if mode.is_empty() || mode.len() > 40 {
        return;
    }
    let m = mode.to_string();
    state
        .bridge
        .update_thread(thread_id, move |r| r.permission_mode = m)
        .await;
    state.activity.note_permission_mode(thread_id, mode);
    let m = mode.to_string();
    crate::server::ws::patch_session(state, thread_id, move |s| s.permission_mode = Some(m)).await;
}

/// What `MOTHER_CLAUDE_BRIDGE_AUTOSTART` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autostart {
    /// Unset, `0`, `false`, `off` or `no`: nothing starts at launch.
    Off,
    /// `1`, or any other value but `all`: the main server.
    Main,
    /// `all`: the main server and every saved one, each closed to tunnels.
    All,
}

impl Autostart {
    pub fn parse(value: Option<&str>) -> Self {
        let Some(value) = value else {
            return Self::Off;
        };
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "false" | "off" | "no" => Self::Off,
            "all" => Self::All,
            _ => Self::Main,
        }
    }
}

/// The main server's defaults at an autostart: the account
/// `MOTHER_CLAUDE_BRIDGE_ACCOUNT` names (an id, or a name in any case), and
/// only that one with `MOTHER_CLAUDE_BRIDGE_ACCOUNT_ONLY=1`; how the Claude
/// API groups its clients, `MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY` (one of
/// [`claude_api::store::GROUP_BY`]), so a server its environment starts —
/// a headless one, after every restart — groups them as it was told; and
/// whether what a client deletes goes for good, `deletes`
/// ([`claude_api::purge::DELETE_ENV`]). A name
/// no account has, "only" without an account, or a grouping that is none of
/// those is an error: the API then does not start, rather than run otherwise
/// than asked.
pub fn autostart_defaults(
    state: &AppState,
    account: Option<&str>,
    only: bool,
    group: Option<&str>,
    deletes: bool,
) -> Result<control::BridgeDefaults, String> {
    let mut defaults = control::BridgeDefaults {
        delete_files: deletes,
        ..Default::default()
    };
    if let Some(group) = group.map(str::trim).filter(|g| !g.is_empty()) {
        let group = group.to_ascii_lowercase();
        if !claude_api::store::GROUP_BY.contains(&group.as_str()) {
            return Err(format!(
                "MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY is none of {} ({group:?}), so the API \
                 was not started.",
                claude_api::store::GROUP_BY.join(", ")
            ));
        }
        defaults.group_clients_by = Some(group);
    }
    if let Some(wanted) = account.map(str::trim).filter(|a| !a.is_empty()) {
        let found = state.accounts.get(wanted).map(|a| a.id).or_else(|| {
            state
                .accounts
                .accounts()
                .into_iter()
                .find(|a| a.name.eq_ignore_ascii_case(wanted))
                .map(|a| a.id)
        });
        match found {
            Some(id) => defaults.account = Some(id),
            None => {
                return Err(format!(
                    "MOTHER_CLAUDE_BRIDGE_ACCOUNT names no account ({wanted:?}), so the API was \
                     not started."
                ))
            }
        }
    }
    if only {
        if defaults.account.is_none() {
            return Err(
                "MOTHER_CLAUDE_BRIDGE_ACCOUNT_ONLY=1 needs MOTHER_CLAUDE_BRIDGE_ACCOUNT, \
                        so the API was not started."
                    .to_string(),
            );
        }
        defaults.account_only = true;
    }
    Ok(defaults)
}

/// Start the API at boot when `MOTHER_CLAUDE_BRIDGE_AUTOSTART` asks for it:
/// `1` the main server (with `MOTHER_CLAUDE_BRIDGE_ACCOUNT`,
/// `MOTHER_CLAUDE_BRIDGE_ACCOUNT_ONLY`,
/// `MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY` and
/// `MOTHER_CLAUDE_API_DELETE_FILES`), `all` every saved server too.
///
/// Off by default: the app should not publish these ports just because it
/// opened. The flag exists for headless and CI runs, where there is no one to
/// press the button.
pub async fn autostart(state: AppState) {
    // What clients deleted before Mother Claude stopped.
    claude_api::purge::resume(&state).await;
    if !state.bridge.config.enabled {
        tracing::info!("Claude HTTP bridge disabled (MOTHER_CLAUDE_BRIDGE=0)");
        return;
    }
    let mode = Autostart::parse(
        std::env::var("MOTHER_CLAUDE_BRIDGE_AUTOSTART")
            .ok()
            .as_deref(),
    );
    let account = std::env::var("MOTHER_CLAUDE_BRIDGE_ACCOUNT").ok();
    let only = env_flag("MOTHER_CLAUDE_BRIDGE_ACCOUNT_ONLY", false);
    let group = std::env::var("MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY").ok();
    let deletes = claude_api::purge::from_env();
    autostart_with(
        &state,
        mode,
        account.as_deref(),
        only,
        group.as_deref(),
        deletes,
    )
    .await;
    autostart_saved(&state).await;
}

/// Start the servers the user chose to start whenever Mother Claude opens
/// (docs/CLAUDE-API.md "Start when Mother Claude opens"), each with its
/// saved defaults and closed to tunnels — unless the environment started it
/// already.
pub async fn autostart_saved(state: &AppState) {
    for server in state.bridge.servers.all() {
        if !server.autostart() || server.is_running() {
            continue;
        }
        let started = if server.is_main() {
            control::start_with(state, server.saved(), state.bridge.config.token.closed())
                .await
                .map(|_| ())
        } else {
            control::autostart_server(state, &server).await
        };
        match started {
            Ok(()) => tracing::info!(server = %server.id, "API server started at launch"),
            Err(e) => {
                tracing::error!(error = %e, server = %server.id, "could not start an API server at launch")
            }
        }
    }
}

/// [`autostart`] with its settings given.
pub async fn autostart_with(
    state: &AppState,
    mode: Autostart,
    account: Option<&str>,
    only: bool,
    group: Option<&str>,
    deletes: bool,
) {
    if mode == Autostart::Off {
        return;
    }
    match autostart_defaults(state, account, only, group, deletes) {
        Ok(defaults) => match control::start(state, defaults).await {
            Ok(_) => {
                if let Some(port) = state.bridge.main().port() {
                    println!("  Bridge: http://127.0.0.1:{port}  (autostarted)");
                }
            }
            Err(e) => tracing::error!(error = %e, "could not autostart the Claude bridge"),
        },
        Err(why) => {
            tracing::error!("{why}");
            println!("  Bridge: not autostarted — {why}");
        }
    }
    if mode != Autostart::All {
        return;
    }
    for server in state.bridge.servers.all() {
        if server.is_main() {
            continue;
        }
        match control::autostart_server(state, &server).await {
            Ok(()) => {
                if let Some(port) = server.bound_port() {
                    println!(
                        "  API {}: http://127.0.0.1:{port}  (autostarted)",
                        server.name()
                    );
                }
            }
            Err(e) => {
                tracing::error!(error = %e, server = %server.id, "could not autostart an API server")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MOTHER_CLAUDE_BRIDGE_AUTOSTART`: off unless set, `all` for every
    /// saved server too, any other value the main server — as `1` always was.
    #[test]
    fn autostart_reads_off_one_and_all() {
        assert_eq!(Autostart::parse(None), Autostart::Off);
        for off in ["0", "false", "OFF", " no "] {
            assert_eq!(Autostart::parse(Some(off)), Autostart::Off, "{off:?}");
        }
        for all in ["all", "ALL", " All "] {
            assert_eq!(Autostart::parse(Some(all)), Autostart::All, "{all:?}");
        }
        for main in ["1", "true", "yes", "", "main"] {
            assert_eq!(Autostart::parse(Some(main)), Autostart::Main, "{main:?}");
        }
    }

    /// Env-var parsing is shared by every knob, so pin its edges.
    #[test]
    fn flags_default_on_and_accept_the_usual_off_spellings() {
        let name = "MOTHER_CLAUDE_TEST_FLAG";
        std::env::remove_var(name);
        assert!(env_flag(name, true));
        assert!(!env_flag(name, false));
        for off in ["0", "false", "OFF", "no"] {
            std::env::set_var(name, off);
            assert!(!env_flag(name, true), "{off} should read as off");
        }
        std::env::set_var(name, "1");
        assert!(env_flag(name, false));
        std::env::remove_var(name);
    }

    /// Goal 7: a Default conversation reads as before accounts.
    #[test]
    fn a_default_conversation_names_no_account() {
        let mut record = ThreadRecord {
            thread_id: "t".into(),
            cwd: "/tmp".into(),
            created_at: 1,
            model: None,
            effort: None,
            permission_mode: "default".into(),
            title: None,
            persisted: false,
            active_turn: None,
            account: crate::claude::accounts::DEFAULT_ID.into(),
            server: MAIN_ID.into(),
        };
        let v = serde_json::to_value(&record).unwrap();
        assert!(v.get("account").is_none(), "{v}");
        assert!(
            v.get("server").is_none(),
            "the main server's reads as before: {v}"
        );
        record.account = "acc_0123456789ab".into();
        record.server = "work".into();
        let v = serde_json::to_value(&record).unwrap();
        assert_eq!(v["account"], "acc_0123456789ab");
        assert_eq!(v["server"], "work");
    }

    #[tokio::test]
    async fn thread_records_round_trip_and_sort_newest_first() {
        let bridge = BridgeState::new(BridgeConfig::for_test());
        for (id, created) in [("old", 1_i64), ("new", 2)] {
            bridge
                .insert_thread(ThreadRecord {
                    thread_id: id.into(),
                    cwd: "/tmp".into(),
                    created_at: created,
                    model: None,
                    effort: None,
                    permission_mode: "default".into(),
                    title: None,
                    persisted: false,
                    active_turn: None,
                    account: crate::claude::accounts::DEFAULT_ID.into(),
                    server: MAIN_ID.into(),
                })
                .await;
        }
        let listed = bridge.threads().await;
        assert_eq!(listed[0].thread_id, "new");
        assert_eq!(listed[1].thread_id, "old");

        // Starting a turn marks the conversation persisted.
        bridge.set_active_turn("new", Some("turn-1".into())).await;
        let record = bridge.thread("new").await.unwrap();
        assert_eq!(record.active_turn.as_deref(), Some("turn-1"));
        assert!(record.persisted);

        bridge.set_active_turn("new", None).await;
        assert!(bridge.thread("new").await.unwrap().active_turn.is_none());

        bridge.forget_thread("new").await;
        assert!(bridge.thread("new").await.is_none());
    }

    #[test]
    fn origins_are_open_until_an_allowlist_is_configured() {
        let mut config = BridgeConfig::for_test();
        assert!(config.allowed_origins.is_empty());

        // Open by default: a page being developed anywhere can call the bridge.
        assert!(config.origin_allowed("http://localhost:4200", Some("127.0.0.1:5612")));
        assert!(config.origin_allowed("https://anything.example", Some("127.0.0.1:5612")));
        assert!(config.origin_allowed("http://127.0.0.1:5612", None));

        // Naming one origin switches to strict allowlisting.
        config.allowed_origins = vec!["http://localhost:4200".into()];
        assert!(config.origin_allowed("http://localhost:4200", Some("127.0.0.1:5612")));
        assert!(!config.origin_allowed("https://anything.example", Some("127.0.0.1:5612")));
        // Same-origin survives it, so the bundled console keeps working.
        assert!(config.origin_allowed("http://127.0.0.1:5612", Some("127.0.0.1:5612")));
        assert!(config.origin_allowed("https://192.168.1.9:6725", Some("192.168.1.9:6725")));
        assert!(!config.origin_allowed("https://anything.example", None));
    }

    #[test]
    fn the_loopback_port_is_tokenless_unless_asked_otherwise() {
        std::env::remove_var("MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN");
        assert_eq!(BridgeConfig::from_env().token, TokenPolicy::Local);
        std::env::set_var("MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN", "1");
        assert_eq!(BridgeConfig::from_env().token, TokenPolicy::Required);
        std::env::set_var("MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN", "never");
        assert_eq!(BridgeConfig::from_env().token, TokenPolicy::Never);
        std::env::remove_var("MOTHER_CLAUDE_BRIDGE_REQUIRE_TOKEN");
    }

    /// Only `never` opens the port to tunnels; the switch-off words keep the
    /// local default; anything else — a typo, an empty value — requires the
    /// token rather than guessing in the open direction.
    #[test]
    fn the_token_policy_reads_every_spelling_and_fails_closed() {
        assert_eq!(TokenPolicy::parse(None), TokenPolicy::Local);
        for local in ["0", "false", "off", "no", " OFF ", "No"] {
            assert_eq!(
                TokenPolicy::parse(Some(local)),
                TokenPolicy::Local,
                "{local:?}"
            );
        }
        for never in ["never", "NEVER", " Never "] {
            assert_eq!(
                TokenPolicy::parse(Some(never)),
                TokenPolicy::Never,
                "{never:?}"
            );
        }
        for required in ["1", "true", "on", "yes", "", "nevr", "open"] {
            assert_eq!(
                TokenPolicy::parse(Some(required)),
                TokenPolicy::Required,
                "{required:?}"
            );
        }
        assert!(TokenPolicy::Required.requires_token());
        assert!(!TokenPolicy::Local.requires_token() && !TokenPolicy::Never.requires_token());
    }

    /// `never`'s one safety rule, through the real context layer on a real
    /// loopback socket: no token from anywhere, but while a tunnel points at
    /// the port no tokenless request counts as local — not even one that looks
    /// local, because a raw TCP tunnel looks exactly like that — so none of
    /// them has the dangerous right.
    #[tokio::test]
    async fn the_never_policy_drops_the_token_but_not_the_proof_of_being_local() {
        let home = tempfile::tempdir().unwrap();
        let state = crate::state::Inner::with_bridge_config(
            crate::claude::ClaudeHome::with_base(home.path()),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
            BridgeConfig {
                token: TokenPolicy::Never,
                ..BridgeConfig::for_test()
            },
        );
        async fn probe(ctx: crate::server::context::ClientContext) -> axum::Json<Value> {
            axum::Json(serde_json::json!({
                "local": ctx.local,
                "dangerous": ctx.may_dangerous(),
            }))
        }
        let app = Router::new()
            .route("/probe", get(probe))
            .route_layer(axum::middleware::from_fn_with_state(
                state.clone(),
                require_bridge_auth,
            ))
            .layer(axum::middleware::from_fn_with_state(
                state.clone(),
                resolve_mount,
            ))
            // As if it arrived on 5612, under `never`.
            .layer(axum::Extension(Mount::new(
                MAIN_ID,
                Some(TokenPolicy::Never),
                Some(5612),
            )))
            .with_state(state.clone());
        let app = crate::server::context::layer(
            app,
            state.clone(),
            crate::server::context::Ingress::BridgeLoopback,
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/probe", listener.local_addr().unwrap());
        tokio::spawn(async move {
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await
            .unwrap();
        });
        let http = reqwest::Client::new();
        let ask = |forwarded_for: Option<&'static str>| {
            let mut req = http.get(&base);
            if let Some(ip) = forwarded_for {
                req = req.header("x-forwarded-for", ip);
            }
            async move {
                let resp = req.send().await.unwrap();
                assert!(resp.status().is_success(), "got {}", resp.status());
                resp.json::<Value>().await.unwrap()
            }
        };

        // Nothing points at the port: a caller here is local and keeps the
        // dangerous right, exactly as with the default policy.
        assert_eq!(
            ask(None).await,
            serde_json::json!({ "local": true, "dangerous": true })
        );
        // Through a tunnel: no token needed, and not local.
        assert_eq!(
            ask(Some("203.0.113.7")).await,
            serde_json::json!({ "local": false, "dangerous": false })
        );
        // A tunnel to another API server's port changes nothing on this one.
        let tunnel = |port: u16| crate::server::remote::DetectedTunnel {
            provider: "ngrok".into(),
            url: "https://me.ngrok.app".into(),
            upstream_port: Some(port),
            kind: "tcp".into(),
            target: "bridge".into(),
            ..Default::default()
        };
        state.remote.set_detected(vec![tunnel(5613)], [5612, 5613]);
        assert!(state.remote.port_exposed(5613) && !state.remote.port_exposed(5612));
        assert_eq!(
            ask(None).await,
            serde_json::json!({ "local": true, "dangerous": true })
        );
        // A tunnel points at the port: the same local-looking request is
        // remote now, and only a token holder could do something dangerous.
        state.remote.set_detected(vec![tunnel(5612)], Some(5612));
        assert!(state.remote.bridge_exposed());
        assert_eq!(
            ask(None).await,
            serde_json::json!({ "local": false, "dangerous": false })
        );
    }

    #[test]
    fn an_explicit_zero_port_means_no_dedicated_listener() {
        std::env::set_var("MOTHER_CLAUDE_BRIDGE_PORT", "0");
        assert!(BridgeConfig::from_env().port.is_none());
        std::env::set_var("MOTHER_CLAUDE_BRIDGE_PORT", "7777");
        assert_eq!(BridgeConfig::from_env().port, Some(7777));
        std::env::remove_var("MOTHER_CLAUDE_BRIDGE_PORT");
        assert_eq!(BridgeConfig::from_env().port, Some(DEFAULT_BRIDGE_PORT));
    }
}
