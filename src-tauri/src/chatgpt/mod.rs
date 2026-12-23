//! ChatGPT in Mother Claude: its conversations beside Claude's, through
//! Codex's *app-server*, which the ChatGPT app brings.
//!
//! This module is the *only* place that knows Codex, as `crate::claude` is
//! for Claude Code: everything above it works with our own types, and what a
//! newer Codex adds is passed over.
//!
//! * **The person's own ChatGPT**: their sign-in, their data folder, their
//!   plan. Nothing here reads Codex's sign-in file or writes into its folder,
//!   and no API key is ever used.
//! * **On this computer only**: never through an API server, the Claude API
//!   or `mother-claude-server`. OpenAI permits this sign-in for a local
//!   application, not for a service.
//! * **No test starts the real one**: Codex is looked for only once the app
//!   says so ([`ChatGpt::enable_for_real`]); a test names its stand-in
//!   ([`ChatGpt::use_program`]).

pub mod install;

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use tokio::sync::Mutex as AsyncMutex;

use self::install::{Candidate, Found, Place, Platform};

/// Where Codex is, is looked up again after this long.
const FOUND_FOR_MS: i64 = 5 * 60_000;

/// Variables a child of ours must not have, besides the ones Claude's
/// children lose: keys that would be paid for, and the marks of a Codex
/// session Mother Claude may itself run in. `CODEX_HOME` stays: it is the
/// person's own choice.
const SCRUBBED: [&str; 9] = [
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "OPENAI_BASE_URL",
    "CODEX_THREAD_ID",
    "CODEX_TOOL_CALL_ID",
    "CODEX_SANDBOX",
    "CODEX_SANDBOX_NETWORK_DISABLED",
    "CODEX_CI",
];

/// Which Codex may be used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Source {
    /// None: a test, or a server without a desktop.
    #[default]
    None,
    /// The one installed on this computer.
    Installed,
    /// This one (a test's stand-in).
    Program(PathBuf),
}

/// ChatGPT's state (`state.chatgpt`).
#[derive(Debug, Default)]
pub struct ChatGpt {
    source: Mutex<Source>,
    /// What was found, and when.
    found: Mutex<Option<(i64, Found)>>,
    /// One look at a time.
    looking: AsyncMutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl ChatGpt {
    /// From now on, look for the Codex installed here (the app, at startup).
    pub fn enable_for_real(&self) {
        *lock(&self.source) = Source::Installed;
    }

    /// Use this program (tests).
    pub fn use_program(&self, program: impl Into<PathBuf>) {
        *lock(&self.source) = Source::Program(program.into());
        lock(&self.found).take();
    }

    /// Where Codex is and which one (`fresh`: look again now).
    pub async fn found(&self, fresh: bool) -> Found {
        let known = |g: MutexGuard<'_, Option<(i64, Found)>>, since: i64| {
            g.as_ref()
                .filter(|(at, _)| *at >= since)
                .map(|(_, f)| f.clone())
        };
        let asked = now_ms();
        if !fresh {
            if let Some(f) = known(lock(&self.found), asked - FOUND_FOR_MS) {
                return f;
            }
        }
        let _one = self.looking.lock().await;
        // Someone looked while this one waited.
        if let Some(f) = known(lock(&self.found), asked) {
            return f;
        }
        let source = lock(&self.source).clone();
        let candidates = match source {
            Source::None => return Found::Missing,
            Source::Program(program) => vec![Candidate {
                place: Place::Setting,
                program,
            }],
            Source::Installed => install::candidates(
                Platform::current(),
                &|key| std::env::var_os(key),
                crate::claude::user_home_dir().as_deref(),
            ),
        };
        let found = install::find(candidates).await;
        *lock(&self.found) = Some((now_ms(), found.clone()));
        found
    }
}

/// What a child of ours does not inherit.
pub(crate) fn scrub(cmd: &mut tokio::process::Command) {
    crate::claude::control::scrub_child_env(cmd, &crate::claude::accounts::AccountEnv::Inherit);
    for key in crate::claude::accounts::ACCOUNT_OVERRIDE_ENV
        .iter()
        .chain(&SCRUBBED)
    {
        cmd.env_remove(key);
    }
}
