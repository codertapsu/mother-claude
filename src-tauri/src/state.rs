//! Shared application state and the single broadcast bus.
//!
//! One [`tokio::sync::broadcast`] sender fans every update out to the desktop
//! webview *and* all LAN/tunnel WebSocket clients — there is no separate path
//! for desktop vs mobile. The WebSocket hub (`server::ws`) filters it per
//! client (subscriptions, desktop-only frames).
//!
//! **One field per subsystem, owned by that subsystem's file.** Agents extend
//! their own types (add fields inside `DeviceStore`, `HookHub`, …) instead of
//! adding fields here; see `interfaces.md` for who owns what.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{broadcast, RwLock};

use crate::bridge::{BridgeConfig, BridgeState};
use crate::claude::accounts::AccountRegistry;
use crate::claude::activity::ActivityTracker;
use crate::claude::agents::AgentTracker;
use crate::claude::control::ControlRegistry;
use crate::claude::hooks::PluginManager;
use crate::claude::index::TranscriptIndex;
use crate::claude::live::LiveRoster;
use crate::claude::model::{NoticeLevel, SessionSummary};
use crate::claude::tmux::TmuxState;
use crate::claude::uievents::Timeline;
use crate::claude::usage::UsageStore;
use crate::claude::{AuthStatus, ClaudeHome};
use crate::pending::PendingStore;
use crate::server::auth::Auth;
use crate::server::devices::DeviceStore;
use crate::server::hooks::HookHub;
use crate::server::pairing::PairingState;
use crate::server::push::PushService;
use crate::server::ratelimit::AuthLimiter;
use crate::server::remote::RemoteState;
use crate::server::ws::{Hub, Presence, Snapshot};

pub use crate::server::ws::ServerEvent;

/// Cloneable shared state handle.
pub type AppState = Arc<Inner>;

/// Server bind configuration.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
}

impl ServerConfig {
    /// Read from `MOTHER_CLAUDE_HOST` / `MOTHER_CLAUDE_PORT`, defaulting to
    /// `0.0.0.0:6725`.
    pub fn from_env() -> Self {
        let host = std::env::var("MOTHER_CLAUDE_HOST")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "0.0.0.0".to_string());
        let port = std::env::var("MOTHER_CLAUDE_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(6725);
        Self { host, port }
    }

    pub fn bind_addr(&self) -> Option<SocketAddr> {
        format!("{}:{}", self.host, self.port).parse().ok()
    }

    /// True when bound to something other than loopback — TLS + auth become
    /// mandatory.
    pub fn is_non_loopback(&self) -> bool {
        !(self.host == "127.0.0.1" || self.host == "localhost" || self.host == "::1")
    }
}

/// The shared application state.
pub struct Inner {
    pub home: ClaudeHome,
    pub config: ServerConfig,
    /// Credentials (master / hook / sidecar tokens). Foundation.
    pub auth: Auth,
    /// Owned-session children. B3 (`claude/control.rs`, `claude/owned.rs`).
    pub control: ControlRegistry,
    /// Experimental PTY-attach registry. B4.
    #[cfg(feature = "experimental")]
    pub pty: crate::claude::experimental::PtyRegistry,
    /// The single broadcast bus (events are `Arc`ed: one allocation, many
    /// receivers). Publish through `server::ws::publish_*`. Foundation.
    pub bus: broadcast::Sender<Arc<ServerEvent>>,
    /// TLS certificate fingerprint, set once the LAN listeners bind. B1.
    pub fingerprint: RwLock<Option<String>>,
    /// Session ids Mother Claude spawned/continued (and bridge threads). B3.
    pub owned: RwLock<HashSet<String>>,
    /// The session list every client sees + diff bookkeeping. Write only via
    /// `server::ws::{publish_sessions, upsert_session, patch_session}`.
    pub snapshot: RwLock<Snapshot>,
    /// `true` once the monitor has read the sessions for the first time
    /// ([`Inner::sessions_read`]).
    pub first_look: tokio::sync::watch::Sender<bool>,
    /// Pending human decisions. Foundation (`pending.rs`).
    pub pending: PendingStore,
    /// What Claude may do without asking (`pending::rules`,
    /// docs/PERMISSIONS.md).
    pub rules: crate::pending::rules::Rules,
    /// Connected WebSocket clients. Foundation (`server/ws.rs`).
    pub hub: Hub,
    /// Per-device foreground state from `visible` frames. Foundation; read by
    /// B5.
    pub presence: Presence,
    /// The Claude HTTP bridge.
    pub bridge: BridgeState,
    /// Claude's own Anthropic sign-in, checked once at startup.
    pub claude_auth: RwLock<AuthStatus>,
    /// Failed-auth rate limiting. B1 (`server/ratelimit.rs`).
    pub limits: AuthLimiter,
    /// Paired devices. B1 (`server/devices.rs`).
    pub devices: DeviceStore,
    /// Pairing codes and approvals. B1 (`server/pairing.rs`).
    pub pairing: PairingState,
    /// Internet access / tunnels. B1 (`server/remote.rs`).
    pub remote: RemoteState,
    /// `~/.claude/sessions/*.json` roster. B2 (`claude/live.rs`).
    pub live: LiveRoster,
    /// Incremental transcript index. B2 (`claude/index.rs`).
    pub index: TranscriptIndex,
    /// Subagents / workflows / background tasks. B2 (`claude/agents.rs`).
    pub agents: AgentTracker,
    /// "What is it doing now" hints. B2 (`claude/activity.rs`).
    pub activity: ActivityTracker,
    /// Mother Claude's own timeline events (relayed messages). B2
    /// (`claude/uievents.rs`); B4 pushes into it.
    pub timeline: Timeline,
    /// Hook dispatcher state. B4 (`server/hooks.rs`).
    pub hooks: HookHub,
    /// Hooks plugin install state. B4 (`claude/hooks.rs`).
    pub plugin: PluginManager,
    /// The catalogs of plugins the marketplaces offer, read lately
    /// (`claude/plugins.rs`, docs/PLUGINS.md).
    pub plugin_catalogs: crate::claude::plugins::Catalogs,
    /// Anthropic's directory of connectors and desktop extensions; nothing is
    /// asked until the app turns it on (`claude/plugins/directory.rs`).
    pub plugin_directory: crate::claude::plugins::directory::Directory,
    /// The sign-in to a connector that runs (`claude/plugins/signin.rs`).
    pub connector_sign_ins: crate::claude::plugins::signin::SignIns,
    /// Desktop extensions read and not added yet
    /// (`claude/plugins/extensions.rs`).
    pub extensions: crate::claude::plugins::extensions::Extensions,
    /// tmux sockets/panes. B4 (`claude/tmux.rs`).
    pub tmux: TmuxState,
    /// Web Push. B5 (`server/push.rs`).
    pub push: PushService,
    /// The claude.ai plan's usage limits and their refresh scheduler
    /// (`claude/usage.rs`).
    pub usage: UsageStore,
    /// The models each account can choose, as Claude Code lists them
    /// (`claude/model_list.rs`).
    pub model_list: crate::claude::model_list::Models,
    /// Pausing work near a plan limit, and resuming it after the reset
    /// (`claude/usage_guard.rs`, Settings › Usage limits).
    pub usage_guard: crate::claude::usage_guard::UsageGuard,
    /// The sessions pinned to the top of the list (`server/pins.rs`).
    pub pins: crate::server::pins::Pins,
    /// Skills read and not added yet, and the sessions whose own ones wait
    /// (`claude::skills`).
    pub skills: crate::claude::skills::Skills,
    /// The sessions a restart stopped (`claude/restarts.rs`): they stay in
    /// the list until continued or dismissed.
    pub restarts: crate::claude::restarts::Restarts,
    /// *Ask before quitting* (`quit.rs`): the desktop app's setting.
    pub quit: crate::quit::QuitGuard,
    /// Scheduled prompts (`claude/schedule.rs`).
    pub schedules: crate::claude::schedule::Schedules,
    /// The Claude accounts sessions can run under, and their secrets
    /// (`claude/accounts.rs`, docs/ACCOUNTS.md).
    pub accounts: AccountRegistry,
    /// Data jobs: moves and copies between accounts, backups, restores and
    /// pulls (`claude/transfer.rs`).
    pub jobs: crate::claude::transfer::Jobs,
    /// Shows a transcript or a project's folder in the file manager; a test
    /// switches it to recording (`claude/reveal.rs`).
    pub reveal: crate::claude::reveal::Revealer,
    /// The tickets of files a page plays or saves.
    pub media: crate::server::media::Tickets,
    /// Opens sign-in links in a browser; it only records until the app
    /// switches it on (`claude/browser.rs`), so no test ever opens one.
    pub opener: crate::claude::browser::Opener,
    /// Model routing, admission control, budgets and task outcomes
    /// (`orchestration/scheduler.rs`, docs/ROUTING.md).
    pub scheduler: crate::orchestration::scheduler::Scheduler,
    /// The MCP server Claude Code sessions call: its tools, token, setting
    /// and recent calls (`mcp/server.rs`, docs/MCP.md).
    pub mcp: crate::mcp::server::McpState,
    /// The browser extension: paired browsers, its channel, leases, site
    /// modes, approvals (`extension/`, docs/BROWSER.md).
    pub extension: crate::extension::ExtensionState,
    /// Teams of sessions: templates, boards, role sessions
    /// (`orchestration::teams`, docs/TEAMS.md).
    pub teams: crate::orchestration::teams::Teams,
    /// The user's other computers: identity, pairing, the peer transport and
    /// the setup's checks (`machines/`, docs/PLAN-MACHINES.md).
    pub machines: crate::machines::MachinesState,
    /// ChatGPT through the ChatGPT app's Codex (`chatgpt/`): nothing of it
    /// runs until it is turned on.
    pub chatgpt: crate::chatgpt::ChatGpt,
    /// *Start Mother Claude when you sign in, in the tray* (`autostart.rs`):
    /// only recorded until the app switches it on, so no test touches the
    /// real login items.
    pub autostart: crate::autostart::Autostart,
    /// Claude Code's temporary files (`claude::temp`): where a delete looks
    /// for a conversation's, nowhere until the app switches it on.
    pub claude_temp: crate::claude::temp::Temp,
    /// Public web pages, read out of sight (`page_read`).
    pub pages: crate::pages::Pages,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("config", &self.config)
            .field("auth", &self.auth)
            .finish_non_exhaustive()
    }
}

impl Inner {
    pub fn new(home: ClaudeHome, config: ServerConfig, auth: Auth) -> AppState {
        Self::with_bridge_config(home, config, auth, BridgeConfig::from_env())
    }

    /// Build the state with an explicit bridge configuration.
    ///
    /// Tests use this to get a bridge that never binds a real port
    /// (`port: None`), which the environment-driven constructor cannot express
    /// without mutating process-global state that parallel tests would race on.
    /// With `Auth::ephemeral()` (no `config_dir`) nothing touches the disk.
    pub fn with_bridge_config(
        home: ClaudeHome,
        config: ServerConfig,
        auth: Auth,
        bridge: BridgeConfig,
    ) -> AppState {
        let (bus, _rx) = broadcast::channel(1024);
        // Data jobs tell their starts and ends on the bus (`{t:"jobs"}`).
        let jobs = crate::claude::transfer::Jobs::new(bus.clone());
        let data_dir = auth.config_dir.clone();
        let data_dir = data_dir.as_deref();
        let live = LiveRoster::new();
        if let Some(dir) = data_dir {
            // The plan-usage helper's `claude -p` is never a session.
            live.ignore_cwd(&crate::claude::usage::helper_dir(dir));
        }
        let accounts = AccountRegistry::load(
            data_dir,
            home.clone(),
            crate::claude::secrets::store_for(data_dir),
        );
        Arc::new(Inner {
            home,
            config,
            control: ControlRegistry::new(),
            #[cfg(feature = "experimental")]
            pty: crate::claude::experimental::PtyRegistry::new(),
            bus,
            fingerprint: RwLock::new(None),
            owned: RwLock::new(HashSet::new()),
            snapshot: RwLock::new(Snapshot::default()),
            first_look: tokio::sync::watch::Sender::new(false),
            pending: PendingStore::new(),
            rules: crate::pending::rules::Rules::load(data_dir),
            hub: Hub::new(),
            presence: Presence::new(),
            bridge: BridgeState::load(bridge, data_dir),
            claude_auth: RwLock::new(AuthStatus::default()),
            limits: AuthLimiter::new(),
            devices: DeviceStore::load(data_dir),
            pairing: PairingState::new(data_dir),
            remote: RemoteState::new(data_dir),
            live,
            index: TranscriptIndex::new(data_dir),
            agents: AgentTracker::new(),
            activity: ActivityTracker::new(),
            timeline: Timeline::new(),
            hooks: HookHub::load(data_dir),
            plugin: PluginManager::new(),
            plugin_catalogs: Default::default(),
            plugin_directory: Default::default(),
            connector_sign_ins: Default::default(),
            extensions: Default::default(),
            tmux: TmuxState::new(),
            push: PushService::new(data_dir),
            usage: UsageStore::new(data_dir),
            model_list: Default::default(),
            usage_guard: crate::claude::usage_guard::UsageGuard::load(data_dir),
            pins: crate::server::pins::Pins::load(data_dir),
            skills: Default::default(),
            restarts: crate::claude::restarts::Restarts::load(data_dir),
            quit: crate::quit::QuitGuard::load(data_dir),
            schedules: crate::claude::schedule::Schedules::load(data_dir),
            accounts,
            jobs,
            reveal: crate::claude::reveal::Revealer::default(),
            media: Default::default(),
            opener: crate::claude::browser::Opener::default(),
            scheduler: crate::orchestration::scheduler::Scheduler::load(data_dir),
            mcp: crate::mcp::server::McpState::load(data_dir),
            extension: crate::extension::ExtensionState::load(data_dir),
            teams: crate::orchestration::teams::Teams::load(data_dir),
            machines: crate::machines::MachinesState::load(data_dir),
            chatgpt: crate::chatgpt::ChatGpt::load(data_dir),
            autostart: crate::autostart::Autostart::default(),
            claude_temp: crate::claude::temp::Temp::default(),
            pages: crate::pages::Pages::default(),
            auth,
        })
    }

    /// Broadcast an event; ignores the "no receivers" error.
    pub fn broadcast(&self, event: ServerEvent) {
        let _ = self.bus.send(Arc::new(event));
    }

    /// Broadcast an info notice (shorthand for `ws::publish_notice`).
    pub fn notice(&self, text: impl Into<String>) {
        let _ = self.bus.send(Arc::new(ServerEvent::Notice {
            level: NoticeLevel::Info,
            text: text.into(),
            session: None,
        }));
    }

    pub async fn is_owned(&self, id: &str) -> bool {
        self.owned.read().await.contains(id)
    }

    /// Waits until the monitor has read the sessions once since Mother Claude
    /// started. Before, it knows none, and whatever goes on with one by itself
    /// (a scheduled prompt, a pause that ends, a team's roles) would take it for
    /// gone.
    pub async fn sessions_read(&self) {
        let mut read = self.first_look.subscribe();
        let _ = read.wait_for(|done| *done).await;
    }

    /// One session from the current snapshot.
    pub async fn find_session(&self, id: &str) -> Option<SessionSummary> {
        self.snapshot.read().await.find(id).cloned()
    }

    /// Every session in the current snapshot (any scope), most recent first.
    pub async fn sessions(&self) -> Vec<SessionSummary> {
        self.snapshot.read().await.sessions.clone()
    }

    /// The transcript file of a session: the index's answer (located by id),
    /// else derived from the session's cwd.
    pub async fn transcript_path(&self, id: &str) -> Option<PathBuf> {
        if let Some(p) = self.index.transcript_path(id) {
            return Some(p);
        }
        let cwd = self
            .find_session(id)
            .await
            .map(|s| s.cwd)
            .unwrap_or_default();
        (!cwd.is_empty()).then(|| self.home.transcript_path(&cwd, id))
    }

    /// Mark a session owned and reflect it in the snapshot immediately (flip
    /// an existing row, or insert a synthetic one for a brand-new id), so
    /// spawn/continue show up without waiting for the next refresh.
    pub async fn mark_owned(self: &Arc<Self>, id: &str, cwd: &str, started_at: i64) {
        self.owned.write().await.insert(id.to_string());
        // Sync mirror for `claude::owned::is_owned` (hook short-circuit).
        self.control.note_owned(id, true);
        // A bridge conversation (its record is inserted first) gets the
        // bridge's narrower caps.
        let bridge_thread = self.bridge.thread(id).await.is_some();
        let control = crate::claude::caps::compute(&crate::claude::caps::CapsInput {
            owned: !bridge_thread,
            bridge_thread,
            live: true,
            ..Default::default()
        });
        let caps = control.clone();
        let found = crate::server::ws::patch_session(self, id, move |s| {
            s.owned = true;
            s.live = true;
            s.surface = crate::claude::model::Surface::MotherClaude;
            s.control = caps;
        })
        .await;
        let account = crate::claude::accounts::view::account_ref(
            self,
            &crate::claude::summaries::session_account(self, id),
        );
        if found {
            if account.is_some() {
                crate::server::ws::patch_session(self, id, move |s| s.account = account).await;
            }
        } else {
            let mut summary = crate::claude::summaries::synthetic_owned(id, cwd, started_at);
            summary.control = control;
            summary.account = account;
            crate::server::ws::upsert_session(self, summary).await;
        }
    }

    /// Forget a session we no longer control, so `owned` does not grow for the
    /// life of the process and a dead conversation stops claiming it can be
    /// driven. Its pending items are withdrawn.
    pub async fn unmark_owned(self: &Arc<Self>, id: &str) {
        self.owned.write().await.remove(id);
        self.control.note_owned(id, false);
        crate::pending::withdraw_session(self, id, "session no longer owned").await;
        crate::server::ws::patch_session(self, id, |s| {
            s.owned = false;
            s.live = false;
            s.status = crate::claude::model::SessionStatus::Ended;
            s.activity = crate::claude::summaries::activity_for(s.status, &s.pending);
            s.control = crate::claude::caps::compute(&crate::claude::caps::CapsInput::default());
        })
        .await;
    }

    /// Re-check Claude's sign-in and cache the answer.
    pub async fn refresh_claude_auth(&self) -> AuthStatus {
        // The Default's environment: on a headless server, the token it was
        // signed in with for a time (`accounts::headless`).
        let env = self
            .accounts
            .env(crate::claude::accounts::DEFAULT_ID)
            .unwrap_or(crate::claude::accounts::AccountEnv::Inherit);
        let status = crate::claude::auth::status_for(&env).await;
        *self.claude_auth.write().await = status.clone();
        self.accounts
            .runtime
            .set_auth(crate::claude::accounts::DEFAULT_ID, status.clone());
        status
    }
}
