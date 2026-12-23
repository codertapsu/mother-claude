//! Finding Codex, the program behind the ChatGPT app.
//!
//! The ChatGPT app brings its own copy; Codex's own installer and npm put a
//! `codex` on the `PATH`. The newest one wins, and it has to be at least
//! [`MIN_VERSION`]. With `MOTHER_CLAUDE_CODEX` set, only that one is looked
//! at.
//!
//! Where it may be is a pure function of the platform, the environment and
//! the home folder, and so is the choice between the ones that answered:
//! no test looks at the developer's own computer.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;

pub use crate::claude::reveal::Platform;
use crate::machines::setup::checks::{older, version_numbers};

/// The oldest Codex Mother Claude speaks to: the protocol this module was
/// written against.
pub const MIN_VERSION: &str = "0.180.0";
/// Names the program to use instead of looking for one.
pub const PROGRAM_ENV: &str = "MOTHER_CLAUDE_CODEX";
/// How long `codex --version` may take (the first start of an app macOS has
/// not checked yet is slow).
const VERSION_TIMEOUT: Duration = Duration::from_secs(15);

/// Where a copy of Codex is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// Named by [`PROGRAM_ENV`].
    Setting,
    /// The one inside the ChatGPT app.
    App,
    /// The `codex` command.
    Command,
}

/// A place Codex may be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub place: Place,
    pub program: PathBuf,
}

/// A Codex that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub place: Place,
    pub program: PathBuf,
    /// As it says it: `0.180.0-alpha.5`.
    pub version: String,
}

/// What looking for Codex found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// The newest one, new enough.
    Ready(Install),
    /// Only ones older than [`MIN_VERSION`]: the newest of them.
    TooOld(Install),
    /// It is there and does not run.
    Broken {
        program: PathBuf,
        error: String,
    },
    Missing,
}

impl Found {
    pub fn install(&self) -> Option<&Install> {
        match self {
            Self::Ready(i) | Self::TooOld(i) => Some(i),
            Self::Broken { .. } | Self::Missing => None,
        }
    }

    /// Why it cannot be used, in words for a person.
    pub fn problem(&self) -> Option<String> {
        match self {
            Self::Ready(_) => None,
            Self::TooOld(i) => Some(format!(
                "Codex {} is too old: Mother Claude needs {MIN_VERSION}. {}",
                i.version,
                match i.place {
                    Place::App => "Update the ChatGPT app.",
                    Place::Setting | Place::Command => "Update Codex, or install the ChatGPT app.",
                }
            )),
            Self::Broken { error, .. } => Some(format!("Codex does not start: {error}")),
            Self::Missing => Some("ChatGPT is not installed on this computer.".into()),
        }
    }
}

/// Where Codex may be on `platform`, most likely first.
pub fn candidates(
    platform: Platform,
    env: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Vec<Candidate> {
    let set = |key: &str| env(key).filter(|v| !v.is_empty());
    if let Some(named) = set(PROGRAM_ENV) {
        return vec![Candidate {
            place: Place::Setting,
            program: PathBuf::from(named),
        }];
    }
    let mut out: Vec<Candidate> = Vec::new();
    let mut add = |place: Place, program: PathBuf| {
        if !out.iter().any(|c| c.program == program) {
            out.push(Candidate { place, program });
        }
    };
    if platform == Platform::MacOs {
        const IN_APP: &str = "ChatGPT.app/Contents/Resources/codex-cli/bin/codex";
        add(Place::App, Path::new("/Applications").join(IN_APP));
        if let Some(home) = home {
            add(Place::App, home.join("Applications").join(IN_APP));
        }
    }
    let names: &[&str] = match platform {
        Platform::Windows => &["codex.exe", "codex.cmd"],
        Platform::MacOs | Platform::Linux => &["codex"],
    };
    if let Some(path) = set("PATH") {
        for dir in std::env::split_paths(&path).filter(|d| d.is_absolute()) {
            for name in names {
                add(Place::Command, dir.join(name));
            }
        }
    }
    // Where Codex's own installer puts it, for a `PATH` that misses it.
    match platform {
        Platform::Windows => {
            if let Some(local) = set("LOCALAPPDATA") {
                add(
                    Place::Command,
                    PathBuf::from(local)
                        .join("Programs")
                        .join("OpenAI")
                        .join("Codex")
                        .join("bin")
                        .join("codex.exe"),
                );
            }
        }
        Platform::MacOs | Platform::Linux => {
            if let Some(home) = home {
                add(Place::Command, home.join(".local/bin/codex"));
            }
        }
    }
    out
}

/// The version `codex --version` prints: `codex-cli 0.180.0-alpha.5` →
/// `0.180.0-alpha.5`.
pub fn parse_version(out: &str) -> Option<String> {
    out.split_whitespace()
        .find(|w| w.len() < 60 && version_numbers(release(w)).len() >= 2)
        .map(str::to_string)
}

/// A version without what a preview adds: `0.180.0-alpha.5` → `0.180.0`.
fn release(version: &str) -> &str {
    version.split(['-', '+']).next().unwrap_or(version)
}

/// `a` is an older release than `b`.
pub fn is_older(a: &str, b: &str) -> bool {
    older(release(a), release(b))
}

/// The one to use, of the copies that exist and what each one answered.
pub fn pick(answers: Vec<(Candidate, Result<String, String>)>) -> Found {
    let mut best: Option<Install> = None;
    let mut broken: Option<Found> = None;
    for (candidate, answer) in answers {
        match answer {
            Ok(version) => {
                // The first of equals: the app's own copy.
                if best.as_ref().is_none_or(|b| is_older(&b.version, &version)) {
                    best = Some(Install {
                        place: candidate.place,
                        program: candidate.program,
                        version,
                    });
                }
            }
            Err(error) => {
                broken.get_or_insert(Found::Broken {
                    program: candidate.program,
                    error,
                });
            }
        }
    }
    match best {
        Some(i) if is_older(&i.version, MIN_VERSION) => Found::TooOld(i),
        Some(i) => Found::Ready(i),
        None => broken.unwrap_or(Found::Missing),
    }
}

/// Look at each of them: the ones that exist are asked their version, side
/// by side.
pub async fn find(candidates: Vec<Candidate>) -> Found {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut asked = Vec::new();
    for c in candidates {
        let named = c.place == Place::Setting;
        if !named && !c.program.is_file() {
            continue;
        }
        // The same file by two names (a link on the `PATH`) is asked once.
        let real = std::fs::canonicalize(&c.program).unwrap_or_else(|_| c.program.clone());
        if seen.contains(&real) {
            continue;
        }
        seen.push(real);
        asked.push(async move {
            let answer = version_of(&c.program).await;
            (c, answer)
        });
    }
    pick(futures_util::future::join_all(asked).await)
}

/// Ask one its version.
async fn version_of(program: &Path) -> Result<String, String> {
    let mut cmd = crate::proc::command(program);
    super::scrub(&mut cmd);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let run = tokio::time::timeout(VERSION_TIMEOUT, cmd.output()).await;
    let out = match run {
        Err(_) => return Err("it did not answer".into()),
        Ok(Err(e)) => return Err(e.to_string()),
        Ok(Ok(out)) => out,
    };
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.lines().map(str::trim).find(|l| !l.is_empty());
        return Err(why.map_or_else(
            || format!("it ended with {}", out.status),
            |l| l.chars().take(200).collect(),
        ));
    }
    parse_version(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "it did not say its version".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    fn command(program: &str) -> Candidate {
        Candidate {
            place: Place::Command,
            program: PathBuf::from(program),
        }
    }

    fn app(program: &str) -> Candidate {
        Candidate {
            place: Place::App,
            ..command(program)
        }
    }

    // A `PATH` is split as the computer the test runs on does it.
    #[cfg(unix)]
    #[test]
    fn a_mac_has_it_in_the_app_first_then_on_the_path() {
        let env = env_of(&[("PATH", "/usr/bin:/opt/homebrew/bin:relative")]);
        let found = candidates(Platform::MacOs, &env, Some(Path::new("/Users/me")));
        let programs: Vec<_> = found.iter().map(|c| c.program.to_str().unwrap()).collect();
        assert_eq!(
            programs,
            [
                "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
                "/Users/me/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
                "/usr/bin/codex",
                "/opt/homebrew/bin/codex",
                "/Users/me/.local/bin/codex",
            ]
        );
        assert_eq!(found[0].place, Place::App);
        assert_eq!(found[2].place, Place::Command);
    }

    #[test]
    fn the_named_program_is_the_only_one_looked_at() {
        let env = env_of(&[(PROGRAM_ENV, "/opt/codex"), ("PATH", "/usr/bin")]);
        let found = candidates(Platform::MacOs, &env, Some(Path::new("/Users/me")));
        assert_eq!(
            found,
            [Candidate {
                place: Place::Setting,
                program: PathBuf::from("/opt/codex"),
            }]
        );
        // Set to nothing is not set.
        let env = env_of(&[(PROGRAM_ENV, "")]);
        assert!(candidates(Platform::Linux, &env, None).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn linux_has_no_app() {
        let env = env_of(&[("PATH", "/usr/bin")]);
        let found = candidates(Platform::Linux, &env, Some(Path::new("/home/me")));
        assert!(found.iter().all(|c| c.place == Place::Command));
        assert_eq!(found.len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn windows_has_the_command_and_its_shim() {
        let env = env_of(&[
            ("PATH", r"C:\Tools"),
            ("LOCALAPPDATA", r"C:\Users\me\AppData\Local"),
        ]);
        let found = candidates(Platform::Windows, &env, None);
        let programs: Vec<_> = found.iter().map(|c| c.program.to_str().unwrap()).collect();
        assert_eq!(
            programs,
            [
                r"C:\Tools\codex.exe",
                r"C:\Tools\codex.cmd",
                r"C:\Users\me\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe",
            ]
        );
    }

    #[test]
    fn its_version_is_read_from_what_it_prints() {
        assert_eq!(
            parse_version("codex-cli 0.180.0-alpha.5\n").as_deref(),
            Some("0.180.0-alpha.5")
        );
        assert_eq!(parse_version("codex 1.2").as_deref(), Some("1.2"));
        assert_eq!(parse_version("codex-cli"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn a_preview_counts_as_its_release() {
        assert!(!is_older("0.180.0-alpha.5", MIN_VERSION));
        assert!(is_older("0.179.9", MIN_VERSION));
        assert!(is_older("0.180.0-alpha.5", "0.180.2-alpha.1"));
        assert!(!is_older("1.0.0", "0.181.0"));
    }

    #[test]
    fn the_newest_wins_and_the_first_of_equals() {
        let v = |s: &str| Ok::<_, String>(s.to_string());
        let found = pick(vec![
            (app("/app"), v("0.180.0")),
            (command("/old"), v("0.99.0")),
            (command("/new"), v("0.181.1")),
        ]);
        assert_eq!(found.install().unwrap().program, Path::new("/new"));
        let found = pick(vec![
            (app("/app"), v("0.181.0")),
            (command("/same"), v("0.181.0")),
        ]);
        assert_eq!(found.install().unwrap().program, Path::new("/app"));
        assert_eq!(found.problem(), None);
    }

    #[test]
    fn too_old_broken_and_missing_say_what_to_do() {
        let old = pick(vec![(app("/app"), Ok("0.150.0".into()))]);
        assert!(matches!(old, Found::TooOld(_)));
        assert!(old.problem().unwrap().contains("Update the ChatGPT app"));
        // One that runs, however old, says more than one that does not.
        let both = pick(vec![
            (app("/app"), Err("no".into())),
            (command("/c"), Ok("0.150.0".into())),
        ]);
        assert!(matches!(both, Found::TooOld(_)));
        let broken = pick(vec![(command("/c"), Err("permission denied".into()))]);
        assert_eq!(
            broken.problem().as_deref(),
            Some("Codex does not start: permission denied")
        );
        assert_eq!(pick(Vec::new()), Found::Missing);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_copies_on_disk_are_asked() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, body: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p
        };
        let old = write("old", "echo codex-cli 0.170.0");
        let new = write("new", "echo codex-cli 0.182.0-alpha.1");
        write("bad", "echo 'no such thing' >&2; exit 3");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&new, &link).unwrap();
        let found = find(
            [&old, &new, &link, &dir.path().join("gone")]
                .iter()
                .map(|p| command(p.to_str().unwrap()))
                .collect(),
        )
        .await;
        assert_eq!(
            found,
            Found::Ready(Install {
                place: Place::Command,
                program: new,
                version: "0.182.0-alpha.1".into(),
            })
        );
        let found = find(vec![command(dir.path().join("bad").to_str().unwrap())]).await;
        assert_eq!(
            found.problem().as_deref(),
            Some("Codex does not start: no such thing")
        );
        // One the user named and that is not there is said, not skipped.
        let named = Candidate {
            place: Place::Setting,
            program: dir.path().join("gone"),
        };
        assert!(matches!(find(vec![named]).await, Found::Broken { .. }));
    }
}
