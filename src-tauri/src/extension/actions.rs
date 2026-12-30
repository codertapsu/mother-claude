//! From a `browser_*` tool call to a command in the user's browser.
//!
//! [`perform`], for one call:
//!
//! 1. the calling session (`ToolCtx.caller.session_id`; none → refused);
//! 2. its Stop, if the user pressed one in the last minute → refused;
//! 3. its lease ([`ensure_lease`]): the one in the browser of the tab it
//!    names, the one in the browser it asks for (`browser_tabs` open), or its
//!    current one — else `lease.open` in the browser to use (the one asked
//!    for, else the pinned one, else the most recently active);
//! 4. the page: what the desktop knows about the tab (asked with `tabs.list`
//!    when it knows nothing);
//! 5. the site mode of the page (or of the target URL), before anything is
//!    sent: `off` / `read` refusals name the origin and how to change it;
//! 6. typing into a password, card or one-time-code field → refused;
//! 7. [`danger::classify`] → an approval through `crate::pending` (desktop,
//!    a phone holding the dangerous grant, or the side panel; first answer
//!    wins), unless a standing grant covers it;
//! 8. the `command` frame, with its deadline; a lost lease is reopened once,
//!    a `navigate` with no tab opens one;
//! 9. what the result teaches (URL, title, refs, the active tab), a check
//!    that content came from a site the session may read, redaction;
//! 10. an activity entry and an audit line (never values or page content).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::activity::{self, Entry};
use super::danger::{self, Class, Danger, DangerKind};
use super::hub::{Conn, RequestError};
use super::leases::{Lease, Stop};
use super::page::TabInfo;
use super::sites::{self, GrantAction, Resolved, SiteMode};
use super::{speaks, Approval};
use crate::mcp::{Caller, ToolCtx, ToolError};
use crate::pending::{
    self, PendingItem, PendingKind, PendingSource, PermissionSuggestion, WaitEnd,
};
use crate::state::AppState;

/// How long an approval waits for an answer.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(300);
/// How long `lease.open` waits for `lease.opened`.
pub const LEASE_OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a command waits for its lease's browser to reconnect.
pub const RECONNECT_WAIT: Duration = Duration::from_secs(10);
/// How often it looks.
const RECONNECT_POLL: Duration = Duration::from_millis(200);
/// A command's deadline unless the tool says otherwise.
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;
/// The longest deadline a tool may ask for.
pub const MAX_TIMEOUT_MS: u64 = 120_000;
/// Extra time over a command's deadline before the desktop gives up (the
/// extension answers `timeout` itself 500 ms before it).
const GRACE: Duration = Duration::from_millis(1500);

/// One tool call, translated.
#[derive(Debug, Clone)]
pub struct Call {
    pub tool: &'static str,
    pub action: &'static str,
    pub params: Value,
    pub tab: Option<i64>,
    pub timeout_ms: u64,
    /// `navigate` / `tabs.open`: where to.
    pub target_url: Option<String>,
    /// What it does, for an approval card: "Click “Sign in”".
    pub summary: String,
    /// `upload`: the files, already checked (read after the approval).
    pub upload: Option<Vec<super::upload::UploadFile>>,
    /// `tabs.open`: the browser to open it in (its id), when the session
    /// named one.
    pub browser: Option<String>,
    /// `tabs.open`: in a private window (`true`) or a normal one (`false`);
    /// unsaid, the kind of the session's active tab there.
    pub private: Option<bool>,
}

impl Call {
    pub fn new(tool: &'static str, action: &'static str, params: Value) -> Self {
        Self {
            tool,
            action,
            params,
            tab: None,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            target_url: None,
            summary: String::new(),
            upload: None,
            browser: None,
            private: None,
        }
    }
}

/// A command that ran.
#[derive(Debug, Clone, Default)]
pub struct Done {
    /// The result's `data`, redacted by the tool that formats it.
    pub data: Value,
    /// The page afterwards, when known.
    pub url: Option<String>,
    pub title: Option<String>,
    /// A JavaScript dialog blocks the tab.
    pub dialog: Option<super::page::Dialog>,
}

// ───────────────────────────────────────────────────────── refusals

fn no_session() -> ToolError {
    ToolError::new(
        "no_session",
        "Mother Claude could not tell which session is calling, so it cannot give it a browser. \
         Browser tools work in sessions that reach Mother Claude through its plugin, or that \
         Mother Claude started.",
    )
}

/// How a session reads a page anybody may read while no browser of the user's
/// is there: with the one this computer has (`chromium`), without a window and
/// in a profile of its own, which is signed in nowhere. A session's own command
/// like any other: nothing here runs it. Nothing without such a browser.
fn without_a_window(chromium: Option<(&str, std::path::PathBuf)>) -> String {
    let Some((name, program)) = chromium else {
        return String::new();
    };
    format!(
        " A page anybody may read needs no browser of theirs: {name} here reads one without a \
         window, signed in nowhere, once its scripts have run: \"{}\" --headless --disable-gpu \
         --no-first-run --use-mock-keychain --user-data-dir=<a new, empty folder> \
         --virtual-time-budget=9000 --dump-dom <address>, or --screenshot=<file.png> \
         --window-size=1280,2400 in place of --dump-dom.",
        program.display()
    )
}

/// No browser to use, with how the user fixes it, and what needs none.
pub fn no_browser(state: &AppState) -> ToolError {
    let platform = crate::claude::browser::Platform::current();
    let alone = without_a_window(state.opener.installed().chromium(platform));
    let paired: Vec<String> = state
        .extension
        .browsers
        .list()
        .into_iter()
        .filter(|b| !b.revoked)
        .map(|b| b.name)
        .collect();
    if paired.is_empty() {
        ToolError::new(
            "no_browser",
            format!(
                "No browser is paired with Mother Claude. Ask the user to install the Mother \
                 Claude extension and pair it: in the Mother Claude app open Browser › Pair a \
                 browser, then type the code it shows into the extension (docs/BROWSER.md).{alone}"
            ),
        )
    } else {
        ToolError::new(
            "no_browser",
            format!(
                "No paired browser is connected right now ({}). Ask the user to open it: the \
                 extension reconnects by itself.{alone}",
                paired.join(", ")
            ),
        )
    }
}

fn stopped(stop: &Stop) -> ToolError {
    let secs = ((stop.until - crate::claude::registry::now_ms()) / 1000).max(1);
    ToolError::new(
        "stopped",
        format!(
            "The user pressed Stop on this session's browser use. Don't retry on your own: ask \
             the user whether to continue (they can resume it in Mother Claude › Settings › \
             Browser; otherwise new browser actions are refused for another {secs} s)."
        ),
    )
}

fn mode_refusal(r: &Resolved, needs: SiteMode) -> ToolError {
    let how = match &r.sensitive {
        Some(category) => format!(
            "{} is on Mother Claude's sensitive list ({category}): only the user can open it, \
             from the Mother Claude desktop app (Browser › Site modes).",
            r.origin
        ),
        None => "The user can change it in the extension's side panel or in Mother Claude › \
                 Browser › Site modes."
            .to_string(),
    };
    if r.mode == SiteMode::Off {
        ToolError::new(
            "site_off",
            format!(
                "Browsing {} is off for sessions (site mode `off`). {how} Don't try to reach it \
                 another way.",
                r.origin
            ),
        )
    } else {
        ToolError::new(
            "site_read_only",
            format!(
                "{} is read-only for sessions (site mode `{}`, this needs `{}`). You may read it \
                 (snapshot, read, find, screenshot) but not act. {how}",
                r.origin,
                r.mode.as_str(),
                needs.as_str()
            ),
        )
    }
}

fn check_mode(r: &Resolved, needs: SiteMode) -> Result<(), ToolError> {
    if r.mode >= needs {
        Ok(())
    } else {
        Err(mode_refusal(r, needs))
    }
}

/// Not a website (about:blank, chrome://…, a file).
fn not_a_site(url: &str) -> ToolError {
    let shown: String = url.chars().take(60).collect();
    ToolError::new(
        "not_a_site",
        format!(
            "The tab shows {shown}, which is not a website. Open one first with \
             browser_navigate."
        ),
    )
}

fn unknown_page() -> ToolError {
    ToolError::new(
        "unknown_page",
        "Mother Claude cannot tell which page this tab shows. Take a browser_snapshot (or open \
         a page with browser_navigate) first.",
    )
}

fn secret_field(r: &str, name: &str) -> ToolError {
    let what = if name.is_empty() {
        r.to_string()
    } else {
        format!("{r} (“{name}”)")
    };
    ToolError::new(
        "secret_field",
        format!(
            "{what} is a password, card, one-time-code or other secret field. Mother Claude \
             never lets a model type into one: ask the user to type it in the browser \
             themselves, then continue."
        ),
    )
}

/// What a command's failure means, for the model.
#[derive(Debug, Clone, PartialEq)]
pub enum CmdError {
    /// The extension answered with an error.
    Ext {
        code: String,
        message: String,
        data: Value,
    },
    /// No answer before the deadline.
    Timeout,
    /// The browser went away.
    Disconnected,
}

/// What a session is told when Chrome keeps the extension from handing a
/// page a file by path.
const FILE_ACCESS_OFF: &str = "Chrome does not let the Mother Claude extension hand files from \
    this computer to a page. Ask the user to turn on “Allow access to file URLs” for the Mother \
    Claude extension (chrome://extensions → Mother Claude → Details), then try again.";

/// Whether this browser's extension takes an upload by path: 0.1.5 or later
/// (`uploadPaths`), with Chrome's "Allow access to file URLs" on for it, as
/// its hello said (Chrome reloads the extension when that switch changes).
fn check_path_uploads(conn: &Conn) -> Result<(), ToolError> {
    let caps = conn
        .capabilities
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    if caps.get("uploadPaths").and_then(Value::as_bool) != Some(true) {
        let version = conn
            .extension_version
            .lock()
            .map(|v| v.clone())
            .unwrap_or_default();
        return Err(ToolError::new(
            "extension_outdated",
            format!(
                "Files over 5 MiB go to the page by path, which needs the Mother Claude \
                 extension 0.1.5 or later{}. Ask the user to update the extension (Mother \
                 Claude › Browser), then try again.",
                if version.is_empty() {
                    String::new()
                } else {
                    format!(" (this browser has {})", clip(&version, 20))
                }
            ),
        ));
    }
    if caps.get("fileAccess").and_then(Value::as_bool) == Some(false) {
        return Err(ToolError::new("file_access_off", FILE_ACCESS_OFF));
    }
    Ok(())
}

/// The readable error for a failed command.
pub fn tool_error(e: &CmdError, page: Option<&str>) -> ToolError {
    let (code, message, data) =
        match e {
            CmdError::Timeout => {
                return ToolError::new(
                    "timeout",
                    "The browser did not answer in time. The page may still be loading: try \
                 browser_wait, then take a new browser_snapshot.",
                )
            }
            CmdError::Disconnected => return ToolError::new(
                "unavailable",
                "The browser disconnected while acting. Ask the user to check the browser; the \
                 extension reconnects by itself.",
            ),
            CmdError::Ext {
                code,
                message,
                data,
            } => (code.as_str(), message.as_str(), data),
        };
    let site = page.unwrap_or("this site");
    // A script's exception says what went wrong in it.
    let exception = data
        .get("exception")
        .and_then(Value::as_str)
        .map(|x| format!(" Exception: {}", x.chars().take(300).collect::<String>()))
        .unwrap_or_default();
    let text = match code {
        "stale_ref" => "That ref is gone (the page changed or navigated). Take a new \
                        browser_snapshot and use its refs."
            .to_string(),
        "not_found" => format!(
            "Nothing on the page matches{}. Check the ref or selector, or take a new \
             browser_snapshot.",
            if message.is_empty() {
                String::new()
            } else {
                format!(" ({message})")
            }
        ),
        "timeout" => "The action did not finish in time. The page may still be loading: try \
                      browser_wait, or a longer timeoutMs."
            .to_string(),
        "site_off" => format!(
            "The extension refused: browsing {site} is off. The user can change it in the \
             extension's side panel or in Mother Claude › Browser."
        ),
        "site_read_only" => format!(
            "The extension refused: {site} is read-only. The user can change it in the \
             extension's side panel or in Mother Claude › Browser."
        ),
        "no_tab" => "This session has no tab in its browser group yet: open one with \
                     browser_navigate (or browser_tabs with action \"open\")."
            .to_string(),
        "no_lease" => "The browser lost this session's tab group. Try again.".to_string(),
        "stopped" => "The user pressed Stop in the browser. Don't retry on your own: ask the \
                      user whether to continue."
            .to_string(),
        "dialog_open" => "A JavaScript dialog is open in the tab and blocks it. Read it and \
                          answer it with browser_dialog (accept or dismiss)."
            .to_string(),
        "navigation" => "The page navigated while acting. Take a new browser_snapshot.".to_string(),
        "debugger_unavailable" => "This needs the extension's optional debugger permission \
                                   (screenshots, console, trusted input). Ask the user to grant \
                                   it in the Mother Claude extension's options."
            .to_string(),
        "permission_needed" => format!(
            "The extension needs a browser permission the user has not granted{}. Ask the user \
             to grant it (the extension shows the prompt).",
            data.get("permission")
                .and_then(Value::as_str)
                .map(|p| format!(" ({p})"))
                .unwrap_or_default()
        ),
        "file_access_off" => FILE_ACCESS_OFF.to_string(),
        "secret_field" => "That is a password, card, one-time-code or other secret field. \
                           Mother Claude never lets a model type into one: ask the user to \
                           type it themselves."
            .to_string(),
        "unsupported" => format!(
            "The extension cannot do this{}. It may need an update.",
            if message.is_empty() {
                String::new()
            } else {
                format!(" ({message})")
            }
        ),
        _ => {
            if message.is_empty() {
                "The browser could not do this.".to_string()
            } else {
                format!("The browser could not do this: {message}")
            }
        }
    };
    ToolError::new(
        code,
        super::redact::text(&format!("{text}{exception}")).into_owned(),
    )
}

// ───────────────────────────────────────────────────────── the session

fn session_of(caller: &Caller) -> Result<String, ToolError> {
    match caller.session_id.as_deref() {
        Some(id) if crate::claude::ids::is_session_id(id) => Ok(id.to_string()),
        _ => Err(no_session()),
    }
}

/// The tab group's title: the session's name and project (a ChatGPT
/// conversation's says so).
pub async fn session_title(state: &AppState, session: &str) -> String {
    let short = || format!("Claude Code {}", &session[..session.len().min(8)]);
    let Some(s) = state.find_session(session).await else {
        return short();
    };
    let name = [Some(s.name.clone()), s.title.clone()]
        .into_iter()
        .flatten()
        .map(|n| n.trim().to_string())
        .find(|n| !n.is_empty() && n != session)
        .unwrap_or_else(short);
    let title = if !s.is_claude() && name != "ChatGPT" {
        format!("ChatGPT · {name}")
    } else if !s.project_name.is_empty() && s.project_name != name {
        format!("{name} · {}", s.project_name)
    } else {
        name
    };
    crate::server::devices::sanitize_label(&title, 80)
}

// ───────────────────────────────────────────────────────── leases

/// A browser's name as the user knows it (its id when it is not paired any
/// more).
pub fn browser_name(state: &AppState, browser: &str) -> String {
    state
        .extension
        .browsers
        .get(browser)
        .map(|b| b.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| browser.to_string())
}

/// The browser to open a lease in: the pinned one, else the one the
/// extension used most recently.
fn pick_browser(state: &AppState) -> Result<Arc<Conn>, ToolError> {
    let ext = &state.extension;
    if let Some(pinned) = ext.settings.get().pinned_browser {
        if let Some(conn) = ext.hub.get(&pinned) {
            return Ok(conn);
        }
        let name = ext
            .browsers
            .get(&pinned)
            .map(|b| b.name)
            .unwrap_or_else(|| "The browser Mother Claude is set to use".into());
        return Err(ToolError::new(
            "no_browser",
            format!(
                "{name} (the browser Mother Claude is set to use) is not connected. Ask the user \
                 to open it (the extension reconnects by itself), or to choose another in \
                 Mother Claude › Browser (Use for new sessions)."
            ),
        ));
    }
    ext.hub.most_recent().ok_or_else(|| no_browser(state))
}

/// A paired browser that is not connected now.
fn browser_away(state: &AppState, browser: &str) -> ToolError {
    ToolError::new(
        "unavailable",
        format!(
            "{} is not connected right now. Ask the user to open it (the extension reconnects \
             by itself), or work in another browser (browser_tabs lists them).",
            browser_name(state, browser)
        ),
    )
}

/// A `tabId` the session has no tab with.
fn not_your_tab(tab: i64) -> ToolError {
    ToolError::new(
        "no_tab",
        format!(
            "tabId {tab} is not one of this session's tabs (it may have closed). List them with \
             browser_tabs."
        ),
    )
}

/// What the user does to let the extension into private windows.
const PRIVATE_HOW: &str = "Ask the user to allow the Mother Claude extension in private \
    windows — Chrome: chrome://extensions › Mother Claude › Details › Allow in Incognito; \
    Edge: edge://extensions › Mother Claude › Details › Allow in InPrivate — then try again.";

/// Whether this browser's extension opens private windows for sessions: one
/// that spans windows (0.1.6 or later) and that the user allowed in
/// private windows, as its hello said (Chrome reloads the extension when
/// that switch changes).
fn check_private(state: &AppState, conn: &Conn) -> Result<(), ToolError> {
    let caps = conn
        .capabilities
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    let name = browser_name(state, &conn.browser);
    if caps.get("windows").and_then(Value::as_bool) != Some(true) {
        return Err(ToolError::new(
            "extension_outdated",
            format!(
                "Private windows need the Mother Claude extension 0.1.6 or later, and {name} \
                 has an older one. Ask the user to update the extension (Mother Claude › \
                 Browser), then try again."
            ),
        ));
    }
    if caps.get("privateWindows").and_then(Value::as_bool) != Some(true) {
        return Err(ToolError::new(
            "private_not_allowed",
            format!("{name} does not let the extension into private windows. {PRIVATE_HOW}"),
        ));
    }
    Ok(())
}

fn new_lease_id() -> String {
    let bytes = crate::server::auth::random_bytes(9);
    let s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("l_{s}")
}

/// Where a call acts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The session's current lease (its active tab, or the tab the call
    /// names by the browser's own id).
    Current,
    /// One of the session's tabs, by the id the session sees.
    Tab(i64),
    /// A browser, by id: the session's lease there, or a new one (in a
    /// private window when `private`).
    Browser { browser: String, private: bool },
}

impl Target {
    /// Where a call goes: the tab it names, else the browser it names, else
    /// the session's current lease.
    pub fn of(call: &Call) -> Self {
        match (call.tab, &call.browser) {
            (Some(t), _) => Target::Tab(t),
            (None, Some(b)) => Target::Browser {
                browser: b.clone(),
                private: call.private == Some(true),
            },
            (None, None) => Target::Current,
        }
    }
}

/// A lease to act in: the lease, its browser's connection and the
/// browser's own id of the tab the call names (`None`: the lease's active
/// tab).
#[derive(Debug, Clone)]
pub struct Leased {
    pub lease: Lease,
    pub conn: Arc<Conn>,
    pub tab: Option<i64>,
}

enum Wait {
    Here(Arc<Conn>),
    /// The lease ended meanwhile (a `freshBrowser` hello, a Stop).
    Gone,
    /// Its browser stayed away.
    Away,
}

/// A lease whose browser is away for the moment waits up to
/// [`RECONNECT_WAIT`] for it: the extension reconnects by itself (its
/// service worker restarted, the network blinked), and a new lease would be
/// a new tab group without the tabs the user connected.
async fn wait_for(state: &AppState, lease: &Lease) -> Wait {
    let ext = &state.extension;
    let deadline = Instant::now() + RECONNECT_WAIT;
    loop {
        if ext.leases.by_id(&lease.id).is_none() {
            return Wait::Gone;
        }
        if let Some(conn) = ext.hub.get(&lease.browser) {
            return Wait::Here(conn);
        }
        if Instant::now() >= deadline {
            return Wait::Away;
        }
        tokio::time::sleep(RECONNECT_POLL).await;
    }
}

/// The session's lease for `target`, and its connection: an existing one,
/// or a new one.
pub async fn ensure_lease(
    state: &AppState,
    session: &str,
    target: &Target,
) -> Result<Leased, ToolError> {
    let ext = &state.extension;
    let lock = ext.lease_lock(session);
    let _held = lock.lock().await;
    match target {
        Target::Current => current_lease(state, session).await,
        Target::Tab(handle) => {
            let (browser, native) = match ext.leases.resolve(*handle) {
                Some(found) => found,
                // An id the desktop never gave out: the current lease's
                // browser's own (as with one browser); the extension says
                // whether the session has that tab.
                None => {
                    let mut leased = current_lease(state, session).await?;
                    ext.leases.handle(&leased.lease.browser, *handle);
                    leased.tab = Some(*handle);
                    return Ok(leased);
                }
            };
            let lease = ext
                .leases
                .get_in(session, &browser)
                .ok_or_else(|| not_your_tab(*handle))?;
            match wait_for(state, &lease).await {
                Wait::Here(conn) => {
                    ext.leases.touch(&lease.id);
                    Ok(Leased {
                        lease,
                        conn,
                        tab: Some(native),
                    })
                }
                Wait::Gone => Err(not_your_tab(*handle)),
                Wait::Away => Err(browser_away(state, &browser)),
            }
        }
        Target::Browser { browser, private } => {
            if let Some(lease) = ext.leases.get_in(session, browser) {
                match wait_for(state, &lease).await {
                    Wait::Here(conn) => {
                        ext.leases.touch(&lease.id);
                        return Ok(Leased {
                            lease,
                            conn,
                            tab: None,
                        });
                    }
                    Wait::Gone => {}
                    Wait::Away => return Err(browser_away(state, browser)),
                }
            }
            let conn = ext
                .hub
                .get(browser)
                .ok_or_else(|| browser_away(state, browser))?;
            if *private {
                check_private(state, &conn)?;
            }
            let lease = open_lease(state, session, &conn, *private).await?;
            Ok(Leased {
                lease,
                conn,
                tab: None,
            })
        }
    }
}

/// The session's current lease, or a new one: one whose browser stayed away
/// goes, and the next one is tried — the session keeps working wherever it
/// can act.
async fn current_lease(state: &AppState, session: &str) -> Result<Leased, ToolError> {
    let ext = &state.extension;
    loop {
        let Some(lease) = ext.leases.get(session) else {
            let conn = pick_browser(state)?;
            let lease = open_lease(state, session, &conn, false).await?;
            return Ok(Leased {
                lease,
                conn,
                tab: None,
            });
        };
        match wait_for(state, &lease).await {
            Wait::Here(conn) => {
                ext.leases.touch(&lease.id);
                return Ok(Leased {
                    lease,
                    conn,
                    tab: None,
                });
            }
            Wait::Gone => {}
            Wait::Away => {
                ext.leases.remove_lease(&lease.id);
            }
        }
    }
}

/// The session's lease in the browser `conn` is: the one it has there, or a
/// new one, made its current one. The user chose this browser (the side
/// panel's Connect): a Stop of the session lifts; its leases in other
/// browsers stay.
pub async fn lease_in(
    state: &AppState,
    session: &str,
    conn: &Arc<Conn>,
) -> Result<Lease, ToolError> {
    let ext = &state.extension;
    let lock = ext.lease_lock(session);
    let _held = lock.lock().await;
    if ext.leases.stopped(session).is_some() && ext.leases.resume(session) {
        super::activity::audit_change(
            state,
            None,
            "browser.resume",
            json!({ "session": session, "browser": conn.browser, "by": "connect" }),
        );
    }
    if let Some(lease) = ext.leases.get_in(session, &conn.browser) {
        ext.leases.touch(&lease.id);
        ext.leases.make_current(&lease.id);
        return Ok(lease);
    }
    open_lease(state, session, conn, false).await
}

/// `lease.open` → `lease.opened` (its first group in a private window when
/// `private`).
async fn open_lease(
    state: &AppState,
    session: &str,
    conn: &Arc<Conn>,
    private: bool,
) -> Result<Lease, ToolError> {
    let ext = &state.extension;
    let id = new_lease_id();
    let title = session_title(state, session).await;
    let color = ext.leases.pick_color(&conn.browser);
    let req = ext.hub.request_id("r");
    let mut frame = json!({
        "type": "lease.open",
        "id": req,
        "lease": id,
        "session": { "id": session, "title": title },
        "color": color,
    });
    if private {
        frame["private"] = json!(true);
    }
    let reply = conn
        .request(&req, Some(&id), &frame, LEASE_OPEN_TIMEOUT)
        .await
        .map_err(|e| match e {
            RequestError::Timeout => ToolError::new(
                "unavailable",
                "The browser did not open a tab group for this session in time. Ask the user \
                 to check the browser, then try again.",
            ),
            RequestError::Disconnected => tool_error(&CmdError::Disconnected, None),
        })?;
    let group_id = match reply.get("type").and_then(Value::as_str) {
        Some("lease.opened") => reply.get("groupId").and_then(Value::as_i64),
        _ => {
            let e = reply_error(&reply);
            return Err(tool_error(&e, None));
        }
    };
    let now = crate::claude::registry::now_ms();
    let lease = Lease {
        id,
        session: session.to_string(),
        title,
        browser: conn.browser.clone(),
        color: color.to_string(),
        group_id,
        opened_at: now,
        last_used: now,
        active_tab: None,
    };
    ext.leases.insert(lease.clone());
    lifecycle(state, &lease, "lease.open", "ok");
    super::push_state(state, &lease.browser);
    super::notify(state, "leases");
    Ok(lease)
}

/// The browser was closed and started again (`hello` with `freshBrowser`):
/// the leases it held went with it. They end here and now, before its
/// `state` (which then names none of them, so the extension adopts nothing
/// from before); their approvals are withdrawn after. Its tabs are not its
/// any more: no `lease.close` goes to it. The sessions' leases in other
/// browsers stay.
pub fn browser_restarted(state: &AppState, browser: &str) {
    let gone = state.extension.leases.remove_browser(browser);
    if gone.is_empty() {
        return;
    }
    for lease in &gone {
        lifecycle(state, lease, "lease.close", "browser closed");
    }
    let st = state.clone();
    tokio::spawn(async move {
        for lease in gone {
            withdraw_lease_approvals(&st, &lease.id, "browser closed").await;
        }
    });
    super::notify(state, "leases");
}

/// Send `lease.close` (best effort, not awaited): the extension ungroups
/// the lease's tabs.
fn send_lease_close(state: &AppState, conn: Arc<Conn>, lease: &str) {
    let req = state.extension.hub.request_id("r");
    let frame = json!({
        "type": "lease.close",
        "id": req,
        "lease": lease,
        "closeTabs": false,
    });
    tokio::spawn(async move {
        let _ = conn
            .request(&req, None, &frame, Duration::from_secs(5))
            .await;
    });
}

/// End a lease (`lease.close`, best effort): the user removed its browser.
pub async fn close_lease(state: &AppState, lease: &Lease, why: &str) {
    let ext = &state.extension;
    if ext.leases.remove_lease(&lease.id).is_none() {
        return;
    }
    withdraw_lease_approvals(state, &lease.id, why).await;
    if let Some(conn) = ext.hub.get(&lease.browser) {
        conn.fail_lease(&lease.id, "stopped", why);
        send_lease_close(state, conn, &lease.id);
    }
    lifecycle(state, lease, "lease.close", why);
    super::push_state(state, &lease.browser);
    super::notify(state, "leases");
}

/// The user pressed Stop (a side panel's `lease.revoked` for `pressed`, or
/// the desktop): in every browser the session works in, in-flight commands
/// fail `stopped` and its lease ends; its commands are refused for a minute,
/// its approvals go.
pub async fn stop_session(
    state: &AppState,
    session: &str,
    by: &str,
    pressed: Option<&Lease>,
) -> Option<Stop> {
    let ext = &state.extension;
    let gone = ext.leases.remove(session);
    // Where it was pressed: that lease's browser, else the session's
    // current lease's (the first `remove` gives), else the browser used last.
    let first = pressed.or(gone.first());
    let browser = first
        .map(|l| l.browser.clone())
        .or_else(|| ext.hub.most_recent().map(|c| c.browser.clone()))?;
    let stop = ext
        .leases
        .stop(session, &browser, first.map(|l| l.id.as_str()), by);
    for lease in &gone {
        if lease.browser != browser {
            ext.leases.note_stop_in(&lease.browser);
        }
        if let Some(conn) = ext.hub.get(&lease.browser) {
            conn.fail_lease(&lease.id, "stopped", "The user pressed Stop.");
            // The side panel that pressed it has ended its lease itself.
            if !(by == "user" && pressed.is_some_and(|p| p.id == lease.id)) {
                send_lease_close(state, conn, &lease.id);
            }
        }
        lifecycle(state, lease, "stop", by);
    }
    withdraw_approvals(state, session, "stopped by the user").await;
    super::push_state(state, &browser);
    for lease in &gone {
        if lease.browser != browser {
            super::push_state(state, &lease.browser);
        }
    }
    super::notify(state, "leases");
    Some(stop)
}

async fn withdraw_approvals(state: &AppState, session: &str, why: &str) {
    let ids: Vec<String> = state
        .extension
        .approvals_for(None)
        .into_iter()
        .filter(|a| a.session == session)
        .map(|a| a.id)
        .collect();
    for id in ids {
        pending::withdraw(state, &id, why).await;
    }
}

/// The approvals one lease waits for (the session's others stay).
async fn withdraw_lease_approvals(state: &AppState, lease: &str, why: &str) {
    let ids: Vec<String> = state
        .extension
        .approvals_for(None)
        .into_iter()
        .filter(|a| a.lease == lease)
        .map(|a| a.id)
        .collect();
    for id in ids {
        pending::withdraw(state, &id, why).await;
    }
}

fn lifecycle(state: &AppState, lease: &Lease, step: &str, outcome: &str) {
    activity::record(
        state,
        Entry {
            at: crate::claude::registry::now_ms(),
            session: lease.session.clone(),
            tool: step.to_string(),
            action: None,
            origin: None,
            page: None,
            outcome: outcome.to_string(),
            code: None,
            approved: false,
            ms: None,
            browser: Some(lease.browser.clone()),
        },
    );
}

// ───────────────────────────────────────────────────────── commands

fn reply_error(reply: &Value) -> CmdError {
    let err = reply.get("error");
    let pick = |k: &str| {
        err.and_then(|e| e.get(k))
            .or_else(|| reply.get(k))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(500)
            .collect::<String>()
    };
    let code = pick("code");
    CmdError::Ext {
        code: if code.is_empty() {
            "internal".into()
        } else {
            code
        },
        message: pick("message"),
        data: err
            .and_then(|e| e.get("data"))
            .or_else(|| reply.get("data"))
            .cloned()
            .unwrap_or(Value::Null),
    }
}

/// Send one `command` and read its `result`.
pub async fn command(
    state: &AppState,
    conn: &Conn,
    lease: &str,
    tab: Option<i64>,
    action: &str,
    params: &Value,
    timeout_ms: u64,
) -> Result<Value, CmdError> {
    let id = state.extension.hub.request_id("c");
    let mut frame = json!({
        "type": "command",
        "id": id,
        "lease": lease,
        "action": action,
        "params": params,
        "timeoutMs": timeout_ms,
    });
    if let Some(t) = tab {
        frame["tabId"] = json!(t);
    }
    let deadline = Duration::from_millis(timeout_ms) + GRACE;
    let reply = conn
        .request(&id, Some(lease), &frame, deadline)
        .await
        .map_err(|e| match e {
            RequestError::Timeout => CmdError::Timeout,
            RequestError::Disconnected => CmdError::Disconnected,
        })?;
    conn.mark_active();
    match reply.get("type").and_then(Value::as_str) {
        Some("result") if reply.get("ok").and_then(Value::as_bool) == Some(true) => Ok(reply
            .get("data")
            .cloned()
            .filter(|d| !d.is_null())
            .unwrap_or_else(|| json!({}))),
        _ => Err(reply_error(&reply)),
    }
}

/// Ask the extension which tabs the lease has (and learn them).
async fn refresh_tabs(state: &AppState, lease: &Lease, conn: &Conn) {
    if let Ok(data) = command(state, conn, &lease.id, None, "tabs.list", &json!({}), 5000).await {
        learn(state, lease, None, "tabs.list", &json!({}), &data);
    }
}

/// What a result teaches about the lease's tabs (`tab`, the tabs in
/// `params` and `data`: the browser's own ids).
fn learn(
    state: &AppState,
    lease: &Lease,
    tab: Option<i64>,
    action: &str,
    params: &Value,
    data: &Value,
) {
    let leases = &state.extension.leases;
    let id = lease.id.as_str();
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let private = |v: &Value| v.get("private").and_then(Value::as_bool);
    let key = leases.tab_key(id, tab);
    match action {
        "type" | "fill" | "press" => leases.with_tab(id, key, |info| info.did.wrote = true),
        "upload" => leases.with_tab(id, key, |info| info.did.gave = true),
        _ => {}
    }
    match action {
        "tabs.list" => {
            for t in data
                .get("tabs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(tab) = t.get("tabId").and_then(Value::as_i64) else {
                    continue;
                };
                if t.get("inLease").and_then(Value::as_bool) == Some(false) {
                    continue;
                }
                if t.get("active").and_then(Value::as_bool) == Some(true)
                    && leases.by_id(id).and_then(|l| l.active_tab).is_none()
                {
                    leases.set_active(id, tab);
                }
                leases.with_tab(id, tab, |info| {
                    info.navigated(s(t, "url"), s(t, "title"));
                    if let Some(p) = private(t) {
                        info.private = p;
                    }
                });
            }
        }
        "tabs.open" => {
            if let Some(tab) = data.get("tabId").and_then(Value::as_i64) {
                if params.get("active").and_then(Value::as_bool) != Some(false) {
                    leases.set_active(id, tab);
                    leases.make_current(id);
                }
                leases.with_tab(id, tab, |info| {
                    info.navigated(s(data, "url"), s(data, "title"));
                    if let Some(p) = private(data).or_else(|| private(params)) {
                        info.private = p;
                    }
                });
            }
        }
        "tabs.select" => {
            if let Some(tab) = params.get("tabId").and_then(Value::as_i64) {
                leases.set_active(id, tab);
                leases.make_current(id);
            }
        }
        "tabs.close" => {
            if let Some(tab) = params.get("tabId").and_then(Value::as_i64) {
                leases.close_tab(id, tab);
            }
        }
        "navigate" | "back" | "forward" | "reload" => leases.with_tab(id, key, |info| {
            if action == "reload" {
                info.refs.clear();
                info.secret_fields = false;
            }
            info.navigated(s(data, "url"), s(data, "title"));
        }),
        "snapshot" => leases.with_tab(id, key, |info| {
            info.navigated(s(data, "url"), s(data, "title"));
            if let Some(tree) = data.get("snapshot").and_then(Value::as_str) {
                info.learn_snapshot(tree, true);
            }
        }),
        "read" => leases.with_tab(id, key, |info| {
            info.navigated(s(data, "url"), s(data, "title"))
        }),
        "find" => {
            if let Some(m) = data.get("matches").and_then(Value::as_array) {
                leases.with_tab(id, key, |info| info.learn_matches(m));
            }
        }
        "dialog" => leases.with_tab(id, key, |info| info.dialog = None),
        // An action's result may name the page it ended on, what changed, a
        // dialog it opened and a tab it opened (a `target=_blank` link, in
        // the same window: as private as the tab it came from).
        _ if danger::class_of(action) == Class::Act => {
            let opener_private = leases.with_tab(id, key, |info| {
                if data.get("url").is_some() {
                    info.navigated(s(data, "url"), s(data, "title"));
                }
                if let Some(tree) = data.get("snapshot").and_then(Value::as_str) {
                    info.learn_snapshot(tree, false);
                }
                if let Some(d) = data.get("dialog").filter(|d| d.is_object()) {
                    info.dialog = Some(super::page::Dialog {
                        kind: s(d, "kind").unwrap_or_else(|| "alert".into()),
                        message: super::redact::text(
                            d.get("message").and_then(Value::as_str).unwrap_or_default(),
                        )
                        .chars()
                        .take(300)
                        .collect(),
                    });
                }
                info.private
            });
            let new_tab = data.get("newTab");
            if let Some(tab) = new_tab.and_then(|t| t.get("tabId")).and_then(Value::as_i64) {
                let url = new_tab.and_then(|t| s(t, "url"));
                leases.with_tab(id, tab, |info| {
                    info.navigated(url, None);
                    info.private = opener_private;
                });
            }
        }
        _ => {}
    }
}

/// The result as the session sees it: every tab id in it (the browser's
/// own) becomes the id the session uses ([`super::leases::Leases::handle`]).
fn present(state: &AppState, browser: &str, action: &str, data: &mut Value) {
    let leases = &state.extension.leases;
    let swap = |v: &mut Value| {
        if let Some(t) = v.get("tabId").and_then(Value::as_i64) {
            v["tabId"] = json!(leases.handle(browser, t));
        }
    };
    match action {
        "tabs.list" => {
            if let Some(tabs) = data.get_mut("tabs").and_then(Value::as_array_mut) {
                tabs.iter_mut().for_each(swap);
            }
        }
        "tabs.open" => swap(data),
        _ => {
            if let Some(t) = data.get_mut("newTab").filter(|t| t.is_object()) {
                swap(t);
            }
        }
    }
}

/// `tabs.list` of the current lease, and of every other lease the session
/// has: each tab says its browser (`browser`, an id), and only the current
/// lease's active tab is `active` (commands without a `tabId` go there). A
/// browser away for the moment is left out, not waited for.
async fn list_everywhere(
    state: &AppState,
    session: &str,
    leased: &Leased,
    mut data: Value,
) -> Value {
    let ext = &state.extension;
    let tag = |data: &mut Value, browser: &str, current: bool| {
        if let Some(tabs) = data.get_mut("tabs").and_then(Value::as_array_mut) {
            for t in tabs.iter_mut() {
                t["browser"] = json!(browser);
                if !current {
                    t["active"] = json!(false);
                }
            }
        }
    };
    let current = ext.leases.get(session).map(|l| l.id);
    tag(
        &mut data,
        &leased.lease.browser,
        current.as_deref() == Some(leased.lease.id.as_str()),
    );
    for lease in ext.leases.of_session(session) {
        if lease.id == leased.lease.id {
            continue;
        }
        let Some(conn) = ext.hub.get(&lease.browser) else {
            continue;
        };
        let Ok(mut more) =
            command(state, &conn, &lease.id, None, "tabs.list", &json!({}), 5000).await
        else {
            continue;
        };
        learn(state, &lease, None, "tabs.list", &json!({}), &more);
        present(state, &lease.browser, "tabs.list", &mut more);
        tag(&mut more, &lease.browser, false);
        let extra = more
            .get("tabs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        match data.get_mut("tabs").and_then(Value::as_array_mut) {
            Some(all) => all.extend(extra),
            None => data["tabs"] = json!(extra),
        }
    }
    data
}

/// The browsers a session can work in (`browser_tabs` list): each paired
/// one's id and name, whether it is connected, whether the session has tabs
/// there and works there now, and — for an extension that spans windows —
/// whether it may open private windows.
pub fn browsers_for(state: &AppState, session: Option<&str>) -> Vec<Value> {
    let ext = &state.extension;
    let current = session.and_then(|s| ext.leases.get(s)).map(|l| l.browser);
    let mut list = ext.browsers.list();
    list.retain(|b| !b.revoked);
    list.into_iter()
        .map(|b| {
            let conn = ext.hub.get(&b.id);
            let caps = conn
                .as_ref()
                .and_then(|c| c.capabilities.lock().ok().map(|c| c.clone()))
                .unwrap_or_default();
            let mut out = json!({
                "id": b.id,
                "name": browser_name(state, &b.id),
                "connected": conn.is_some(),
            });
            if session.is_some_and(|s| ext.leases.get_in(s, &b.id).is_some()) {
                out["inUse"] = json!(true);
            }
            if current.as_deref() == Some(b.id.as_str()) {
                out["current"] = json!(true);
            }
            if caps.get("windows").and_then(Value::as_bool) == Some(true) {
                out["privateWindows"] =
                    json!(caps.get("privateWindows").and_then(Value::as_bool) == Some(true));
            }
            out
        })
        .collect()
}

/// The paired browser a session named (`browser_tabs` open `browser`): its
/// id, or its name (any case), or the one name that holds the words (say
/// "edge").
pub fn resolve_browser(state: &AppState, wanted: &str) -> Result<String, ToolError> {
    let wanted = wanted.trim();
    let mut list = state.extension.browsers.list();
    list.retain(|b| !b.revoked);
    if let Some(b) = list.iter().find(|b| b.id == wanted) {
        return Ok(b.id.clone());
    }
    let lower = wanted.to_lowercase();
    let named: Vec<&super::store::BrowserView> = list
        .iter()
        .filter(|b| b.name.trim().to_lowercase() == lower)
        .collect();
    let named = if named.is_empty() {
        list.iter()
            .filter(|b| !lower.is_empty() && b.name.to_lowercase().contains(&lower))
            .collect()
    } else {
        named
    };
    match named.as_slice() {
        [one] => Ok(one.id.clone()),
        _ => {
            let names: Vec<String> = list
                .iter()
                .map(|b| format!("{} ({})", browser_name(state, &b.id), b.id))
                .collect();
            Err(ToolError::invalid(if list.is_empty() {
                "No browser is paired with Mother Claude.".to_string()
            } else if named.is_empty() {
                format!(
                    "No paired browser is called “{}”. The paired ones: {}.",
                    clip(wanted, 60),
                    names.join(", ")
                )
            } else {
                format!(
                    "More than one paired browser matches “{}”: name one by its id. The paired \
                     ones: {}.",
                    clip(wanted, 60),
                    names.join(", ")
                )
            }))
        }
    }
}

// ───────────────────────────────────────────────────────── approvals

fn host_label(origin: Option<&str>) -> String {
    origin.map(sites::host_of).unwrap_or("the page").to_string()
}

pub(super) fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The card's title: "Click “Sign in” on github.com", "Open www.paypal.com".
fn approval_title(call: &Call, tab: Option<&TabInfo>, origin: Option<&str>) -> String {
    let host = host_label(origin);
    if danger::class_of(call.action) == Class::Navigate {
        return format!("{} {host}", call.summary);
    }
    let element = call.params.get("ref").and_then(Value::as_str).map(|r| {
        match tab.and_then(|t| t.get(r)).filter(|i| !i.name.is_empty()) {
            Some(i) => format!("“{}”", clip(&i.name, 60)),
            None => r.to_string(),
        }
    });
    match element {
        Some(e) => format!("{} {e} on {host}", call.summary),
        None => format!("{} on {host}", call.summary),
    }
}

/// What a person is asked about: where, why, and what is written there when
/// it could go out in their name.
struct Asked<'a> {
    page_url: Option<&'a str>,
    tab: Option<&'a TabInfo>,
    dangers: &'a [Danger],
    written: Vec<&'a speaks::Editor>,
}

/// Fields a card shows what is written in; it says how many more there are.
const WRITTEN_MAX: usize = 8;

/// A text as a person must be able to judge it: whole, or it says what is
/// missing.
fn said(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => text.to_string(),
        Some((at, _)) => {
            let more = text[at..].chars().count();
            format!("{}… (+{more} characters)", &text[..at])
        }
    }
}

/// What the card shows: the action, where, the element, and what would be
/// typed (fields the model may type into only — secret fields are refused
/// before this). The audit log never sees any of it.
fn approval_input(call: &Call, asked: &Asked<'_>, browser: &str) -> Value {
    let Asked {
        page_url,
        tab,
        dangers,
        ref written,
    } = *asked;
    let p = &call.params;
    let element = p.get("ref").and_then(Value::as_str).and_then(|r| {
        let info = tab?.get(r)?;
        Some(json!({ "ref": r, "role": info.role, "name": info.name }))
    });
    let mut out = json!({
        "action": call.action,
        "browser": browser,
        "reasons": dangers.iter().map(|d| d.text.clone()).collect::<Vec<_>>(),
    });
    if !written.is_empty() {
        let shown = written
            .iter()
            .take(WRITTEN_MAX)
            .map(|e| match e.name.trim() {
                "" => json!({ "text": said(e.text.trim(), 4000) }),
                name => json!({ "name": clip(name, 100), "text": said(e.text.trim(), 4000) }),
            });
        out["written"] = json!(shown.collect::<Vec<_>>());
        let more = written.len().saturating_sub(WRITTEN_MAX);
        if more > 0 {
            out["writtenMore"] = json!(more);
        }
    }
    // A private (incognito, InPrivate) window: the card says so.
    if tab.is_some_and(|t| t.private) || call.private == Some(true) {
        out["private"] = json!(true);
    }
    let url = call.target_url.as_deref().or(page_url);
    if let Some(u) = url.and_then(sites::url_without_query) {
        out["url"] = json!(u);
    }
    if let Some(o) = url.and_then(sites::origin_of) {
        out["origin"] = json!(o);
    }
    if let Some(e) = element {
        out["element"] = e;
    } else if let Some(sel) = p.get("selector").and_then(Value::as_str) {
        out["selector"] = json!(clip(sel, 200));
    }
    match call.action {
        "type" => {
            if let Some(t) = p.get("text").and_then(Value::as_str) {
                out["text"] = json!(said(t, 4000));
            }
            out["submit"] = json!(p.get("submit").and_then(Value::as_bool).unwrap_or(false));
        }
        "fill" => {
            let fields: Vec<Value> = p
                .get("fields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|f| {
                    let r = f.get("ref").and_then(Value::as_str).unwrap_or_default();
                    let name = tab
                        .and_then(|t| t.get(r))
                        .map(|i| i.name.clone())
                        .unwrap_or_default();
                    let value = f
                        .get("value")
                        .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                        .unwrap_or_default();
                    json!({ "ref": r, "name": name, "value": said(&value, 1000) })
                })
                .collect();
            out["fields"] = json!(fields);
            out["submit"] = json!(p.get("submit").and_then(Value::as_bool).unwrap_or(false));
        }
        "press" => out["key"] = p.get("key").cloned().unwrap_or(Value::Null),
        "eval" => {
            let expr = p
                .get("expression")
                .and_then(Value::as_str)
                .unwrap_or_default();
            out["expression"] = json!(clip(expr, 4000));
            let lower = expr.to_ascii_lowercase();
            if [
                "cookie",
                "localstorage",
                "sessionstorage",
                "indexeddb",
                "credentials",
            ]
            .iter()
            .any(|k| lower.contains(k))
            {
                out["touchesStorage"] = json!(true);
            }
        }
        // What it touches, never the value (the audit log sees none of it
        // either).
        "cookies" | "cookies.set" | "cookies.delete" | "storage" | "storage.set"
        | "storage.remove" | "storage.clear" => {
            for key in ["name", "area", "key", "db", "store"] {
                if let Some(v) = p.get(key).and_then(Value::as_str) {
                    out[key] = json!(clip(v, 200));
                }
            }
            if let Some(v) = p.get("values").and_then(Value::as_bool) {
                out["values"] = json!(v);
            }
            // `export`: which cookies go into the file (never their values).
            if p.get("export").and_then(Value::as_bool) == Some(true) {
                out["export"] = json!(true);
                let names: Vec<Value> = p
                    .get("names")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .take(50)
                    .map(|n| json!(clip(n, 100)))
                    .collect();
                if !names.is_empty() {
                    out["names"] = json!(names);
                }
            }
        }
        "upload" => {
            out["files"] = json!(call
                .upload
                .iter()
                .flatten()
                .map(|f| json!({ "name": f.name, "size": f.size }))
                .collect::<Vec<_>>());
        }
        _ => {}
    }
    out
}

/// The "always allow …" suggestion for the reasons a grant can cover.
fn grant_suggestion(dangers: &[Danger]) -> Option<PermissionSuggestion> {
    if dangers
        .iter()
        .any(|d| d.kind.grant().is_none() || d.origin.is_empty())
    {
        return None;
    }
    let grants: Vec<(GrantAction, &str)> = dangers
        .iter()
        .filter_map(|d| d.kind.grant().map(|g| (g, d.origin.as_str())))
        .collect();
    let first = grants.first()?;
    let what = grants
        .iter()
        .map(|(g, _)| g.label())
        .collect::<Vec<_>>()
        .join(", ");
    Some(PermissionSuggestion {
        index: 0,
        label: format!("Always allow sessions to {what} on {}", first.1),
        kind: "browserGrant".into(),
        destination: Some("browser".into()),
        standing: true,
        raw: json!({
            "type": "browserGrant",
            "grants": grants
                .iter()
                .map(|(g, o)| json!({ "action": g.as_str(), "origin": o }))
                .collect::<Vec<_>>(),
        }),
    })
}

/// Create the grants of a chosen "always allow" suggestion.
fn apply_grants(state: &AppState, raw: &Value, by: &str) {
    let grants = raw
        .get("grants")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for g in grants {
        let action = g
            .get("action")
            .and_then(Value::as_str)
            .and_then(GrantAction::parse);
        let origin = g
            .get("origin")
            .and_then(Value::as_str)
            .and_then(sites::origin_of);
        if let (Some(action), Some(origin)) = (action, origin) {
            let _ = add_grant(state, action, &origin, by, None);
        }
    }
}

/// Add a standing grant (audited). Its id.
pub fn add_grant(
    state: &AppState,
    action: GrantAction,
    origin: &str,
    by: &str,
    ctx: Option<&crate::server::context::ClientContext>,
) -> Result<String, String> {
    let id = state.extension.settings.update(|s| {
        if let Some(g) = s.grant_for(action, origin) {
            return Ok(g.id.clone());
        }
        let id = format!("g_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        s.grants.push(sites::Grant {
            id: id.clone(),
            action,
            origin: origin.to_string(),
            created_at: crate::claude::registry::now_ms(),
            created_by: crate::server::devices::sanitize_label(by, 64),
        });
        Ok(id)
    })?;
    activity::audit_change(
        state,
        ctx,
        "browser.grant.add",
        json!({ "grant": id, "action": action.as_str(), "origin": origin, "by": by }),
    );
    super::notify(state, "grants");
    Ok(id)
}

/// A browser approval the side panel and the Browser page see while it
/// waits — forgotten however the wait ends (answered, withdrawn, timed out,
/// or its caller gone: its future dropped).
struct Tracked {
    state: AppState,
    id: String,
    browser: String,
}

impl Tracked {
    fn new(state: &AppState, approval: Approval) -> Self {
        let (id, browser) = (approval.id.clone(), approval.browser.clone());
        state.extension.track_approval(approval);
        super::push_state(state, &browser);
        super::notify(state, "approvals");
        Self {
            state: state.clone(),
            id,
            browser,
        }
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.state.extension.untrack_approval(&self.id);
        super::push_state(&self.state, &self.browser);
        super::notify(&self.state, "approvals");
    }
}

/// One audit line per settled approval, whoever answered it (the desktop, a
/// device, the side panel) or nobody: never its values.
fn audit_approval(
    state: &AppState,
    id: &str,
    session: &str,
    call: &Call,
    origin: Option<&str>,
    end: &WaitEnd,
) {
    let outcome = match end {
        WaitEnd::Decided(d) if d.is_allow() => "allowed",
        WaitEnd::Decided(_) => "denied",
        WaitEnd::TimedOut => "timeout",
        WaitEnd::Closed => "withdrawn",
    };
    let by = state.pending.resolution(id).and_then(|r| r.by);
    activity::audit_change(
        state,
        None,
        "browser.approval",
        json!({
            "pending": id,
            "session": session,
            "tool": call.tool,
            "action": call.action,
            "origin": origin,
            "outcome": outcome,
            "by": by,
        }),
    );
}

/// Ask a person; `Ok` when they allowed it.
async fn approve(
    state: &AppState,
    session: &str,
    leased: &Leased,
    call: &Call,
    asked: &Asked<'_>,
) -> Result<(), ToolError> {
    let ext = &state.extension;
    let Asked {
        page_url,
        tab,
        dangers,
        ..
    } = *asked;
    let (lease, conn) = (&leased.lease, &leased.conn);
    // Show the user what is about to be touched (best effort, not awaited).
    if let Some(r) = call.params.get("ref").and_then(Value::as_str) {
        let id = ext.hub.request_id("c");
        let mut frame = json!({
            "type": "command",
            "id": id,
            "lease": lease.id,
            "action": "highlight",
            "params": { "ref": r, "ms": 1500 },
            "timeoutMs": 3000,
        });
        if let Some(t) = leased.tab {
            frame["tabId"] = json!(t);
        }
        let (conn, lease_id) = (conn.clone(), lease.id.clone());
        tokio::spawn(async move {
            let _ = conn
                .request(&id, Some(&lease_id), &frame, Duration::from_secs(4))
                .await;
        });
    }
    let browser = ext
        .browsers
        .get(&lease.browser)
        .map(|b| b.name)
        .unwrap_or_else(|| "the browser".into());
    let origin = call
        .target_url
        .as_deref()
        .or(page_url)
        .and_then(sites::origin_of);
    let title = clip(&approval_title(call, tab, origin.as_deref()), 200);
    let reasons = dangers
        .iter()
        .map(|d| d.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let suggestion = grant_suggestion(dangers);
    let item = PendingItem {
        session_id: session.to_string(),
        kind: PendingKind::Permission,
        source: PendingSource::Browser,
        tool_name: Some(call.tool.to_string()),
        title: title.clone(),
        detail: Some(reasons.clone()),
        input: Some(approval_input(call, asked, &browser)),
        suggestions: suggestion.iter().cloned().collect(),
        dangerous: true,
        dangerous_reason: Some(reasons.clone()),
        ..Default::default()
    };
    let (guard, rx) = pending::raise(state, item).await;
    let id = guard.id().to_string();
    let tracked = Tracked::new(
        state,
        Approval {
            id: id.clone(),
            browser: lease.browser.clone(),
            lease: lease.id.clone(),
            session: session.to_string(),
            summary: title.clone(),
            detail: Some(reasons),
            created_at: crate::claude::registry::now_ms(),
        },
    );
    let end = pending::wait_end(rx, APPROVAL_TIMEOUT).await;
    drop(tracked);
    audit_approval(state, &id, session, call, origin.as_deref(), &end);
    match end {
        WaitEnd::Decided(d) if d.is_allow() => {
            if let (Some(_), Some(s)) = (d.suggestion, &suggestion) {
                let by = state
                    .pending
                    .resolution(&id)
                    .and_then(|r| r.by)
                    .and_then(|b| b.name)
                    .unwrap_or_else(|| crate::claude::paths::machine_noun().into());
                apply_grants(state, &s.raw, &by);
            }
            Ok(())
        }
        WaitEnd::Decided(d) => {
            let note = d
                .message
                .filter(|m| !m.trim().is_empty())
                .map(|m| format!(" Their note: {}", clip(m.trim(), 500)))
                .unwrap_or_default();
            Err(ToolError::new(
                "denied",
                format!(
                    "The user denied this browser action ({title}). Don't retry it; ask the \
                     user what to do instead.{note}"
                ),
            ))
        }
        WaitEnd::TimedOut => {
            guard.expire();
            Err(ToolError::new(
                "approval_timeout",
                format!(
                    "Nobody approved this browser action ({title}) within {} minutes. Ask the \
                     user to approve it in Mother Claude or the extension's side panel, then \
                     try again.",
                    APPROVAL_TIMEOUT.as_secs() / 60
                ),
            ))
        }
        WaitEnd::Closed => match ext.leases.stopped(session) {
            Some(stop) => Err(stopped(&stop)),
            None => Err(ToolError::new(
                "cancelled",
                "The approval for this browser action was withdrawn (the session's browser use \
                 ended). Try again if it is still needed.",
            )),
        },
    }
}

/// What the page is like where the action lands, now (`inspect`): for the
/// actions that can speak in the person's name, from an extension that tells.
async fn look(
    state: &AppState,
    leased: &Leased,
    call: &Call,
) -> Result<Option<speaks::Seen>, ToolError> {
    let tells = leased
        .conn
        .capabilities
        .lock()
        .is_ok_and(|c| c.get("inspect").and_then(Value::as_bool) == Some(true));
    let asks = matches!(
        call.action,
        "click" | "dblclick" | "drag" | "press" | "type" | "fill" | "upload"
    );
    if !tells || !asks {
        return Ok(None);
    }
    let mut at = json!({});
    for key in ["ref", "selector", "trusted"] {
        if let Some(v) = call.params.get(key) {
            at[key] = v.clone();
        }
    }
    let data = command(
        state,
        &leased.conn,
        &leased.lease.id,
        leased.tab,
        "inspect",
        &at,
        10_000,
    )
    .await
    .map_err(|e| tool_error(&e, None))?;
    Ok(Some(serde_json::from_value(data).unwrap_or_default()))
}

// ───────────────────────────────────────────────────────── perform

/// Run one tool call end to end (see the module docs).
pub async fn perform(ctx: &ToolCtx, call: Call) -> Result<Done, ToolError> {
    let state = &ctx.state;
    let session = session_of(&ctx.caller)?;
    let started = Instant::now();
    let mut approved = false;
    let mut origin_seen: Option<String> = None;
    let mut browser: Option<String> = None;
    let result = run(
        state,
        &session,
        &call,
        &mut approved,
        &mut origin_seen,
        &mut browser,
    )
    .await;
    let (outcome, code) = match &result {
        Ok(_) => ("ok".to_string(), None),
        Err(e) => {
            let outcome = match e.code.as_str() {
                "denied" | "stopped" | "approval_timeout" => e.code.clone(),
                "site_off" | "site_read_only" | "secret_field" | "upload_refused"
                | "screenshots_off" | "not_a_site" | "file_access_off" | "extension_outdated" => {
                    "refused".to_string()
                }
                _ => "error".to_string(),
            };
            (outcome, Some(e.code.clone()))
        }
    };
    let page = match &result {
        Ok(done) => done.url.as_deref().and_then(sites::url_without_query),
        Err(_) => None,
    }
    .or_else(|| origin_seen.clone());
    activity::record(
        state,
        Entry {
            at: crate::claude::registry::now_ms(),
            session: session.clone(),
            tool: call.tool.to_string(),
            action: Some(call.action.to_string()),
            origin: page.as_deref().and_then(sites::origin_of).or(origin_seen),
            page,
            outcome,
            code,
            approved,
            ms: Some(started.elapsed().as_millis() as u64),
            browser,
        },
    );
    result
}

async fn run(
    state: &AppState,
    session: &str,
    call: &Call,
    approved: &mut bool,
    origin_seen: &mut Option<String>,
    browser: &mut Option<String>,
) -> Result<Done, ToolError> {
    let ext = &state.extension;
    if let Some(stop) = ext.leases.stopped(session) {
        return Err(stopped(&stop));
    }
    // A private tab asked for with no browser named: in the browser the
    // session works in now (else the one a new lease would take).
    let target = match Target::of(call) {
        Target::Current if call.private == Some(true) => Target::Browser {
            browser: match ext.leases.get(session) {
                Some(l) => l.browser,
                None => pick_browser(state)?.browser.clone(),
            },
            private: true,
        },
        t => t,
    };
    let mut leased = ensure_lease(state, session, &target).await?;
    *browser = Some(leased.lease.browser.clone());
    if call.private == Some(true) {
        check_private(state, &leased.conn)?;
    }
    let class = danger::class_of(call.action);

    // The page.
    let concerns_page = matches!(class, Class::Observe | Class::Act | Class::History);
    let page_of = |l: &Leased| {
        ext.leases
            .tab(&l.lease.id, ext.leases.tab_key(&l.lease.id, l.tab))
    };
    let mut tab = page_of(&leased);
    if concerns_page && tab.as_ref().and_then(|t| t.url.as_ref()).is_none() {
        refresh_tabs(state, &leased.lease, &leased.conn).await;
        tab = page_of(&leased);
    }
    let page_url = tab.as_ref().and_then(|t| t.url.clone());
    let page_origin = page_url.as_deref().and_then(sites::origin_of);
    let settings = ext.settings.get();
    let target_origin = call.target_url.as_deref().and_then(sites::origin_of);
    *origin_seen = if class == Class::Navigate {
        target_origin.clone()
    } else {
        page_origin.clone()
    };

    // Site modes, before anything is sent.
    let page_mode = page_origin.as_deref().map(|o| settings.resolve(o));
    match class {
        Class::Navigate => {
            if let Some(url) = &call.target_url {
                let origin = target_origin.as_deref().ok_or_else(|| {
                    ToolError::invalid(format!(
                        "{} is not a web address: only http and https URLs can be opened.",
                        clip(url, 80)
                    ))
                })?;
                check_mode(&settings.resolve(origin), SiteMode::Read)?;
            }
        }
        Class::Observe | Class::History | Class::Act => match (&page_mode, &page_url) {
            (Some(r), _) => check_mode(r, class.needs().unwrap_or(SiteMode::Act))?,
            (None, Some(url)) => return Err(not_a_site(url)),
            // Unknown page: snapshot and read report their URL (checked
            // below); waiting and scrolling show nothing; the rest wait for
            // the page to be known.
            (None, None) => {
                if !matches!(call.action, "snapshot" | "read" | "wait" | "scroll") {
                    return Err(unknown_page());
                }
            }
        },
        Class::Browser => {}
    }
    if call.action == "screenshot" && !settings.screenshots {
        return Err(ToolError::new(
            "screenshots_off",
            "Screenshots are turned off in Mother Claude (Browser › Options). Use \
             browser_snapshot or browser_read instead.",
        ));
    }
    if let Some((r, name)) = danger::secret_target(call.action, &call.params, tab.as_ref()) {
        return Err(secret_field(&r, &name));
    }
    // An upload by path needs an extension that can do it: said before
    // anyone is asked to approve it.
    if let Some(files) = &call.upload {
        if super::upload::mode(files) == super::upload::Mode::Paths {
            check_path_uploads(&leased.conn)?;
        }
    }

    // Approval.
    let counted = if class == Class::Navigate {
        target_origin.clone()
    } else {
        page_origin.clone()
    };
    // On a social site: what would go out in the person's name, unless they
    // allowed that there for good.
    let social = class == Class::Act
        && page_origin.as_deref().is_some_and(|o| {
            speaks::is_social(sites::host_of(o))
                && settings.grant_for(GrantAction::Publish, o).is_none()
        });
    let seen = if social {
        look(state, &leased, call).await?
    } else {
        None
    };
    let known = call
        .params
        .get("ref")
        .and_then(Value::as_str)
        .and_then(|r| tab.as_ref()?.get(r));
    let limit = settings.actions_per_minute;
    let over_limit = class.counts()
        && counted
            .as_deref()
            .is_some_and(|o| ext.leases.recent_actions(session, o) >= limit as usize);
    let facts = danger::Facts {
        action: call.action,
        params: Some(&call.params),
        page_origin: page_origin.as_deref(),
        page_sensitive: page_mode.as_ref().and_then(|r| r.sensitive),
        tab: tab.as_ref(),
        target_origin: target_origin.as_deref(),
        target_sensitive: target_origin
            .as_deref()
            .and_then(|o| sites::sensitive_category(sites::host_of(o))),
        over_limit,
        limit,
        after_stop: ext.leases.after_stop(&leased.lease.browser, session),
        speaks: if social {
            let did = tab.as_ref().map(|t| t.did).unwrap_or_default();
            speaks::says(call.action, &call.params, seen.as_ref(), known, did)
        } else {
            None
        },
    };
    let dangers = danger::uncovered(danger::classify(&facts), &settings);
    let publishes = dangers.iter().any(|d| d.kind == DangerKind::Publish);
    if !dangers.is_empty() {
        let written = seen.as_ref().filter(|_| publishes);
        let asked = Asked {
            page_url: page_url.as_deref(),
            tab: tab.as_ref(),
            dangers: &dangers,
            written: written.map(speaks::Seen::written).unwrap_or_default(),
        };
        approve(state, session, &leased, call, &asked).await?;
        *approved = true;
        if let Some(stop) = ext.leases.stopped(session) {
            return Err(stopped(&stop));
        }
        if dangers.iter().any(|d| d.kind == DangerKind::Burst) {
            if let Some(o) = &counted {
                ext.leases.reset_actions(session, o);
            }
        }
        // The lease may have changed while the person decided.
        leased = ensure_lease(state, session, &target).await?;
        // What they read is what goes out.
        if let Some(before) = seen.as_ref().filter(|_| publishes) {
            let now = look(state, &leased, call).await?.unwrap_or_default();
            if !before.same(&now, call.action) {
                return Err(ToolError::new(
                    "page_changed",
                    "The page, or what is written on it, changed while the user decided. Look at \
                     it (browser_snapshot), then try again: they are asked once more.",
                ));
            }
        }
    }
    if class.counts() {
        if let Some(o) = &counted {
            ext.leases.count_action(session, o);
        }
    }

    // The command.
    let mut params = call.params.clone();
    if matches!(call.action, "type" | "fill" | "press") {
        // Defence in depth: the extension refuses a secret field (for
        // `press`: the focused one) too.
        params["refuseSecret"] = json!(true);
    }
    if let Some(files) = &call.upload {
        match super::upload::mode(files) {
            super::upload::Mode::Bytes => params["files"] = json!(super::upload::read(files)?),
            super::upload::Mode::Paths => params["paths"] = json!(super::upload::paths(files)?),
        }
    }
    // `tabs.select` / `tabs.close` name their tab in the params too: the
    // browser's own id.
    if let (Some(native), Some(_)) = (leased.tab, params.get("tabId")) {
        params["tabId"] = json!(native);
    }
    let mut reply = command(
        state,
        &leased.conn,
        &leased.lease.id,
        leased.tab,
        call.action,
        &params,
        call.timeout_ms,
    )
    .await;
    if matches!(&reply, Err(CmdError::Ext { code, .. }) if code == "no_lease") {
        // The extension lost the lease (its service worker restarted): a new
        // one in the same browser.
        ext.leases.remove_lease(&leased.lease.id);
        let again = Target::Browser {
            browser: leased.lease.browser.clone(),
            private: call.private == Some(true),
        };
        let tab = leased.tab;
        leased = ensure_lease(state, session, &again).await?;
        leased.tab = tab;
        reply = command(
            state,
            &leased.conn,
            &leased.lease.id,
            leased.tab,
            call.action,
            &params,
            call.timeout_ms,
        )
        .await;
    }
    if call.action == "navigate"
        && matches!(&reply, Err(CmdError::Ext { code, .. }) if code == "no_tab")
    {
        let open = json!({ "url": call.target_url, "active": true });
        reply = command(
            state,
            &leased.conn,
            &leased.lease.id,
            None,
            "tabs.open",
            &open,
            call.timeout_ms,
        )
        .await;
        if let Ok(data) = &reply {
            learn(state, &leased.lease, None, "tabs.open", &open, data);
        }
    }
    ext.leases.touch(&leased.lease.id);
    let mut data = reply.map_err(|e| {
        if matches!(&e, CmdError::Ext { code, .. } if code == "stopped") {
            if let Some(stop) = ext.leases.stopped(session) {
                return stopped(&stop);
            }
        }
        tool_error(&e, page_origin.as_deref().or(target_origin.as_deref()))
    })?;

    // Content must come from a site this session may read.
    let url = data.get("url").and_then(Value::as_str).map(str::to_string);
    if url.is_none() && page_origin.is_none() && matches!(call.action, "snapshot" | "read") {
        return Err(unknown_page());
    }
    // An action's snapshot of what changed may show the page it navigated
    // to: kept only when the result says which page that is and the session
    // may read it.
    // Of a site it may not read, it learns only the origin: no snapshot, no
    // title, no dialog's message.
    if class == Class::Act {
        let readable = |u: &str| settings.mode_of_url(u) >= SiteMode::Read;
        if let Some(o) = data.as_object_mut() {
            if !url.as_deref().is_some_and(readable) {
                o.remove("snapshot");
                o.remove("title");
                o.remove("dialog");
                if let Some(u) = url.as_deref() {
                    o.insert("url".into(), json!(sites::origin_of(u).unwrap_or_default()));
                }
            }
            if let Some(tab) = o.get_mut("newTab").and_then(Value::as_object_mut) {
                let shown = tab.get("url").and_then(Value::as_str).map(str::to_string);
                if let Some(u) = shown.filter(|u| !readable(u)) {
                    tab.insert(
                        "url".into(),
                        json!(sites::origin_of(&u).unwrap_or_default()),
                    );
                    tab.remove("title");
                }
            }
        }
    }
    learn(
        state,
        &leased.lease,
        leased.tab,
        call.action,
        &params,
        &data,
    );
    present(state, &leased.lease.browser, call.action, &mut data);
    if call.action == "tabs.list" && target == Target::Current {
        data = list_everywhere(state, session, &leased, data).await;
    }
    if let Some(u) = &url {
        let shows_content = matches!(class, Class::Observe | Class::History | Class::Navigate);
        if shows_content && settings.mode_of_url(u) < SiteMode::Read {
            let refusal = match sites::origin_of(u) {
                Some(o) => mode_refusal(&settings.resolve(&o), SiteMode::Read),
                None => not_a_site(u),
            };
            return Err(refusal);
        }
    }
    let after = page_of(&leased);
    let readable = |t: &TabInfo| {
        t.url
            .as_deref()
            .is_some_and(|u| settings.mode_of_url(u) >= SiteMode::Read)
    };
    Ok(Done {
        data,
        url: url.or_else(|| after.as_ref().and_then(|t| t.url.clone())),
        title: after
            .as_ref()
            .filter(|t| readable(t))
            .and_then(|t| t.title.clone()),
        // A dialog's message is the page's: only from a site it may read.
        dialog: after.filter(|t| readable(t)).and_then(|t| t.dialog),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_anybody_may_read_needs_no_paired_browser() {
        let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
        let says = without_a_window(Some(("Google Chrome", chrome.into())));
        assert!(says.starts_with(" A page anybody may read"), "{says}");
        let runs = format!("\"{chrome}\" --headless");
        assert!(says.contains(&runs) && says.contains("--dump-dom <address>"));
        assert_eq!(without_a_window(None), "");
    }

    #[test]
    fn errors_are_readable() {
        let e = tool_error(
            &CmdError::Ext {
                code: "stale_ref".into(),
                message: "e14 is gone".into(),
                data: Value::Null,
            },
            None,
        );
        assert_eq!(e.code, "stale_ref");
        assert!(e.message.contains("browser_snapshot"));
        let e = tool_error(
            &CmdError::Ext {
                code: "permission_needed".into(),
                message: String::new(),
                data: json!({"permission": "debugger"}),
            },
            None,
        );
        assert!(e.message.contains("debugger"));
        assert_eq!(tool_error(&CmdError::Timeout, None).code, "timeout");
        assert_eq!(
            tool_error(&CmdError::Disconnected, None).code,
            "unavailable"
        );
        // An unknown code passes through, its message redacted.
        let e = tool_error(
            &CmdError::Ext {
                code: "weird".into(),
                message: "token ghp_abcdefghijklmnopqrstuvwxyz0123456789".into(),
                data: Value::Null,
            },
            None,
        );
        assert_eq!(e.code, "weird");
        assert!(!e.message.contains("ghp_"));
    }

    #[test]
    fn refusals_name_the_site_and_the_way_out() {
        let s = sites::Settings::default();
        let off = mode_refusal(&s.resolve("https://x.test"), SiteMode::Read);
        assert_eq!(off.code, "site_off");
        assert!(off.message.contains("https://x.test"));
        assert!(off.message.contains("side panel"));
        let mut s = sites::Settings::default();
        s.sites.insert("https://x.test".into(), SiteMode::Read);
        let ro = mode_refusal(&s.resolve("https://x.test"), SiteMode::Act);
        assert_eq!(ro.code, "site_read_only");
        assert!(ro.message.contains("`act`"));
        let sens = mode_refusal(&s.resolve("https://www.paypal.com"), SiteMode::Read);
        assert!(sens.message.contains("sensitive"));
        assert!(sens.message.contains("desktop"));
    }

    #[test]
    fn suggestions_cover_only_grantable_reasons() {
        let d = |kind, origin: &str| Danger {
            kind,
            origin: origin.into(),
            text: String::new(),
        };
        let s = grant_suggestion(&[d(DangerKind::Eval, "http://localhost:3000")]).unwrap();
        assert!(s.standing);
        assert_eq!(s.raw["grants"][0]["action"], "eval");
        assert!(s.label.contains("http://localhost:3000"));
        assert!(grant_suggestion(&[d(DangerKind::AfterStop, "https://x.test")]).is_none());
        assert!(grant_suggestion(&[
            d(DangerKind::Eval, "https://x.test"),
            d(DangerKind::AfterStop, "https://x.test")
        ])
        .is_none());
    }

    #[test]
    fn approval_cards_never_show_secret_fields() {
        let mut tab = TabInfo::default();
        tab.learn_snapshot("  - textbox \"Username\" [ref=e3] value=\"\"", true);
        let mut call = Call::new(
            "browser_fill_form",
            "fill",
            json!({"fields": [{"ref": "e3", "value": "marcus"}], "submit": true}),
        );
        call.summary = "Fill a form".into();
        let asked = Asked {
            page_url: Some("https://x.test/login?next=/a&token=zzz"),
            tab: Some(&tab),
            dangers: &[],
            written: Vec::new(),
        };
        let input = approval_input(&call, &asked, "Chrome");
        assert_eq!(input["url"], "https://x.test/login", "never the query");
        assert_eq!(input["origin"], "https://x.test");
        assert_eq!(input["fields"][0]["name"], "Username");
        assert_eq!(input["submit"], true);
    }
}
