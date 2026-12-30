//! The browser that reads a page: Chrome, Edge, Brave or Chromium as it is on
//! this computer, without a window and in a new, empty profile of its own, which
//! is signed in nowhere and gone with it. The person's own browser, running or
//! not, has nothing to do with it.
//!
//! It is told what to do over two pipes (`--remote-debugging-pipe`: 3 and 4 on a
//! Mac and Linux, two handles it inherits on Windows), reaches the web through
//! the [`super::gate`] alone, and gets no more of our environment than a program
//! needs to start ([`KEPT_ENV`]).

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::{Child, Command};

use super::cdp::{Cdp, In, Out};
use super::gate::NOBODY;
use super::read::{HEIGHT, WIDTH};
use crate::claude::browser::{chrome_candidates, edge_candidates, Platform};

/// Profiles, in the app data dir.
const PROFILES: &str = "pages";
/// One a run of Mother Claude left behind is removed after this long.
const LEFT_BEHIND: Duration = Duration::from_secs(60 * 60);
/// For the browser to end by itself.
const END_FOR: Duration = Duration::from_secs(3);
/// What it begins with. A page may open the person's mail program without a word
/// (`mailto:`, no other kind of link): Chrome does not while something else is
/// there for it, and that is nobody ([`NOBODY`]). It loads no page ahead of time,
/// which would come without a question (`cdp::Stay`). Nobody signs in to it, and
/// it does not look up at Google which addresses are thought to be bad: there is
/// nothing in it to take, and the addresses are nobody's business. (An Edge would
/// ask Microsoft all the same: `gate::TELLS`.)
const BEGINS: &str = r#"{"custom_handlers":{"enabled":true,"registered_protocol_handlers":[
{"default":true,"protocol":"mailto","url":"https://nobody.invalid/?u=%s"}]},
"net":{"network_prediction_options":2},
"signin":{"allowed":false,"allowed_on_next_startup":false},
"safebrowsing":{"enabled":false}}"#;
/// Parts of it that are switched off: looking for screens on the network; what it
/// asks Google by itself (the time, whether there is an AI mode here, what a form
/// is for); the question before each page without encryption, which nobody is there
/// to answer; and on a Mac the copy of the app, which one that is ended by force
/// leaves behind.
const WITHOUT: [&str; 12] = [
    "MediaRouter",
    "DialMediaRouteProvider",
    "OptimizationHints",
    "Translate",
    "NetworkTimeServiceQuerying",
    "AimEnabled",
    "AimServerEligibilityEnabled",
    "AutofillServerCommunication",
    "HttpsUpgrades",
    "HttpsFirstBalancedModeAutoEnable",
    "HttpsFirstBalancedMode",
    "MacAppCodeSignClone",
];

/// What it gets of our environment, by name.
const KEPT_ENV: [&str; 30] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "TEMP",
    "TMP",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "ALLUSERSPROFILE",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "COMPUTERNAME",
    "NUMBER_OF_PROCESSORS",
];

/// A browser on this computer: its name and its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub name: &'static str,
    pub path: PathBuf,
}

/// The ones on this computer; the first reads pages here.
pub fn installed() -> impl Iterator<Item = Program> {
    let platform = Platform::current();
    let env = |key: &str| std::env::var_os(key).filter(|v| !v.is_empty());
    let home = crate::claude::home::user_home_dir();
    let all = candidates(platform, &env, home.as_deref());
    all.into_iter().filter(|p| p.path.is_file())
}

/// Where they usually are, the ones most likely kept up to date first.
fn candidates(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Vec<Program> {
    let mut all = Vec::new();
    let mut add = |name: &'static str, paths: Vec<PathBuf>| {
        all.extend(paths.into_iter().map(|path| Program { name, path }));
    };
    // The program inside an app of a Mac's.
    let inside = |apps: Vec<PathBuf>, name: &str| -> Vec<PathBuf> {
        let program = |app: PathBuf| app.join("Contents").join("MacOS").join(name);
        apps.into_iter().map(program).collect()
    };
    let chrome = chrome_candidates(platform, env, home);
    let edge = edge_candidates(platform, env, home);
    match platform {
        Platform::MacOs => {
            let app = |name: &str| {
                let mut dirs = vec![PathBuf::from("/Applications")];
                dirs.extend(home.map(|h| h.join("Applications")));
                let app = format!("{name}.app");
                inside(dirs.into_iter().map(|d| d.join(&app)).collect(), name)
            };
            add("Google Chrome", inside(chrome, "Google Chrome"));
            add("Microsoft Edge", inside(edge, "Microsoft Edge"));
            add("Brave", app("Brave Browser"));
            add("Chromium", app("Chromium"));
        }
        Platform::Windows => {
            add("Google Chrome", chrome);
            add("Microsoft Edge", edge);
            let bases = ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
            let brave = bases.into_iter().filter_map(env).map(|base| {
                let of = PathBuf::from(base).join("BraveSoftware");
                of.join("Brave-Browser")
                    .join("Application")
                    .join("brave.exe")
            });
            add("Brave", brave.collect());
        }
        Platform::Linux => {
            add("Google Chrome", chrome);
            add("Microsoft Edge", edge);
            let on_path = |names: &[&str]| -> Vec<PathBuf> {
                let path = env("PATH").unwrap_or_default();
                let dirs = std::env::split_paths(&path);
                dirs.flat_map(|d| names.iter().map(move |n| d.join(n)))
                    .collect()
            };
            add("Brave", on_path(&["brave-browser", "brave"]));
            add("Chromium", on_path(&["chromium", "chromium-browser"]));
        }
    }
    all
}

/// How it is started: in `profile`, with the way out at `port` and the address it
/// opens `first`.
fn arguments(profile: &Path, port: u16, first: &str) -> Vec<OsString> {
    let mut data = OsString::from("--user-data-dir=");
    data.push(profile);
    let said = [
        "--headless".to_string(),
        "--remote-debugging-pipe".into(),
        // The only way out, for this computer's own addresses too.
        format!("--proxy-server=http://127.0.0.1:{port}"),
        "--proxy-bypass-list=<-loopback>".into(),
        "--webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
        // No site is told who is signed in to this computer (Windows).
        format!("--auth-server-allowlist={NOBODY}"),
        // It is there for one page: nothing of its own beside that.
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-background-networking".into(),
        "--disable-component-update".into(),
        "--disable-default-apps".into(),
        "--disable-extensions".into(),
        "--disable-sync".into(),
        // (It asks there who is signed in, whatever its settings say.)
        format!("--gaia-url=http://{NOBODY}"),
        "--disable-breakpad".into(),
        "--metrics-recording-only".into(),
        format!("--disable-features={}", WITHOUT.join(",")),
        "--mute-audio".into(),
        "--hide-scrollbars".into(),
        // It has no password to keep: the person's Keychain is never asked.
        "--use-mock-keychain".into(),
        "--password-store=basic".into(),
        // (One started as an administrator, and an Edge that Windows runs as an
        // older program, would start itself again, without us.)
        "--do-not-de-elevate".into(),
        "--edge-skip-compat-layer-relaunch".into(),
        format!("--window-size={WIDTH},{HEIGHT}"),
        // (Else its page for a new tab, which loads much from Google.)
        first.to_string(),
    ];
    let mut all = vec![data];
    all.extend(said.into_iter().map(OsString::from));
    all
}

/// Whether a variable of ours is one a program needs to start.
fn kept(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_uppercase();
    KEPT_ENV.contains(&name.as_str())
}

/// Its folder, removed with it.
struct Profile(PathBuf);

impl Profile {
    /// In `all`, the folder of all of them.
    fn new(all: &Path) -> io::Result<Self> {
        sweep(all);
        let own = Self(all.join(uuid::Uuid::new_v4().simple().to_string()));
        let default = own.0.join("Default");
        std::fs::create_dir_all(&default)?;
        crate::claude::transfer::private_dir(&own.0);
        std::fs::write(default.join("Preferences"), BEGINS)?;
        Ok(own)
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.0);
        // (Windows gives its files free only a moment after it ended.)
        std::thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }
}

/// Where the profiles are: in the app data dir, but on a Mac among the temporary
/// files, which are this user's alone. (For a profile in Application Support Chrome
/// makes a folder in Caches, and leaves it there.)
pub fn folder(data_dir: Option<&Path>) -> PathBuf {
    match data_dir.filter(|_| Platform::current() != Platform::MacOs) {
        Some(dir) => dir.join(PROFILES),
        None => std::env::temp_dir().join("mother-claude-pages"),
    }
}

/// Removes what an earlier run left behind.
fn sweep(all: &Path) {
    for old in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let age = old.metadata().and_then(|m| m.modified());
        let age = age.ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > LEFT_BEHIND) {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
}

/// One that runs. Dropped, it ends.
pub struct Running {
    pub cdp: Cdp,
    rest: Option<Rest>,
}

struct Rest {
    child: Child,
    profile: Profile,
}

/// Starts `program` with a profile in `profiles` ([`folder`]). Its way out is the
/// gate at `port`, and it opens `first`.
pub fn start(program: &Path, profiles: &Path, port: u16, first: &str) -> io::Result<Running> {
    let profile = Profile::new(profiles)?;
    let mut cmd = crate::proc::command(program);
    cmd.args(arguments(&profile.0, port, first))
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| kept(name)))
        .current_dir(&profile.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let pipes = pipes(&mut cmd)?;
    let child = cmd.spawn()?;
    // (With `cmd` go our copies of its ends: ours end when it does.)
    drop(cmd);
    let (out, input) = pipes.ours()?;
    Ok(Running {
        cdp: Cdp::new(out, input),
        rest: Some(Rest { child, profile }),
    })
}

impl Drop for Running {
    /// It is told to end, as by the closing of its last window; by force when that
    /// takes too long, or nobody is there to wait for it.
    fn drop(&mut self) {
        let here = tokio::runtime::Handle::try_current();
        let (Some(rest), Ok(here)) = (self.rest.take(), here) else {
            return;
        };
        let nothing = Cdp::new(Box::new(tokio::io::sink()), Box::new(tokio::io::empty()));
        let mut cdp = std::mem::replace(&mut self.cdp, nothing);
        here.spawn(async move {
            let Rest { mut child, profile } = rest;
            let close = cdp.ask_browser("Browser.close", serde_json::json!({}));
            let _ = tokio::time::timeout(END_FOR, close).await;
            let ended = tokio::time::timeout(END_FOR, child.wait()).await;
            if ended.is_err() {
                let _ = child.kill().await;
            }
            // (Not before: it writes there until it has ended.)
            drop(profile);
        });
    }
}

/// Our ends of its two pipes.
struct Pipes {
    out: io::PipeWriter,
    input: io::PipeReader,
    /// Its own ends, open until it has them (Windows).
    #[cfg(windows)]
    _its: (io::PipeReader, io::PipeWriter),
}

/// Gives `cmd` its ends: as 3 (what it is told) and 4 (what it answers).
#[cfg(unix)]
fn pipes(cmd: &mut Command) -> io::Result<Pipes> {
    use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

    // Away from 3 and 4, which are written over in the new process.
    fn above(fd: BorrowedFd<'_>) -> io::Result<OwnedFd> {
        // SAFETY: `fd` is open, and the new descriptor is ours alone.
        unsafe {
            match libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) {
                -1 => Err(io::Error::last_os_error()),
                new => Ok(OwnedFd::from_raw_fd(new)),
            }
        }
    }

    let (told, out) = io::pipe()?;
    let (input, answers) = io::pipe()?;
    let (told, answers) = (above(told.as_fd())?, above(answers.as_fd())?);
    // SAFETY: between fork and exec only `dup2`, which may be called there, on
    // descriptors the closure keeps open.
    unsafe {
        cmd.pre_exec(move || {
            for (from, to) in [(&told, 3), (&answers, 4)] {
                if libc::dup2(from.as_raw_fd(), to) == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    Ok(Pipes { out, input })
}

#[cfg(unix)]
impl Pipes {
    fn ours(self) -> io::Result<(Out, In)> {
        use std::os::fd::OwnedFd;
        use tokio::net::unix::pipe::{Receiver, Sender};
        let out = Sender::from_owned_fd(OwnedFd::from(self.out))?;
        let input = Receiver::from_owned_fd(OwnedFd::from(self.input))?;
        Ok((Box::new(out), Box::new(input)))
    }
}

/// Gives `cmd` its ends: two handles it inherits, told by their numbers. (So does
/// a program another thread starts in that very moment. While that one runs, a
/// browser that is gone is noticed only by the time a call may take.)
#[cfg(windows)]
fn pipes(cmd: &mut Command) -> io::Result<Pipes> {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};

    fn inherited(handle: RawHandle) -> io::Result<usize> {
        // SAFETY: `handle` is open, and only its flag changes.
        let set = unsafe {
            SetHandleInformation(handle.cast(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
        };
        match set {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(handle as usize),
        }
    }

    let (told, out) = io::pipe()?;
    let (input, answers) = io::pipe()?;
    let (r, w) = (
        inherited(told.as_raw_handle())?,
        inherited(answers.as_raw_handle())?,
    );
    cmd.arg(format!("--remote-debugging-io-pipes={r},{w}"));
    Ok(Pipes {
        out,
        input,
        _its: (told, answers),
    })
}

#[cfg(windows)]
impl Pipes {
    fn ours(self) -> io::Result<(Out, In)> {
        use std::os::windows::io::OwnedHandle;
        // (A pipe of this kind is read on a thread of its own.)
        let file = |handle: OwnedHandle| tokio::fs::File::from_std(std::fs::File::from(handle));
        let out = file(OwnedHandle::from(self.out));
        let input = file(OwnedHandle::from(self.input));
        Ok((Box::new(out), Box::new(input)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_found_where_it_usually_is() {
        let env = |key: &str| match key {
            "ProgramFiles" => Some(OsString::from("P")),
            "PATH" => Some(OsString::from("/usr/bin")),
            _ => None,
        };
        let of = |platform| candidates(platform, &env, Some(Path::new("/Users/me")));
        let mac = of(Platform::MacOs);
        assert_eq!(mac[0].name, "Google Chrome");
        let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
        assert_eq!(mac[0].path, Path::new(chrome));
        let brave = "/Users/me/Applications/Brave Browser.app/Contents/MacOS/Brave Browser";
        assert!(mac.iter().any(|p| p.path == Path::new(brave)));
        let windows = of(Platform::Windows);
        let names: Vec<_> = windows.iter().map(|p| p.name).collect();
        assert_eq!(names, ["Google Chrome", "Microsoft Edge", "Brave"]);
        assert!(windows[2].path.ends_with("brave.exe"));
        let linux = of(Platform::Linux);
        assert!(linux.iter().any(|p| p.path.ends_with("chromium")));
        // Whatever is here is a program.
        assert!(installed().all(|p| p.path.is_file()));
    }

    #[test]
    fn it_gets_an_empty_profile_one_way_out_and_none_of_our_secrets() {
        let own = Path::new("/data/pages/x");
        let said = arguments(own, 4711, "http://first.invalid/");
        assert_eq!(said.last().unwrap(), "http://first.invalid/");
        let has = |a: &str| said.iter().any(|s| s == a);
        assert!(has("--user-data-dir=/data/pages/x") && has("--headless"));
        assert!(has("--proxy-server=http://127.0.0.1:4711"));
        assert!(has("--proxy-bypass-list=<-loopback>"));
        assert!(has("--webrtc-ip-handling-policy=disable_non_proxied_udp"));
        assert!(has("--auth-server-allowlist=nobody.invalid"));
        assert!(has("--use-mock-keychain") && has("--remote-debugging-pipe"));
        let begins = |with: &str| {
            let at = |s: &&OsString| s.to_string_lossy().starts_with(with);
            said.iter()
                .find(at)
                .map(|s| s.to_string_lossy().into_owned())
        };
        assert_eq!(begins("--remote-debugging-port"), None);
        // What it would ask of its own is switched off, or leads nowhere.
        assert!(has("--gaia-url=http://nobody.invalid"));
        let off = begins("--disable-features=").unwrap();
        assert!(off.contains("HttpsFirstBalancedModeAutoEnable") && off.ends_with("Clone"));
        for name in ["PATH", "Path", "HOME", "SystemRoot", "ProgramFiles(x86)"] {
            assert!(kept(OsStr::new(name)), "{name}");
        }
        for name in [
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "OPENAI_API_KEY",
            "MOTHER_CLAUDE_SESSION",
            "HTTPS_PROXY",
            "SSH_AUTH_SOCK",
        ] {
            assert!(!kept(OsStr::new(name)), "{name}");
        }
    }

    #[test]
    fn its_folder_goes_with_it_and_so_does_what_was_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        let own = Profile::new(&dir.path().join("pages")).unwrap();
        let path = own.0.clone();
        assert!(path.starts_with(dir.path().join("pages")) && path.is_dir());
        // Where they are in the app: never where a Mac's caches would follow.
        let all = folder(Some(dir.path()));
        assert_eq!(all.starts_with(dir.path()), !cfg!(target_os = "macos"));
        assert!(!all.to_string_lossy().contains("Application Support"));
        // It begins with what keeps the person's mail program shut.
        let begins = std::fs::read(path.join("Default").join("Preferences")).unwrap();
        let begins: serde_json::Value = serde_json::from_slice(&begins).unwrap();
        let handler = &begins["custom_handlers"]["registered_protocol_handlers"][0];
        assert!(handler["url"].as_str().unwrap().contains(NOBODY));
        assert_eq!(
            (&handler["protocol"], &handler["default"]),
            (&"mailto".into(), &true.into())
        );
        std::fs::write(path.join("Cookies"), "x").unwrap();
        drop(own);
        for _ in 0..50 {
            if !path.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!path.exists());
        // A new one stays, one of long ago goes.
        let (new, old) = (dir.path().join("new"), dir.path().join("old"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        let long_ago = std::time::SystemTime::now() - 2 * LEFT_BEHIND;
        let made = std::fs::File::open(&old).and_then(|f| f.set_modified(long_ago));
        sweep(dir.path());
        assert!(new.exists());
        // (Windows opens no folder as a file.)
        assert!(made.is_err() || !old.exists());
    }

    /// Dropped with its call, it is told to end, and its folder goes with it.
    #[cfg(unix)]
    #[tokio::test]
    async fn one_whose_call_is_gone_ends() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (program, told) = (dir.path().join("browser"), dir.path().join("told"));
        let does = format!("#!/bin/sh\nhead -c 40 <&3 > '{}'\n", told.display());
        std::fs::write(&program, does).unwrap();
        let may = std::fs::Permissions::from_mode(0o700);
        std::fs::set_permissions(&program, may).unwrap();
        let all = dir.path().join("pages");
        let running = start(&program, &all, 1, "http://first.invalid/").unwrap();
        let left = || std::fs::read_dir(&all).unwrap().count();
        assert_eq!(left(), 1);
        drop(running);
        for _ in 0..100 {
            if left() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(left(), 0);
        let told = std::fs::read_to_string(told).unwrap();
        assert!(told.contains("Browser.close"), "{told}");
    }

    /// The two pipes reach a program as 3 and 4.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_hears_and_answers_over_its_two_pipes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut cmd = crate::proc::command("/bin/sh");
        cmd.args(["-c", "read said <&3; echo \"heard $said\" >&4"]);
        let pipes = pipes(&mut cmd).unwrap();
        let mut child = cmd.spawn().unwrap();
        drop(cmd);
        let (mut out, mut input) = pipes.ours().unwrap();
        out.write_all(b"hello\n").await.unwrap();
        let mut heard = String::new();
        let read = input.read_to_string(&mut heard);
        let read = tokio::time::timeout(Duration::from_secs(10), read).await;
        read.expect("its end ends with it").unwrap();
        assert_eq!(heard, "heard hello\n");
        assert!(child.wait().await.unwrap().success());
    }
}
