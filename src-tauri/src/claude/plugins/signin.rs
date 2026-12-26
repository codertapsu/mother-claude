//! Signing in to a connector (docs/PLUGINS.md "Signing in"): `claude mcp
//! login <name>` in a terminal nobody sees. Claude Code opens the service's
//! page in the browser, waits for the person to come back from it and keeps
//! the sign-in in its own store; nothing of that passes through here but the
//! page's address, to copy when no page opened.
//!
//! One at a time. It ends when Claude Code does (its exit code says how), or
//! after ten minutes.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;

use super::connectors::Which;
use super::terminal::Terminal;
use super::Scope;
use crate::claude::accounts::capture::RunSpec;
use crate::claude::accounts::EnvTarget as _;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// How long the person has.
const GIVES_UP: Duration = Duration::from_secs(10 * 60);
/// How much of what it shows is kept.
const KEEP: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Claude Code asks the service for its page.
    Starting,
    /// The person signs in in the browser.
    Waiting,
    Done,
    Failed,
    Stopped,
}

impl State {
    fn runs(self) -> bool {
        matches!(self, State::Starting | State::Waiting)
    }
}

/// A sign-in, as its window shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub run: String,
    /// The connector: one name may be there for two accounts or projects.
    #[serde(flatten)]
    pub which: Which,
    pub state: State,
    /// The service's page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug)]
struct Run {
    view: View,
    terminal: Option<Arc<Terminal>>,
}

/// The sign-in that runs, or ran last.
#[derive(Debug, Default)]
pub struct SignIns {
    now: Mutex<Option<Run>>,
}

impl SignIns {
    fn lock(&self) -> MutexGuard<'_, Option<Run>> {
        self.now.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn view(&self) -> Option<View> {
        self.lock().as_ref().map(|r| r.view.clone())
    }

    /// Change the run `id`, while it runs.
    fn change(&self, id: &str, with: impl FnOnce(&mut View)) {
        if let Some(r) = self
            .lock()
            .as_mut()
            .filter(|r| r.view.run == id && r.view.state.runs())
        {
            with(&mut r.view);
        }
    }

    /// End the run `id` (none: whichever runs) for `why`, and its program.
    pub fn stop(&self, id: Option<&str>, state: State, why: Option<String>) -> Option<View> {
        let (view, terminal) = {
            let mut now = self.lock();
            let r = now.as_mut()?;
            if r.view.state.runs() && id.is_none_or(|id| id == r.view.run) {
                r.view.state = state;
                r.view.error = why;
            }
            (r.view.clone(), r.terminal.take_if(|_| !r.view.state.runs()))
        };
        if let Some(t) = terminal {
            t.stop();
        }
        Some(view)
    }
}

/// The page a sign-in shows: the first address in `text` that is whole. One
/// of a service on this very computer may be plain `http`.
pub fn link_in(text: &str) -> Option<String> {
    let own = ["http://127.0.0.1:", "http://localhost:"];
    let starts = own.iter().chain(["https://"].iter());
    let at = starts.filter_map(|s| text.find(s)).min()?;
    let rest = &text[at..];
    let link = &rest[..rest.find(|c: char| c.is_whitespace() || c.is_control())?];
    match own.iter().any(|s| link.starts_with(s)) {
        true => (link.len() < 8000 && !link.contains('@')).then(|| link.to_string()),
        false => super::directory::https_of(link, 8000),
    }
}

/// Why it did not work, in Claude Code's words: `Couldn't complete
/// authentication for "linear": OAuth error: …`, else its last line.
pub fn reason_in(text: &str) -> Option<String> {
    let said = text.lines().rev().map(str::trim).find(|l| !l.is_empty())?;
    let why = text
        .lines()
        .find_map(|l| l.split_once("complete authentication for"))
        .and_then(|(_, rest)| rest.split_once(": "))
        .map_or(said, |(_, why)| why.trim());
    Some(why.chars().take(300).collect())
}

/// The run: Claude Code itself, none of the variables that make it think it
/// is inside a session, the account's environment.
fn spec(bin: &str, name: &str, env: &crate::claude::accounts::AccountEnv) -> RunSpec {
    let mut spec = RunSpec {
        program: bin.to_string(),
        args: super::args(&["mcp", "login", name]),
        ..RunSpec::default()
    };
    for key in crate::claude::control::SCRUBBED_ENV {
        spec.remove_var(key);
    }
    env.apply(&mut spec);
    spec
}

/// Start signing in to a connector.
pub fn start(state: &AppState, which: &Which) -> ApiResult<View> {
    which.check()?;
    let project = super::connectors::place(
        state,
        which.scope.unwrap_or(Scope::User),
        which.project.as_deref(),
    )?;
    let env = super::account_env(state, which.account.as_deref())?;
    let mut now = state.connector_sign_ins.lock();
    if let Some(r) = now.as_ref().filter(|r| r.view.state.runs()) {
        return Err(ApiError::conflict(
            "sign_in_running",
            format!(
                "A sign-in to {} is still open. End it first.",
                r.view.which.name
            ),
        ));
    }
    let run = crate::server::auth::random_token("si_");
    let view = View {
        run: run.clone(),
        which: which.clone(),
        state: State::Starting,
        link: None,
        error: None,
    };
    let mut spec = spec(&crate::claude::claude_bin(), &which.name, &env);
    spec.cwd = project;
    let text = Arc::new(Mutex::new(String::new()));
    let (seen, shown_in) = (text.clone(), state.clone());
    let shown_run = run.clone();
    let shown = move |more: &str| {
        let mut t = seen.lock().unwrap_or_else(|p| p.into_inner());
        if t.len() < KEEP {
            t.push_str(more);
        }
        if let Some(link) = link_in(&t) {
            shown_in.connector_sign_ins.change(&shown_run, |v| {
                v.link = Some(link);
                v.state = State::Waiting;
            });
        }
    };
    let (ended_in, ended_run) = (state.clone(), run.clone());
    let ended = move |code: Option<u32>| {
        let t = text.lock().unwrap_or_else(|p| p.into_inner());
        let (end, why) = match code {
            Some(0) => (State::Done, None),
            None => (State::Stopped, None),
            Some(_) => (State::Failed, reason_in(&t)),
        };
        ended_in.connector_sign_ins.stop(Some(&ended_run), end, why);
    };
    let terminal = Terminal::start(&spec, shown, ended).map_err(|e| {
        ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "sign_in_unavailable",
            e,
        )
    })?;
    *now = Some(Run {
        view: view.clone(),
        terminal: Some(terminal),
    });
    drop(now);
    let state = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(GIVES_UP).await;
        let why = "Nobody signed in within ten minutes.".to_string();
        state
            .connector_sign_ins
            .stop(Some(&run), State::Failed, Some(why));
    });
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOWN: &str = "Starting authentication for \"linear\" \nIf the browser didn't open, \
        visit:\n  https://mcp.linear.app/authorize?response_type=code&state=s\n\nWaiting for \
        authorization  (^C to cancel)\nOr paste the redirect URL here: ";

    #[test]
    fn the_page_is_read_once_it_is_whole() {
        assert_eq!(
            link_in(SHOWN).as_deref(),
            Some("https://mcp.linear.app/authorize?response_type=code&state=s")
        );
        let cut = SHOWN.find("&state").unwrap();
        assert_eq!(link_in(&SHOWN[..cut]), None, "more of it may come");
        assert_eq!(link_in("visit:\n  http://example.com/x\n"), None);
        assert_eq!(link_in("https://me:pw@example.com/x\n"), None);
        let own = "visit:\n  http://127.0.0.1:4000/authorize?redirect=https://x\n";
        assert_eq!(
            link_in(own).as_deref(),
            Some("http://127.0.0.1:4000/authorize?redirect=https://x")
        );
        assert_eq!(link_in("http://localhost:1@evil.example/x\n"), None);
    }

    #[test]
    fn a_failure_is_told_in_claude_codes_words() {
        let denied = format!(
            "{SHOWN}Couldn't complete authentication for \"linear\": OAuth error: \
             access_denied - no thanks\n\n"
        );
        assert_eq!(
            reason_in(&denied).as_deref(),
            Some("OAuth error: access_denied - no thanks")
        );
        let unknown = "No MCP server named \"x\". Configured servers: a, b\n\n";
        assert_eq!(
            reason_in(unknown).as_deref(),
            Some("No MCP server named \"x\". Configured servers: a, b")
        );
        assert_eq!(reason_in("\n \n"), None);
    }

    fn run(state: State) -> SignIns {
        let view = View {
            run: "si_1".into(),
            which: Which {
                name: "linear".into(),
                ..Which::default()
            },
            state,
            link: None,
            error: None,
        };
        SignIns {
            now: Mutex::new(Some(Run {
                view,
                terminal: None,
            })),
        }
    }

    #[test]
    fn only_a_running_one_changes_and_the_first_end_counts() {
        let s = run(State::Starting);
        s.change("si_other", |v| v.state = State::Waiting);
        assert_eq!(s.view().unwrap().state, State::Starting);
        s.change("si_1", |v| v.state = State::Waiting);
        assert_eq!(s.view().unwrap().state, State::Waiting);
        s.stop(None, State::Stopped, None);
        // Its program ends after that: it was stopped all the same.
        s.stop(Some("si_1"), State::Failed, Some("exit 130".into()));
        let v = s.view().unwrap();
        assert_eq!((v.state, v.error), (State::Stopped, None));
        s.change("si_1", |v| v.state = State::Waiting);
        assert_eq!(s.view().unwrap().state, State::Stopped);
    }

    #[test]
    fn it_runs_claude_code_outside_of_any_session() {
        use crate::claude::accounts::AccountEnv;
        let dir = std::path::PathBuf::from("/accounts/work");
        let s = spec("claude", "linear", &AccountEnv::Directory(dir.clone()));
        assert_eq!(s.args, ["mcp", "login", "linear"]);
        assert_eq!(s.env_change("CLAUDECODE"), Some(None));
        assert_eq!(
            s.env_change("CLAUDE_CONFIG_DIR"),
            Some(Some(dir.as_os_str()))
        );
        // Claude Code opens the page itself.
        assert_eq!(s.env_change("BROWSER"), None);
    }
}
