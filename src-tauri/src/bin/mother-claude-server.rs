//! `mother-claude-server`: Mother Claude's HTTP API on a Linux computer with
//! no desktop (docs/SERVER.md) — the same server as the app's, without its
//! window, tray or Machines, and the commands its operator signs it in with
//! over SSH:
//!
//! ```text
//! mother-claude-server                serve (what the container runs)
//! mother-claude-server login          sign Claude in, for a time you choose
//! mother-claude-server logout         sign out now
//! mother-claude-server status         the sign-in, the API and its key
//! mother-claude-server start-api      set the API's key (read from stdin)
//! ```
//!
//! Built only with `--features server` (scripts/server/build.sh); never part
//! of the desktop app.

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use mother_claude_lib::claude::accounts::{self, headless, AccountEnv};
use mother_claude_lib::claude::secrets::{self, Secret, SecretName};
use mother_claude_lib::{bridge, claude, persist, server, state};
use serde_json::{json, Value};

const USAGE: &str = "\
mother-claude-server — Mother Claude's HTTP API on a server (docs/SERVER.md)

  mother-claude-server [serve]
      Run the server (what its container runs).
  mother-claude-server login [--browser | --token] [--for TIME]
      Sign Claude in for TIME (10m to 365d: 12h, 1d, 7d, 30d; asked when not
      given, 7d by default). --browser (the default): `claude auth login`, a
      link you open on your computer. --token: paste a token from
      `claude setup-token`. At that time the server signs out by itself.
  mother-claude-server logout
      Sign out now.
  mother-claude-server status [--check]
      The sign-in, its time and Claude Code's own end of it, and the API.
      --check: exit 1 unless the API runs with a key and Claude is signed
      in and serves this account's turns.
  mother-claude-server start-api
      Set the API's key, read from stdin, keeping how it runs.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = match args.split_first() {
        Some((c, rest)) => (c.as_str(), rest),
        None => ("serve", &[][..]),
    };
    let result = match command {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "-V" | "--version" | "version" => {
            println!("mother-claude-server {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        _ if !cfg!(target_os = "linux") => Err(
            "this runs on Linux; on a Mac or Windows the desktop app serves the API (and \
             this would share its data folder)."
                .to_string(),
        ),
        "serve" if rest.is_empty() => serve(),
        "login" => block_on(login(rest)),
        "logout" if rest.is_empty() => block_on(logout()),
        "status" => block_on(status(rest)),
        "start-api" if rest.is_empty() => block_on(start_api()),
        _ => Err(format!("{:?} is not a command.\n\n{USAGE}", args.join(" "))),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("mother-claude-server: {e}");
            ExitCode::from(2)
        }
    }
}

type Outcome = Result<ExitCode, String>;

fn block_on(work: impl std::future::Future<Output = Outcome>) -> Outcome {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("could not start: {e}"))?
        .block_on(work)
}

fn data_dir() -> Result<PathBuf, String> {
    persist::app_data_dir().ok_or_else(|| "there is no home directory to keep data in".to_string())
}

// ─────────────────────────────── serve ───────────────────────────────

fn serve() -> Outcome {
    let filter = tracing_subscriber::EnvFilter::try_from_env("MOTHER_CLAUDE_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
    headless::enable(data_dir()?);
    let home = claude::ClaudeHome::resolve().map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async move {
        let st = state::Inner::new(
            home,
            state::ServerConfig::from_env(),
            server::auth::Auth::load_or_create(),
        );
        headless::watch(st.clone());
        // (`/v1/models` names the models Claude Code lists.)
        st.model_list.enable_for_real();
        st.claude_temp.enable_for_real();
        tokio::spawn(claude::temp::mind(st.clone()));
        let exit_state = st.clone();
        let result = tokio::select! {
            r = server::serve(st) => r.map_err(|e| e.to_string()),
            _ = terminated() => {
                tracing::info!("stopping");
                Ok(())
            }
        };
        exit_state.index.persist(true);
        claude::usage::shutdown(&exit_state);
        result.map(|()| ExitCode::SUCCESS)
    })
}

/// SIGTERM (`docker stop`) or Ctrl-C.
async fn terminated() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

// ─────────────────────────────── login ───────────────────────────────

#[derive(Debug, PartialEq, Eq)]
struct LoginArgs {
    method: Option<headless::Method>,
    period: Option<Duration>,
}

fn parse_login(args: &[String]) -> Result<LoginArgs, String> {
    let mut out = LoginArgs {
        method: None,
        period: None,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (arg.as_str(), None),
        };
        match flag {
            "--browser" if inline.is_none() => out.method = Some(headless::Method::Browser),
            "--token" if inline.is_none() => out.method = Some(headless::Method::Token),
            "--for" => {
                let value = inline
                    .or_else(|| it.next().cloned())
                    .ok_or("--for needs a time: 12h, 1d, 7d or 30d.")?;
                out.period = Some(headless::parse_period(&value)?);
            }
            _ => return Err(format!("{arg:?} is not an option of login.\n\n{USAGE}")),
        }
    }
    Ok(out)
}

async fn login(args: &[String]) -> Outcome {
    let args = parse_login(args)?;
    let dir = data_dir()?;
    let secrets = secrets::store_for(Some(&dir));
    let method = match args.method {
        Some(m) => m,
        None => ask_method()?,
    };
    let period = match args.period {
        Some(p) => p,
        None => ask_period()?,
    };
    let since = headless::now();
    let mut record = headless::Record::new(method, since, period);
    // When Claude Code ends a browser sign-in itself.
    let mut ends = None;
    match method {
        headless::Method::Browser => {
            // Signed in already (an earlier login, or a plain `claude auth
            // login`): it may keep that sign-in and only get its time.
            let keep = headless::browser_signed_in().await
                && ask_yes(
                    "Claude Code is signed in on this server already. Keep that sign-in and \
                     only set its time? [Y/n]: ",
                )?;
            if !keep {
                // Without a terminal nobody can paste the code back, and
                // `claude auth login` would wait for it for good, its
                // callback port open.
                if !std::io::stdin().is_terminal() {
                    return Err(
                        "a browser sign-in needs a terminal to paste its code into: run \
                         `ssh -t <server> docker exec -it <container> mother-claude-server \
                         login`, or sign in with --token."
                            .to_string(),
                    );
                }
                println!(
                    "Claude Code shows a link: open it on your computer, sign in to the Claude \
                     account this server should use and paste the code back here."
                );
                let ran = mother_claude_lib::proc::std_command(claude::claude_bin())
                    .args(["auth", "login"])
                    .status()
                    .map_err(|e| format!("could not run `claude auth login`: {e}"))?;
                if !ran.success() || !headless::browser_signed_in().await {
                    return Err("Claude Code did not sign in; nothing changed.".to_string());
                }
            }
            // One sign-in at a time.
            secrets
                .delete(&SecretName::HeadlessToken)
                .map_err(|e| format!("could not delete the token kept before: {e}"))?;
            ends = headless::browser_sign_in_ends().await;
        }
        headless::Method::Token => {
            println!(
                "Run `claude setup-token` on a computer signed in to the Claude account this \
                 server should use, and paste the token it shows. Anthropic keeps that token \
                 valid for a year; this server keeps it only until the time you chose."
            );
            let token = Secret::new(read_hidden("Token: ")?);
            headless::check_token(&token)?;
            record.token_sha256 = Some(headless::token_fingerprint(&token));
            secrets
                .set(&SecretName::HeadlessToken, &token)
                .map_err(|e| format!("could not keep the token: {e}"))?;
            // One sign-in at a time: Claude Code's own one goes.
            if headless::browser_signed_in().await {
                let out = mother_claude_lib::proc::std_command(claude::claude_bin())
                    .args(["auth", "logout"])
                    .stdout(std::process::Stdio::null())
                    .status();
                if out.map(|s| s.success()).unwrap_or(false) {
                    println!("Claude Code's own sign-in on this server was signed out.");
                }
            }
        }
    }
    headless::write(&dir, &record).map_err(|e| format!("could not record the sign-in: {e}"))?;
    println!(
        "Signed in with a {} until {} ({}). The server takes it within 30 seconds and signs \
         out at that time; sign in again with `mother-claude-server login`.",
        method.label(),
        headless::utc(record.until),
        headless::describe(record.until - since),
    );
    if let Some(ends) = ends.filter(|&e| e < record.until) {
        println!(
            "Claude Code itself ends this sign-in at {} (in {}), before that time: sign in \
             again before then, or sign in with a token for longer.",
            headless::utc(ends),
            headless::describe(ends - since),
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn ask_method() -> Result<headless::Method, String> {
    println!("How will you sign this server in?");
    println!("  1) In a browser on your computer (Claude Code keeps it about 30 days)");
    println!("  2) With a token from `claude setup-token` (valid a year at Anthropic)");
    loop {
        match ask("Choose 1 or 2 [1]: ")?.trim() {
            "" | "1" => return Ok(headless::Method::Browser),
            "2" => return Ok(headless::Method::Token),
            _ => println!("Type 1 or 2."),
        }
    }
}

fn ask_period() -> Result<Duration, String> {
    loop {
        let answer = ask(
            "How long may the server use this sign-in? 10m to 365d, e.g. 12h, 1d, 7d, 30d [7d]: ",
        )?;
        match headless::parse_period(&answer) {
            Ok(p) => return Ok(p),
            Err(e) => println!("{e}"),
        }
    }
}

/// Yes unless the answer starts with n.
fn ask_yes(prompt: &str) -> Result<bool, String> {
    Ok(!ask(prompt)?.trim().to_ascii_lowercase().starts_with('n'))
}

/// A line from the terminal; end of input is an error, so a script without
/// one fails rather than loop.
fn ask(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) => Err("no answer (stdin closed): give --browser or --token, and --for.".into()),
        Ok(_) => Ok(line),
        Err(e) => Err(format!("could not read the answer: {e}")),
    }
}

/// A line read without echo when stdin is a terminal (else the first line of
/// stdin, for `… < token-file`).
fn read_hidden(prompt: &str) -> Result<String, String> {
    let quiet = Quiet::new();
    if quiet.is_tty() {
        eprint!("{prompt}");
    }
    let mut line = String::new();
    let read = std::io::stdin().lock().read_line(&mut line);
    drop(quiet);
    match read {
        Ok(0) => Err("no token on stdin.".into()),
        Ok(_) => Ok(line.trim().to_string()),
        Err(e) => Err(format!("could not read the token: {e}")),
    }
}

/// Echo off on the terminal while it lives.
struct Quiet {
    #[cfg(unix)]
    saved: Option<libc::termios>,
}

impl Quiet {
    #[cfg(unix)]
    fn new() -> Self {
        // SAFETY: plain libc calls on stdin's descriptor with a zeroed
        // termios that tcgetattr fills before it is read.
        unsafe {
            if libc::isatty(libc::STDIN_FILENO) != 1 {
                return Self { saved: None };
            }
            let mut attrs: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(libc::STDIN_FILENO, &mut attrs) != 0 {
                return Self { saved: None };
            }
            let mut quiet = attrs;
            quiet.c_lflag &= !libc::ECHO;
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &quiet);
            Self { saved: Some(attrs) }
        }
    }

    #[cfg(not(unix))]
    fn new() -> Self {
        Self {}
    }

    fn is_tty(&self) -> bool {
        #[cfg(unix)]
        return self.saved.is_some();
        #[cfg(not(unix))]
        false
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(attrs) = self.saved {
            // SAFETY: restores what tcgetattr returned for the same descriptor.
            unsafe {
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &attrs);
            }
            eprintln!();
        }
    }
}

// ─────────────────────────────── logout ──────────────────────────────

async fn logout() -> Outcome {
    let dir = data_dir()?;
    let secrets = secrets::store_for(Some(&dir));
    let record = headless::sign_out(
        &dir,
        &*secrets,
        "signed out with `mother-claude-server logout`",
        headless::now(),
    )
    .await;
    if let Some(error) = record.error {
        return Err(format!("signing out: {error}"));
    }
    println!("Signed out. The server lets go of the sign-in within 30 seconds.");
    Ok(ExitCode::SUCCESS)
}

// ─────────────────────────────── status ──────────────────────────────

async fn status(args: &[String]) -> Outcome {
    let check = match args {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => return Err(format!("status takes only --check.\n\n{USAGE}")),
    };
    let dir = data_dir()?;
    let secrets = secrets::store_for(Some(&dir));
    let now = headless::now();
    let mut problems = Vec::new();

    println!("Claude sign-in");
    let record = headless::read(&dir);
    match record.clone() {
        Some(r) if r.in_force(now) => println!(
            "  {} since {}, until {} ({} left){}",
            r.method.label(),
            headless::utc(r.since),
            headless::utc(r.until),
            headless::describe(r.until - now),
            r.token_sha256
                .map(|t| format!(", token {t}…"))
                .unwrap_or_default(),
        ),
        Some(r) => println!(
            "  signed out at {}: {}{}",
            headless::utc(r.ended_at.unwrap_or(r.until)),
            r.ended_because
                .as_deref()
                .unwrap_or("the time chosen at sign-in ended"),
            r.error.map(|e| format!(" (but: {e})")).unwrap_or_default(),
        ),
        None => println!("  no time recorded: sign in with `mother-claude-server login`"),
    }
    // As the server's children see it.
    let env = headless::token_in(&dir, &*secrets, now)
        .map(AccountEnv::Token)
        .unwrap_or(AccountEnv::Inherit);
    let auth = claude::auth::status_for(&env).await;
    // When Claude Code ends this sign-in itself (a browser one).
    let ends = auth.login_expires_at.map(|ms| ms.div_euclid(1000));
    match (&auth.error, auth.logged_in) {
        (Some(e), _) => {
            println!("  Claude Code: could not check ({e})");
            problems.push("Claude's sign-in could not be checked");
        }
        (None, true) => {
            println!(
                "  Claude Code: signed in ({}{}){}",
                auth.auth_method.as_deref().unwrap_or("signed in"),
                auth.subscription_type
                    .as_deref()
                    .map(|s| format!(", {s}"))
                    .unwrap_or_default(),
                ends.map(|e| format!(
                    ", until {} ({} left)",
                    headless::utc(e),
                    headless::describe(e - now)
                ))
                .unwrap_or_default(),
            );
            match ends {
                Some(e) if e <= now => problems.push("Claude Code's sign-in has ended"),
                // It ends before the time chosen for the server.
                Some(e)
                    if record
                        .as_ref()
                        .is_some_and(|r| r.in_force(now) && r.until > e) =>
                {
                    println!(
                        "  Claude Code ends its sign-in before the server's time: sign in again \
                         before {}",
                        headless::utc(e)
                    )
                }
                _ => {}
            }
        }
        (None, false) => {
            println!("  Claude Code: NOT signed in");
            problems.push("Claude is not signed in");
        }
    }
    // A sign-in Claude still refuses to serve (a payment past due, a hold, …)
    // reads as signed in above: the server saw it on its last turn.
    if let Ok((200, account)) = api(
        reqwest::Method::GET,
        &format!("/api/accounts/{}", accounts::DEFAULT_ID),
        None,
    )
    .await
    {
        // A turn's sign-in failed since the last check: Claude Code's
        // stored sign-in reads as signed in all the same.
        if account["attention"] == "authFailed" {
            println!("  a turn could not sign in to Claude since: sign in again");
            problems.push("Claude's sign-in no longer works");
        }
        if let Some(refused) = account.get("refused").filter(|r| r.is_object()) {
            println!(
                "  Claude refused its last turn at {} ({}): {}",
                headless::utc(refused["at"].as_i64().unwrap_or_default() / 1000),
                refused["kind"].as_str().unwrap_or("refused"),
                refused["message"].as_str().unwrap_or_default(),
            );
            problems.push("Claude refuses this account's turns");
        }
    }

    println!("API");
    match api(reqwest::Method::GET, "/api/bridge", None).await {
        Ok((200, b)) => {
            let running = b["running"].as_bool().unwrap_or(false);
            let keyed = b.get("keyHint").is_some();
            let group = b["defaults"]["groupClientsBy"].as_str().unwrap_or("none");
            if running {
                println!(
                    "  running on 127.0.0.1:{}, {}, clients grouped by: {group}",
                    b["port"],
                    if keyed { "a key is set" } else { "NO key" },
                );
                if b["defaults"]["deleteFiles"] == json!(true) {
                    println!("  what a client deletes goes for good, its pictures too");
                }
                if let Some(since) = b["deletions"]["since"].as_i64() {
                    println!(
                        "  still being deleted: {} (since {})",
                        b["deletions"]["waiting"],
                        headless::utc(since / 1000),
                    );
                    if chrono::Utc::now().timestamp_millis() - since > DELETION_LATE_MS {
                        problems.push("a deleted conversation's files do not go");
                    }
                }
            } else {
                println!("  NOT running");
                problems.push("the API does not run");
            }
            if !keyed {
                problems.push("the API has no key");
            }
        }
        Ok((code, b)) => {
            println!("  the server answered {code}: {}", b["message"]);
            problems.push("the server did not answer as expected");
        }
        Err(e) => {
            println!("  {e}");
            problems.push("the server does not answer");
        }
    }
    if check && !problems.is_empty() {
        eprintln!("not ready: {}", problems.join("; "));
        return Ok(ExitCode::from(1));
    }
    Ok(ExitCode::SUCCESS)
}

/// Files that take longer than this to go are a problem: a minute is usual.
const DELETION_LATE_MS: i64 = 60 * 60 * 1000;

// ───────────────────────────── start-api ─────────────────────────────

/// Set the main API server's key (from stdin) and start it with the
/// defaults it runs with now — or, when it does not run, as the environment
/// says to group its clients and to delete what they delete, as at an
/// autostart.
async fn start_api() -> Outcome {
    let key = read_hidden("Key: ")?;
    if key.is_empty() {
        return Err("no key on stdin.".to_string());
    }
    let (code, now) = api(reqwest::Method::GET, "/api/bridge", None).await?;
    if code != 200 {
        return Err(format!("the server answered {code}: {}", now["message"]));
    }
    let mut defaults = match now["defaults"].clone() {
        Value::Object(o) => Value::Object(o),
        _ => json!({}),
    };
    if defaults.get("groupClientsBy").is_none() {
        if let Ok(group) = std::env::var("MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY") {
            let group = group.trim().to_ascii_lowercase();
            if !group.is_empty() {
                defaults["groupClientsBy"] = json!(group);
            }
        }
    }
    if now["running"] != json!(true) && bridge::claude_api::purge::from_env() {
        defaults["deleteFiles"] = json!(true);
    }
    let (code, b) = api(
        reqwest::Method::POST,
        "/api/bridge/start",
        Some(json!({ "key": key, "defaults": defaults })),
    )
    .await?;
    if code != 200 {
        return Err(format!(
            "the server answered {code}: {}",
            b["message"].as_str().unwrap_or("no message")
        ));
    }
    // As it runs now.
    let (_, b) = api(reqwest::Method::GET, "/api/bridge", None).await?;
    println!(
        "The API runs on 127.0.0.1:{} {}, clients grouped by: {}.",
        b["port"],
        if b.get("keyHint").is_some() {
            "with the key"
        } else {
            "WITHOUT a key"
        },
        b["defaults"]["groupClientsBy"].as_str().unwrap_or("none")
    );
    Ok(ExitCode::SUCCESS)
}

/// A request to this server's dashboard API with its local-script token.
async fn api(
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<(u16, Value), String> {
    let dir = data_dir()?;
    let token = std::fs::read_to_string(dir.join(server::auth::SCRIPT_TOKEN_FILE))
        .map_err(|e| format!("could not read the server's script token: {e}"))?;
    let port = state::ServerConfig::from_env().port;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client
        .request(method, format!("http://127.0.0.1:{port}{path}"))
        .bearer_auth(token.trim());
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.map_err(|e| {
        if e.is_connect() {
            format!("the server does not answer on 127.0.0.1:{port}: is it running?")
        } else {
            format!("could not reach the server: {e}")
        }
    })?;
    let code = response.status().as_u16();
    let body = response.json().await.unwrap_or(Value::Null);
    Ok((code, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn login_takes_a_method_and_a_time() {
        assert_eq!(
            parse_login(&[]).unwrap(),
            LoginArgs {
                method: None,
                period: None
            }
        );
        let a = parse_login(&args(&["--token", "--for", "1d"])).unwrap();
        assert_eq!(a.method, Some(headless::Method::Token));
        assert_eq!(a.period, Some(Duration::from_secs(86_400)));
        let a = parse_login(&args(&["--for=12h", "--browser"])).unwrap();
        assert_eq!(a.method, Some(headless::Method::Browser));
        assert_eq!(a.period, Some(Duration::from_secs(12 * 3600)));
        for bad in [
            &["--for"][..],
            &["--for", "forever"],
            &["--for", "400d"],
            &["--token=1"],
            &["--days", "1"],
        ] {
            assert!(parse_login(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
