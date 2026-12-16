//! A headless server's Claude sign-in, for a time its operator chooses
//! (`mother-claude-server login`, docs/SERVER.md "Signing in").
//!
//! A server has no desktop to keep a sign-in fresh and nobody watching it,
//! so the operator signs it in from a terminal (over SSH) and says how long
//! the server may use that sign-in. At that time the server signs out on its
//! own:
//!
//! * **Browser** (the default): `claude auth login` in the operator's own
//!   terminal — they open the link on their computer and paste the code
//!   back. Claude Code keeps that sign-in in its config directory until its
//!   own end ([`browser_sign_in_ends`]: 30 days after it, as of CLI
//!   2.1.348); at the time chosen Mother Claude has Claude Code sign itself out
//!   (`claude auth logout`). That is the operator's choice, made at the
//!   sign-in, and the one change our code has Claude Code make to its config
//!   directory with nobody at the keyboard at that moment.
//! * **Token**: a `claude setup-token` token, pasted. It is kept in the
//!   secret store ([`SecretName::HeadlessToken`]) and given to the Default
//!   account's children as `CLAUDE_CODE_OAUTH_TOKEN` until the time chosen,
//!   then deleted. The token itself stays valid at Anthropic for its year:
//!   the time only bounds how long this server keeps and uses it.
//!
//! One sign-in at a time: a browser sign-in deletes a stored token, a token
//! sign-in signs Claude Code's own sign-in out, and the end signs out both.
//!
//! The record (`server-sign-in.json` in the data dir, 0600, atomic) is
//! written by the `login` and `logout` commands — processes of their own —
//! and read by the server: by [`token_for_default`] at every child's
//! environment (so a token is never used past its time, even between two
//! looks), and by [`watch`] every 30 s, which signs out at the time and lets
//! the processes that hold an earlier sign-in go. Nothing restarts. Only the
//! headless binary turns this on ([`enable`]); the desktop app never reads
//! the record.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::claude::secrets::{Secret, SecretName, SecretStore};
use crate::state::AppState;

/// The record's file in the data dir.
pub const RECORD: &str = "server-sign-in.json";
/// When the operator names no time.
pub const DEFAULT_PERIOD: Duration = Duration::from_secs(7 * DAY);
pub const MIN_PERIOD: Duration = Duration::from_secs(10 * 60);
pub const MAX_PERIOD: Duration = Duration::from_secs(365 * DAY);
const DAY: u64 = 24 * 3600;
/// How often the server looks.
const EVERY: Duration = Duration::from_secs(30);
/// After a change, the conversations that were open then are closed as they
/// become idle, for this long.
const SETTLE_SECS: i64 = 15 * 60;
/// `claude auth logout` gets this long.
const LOGOUT_WAIT: Duration = Duration::from_secs(30);

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Turn it on, with the data dir the record is kept in: only
/// `mother-claude-server` does.
pub fn enable(data_dir: PathBuf) {
    let _ = DATA_DIR.set(data_dir);
}

pub fn enabled() -> bool {
    DATA_DIR.get().is_some()
}

/// How the server was signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    Browser,
    Token,
}

impl Method {
    pub fn label(self) -> &'static str {
        match self {
            Self::Browser => "browser sign-in",
            Self::Token => "token",
        }
    }
}

/// The last sign-in and its time (Unix seconds throughout).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub method: Method,
    pub since: i64,
    /// Until when the server may use it.
    pub until: i64,
    /// The first 12 hex characters of the token's SHA-256, to tell two
    /// tokens apart — never the token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_sha256: Option<String>,
    /// When the server stopped using it, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_because: Option<String>,
    /// What went wrong signing out, when something did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// What tells one sign-in, or its end, from the next.
type Generation = (i64, Option<i64>);

impl Record {
    pub fn new(method: Method, since: i64, period: Duration) -> Self {
        Self {
            method,
            since,
            until: since.saturating_add(i64::try_from(period.as_secs()).unwrap_or(i64::MAX)),
            token_sha256: None,
            ended_at: None,
            ended_because: None,
            error: None,
        }
    }

    /// Signed in, and its time not over.
    pub fn in_force(&self, now: i64) -> bool {
        self.ended_at.is_none() && now < self.until
    }

    /// Its time is over and the server has not signed out yet.
    pub fn due(&self, now: i64) -> bool {
        self.ended_at.is_none() && now >= self.until
    }

    fn generation(&self) -> Generation {
        (self.since, self.ended_at)
    }
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

pub fn record_path(data_dir: &Path) -> PathBuf {
    data_dir.join(RECORD)
}

pub fn read(data_dir: &Path) -> Option<Record> {
    crate::persist::read_json(&record_path(data_dir))
}

pub fn write(data_dir: &Path, record: &Record) -> std::io::Result<()> {
    crate::persist::write_json_private(&record_path(data_dir), record)
}

/// A time as the operator types it: `30m`, `12h`, `1d`, `7d`, `2w` (a bare
/// number is days); empty is [`DEFAULT_PERIOD`]. Between [`MIN_PERIOD`] and
/// [`MAX_PERIOD`].
pub fn parse_period(text: &str) -> Result<Duration, String> {
    let t = text.trim().to_ascii_lowercase();
    if t.is_empty() {
        return Ok(DEFAULT_PERIOD);
    }
    let not_a_time = || format!("{:?} is not a time: try 12h, 1d, 7d or 30d.", text.trim());
    let split = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (number, unit) = (&t[..split], t[split..].trim());
    let unit_secs: u64 = match unit {
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hour" | "hours" => 3600,
        "" | "d" | "day" | "days" => DAY,
        "w" | "week" | "weeks" => 7 * DAY,
        _ => return Err(not_a_time()),
    };
    let secs = number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit_secs))
        .ok_or_else(not_a_time)?;
    let period = Duration::from_secs(secs);
    if period < MIN_PERIOD || period > MAX_PERIOD {
        return Err("Choose a time between 10 minutes and 365 days.".to_string());
    }
    Ok(period)
}

/// A time span the way people read it: `6 d 23 h`, `5 h 10 min`, `40 min`.
pub fn describe(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    match (d, h) {
        (0, 0) => format!("{m} min"),
        (0, _) => format!("{h} h {m} min"),
        _ => format!("{d} d {h} h"),
    }
}

/// A Unix time as UTC: `2026-12-22 18:30 UTC`.
pub fn utc(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string())
        .unwrap_or_else(|| secs.to_string())
}

/// Whether a pasted text looks like a `claude setup-token` token (never
/// saying what it is).
pub fn check_token(token: &Secret) -> Result<(), String> {
    super::check_token_shape(token).map_err(|e| e.to_string())
}

/// The first 12 hex characters of a token's SHA-256.
pub fn token_fingerprint(token: &Secret) -> String {
    token.sha256_hex()[..12].to_string()
}

/// The token the Default account's children get on a headless server: the
/// one signed in with `login --token`, while its time lasts. `None`
/// elsewhere (the desktop never turns this on).
pub fn token_for_default(secrets: &dyn SecretStore) -> Option<Secret> {
    token_in(DATA_DIR.get()?, secrets, now())
}

/// [`token_for_default`] for a given data dir and time.
pub fn token_in(data_dir: &Path, secrets: &dyn SecretStore, now: i64) -> Option<Secret> {
    let record = read(data_dir)?;
    if record.method != Method::Token || !record.in_force(now) {
        return None;
    }
    secrets
        .get(&SecretName::HeadlessToken)
        .ok()
        .flatten()
        .filter(|t| !t.is_empty())
}

/// Stop using the sign-in now: the stored token is deleted and Claude
/// Code's own sign-in, if there is one, signed out (`claude auth logout`) —
/// whichever way it was signed in, and with no record too (a plain `claude
/// auth login`). The record says when and why. What holds the old sign-in
/// in memory is the server's to let go ([`watch`]).
pub async fn sign_out(
    data_dir: &Path,
    secrets: &dyn SecretStore,
    because: &str,
    now: i64,
) -> Record {
    sign_out_with(
        &crate::claude::claude_bin(),
        data_dir,
        secrets,
        because,
        now,
    )
    .await
}

/// [`sign_out`] with a named `claude`.
pub async fn sign_out_with(
    bin: &str,
    data_dir: &Path,
    secrets: &dyn SecretStore,
    because: &str,
    now: i64,
) -> Record {
    let mut record =
        read(data_dir).unwrap_or_else(|| Record::new(Method::Browser, now, Duration::ZERO));
    let mut errors = Vec::new();
    if let Err(e) = secrets.delete(&SecretName::HeadlessToken) {
        errors.push(format!("could not delete the token: {e}"));
    }
    if record.method == Method::Browser || browser_signed_in_with(bin).await {
        if let Err(e) = claude_logout(bin).await {
            errors.push(e);
        }
    }
    if record.ended_at.is_none() {
        record.ended_at = Some(now);
        record.ended_because = Some(because.to_string());
    }
    record.error = (!errors.is_empty()).then(|| errors.join("; "));
    if let Err(e) = write(data_dir, &record) {
        tracing::error!(error = %e, "could not write the server's sign-in record");
    }
    record
}

/// Claude Code's own sign-in (in its config directory), apart from a token:
/// an API key or a token the container's environment carries is no sign-in
/// `claude auth logout` could end.
pub async fn browser_signed_in() -> bool {
    browser_signed_in_with(&crate::claude::claude_bin()).await
}

/// When Claude Code ends its own sign-in on this server (Unix seconds), as
/// `claude auth status` says (`loginExpiresAt`); none for a token, and none
/// while it is not signed in.
pub async fn browser_sign_in_ends() -> Option<i64> {
    let status = crate::claude::auth::stored_status(&crate::claude::claude_bin()).await;
    if !status.logged_in || status.auth_method.as_deref() == Some("oauth_token") {
        return None;
    }
    status.login_expires_at.map(|ms| ms.div_euclid(1000))
}

async fn browser_signed_in_with(bin: &str) -> bool {
    let status = crate::claude::auth::stored_status(bin).await;
    status.logged_in && status.auth_method.as_deref() != Some("oauth_token")
}

async fn claude_logout(bin: &str) -> Result<(), String> {
    let mut command = crate::proc::command(bin);
    command
        .args(["auth", "logout"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    match tokio::time::timeout(LOGOUT_WAIT, command.output()).await {
        Ok(Ok(out)) if out.status.success() => Ok(()),
        Ok(Ok(out)) => Err(format!(
            "`claude auth logout` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Ok(Err(e)) => Err(format!("could not run `{bin} auth logout`: {e}")),
        Err(_) => Err("`claude auth logout` timed out".to_string()),
    }
}

/// What the server's watch keeps between two looks.
#[derive(Debug, Default)]
pub struct Watch {
    looked: bool,
    /// The sign-in the last look found (`None`: no record).
    seen: Option<Generation>,
    /// The conversations that were open at the last change: each is closed
    /// once, as soon as it is idle (its next request resumes it with the
    /// sign-in in force then), until `settle_until`.
    holding: Vec<String>,
    settle_until: i64,
}

impl Watch {
    /// Whether the sign-in changed since the last look. `before` is the
    /// record as this look read it, `after` what it left (a sign-out it made
    /// in between): at the first look after a start only that sign-out
    /// counts, as nothing from before the start runs.
    fn changed(&self, before: Option<Generation>, after: Option<Generation>) -> bool {
        if self.looked {
            self.seen != after
        } else {
            before != after
        }
    }

    /// Note a change: the conversations open now are let go.
    fn hold(&mut self, open: Vec<String>, now: i64) {
        self.holding = open;
        self.settle_until = now.saturating_add(SETTLE_SECS);
    }

    /// The conversations to close now: of those held, the ones still `open`
    /// and `idle`. The busy ones wait for the next look.
    fn take_closable(&mut self, open: &[String], idle: &[String], now: i64) -> Vec<String> {
        if now >= self.settle_until {
            if !self.holding.is_empty() {
                tracing::warn!(
                    count = self.holding.len(),
                    "conversations busy since the sign-in changed keep the one they started with until they close"
                );
            }
            self.holding.clear();
        }
        self.holding.retain(|id| open.contains(id));
        let (close, keep): (Vec<String>, Vec<String>) =
            self.holding.drain(..).partition(|id| idle.contains(id));
        self.holding = keep;
        close
    }
}

/// Every 30 s, once, on the headless server: at a sign-in's time the server
/// signs out; a new sign-in or a sign-out lets the processes that hold the
/// one before go.
pub fn watch(state: AppState) {
    let Some(dir) = DATA_DIR.get().cloned() else {
        return;
    };
    tokio::spawn(async move {
        let secrets = crate::claude::secrets::store_for(Some(&dir));
        let mut watch = Watch::default();
        loop {
            look(&state, &dir, &*secrets, &mut watch, now()).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// One look.
async fn look(
    state: &AppState,
    dir: &Path,
    secrets: &dyn SecretStore,
    watch: &mut Watch,
    now: i64,
) {
    let mut record = read(dir);
    let before = record.as_ref().map(Record::generation);
    if let Some(r) = record.as_ref().filter(|r| r.due(now)) {
        tracing::warn!(
            "the server's Claude sign-in ({}) ended at {}: signing out; sign it in again with `mother-claude-server login`",
            r.method.label(),
            utc(r.until)
        );
        let ended = sign_out(dir, secrets, "the time chosen at sign-in ended", now).await;
        if let Some(error) = &ended.error {
            tracing::error!("signing out: {error}");
        }
        record = Some(ended);
    }
    let after = record.as_ref().map(Record::generation);
    if watch.changed(before, after) {
        let account = crate::claude::accounts::DEFAULT_ID;
        // Ready processes hold the sign-in they started with.
        state.bridge.api.spares.account_failed(state, account);
        match record.as_ref().filter(|r| r.in_force(now)) {
            Some(r) => {
                state.bridge.api.spares.account_ok(account);
                tracing::info!(
                    "the server's Claude sign-in ({}) is in force until {}",
                    r.method.label(),
                    utc(r.until)
                );
            }
            None => tracing::info!("the server is signed out of Claude"),
        }
        watch.hold(state.bridge.api.open_ids(), now);
        state.refresh_claude_auth().await;
        // What failed or was refused of the sign-in before says nothing of
        // this one.
        crate::claude::accounts::status::signed_in_anew(state, account).await;
    }
    watch.looked = true;
    watch.seen = after;
    if !watch.holding.is_empty() {
        let open = state.bridge.api.open_ids();
        let idle = state.bridge.api.idle_open(Instant::now());
        for id in watch.take_closable(&open, &idle, now) {
            crate::bridge::claude_api::routes::close_conversation(state, &id).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::secrets::MemoryStore;

    const NO_CLAUDE: &str = "/nonexistent/mother-claude-test/claude";

    fn token() -> Secret {
        Secret::new(format!("sk-ant-oat01-{}", "ab".repeat(30)))
    }

    #[test]
    fn times_read_as_people_type_them() {
        assert_eq!(parse_period("").unwrap(), DEFAULT_PERIOD);
        assert_eq!(parse_period("7").unwrap(), Duration::from_secs(7 * DAY));
        assert_eq!(parse_period(" 1D ").unwrap(), Duration::from_secs(DAY));
        assert_eq!(parse_period("12h").unwrap(), Duration::from_secs(12 * 3600));
        assert_eq!(
            parse_period("2 weeks").unwrap(),
            Duration::from_secs(14 * DAY)
        );
        assert_eq!(parse_period("30min").unwrap(), Duration::from_secs(1800));
        assert_eq!(parse_period("365d").unwrap(), MAX_PERIOD);
        for bad in [
            "soon",
            "5m",
            "366d",
            "-1d",
            "1.5d",
            "d",
            "99999999999999999999w",
        ] {
            assert!(parse_period(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_record_is_in_force_until_its_time_or_its_end() {
        let r = Record::new(Method::Token, 1_000, Duration::from_secs(600));
        assert_eq!(r.until, 1_600);
        assert!(r.in_force(1_599) && !r.due(1_599));
        assert!(!r.in_force(1_600) && r.due(1_600));
        let ended = Record {
            ended_at: Some(1_100),
            ..r
        };
        assert!(!ended.in_force(1_200) && !ended.due(2_000));
    }

    #[test]
    fn the_default_gets_the_token_only_while_its_time_lasts() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemoryStore::default();
        secrets.set(&SecretName::HeadlessToken, &token()).unwrap();
        // No record, or a browser sign-in: no token.
        assert!(token_in(dir.path(), &secrets, 10).is_none());
        let browser = Record::new(Method::Browser, 0, Duration::from_secs(3600));
        write(dir.path(), &browser).unwrap();
        assert!(token_in(dir.path(), &secrets, 10).is_none());
        // A token sign-in: until its time.
        let signed = Record::new(Method::Token, 0, Duration::from_secs(3600));
        write(dir.path(), &signed).unwrap();
        assert_eq!(token_in(dir.path(), &secrets, 3_599), Some(token()));
        assert!(token_in(dir.path(), &secrets, 3_600).is_none());
        // Ended early: none, even before its time.
        let mut r = read(dir.path()).unwrap();
        r.ended_at = Some(100);
        write(dir.path(), &r).unwrap();
        assert!(token_in(dir.path(), &secrets, 200).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(record_path(dir.path())).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn the_desktop_never_reads_a_record() {
        // `enable` is never called in the library's tests.
        assert!(!enabled());
        let secrets = MemoryStore::default();
        secrets.set(&SecretName::HeadlessToken, &token()).unwrap();
        assert!(token_for_default(&secrets).is_none());
    }

    #[tokio::test]
    async fn the_end_of_a_token_deletes_it_and_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemoryStore::default();
        secrets.set(&SecretName::HeadlessToken, &token()).unwrap();
        let mut signed = Record::new(Method::Token, 0, Duration::from_secs(3600));
        signed.token_sha256 = Some(token_fingerprint(&token()));
        write(dir.path(), &signed).unwrap();

        let ended = sign_out_with(NO_CLAUDE, dir.path(), &secrets, "time", 3_600).await;
        assert_eq!(ended.ended_at, Some(3_600));
        assert_eq!(ended.ended_because.as_deref(), Some("time"));
        // No `claude` to ask: nothing of Claude Code's own was signed out,
        // and nothing went wrong.
        assert_eq!(ended.error, None);
        assert_eq!(secrets.get(&SecretName::HeadlessToken).unwrap(), None);
        assert_eq!(read(dir.path()), Some(ended.clone()));

        // A second sign-out keeps the first one's time and reason.
        let again = sign_out_with(NO_CLAUDE, dir.path(), &secrets, "logout", 4_000).await;
        assert_eq!(again.ended_at, Some(3_600));
        assert_eq!(again.ended_because.as_deref(), Some("time"));
    }

    #[tokio::test]
    async fn a_browser_sign_out_that_fails_is_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemoryStore::default();
        let ended = sign_out_with(NO_CLAUDE, dir.path(), &secrets, "logout", 50).await;
        // No record yet: a browser sign-in is assumed and signed out.
        assert_eq!(ended.method, Method::Browser);
        assert_eq!(ended.ended_at, Some(50));
        let error = ended.error.unwrap();
        assert!(error.contains("auth logout"), "{error}");
    }

    #[test]
    fn a_change_is_seen_once() {
        let mut w = Watch::default();
        let a = Some((10, None));
        // The first look: what was there at the start is no change...
        assert!(!w.changed(a, a));
        assert!(!w.changed(None, None));
        // ... but a sign-out the first look made is.
        assert!(w.changed(a, Some((10, Some(20)))));
        w.looked = true;
        w.seen = a;
        assert!(!w.changed(a, a));
        // A new sign-in, a sign-out, a record that goes or appears.
        assert!(w.changed(Some((30, None)), Some((30, None))));
        assert!(w.changed(a, Some((10, Some(40)))));
        assert!(w.changed(None, None));
        w.seen = None;
        assert!(w.changed(a, a));
    }

    #[test]
    fn each_conversation_open_at_a_change_is_closed_once() {
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut w = Watch::default();
        w.hold(ids(&["a", "b", "c"]), 100);
        // `a` is idle: closed; `b` busy: waits; `c` closed by itself.
        let open = ids(&["a", "b", "d"]);
        assert_eq!(w.take_closable(&open, &ids(&["a", "d"]), 130), ids(&["a"]));
        // `a` reopened with the new sign-in and `d` began after the change:
        // neither is closed again.
        assert_eq!(
            w.take_closable(&open, &ids(&["a", "d"]), 160),
            Vec::<String>::new()
        );
        assert_eq!(w.take_closable(&open, &ids(&["a", "b"]), 190), ids(&["b"]));
        assert!(w.holding.is_empty());
        // One still busy when the time is up is let be.
        w.hold(ids(&["e"]), 1_000);
        assert!(w
            .take_closable(&ids(&["e"]), &[], 1_000 + SETTLE_SECS)
            .is_empty());
        assert!(w.holding.is_empty());
    }

    #[test]
    fn a_fingerprint_is_never_the_token() {
        let fp = token_fingerprint(&token());
        assert_eq!(fp.len(), 12);
        assert!(!token().expose().contains(&fp));
        assert!(check_token(&token()).is_ok());
        assert!(check_token(&Secret::new("short")).is_err());
        assert!(check_token(&Secret::new(format!("{} b", "a".repeat(20)))).is_err());
    }

    #[test]
    fn spans_and_times_read_plainly() {
        assert_eq!(describe(40 * 60), "40 min");
        assert_eq!(describe(5 * 3600 + 600), "5 h 10 min");
        assert_eq!(describe(6 * 86_400 + 23 * 3600 + 59), "6 d 23 h");
        assert_eq!(utc(0), "1970-01-01 00:00 UTC");
    }
}
