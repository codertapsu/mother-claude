//! Every program Mother Claude starts is made here.
//!
//! On Windows, Mother Claude is a GUI program (`windows_subsystem =
//! "windows"` in release builds) with no console of its own, so each
//! console program it starts — `claude` (or its `.cmd` shim), `git`,
//! `node`, PowerShell, `cmd` — would open a console window of its own,
//! which flashes up for as long as the program runs: when the Computers
//! page checks this computer, when the usage refreshes, when a session
//! continues. These commands carry `CREATE_NO_WINDOW` there: the program
//! runs with a console nobody sees, and the programs it starts in turn
//! share it. GUI programs (Explorer, a browser) ignore the flag. Elsewhere
//! they are plain `Command::new`.
//!
//! `clippy.toml` forbids `Command::new` everywhere else, so a new call site
//! cannot bring the windows back. A caller that sets its own creation flags
//! must keep [`CREATE_NO_WINDOW`] among them (`creation_flags` replaces).
//!
//! What starts here finds its programs on [`path`]: this process's `PATH`,
//! and the folders installers added to the person's since it started, once
//! those were looked for ([`look_for_new_folders`]).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// `CREATE_NO_WINDOW`: a console program runs without a console window.
#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The `PATH` with the folders this process was not started with; none before
/// there are some.
static LONGER: RwLock<Option<OsString>> = RwLock::new(None);

fn longer() -> Option<OsString> {
    LONGER.read().unwrap_or_else(|p| p.into_inner()).clone()
}

/// Where programs are looked for.
pub fn path() -> OsString {
    let own = || std::env::var_os("PATH");
    longer().or_else(own).unwrap_or_default()
}

/// An installer adds its folder to the `PATH` of what starts from then on: not
/// to this process's, and so to nothing it starts. Take in the ones the
/// person's has by now. (Takes a moment: a login shell is asked.)
pub fn look_for_new_folders() {
    let Some(now) = persons_path() else { return };
    if let Some(all) = with_new(&path(), &now) {
        tracing::info!("programs are looked for in folders added since the start");
        *LONGER.write().unwrap_or_else(|p| p.into_inner()) = Some(all);
    }
}

/// `known` and behind it the folders of `now` it does not have, so what is
/// found today is found where it was; none when it has them all.
fn with_new(known: &OsStr, now: &OsStr) -> Option<OsString> {
    let plain = |p: &Path| {
        let p = p.to_string_lossy();
        let p = p.trim_end_matches(['/', '\\']);
        if cfg!(windows) {
            p.to_lowercase()
        } else {
            p.to_string()
        }
    };
    let mut all: Vec<PathBuf> = std::env::split_paths(known).collect();
    let had = all.len();
    for dir in std::env::split_paths(now).filter(|d| d.is_absolute()) {
        if !all.iter().any(|d| plain(d) == plain(&dir)) {
            all.push(dir);
        }
    }
    if all.len() == had {
        return None;
    }
    std::env::join_paths(all).ok()
}

/// The `PATH` a terminal the person opens now has.
#[cfg(unix)]
fn persons_path() -> Option<OsString> {
    crate::login_shell_path().map(Into::into)
}

/// The `PATH` a program the person starts now gets: the computer's folders,
/// then their own.
#[cfg(windows)]
fn persons_path() -> Option<OsString> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let computers = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    let both = [
        in_registry(HKEY_LOCAL_MACHINE, computers, "Path"),
        in_registry(HKEY_CURRENT_USER, "Environment", "Path"),
    ];
    let both: Vec<OsString> = both.into_iter().flatten().collect();
    (!both.is_empty()).then(|| both.join(OsStr::new(";")))
}

/// A text of the registry, the variables in it filled in.
#[cfg(windows)]
fn in_registry(
    root: windows_sys::Win32::System::Registry::HKEY,
    key: &str,
    name: &str,
) -> Option<OsString> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, name) = (wide(key), wide(name));
    // As long as a variable may be.
    let mut text = vec![0u16; 32 * 1024];
    let mut bytes = (text.len() * 2) as u32;
    // SAFETY: both names end with a NUL and outlive the call, and `text` holds
    // the `bytes` the call is told of.
    let rc = unsafe {
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    (end > 0).then(|| OsString::from_wide(&text[..end]))
}

/// A [`tokio::process::Command`] for `program` that opens no window.
#[allow(clippy::disallowed_methods)] // the one place it is made
pub fn command(program: impl AsRef<OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    if let Some(path) = longer() {
        cmd.env("PATH", path);
    }
    cmd
}

/// A [`std::process::Command`] for `program` that opens no window.
#[allow(clippy::disallowed_methods)] // the one place it is made
pub fn std_command(program: impl AsRef<OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(path) = longer() {
        cmd.env("PATH", path);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_folders_come_behind_the_known_ones_and_each_once() {
        let join = |dirs: &[&str]| std::env::join_paths(dirs).unwrap();
        let (a, b, c) = if cfg!(windows) {
            (r"C:\a", r"C:\Program Files\b", r"C:\c")
        } else {
            ("/a", "/opt/b", "/c")
        };
        let known = join(&[a, b]);
        let now = join(&[c, b, "relative", a, c]);
        assert_eq!(with_new(&known, &now), Some(join(&[a, b, c])));
        assert_eq!(with_new(&known, &join(&[b, a])), None);
        // The same folder, written another way.
        let other = if cfg!(windows) { r"c:\A\" } else { "/a/" };
        assert_eq!(with_new(&known, &join(&[other])), None);
        assert_eq!(with_new(OsStr::new(""), OsStr::new("")), None);
    }

    /// What the system says of the person's `PATH` now, read and never kept.
    #[cfg(windows)]
    #[test]
    fn the_registry_names_the_systems_own_folder() {
        let path = persons_path().unwrap();
        let path = path.to_string_lossy().to_lowercase();
        assert!(path.contains(r"\system32"), "its variables are filled in");
        assert!(!path.contains("%systemroot%"));
    }

    /// Both kinds run their program and capture what it prints — the flag
    /// changes only whether a window shows.
    #[tokio::test]
    async fn commands_run_their_program() {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("cmd", &["/d", "/c", "echo mc-proc"])
        } else {
            ("sh", &["-c", "echo mc-proc"])
        };
        let out = super::command(program).args(args).output().await.unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("mc-proc"));
        let out = super::std_command(program).args(args).output().unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("mc-proc"));
    }
}
