//! Where an extension's files come from (docs/PLUGINS.md "Where its files
//! come from"). Anthropic hands them to the Claude app only, so there are
//! three ways:
//!
//! * the **Claude app** on this computer has it: its folder is copied;
//! * its developers publish it on **GitHub**: the file of a release, held to
//!   the SHA-256 GitHub gives for it. The repository is the one Anthropic's
//!   directory names; the release may be a newer one than it lists;
//! * a **file** the person chose.
//!
//! Whatever it is, it is unpacked into a folder of its own first and shown —
//! what it runs, what it asks for, what it can do. Nothing of it runs, and
//! Claude Code hears of it only once the person adds it. A read is held for
//! half an hour.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::files::{self, Size};
use super::manifest::{self, Manifest, System};
use super::Place;
use crate::claude::plugins::directory::{self, Entry};
use crate::claude::plugins::fetch;
use crate::machines::resources::programs;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

const KEPT: Duration = Duration::from_secs(30 * 60);
const READS_MAX: usize = 3;
/// The largest file taken.
pub const FILE_MAX: u64 = 700 * 1024 * 1024;
/// How long GitHub's list of releases is used.
const RELEASES_FRESH: Duration = Duration::from_secs(10 * 60);
const RELEASES_MAX: usize = 15;
const API: &str = "https://api.github.com";
const FILES: &str = "https://github.com";

/// Where one came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Origin {
    ClaudeApp,
    Github,
    #[default]
    File,
}

/// A folder that goes when nobody needs it any more.
#[derive(Debug)]
pub(super) struct Folder(PathBuf);

impl Folder {
    fn new(place: &Place) -> Result<Self, String> {
        let dir = place
            .reading()
            .join(crate::server::auth::random_token("rd_"));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }

    /// The extension's files in it.
    pub(super) fn bundle(&self) -> PathBuf {
        self.0.join("bundle")
    }

    /// Where files go that could not be put in their place.
    pub(super) fn failed(&self) -> PathBuf {
        self.0.join("failed")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let dir = std::mem::take(&mut self.0);
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(dir);
        });
    }
}

/// An extension that was read and may be added.
#[derive(Debug)]
pub(super) struct Read {
    pub id: String,
    at: Instant,
    pub from: Origin,
    /// The directory's entry it is of.
    pub entry: Option<String>,
    /// The name of the one it was chosen for, which it does not look like.
    pub unlike: Option<String>,
    pub repository: Option<String>,
    /// The version its release is called: a manifest may say another.
    pub release: Option<String>,
    pub sha256: Option<String>,
    /// GitHub gave no checksum to hold it to.
    pub unchecked: bool,
    pub folder: Folder,
    pub size: Size,
    pub manifest: Manifest,
}

impl Read {
    /// What the files in `folder` are.
    fn of(folder: Folder, size: Size) -> Result<Self, String> {
        Ok(Self {
            id: crate::server::auth::random_token("ex_"),
            at: Instant::now(),
            from: Origin::File,
            entry: None,
            unlike: None,
            repository: None,
            release: None,
            sha256: None,
            unchecked: false,
            manifest: files::manifest(&folder.bundle())?,
            folder,
            size,
        })
    }
}

/// How far a read is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// It came; now it is unpacked.
    pub unpacking: bool,
    pub bytes: u64,
    pub total: u64,
}

/// What stands in for GitHub in a test: one address for both.
#[derive(Debug, Default)]
pub struct Shelf {
    /// The Claude app and GitHub are looked at (never in a test by itself).
    on: AtomicBool,
    github: Mutex<Option<String>>,
    claude_app: Mutex<Option<PathBuf>>,
    reads: Mutex<Vec<Arc<Read>>>,
    progress: Mutex<Option<Progress>>,
    releases: Mutex<HashMap<String, (Instant, Vec<Release>)>>,
    /// One read at a time.
    reading: tokio::sync::Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn bad(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_extension", why)
}

impl Shelf {
    /// Look at the Claude app here and at GitHub (the app, as it starts).
    pub fn enable_for_real(&self) {
        self.on.store(true, Ordering::Relaxed);
    }

    /// Stand-ins for both (tests).
    pub fn use_these(&self, github: &str, claude_app: &Path) {
        *lock(&self.github) = Some(github.to_string());
        *lock(&self.claude_app) = Some(claude_app.to_path_buf());
    }

    pub fn progress(&self) -> Option<Progress> {
        *lock(&self.progress)
    }

    fn all(&self) -> MutexGuard<'_, Vec<Arc<Read>>> {
        let mut reads = lock(&self.reads);
        reads.retain(|r| r.at.elapsed() < KEPT);
        reads
    }

    /// Keep what was read for whoever adds it, for half an hour.
    fn hold(state: &AppState, read: Read) -> Arc<Read> {
        let shelf = &state.extensions.reads;
        let read = Arc::new(read);
        let mut reads = shelf.all();
        while reads.len() >= READS_MAX {
            reads.remove(0);
        }
        reads.push(read.clone());
        let (state, id) = (state.clone(), read.id.clone());
        tokio::spawn(async move {
            tokio::time::sleep(KEPT).await;
            state.extensions.reads.drop_read(&id);
        });
        read
    }

    pub(super) fn get(&self, id: &str) -> ApiResult<Arc<Read>> {
        let gone = || {
            ApiError::not_found(
                "read_gone",
                "What was read is no longer held here. Get its files again.",
            )
        };
        self.all()
            .iter()
            .find(|r| r.id == id)
            .cloned()
            .ok_or_else(gone)
    }

    /// Nobody wants it any more.
    pub fn drop_read(&self, id: &str) {
        self.all().retain(|r| r.id != id);
    }

    /// Where the Claude app keeps its extensions here, the likeliest first.
    fn app_folders(&self) -> Vec<PathBuf> {
        if let Some(dir) = lock(&self.claude_app).clone() {
            return vec![dir];
        }
        if !self.on.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        app_folders(System::here(), &env)
    }

    /// The folder of an extension the Claude app has here, and its manifest.
    fn in_app(&self, id: &str) -> Option<(PathBuf, Manifest)> {
        if !directory::valid_id(id) {
            return None;
        }
        self.app_folders().into_iter().find_map(|dir| {
            let folder = dir.join(id);
            files::manifest(&folder).ok().map(|m| (folder, m))
        })
    }
}

/// The Claude app's data folder has one for its extensions, each unpacked in
/// a folder named after its id. A Windows app from the Store has its data
/// folder inside its package's.
fn app_folders(system: System, env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Vec<PathBuf> {
    let base: Vec<PathBuf> = match system {
        System::Mac => env("HOME")
            .map(|h| PathBuf::from(h).join("Library/Application Support"))
            .into_iter()
            .collect(),
        System::Linux => env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))
            .into_iter()
            .collect(),
        System::Windows => {
            let packages = env("LOCALAPPDATA").map(|l| PathBuf::from(l).join("Packages"));
            let store = packages
                .and_then(|p| std::fs::read_dir(p).ok())
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
                .map(|e| e.path().join("LocalCache").join("Roaming"));
            store.chain(env("APPDATA").map(PathBuf::from)).collect()
        }
    };
    base.into_iter()
        .map(|b| b.join("Claude").join("Claude Extensions"))
        .collect()
}

/// The version of it the Claude app has here.
pub async fn in_app(state: &AppState, id: &str) -> Option<String> {
    let (state, id) = (state.clone(), id.to_string());
    tokio::task::spawn_blocking(move || state.extensions.reads.in_app(&id))
        .await
        .ok()?
        .map(|(_, m)| m.version)
}

// ─────────────────────────────── GitHub ───────────────────────────────

/// `owner/repo` of a GitHub page.
pub fn repository(e: &Entry) -> Option<String> {
    let url = reqwest::Url::parse(e.extension()?.repository.as_deref()?).ok()?;
    if !matches!(url.host_str(), Some("github.com" | "www.github.com")) {
        return None;
    }
    let mut parts = url.path_segments()?.filter(|p| !p.is_empty());
    let (owner, repo) = (parts.next()?, parts.next()?);
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let word = |s: &str, more: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !matches!(s, "." | "..")
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
    };
    (word(owner, "-") && word(repo, "-_.")).then(|| format!("{owner}/{repo}"))
}

/// A release with an extension's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub prerelease: bool,
    /// When it was published (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
    /// It is the version Anthropic's directory lists.
    pub listed: bool,
    /// The likeliest for this computer first.
    pub files: Vec<Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub name: String,
    pub size: u64,
    /// Its name says another system or processor than this computer's.
    pub other: bool,
    #[serde(skip)]
    pub sha256: Option<String>,
}

/// The version in a release's name: `v4.1.4`, `Azure.Mcp.Server-3.0.3`.
fn version_of(tag: &str) -> String {
    let number = regex::Regex::new(r"\d+(?:\.\d+)+(?:[-+][0-9A-Za-z.+-]+)?$").ok();
    number
        .and_then(|r| r.find(tag).map(|m| m.as_str().to_string()))
        .unwrap_or_else(|| tag.to_string())
}

/// Whether a file's name says a system or processor other than these.
fn is_for_other(name: &str, system: System, arch: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let says = |words: &[&str]| {
        name.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| words.contains(&w))
    };
    let mac = says(&["osx", "macos", "darwin", "mac"]);
    let windows = says(&["win", "windows", "win32", "win64"]);
    let linux = says(&["linux"]);
    let arm = says(&["arm64", "aarch64"]);
    let intel = says(&["x64", "amd64"]) || name.contains("x86_64");
    let here = match system {
        System::Mac => mac,
        System::Windows => windows,
        System::Linux => linux,
    };
    let its = match arch {
        "aarch64" => arm,
        _ => intel,
    };
    ((mac || windows || linux) && !here) || ((arm || intel) && !its)
}

/// The releases of `answer` (GitHub's) with a file of an extension.
fn releases_in(answer: &Value, listed: &str, system: System, arch: &str) -> Vec<Release> {
    let mut out = Vec::new();
    for r in answer.as_array().into_iter().flatten() {
        let Some(tag) = r.get("tag_name").and_then(Value::as_str) else {
            continue;
        };
        let assets = r.get("assets").and_then(Value::as_array);
        let mut files: Vec<Asset> = assets
            .into_iter()
            .flatten()
            .filter_map(|a| {
                let name = a.get("name")?.as_str()?;
                let lower = name.to_ascii_lowercase();
                if !(lower.ends_with(".mcpb") || lower.ends_with(".dxt")) {
                    return None;
                }
                let digest = a.get("digest").and_then(Value::as_str);
                Some(Asset {
                    name: name.to_string(),
                    size: a.get("size")?.as_u64()?,
                    other: is_for_other(name, system, arch),
                    sha256: digest
                        .and_then(|d| d.strip_prefix("sha256:"))
                        .map(str::to_ascii_lowercase),
                })
            })
            .collect();
        if files.is_empty() || r.get("draft").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        files.sort_by_key(|f| {
            let odd = f.name.to_ascii_lowercase().contains("unsigned");
            (f.other, odd, f.name.len())
        });
        let version = version_of(tag);
        out.push(Release {
            listed: !listed.is_empty() && version == listed,
            tag: tag.to_string(),
            // (Not everybody ticks GitHub's box for one.)
            prerelease: r.get("prerelease").and_then(Value::as_bool) == Some(true)
                || manifest::is_trial(&version),
            published: r
                .get("published_at")
                .and_then(Value::as_str)
                .map(str::to_string),
            version,
            files,
        });
    }
    // The newest ones, and the one the directory lists wherever it is.
    let kept = out
        .iter()
        .position(|r| r.listed)
        .filter(|i| *i >= RELEASES_MAX);
    let old = kept.map(|i| out.swap_remove(i));
    out.truncate(RELEASES_MAX);
    out.extend(old);
    out
}

fn github_away(why: impl std::fmt::Display) -> ApiError {
    ApiError::unprocessable(
        "github_unreachable",
        format!("GitHub could not be read: {why}"),
    )
}

async fn entry_of(state: &AppState, id: &str) -> ApiResult<Entry> {
    let e = state.plugin_directory.entry(id).await;
    e.filter(|e| e.extension().is_some()).ok_or_else(|| {
        ApiError::not_found(
            "extension_not_found",
            "Anthropic's directory has no such extension.",
        )
    })
}

/// The releases of an extension its developers publish on GitHub.
pub async fn releases(state: &AppState, id: &str) -> ApiResult<Vec<Release>> {
    let entry = entry_of(state, id).await?;
    let repo = repository(&entry)
        .ok_or_else(|| ApiError::not_found("no_repository", "It is not on GitHub."))?;
    let shelf = &state.extensions.reads;
    if let Some((at, r)) = lock(&shelf.releases).get(&repo) {
        if at.elapsed() < RELEASES_FRESH {
            return Ok(r.clone());
        }
    }
    let stand = lock(&shelf.github).clone();
    if stand.is_none() && !shelf.on.load(Ordering::Relaxed) {
        return Err(github_away("it is not asked here."));
    }
    let base = stand.as_deref().unwrap_or(API);
    let client = fetch::github(stand.as_deref()).map_err(github_away)?;
    let answer = client
        .get(format!("{base}/repos/{repo}/releases?per_page=100"))
        .header("accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| github_away(fetch::plain(e)))?;
    match answer.status().as_u16() {
        200 => {}
        404 => return Ok(Vec::new()),
        403 | 429 => {
            return Err(github_away(
                "it answers only so many questions an hour. Try again later, or choose the \
                 extension's file.",
            ))
        }
        s => return Err(github_away(format!("it answered {s}."))),
    }
    let bytes = fetch::body(answer, 16 * 1024 * 1024)
        .await
        .map_err(github_away)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(github_away)?;
    let listed = entry.extension().map(|e| e.version.as_str()).unwrap_or("");
    let found = releases_in(&v, listed, System::here(), std::env::consts::ARCH);
    lock(&shelf.releases).insert(repo, (Instant::now(), found.clone()));
    Ok(found)
}

// ─────────────────────────────── reading ───────────────────────────────

/// What to read.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "from", rename_all = "camelCase")]
pub enum Source {
    /// The one the Claude app has here.
    ClaudeApp { id: String },
    /// A file of a release on GitHub.
    Github {
        id: String,
        tag: String,
        file: String,
    },
}

/// Shows how far it is while it lives.
struct Showing<'a>(&'a Shelf);

impl<'a> Showing<'a> {
    fn new(shelf: &'a Shelf, total: u64) -> Self {
        *lock(&shelf.progress) = Some(Progress {
            unpacking: false,
            bytes: 0,
            total,
        });
        Self(shelf)
    }

    fn set(&self, with: impl FnOnce(&mut Progress)) {
        if let Some(p) = lock(&self.0.progress).as_mut() {
            with(p);
        }
    }
}

impl Drop for Showing<'_> {
    fn drop(&mut self) {
        *lock(&self.0.progress) = None;
    }
}

/// The one before may just have been stopped: it is given a moment to end.
async fn one_at_a_time(shelf: &Shelf) -> ApiResult<tokio::sync::MutexGuard<'_, ()>> {
    let turn = tokio::time::timeout(Duration::from_secs(3), shelf.reading.lock());
    turn.await.map_err(|_| {
        ApiError::conflict(
            "extension_reading",
            "Another extension is being read. Try again when it is done.",
        )
    })
}

async fn blocking<T: Send + 'static>(
    run: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> ApiResult<T> {
    tokio::task::spawn_blocking(run)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(bad)
}

/// Read one from the Claude app here, or from GitHub.
pub async fn read(state: &AppState, source: Source) -> ApiResult<Value> {
    let shelf = &state.extensions.reads;
    let _one = one_at_a_time(shelf).await?;
    let place = Place::of(state)?;
    let held = match source {
        Source::ClaudeApp { id } => {
            let there = state.clone();
            let read = blocking(move || {
                let (from, _) = there
                    .extensions
                    .reads
                    .in_app(&id)
                    .ok_or("The Claude app on this computer does not have it.")?;
                let folder = Folder::new(&place)?;
                let size = files::copy(&from, &folder.bundle())?;
                let read = Read::of(folder, size)?;
                Ok(Read {
                    from: Origin::ClaudeApp,
                    entry: Some(id),
                    ..read
                })
            })
            .await?;
            Shelf::hold(state, read)
        }
        Source::Github { id, tag, file } => from_github(state, place, id, tag, file).await?,
    };
    view(state, &held).await
}

async fn from_github(
    state: &AppState,
    place: Place,
    id: String,
    tag: String,
    file: String,
) -> ApiResult<Arc<Read>> {
    let entry = entry_of(state, &id).await?;
    // Only what GitHub itself just named: neither becomes part of an address
    // because a request says so.
    let all = releases(state, &id).await?;
    let release = all.iter().find(|r| r.tag == tag);
    let asset = release.and_then(|r| r.files.iter().find(|f| f.name == file));
    let (Some(repo), Some(asset)) = (repository(&entry), asset) else {
        return Err(ApiError::not_found(
            "release_not_found",
            "GitHub has no such file any more. Look at its versions again.",
        ));
    };
    let shelf = &state.extensions.reads;
    let stand = lock(&shelf.github).clone();
    let base = stand.as_deref().unwrap_or(FILES);
    let mut url = reqwest::Url::parse(base).map_err(github_away)?;
    if let Ok(mut path) = url.path_segments_mut() {
        path.extend(repo.split('/'));
        path.extend(["releases", "download"]);
        path.extend(tag.split('/'));
        path.push(&file);
    }
    let answer = fetch::github(stand.as_deref())
        .map_err(github_away)?
        .get(url)
        .send()
        .await
        .map_err(|e| github_away(fetch::plain(e)))?;
    if !answer.status().is_success() {
        return Err(github_away(format!("it answered {}.", answer.status())));
    }
    let showing = Showing::new(shelf, asset.size);
    let folder = blocking(move || Folder::new(&place)).await?;
    let chunks = answer
        .bytes_stream()
        .map(|c| c.map_err(|e| github_away(fetch::plain(e))));
    let sha256 = keep(&folder, chunks, &showing).await?;
    if asset.sha256.as_ref().is_some_and(|s| *s != sha256) {
        return Err(github_away(
            "what came is not the file GitHub describes. Try again.",
        ));
    }
    let read = unpack(folder, &showing).await?;
    // (A repository may publish more than one.)
    let its = looks_like(&entry, &read.manifest, &state.plugin_directory.known());
    Ok(Shelf::hold(
        state,
        Read {
            from: Origin::Github,
            entry: its.then_some(id),
            unlike: (!its).then_some(entry.name),
            repository: Some(repo),
            release: release.map(|r| r.version.clone()),
            unchecked: asset.sha256.is_none(),
            sha256: Some(sha256),
            ..read
        },
    ))
}

/// Write what comes into the folder's file; its SHA-256.
async fn keep<C: AsRef<[u8]>>(
    folder: &Folder,
    chunks: impl futures_util::Stream<Item = ApiResult<C>>,
    showing: &Showing<'_>,
) -> ApiResult<String> {
    let mut sink = fetch::Sink::create(&folder.0.join("file"), FILE_MAX)
        .await
        .map_err(bad)?;
    let mut chunks = std::pin::pin!(chunks);
    while let Some(chunk) = chunks.next().await {
        let taken = sink.take(chunk?.as_ref()).await;
        taken.map_err(|why| bad(format!("The file could not be taken: {why}.")))?;
        showing.set(|p| p.bytes = sink.bytes);
    }
    sink.finish().await.map_err(bad)
}

async fn unpack(folder: Folder, showing: &Showing<'_>) -> ApiResult<Read> {
    showing.set(|p| p.unpacking = true);
    blocking(move || {
        let file = folder.0.join("file");
        let size = files::unpack(&file, &folder.bundle())?;
        let _ = std::fs::remove_file(&file);
        Read::of(folder, size)
    })
    .await
}

/// Read a file the person chose, as it comes. `entry`: the one of the
/// directory they were asked for it for.
pub async fn read_file(
    state: &AppState,
    entry: Option<String>,
    total: u64,
    body: axum::body::Body,
) -> ApiResult<Value> {
    let shelf = &state.extensions.reads;
    let _one = one_at_a_time(shelf).await?;
    let place = Place::of(state)?;
    if total > FILE_MAX {
        return Err(bad(format!(
            "The file is larger than {} MB, the most Mother Claude takes.",
            FILE_MAX / (1024 * 1024)
        )));
    }
    let showing = Showing::new(shelf, total);
    let folder = blocking(move || Folder::new(&place)).await?;
    let chunks = body
        .into_data_stream()
        .map(|c| c.map_err(|e| bad(format!("The file did not come whole: {e}."))));
    let sha256 = keep(&folder, chunks, &showing).await?;
    let read = unpack(folder, &showing).await?;
    let meant = match &entry {
        Some(id) => state.plugin_directory.entry(id).await,
        None => None,
    };
    let (its, others) = match meant {
        Some(e) if looks_like(&e, &read.manifest, &state.plugin_directory.known()) => {
            (Some(e.id), None)
        }
        Some(e) => (None, Some(e.name)),
        None => (None, None),
    };
    let held = Shelf::hold(
        state,
        Read {
            entry: its,
            unlike: others,
            sha256: Some(sha256),
            ..read
        },
    );
    view(state, &held).await
}

/// Whether a file may be the entry somebody got it for: they share a word of
/// their names that is not everybody's, or their maker has only this one. The
/// directory does not say what an extension calls itself.
fn looks_like(e: &Entry, m: &Manifest, known: &[Entry]) -> bool {
    /// Words that tell no extension from another.
    const COMMON: [&str; 18] = [
        "mcp",
        "server",
        "servers",
        "the",
        "for",
        "and",
        "with",
        "tool",
        "tools",
        "extension",
        "desktop",
        "claude",
        "api",
        "app",
        "ant",
        "dir",
        "official",
        "integration",
    ];
    let words = |all: &[&str]| -> std::collections::BTreeSet<String> {
        all.iter()
            .flat_map(|t| t.split(|c: char| !c.is_alphanumeric()))
            .map(str::to_lowercase)
            .filter(|w| w.chars().count() > 2 && !COMMON.contains(&w.as_str()))
            .collect()
    };
    let maker = words(&[e.publisher.as_deref().unwrap_or_default()]);
    let by = words(&[m.publisher.as_deref().unwrap_or_default()]);
    let own = e.id.rsplit('.').next().unwrap_or(&e.id);
    let (its, files) = (words(&[&e.name, own]), words(&[&m.title, &m.name]));
    // A maker's name says nothing between two of its own.
    let telling = |w: &&String| !maker.contains(*w) || its.is_subset(&maker);
    if its.intersection(&files).any(|w| telling(&w)) {
        return true;
    }
    let same_maker = |o: &&Entry| o.extension().is_some() && o.publisher == e.publisher;
    !maker.is_disjoint(&by) && known.iter().filter(same_maker).count() <= 1
}

// ─────────────────────────────── showing ───────────────────────────────

/// A program an extension needs on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub name: String,
    pub label: String,
    /// The versions it asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wants: Option<String>,
    /// Whether it is here; absent when nobody looked yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub here: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The version here is one it asks for, as far as can be told.
    pub enough: bool,
}

/// How long the first look for this computer's programs is waited for.
const LOOK_TRIES: u32 = 24;
const LOOK_EVERY: Duration = Duration::from_millis(250);

pub(super) async fn need(state: &AppState, m: &Manifest) -> Option<Need> {
    let (name, wants) = m.needs(System::here())?;
    let known = programs::name_of(&name);
    let label = known.and_then(programs::label_of).unwrap_or(&name);
    let mut need = Need {
        label: label.to_string(),
        wants,
        here: None,
        version: None,
        enough: true,
        name: name.clone(),
    };
    let Some(known) = known else {
        need.here = Some(super::on_path(&[&name]));
        return Some(need);
    };
    for _ in 0..LOOK_TRIES {
        if let Some(all) = state.machines.resources.programs(state).await {
            let found = all.into_iter().find(|p| p.name == known);
            need.here = Some(found.is_some());
            need.version = found.and_then(|p| p.version);
            break;
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
    // Installed since the last look: the folders programs are in say so.
    if need.here == Some(false) {
        need.here = Some(super::on_path(match known {
            "python" => &["python3", "python"],
            _ => std::slice::from_ref(&known),
        }));
    }
    if let (Some(has), Some(wants)) = (&need.version, &need.wants) {
        need.enough = manifest::is_enough(has, wants);
    }
    Some(need)
}

/// What was read, once more: a program it needs may be here by now.
pub async fn look(state: &AppState, id: &str) -> ApiResult<Value> {
    let held = state.extensions.reads.get(id)?;
    look_again(state, &held.manifest).await;
    view(state, &held).await
}

/// The program `m` needs is looked for now: the person may just have installed
/// it, or a newer version.
pub(super) async fn look_again(state: &AppState, m: &Manifest) {
    let needs = m.needs(System::here());
    if let Some(known) = needs.and_then(|(name, _)| programs::name_of(&name)) {
        state.machines.resources.look_again(known).await;
    }
}

/// All of it the person should know before they add it.
async fn view(state: &AppState, r: &Read) -> ApiResult<Value> {
    let m = &r.manifest;
    let before = super::record_for(state, r.entry.as_deref(), m)?;
    let system = System::here();
    let line = m.started_as(system);
    Ok(json!({
        "read": r.id,
        "from": r.from,
        "repository": r.repository,
        "sha256": r.sha256,
        "unchecked": r.unchecked,
        "name": m.name,
        "title": m.title,
        "version": m.version,
        "description": m.description,
        "publisher": m.publisher,
        "files": r.size.files,
        "bytes": r.size.bytes,
        "line": line,
        "tools": m.tools,
        "settings": m.settings,
        "need": need(state, m).await,
        "downloads": m.downloads(system),
        "problem": manifest::not_for(&m.platforms, system),
        "unlike": r.unlike,
        "replaces": before.map(|b| json!({ "name": b.name, "version": b.version })),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(
        pairs: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> + 'a {
        |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.into())
    }

    #[test]
    fn the_claude_app_is_looked_for_where_it_keeps_them() {
        let home = env(&[("HOME", "/Users/me")]);
        assert_eq!(
            app_folders(System::Mac, &home),
            [PathBuf::from(
                "/Users/me/Library/Application Support/Claude/Claude Extensions"
            )]
        );
        assert_eq!(
            app_folders(System::Linux, &home),
            [PathBuf::from("/Users/me/.config/Claude/Claude Extensions")]
        );
        // The Store's app first, where there is one.
        let dir = tempfile::tempdir().unwrap();
        let package = dir.path().join("Packages").join("Claude_abc123");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(dir.path().join("Packages").join("Other_1")).unwrap();
        let (local, roaming) = (dir.path().to_str().unwrap(), "/roaming");
        let pairs = [("LOCALAPPDATA", local), ("APPDATA", roaming)];
        let found = app_folders(System::Windows, &env(&pairs));
        assert_eq!(found.len(), 2);
        assert!(found[0].starts_with(package.join("LocalCache").join("Roaming")));
        assert!(found[1].starts_with("/roaming"));
    }

    #[test]
    fn a_file_chosen_for_another_extension_is_noticed() {
        use crate::claude::plugins::directory::tests as entries;
        let blender = entries::entry(entries::blender());
        let file = |name: &str, title: &str, maker: &str| {
            let v = json!({"name": name, "display_name": title, "author": {"name": maker},
                "server": {"mcp_config": {"command": "uv"}}});
            manifest::parse(v.to_string().as_bytes()).unwrap()
        };
        let alone = [blender.clone()];
        let like = |e: &Entry, name: &str, title: &str, maker: &str, known: &[Entry]| {
            looks_like(e, &file(name, title, maker), known)
        };
        assert!(like(&blender, "blender_mcp", "MCP", "", &alone));
        assert!(like(&blender, "server", "Blender MCP Server", "", &alone));
        assert!(like(&blender, "x-1", "X", "Blender Lab", &alone));
        assert!(!like(&blender, "pdf-tools", "PDF Tools", "Someone", &alone));
        assert!(!like(
            &blender,
            "mcp-server",
            "MCP Server",
            "Server",
            &alone
        ));
        // One maker with two: only the names tell them apart.
        let of = |id: &str, name: &str| {
            let mut v = entries::blender();
            v["id"] = json!(id);
            v["name"] = json!(name);
            v["author"]["name"] = json!("SAP");
            entries::entry(v)
        };
        let two = [
            of("sap.fiori-mcp", "SAP Fiori"),
            of("sap.ui5-mcp", "SAP UI5"),
        ];
        assert!(like(
            &two[0],
            "@sap/fiori-mcp-server",
            "SAP Fiori MCP",
            "SAP",
            &two
        ));
        assert!(!like(
            &two[0],
            "@sap/ui5-mcp-server",
            "SAP UI5 MCP",
            "SAP",
            &two
        ));
    }

    #[test]
    fn a_releases_version_is_read_from_its_name() {
        for (tag, version) in [
            ("v4.1.4", "4.1.4"),
            ("1.4.0", "1.4.0"),
            ("Azure.Mcp.Server-4.0.0-beta.14", "4.0.0-beta.14"),
            ("mcp-v2.0", "2.0"),
            ("nightly", "nightly"),
        ] {
            assert_eq!(version_of(tag), version, "{tag}");
        }
    }

    #[test]
    fn the_file_for_this_computer_comes_first() {
        let name = |n: &str| json!({"name": n, "size": 1, "digest": "sha256:AB"});
        let azure = |s: &str| name(&format!("Azure.Mcp.Server-{s}.mcpb"));
        let answer = json!([
            {"tag_name": "v2.0.0", "assets": [
                azure("linux-arm64"), azure("linux-x64"), azure("osx-arm64"),
                azure("osx-x64"), azure("win-arm64"), azure("win-x64")]},
            {"tag_name": "v1.9.0-rc.1", "prerelease": false, "published_at": "2026-12-01T00:00:00Z",
             "assets": [name("tool-unsigned.mcpb"), name("tool.mcpb"), name("tool.zip")]},
            {"tag_name": "v1.8.0", "assets": [name("source.tar.gz")]},
            {"tag_name": "v1.7.0", "draft": true, "assets": [name("tool.dxt")]},
            {"tag_name": "v1.6.0", "assets": [name("darwin-tools.DXT")]},
            {"assets": [name("tool.mcpb")]},
        ]);
        for (system, arch, first) in [
            (System::Mac, "aarch64", "osx-arm64"),
            (System::Windows, "x86_64", "win-x64"),
            (System::Linux, "x86_64", "linux-x64"),
        ] {
            let r = releases_in(&answer, "1.6.0", system, arch);
            assert_eq!(r.len(), 3);
            assert_eq!(
                r[0].files[0].name,
                format!("Azure.Mcp.Server-{first}.mcpb"),
                "{system:?}"
            );
            assert!(!r[0].files[0].other && r[0].files[1].other);
            assert_eq!(r[1].files[0].name, "tool.mcpb");
            assert!(r[1].prerelease && !r[1].listed);
            assert_eq!(r[1].files[0].sha256.as_deref(), Some("ab"));
            assert!(r[2].listed);
        }
        assert_eq!(
            releases_in(&json!({"message": "?"}), "", System::Mac, ""),
            []
        );
    }

    #[test]
    fn the_listed_version_is_kept_however_old() {
        let r = |i: usize| {
            let files = [json!({"name": "a.mcpb", "size": 1})];
            json!({"tag_name": format!("v1.{i}.0"), "assets": files})
        };
        let answer = Value::Array((0..40).rev().map(r).collect());
        let found = releases_in(&answer, "1.3.0", System::Mac, "aarch64");
        assert_eq!(found.len(), RELEASES_MAX + 1);
        assert_eq!(found[0].version, "1.39.0");
        assert_eq!(found.last().unwrap().version, "1.3.0");
        assert!(found.last().unwrap().listed);
    }
}
