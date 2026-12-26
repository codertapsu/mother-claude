//! The programs a run finds on this computer: a fixed list, looked for on
//! the `PATH` runs have ([`crate::machines::work::shell`]) and asked for
//! their versions once an hour.
//!
//! What is asked changes nothing: one argument that prints a version, in a
//! folder without a project, with nothing read from us, no variable of ours
//! or of an account, and the few that keep a program from asking the network
//! ([`QUIET`]). A Mac's own stand-ins for Apple's developer tools offer to
//! install them when they are missing: they are asked only once they are
//! there. A program that does not answer is not there.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::state::AppState;

/// They are looked for again after this long.
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long one may take to say its version.
const ANSWER_IN: Duration = Duration::from_secs(10);
/// How many are asked at once.
const AT_ONCE: usize = 3;
/// How many of one name on the `PATH` are tried.
const TRIES: usize = 4;
/// How long Docker's engine may take to take a connection.
const ENGINE_IN: Duration = Duration::from_millis(500);

/// A program on a computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Program {
    /// Its name in the list (`docker`), which `has:` takes.
    pub name: String,
    /// The name people know it by.
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether what it needs runs (Docker's engine); absent where nothing
    /// has to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<bool>,
}

/// One the list knows.
struct Known {
    name: &'static str,
    label: &'static str,
    /// Other names somebody may ask for it by.
    also: &'static [&'static str],
    /// The files that are it, the first that answers counts.
    files: &'static [&'static str],
    ask: &'static [&'static str],
    /// Its version is the first number after this.
    after: &'static str,
}

const fn known(name: &'static str, label: &'static str, ask: &'static [&'static str]) -> Known {
    Known {
        name,
        label,
        also: &[],
        files: &[],
        ask,
        after: "",
    }
}

const VERSION: &[&str] = &["--version"];

/// What is looked for, in the order it is shown.
const LIST: &[Known] = &[
    known("git", "Git", VERSION),
    known("docker", "Docker", VERSION),
    Known {
        also: &["nodejs", "npm"],
        ..known("node", "Node.js", VERSION)
    },
    known("pnpm", "pnpm", VERSION),
    known("yarn", "Yarn", VERSION),
    known("bun", "Bun", VERSION),
    known("deno", "Deno", VERSION),
    Known {
        also: &["python3"],
        files: &["python3", "python"],
        ..known("python", "Python", VERSION)
    },
    known("uv", "uv", VERSION),
    Known {
        also: &["rust", "rustc"],
        ..known("cargo", "Rust", VERSION)
    },
    Known {
        also: &["golang"],
        ..known("go", "Go", &["version"])
    },
    Known {
        also: &["jdk"],
        ..known("java", "Java", &["-version"])
    },
    Known {
        also: &[".net"],
        ..known("dotnet", ".NET", VERSION)
    },
    known("ruby", "Ruby", VERSION),
    known("php", "PHP", VERSION),
    // Its own `--version` may update it: read from its folder instead.
    known("flutter", "Flutter", &[]),
    Known {
        also: &["android"],
        after: "Version ",
        ..known("adb", "Android platform tools", VERSION)
    },
    Known {
        also: &["xcodebuild"],
        files: &["xcodebuild"],
        ..known("xcode", "Xcode", &["-version"])
    },
    known("cmake", "CMake", VERSION),
    known("ffmpeg", "FFmpeg", &["-version"]),
    known("gh", "GitHub CLI", VERSION),
    known("kubectl", "kubectl", &["version", "--client"]),
    known("terraform", "Terraform", &["version"]),
    Known {
        also: &["powershell"],
        ..known("pwsh", "PowerShell 7", VERSION)
    },
];

/// Variables that keep a program to itself while it says its version: no
/// download, no welcome, no look for a newer one.
const QUIET: [(&str, &str); 6] = [
    ("COREPACK_ENABLE_NETWORK", "0"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
    ("CHECKPOINT_DISABLE", "1"),
    ("POWERSHELL_TELEMETRY_OPTOUT", "1"),
];

/// The name in the list for what somebody calls a program (`rust`:
/// `cargo`); none when the list does not know it.
pub fn name_of(asked: &str) -> Option<&'static str> {
    let asked = asked.trim().to_ascii_lowercase();
    LIST.iter()
        .find(|k| k.name == asked || k.also.contains(&asked.as_str()))
        .map(|k| k.name)
}

/// The name people know one of the list by.
pub fn label_of(name: &str) -> Option<&'static str> {
    LIST.iter().find(|k| k.name == name).map(|k| k.label)
}

/// Every name the list has.
pub fn names() -> Vec<&'static str> {
    LIST.iter().map(|k| k.name).collect()
}

/// Where programs come from.
#[derive(Debug, Default)]
enum Source {
    /// Nowhere (tests, until they say).
    #[default]
    None,
    /// This computer's `PATH`.
    Here,
    /// These (tests).
    These(Vec<Program>),
}

/// The programs here, as last looked for.
#[derive(Debug, Default)]
pub struct Programs {
    source: Mutex<Source>,
    known: Mutex<Option<(Instant, Vec<Program>)>>,
    looking: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Programs {
    pub fn enable_for_real(&self) {
        *lock(&self.source) = Source::Here;
    }

    pub fn use_these(&self, programs: Vec<Program>) {
        *lock(&self.source) = Source::These(programs);
    }

    /// Look for them in the background when that was never done, or is an
    /// hour ago.
    pub fn look_if_old(&self, state: &AppState) {
        let old = lock(&self.known)
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= LOOK_EVERY);
        let here = matches!(&*lock(&self.source), Source::Here);
        if here && old && !self.looking.swap(true, Ordering::SeqCst) {
            let state = state.clone();
            tokio::spawn(async move {
                let found = look(&crate::proc::path()).await;
                let programs = &state.machines.resources.programs;
                *lock(&programs.known) = Some((Instant::now(), found));
                programs.looking.store(false, Ordering::SeqCst);
                crate::machines::publish(&state, "resources");
            });
        }
    }

    /// Look for one of the list now, whatever was known of it: somebody says
    /// they just installed it, or a newer version.
    pub async fn look_again(&self, name: &str) {
        let here = matches!(&*lock(&self.source), Source::Here);
        let Some(k) = LIST.iter().find(|k| here && k.name == name) else {
            return;
        };
        // Its installer may have made a folder of its own for it.
        let _ = tokio::task::spawn_blocking(crate::proc::look_for_new_folders).await;
        let found = find(k, &crate::proc::path(), apples_tools_are_there().await).await;
        if let Some((_, all)) = lock(&self.known).as_mut() {
            renew(all, name, found);
        }
    }

    /// As last looked for ([`Self::look_if_old`]); none before the first
    /// look.
    pub async fn known(&self, state: &AppState) -> Option<Vec<Program>> {
        match &*lock(&self.source) {
            Source::None => return Some(Vec::new()),
            Source::These(p) => return Some(p.clone()),
            Source::Here => {}
        }
        self.look_if_old(state);
        let (_, mut found) = lock(&self.known).clone()?;
        if let Some(docker) = found.iter_mut().find(|p| p.name == "docker") {
            docker.running = Some(engine_runs().await);
        }
        Some(found)
    }
}

/// `found` in place of what was known of `name`, in the list's order.
fn renew(all: &mut Vec<Program>, name: &str, found: Option<Program>) {
    all.retain(|p| p.name != name);
    all.extend(found);
    all.sort_by_key(|p| LIST.iter().position(|k| k.name == p.name));
}

/// The programs of the list on `path`, in its order.
async fn look(path: &OsStr) -> Vec<Program> {
    let apple = apples_tools_are_there().await;
    let mut found = Vec::new();
    for some in LIST.chunks(AT_ONCE) {
        let asked = some.iter().map(|k| find(k, path, apple));
        found.extend(
            futures_util::future::join_all(asked)
                .await
                .into_iter()
                .flatten(),
        );
    }
    found
}

/// One of the list, when it is on `path` and answers.
async fn find(k: &Known, path: &OsStr, apple: bool) -> Option<Program> {
    let files = if k.files.is_empty() {
        std::slice::from_ref(&k.name)
    } else {
        k.files
    };
    let there = |version| Program {
        name: k.name.into(),
        label: k.label.into(),
        version,
        running: None,
    };
    for program in on_path(files, path).into_iter().take(TRIES) {
        if !apple && is_apples_stand_in(&program) {
            continue;
        }
        if k.ask.is_empty() {
            return Some(there(flutter_version(&program)));
        }
        if let Some(said) = ask(&program, k.ask).await {
            return Some(there(version_in(&said, k.after)));
        }
    }
    None
}

/// The programs of these names on `path`, in its order.
pub fn on_path(files: &[&str], path: &OsStr) -> Vec<PathBuf> {
    let endings: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let dirs: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .collect();
    let mut out: Vec<PathBuf> = Vec::new();
    for file in files {
        for dir in &dirs {
            for ending in endings {
                let p = dir.join(format!("{file}{ending}"));
                if p.is_file() && !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// What `program` prints when asked, or nothing when it does not answer.
async fn ask(program: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = crate::proc::command(program);
    crate::machines::work::shell::scrub(&mut cmd);
    cmd.args(args)
        .envs(QUIET)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(ANSWER_IN, cmd.output())
        .await
        .ok()?
        .ok()?;
    // Java says it on its error output.
    let both = [out.stdout, out.stderr].map(|b| String::from_utf8_lossy(&b).into_owned());
    out.status.success().then(|| both.join("\n"))
}

/// The first number with a dot in `said` after `after`: `28.3.0`,
/// `3.0.0-beta.1`.
fn version_in(said: &str, after: &str) -> Option<String> {
    let from = said.find(after).map_or(0, |i| i + after.len());
    let rest = &said[from..];
    let mut start = 0;
    while let Some(i) = rest[start..].find(|c: char| c.is_ascii_digit()) {
        let at = start + i;
        let word: String = rest[at..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            .collect();
        let number: &str = word
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .next()?;
        let digits = number.trim_end_matches('.');
        if digits.contains('.') {
            let more = &word[number.len()..];
            let whole = if more.starts_with('-') && digits == number {
                word.as_str()
            } else {
                digits
            };
            return Some(
                whole
                    .trim_end_matches(['.', '-', '+'])
                    .chars()
                    .take(40)
                    .collect(),
            );
        }
        start = at + word.len();
    }
    None
}

/// Flutter's version as it keeps it in its own folder.
fn flutter_version(program: &Path) -> Option<String> {
    let real = std::fs::canonicalize(program).ok()?;
    let kept = real.parent()?.join("cache").join("flutter.version.json");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(kept).ok()?).ok()?;
    version_in(v.get("frameworkVersion")?.as_str()?, "")
}

/// One of macOS's own files that hand over to Apple's developer tools, and
/// offer to install them when there are none.
fn is_apples_stand_in(program: &Path) -> bool {
    cfg!(target_os = "macos")
        && program.parent() == Some(Path::new("/usr/bin"))
        && program.file_name() != Some(OsStr::new("java"))
}

/// Whether Apple's developer tools are installed (`xcode-select` itself
/// never offers them).
async fn apples_tools_are_there() -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    ask(Path::new("/usr/bin/xcode-select"), &["-p"])
        .await
        .is_some_and(|said| Path::new(said.trim()).is_dir())
}

/// Whether Docker's engine takes a connection.
#[cfg(unix)]
async fn engine_runs() -> bool {
    let home = crate::claude::user_home_dir().unwrap_or_default();
    let mut sockets: Vec<PathBuf> = std::env::var("DOCKER_HOST")
        .ok()
        .and_then(|h| h.strip_prefix("unix://").map(PathBuf::from))
        .into_iter()
        .collect();
    sockets.push("/var/run/docker.sock".into());
    // Docker Desktop, OrbStack, Colima, Rancher Desktop.
    sockets.extend(
        [
            ".docker/run/docker.sock",
            ".orbstack/run/docker.sock",
            ".colima/default/docker.sock",
            ".rd/docker.sock",
        ]
        .map(|s| home.join(s)),
    );
    for s in sockets.iter().filter(|s| s.exists()) {
        let connect = tokio::net::UnixStream::connect(s);
        if matches!(tokio::time::timeout(ENGINE_IN, connect).await, Ok(Ok(_))) {
            return true;
        }
    }
    false
}

/// Whether Docker's engine has its pipe open.
#[cfg(windows)]
async fn engine_runs() -> bool {
    let look = || {
        std::fs::read_dir(r"\\.\pipe\").is_ok_and(|names| {
            names
                .flatten()
                .any(|n| n.file_name().eq_ignore_ascii_case("docker_engine"))
        })
    };
    tokio::time::timeout(ENGINE_IN, tokio::task::spawn_blocking(look))
        .await
        .is_ok_and(|r| r.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_found_in_what_a_program_says() {
        let v = |said: &str| version_in(said, "").unwrap_or_default();
        assert_eq!(v("git version 2.54.0 (Apple Git-157)\n"), "2.54.0");
        assert_eq!(v("Docker version 29.10.2, build 57d3ebd"), "29.10.2");
        assert_eq!(v("v24.18.0\n"), "24.18.0");
        assert_eq!(v("go version go1.25.1 darwin/arm64"), "1.25.1");
        assert_eq!(v("\nopenjdk version \"21.0.4\" 2024-07-16"), "21.0.4");
        assert_eq!(v("Xcode 27.3\nBuild version 27C47"), "27.3");
        assert_eq!(v("PowerShell 7.6.0-preview.2."), "7.6.0-preview.2");
        assert_eq!(v("Client Version: v1.36.1"), "1.36.1");
        // A date or a year is not one; nothing is nothing.
        assert_eq!(v("made 2026, version 3.1"), "3.1");
        assert_eq!(v("no numbers here"), "");
        let adb = "Android Debug Bridge version 1.0.41\nVersion 37.0.3-16887417\n";
        assert_eq!(version_in(adb, "Version ").unwrap(), "37.0.3-16887417");
    }

    #[test]
    fn a_program_looked_for_again_takes_its_old_place() {
        let p = |name: &str, version: &str| Program {
            name: name.into(),
            label: name.into(),
            version: Some(version.into()),
            running: None,
        };
        let mut all = vec![p("git", "2.1"), p("node", "18.0.0"), p("uv", "0.1")];
        all.sort_by_key(|p| LIST.iter().position(|k| k.name == p.name));
        let order: Vec<String> = all.iter().map(|p| p.name.clone()).collect();
        renew(&mut all, "node", Some(p("node", "24.18.0")));
        assert!(all.contains(&p("node", "24.18.0")) && !all.contains(&p("node", "18.0.0")));
        assert_eq!(
            all.iter().map(|p| &p.name).collect::<Vec<_>>(),
            order.iter().collect::<Vec<_>>()
        );
        // Gone, and there again.
        renew(&mut all, "node", None);
        assert_eq!(all.len(), 2);
        renew(&mut all, "node", Some(p("node", "24.18.0")));
        assert_eq!(
            all.iter().map(|p| &p.name).collect::<Vec<_>>(),
            order.iter().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_program_is_known_by_the_names_people_use() {
        assert_eq!(name_of(" Rust "), Some("cargo"));
        assert_eq!(name_of("docker"), Some("docker"));
        assert_eq!(name_of("npm"), Some("node"));
        assert_eq!(name_of("photoshop"), None);
        let all = names();
        let mut one_each = all.clone();
        one_each.sort_unstable();
        one_each.dedup();
        assert_eq!(one_each.len(), all.len());
        for k in LIST {
            assert!(k.also.iter().all(|a| !all.contains(a)), "{}", k.name);
        }
    }

    #[cfg(unix)]
    fn program(dir: &Path, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_programs_on_the_path_are_found_with_their_versions() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        // The first one of a name that answers counts.
        program(&a, "node", "exit 1");
        program(&b, "node", "echo v24.18.0");
        program(&b, "java", "echo 'openjdk version \"21.0.4\"' >&2");
        program(&b, "docker", "echo Docker is here");
        // Without a variable of ours, and told to stay off the network.
        program(&b, "yarn", "echo \"1.2.$COREPACK_ENABLE_NETWORK\"");
        // Flutter is read, never started.
        program(&b, "flutter", "touch \"$0.started\"");
        std::fs::create_dir_all(b.join("cache")).unwrap();
        let kept = r#"{"frameworkVersion":"3.47.7","channel":"stable"}"#;
        std::fs::write(b.join("cache/flutter.version.json"), kept).unwrap();
        // A folder is no program.
        std::fs::create_dir_all(b.join("go")).unwrap();
        let path = std::env::join_paths([&a, &b]).unwrap();
        let found = look(&path).await;
        let said: Vec<(&str, Option<&str>)> = found
            .iter()
            .map(|p| (p.name.as_str(), p.version.as_deref()))
            .collect();
        assert_eq!(
            said,
            [
                ("docker", None),
                ("node", Some("24.18.0")),
                ("yarn", Some("1.2.0")),
                ("java", Some("21.0.4")),
                ("flutter", Some("3.47.7")),
            ]
        );
        assert!(!b.join("flutter.started").exists());
        // Nothing names where it is.
        let wire = serde_json::to_string(&found).unwrap();
        assert!(!wire.contains(dir.path().to_str().unwrap()), "{wire}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn apples_stand_ins_are_told_apart() {
        assert!(is_apples_stand_in(Path::new("/usr/bin/git")));
        assert!(!is_apples_stand_in(Path::new("/usr/bin/java")));
        assert!(!is_apples_stand_in(Path::new("/opt/homebrew/bin/git")));
    }
}
