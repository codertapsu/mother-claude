//! Backups of each account's data to a folder of the user's choosing (iCloud
//! Drive and Google Drive included), restore from them, and pull from a set
//! another machine pushed (docs/ACCOUNTS.md D6, D7, §4.3, §5.10, §5.11).
//!
//! **A set** is `<folder>/<account name>/`:
//!
//! ```text
//! set.json                    plaintext, display only: version, account name, the set's public key, machines
//! identity.age                the set's X25519 key, encrypted with the backup passphrase (scrypt)
//! index.json.age              what is in the set, encrypted to the set's key and authenticated
//! sessions/<id>.tar.gz.age    one archive per session (paths relative to the config directory)
//! config/<time>.tar.gz.age    the configuration bundle, the last five
//! ```
//!
//! Every archive is `tar` + `gzip` + `age` and opens without Mother Claude:
//! `age -d -o key.txt identity.age && age -d -i key.txt sessions/<id>.tar.gz.age
//! | tar xz`. The passphrase's work factor (about a second of scrypt) is paid
//! once per run, for `identity.age`, not once per archive.
//!
//! **Nothing but `identity.age` is trusted on its own.** The folder is shared
//! (a cloud folder) and age's X25519 encryption does not say who encrypted:
//! anyone who can write the folder can encrypt an index or an archive to the
//! public key in `set.json`. So the index's first line is an HMAC-SHA256 of the
//! rest, keyed from the set's secret key (which only the passphrase opens), and
//! an index without a valid one is refused; every archive and bundle is checked
//! against the SHA-256 the authenticated index names before it is decrypted.
//! `set.json`'s public key is never used: archives are encrypted to the key
//! derived from the identity.
//!
//! A session is re-archived only when its transcript size or its newest file
//! time changed; a live one waits until it is idle. Archives are written to a
//! temp name in the set, fsynced and renamed. Reading the source never touches
//! anything but the files backed up; the set's folder is the only thing
//! written. A restore writes only new files into the target directory, keeps
//! an undo manifest like a transfer's, and warns about a session Claude Code
//! would prune again (`cleanupPeriodDays`).

use std::collections::BTreeMap;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};

use age::secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::home::ClaudeHome;
use super::paths;
use super::secrets::Secret;
use super::transfer::{self, Created, Manifest, Mode, Progress, What};

/// The set format (2: the index is authenticated).
pub const SET_VERSION: u32 = 2;
/// The first word of an index's first line.
const INDEX_MAGIC: &str = "MC-INDEX-2";
/// What the index's HMAC key is derived with (from the set's secret key).
const INDEX_MAC_LABEL: &[u8] = b"mother-claude backup set index v2";
/// Configuration bundles kept per set.
pub const CONFIG_KEEP: usize = 5;
/// A read of the set's folder that makes no progress for this long fails
/// that archive (a file the cloud provider never downloads).
const STALL: Duration = Duration::from_secs(60);
/// The default of Claude Code's `cleanupPeriodDays`.
pub const DEFAULT_CLEANUP_DAYS: i64 = 30;

/// The directories a session's own files live in (archived per session, so
/// never in the configuration bundle).
const SESSION_DIRS: [&str; 4] = ["projects", "file-history", "session-env", "todos"];

/// Never backed up (D6, plus what this machine showed to be runtime state).
const EXCLUDED_DIRS: [&str; 16] = [
    "sessions",
    "jobs",
    "daemon",
    "cache",
    "debug",
    "telemetry",
    "statsig",
    "paste-cache",
    "shell-snapshots",
    "backups",
    "ide",
    "tasks",
    "plugins/cache",
    "plugins/marketplaces",
    "plugins/synced",
    "skills/synced",
];

fn excluded_file(name: &str) -> bool {
    name == ".credentials.json"
        || name == "stats-cache.json"
        || name == ".DS_Store"
        || name.ends_with(".lock")
        || name.starts_with(".last-")
        || name.ends_with(".log")
        || name.ends_with(".tmp")
        || (name.ends_with(".json") && name.contains("cache"))
}

/// Why a backup, restore or pull failed.
#[derive(Debug, thiserror::Error)]
pub enum BackupError {
    #[error("no backup folder is set")]
    NoFolder,
    #[error("no backup passphrase is set")]
    NoPassphrase,
    #[error("the passphrase does not open this backup set")]
    WrongPassphrase,
    /// The index (or `set.json`'s key) is not what this set's key wrote:
    /// changed by someone without the passphrase, or made by another format.
    #[error("{0}")]
    Tampered(String),
    /// A set is there but its key (`identity.age`) is not: never replaced by
    /// a new one, which would make every archive in it unreadable.
    #[error(
        "the backup set in {0} has no key (identity.age) here; if the folder is in the cloud, \
         wait until it has downloaded (or choose Keep Downloaded); to start over, move the set away"
    )]
    KeyMissing(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Io(String),
    /// No storage with that id (§13.1).
    #[error("no storage {0:?}")]
    StorageNotFound(String),
    /// A storage's folder is not there now (an unplugged disk, a cloud folder
    /// that is signed out).
    #[error(
        "the storage {0} is not available: its folder is missing (an unplugged disk, or a cloud \
         folder that is signed out?)"
    )]
    StorageUnavailable(String),
    /// A storage that cannot be added or changed as asked.
    #[error("{0}")]
    InvalidStorage(String),
    /// A session's files changed while they were read: its copy was dropped.
    #[error("{0}")]
    Changed(String),
    #[error(transparent)]
    Transfer(#[from] transfer::TransferError),
}

impl BackupError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoFolder => "no_backup_folder",
            Self::NoPassphrase => "no_backup_passphrase",
            Self::WrongPassphrase => "wrong_passphrase",
            Self::Tampered(_) => "backup_unauthenticated",
            Self::KeyMissing(_) => "set_key_missing",
            Self::Invalid(_) => "invalid_backup",
            Self::Io(_) => "backup_io",
            Self::StorageNotFound(_) => "storage_not_found",
            Self::StorageUnavailable(_) => "storage_unavailable",
            Self::InvalidStorage(_) => "invalid_storage",
            Self::Changed(_) => "session_changed",
            Self::Transfer(e) => e.code(),
        }
    }
}

/// A set's name: a folder name, by the rules account names follow (1–40
/// characters, no `/ \ : * ? " < > |`, no leading dot, no control
/// characters), so a name from a request never leaves its storage.
pub fn clean_set_name(name: &str) -> Result<String, BackupError> {
    super::accounts::clean_name(name)
        .map_err(|e| BackupError::Invalid(format!("not a set name: {e}")))
}

/// How many sessions (and archived ones) each set's index held when this app
/// last read or wrote it, by the index file's size and time: what the storage
/// list shows without opening a set, which takes the passphrase.
type CountKey = (u64, Option<SystemTime>);
type Counts = std::collections::HashMap<PathBuf, (CountKey, usize, usize)>;
static COUNTS: std::sync::LazyLock<std::sync::Mutex<Counts>> =
    std::sync::LazyLock::new(Default::default);

fn index_stamp(set: &Set) -> Option<CountKey> {
    std::fs::metadata(set.index_path())
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}

/// The set's folder as the counts know it (one spelling per folder).
fn counts_key(set: &Set) -> PathBuf {
    std::fs::canonicalize(&set.dir).unwrap_or_else(|_| set.dir.clone())
}

fn note_counts(set: &Set, index: &SetIndex) {
    let Some(stamp) = index_stamp(set) else {
        return;
    };
    let archived = index
        .sessions
        .values()
        .filter(|e| e.archived.is_some())
        .count();
    COUNTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(counts_key(set), (stamp, index.sessions.len(), archived));
}

/// `(sessions, archived)` of a set, when its index is the one this app last
/// read or wrote.
pub fn cached_counts(set: &Set) -> Option<(usize, usize)> {
    let stamp = index_stamp(set)?;
    COUNTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&counts_key(set))
        .filter(|(s, _, _)| *s == stamp)
        .map(|(_, n, a)| (*n, *a))
}

fn io(what: &str, path: &Path, e: impl std::fmt::Display) -> BackupError {
    BackupError::Io(format!("{what} {}: {e}", path.display()))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// This machine as sets know it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThisMachine {
    /// Random, made once per install (`ops::machine_id`): what each set's
    /// `seen` and machine list are keyed by. Never the host name, which two
    /// Macs set up from one another (or left on the default) share.
    pub id: String,
    /// The host name: display only (the machine list, conflict copies).
    pub name: String,
}

/// A machine id: 32 lowercase hex characters.
pub fn is_machine_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// This machine's name, for display in `set.json` and the index.
pub fn host_name() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: gethostname writes at most `buf.len()` bytes into `buf`.
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
            let name = String::from_utf8_lossy(&buf[..end]).trim().to_string();
            if !name.is_empty() {
                return name.trim_end_matches(".local").to_string();
            }
        }
    }
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "this-machine".to_string())
}

fn is_hash12(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A configuration bundle's name, exactly as a push writes it:
/// `YYYY-MM-DDTHH-MM-SSZ-<12 hex>.tar.gz.age` (the hex: the start of its
/// SHA-256). A set's folder is shared (a cloud folder), so an index naming
/// anything else is never followed.
pub fn is_config_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".tar.gz.age") else {
        return false;
    };
    if !stem.is_ascii() || stem.len() != 33 {
        return false;
    }
    let (t, hash) = (&stem.as_bytes()[..20], &stem[20..]);
    let digits = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    digits.iter().all(|&i| t[i].is_ascii_digit())
        && [
            (4, b'-'),
            (7, b'-'),
            (10, b'T'),
            (13, b'-'),
            (16, b'-'),
            (19, b'Z'),
        ]
        .iter()
        .all(|&(i, c)| t[i] == c)
        && hash.strip_prefix('-').is_some_and(is_hash12)
}

/// A session archive's name, exactly as a push writes it:
/// `<id>.<12 hex>.tar.gz.age`. Archives are never rewritten: each push of a
/// session writes a new one, and the index names the current one.
pub fn is_archive_name(name: &str, id: &str) -> bool {
    super::ids::is_session_id(id)
        && name
            .strip_prefix(id)
            .and_then(|r| r.strip_prefix('.'))
            .and_then(|r| r.strip_suffix(".tar.gz.age"))
            .is_some_and(is_hash12)
}

/// Drop what an index may not name: session ids that are not session ids (or
/// differ from their key), archives and configuration bundles with any other
/// name.
fn sanitize_index(mut index: SetIndex) -> SetIndex {
    index.sessions.retain(|key, e| {
        let ok = super::ids::is_session_id(key) && e.id == *key && is_archive_name(&e.archive, key);
        if !ok {
            tracing::warn!("a backup index names an invalid session or archive; ignored");
        }
        ok
    });
    index.config.retain(|c| {
        let ok = is_config_name(&c.name);
        if !ok {
            tracing::warn!("a backup index names an invalid configuration bundle; ignored");
        }
        ok
    });
    index.seen.retain(|machine, _| is_machine_id(machine));
    for seen in index.seen.values_mut() {
        seen.retain(|id, _| super::ids::is_session_id(id));
    }
    index.folder_pairs.retain(|p| {
        let ok = p.valid();
        if !ok {
            tracing::warn!("a backup index names an invalid folder pair; ignored");
        }
        ok
    });
    index.machines.retain(|id, _| is_machine_id(id));
    index
}

// ──────────────────────────────── the set ────────────────────────────────

/// One account's backup set.
#[derive(Debug, Clone)]
pub struct Set {
    pub dir: PathBuf,
}

impl Set {
    /// The set named `name` (after its account, or as Move data named it) in
    /// `folder`: `folder/<name>`, the same on every machine — a name Windows
    /// could not keep as a folder's gets its [`paths::portable_name`]
    /// (`Acme Inc.` → `Acme Inc._`). A set an older build made under the
    /// name itself is found there still (on a Mac `Acme Inc.`; on Windows the
    /// system had dropped the dot, and opens that folder by the same name).
    pub fn new(folder: &Path, name: &str) -> Self {
        let portable = paths::portable_name(name);
        if portable != name {
            let legacy = folder.join(name);
            if holds_set(&legacy) {
                return Self { dir: legacy };
            }
        }
        Self {
            dir: folder.join(portable.as_ref()),
        }
    }

    fn info_path(&self) -> PathBuf {
        self.dir.join("set.json")
    }
    fn identity_path(&self) -> PathBuf {
        self.dir.join("identity.age")
    }
    fn index_path(&self) -> PathBuf {
        self.dir.join("index.json.age")
    }
    fn sessions_dir(&self) -> PathBuf {
        self.dir.join("sessions")
    }
    fn config_dir(&self) -> PathBuf {
        self.dir.join("config")
    }
    /// The archive an index entry names (`sessions/<id>.<hash>.tar.gz.age`),
    /// for a valid name only.
    pub fn session_archive(&self, e: &IndexEntry) -> Option<PathBuf> {
        is_archive_name(&e.archive, &e.id).then(|| self.sessions_dir().join(&e.archive))
    }
    /// `config/<name>`, for a valid bundle name only (never a path out of
    /// `config/`).
    fn config_bundle(&self, name: &str) -> Option<PathBuf> {
        is_config_name(name).then(|| self.config_dir().join(name))
    }
    /// A file of the set by its index path (`sessions/<name>` or
    /// `config/<name>`), for a valid one only.
    fn file(&self, rel: &str) -> Option<PathBuf> {
        match rel.split_once('/')? {
            ("sessions", name) => {
                let id = name.split('.').next()?;
                is_archive_name(name, id).then(|| self.sessions_dir().join(name))
            }
            ("config", name) => self.config_bundle(name),
            _ => None,
        }
    }

    pub fn exists(&self) -> bool {
        self.identity_path().is_file()
    }

    /// Something of a set is in its folder (a file, or a cloud placeholder)
    /// but not its key.
    pub fn key_missing(&self) -> bool {
        !self.exists() && has_files(&self.dir)
    }
}

/// Something of a set is in `dir`: its key, or any other file (a cloud
/// placeholder too).
fn holds_set(dir: &Path) -> bool {
    dir.join("identity.age").is_file() || has_files(dir)
}

/// Whether `dir` holds any file (at any depth) but the ones a file manager
/// leaves in a folder it shows — Finder's `.DS_Store`, Explorer's
/// `desktop.ini` and `Thumbs.db`, in any case: an iCloud placeholder
/// (`.<name>.icloud`) counts, an empty folder does not.
fn has_files(dir: &Path) -> bool {
    const LEFT_BY_FILE_MANAGERS: [&str; 3] = [".DS_Store", "desktop.ini", "Thumbs.db"];
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| match e.file_type() {
            Ok(t) if t.is_dir() => has_files(&e.path()),
            Ok(_) => {
                let name = e.file_name();
                let name = name.to_string_lossy();
                !LEFT_BY_FILE_MANAGERS
                    .iter()
                    .any(|n| name.eq_ignore_ascii_case(n))
            }
            Err(_) => true,
        })
}

/// A machine that pushed to the set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    /// Its [`ThisMachine::id`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its host name (display only).
    pub host: String,
    #[serde(default)]
    pub last_push: Option<i64>,
    /// Its OS (display only; the index's `machines` is what counts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
}

/// `set.json` (the set's only plaintext: names and times).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetInfo {
    pub version: u32,
    pub account: String,
    pub created_at: i64,
    /// The set's public key (`age1…`): what archives are encrypted to.
    pub recipient: String,
    #[serde(default)]
    pub machines: Vec<Machine>,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// One session in the set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    /// The first cwd its transcript records.
    #[serde(default)]
    pub cwd: Option<String>,
    /// The project folder it lived in on the machine that pushed it, as that
    /// machine saw it (the folder its `projects/<name>` stands for there):
    /// a session started on a Mac and continued on Windows is
    /// `D:\dev\app` when Windows pushes it, whatever its first line says.
    /// What a folder pair maps on pull and restore (`cwd` when absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// What the session list calls it when it was archived (its title or
    /// name, else its last prompt; at most 120 characters). Only ever inside
    /// the encrypted index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Size of its transcript(s) when archived.
    pub transcript_bytes: u64,
    /// Its newest file's mtime (epoch ms) when archived.
    pub newest_mtime: i64,
    /// The host name of the machine that pushed it (display only).
    pub host: String,
    /// That machine's id.
    #[serde(default)]
    pub machine: String,
    pub pushed_at: i64,
    /// Its archive's file name in `sessions/` (`<id>.<hash>.tar.gz.age`).
    #[serde(default)]
    pub archive: String,
    pub archive_sha256: String,
    pub archive_bytes: u64,
    pub files: u32,
    /// Moved into this set out of the machine that had it (docs/ACCOUNTS.md
    /// §13.3 rule 4): a pull never brings it to a machine that does not have
    /// it, and a push of a changed copy (a new entry) clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived: Option<Archived>,
    /// Fields a newer version wrote; kept as they were.
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// When, and by which machine, a conversation was moved into a set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Archived {
    pub at: i64,
    /// The machine's id ([`ThisMachine::id`]).
    pub machine: String,
}

/// One configuration bundle in the set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigEntry {
    /// `config/<name>`.
    pub name: String,
    pub created_at: i64,
    pub host: String,
    /// The machine whose configuration it is (each machine keeps its own
    /// last [`CONFIG_KEEP`]).
    #[serde(default)]
    pub machine: String,
    pub fingerprint: String,
    /// The bundle file's SHA-256 and size, checked before it is decrypted.
    #[serde(default)]
    pub archive_sha256: String,
    #[serde(default)]
    pub archive_bytes: u64,
}

/// `index.json.age`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetIndex {
    #[serde(default)]
    pub sessions: BTreeMap<String, IndexEntry>,
    #[serde(default)]
    pub config: Vec<ConfigEntry>,
    /// What each machine (by id) had of each session when it last pushed or
    /// pulled it: the rule for "changed here", "changed there" and "changed
    /// on both sides" (§5.11).
    #[serde(default)]
    pub seen: BTreeMap<String, BTreeMap<String, Seen>>,
    /// Files the index stopped naming, and when: deleted a day later (a push
    /// on another machine may have read an index that still names them).
    #[serde(default)]
    pub superseded: Vec<Superseded>,
    /// Folder pairs (removed ones too, as tombstones): only ever here, in the
    /// encrypted, authenticated index ([`pairs`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub folder_pairs: Vec<pairs::FolderPair>,
    /// Each machine's name and OS, by id, as it wrote them itself.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machines: BTreeMap<String, pairs::MachineInfo>,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// What a machine had of a session when it last pushed or pulled it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    /// Its transcripts' size.
    pub bytes: u64,
    /// Its newest file's time, in whole seconds (what an archive keeps of
    /// it, so a restored copy compares equal).
    pub secs: i64,
    /// The archive the set named of it then.
    pub archive: String,
}

/// Epoch milliseconds to whole seconds.
fn secs(ms: i64) -> i64 {
    ms.div_euclid(1000)
}

impl IndexEntry {
    /// This entry, as a machine that has exactly it records it.
    fn seen(&self) -> Seen {
        Seen {
            bytes: self.transcript_bytes,
            secs: secs(self.newest_mtime),
            archive: self.archive.clone(),
        }
    }
}

/// A file a push replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Superseded {
    /// `sessions/<name>` or `config/<name>`.
    pub path: String,
    pub at: i64,
    /// Kept until then rather than a day after `at`: the archive of an entry
    /// a move took out of the set, kept for that move's undo (seven days).
    /// `at` is then a day before it, so a build that knows only `at` keeps
    /// the file as long.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

impl Superseded {
    /// When the file may go.
    fn deadline(&self) -> i64 {
        self.until.unwrap_or(self.at + GRACE_MS)
    }
}

impl SetIndex {
    /// Every file the index names, as `sessions/<name>` and `config/<name>`.
    fn named(&self) -> std::collections::HashSet<String> {
        self.sessions
            .values()
            .map(|e| format!("sessions/{}", e.archive))
            .chain(self.config.iter().map(|c| format!("config/{}", c.name)))
            .collect()
    }
}

/// A backup set's key: age's X25519 key. age 0.13 deprecates X25519 for
/// new keys in favour of its post-quantum `age::pq` keys, which Mother
/// Claude on age 0.12 (v0.19 and older) cannot decrypt, and a set is read
/// by every computer that pulls from it. So a set keeps X25519, as every
/// set made so far does, until all of them can move together.
#[allow(deprecated)]
type SetIdentity = age::x25519::Identity;
/// The public half of [`SetIdentity`].
#[allow(deprecated)]
type SetRecipient = age::x25519::Recipient;

/// A new set's key (see [`SetIdentity`]).
#[allow(deprecated)]
fn new_identity() -> SetIdentity {
    age::x25519::Identity::generate()
}

/// The set's key pair, and the index's HMAC key derived from its secret.
pub struct Keys {
    identity: SetIdentity,
    recipient: SetRecipient,
    mac_key: [u8; 32],
}

impl Keys {
    fn from_identity(identity: SetIdentity) -> Self {
        let recipient = identity.to_public();
        let mac_key = hmac_sha256(
            identity.to_string().expose_secret().as_bytes(),
            INDEX_MAC_LABEL,
        );
        Self {
            identity,
            recipient,
            mac_key,
        }
    }
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use hmac::{Hmac, KeyInit, Mac};
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(key).expect("HMAC takes a key of any size");
    mac.update(msg);
    let mut out = [0u8; 32];
    out.copy_from_slice(&mac.finalize().into_bytes());
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn secret(p: &Secret) -> SecretString {
    SecretString::from(p.expose().to_string())
}

/// Encrypts with the passphrase (scrypt at the work factor that takes about
/// a second here; tests use a small one).
fn passphrase_encryptor(p: &Secret) -> age::Encryptor {
    #[allow(unused_mut)]
    let mut recipient = age::scrypt::Recipient::new(secret(p));
    #[cfg(test)]
    recipient.set_work_factor(10);
    age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
        .expect("a single passphrase recipient is always valid")
}

/// Write `bytes` to `path` atomically: a temp name in the same directory,
/// fsync, rename.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), BackupError> {
    let dir = path
        .parent()
        .ok_or_else(|| BackupError::Invalid(format!("{} has no parent", path.display())))?;
    std::fs::create_dir_all(dir).map_err(|e| io("creating", dir, e))?;
    let tmp = temp_beside(path);
    let result = (|| -> Result<(), BackupError> {
        let mut f = std::fs::File::create(&tmp).map_err(|e| io("writing", &tmp, e))?;
        f.write_all(bytes).map_err(|e| io("writing", &tmp, e))?;
        crate::persist::sync_file(&f).map_err(|e| io("syncing", &tmp, e))?;
        std::fs::rename(&tmp, path).map_err(|e| io("placing", path, e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

fn temp_beside(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    path.with_file_name(format!(".{name}.mc-{}.tmp", uuid::Uuid::new_v4().simple()))
}

/// Encrypt `plain` to the set's key.
fn seal(recipient: &SetRecipient, plain: &[u8]) -> Result<Vec<u8>, BackupError> {
    let enc = age::Encryptor::with_recipients(std::iter::once(recipient as &dyn age::Recipient))
        .map_err(|e| BackupError::Io(e.to_string()))?;
    let mut out = Vec::new();
    let mut w = enc
        .wrap_output(&mut out)
        .map_err(|e| BackupError::Io(e.to_string()))?;
    w.write_all(plain)
        .map_err(|e| BackupError::Io(e.to_string()))?;
    w.finish().map_err(|e| BackupError::Io(e.to_string()))?;
    Ok(out)
}

/// Decrypt with the set's key.
fn open_sealed(identity: &SetIdentity, bytes: &[u8]) -> Result<Vec<u8>, BackupError> {
    let dec = age::Decryptor::new_buffered(bytes).map_err(|e| BackupError::Io(e.to_string()))?;
    let mut r = dec
        .decrypt(std::iter::once(identity as &dyn age::Identity))
        .map_err(|e| BackupError::Io(format!("could not decrypt: {e}")))?;
    let mut out = Vec::new();
    r.read_to_end(&mut out)
        .map_err(|e| BackupError::Io(e.to_string()))?;
    Ok(out)
}

/// Open a set's key with the passphrases (the current one first), or make a
/// new set with the current one: only in a folder with no file of a set in
/// it (a set whose key is missing or not downloaded is never replaced; its
/// archives would become unreadable).
pub fn open_or_create(
    set: &Set,
    account_name: &str,
    passphrases: &[Secret],
) -> Result<(Keys, SetInfo), BackupError> {
    let passphrase = passphrases.first().ok_or(BackupError::NoPassphrase)?;
    if set.exists() {
        let keys = open_keys_any(set, passphrases)?;
        let info = match read_info(set) {
            Ok(info) if info.recipient != keys.recipient.to_string() => {
                return Err(BackupError::Tampered(format!(
                    "set.json in {} names another key than the set's own; it was changed \
                     by someone without the passphrase",
                    set.dir.display()
                )))
            }
            Ok(info) => info,
            // Display only: rebuilt from the key when it is gone or broken.
            Err(e) => {
                tracing::warn!(error = %e, "a backup set's set.json is unreadable; rewritten");
                new_info(account_name, &keys)
            }
        };
        return Ok((keys, info));
    }
    if set.key_missing() {
        return Err(BackupError::KeyMissing(set.dir.display().to_string()));
    }
    std::fs::create_dir_all(set.sessions_dir()).map_err(|e| io("creating", &set.dir, e))?;
    std::fs::create_dir_all(set.config_dir()).map_err(|e| io("creating", &set.dir, e))?;
    let keys = Keys::from_identity(new_identity());
    write_atomic(&set.identity_path(), &seal_identity(&keys, passphrase)?)?;
    let info = new_info(account_name, &keys);
    write_info(set, &info)?;
    write_index(set, &keys, &SetIndex::default())?;
    Ok((keys, info))
}

fn new_info(account_name: &str, keys: &Keys) -> SetInfo {
    SetInfo {
        version: SET_VERSION,
        account: account_name.to_string(),
        created_at: now_ms(),
        recipient: keys.recipient.to_string(),
        machines: Vec::new(),
        extra: BTreeMap::new(),
    }
}

/// `identity.age`: the set's secret key, encrypted with the passphrase.
fn seal_identity(keys: &Keys, passphrase: &Secret) -> Result<Vec<u8>, BackupError> {
    let file = format!(
        "# created: {}\n# public key: {}\n{}\n",
        chrono::Utc::now().to_rfc3339(),
        keys.recipient,
        keys.identity.to_string().expose_secret()
    );
    let enc = passphrase_encryptor(passphrase);
    let mut sealed = Vec::new();
    let mut w = enc
        .wrap_output(&mut sealed)
        .map_err(|e| BackupError::Io(e.to_string()))?;
    w.write_all(file.as_bytes())
        .map_err(|e| BackupError::Io(e.to_string()))?;
    w.finish().map_err(|e| BackupError::Io(e.to_string()))?;
    Ok(sealed)
}

/// The set's key, decrypted with the passphrase.
pub fn open_keys(set: &Set, passphrase: &Secret) -> Result<Keys, BackupError> {
    if !set.exists() {
        return Err(if set.key_missing() {
            BackupError::KeyMissing(set.dir.display().to_string())
        } else {
            BackupError::Invalid(format!("there is no backup set in {}", set.dir.display()))
        });
    }
    let sealed = read_stalling(&set.identity_path())?;
    let dec = age::Decryptor::new_buffered(&sealed[..])
        .map_err(|e| BackupError::Invalid(format!("identity.age is not an age file: {e}")))?;
    let mut id = age::scrypt::Identity::new(secret(passphrase));
    // Never more than ~16 s of scrypt for a file someone else could have put
    // in the folder.
    id.set_max_work_factor(22);
    let mut r = dec
        .decrypt(std::iter::once(&id as &dyn age::Identity))
        .map_err(|_| BackupError::WrongPassphrase)?;
    let mut text = String::new();
    r.read_to_string(&mut text)
        .map_err(|_| BackupError::WrongPassphrase)?;
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("AGE-SECRET-KEY-"))
        .ok_or_else(|| BackupError::Invalid("identity.age holds no key".into()))?;
    let identity: SetIdentity = line
        .parse()
        .map_err(|_| BackupError::Invalid("identity.age holds no valid key".into()))?;
    Ok(Keys::from_identity(identity))
}

/// The set's key, with the first of `passphrases` that opens it (the current
/// one, then one a change left pending).
pub fn open_keys_any(set: &Set, passphrases: &[Secret]) -> Result<Keys, BackupError> {
    let mut last = BackupError::NoPassphrase;
    for p in passphrases {
        match open_keys(set, p) {
            Ok(keys) => return Ok(keys),
            Err(BackupError::WrongPassphrase) => last = BackupError::WrongPassphrase,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

/// Encrypt the set's key with `passphrase` (the archives stay as they are).
pub fn write_identity(set: &Set, keys: &Keys, passphrase: &Secret) -> Result<(), BackupError> {
    write_atomic(&set.identity_path(), &seal_identity(keys, passphrase)?)
}

/// Re-encrypt the set's key with a new passphrase (the archives stay).
pub fn rekey(set: &Set, old: &Secret, new: &Secret) -> Result<(), BackupError> {
    let keys = open_keys(set, old)?;
    write_identity(set, &keys, new)
}

pub fn read_info(set: &Set) -> Result<SetInfo, BackupError> {
    let text =
        std::fs::read_to_string(set.info_path()).map_err(|e| io("reading", &set.info_path(), e))?;
    serde_json::from_str(&text).map_err(|e| BackupError::Invalid(format!("set.json: {e}")))
}

fn write_info(set: &Set, info: &SetInfo) -> Result<(), BackupError> {
    let bytes = serde_json::to_vec_pretty(info).map_err(|e| BackupError::Io(e.to_string()))?;
    write_atomic(&set.info_path(), &bytes)
}

/// An iCloud placeholder of `path` (`.<name>.icloud`): the file is in the
/// cloud but not downloaded here.
fn placeholder(path: &Path) -> PathBuf {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    path.with_file_name(format!(".{name}.icloud"))
}

/// The set's index (empty when there is none yet), authenticated: an index
/// without a valid HMAC from the set's key is refused, never used.
pub fn read_index(set: &Set, keys: &Keys) -> Result<SetIndex, BackupError> {
    let path = set.index_path();
    if !path.exists() {
        if placeholder(&path).exists() {
            return Err(io(
                "reading",
                &path,
                "it is in the cloud and not downloaded yet",
            ));
        }
        return Ok(SetIndex::default());
    }
    let sealed = read_stalling(&path)?;
    let tampered = || {
        BackupError::Tampered(format!(
            "the index of the backup set in {} is not authentic: it was not written with this \
             set's key (changed by someone without the passphrase, or made by an older build)",
            set.dir.display()
        ))
    };
    let plain = open_sealed(&keys.identity, &sealed).map_err(|_| tampered())?;
    let nl = plain
        .iter()
        .position(|b| *b == b'\n')
        .ok_or_else(tampered)?;
    let tag = std::str::from_utf8(&plain[..nl])
        .ok()
        .and_then(|l| l.strip_prefix(INDEX_MAGIC))
        .and_then(|l| l.strip_prefix(' '))
        .and_then(unhex)
        .ok_or_else(tampered)?;
    let json = &plain[nl + 1..];
    {
        use hmac::{Hmac, KeyInit, Mac};
        let mut mac =
            Hmac::<sha2::Sha256>::new_from_slice(&keys.mac_key).expect("any key size works");
        mac.update(json);
        // Constant time.
        mac.verify_slice(&tag).map_err(|_| tampered())?;
    }
    let index = serde_json::from_slice(json)
        .map(sanitize_index)
        .map_err(|e| BackupError::Invalid(format!("the index: {e}")))?;
    note_counts(set, &index);
    Ok(index)
}

/// [`read_index`] for a write: an index that is missing while archives are
/// in the set is an error (not downloaded yet, or lost), never an empty one
/// that would drop every other machine's sessions.
fn read_index_for_merge(set: &Set, keys: &Keys) -> Result<SetIndex, BackupError> {
    if !set.index_path().exists()
        && (has_files(&set.sessions_dir()) || has_files(&set.config_dir()))
    {
        return Err(BackupError::Invalid(format!(
            "the backup set in {} has archives but no index here; if the folder is in the \
             cloud, wait until it has downloaded",
            set.dir.display()
        )));
    }
    read_index(set, keys)
}

/// `index.json.age`: `MC-INDEX-2 <hmac>\n<json>`, encrypted to the set's key.
fn write_index(set: &Set, keys: &Keys, index: &SetIndex) -> Result<(), BackupError> {
    let json = serde_json::to_vec(index).map_err(|e| BackupError::Io(e.to_string()))?;
    let mut plain = format!(
        "{INDEX_MAGIC} {}\n",
        hex(&hmac_sha256(&keys.mac_key, &json))
    )
    .into_bytes();
    plain.extend_from_slice(&json);
    write_atomic(&set.index_path(), &seal(&keys.recipient, &plain)?)?;
    note_counts(set, index);
    Ok(())
}

/// How long a file no index names stays in the set: a push on another
/// machine may have read an index that still names it.
const GRACE_MS: i64 = 24 * 3600 * 1000;

/// Whether a file of the set is there, downloaded or not.
fn present(path: &Path) -> bool {
    path.exists() || placeholder(path).exists()
}

/// How long a force push keeps an archive it replaced: as long as a move's
/// undo keeps one (seven days), so another machine's copy it overwrote can be
/// fetched back from the folder.
pub const FORCE_KEEP_MS: i64 = 7 * 24 * 3600 * 1000;

/// What one push or pull changes in a set's index.
#[derive(Debug, Default)]
struct Changes {
    /// The sessions this push archived: each new entry and the archive of
    /// the entry it replaces (`None`: the set had none). It lands only when
    /// the set still holds that one.
    sessions: BTreeMap<String, (IndexEntry, Option<String>)>,
    /// A force push: its entries replace whatever entry the set has when
    /// the index is written (another machine's newer copy too), and each
    /// archive they replace is kept until then, for [`FORCE_KEEP_MS`].
    force_until: Option<i64>,
    /// A new configuration bundle.
    config: Option<ConfigEntry>,
    /// What this machine has now of the sessions it pushed, pulled or
    /// compared: merged into its `seen`, whose other entries stay as they
    /// were (§13.3 rule 5).
    seen: BTreeMap<String, Seen>,
    /// Marks to set (a move into the set, §13.3 rule 4): id → the archive the
    /// mark is for; it lands only on the entry that names that archive.
    archive: BTreeMap<String, (String, Archived)>,
    /// Marks to clear (that move's undo): only this very mark.
    unarchive: BTreeMap<String, Archived>,
    /// Entries to take out of the set (a move out of it): id → the archive
    /// they name; one that names another since stays. Their archives are kept
    /// until `keep_until` (that move's undo), else a day.
    remove: BTreeMap<String, String>,
    keep_until: Option<i64>,
    /// Entries to put back (that move's undo): only where the set has no
    /// entry for the id now and the archive is still there.
    put_back: Vec<IndexEntry>,
    /// Folder pairs added, and removed ones (tombstones), merged by id
    /// ([`pairs::merge`]).
    pairs: Vec<pairs::FolderPair>,
    /// This machine's line (its name and OS), when it writes as itself.
    machine_info: Option<pairs::MachineInfo>,
}

/// The index as written, the sessions whose push lost to another machine's,
/// and which of the marks, removals and entries put back took effect.
struct Merged {
    index: SetIndex,
    lost: Vec<String>,
    marked: Vec<String>,
    unmarked: Vec<String>,
    removed: Vec<String>,
    put_back: Vec<String>,
}

/// Write the index merged with what is in the set now: another machine may
/// have pushed since this one read it. A session's new entry replaces only
/// the entry it was made from (compare and swap on the archive name):
/// otherwise the other machine's push stands and this one's archive is
/// removed again. Marks and removals compare and swap the same way. Bundles
/// are joined, each machine keeping its last [`CONFIG_KEEP`]; each machine's
/// `seen` is its own, and a run changes only the entries it names; what the
/// index stops naming is listed as superseded, never deleted here.
fn write_index_merged(
    set: &Set,
    keys: &Keys,
    changes: &Changes,
    machine: &str,
    now: i64,
) -> Result<Merged, BackupError> {
    let theirs = read_index_for_merge(set, keys)?;
    let mut merged = theirs;
    let mut lost = Vec::new();
    let mut superseded = std::mem::take(&mut merged.superseded);
    for (id, (entry, base)) in &changes.sessions {
        let current = merged.sessions.get(id).map(|t| t.archive.clone());
        if current == *base || changes.force_until.is_some() {
            if let Some(old) = current.as_ref().filter(|old| **old != entry.archive) {
                superseded.push(match changes.force_until {
                    // Recoverable as long as a move's undo keeps one; `at` a
                    // day before, so a build that knows only `at` keeps it as
                    // long.
                    Some(until) => Superseded {
                        path: format!("sessions/{old}"),
                        at: until - GRACE_MS,
                        until: Some(until),
                    },
                    None => Superseded {
                        path: format!("sessions/{old}"),
                        at: now,
                        until: None,
                    },
                });
            }
            merged.sessions.insert(id.clone(), entry.clone());
        } else {
            // Ours alone and named by nothing.
            if let Some(path) = set.session_archive(entry) {
                let _ = std::fs::remove_file(path);
            }
            lost.push(id.clone());
        }
    }
    let mut marked = Vec::new();
    for (id, (archive, mark)) in &changes.archive {
        if let Some(e) = merged
            .sessions
            .get_mut(id)
            .filter(|e| e.archive == *archive)
        {
            e.archived = Some(mark.clone());
            marked.push(id.clone());
        }
    }
    let mut unmarked = Vec::new();
    for (id, mark) in &changes.unarchive {
        if let Some(e) = merged
            .sessions
            .get_mut(id)
            .filter(|e| e.archived.as_ref() == Some(mark))
        {
            e.archived = None;
            unmarked.push(id.clone());
        }
    }
    let mut removed = Vec::new();
    let until = changes.keep_until.unwrap_or(now + GRACE_MS);
    for (id, archive) in &changes.remove {
        if merged
            .sessions
            .get(id)
            .is_some_and(|e| e.archive == *archive)
        {
            merged.sessions.remove(id);
            superseded.push(Superseded {
                path: format!("sessions/{archive}"),
                at: until - GRACE_MS,
                until: Some(until),
            });
            removed.push(id.clone());
        }
    }
    let mut put_back = Vec::new();
    for e in &changes.put_back {
        let there = set.session_archive(e).is_some_and(|p| present(&p));
        if there && !merged.sessions.contains_key(&e.id) {
            merged.sessions.insert(e.id.clone(), e.clone());
            put_back.push(e.id.clone());
        }
    }
    pairs::merge(&mut merged.folder_pairs, &changes.pairs);
    if let Some(info) = changes
        .machine_info
        .as_ref()
        .filter(|_| is_machine_id(machine))
    {
        merged.machines.insert(machine.to_string(), info.clone());
    }
    if let Some(c) = &changes.config {
        if !merged.config.iter().any(|t| t.name == c.name) {
            merged.config.push(c.clone());
        }
    }
    merged.config.sort_by(|a, b| a.name.cmp(&b.name));
    let mut kept: BTreeMap<String, usize> = BTreeMap::new();
    let mut config = Vec::new();
    for c in merged.config.drain(..).rev() {
        let n = kept.entry(c.machine.clone()).or_default();
        *n += 1;
        if *n <= CONFIG_KEEP {
            config.push(c);
        } else {
            superseded.push(Superseded {
                path: format!("config/{}", c.name),
                at: now,
                until: None,
            });
        }
    }
    config.reverse();
    merged.config = config;
    // This machine's `seen`: the sessions this run names, except one whose
    // push lost (it keeps what this machine had before).
    let updates: Vec<(&String, &Seen)> = changes
        .seen
        .iter()
        .filter(|(id, _)| !lost.contains(id))
        .collect();
    if !updates.is_empty() {
        let mine = merged.seen.entry(machine.to_string()).or_default();
        for (id, s) in updates {
            mine.insert(id.clone(), s.clone());
        }
    }
    // What the index names again is not superseded; what is long gone is
    // forgotten; a file listed twice keeps the later of its deadlines.
    let named = merged.named();
    superseded.retain(|s| {
        !named.contains(&s.path)
            && set
                .file(&s.path)
                .is_some_and(|p| now < s.deadline() || present(&p))
    });
    superseded.sort_by(|a, b| a.path.cmp(&b.path).then(b.deadline().cmp(&a.deadline())));
    superseded.dedup_by(|b, a| a.path == b.path);
    merged.superseded = superseded;
    write_index(set, keys, &merged)?;
    Ok(Merged {
        index: merged,
        lost,
        marked,
        unmarked,
        removed,
        put_back,
    })
}

/// Remove what no index names: superseded files once their time is up (a
/// day after they were superseded, or the day a move's undo keeps them
/// until), files nothing ever named (a push that crashed, or lost to another
/// machine's) a day after they were written, and stale temp files. Only
/// names a push writes are ever touched.
fn collect_garbage(set: &Set, index: &SetIndex, now: i64) -> usize {
    let named = index.named();
    let superseded: BTreeMap<&str, i64> = index
        .superseded
        .iter()
        .map(|s| (s.path.as_str(), s.deadline()))
        .collect();
    let mut removed = 0;
    for (dir, sub) in [
        (set.sessions_dir(), "sessions"),
        (set.config_dir(), "config"),
    ] {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let rel = format!("{sub}/{name}");
            let temp = name.starts_with('.') && name.contains(".mc-") && name.ends_with(".tmp");
            if named.contains(&rel) || !(temp || set.file(&rel).is_some()) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let deadline = superseded
                .get(rel.as_str())
                .copied()
                .unwrap_or_else(|| mtime_ms(&meta) + GRACE_MS);
            if now >= deadline && std::fs::remove_file(e.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// Read a file of the set, failing when the read makes no progress for
/// [`STALL`] (a cloud placeholder that never downloads).
fn read_stalling(path: &Path) -> Result<Vec<u8>, BackupError> {
    let (tx, rx) = std::sync::mpsc::channel::<Result<Option<Vec<u8>>, String>>();
    let p = path.to_path_buf();
    std::thread::spawn(move || {
        let mut f = match std::fs::File::open(&p) {
            Ok(f) => f,
            Err(e) => {
                let _ = tx.send(Err(e.to_string()));
                return;
            }
        };
        let mut buf = vec![0u8; 1024 * 1024];
        loop {
            match f.read(&mut buf) {
                Ok(0) => {
                    let _ = tx.send(Ok(None));
                    return;
                }
                Ok(n) => {
                    if tx.send(Ok(Some(buf[..n].to_vec()))).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e.to_string()));
                    return;
                }
            }
        }
    });
    let mut out = Vec::new();
    loop {
        match rx.recv_timeout(STALL) {
            Ok(Ok(Some(chunk))) => out.extend_from_slice(&chunk),
            Ok(Ok(None)) => return Ok(out),
            Ok(Err(e)) => return Err(io("reading", path, e)),
            Err(_) => {
                return Err(io(
                    "reading",
                    path,
                    "no progress for a minute (is the cloud folder downloading it?)",
                ))
            }
        }
    }
}

// ─────────────────────────────── pushing ────────────────────────────────

/// What one push did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PushReport {
    pub archived: Vec<String>,
    pub unchanged: usize,
    pub skipped_live: Vec<String>,
    pub failed: Vec<(String, String)>,
    /// Changed here and, since this machine last had them, in the set by
    /// another machine: not pushed (a pull brings the other copy beside).
    pub conflicts: Vec<String>,
    /// Unchanged here, newer in the set (another machine pushed them): a
    /// pull brings them. Counted in `unchanged` too.
    pub newer_in_set: Vec<String>,
    /// The configuration bundle written, when it changed.
    pub config: Option<String>,
    pub bytes: u64,
    /// What was left out without failing the push (an unreadable
    /// configuration file, a bundle that could not be written…).
    pub warnings: Vec<String>,
    /// Files no index names any more, removed.
    pub removed: usize,
    /// A force push: this machine's copy replaced the set's wherever they
    /// differ.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    /// What a force push replaced although the set's copy was another
    /// machine's (pushed since this one last had it) or newer than this
    /// one's; listed in `archived` too. The archives it replaced stay in the
    /// set for seven days ([`FORCE_KEEP_MS`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    /// The set's folder pairs and machines after this push (this machine's
    /// cache of them, `pairs::note`).
    #[serde(skip)]
    pub pairs: Option<pairs::SetPairs>,
}

/// Why a busy session is not backed up now.
pub const BUSY_REFUSAL: &str =
    "Claude is working in it right now: back it up again once it is idle";
/// Why a session whose process runs is not moved (nor replaced).
pub const OPEN_REFUSAL: &str =
    "it is open: stop it (or close it where it runs) to move it, then try again";

/// What a push needs.
pub struct PushInputs<'a> {
    pub home: &'a ClaudeHome,
    pub set: &'a Set,
    pub account_name: &'a str,
    /// The current passphrase, then one a change left pending.
    pub passphrases: &'a [Secret],
    pub machine: &'a ThisMachine,
    /// A session not to read now: one busy writing its files (a turn or
    /// background work runs). An idle session is backed up even while its
    /// process runs; its files are checked again after they were read.
    pub is_live: &'a dyn Fn(&str) -> bool,
    /// What the session list calls a session, for the index.
    pub title_of: &'a dyn Fn(&str) -> Option<String>,
    pub progress: &'a Progress,
}

/// The longest title an index keeps.
pub const TITLE_MAX: usize = 120;

/// `text` cut to at most `max` characters (an ellipsis marks the cut).
pub fn clip_title(text: &str, max: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= max {
        return text;
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Every session id with a transcript in a config directory.
pub fn session_ids(home: &ClaudeHome) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(home.projects_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|d| d.path().is_dir())
        .flat_map(|d| std::fs::read_dir(d.path()).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".jsonl")?.to_string();
            super::ids::is_session_id(&id).then_some(id)
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// A session's files and the two numbers that decide whether it changed.
struct SessionNow {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    cwd: Option<String>,
    transcript_bytes: u64,
    newest_mtime: i64,
    /// Every file's bytes: what archiving it goes through.
    bytes: u64,
}

fn session_now(home: &ClaudeHome, id: &str) -> Result<SessionNow, BackupError> {
    let plan = transfer::plan_session(home, home, id)?;
    let mut transcript_bytes = 0u64;
    let mut newest = 0i64;
    let mut bytes = 0u64;
    for f in &plan.files {
        let meta = std::fs::metadata(&f.from).map_err(|e| io("reading", &f.from, e))?;
        newest = newest.max(mtime_ms(&meta));
        bytes += meta.len();
        if f.from.extension().is_some_and(|e| e == "jsonl")
            && f.from.file_stem().and_then(|s| s.to_str()) == Some(id)
            && f.from
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|p| p == home.projects_dir())
        {
            transcript_bytes += meta.len();
        }
    }
    Ok(SessionNow {
        files: plan.files.iter().map(|f| f.from.clone()).collect(),
        dirs: plan.dirs.iter().map(|(d, _)| d.clone()).collect(),
        cwd: plan.cwd,
        transcript_bytes,
        newest_mtime: newest,
        bytes,
    })
}

/// The project folder a session lives in as this machine sees it — the
/// session list's rule ([`paths::view_cwd`]): of the cwds its transcript
/// records first and last, the one its `projects/<name>` stands for, this
/// machine's folder pairs (`local`) included. A session continued here after
/// it came from another machine records this machine's folder last.
fn session_folder(
    home: &ClaudeHome,
    id: &str,
    first: Option<&str>,
    local: &[paths::LocalPair],
) -> Option<String> {
    let main = transfer::transcripts_of(home, id).into_iter().next()?;
    let enc = main.parent()?.file_name()?.to_str()?.to_string();
    // The usual case, without reading the end of the transcript.
    if let Some(c) = first.filter(|c| {
        paths::names_project_dir(c, &enc)
            && paths::PathForm::of_path(c) == Some(paths::PathForm::here())
    }) {
        return Some(c.to_string());
    }
    let last = last_recorded_cwd(&main);
    paths::view_cwd(first, last.as_deref(), Some(&enc), local)
}

/// How much of a transcript's end is read for its last cwd.
const TAIL_BYTES: u64 = 1024 * 1024;

/// The cwd the last records of a transcript name (its last megabyte; a
/// record longer than that is passed over), never reading it whole.
fn last_recorded_cwd(transcript: &Path) -> Option<String> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(transcript).ok()?;
    let len = f.metadata().ok()?.len();
    let from = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut tail = Vec::new();
    f.take(TAIL_BYTES).read_to_end(&mut tail).ok()?;
    // A cut first line is not a record.
    let start = if from > 0 {
        tail.iter().position(|b| *b == b'\n')? + 1
    } else {
        0
    };
    tail[start..]
        .split(|b| *b == b'\n')
        .rev()
        .filter(|l| !l.is_empty())
        .find_map(|l| {
            let v: Value = serde_json::from_slice(l).ok()?;
            v.get("cwd")?
                .as_str()
                .filter(|c| !c.is_empty())
                .map(str::to_string)
        })
}

impl SessionNow {
    /// This copy as a machine records it, against the set's `archive`.
    fn seen(&self, archive: &str) -> Seen {
        Seen {
            bytes: self.transcript_bytes,
            secs: secs(self.newest_mtime),
            archive: archive.to_string(),
        }
    }

    /// Unchanged since `s` was recorded.
    fn is(&self, s: &Seen) -> bool {
        self.transcript_bytes == s.bytes && secs(self.newest_mtime) == s.secs
    }

    /// The same files, as large and as old, as `before`: nothing wrote
    /// between the two looks.
    fn unchanged_since(&self, before: &SessionNow) -> bool {
        let mine: std::collections::BTreeSet<&PathBuf> = self.files.iter().collect();
        let theirs: std::collections::BTreeSet<&PathBuf> = before.files.iter().collect();
        mine == theirs
            && self.bytes == before.bytes
            && self.transcript_bytes == before.transcript_bytes
            && self.newest_mtime == before.newest_mtime
    }

    /// The same as the set's copy (at an archive's whole seconds).
    fn same_as(&self, e: &IndexEntry) -> bool {
        self.transcript_bytes == e.transcript_bytes
            && secs(self.newest_mtime) == secs(e.newest_mtime)
    }
}

/// The set's copy of a session's transcript (`projects/<folder>/<id>.jsonl`
/// in its archive), checked against the index first.
fn set_transcript(set: &Set, keys: &Keys, e: &IndexEntry) -> Result<Option<Vec<u8>>, BackupError> {
    let bytes = read_archive(set, e)?;
    if super::secrets::sha256_hex(&bytes) != e.archive_sha256 {
        return Err(BackupError::Invalid(format!(
            "the archive of {} is not the one the index names (truncated or changed)",
            e.id
        )));
    }
    let r = age::Decryptor::new_buffered(&bytes[..])
        .and_then(|d| d.decrypt(std::iter::once(&keys.identity as &dyn age::Identity)))
        .map_err(|e| BackupError::Io(format!("could not decrypt: {e}")))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(r)));
    let name = format!("{}.jsonl", e.id);
    for entry in tar.entries().map_err(|e| BackupError::Io(e.to_string()))? {
        let mut entry = entry.map_err(|e| BackupError::Io(e.to_string()))?;
        let path = entry
            .path()
            .map_err(|e| BackupError::Io(e.to_string()))?
            .into_owned();
        let parts: Vec<_> = path.components().collect();
        let main = parts.len() == 3
            && parts[0].as_os_str() == "projects"
            && parts[2].as_os_str() == name.as_str();
        if main && entry.header().entry_type().is_file() {
            let mut out = Vec::new();
            entry
                .read_to_end(&mut out)
                .map_err(|e| BackupError::Io(e.to_string()))?;
            return Ok(Some(out));
        }
    }
    Ok(None)
}

/// Whether the file at `path` starts with `prefix` (read a megabyte at a
/// time, never whole).
fn file_starts_with(path: &Path, prefix: &[u8]) -> Result<bool, BackupError> {
    let mut f = std::fs::File::open(path).map_err(|e| io("reading", path, e))?;
    let len = f.metadata().map_err(|e| io("reading", path, e))?.len();
    if (prefix.len() as u64) > len {
        return Ok(false);
    }
    let mut buf = vec![0u8; 1024 * 1024];
    let mut at = 0;
    while at < prefix.len() {
        let want = (prefix.len() - at).min(buf.len());
        f.read_exact(&mut buf[..want])
            .map_err(|e| io("reading", path, e))?;
        if buf[..want] != prefix[at..at + want] {
            return Ok(false);
        }
        at += want;
    }
    Ok(true)
}

/// What a push does with one session.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// Nothing changed here since this machine pushed or pulled it.
    Unchanged,
    /// The same as the set's: only what this machine has is noted.
    Note(Seen),
    /// Archived; it replaces the entry with this archive (`None`: none).
    Archive(Option<String>),
    /// Archived by a force push only: the set's copy is another machine's
    /// (newer, or changed there too) or newer than this one, and this
    /// machine's copy replaces it all the same.
    Force(String),
    /// Changed only in the set (another machine pushed since): a pull
    /// brings it.
    Behind,
    /// Changed here and in the set: not pushed.
    Conflict,
}

/// The push rule (§5.11 from the other side): this machine replaces the
/// set's copy only when the set still holds what this machine last had (it
/// changed here, nowhere else), or when the set's transcript is where the
/// local one came from (a byte prefix of it), which a content check shows.
/// Never an entry another machine changed since — unless `force`: then this
/// machine's copy replaces any other ([`Step::Force`]), and only a copy the
/// set has as it is here is left as it is.
fn push_step(
    set: &Set,
    keys: &Keys,
    home: &ClaudeHome,
    now: &SessionNow,
    entry: Option<&IndexEntry>,
    seen: Option<&Seen>,
    force: bool,
) -> Step {
    let Some(e) = entry else {
        return Step::Archive(None);
    };
    match seen {
        Some(s) if s.archive == e.archive => {
            let there = set.session_archive(e).is_some_and(|p| present(&p));
            if now.is(s) && there {
                Step::Unchanged
            } else if now.same_as(e) && there {
                // The set's copy, which this machine has now although it
                // last noted another (a force pull leaves `seen` as it was).
                Step::Note(now.seen(&e.archive))
            } else if now.transcript_bytes < s.bytes {
                // Older here than what this machine had (a pull undone):
                // the set's copy stands, a pull brings it back.
                if force {
                    Step::Force(e.archive.clone())
                } else {
                    Step::Behind
                }
            } else {
                // Changed here (or its archive is gone: written again).
                Step::Archive(Some(e.archive.clone()))
            }
        }
        _ if now.same_as(e) => Step::Note(now.seen(&e.archive)),
        // Another machine pushed it since this one last had it (or this one
        // never did): replaced without looking.
        _ if force => Step::Force(e.archive.clone()),
        Some(s) if now.is(s) => Step::Behind,
        _ => {
            let ours = transfer::transcripts_of(home, &e.id);
            let extends = ours.first().is_some_and(|local| {
                matches!(
                    set_transcript(set, keys, e).and_then(|t| match t {
                        Some(theirs) => file_starts_with(local, &theirs),
                        None => Ok(false),
                    }),
                    Ok(true)
                )
            });
            if extends {
                Step::Archive(Some(e.archive.clone()))
            } else {
                Step::Conflict
            }
        }
    }
}

/// Counts bytes and hashes them on the way to the file.
struct HashingWriter<W: Write> {
    inner: W,
    hasher: sha2::Sha256,
    bytes: u64,
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use sha2::Digest;
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Counts what goes through it into a job's progress: the bytes tar writes
/// are the files' bytes (and their headers), so a large conversation's
/// progress moves while it is packed, not only once it is.
struct CountingWriter<'a, W: Write> {
    inner: W,
    counted: Option<&'a std::sync::atomic::AtomicU64>,
}

impl<W: Write> Write for CountingWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        if let Some(c) = self.counted {
            c.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Write one archive: tar (paths relative to `base`) → gzip → age to the
/// set's key → a temp file in the set → fsync → rename. Returns its SHA-256
/// and size. `counted`: the job's progress, bumped as the bytes are packed.
#[allow(clippy::too_many_arguments)]
fn write_archive(
    dir: &Path,
    name_for: &dyn Fn(&str) -> String,
    recipient: &SetRecipient,
    base: &Path,
    files: &[(PathBuf, PathBuf)],
    dirs: &[PathBuf],
    extra: &[(&str, Vec<u8>)],
    counted: Option<&std::sync::atomic::AtomicU64>,
) -> Result<(String, String, u64), BackupError> {
    use sha2::Digest;
    std::fs::create_dir_all(dir).map_err(|e| io("creating", dir, e))?;
    let tmp = dir.join(format!(".archive.mc-{}.tmp", uuid::Uuid::new_v4().simple()));
    let dest = &tmp;
    let result = (|| -> Result<(String, String, u64), BackupError> {
        let file = std::fs::File::create(&tmp).map_err(|e| io("writing", &tmp, e))?;
        let hashing = HashingWriter {
            inner: BufWriter::new(file),
            hasher: sha2::Sha256::new(),
            bytes: 0,
        };
        let enc =
            age::Encryptor::with_recipients(std::iter::once(recipient as &dyn age::Recipient))
                .map_err(|e| BackupError::Io(e.to_string()))?;
        let sealed = enc
            .wrap_output(hashing)
            .map_err(|e| io("encrypting", dest, e))?;
        let sealed = pack_into(sealed, dest, base, files, dirs, extra, counted)?;
        let hashing = sealed.finish().map_err(|e| io("encrypting", dest, e))?;
        let sha: String = hashing
            .hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let bytes = hashing.bytes;
        let file = hashing
            .inner
            .into_inner()
            .map_err(|e| io("writing", &tmp, e.error()))?;
        crate::persist::sync_file(&file).map_err(|e| io("syncing", &tmp, e))?;
        // Named after what it holds: never over another archive.
        let name = name_for(&sha);
        let place = dir.join(&name);
        std::fs::rename(&tmp, &place).map_err(|e| io("placing", &place, e))?;
        Ok((name, sha, bytes))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// tar (paths relative to `base`) → gzip into `out`, handed back once the
/// gzip stream is finished: an archive's plain part, which [`write_archive`]
/// seals for a set and a move to another computer sends as it is
/// (`session_pack`). `dest` names the archive in errors; `counted` is a job's
/// progress, bumped as the bytes are packed.
#[allow(clippy::too_many_arguments)]
fn pack_into<W: Write>(
    out: W,
    dest: &Path,
    base: &Path,
    files: &[(PathBuf, PathBuf)],
    dirs: &[PathBuf],
    extra: &[(&str, Vec<u8>)],
    counted: Option<&std::sync::atomic::AtomicU64>,
) -> Result<W, BackupError> {
    let gz = flate2::write::GzEncoder::new(out, flate2::Compression::default());
    let mut tar = tar::Builder::new(CountingWriter { inner: gz, counted });
    tar.follow_symlinks(false);
    for d in dirs {
        let rel = d.strip_prefix(base).unwrap_or(d);
        tar.append_dir(rel, d).map_err(|e| io("archiving", d, e))?;
    }
    for (path, name) in files {
        tar.append_path_with_name(path, name)
            .map_err(|e| io("archiving", path, e))?;
    }
    for (name, data) in extra {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o600);
        header.set_mtime((now_ms() / 1000) as u64);
        header.set_cksum();
        tar.append_data(&mut header, name, &data[..])
            .map_err(|e| io("archiving", Path::new(name), e))?;
    }
    let gz = tar
        .into_inner()
        .map_err(|e| io("archiving", dest, e))?
        .inner;
    gz.finish().map_err(|e| io("compressing", dest, e))
}

/// The configuration files of a config directory: everything that is not a
/// session's, not excluded (D6) and not a symlink.
fn config_files(home: &ClaudeHome) -> Vec<(PathBuf, PathBuf)> {
    fn visit(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, PathBuf)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            let Ok(rel) = path.strip_prefix(base) else {
                continue;
            };
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                let top = rel_s.split('/').next().unwrap_or_default();
                if SESSION_DIRS.contains(&top) || EXCLUDED_DIRS.contains(&rel_s.as_str()) {
                    continue;
                }
                visit(base, &path, out);
            } else if ft.is_file() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !excluded_file(&name) {
                    out.push((path.clone(), rel.to_path_buf()));
                }
            }
        }
    }
    let mut out = Vec::new();
    visit(home.base(), home.base(), &mut out);
    // The Default's global file lives beside the directory.
    let global = home.claude_json();
    if !global.starts_with(home.base()) && global.is_file() {
        out.push((global, PathBuf::from(".claude.json")));
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out
}

fn config_fingerprint(files: &[(PathBuf, PathBuf)]) -> String {
    let mut text = String::new();
    for (path, rel) in files {
        let (size, mtime) = std::fs::metadata(path)
            .map(|m| (m.len(), mtime_ms(&m)))
            .unwrap_or((0, 0));
        text.push_str(&format!("{}\t{size}\t{mtime}\n", rel.display()));
    }
    super::secrets::sha256_hex(text.as_bytes())
}

/// What a push did with one session.
enum Pushed {
    /// Running here: it waits until it is idle.
    Live,
    Failed(BackupError),
    /// The set has it as it is here; `Some`: what this machine now records.
    Same(Option<Seen>),
    /// Changed only in the set (another machine pushed since): a pull
    /// brings it.
    Behind,
    /// Changed here and in the set: not pushed.
    Conflict,
    /// Archived now: its new entry, the archive it replaces, what this
    /// machine records of it, and whether only a force push takes it (over
    /// another machine's copy, or a newer one: [`Step::Force`]).
    Archived(Box<IndexEntry>, Option<String>, Seen, bool),
}

/// Push one session (the rule of [`push_step`]); `seen`: what this machine
/// had of it. `fresh`: a copy the set has as it is here is archived anew all
/// the same (a move into the set verifies exactly what this machine wrote).
/// Set a push's total before it starts: the bytes of every session it will
/// archive (as [`push_session`] decides it, `fresh` alike), so its progress
/// reads "X of Y" while one is packed.
#[allow(clippy::too_many_arguments)]
fn note_total(
    inp: &PushInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    seen: &BTreeMap<String, Seen>,
    ids: &[String],
    fresh: bool,
    force: bool,
) {
    let total: u64 = ids
        .iter()
        // Liveness is the push's to decide, once, right before each session:
        // a running one counts here and is skipped there (an estimate).
        .filter(|id| super::ids::is_session_id(id))
        .filter_map(|id| {
            let now = session_now(inp.home, id).ok()?;
            let step = push_step(
                inp.set,
                keys,
                inp.home,
                &now,
                index.sessions.get(id),
                seen.get(id),
                force,
            );
            let archives = match step {
                Step::Archive(_) | Step::Force(_) => true,
                Step::Unchanged | Step::Note(_) => fresh,
                Step::Behind | Step::Conflict => false,
            };
            archives.then_some(now.bytes)
        })
        .sum();
    inp.progress.bytes_total.store(total, Ordering::Relaxed);
}

fn push_session(
    inp: &PushInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    seen: Option<&Seen>,
    id: &str,
    fresh: bool,
    force: bool,
) -> Pushed {
    if (inp.is_live)(id) {
        return Pushed::Live;
    }
    let now = match session_now(inp.home, id) {
        Ok(n) => n,
        Err(e) => return Pushed::Failed(e),
    };
    let entry = index.sessions.get(id);
    let (base, forced) = match push_step(inp.set, keys, inp.home, &now, entry, seen, force) {
        Step::Unchanged | Step::Note(_) if fresh => (entry.map(|e| e.archive.clone()), false),
        Step::Unchanged => return Pushed::Same(None),
        Step::Note(s) => return Pushed::Same(Some(s)),
        Step::Behind => return Pushed::Behind,
        Step::Conflict => return Pushed::Conflict,
        Step::Archive(base) => (base, false),
        Step::Force(base) => (Some(base), true),
    };
    match archive_session(inp, keys, index, id, &now) {
        Ok(entry) => {
            // Its bytes were counted as they were packed.
            inp.progress.files_done.fetch_add(1, Ordering::Relaxed);
            let s = now.seen(&entry.archive);
            Pushed::Archived(Box::new(entry), base, s, forced)
        }
        Err(e) => Pushed::Failed(e),
    }
}

/// Back up one account's directory into its set. Blocking.
///
/// Crash-safe: every archive is a new file, the index naming it is written
/// only after it, and a file the index stops naming is removed a day later,
/// so the set always opens as of its last index. Nothing after the archives
/// (the configuration bundle, `set.json`) can cost the index.
pub fn push(inp: &PushInputs<'_>) -> Result<PushReport, BackupError> {
    push_with(inp, false)
}

/// [`push`], or with `force` a force push ("like `git push --force`"):
/// this machine's copy of every session it has replaces the set's wherever
/// they differ — also a copy another machine pushed since this one last had
/// it, newer or changed there too. A session only the set has stays, a
/// running one is skipped, and every archive it replaces is kept in the set
/// for seven days. This machine's `seen` names what it pushed, as after any
/// push; the other machine's next pull finds its copy changed in the set
/// (an update, or a conflict copy beside its own: §5.11 as usual).
pub fn push_with(inp: &PushInputs<'_>, force: bool) -> Result<PushReport, BackupError> {
    let (keys, mut info) = open_or_create(inp.set, inp.account_name, inp.passphrases)?;
    let index = read_index(inp.set, &keys)?;
    let mut report = PushReport {
        force,
        ..PushReport::default()
    };
    let seen = index.seen.get(&inp.machine.id).cloned().unwrap_or_default();
    let mut changes = Changes {
        force_until: force.then(|| now_ms() + FORCE_KEEP_MS),
        machine_info: Some(pairs::MachineInfo::here(&inp.machine.name, now_ms())),
        ..Changes::default()
    };
    let ids = session_ids(inp.home);
    note_total(inp, &keys, &index, &seen, &ids, false, force);
    for id in ids {
        match push_session(inp, &keys, &index, seen.get(&id), &id, false, force) {
            // Claude started working in it while it was read: as busy.
            Pushed::Live | Pushed::Failed(BackupError::Changed(_)) => report.skipped_live.push(id),
            Pushed::Failed(e) => report.failed.push((id, e.to_string())),
            Pushed::Same(note) => {
                if let Some(s) = note {
                    changes.seen.insert(id, s);
                }
                report.unchanged += 1;
            }
            Pushed::Behind => {
                report.unchanged += 1;
                report.newer_in_set.push(id);
            }
            Pushed::Conflict => report.conflicts.push(id),
            Pushed::Archived(entry, base, s, forced) => {
                report.bytes += entry.archive_bytes;
                changes.seen.insert(id.clone(), s);
                changes.sessions.insert(id.clone(), (*entry, base));
                if forced {
                    report.replaced.push(id.clone());
                }
                report.archived.push(id);
            }
        }
    }
    match push_config(inp, &keys, &index) {
        Ok((entry, unreadable)) => {
            for rel in unreadable {
                report.warnings.push(format!(
                    "{rel} could not be read and is not in the configuration bundle"
                ));
            }
            if let Some(c) = entry {
                report.config = Some(c.name.clone());
                changes.config = Some(c);
            }
        }
        Err(e) => report
            .warnings
            .push(format!("The configuration bundle was not written: {e}")),
    }
    let at = now_ms();
    let merged = write_index_merged(inp.set, &keys, &changes, &inp.machine.id, at)?;
    for id in merged.lost {
        report.archived.retain(|a| *a != id);
        report.replaced.retain(|a| *a != id);
        report.conflicts.push(id);
    }
    report.pairs = Some(pairs::SetPairs::of(&merged.index, at));
    report.removed = collect_garbage(inp.set, &merged.index, at);
    note_push(&mut info, inp.machine);
    if let Err(e) = write_info(inp.set, &info) {
        report
            .warnings
            .push(format!("set.json was not updated: {e}"));
    }
    Ok(report)
}

/// A file's size and time, as a move checks it has not changed.
pub type FileStamp = (u64, Option<SystemTime>);

fn stamp_of(path: &Path) -> Option<FileStamp> {
    std::fs::symlink_metadata(path)
        .ok()
        .map(|m| (m.len(), m.modified().ok()))
}

/// What a push of some conversations did (docs/ACCOUNTS.md §13.2: a copy
/// into a set, or the first half of a move into one).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SomeReport {
    /// In the set now as they are here (archived now, or the same already).
    pub copied: Vec<String>,
    /// Marked archived in the set (a move): each only once its copy there
    /// verified against the files here.
    pub archived: Vec<String>,
    pub skipped: Vec<Skip>,
    pub bytes: u64,
    pub warnings: Vec<String>,
    /// What the files of each archived session were when its copy verified:
    /// a move removes them only while they still are.
    #[serde(skip)]
    pub verified: BTreeMap<String, Vec<(PathBuf, FileStamp)>>,
    /// The mark each archived session got.
    #[serde(skip)]
    pub marks: BTreeMap<String, Archived>,
}

fn skip_of(id: &str, code: &str, reason: impl Into<String>) -> Skip {
    Skip {
        id: id.to_string(),
        code: code.to_string(),
        reason: reason.into(),
    }
}

/// Back up some conversations of a directory into a set (§13.3 rule 5: only
/// their `seen` entries change, the machine's others stay as they were; no
/// configuration bundle). With `archive`, each one whose copy in the set
/// verified against the files here is marked archived, in the same index
/// write. Blocking.
pub fn push_some(
    inp: &PushInputs<'_>,
    ids: &[String],
    archive: bool,
) -> Result<SomeReport, BackupError> {
    let (keys, mut info) = open_or_create(inp.set, inp.account_name, inp.passphrases)?;
    let index = read_index(inp.set, &keys)?;
    let seen = index.seen.get(&inp.machine.id).cloned().unwrap_or_default();
    let mut report = SomeReport::default();
    let mut changes = Changes {
        machine_info: Some(pairs::MachineInfo::here(&inp.machine.name, now_ms())),
        ..Changes::default()
    };
    note_total(inp, &keys, &index, &seen, ids, archive, false);
    // What the set will name of each one: checked before it is marked.
    let mut candidates: Vec<IndexEntry> = Vec::new();
    let mut done: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for id in ids {
        if !done.insert(id.as_str()) {
            continue;
        }
        if !super::ids::is_session_id(id) {
            report
                .skipped
                .push(skip_of(id, "invalid_id", "not a session id"));
            continue;
        }
        if transfer::transcripts_of(inp.home, id).is_empty() {
            report.skipped.push(skip_of(
                id,
                "not_found",
                "this account has no such conversation",
            ));
            continue;
        }
        match push_session(inp, &keys, &index, seen.get(id), id, archive, false) {
            Pushed::Live => report
                .skipped
                .push(skip_of(id, "session_live", BUSY_REFUSAL)),
            Pushed::Failed(e) => report.skipped.push(skip_of(id, e.code(), e.to_string())),
            Pushed::Same(note) => {
                if let Some(s) = note {
                    changes.seen.insert(id.clone(), s);
                }
                if let Some(e) = index.sessions.get(id) {
                    candidates.push(e.clone());
                }
                report.copied.push(id.clone());
            }
            Pushed::Behind => report.skipped.push(skip_of(
                id,
                "newer_in_set",
                "the set has a newer copy, from another machine: bring that one here first",
            )),
            Pushed::Conflict => report.skipped.push(skip_of(
                id,
                "conflict",
                "it changed here and, from another machine, in the set too",
            )),
            // Never forced: Move data pushes by the usual rule.
            Pushed::Archived(entry, base, s, _) => {
                report.bytes += entry.archive_bytes;
                changes.seen.insert(id.clone(), s);
                candidates.push((*entry).clone());
                changes.sessions.insert(id.clone(), (*entry, base));
                report.copied.push(id.clone());
            }
        }
    }
    if archive {
        let mark = Archived {
            at: now_ms(),
            machine: inp.machine.id.clone(),
        };
        for e in &candidates {
            match verify_copy(inp.set, &keys, e, inp.home) {
                Ok(stamps) => {
                    changes
                        .archive
                        .insert(e.id.clone(), (e.archive.clone(), mark.clone()));
                    report.verified.insert(e.id.clone(), stamps);
                }
                Err(err) => report
                    .skipped
                    .push(skip_of(&e.id, err.code(), err.to_string())),
            }
        }
    }
    let at = now_ms();
    let merged = write_index_merged(inp.set, &keys, &changes, &inp.machine.id, at)?;
    for id in &merged.lost {
        report.copied.retain(|c| c != id);
        report.skipped.push(skip_of(
            id,
            "conflict",
            "another machine pushed it at the same time; its copy stands",
        ));
    }
    // A verified one whose entry changed meanwhile was not marked: it stays.
    let unmarked: Vec<String> = report
        .verified
        .keys()
        .filter(|id| !merged.marked.contains(id) && !merged.lost.contains(id))
        .cloned()
        .collect();
    for id in unmarked {
        report.skipped.push(skip_of(
            &id,
            "conflict",
            "the set's copy changed while it was checked",
        ));
    }
    report.verified.retain(|id, _| merged.marked.contains(id));
    report.archived = merged.marked.clone();
    report.marks = changes
        .archive
        .iter()
        .filter(|(id, _)| merged.marked.contains(id))
        .map(|(id, (_, mark))| (id.clone(), mark.clone()))
        .collect();
    collect_garbage(inp.set, &merged.index, at);
    note_push(&mut info, inp.machine);
    if let Err(e) = write_info(inp.set, &info) {
        report
            .warnings
            .push(format!("set.json was not updated: {e}"));
    }
    Ok(report)
}

/// Check the set's copy of a session against its files here, byte for byte:
/// the archive is the one the index names, every file in it is a file of the
/// session here with the same content, and every file of the session here is
/// in it. Returns what each local file was then; a file that changed while it
/// was checked fails it.
fn verify_copy(
    set: &Set,
    keys: &Keys,
    entry: &IndexEntry,
    home: &ClaudeHome,
) -> Result<Vec<(PathBuf, FileStamp)>, BackupError> {
    use sha2::Digest;
    let id = &entry.id;
    let bad = |why: String| BackupError::Transfer(transfer::TransferError::VerifyFailed(why));
    let local = session_now(home, id)?;
    let base = home.base();
    let before: Vec<(PathBuf, FileStamp)> = local
        .files
        .iter()
        .map(|f| {
            stamp_of(f)
                .map(|s| (f.clone(), s))
                .ok_or_else(|| bad(format!("{} is gone", f.display())))
        })
        .collect::<Result<_, _>>()?;
    let bytes = read_archive(set, entry)?;
    if super::secrets::sha256_hex(&bytes) != entry.archive_sha256 {
        return Err(bad(format!(
            "the set's archive of {id} is not the one its index names"
        )));
    }
    let r = age::Decryptor::new_buffered(&bytes[..])
        .and_then(|d| d.decrypt(std::iter::once(&keys.identity as &dyn age::Identity)))
        .map_err(|e| bad(format!("the set's archive of {id} does not open: {e}")))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(r)));
    let mut archived: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let io_bad = |e: std::io::Error| bad(format!("the set's archive of {id}: {e}"));
    for item in tar.entries().map_err(io_bad)? {
        let mut item = item.map_err(io_bad)?;
        let rel = item.path().map_err(io_bad)?.into_owned();
        let kind = item.header().entry_type();
        if rel == Path::new(".mc/meta.json") || kind.is_dir() {
            continue;
        }
        if !kind.is_file() || !entry_name(&item).is_some_and(|n| allowed_entry(&n, id)) {
            return Err(bad(format!(
                "the set's archive of {id} holds {}",
                rel.display()
            )));
        }
        let mut h = sha2::Sha256::new();
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            let n = item.read(&mut buf).map_err(io_bad)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        let theirs = hex(&h.finalize());
        let path = base.join(&rel);
        let (_, mine) =
            transfer::sha256_file(&path).map_err(|e| bad(format!("{}: {e}", path.display())))?;
        if mine != theirs {
            return Err(bad(format!(
                "{} is not what the set's copy holds",
                rel.display()
            )));
        }
        archived.insert(rel);
    }
    for (f, stamp) in &before {
        let rel = f.strip_prefix(base).unwrap_or(f);
        if !archived.contains(rel) {
            return Err(bad(format!("{} is not in the set's copy", rel.display())));
        }
        if stamp_of(f).as_ref() != Some(stamp) {
            return Err(bad(format!(
                "{} changed while it was checked",
                rel.display()
            )));
        }
    }
    Ok(before)
}

/// One session's archive, written as a new file, and its index entry.
fn archive_session(
    inp: &PushInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    id: &str,
    now: &SessionNow,
) -> Result<IndexEntry, BackupError> {
    let base = inp.home.base();
    let files: Vec<(PathBuf, PathBuf)> = now
        .files
        .iter()
        .map(|f| (f.clone(), f.strip_prefix(base).unwrap_or(f).to_path_buf()))
        .collect();
    // Where it lives as this machine sees it (its folder pairs included).
    let local = pairs::local_pairs(&index.folder_pairs, &inp.machine.id);
    let folder = session_folder(inp.home, id, now.cwd.as_deref(), &local);
    // Under either spelling (Windows keys `D:/dev/app`).
    let entry_of = |c: &str| transfer::project_entry(&inp.home.claude_json(), c);
    let meta = serde_json::json!({
        "version": SET_VERSION,
        "id": id,
        "cwd": now.cwd,
        "folder": folder,
        "projectEntry": folder.as_deref().and_then(entry_of)
            .or_else(|| now.cwd.as_deref().and_then(entry_of)),
    });
    let meta = serde_json::to_vec_pretty(&meta).unwrap_or_default();
    let (archive, sha, bytes) = write_archive(
        &inp.set.sessions_dir(),
        &|sha| format!("{id}.{}.tar.gz.age", &sha[..12]),
        &keys.recipient,
        base,
        &files,
        &now.dirs,
        &[(".mc/meta.json", meta)],
        Some(&inp.progress.bytes_done),
    )?;
    // Read while its process may run: a turn that started meanwhile (and
    // wrote) leaves this copy behind rather than a half-written one.
    let after = session_now(inp.home, id);
    if !after.as_ref().is_ok_and(|a| a.unchanged_since(now)) {
        let named = index.sessions.values().any(|e| e.archive == archive);
        if !named {
            let _ = std::fs::remove_file(inp.set.sessions_dir().join(&archive));
        }
        return Err(BackupError::Changed(
            "it changed while it was being backed up (Claude started working in it): back it up \
             again once it is idle"
                .into(),
        ));
    }
    Ok(IndexEntry {
        id: id.to_string(),
        cwd: now.cwd.clone(),
        folder,
        title: (inp.title_of)(id)
            .map(|t| clip_title(&t, TITLE_MAX))
            .filter(|t| !t.is_empty()),
        transcript_bytes: now.transcript_bytes,
        newest_mtime: now.newest_mtime,
        host: inp.machine.name.clone(),
        machine: inp.machine.id.clone(),
        pushed_at: now_ms(),
        archive,
        archive_sha256: sha,
        archive_bytes: bytes,
        files: files.len() as u32,
        archived: None,
        extra: BTreeMap::new(),
    })
}

/// This machine's configuration bundle, when it changed since this machine's
/// last one; a file that cannot be read is left out (and named), never a
/// reason for no bundle.
fn push_config(
    inp: &PushInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
) -> Result<(Option<ConfigEntry>, Vec<String>), BackupError> {
    let mut unreadable = Vec::new();
    let files: Vec<(PathBuf, PathBuf)> = config_files(inp.home)
        .into_iter()
        .filter(|(path, rel)| {
            let ok = std::fs::File::open(path).is_ok();
            if !ok {
                unreadable.push(rel.display().to_string());
            }
            ok
        })
        .collect();
    let fingerprint = config_fingerprint(&files);
    let mine = index
        .config
        .iter()
        .rev()
        .find(|c| c.machine == inp.machine.id);
    if mine.is_some_and(|c| c.fingerprint == fingerprint) {
        return Ok((None, unreadable));
    }
    let stamp = chrono::Utc::now().format("%Y-%m-%dT%H-%M-%SZ").to_string();
    let (name, sha, bytes) = write_archive(
        &inp.set.config_dir(),
        &|sha| format!("{stamp}-{}.tar.gz.age", &sha[..12]),
        &keys.recipient,
        inp.home.base(),
        &files,
        &[],
        &[],
        None,
    )?;
    Ok((
        Some(ConfigEntry {
            name,
            created_at: now_ms(),
            host: inp.machine.name.clone(),
            machine: inp.machine.id.clone(),
            fingerprint,
            archive_sha256: sha,
            archive_bytes: bytes,
        }),
        unreadable,
    ))
}

/// This machine's line in `set.json`: by id; its name and OS as they are now
/// (display only).
fn note_push(info: &mut SetInfo, machine: &ThisMachine) {
    let at = Some(now_ms());
    let os = Some(std::env::consts::OS.to_string());
    match info
        .machines
        .iter_mut()
        .find(|m| m.id.as_deref() == Some(machine.id.as_str()))
    {
        Some(m) => {
            m.host = machine.name.clone();
            m.last_push = at;
            m.os = os;
        }
        None => info.machines.push(Machine {
            id: Some(machine.id.clone()),
            host: machine.name.clone(),
            last_push: at,
            os,
        }),
    }
}

// ─────────────────────────────── restoring ───────────────────────────────

/// A session restore did not bring back.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Skip {
    pub id: String,
    pub code: String,
    pub reason: String,
}

/// A note about a restored session.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Warning {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreReport {
    pub restored: Vec<String>,
    pub skipped: Vec<Skip>,
    pub warnings: Vec<Warning>,
    /// A force restore: the set's copy replaced the one the account had
    /// (that one kept for undo). Not in `restored`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    /// `(session, the folder here)`: what a folder pair placed in this
    /// machine's folder for the project, not in the other machine's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mapped: Vec<(String, String)>,
    /// Projects that came here under another machine's path, which no
    /// folder pair maps (Claude Code lists them only there): add a pair and
    /// pull again, and they move into the paired folder.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub foreign: Vec<ForeignProject>,
    /// The set's folder pairs and machines as read (this machine's cache).
    #[serde(skip)]
    pub pairs: Option<pairs::SetPairs>,
}

/// A project placed under another machine's path (no folder pair maps it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForeignProject {
    /// The folder as the other machine wrote it.
    pub folder: String,
    /// That machine's id and name.
    pub machine: String,
    pub host: String,
    /// How many of this run's sessions are of it.
    pub sessions: usize,
}

/// What a restore needs.
pub struct RestoreInputs<'a> {
    pub set: &'a Set,
    /// The current passphrase, then one a change left pending.
    pub passphrases: &'a [Secret],
    pub target: &'a ClaudeHome,
    pub ids: &'a [String],
    /// Bring the project's trust (its `.claude.json` entry) back too.
    pub trust: bool,
    pub is_live: &'a dyn Fn(&str) -> bool,
    pub undo_root: &'a Path,
    pub job_id: &'a str,
    pub progress: &'a Progress,
    /// `restore` or `pull` (the job's kind).
    pub kind: &'a str,
    /// This machine's id: a session another machine pushed goes into the
    /// folder a pair between the two maps its folder to (`None`: as the
    /// archive has it).
    pub machine: Option<&'a str>,
}

/// The folder a set's session goes into on machine `here`: where a live
/// folder pair between the machine that pushed it and `here` maps the
/// folder it lived in there (`None`: no pair maps it, or it is `here`'s
/// own).
fn mapped_folder(index: &SetIndex, entry: &IndexEntry, here: Option<&str>) -> Option<String> {
    let here = here.filter(|h| is_machine_id(h))?;
    let from = entry.machine.as_str();
    if !is_machine_id(from) || from == here {
        return None;
    }
    let folder = entry.folder.as_deref().or(entry.cwd.as_deref())?;
    pairs::map_between(&index.folder_pairs, from, here, folder)
}

/// The folder whose trust a restore of `entry` carries: the one a pair
/// `mapped` it to here, else the one it lived in (its first cwd in an
/// older index).
fn trust_folder(entry: &IndexEntry, mapped: Option<&str>) -> Option<String> {
    mapped
        .or(entry.folder.as_deref())
        .or(entry.cwd.as_deref())
        .map(str::to_string)
}

/// The key Claude Code on this machine files `folder` under in its
/// `.claude.json` ([`paths::config_key`]: `D:/dev/app` on Windows), for the
/// trust a restore carries. A folder a pair `mapped` a session to is this
/// machine's own, written its way (a pair's folder is checked in its
/// machine's form); any other is keyed as this machine's CLI keys one.
pub fn trust_key(folder: &str, mapped: bool) -> String {
    let form = mapped
        .then(|| paths::PathForm::of_path(folder))
        .flatten()
        .unwrap_or_else(paths::PathForm::here);
    paths::config_key(folder, form)
}

/// [`trust_key`] for a set's session: `None` when it names no folder.
pub fn trust_key_of(entry: &IndexEntry, mapped: Option<&str>) -> Option<String> {
    trust_folder(entry, mapped).map(|f| trust_key(&f, mapped.is_some()))
}

/// Another machine's project folder that is no folder on this one (another
/// machine's form, or not here at all): what the report names when no pair
/// maps it.
fn foreign_folder(index: &SetIndex, entry: &IndexEntry, here: Option<&str>) -> Option<String> {
    let from = entry.machine.as_str();
    if !is_machine_id(from) || here.is_some_and(|h| h == from) {
        return None;
    }
    let folder = entry.folder.as_deref().or(entry.cwd.as_deref())?;
    let usable = paths::PathForm::of_path(folder) == Some(paths::PathForm::here())
        && Path::new(folder).is_dir();
    (!usable && mapped_folder(index, entry, here).is_none()).then(|| folder.to_string())
}

/// Count a session placed under another machine's path in `foreign`.
fn note_foreign(foreign: &mut Vec<ForeignProject>, entry: &IndexEntry, folder: String) {
    match foreign
        .iter_mut()
        .find(|f| f.folder == folder && f.machine == entry.machine)
    {
        Some(f) => f.sessions += 1,
        None => foreign.push(ForeignProject {
            folder,
            machine: entry.machine.clone(),
            host: entry.host.clone(),
            sessions: 1,
        }),
    }
}

/// Put a staged session's own transcript folder (`projects/<name>`) under
/// `to` instead, the name of the folder a pair maps it to here. The other
/// files keep their places; nothing moves when the stage has a folder of
/// that name already.
fn relocate_staged(st: &mut Staged, id: &str, to: &str) -> Result<(), BackupError> {
    let Some(from) = main_transcript(st, id)
        .and_then(|t| t.components().nth(1))
        .map(|c| c.as_os_str().to_owned())
    else {
        return Ok(());
    };
    if to.is_empty() || from == std::ffi::OsStr::new(to) {
        return Ok(());
    }
    let projects = Path::new("projects");
    let (old, new) = (projects.join(&from), projects.join(to));
    if st.dir.join(&new).exists() {
        return Ok(());
    }
    std::fs::rename(st.dir.join(&old), st.dir.join(&new))
        .map_err(|e| io("placing", &st.dir.join(&new), e))?;
    let moved = |p: &PathBuf| match p.strip_prefix(&old) {
        Ok(rest) if rest.as_os_str().is_empty() => new.clone(),
        Ok(rest) => new.join(rest),
        Err(_) => p.clone(),
    };
    st.files = st.files.iter().map(moved).collect();
    st.dirs = st.dirs.iter().map(moved).collect();
    Ok(())
}

/// The target's `cleanupPeriodDays` (user settings; default 30).
pub fn cleanup_days(home: &ClaudeHome) -> i64 {
    std::fs::read_to_string(home.user_settings())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("cleanupPeriodDays").and_then(Value::as_i64))
        .filter(|d| *d > 0)
        .unwrap_or(DEFAULT_CLEANUP_DAYS)
}

/// The §11.7 warning, when Claude Code would prune the session again.
pub fn prune_warning(newest_mtime: i64, days: i64, now: i64) -> Option<String> {
    // Any positive integer is a valid setting: "keep forever" may be 10^12.
    let cutoff = now.saturating_sub(days.saturating_mul(24 * 3600 * 1000));
    (newest_mtime < cutoff).then(|| {
        format!(
            "Claude Code will delete this again at its next cleanup unless \
             cleanupPeriodDays (now {days}) is raised."
        )
    })
}

/// An archive entry's name as the archive holds it, when it is UTF-8:
/// `/`-separated whatever system wrote it (tar's separator; the archiver
/// writes Windows' `\` as `/`) and whatever system reads it.
fn entry_name<R: Read>(entry: &tar::Entry<'_, R>) -> Option<String> {
    String::from_utf8(entry.path_bytes().into_owned()).ok()
}

/// Whether an archive entry may land in a session's files: relative, plain
/// components, under a session directory, naming this session. `name` is
/// the entry's [`entry_name`], split on `/` alone so a Mac and Windows judge
/// one archive alike: a component that is empty, `.` or `..`, or holds a
/// `\` (a separator on Windows), is refused everywhere.
pub(crate) fn allowed_entry(name: &str, id: &str) -> bool {
    // A directory's entry may end with its `/`.
    let name = name.strip_suffix('/').unwrap_or(name);
    let parts: Vec<&str> = name.split('/').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains('\\'))
    {
        return false;
    }
    match parts.as_slice() {
        ["projects", _enc, name] => *name == format!("{id}.jsonl") || *name == id,
        ["projects", _enc, dir, ..] => *dir == id,
        ["file-history", dir, ..] | ["session-env", dir, ..] => *dir == id,
        ["todos", name] => name.starts_with(id) && name.ends_with(".json"),
        _ => false,
    }
}

/// Unpack one session archive into `stage` (validated), returning its meta.
fn unpack(
    archive: &[u8],
    identity: &SetIdentity,
    stage: &Path,
    id: &str,
) -> Result<Value, BackupError> {
    let dec = age::Decryptor::new_buffered(archive).map_err(|e| BackupError::Io(e.to_string()))?;
    let r = dec
        .decrypt(std::iter::once(identity as &dyn age::Identity))
        .map_err(|e| BackupError::Io(format!("could not decrypt: {e}")))?;
    unpack_from(BufReader::new(r), stage, id)
}

/// [`unpack`]'s plain part: one session's tar.gz from `r` into `stage`
/// (validated), returning its meta — a set's archive once decrypted, or a
/// move's package as it came (`session_pack`).
fn unpack_from<R: Read>(r: R, stage: &Path, id: &str) -> Result<Value, BackupError> {
    let gz = flate2::read::GzDecoder::new(r);
    let mut tar = tar::Archive::new(gz);
    tar.set_preserve_mtime(true);
    tar.set_preserve_permissions(false);
    tar.set_overwrite(false);
    let mut meta = Value::Null;
    for entry in tar.entries().map_err(|e| BackupError::Io(e.to_string()))? {
        let mut entry = entry.map_err(|e| BackupError::Io(e.to_string()))?;
        let rel = entry
            .path()
            .map_err(|e| BackupError::Io(e.to_string()))?
            .into_owned();
        if rel == Path::new(".mc/meta.json") {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|e| BackupError::Io(e.to_string()))?;
            meta = serde_json::from_str(&text).unwrap_or(Value::Null);
            continue;
        }
        let kind = entry.header().entry_type();
        let allowed = entry_name(&entry).is_some_and(|n| allowed_entry(&n, id));
        if !(kind.is_file() || kind.is_dir()) || !allowed {
            return Err(BackupError::Invalid(format!(
                "the archive of {id} holds {} — not one of its own files",
                rel.display()
            )));
        }
        let unpacked = entry
            .unpack_in(stage)
            .map_err(|e| BackupError::Io(e.to_string()))?;
        if !unpacked {
            return Err(BackupError::Invalid(format!(
                "the archive of {id} holds an unsafe path"
            )));
        }
    }
    Ok(meta)
}

/// Every regular file and directory under `stage`, relative to it.
fn staged(stage: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    fn visit(base: &Path, dir: &Path, files: &mut Vec<PathBuf>, dirs: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            let rel = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
            match e.file_type() {
                Ok(ft) if ft.is_dir() => {
                    dirs.push(rel);
                    visit(base, &path, files, dirs);
                }
                Ok(ft) if ft.is_file() => files.push(rel),
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    visit(stage, stage, &mut files, &mut dirs);
    (files, dirs)
}

/// Bring sessions back from a set into a config directory. Only new files
/// are written; an undo manifest is kept like a transfer's. Blocking.
pub fn restore(inp: &RestoreInputs<'_>) -> Result<(RestoreReport, Manifest), BackupError> {
    restore_with(inp, false)
}

/// [`restore`], or with `force` a force restore: a session the target has
/// is replaced by the set's copy too (`replaced`; its files here are moved
/// into the undo directory first, so the undo puts them back), even one
/// that changed here or is newer here. One that runs here is still skipped.
pub fn restore_with(
    inp: &RestoreInputs<'_>,
    force: bool,
) -> Result<(RestoreReport, Manifest), BackupError> {
    let keys = open_keys_any(inp.set, inp.passphrases)?;
    let index = read_index(inp.set, &keys)?;
    restore_open(inp, &keys, &index, force)
}

/// [`restore_with`] with the set's keys and index open already.
fn restore_open(
    inp: &RestoreInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    force: bool,
) -> Result<(RestoreReport, Manifest), BackupError> {
    let now = now_ms();
    let days = cleanup_days(inp.target);
    let undo_dir = inp.undo_root.join(inp.job_id);
    std::fs::create_dir_all(&undo_dir).map_err(|e| io("creating", &undo_dir, e))?;
    transfer::private_dir(inp.undo_root);
    transfer::private_dir(&undo_dir);
    let mut m = Manifest {
        created_at: now,
        to_config: Some(inp.target.claude_json()),
        kind: Some(inp.kind.to_string()),
        ..Manifest::new(
            inp.job_id,
            Mode::Copy,
            What::Session {
                id: inp.ids.first().cloned().unwrap_or_default(),
            },
            inp.set.dir.clone(),
            inp.target.base().to_path_buf(),
        )
    };
    let mut report = RestoreReport {
        force,
        pairs: Some(pairs::SetPairs::of(index, now)),
        ..RestoreReport::default()
    };
    let target_busy = transfer::in_use(inp.target);
    let stage_root = inp
        .target
        .base()
        .join(format!(".mc-restore-{}", inp.job_id));
    // Ours alone: a stage that exists already (or a link planted there) is
    // never written into.
    std::fs::create_dir(&stage_root).map_err(|e| io("creating", &stage_root, e))?;
    let result = restore_into(
        inp,
        keys,
        index,
        &stage_root,
        &mut m,
        &mut report,
        now,
        days,
        &undo_dir,
        &target_busy,
        force,
    );
    let _ = std::fs::remove_dir_all(&stage_root);
    result.map(|()| (report, m))
}

/// The per-session part of [`restore`], staging under `stage_root`.
#[allow(clippy::too_many_arguments)]
fn restore_into(
    inp: &RestoreInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    stage_root: &Path,
    m: &mut Manifest,
    report: &mut RestoreReport,
    now: i64,
    days: i64,
    undo_dir: &Path,
    target_busy: &Option<transfer::TransferError>,
    force: bool,
) -> Result<(), BackupError> {
    for id in inp.ids {
        let skip = |code: &str, reason: String| Skip {
            id: id.clone(),
            code: code.to_string(),
            reason,
        };
        if !super::ids::is_session_id(id) {
            report
                .skipped
                .push(skip("invalid_id", "not a session id".into()));
            continue;
        }
        let Some(entry) = index.sessions.get(id) else {
            report
                .skipped
                .push(skip("not_in_set", "not in this backup set".into()));
            continue;
        };
        if (inp.is_live)(id) {
            report.skipped.push(skip("session_live", OPEN_HERE.into()));
            continue;
        }
        let here = !transfer::transcripts_of(inp.target, id).is_empty();
        if here && !force {
            report
                .skipped
                .push(skip("already_exists", "this account has it already".into()));
            continue;
        }
        if here && session_now(inp.target, id).is_ok_and(|l| l.same_as(entry)) {
            report.skipped.push(skip(
                "already_exists",
                "this account has it as the backup has it".into(),
            ));
            continue;
        }
        // Another machine's session: into the folder a pair maps it to here.
        let mapped = mapped_folder(index, entry, inp.machine);
        let one = stage_session(inp.set, keys, entry, stage_root).and_then(|mut st| {
            if let Some(folder) = &mapped {
                relocate_staged(&mut st, id, &paths::project_dir_name(folder))?;
            }
            if here {
                // A force restore: the copy here goes into the undo first.
                replace_local(inp.target, id, &st, undo_dir, m, inp.progress)?;
            } else {
                place_staged(&st, inp.target, m, inp.progress)?;
            }
            inp.progress.files_done.fetch_add(1, Ordering::Relaxed);
            Ok(st.meta)
        });
        match one {
            Ok(meta) => {
                m.sessions.push(id.clone());
                if here {
                    report.replaced.push(id.clone());
                } else {
                    report.restored.push(id.clone());
                }
                match &mapped {
                    Some(folder) => report.mapped.push((id.clone(), folder.clone())),
                    None => {
                        if let Some(f) = foreign_folder(index, entry, inp.machine) {
                            note_foreign(&mut report.foreign, entry, f);
                        }
                    }
                }
                if let Some(w) = prune_warning(entry.newest_mtime, days, now) {
                    report.warnings.push(Warning {
                        id: id.clone(),
                        text: w,
                    });
                }
                // Trust only with the opt-in, never over an entry (under
                // either spelling), never while the directory is in use; for
                // the folder it went into here, under the key Claude Code
                // here files it under — the undo takes out that same key.
                if inp.trust {
                    let key = trust_key_of(entry, mapped.as_deref());
                    let project = meta.get("projectEntry").filter(|e| e.is_object());
                    if let (Some(key), Some(project)) = (key, project) {
                        if let Some(busy) = target_busy {
                            report.warnings.push(Warning {
                                id: id.clone(),
                                text: format!("The folder's trust was not restored: {busy}"),
                            });
                        } else if transfer::project_entry(&inp.target.claude_json(), &key).is_none()
                        {
                            transfer::edit_projects(&inp.target.claude_json(), |p| {
                                p.entry(key.clone()).or_insert_with(|| project.clone());
                            })?;
                            m.added_entries.push((key, project.clone()));
                        }
                    }
                }
            }
            // Nothing of a session that did not come back whole stays.
            Err(e) => report.skipped.push(skip(e.code(), e.to_string())),
        }
        crate::persist::write_json_private(&undo_dir.join("manifest.json"), &*m)
            .map_err(|e| io("writing", undo_dir, e))?;
    }
    Ok(())
}

/// The archive an index entry names, read whole (it may still be
/// downloading).
fn read_archive(set: &Set, entry: &IndexEntry) -> Result<Vec<u8>, BackupError> {
    let path = set.session_archive(entry).ok_or_else(|| {
        BackupError::Invalid(format!("the index names no valid archive of {}", entry.id))
    })?;
    read_stalling(&path)
}

/// A session of the set: fetched, checked against the index and unpacked
/// into its own directory under `stage_root`.
struct Staged {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    dir: PathBuf,
    meta: Value,
}

fn stage_session(
    set: &Set,
    keys: &Keys,
    entry: &IndexEntry,
    stage_root: &Path,
) -> Result<Staged, BackupError> {
    let id = &entry.id;
    let bytes = read_archive(set, entry)?;
    if super::secrets::sha256_hex(&bytes) != entry.archive_sha256 {
        return Err(BackupError::Invalid(format!(
            "the archive of {id} is not the one the index names (truncated or changed)"
        )));
    }
    let dir = stage_root.join(id);
    std::fs::create_dir(&dir).map_err(|e| io("creating", &dir, e))?;
    let meta = unpack(&bytes, &keys.identity, &dir, id)?;
    let (files, dirs) = staged(&dir);
    Ok(Staged {
        files,
        dirs,
        dir,
        meta,
    })
}

/// Move a staged session into `target`, where nothing may be in the way,
/// recording what it made in `m`. On failure what this made is removed again.
fn place_staged(
    st: &Staged,
    target: &ClaudeHome,
    m: &mut Manifest,
    progress: &Progress,
) -> Result<(), BackupError> {
    let base = target.base();
    let (files_before, dirs_before) = (m.created.len(), m.created_dirs.len());
    let result = (|| -> Result<(), BackupError> {
        for rel in &st.files {
            // Not even a dangling link.
            if std::fs::symlink_metadata(base.join(rel)).is_ok() {
                return Err(BackupError::Transfer(
                    transfer::TransferError::AlreadyExists(rel.display().to_string()),
                ));
            }
        }
        for rel in &st.dirs {
            for d in transfer::missing_dirs(&base.join(rel), base) {
                std::fs::create_dir(&d).map_err(|e| io("creating", &d, e))?;
                m.created_dirs.push(d);
            }
        }
        for rel in &st.files {
            let dest = base.join(rel);
            if let Some(parent) = dest.parent() {
                for d in transfer::missing_dirs(parent, base) {
                    std::fs::create_dir(&d).map_err(|e| io("creating", &d, e))?;
                    m.created_dirs.push(d);
                }
            }
            std::fs::rename(st.dir.join(rel), &dest).map_err(|e| io("placing", &dest, e))?;
            let (size, sha) =
                transfer::sha256_file(&dest).map_err(|e| io("verifying", &dest, e))?;
            progress.bytes_done.fetch_add(size, Ordering::Relaxed);
            m.created.push(Created {
                path: dest,
                size,
                sha256: sha,
                link: None,
            });
        }
        Ok(())
    })();
    if result.is_err() {
        for c in m.created.drain(files_before..) {
            let _ = std::fs::remove_file(&c.path);
        }
        for d in m.created_dirs.drain(dirs_before..).rev() {
            let _ = std::fs::remove_dir(&d);
        }
    }
    result
}

// ──────────────────────────────── pulling ────────────────────────────────

/// What a pull would do with one session of the set (§5.11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PullAction {
    /// Not on this machine: restored.
    New,
    /// Newer in the set, unchanged here since: the local copy is replaced
    /// (the old one kept for undo).
    Update,
    /// Changed on both sides: the set's transcript lands beside the local
    /// one as `<id>.conflict-<host>-<time>.jsonl`, never merged.
    Conflict,
    /// The same here and in the set.
    Same,
    /// Newer here: the next push sends it.
    LocalNewer,
    /// Running here: never touched.
    Live,
}

/// One session of a pull plan.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullItem {
    pub id: String,
    pub action: PullAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// What the session list called it when it was pushed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub remote_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_bytes: Option<u64>,
    pub host: String,
    pub pushed_at: i64,
    pub newest_mtime: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prune_warning: Option<String>,
    /// Moved into the set out of the machine that had it (§13.3 rule 4): in
    /// storage only, unless this directory has it. A pull never brings it
    /// to a directory that does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<Archived>,
    /// This directory has it, and not as the set has it (by size and time),
    /// whatever `action` says: what a force pull or restore replaces. A
    /// session changed on both sides whose conflict copy this machine has
    /// is `same` (neither side pushes or pulls it again) yet differs.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub differs: bool,
    /// The folder it lived in on the machine that pushed it (`folder`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The folder here a folder pair maps that to: where a pull or restore
    /// puts it, and the project it is listed under here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mapped: Option<String>,
}

/// What the set holds, compared with this machine's directory (`machine`:
/// this machine's id). Metadata only: a pull checks an `Update` against the
/// set's transcript before it replaces anything.
pub fn compare(
    index: &SetIndex,
    home: &ClaudeHome,
    machine: &str,
    is_live: &dyn Fn(&str) -> bool,
    now: i64,
) -> Vec<PullItem> {
    compare_here(index, home, machine, Some(machine), is_live, now)
}

/// [`compare`] by `machine`'s `seen` (`""`: none, a directory that is not
/// the set's own), with each session's folder here by the folder pairs of
/// this machine (`here`, its id).
pub fn compare_here(
    index: &SetIndex,
    home: &ClaudeHome,
    machine: &str,
    here: Option<&str>,
    is_live: &dyn Fn(&str) -> bool,
    now: i64,
) -> Vec<PullItem> {
    let days = cleanup_days(home);
    let seen = index.seen.get(machine);
    let mut out: Vec<PullItem> = index
        .sessions
        .values()
        .map(|e| {
            let local = (!transfer::transcripts_of(home, &e.id).is_empty())
                .then(|| session_now(home, &e.id).ok())
                .flatten();
            let action = match &local {
                _ if is_live(&e.id) => PullAction::Live,
                None => PullAction::New,
                Some(l) => pull_action(l, e, seen.and_then(|s| s.get(&e.id))),
            };
            PullItem {
                id: e.id.clone(),
                action,
                cwd: e.cwd.clone(),
                title: e.title.clone(),
                remote_bytes: e.transcript_bytes,
                local_bytes: local.as_ref().map(|l| l.transcript_bytes),
                host: e.host.clone(),
                pushed_at: e.pushed_at,
                newest_mtime: e.newest_mtime,
                prune_warning: matches!(action, PullAction::New | PullAction::Update)
                    .then(|| prune_warning(e.newest_mtime, days, now))
                    .flatten(),
                archived: e.archived.clone(),
                differs: local.as_ref().is_some_and(|l| !l.same_as(e)),
                folder: e.folder.clone(),
                mapped: mapped_folder(index, e, here),
            }
        })
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.pushed_at));
    out
}

/// §5.11 for a session this machine has: by what it had when it last pushed
/// or pulled it (`seen`), else (it never did) by size and time.
fn pull_action(l: &SessionNow, e: &IndexEntry, seen: Option<&Seen>) -> PullAction {
    if l.same_as(e) {
        return PullAction::Same;
    }
    match seen {
        // The set holds what this machine last had: changed here since, or
        // older here (a pull undone; transcripts only grow otherwise).
        Some(s) if s.archive == e.archive => {
            if l.is(s) {
                PullAction::Same
            } else if l.transcript_bytes < s.bytes {
                PullAction::Update
            } else {
                PullAction::LocalNewer
            }
        }
        // Another machine pushed since: unchanged here, or changed on both.
        Some(s) if l.is(s) => PullAction::Update,
        Some(_) => PullAction::Conflict,
        None if e.transcript_bytes > l.transcript_bytes
            && secs(e.newest_mtime) >= secs(l.newest_mtime) =>
        {
            PullAction::Update
        }
        None if l.transcript_bytes > e.transcript_bytes
            && secs(l.newest_mtime) >= secs(e.newest_mtime) =>
        {
            PullAction::LocalNewer
        }
        None => PullAction::Conflict,
    }
}

/// What a pull needs.
pub struct PullInputs<'a> {
    pub set: &'a Set,
    /// The current passphrase, then one a change left pending.
    pub passphrases: &'a [Secret],
    pub home: &'a ClaudeHome,
    pub machine: &'a ThisMachine,
    /// Only these sessions (`None`: every one the plan offers).
    pub ids: Option<&'a [String]>,
    pub trust: bool,
    pub is_live: &'a dyn Fn(&str) -> bool,
    pub undo_root: &'a Path,
    pub job_id: &'a str,
    pub progress: &'a Progress,
    /// A force pull: the set's copy of every session replaces this
    /// machine's wherever they differ ([`pull`]).
    pub force: bool,
}

/// What one pull did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullReport {
    pub restored: Vec<String>,
    pub updated: Vec<String>,
    /// `(session, the file written beside it)`.
    pub conflicts: Vec<(String, PathBuf)>,
    pub skipped: Vec<Skip>,
    pub warnings: Vec<Warning>,
    /// Prompt-history lines added.
    pub history_lines: usize,
    /// A force pull: the set's copy replaced this machine's although it
    /// changed here, is newer here or changed on both (this machine's kept
    /// for undo). Not in `updated`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replaced: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub force: bool,
    /// `(session, the folder here)`: what a folder pair placed in this
    /// machine's folder for the project.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mapped: Vec<(String, String)>,
    /// Sessions an earlier pull placed under the other machine's path, moved
    /// into the folder a pair added since maps it to (in `mapped` too).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub relocated: Vec<String>,
    /// Projects that came here under another machine's path (no pair).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub foreign: Vec<ForeignProject>,
    /// The set's folder pairs and machines (this machine's cache of them).
    #[serde(skip)]
    pub pairs: Option<pairs::SetPairs>,
}

/// Bring this machine up to date from the set (§5.11). Blocking.
///
/// An update replaces the local copy only when the local transcript is where
/// the set's came from (a byte prefix of it), otherwise it is a conflict;
/// the set's copy is fetched, checked and unpacked before anything local
/// moves, the undo lists what will move before it does, and on any error the
/// local copy is put back.
///
/// A force pull (`inp.force`) replaces this machine's copy with the set's
/// wherever they differ — also one that changed here, is newer here or
/// changed on both (`replaced`) — the same way, kept for undo. A session
/// only this machine has stays, one that runs here is skipped (and said),
/// and one in storage only keeps the rule above. What it replaces leaves
/// this machine's `seen` as it was: the next push or pull notes the copy,
/// now the set's, as the same (§13.3), and after an undo of the pull the
/// copy that is back compares as it did before it.
///
/// Folder pairs: what another machine pushed goes into the folder a pair
/// between it and this machine maps its folder to (`mapped`); a session an
/// earlier pull placed under the other machine's path, as the set has it,
/// moves there once a pair maps it (`relocated`, kept for undo); and what
/// no pair maps keeps the other machine's path (`foreign`). The transcripts
/// are never rewritten: only their `projects/<name>` folder is the one here.
pub fn pull(inp: &PullInputs<'_>) -> Result<(PullReport, Manifest), BackupError> {
    let keys = open_keys_any(inp.set, inp.passphrases)?;
    let index = read_index(inp.set, &keys)?;
    let now = now_ms();
    let here = Some(inp.machine.id.as_str());
    let plan = compare(&index, inp.home, &inp.machine.id, inp.is_live, now);
    let wanted = |id: &str| inp.ids.is_none_or(|ids| ids.iter().any(|i| i == id));
    let mut report = PullReport {
        force: inp.force,
        ..PullReport::default()
    };
    let mut seen = index.seen.get(&inp.machine.id).cloned().unwrap_or_default();

    // New sessions: a restore, with the keys and index open already. One
    // moved into the set (archived) never comes to a directory that does not
    // have it (§13.3 rule 4); named on its own, it is listed as skipped.
    let new: Vec<String> = plan
        .iter()
        .filter(|p| p.action == PullAction::New && wanted(&p.id) && p.archived.is_none())
        .map(|p| p.id.clone())
        .collect();
    let archived_asked: Vec<Skip> = plan
        .iter()
        .filter(|p| p.action == PullAction::New && p.archived.is_some())
        .filter(|p| inp.ids.is_some_and(|ids| ids.contains(&p.id)))
        .map(|p| Skip {
            id: p.id.clone(),
            code: "archived".to_string(),
            reason: "it was moved into the set and is in storage only; bring it back with \
                     Move data or Restore"
                .to_string(),
        })
        .collect();
    let (restored, mut m) = restore_open(
        &RestoreInputs {
            set: inp.set,
            passphrases: inp.passphrases,
            target: inp.home,
            ids: &new,
            trust: inp.trust,
            is_live: inp.is_live,
            undo_root: inp.undo_root,
            job_id: inp.job_id,
            progress: inp.progress,
            kind: "pull",
            machine: here,
        },
        &keys,
        &index,
        false,
    )?;
    for id in &restored.restored {
        if let Some(e) = index.sessions.get(id) {
            seen.insert(id.clone(), e.seen());
        }
    }
    report.restored = restored.restored;
    report.skipped = restored.skipped;
    report.skipped.extend(archived_asked);
    report.warnings = restored.warnings;
    report.mapped = restored.mapped;
    report.foreign = restored.foreign;
    let undo_dir = inp.undo_root.join(inp.job_id);
    let stage_root = inp.home.base().join(format!(".mc-pull-{}", inp.job_id));
    // Ours alone, like a restore's stage.
    std::fs::create_dir(&stage_root).map_err(|e| io("creating", &stage_root, e))?;

    for item in plan.iter().filter(|p| wanted(&p.id)) {
        let Some(e) = index.sessions.get(&item.id) else {
            continue;
        };
        let skip = |err: BackupError| Skip {
            id: item.id.clone(),
            code: err.code().to_string(),
            reason: err.to_string(),
        };
        // A copy of the set's that lands here: its warning, and where it went.
        let prune = |report: &mut PullReport| {
            if let Some(w) = prune_warning(e.newest_mtime, cleanup_days(inp.home), now) {
                report.warnings.push(Warning {
                    id: item.id.clone(),
                    text: w,
                });
            }
            match &item.mapped {
                Some(folder) => report.mapped.push((item.id.clone(), folder.clone())),
                None => {
                    if let Some(f) = foreign_folder(&index, e, here) {
                        note_foreign(&mut report.foreign, e, f);
                    }
                }
            }
        };
        // The folder name a pair puts it under here.
        let to_enc = item.mapped.as_deref().map(paths::project_dir_name);
        // A force pull replaces whatever differs here — also a copy this
        // machine noted as "the same" after a conflict copy, which is still
        // its own — and `seen` stays as it was.
        let forced = inp.force
            && match item.action {
                PullAction::Conflict | PullAction::LocalNewer | PullAction::Live => true,
                PullAction::Same => item.differs,
                PullAction::New | PullAction::Update => false,
            };
        if forced {
            if item.action == PullAction::Live {
                // Never touched; said when its copy here is not the set's.
                if item.differs {
                    report.skipped.push(Skip {
                        id: item.id.clone(),
                        code: "session_live".into(),
                        reason: "it is running here, so the backup's copy did not replace it"
                            .into(),
                    });
                }
                continue;
            }
            match stage_session(inp.set, &keys, e, &stage_root).and_then(|mut staged| {
                if let Some(to) = &to_enc {
                    relocate_staged(&mut staged, &e.id, to)?;
                }
                replace_local(inp.home, &e.id, &staged, &undo_dir, &mut m, inp.progress)
            }) {
                Ok(()) => {
                    m.sessions.push(item.id.clone());
                    report.replaced.push(item.id.clone());
                    prune(&mut report);
                }
                Err(err) => report.skipped.push(skip(err)),
            }
            continue;
        }
        match item.action {
            PullAction::Update => {
                let up = update(
                    inp,
                    &keys,
                    e,
                    &stage_root,
                    &undo_dir,
                    &mut m,
                    inp.force,
                    to_enc.as_deref(),
                );
                match up {
                    Ok(UpdateOutcome::CameFrom) => {
                        seen.insert(item.id.clone(), e.seen());
                        m.sessions.push(item.id.clone());
                        report.updated.push(item.id.clone());
                        prune(&mut report);
                    }
                    Ok(UpdateOutcome::Forced) => {
                        m.sessions.push(item.id.clone());
                        report.replaced.push(item.id.clone());
                        prune(&mut report);
                    }
                    // Changed here after all: the set's copy goes beside it.
                    Ok(UpdateOutcome::NotFrom(staged)) => {
                        match place_conflict(inp.home, e, &staged) {
                            Ok(created) => {
                                note_conflict(inp.home, e, created, &mut seen, &mut m, &mut report)
                            }
                            Err(err) => report.skipped.push(skip(err)),
                        }
                    }
                    Err(err) => report.skipped.push(skip(err)),
                }
            }
            PullAction::Conflict => {
                match stage_session(inp.set, &keys, e, &stage_root)
                    .and_then(|staged| place_conflict(inp.home, e, &staged))
                {
                    Ok(created) => {
                        note_conflict(inp.home, e, created, &mut seen, &mut m, &mut report)
                    }
                    Err(err) => report.skipped.push(skip(err)),
                }
            }
            // Never had here: when the set's transcript is where this one
            // came from, the next push may replace it.
            PullAction::LocalNewer if !seen.contains_key(&item.id) => {
                let local = transfer::transcripts_of(inp.home, &item.id);
                let came_from = local.first().is_some_and(|l| {
                    matches!(
                        set_transcript(inp.set, &keys, e).and_then(|t| match t {
                            Some(theirs) => file_starts_with(l, &theirs),
                            None => Ok(false),
                        }),
                        Ok(true)
                    )
                });
                if came_from {
                    seen.insert(item.id.clone(), e.seen());
                }
            }
            PullAction::Same => {
                if let Ok(l) = session_now(inp.home, &item.id) {
                    seen.insert(item.id.clone(), l.seen(&e.archive));
                }
                // Pulled under the other machine's path before a pair mapped
                // it: into the paired folder now (the set's very copy, the
                // one here kept for undo), unless it differs after all.
                if let Some(to) = to_enc
                    .as_deref()
                    .filter(|to| left_unmapped(inp.home, e, to))
                {
                    match update(
                        inp,
                        &keys,
                        e,
                        &stage_root,
                        &undo_dir,
                        &mut m,
                        false,
                        Some(to),
                    ) {
                        Ok(UpdateOutcome::CameFrom) => {
                            m.sessions.push(item.id.clone());
                            report.relocated.push(item.id.clone());
                            if let Some(folder) = &item.mapped {
                                report.mapped.push((item.id.clone(), folder.clone()));
                            }
                        }
                        Ok(_) => {}
                        Err(err) => report.skipped.push(skip(err)),
                    }
                }
            }
            _ => {}
        }
    }
    let _ = std::fs::remove_dir_all(&stage_root);

    // Prompt history from the newest configuration bundle, appended
    // de-duplicated, and only while nothing here is writing it. It never
    // fails the pull: what came back stays, with its undo.
    if let Err(e) = merge_history(inp, &keys, &index, &mut m, &mut report) {
        report.warnings.push(Warning {
            id: String::new(),
            text: format!("Prompt history was not merged: {e}"),
        });
    }

    // The undo first: whatever happens to the index, what was written here
    // can be taken back.
    crate::persist::write_json_private(&undo_dir.join("manifest.json"), &m)
        .map_err(|e| io("writing", &undo_dir, e))?;
    // What this machine now has, for the next comparison.
    let at = now_ms();
    let changes = Changes {
        seen,
        machine_info: Some(pairs::MachineInfo::here(&inp.machine.name, at)),
        ..Changes::default()
    };
    match write_index_merged(inp.set, &keys, &changes, &inp.machine.id, at) {
        Ok(merged) => report.pairs = Some(pairs::SetPairs::of(&merged.index, at)),
        Err(e) => {
            report.pairs = Some(pairs::SetPairs::of(&index, now));
            report.warnings.push(Warning {
                id: String::new(),
                text: format!("The set does not know yet what this machine has: {e}"),
            });
        }
    }
    Ok((report, m))
}

/// Whether this machine's copy of `e` sits where the machine that pushed it
/// kept it (`projects/<its folder's name>`) rather than in `to`, the folder
/// a pair maps it to here: placed by a pull before the pair.
fn left_unmapped(home: &ClaudeHome, e: &IndexEntry, to: &str) -> bool {
    let Some(theirs) = e.folder.as_deref().or(e.cwd.as_deref()) else {
        return false;
    };
    let dir = transfer::transcripts_of(home, &e.id)
        .into_iter()
        .next()
        .and_then(|t| Some(t.parent()?.file_name()?.to_string_lossy().into_owned()));
    // Folder names compared as this machine's file system does (NTFS:
    // whatever the case).
    let same = |a: &str, b: &str| {
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    dir.is_some_and(|d| !same(&d, to) && paths::names_project_dir(theirs, &d))
}

fn history_key(line: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(line).ok()?;
    Some((
        v.get("timestamp").map(Value::to_string).unwrap_or_default(),
        v.get("display")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    ))
}

/// The prompt history of every other machine's newest bundle appended to
/// this machine's, without the lines it has (by time and text); a line's
/// `project` (the folder it was typed in) mapped by a folder pair between
/// that machine and this one, so it is offered in the project here.
fn merge_history(
    inp: &PullInputs<'_>,
    keys: &Keys,
    index: &SetIndex,
    m: &mut Manifest,
    report: &mut PullReport,
) -> Result<(), BackupError> {
    let mut newest: BTreeMap<&str, &ConfigEntry> = BTreeMap::new();
    for c in index.config.iter().filter(|c| c.machine != inp.machine.id) {
        if newest
            .get(c.machine.as_str())
            .is_none_or(|n| n.name < c.name)
        {
            newest.insert(&c.machine, c);
        }
    }
    let mut lines = Vec::new();
    for (machine, bundle) in &newest {
        let theirs = bundle_history(inp.set, keys, bundle)?.unwrap_or_default();
        lines.extend(theirs.into_iter().map(|l| {
            map_history_line(&l, &index.folder_pairs, machine, &inp.machine.id).unwrap_or(l)
        }));
    }
    if lines.is_empty() {
        return Ok(());
    }
    let path = inp.home.history_file();
    let local = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(io("reading", &path, e)),
    };
    let mut have: std::collections::HashSet<(String, String)> = local
        .split(|b| *b == b'\n')
        .filter_map(|l| std::str::from_utf8(l).ok())
        .filter_map(history_key)
        .collect();
    // Once each, also across bundles.
    let fresh: Vec<String> = lines
        .into_iter()
        .filter(|l| history_key(l).is_some_and(|k| have.insert(k)))
        .collect();
    if fresh.is_empty() {
        return Ok(());
    }
    if let Some(busy) = transfer::in_use(inp.home) {
        return Err(BackupError::Transfer(busy));
    }
    transfer::append_lines(&path, &fresh)?;
    report.history_lines = fresh.len();
    m.added_history = fresh;
    Ok(())
}

/// A prompt-history line of machine `from` with its `project` mapped to
/// machine `to`'s folder by a folder pair (`None`: no pair maps it, or the
/// line has none; the line is then taken as it is). Its other fields, and
/// what it is told apart by (time and text), stay as they were.
fn map_history_line(
    line: &str,
    folder_pairs: &[pairs::FolderPair],
    from: &str,
    to: &str,
) -> Option<String> {
    let mut v: Value = serde_json::from_str(line).ok()?;
    let project = v.get("project")?.as_str()?;
    let mapped = pairs::map_between(folder_pairs, from, to, project)?;
    v["project"] = Value::String(mapped);
    serde_json::to_string(&v).ok()
}

/// `history.jsonl` from a configuration bundle, if it has one.
fn bundle_history(
    set: &Set,
    keys: &Keys,
    bundle: &ConfigEntry,
) -> Result<Option<Vec<String>>, BackupError> {
    let bytes = read_bundle(set, bundle)?;
    let dec =
        age::Decryptor::new_buffered(&bytes[..]).map_err(|e| BackupError::Io(e.to_string()))?;
    let r = dec
        .decrypt(std::iter::once(&keys.identity as &dyn age::Identity))
        .map_err(|e| BackupError::Io(format!("could not decrypt: {e}")))?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(r)));
    for entry in tar.entries().map_err(|e| BackupError::Io(e.to_string()))? {
        let mut entry = entry.map_err(|e| BackupError::Io(e.to_string()))?;
        let is_history = entry
            .path()
            .map(|p| p == Path::new("history.jsonl"))
            .unwrap_or(false);
        if is_history {
            let mut raw = Vec::new();
            entry
                .read_to_end(&mut raw)
                .map_err(|e| BackupError::Io(e.to_string()))?;
            // A line cut by a crash is left out, not the whole history.
            let lines = raw
                .split(|b| *b == b'\n')
                .filter_map(|l| std::str::from_utf8(l).ok())
                .map(|l| l.trim_end_matches('\r'))
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
            return Ok(Some(lines));
        }
    }
    Ok(None)
}

/// A configuration bundle's bytes, checked against the SHA-256 the
/// (authenticated) index names.
fn read_bundle(set: &Set, entry: &ConfigEntry) -> Result<Vec<u8>, BackupError> {
    let path = set
        .config_bundle(&entry.name)
        .ok_or_else(|| BackupError::Invalid("the index names an invalid bundle".into()))?;
    let bytes = read_stalling(&path)?;
    if super::secrets::sha256_hex(&bytes) != entry.archive_sha256 {
        return Err(BackupError::Invalid(format!(
            "the configuration bundle {} is not the one the index names (truncated or changed)",
            entry.name
        )));
    }
    Ok(bytes)
}

/// The set's transcript of a session changed on both sides, written beside
/// the local one as `<id>.conflict-<host>-<time it was pushed>.jsonl` (one
/// file per pushed version, however often it is pulled; `None`: that file
/// is there already).
fn place_conflict(
    home: &ClaudeHome,
    e: &IndexEntry,
    staged: &Staged,
) -> Result<Option<Created>, BackupError> {
    let id = &e.id;
    let local = transfer::transcripts_of(home, id);
    let local = local.first().ok_or_else(|| {
        BackupError::Invalid(format!(
            "{id} has no transcript here to put the set's beside"
        ))
    })?;
    let Some(main) = main_transcript(staged, id) else {
        return Err(BackupError::Invalid(format!(
            "the set's copy of {id} has no transcript"
        )));
    };
    let dest = local.with_file_name(conflict_name(id, &e.host, e.pushed_at));
    if std::fs::symlink_metadata(&dest).is_ok() {
        return Ok(None);
    }
    std::fs::rename(staged.dir.join(main), &dest).map_err(|e| io("placing", &dest, e))?;
    let (size, sha) = transfer::sha256_file(&dest).map_err(|e| io("verifying", &dest, e))?;
    Ok(Some(Created {
        path: dest,
        size,
        sha256: sha,
        link: None,
    }))
}

/// The longest host name a conflict copy's name keeps (a DNS label's).
const CONFLICT_HOST_MAX: usize = 63;

/// A conflict copy's file name, `<id>.conflict-<host>-<time it was
/// pushed>.jsonl`, one every system can hold: the host reduced to ASCII
/// letters, digits and `-` (at most [`CONFLICT_HOST_MAX`]), the time without
/// a `:` (`20261106T134759`, UTC).
fn conflict_name(id: &str, host: &str, pushed_at: i64) -> String {
    let stamp = chrono::DateTime::from_timestamp_millis(pushed_at)
        .unwrap_or_default()
        .format("%Y%m%dT%H%M%S");
    let host: String = host
        .chars()
        .take(CONFLICT_HOST_MAX)
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    format!("{id}.conflict-{host}-{stamp}.jsonl")
}

/// The session's own transcript among staged files
/// (`projects/<folder>/<id>.jsonl`).
fn main_transcript<'a>(staged: &'a Staged, id: &str) -> Option<&'a PathBuf> {
    let name = format!("{id}.jsonl");
    staged.files.iter().find(|f| {
        let parts: Vec<_> = f.components().collect();
        parts.len() == 3
            && parts[0].as_os_str() == "projects"
            && parts[2].as_os_str() == name.as_str()
    })
}

/// A conflict copy written (or there already): this machine keeps its own
/// copy and has seen the set's, so neither pushes nor pulls it again until
/// one side changes.
fn note_conflict(
    home: &ClaudeHome,
    e: &IndexEntry,
    created: Option<Created>,
    seen: &mut BTreeMap<String, Seen>,
    m: &mut Manifest,
    report: &mut PullReport,
) {
    if let Some(created) = created {
        report.conflicts.push((e.id.clone(), created.path.clone()));
        m.created.push(created);
    }
    if let Ok(l) = session_now(home, &e.id) {
        seen.insert(e.id.clone(), l.seen(&e.archive));
    }
}

/// What [`update`] did.
enum UpdateOutcome {
    /// The local transcript is where the set's came from: replaced.
    CameFrom,
    /// It is not, and a force pull replaced it all the same.
    Forced,
    /// It is not (changed here after all): nothing was replaced, and the
    /// staged copy is handed back for a conflict copy.
    NotFrom(Staged),
}

/// Replace the local copy of a session with the set's (§5.11 "update"),
/// only when the local transcript is where the set's came from, unless
/// `force`; `to`: the `projects/<name>` a folder pair puts it under here.
#[allow(clippy::too_many_arguments)]
fn update(
    inp: &PullInputs<'_>,
    keys: &Keys,
    e: &IndexEntry,
    stage_root: &Path,
    undo_dir: &Path,
    m: &mut Manifest,
    force: bool,
    to: Option<&str>,
) -> Result<UpdateOutcome, BackupError> {
    // The set's copy first: fetched, checked and unpacked.
    let mut staged = stage_session(inp.set, keys, e, stage_root)?;
    let ours = transfer::transcripts_of(inp.home, &e.id);
    let came_from = match (ours.first(), main_transcript(&staged, &e.id)) {
        (Some(mine), Some(theirs)) => file_is_prefix_of_file(mine, &staged.dir.join(theirs))?,
        _ => false,
    };
    if !came_from && !force {
        return Ok(UpdateOutcome::NotFrom(staged));
    }
    if let Some(to) = to {
        relocate_staged(&mut staged, &e.id, to)?;
    }
    replace_local(inp.home, &e.id, &staged, undo_dir, m, inp.progress)?;
    Ok(if came_from {
        UpdateOutcome::CameFrom
    } else {
        UpdateOutcome::Forced
    })
}

/// Put a staged copy of session `id` in the place of the one in `home`: the
/// undo manifest lists the local files before they move, they move into the
/// undo directory, then the staged files are placed; on any error the local
/// copy is put back (what cannot go back stays listed, for Undo to finish).
fn replace_local(
    home: &ClaudeHome,
    id: &str,
    staged: &Staged,
    undo_dir: &Path,
    m: &mut Manifest,
    progress: &Progress,
) -> Result<(), BackupError> {
    let local = session_now(home, id)?;
    // The undo lists what will move before it moves.
    let base = home.base();
    let planned: Vec<transfer::Moved> = local
        .files
        .iter()
        .map(|f| transfer::Moved {
            original: f.clone(),
            saved: PathBuf::from("moved").join(f.strip_prefix(base).unwrap_or(f)),
        })
        .collect();
    let before = m.moved.len();
    m.moved.extend(planned.iter().cloned());
    let save = |m: &Manifest| {
        crate::persist::write_json_private(&undo_dir.join("manifest.json"), m)
            .map_err(|e| io("writing", undo_dir, e))
    };
    if let Err(err) = save(m) {
        m.moved.truncate(before);
        return Err(err);
    }
    let mut moved = 0;
    let mut result = planned.iter().try_for_each(|mv| {
        move_file(&mv.original, &undo_dir.join(&mv.saved))?;
        moved += 1;
        Ok(())
    });
    if result.is_ok() {
        result = place_staged(staged, home, m, progress);
    }
    if let Err(err) = result {
        // Put the local copy back: nothing of it is lost.
        let back = planned[..moved]
            .iter()
            .all(|mv| move_file(&undo_dir.join(&mv.saved), &mv.original).is_ok());
        if back {
            m.moved.truncate(before);
        }
        // Whatever is left out is listed: Undo finishes it.
        let _ = save(m);
        return Err(err);
    }
    // The old copy's folders the new one does not use (it went into another
    // project folder: a folder pair's) are gone when empty; the undo makes
    // them again.
    let kept: std::collections::HashSet<PathBuf> =
        staged.dirs.iter().map(|d| base.join(d)).collect();
    let mut emptied: Vec<PathBuf> = local.dirs.clone();
    emptied.extend(
        local
            .files
            .iter()
            .filter_map(|f| f.parent())
            .filter(|p| p.parent() == Some(home.projects_dir().as_path()))
            .map(Path::to_path_buf),
    );
    emptied.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    emptied.dedup();
    for d in emptied.iter().filter(|d| !kept.contains(*d)) {
        transfer::remove_empty_dirs(d);
        if !d.exists() {
            m.moved_dirs.push(d.clone());
        }
    }
    save(m)
}

/// Move a file (a rename, else a copy and a delete), never over another.
fn move_file(from: &Path, to: &Path) -> Result<(), BackupError> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(BackupError::Transfer(
            transfer::TransferError::AlreadyExists(to.display().to_string()),
        ));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io("creating", parent, e))?;
    }
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to).map_err(|e| io("copying", from, e))?;
        std::fs::remove_file(from).map_err(|e| io("removing", from, e))?;
    }
    Ok(())
}

/// Whether the file `mine` is a byte prefix of the file `theirs`.
fn file_is_prefix_of_file(mine: &Path, theirs: &Path) -> Result<bool, BackupError> {
    let len = std::fs::metadata(mine)
        .map_err(|e| io("reading", mine, e))?
        .len();
    let their_len = std::fs::metadata(theirs)
        .map_err(|e| io("reading", theirs, e))?
        .len();
    if len > their_len {
        return Ok(false);
    }
    let mut a = std::fs::File::open(mine).map_err(|e| io("reading", mine, e))?;
    let mut b = std::fs::File::open(theirs).map_err(|e| io("reading", theirs, e))?;
    let (mut x, mut y) = (vec![0u8; 1024 * 1024], vec![0u8; 1024 * 1024]);
    let mut left = len;
    while left > 0 {
        let n = left.min(x.len() as u64) as usize;
        a.read_exact(&mut x[..n])
            .map_err(|e| io("reading", mine, e))?;
        b.read_exact(&mut y[..n])
            .map_err(|e| io("reading", theirs, e))?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(true)
}

/// Unpack the newest configuration bundle into `into` for the user to look
/// at (it never replaces the live configuration): `machine`'s own when it
/// has one, else the newest of any machine. Returns the folder.
pub fn extract_config(
    set: &Set,
    passphrases: &[Secret],
    into: &Path,
    machine: Option<&str>,
) -> Result<PathBuf, BackupError> {
    let keys = open_keys_any(set, passphrases)?;
    let index = read_index(set, &keys)?;
    let last = machine
        .and_then(|m| index.config.iter().rev().find(|c| c.machine == m))
        .or_else(|| index.config.iter().max_by(|a, b| a.name.cmp(&b.name)))
        .ok_or_else(|| BackupError::Invalid("this set has no configuration bundle".into()))?;
    let bytes = read_bundle(set, last)?;
    let dec =
        age::Decryptor::new_buffered(&bytes[..]).map_err(|e| BackupError::Io(e.to_string()))?;
    let r = dec
        .decrypt(std::iter::once(&keys.identity as &dyn age::Identity))
        .map_err(|e| BackupError::Io(format!("could not decrypt: {e}")))?;
    // One plain component (the name is checked): `into/<time>`.
    let stem = last.name.trim_end_matches(".tar.gz.age");
    let dest = into.join(stem);
    std::fs::create_dir_all(into).map_err(|e| io("creating", into, e))?;
    transfer::private_dir(into);
    // Unpacked beside it first, so a second look replaces the first whole.
    let tmp = into.join(format!(".{stem}.mc-{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&tmp).map_err(|e| io("creating", &tmp, e))?;
    transfer::private_dir(&tmp);
    let result = (|| -> Result<(), BackupError> {
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(r)));
        tar.set_overwrite(false);
        for entry in tar.entries().map_err(|e| BackupError::Io(e.to_string()))? {
            let mut entry = entry.map_err(|e| BackupError::Io(e.to_string()))?;
            let kind = entry.header().entry_type();
            if !(kind.is_file() || kind.is_dir()) {
                continue;
            }
            entry
                .unpack_in(&tmp)
                .map_err(|e| BackupError::Io(e.to_string()))?;
        }
        if std::fs::symlink_metadata(&dest).is_ok() {
            std::fs::remove_dir_all(&dest).map_err(|e| io("replacing", &dest, e))?;
        }
        std::fs::rename(&tmp, &dest).map_err(|e| io("placing", &dest, e))
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    result.map(|()| dest)
}

// ──────────────────────── moving into and out of a set ────────────────────────

impl From<BackupError> for transfer::TransferError {
    fn from(e: BackupError) -> Self {
        match e {
            BackupError::Transfer(t) => t,
            other => transfer::TransferError::Backup {
                code: other.code(),
                message: other.to_string(),
            },
        }
    }
}

/// What a move into a set needs (docs/ACCOUNTS.md §13.2, account → storage).
pub struct MoveIntoInputs<'a> {
    pub push: PushInputs<'a>,
    /// A session whose process runs: never moved out of its directory, idle
    /// or not (`push.is_live` is only whether it may be read now).
    pub is_open: &'a dyn Fn(&str) -> bool,
    pub ids: &'a [String],
    pub undo_root: &'a Path,
    pub job_id: &'a str,
    pub storage: transfer::StorageRef,
    pub from_account: Option<String>,
}

/// Move conversations into a set: a push of just those, each one whose copy
/// in the set verified against the files here marked archived in the same
/// index write, then removed here (renamed into the undo directory, which
/// lists them first) while it is still what was verified. One that started
/// meanwhile, or changed, stays here and its mark is cleared again.
/// Blocking. The manifest is `None` when nothing left this directory.
pub fn move_into_set(
    inp: &MoveIntoInputs<'_>,
) -> Result<(SomeReport, Option<Manifest>), BackupError> {
    let (open, ids): (Vec<String>, Vec<String>) =
        inp.ids.iter().cloned().partition(|id| (inp.is_open)(id));
    let mut report = push_some(&inp.push, &ids, true)?;
    for id in open {
        report
            .skipped
            .push(skip_of(&id, "session_live", OPEN_REFUSAL));
    }
    if report.archived.is_empty() {
        return Ok((report, None));
    }
    let home = inp.push.home;
    let undo_dir = inp.undo_root.join(inp.job_id);
    std::fs::create_dir_all(&undo_dir).map_err(|e| io("creating", &undo_dir, e))?;
    transfer::private_dir(inp.undo_root);
    transfer::private_dir(&undo_dir);
    let mut m = Manifest {
        from_config: Some(home.claude_json()),
        from_account: inp.from_account.clone(),
        storage: Some(inp.storage.clone()),
        ..Manifest::new(
            inp.job_id,
            Mode::Move,
            What::Session {
                id: report.archived[0].clone(),
            },
            home.base().to_path_buf(),
            inp.push.set.dir.clone(),
        )
    };
    let save = |m: &Manifest| {
        crate::persist::write_json_private(&undo_dir.join("manifest.json"), m)
            .map_err(|e| io("writing", &undo_dir, e))
    };
    save(&m)?;
    let mut stays: Vec<String> = Vec::new();
    for id in report.archived.clone() {
        if (inp.is_open)(&id) {
            stays.push(id.clone());
            report.skipped.push(skip_of(
                &id,
                "session_live",
                "it was opened meanwhile; it stays here",
            ));
            continue;
        }
        let stamps = report.verified.get(&id).cloned().unwrap_or_default();
        let plan = match transfer::plan_session(home, home, &id) {
            Ok(p) => p,
            Err(e) => {
                stays.push(id.clone());
                report.skipped.push(skip_of(&id, e.code(), e.to_string()));
                continue;
            }
        };
        let unchanged = plan.files.len() == stamps.len()
            && plan.files.iter().all(|f| {
                stamps
                    .iter()
                    .any(|(p, s)| *p == f.from && stamp_of(&f.from).as_ref() == Some(s))
            });
        if !unchanged {
            stays.push(id.clone());
            report.skipped.push(skip_of(
                &id,
                "session_changed",
                "it changed after its copy in the set was checked; it stays here",
            ));
            continue;
        }
        // The undo lists what will move before it moves.
        let before = m.moved.len();
        let planned: Vec<transfer::Moved> = plan
            .files
            .iter()
            .map(|f| transfer::Moved {
                original: f.from.clone(),
                saved: PathBuf::from("moved")
                    .join(f.from.strip_prefix(home.base()).unwrap_or(&f.from)),
            })
            .collect();
        m.moved.extend(planned.iter().cloned());
        m.sessions.push(id.clone());
        if let Some(mark) = report.marks.get(&id) {
            m.archived_marks.push((id.clone(), mark.clone()));
        }
        save(&m)?;
        let mut moved = 0;
        let result = planned.iter().try_for_each(|mv| {
            let rel = mv.saved.strip_prefix("moved").unwrap_or(&mv.saved);
            transfer::stash(&mv.original, &undo_dir, rel)?;
            moved += 1;
            Ok::<(), transfer::TransferError>(())
        });
        if let Err(e) = result {
            // This one stays here: what moved goes back.
            let back = planned[..moved]
                .iter()
                .all(|mv| transfer::put_back(&undo_dir.join(&mv.saved), &mv.original).is_ok());
            if back {
                m.moved.truncate(before);
                m.sessions.retain(|s| *s != id);
                m.archived_marks.retain(|(s, _)| *s != id);
            }
            save(&m)?;
            stays.push(id.clone());
            report.skipped.push(skip_of(&id, e.code(), e.to_string()));
            continue;
        }
        for (dir, _) in plan.dirs.iter().rev() {
            transfer::remove_empty_dirs(dir);
            if !dir.exists() {
                m.moved_dirs.push(dir.clone());
            }
        }
        save(&m)?;
    }
    if !stays.is_empty() {
        // Their copies stay in the set, but they are here: no longer marked.
        let marks: Vec<(String, Archived)> = stays
            .iter()
            .filter_map(|id| report.marks.get(id).map(|m| (id.clone(), m.clone())))
            .collect();
        if let Err(e) = clear_marks(inp.push.set, inp.push.passphrases, &marks) {
            report.warnings.push(format!(
                "{} conversation(s) stayed here but the set still says they are in storage \
                 only: {e}",
                marks.len()
            ));
        }
        report.archived.retain(|id| !stays.contains(id));
    }
    if m.sessions.is_empty() {
        let _ = std::fs::remove_dir_all(&undo_dir);
        return Ok((report, None));
    }
    Ok((report, Some(m)))
}

/// Clear marks a move into a set made (that move's undo, once the files are
/// back; or the conversations a move left here): only these very marks.
/// Returns the conversations whose mark was cleared.
pub fn clear_marks(
    set: &Set,
    passphrases: &[Secret],
    marks: &[(String, Archived)],
) -> Result<Vec<String>, BackupError> {
    if marks.is_empty() {
        return Ok(Vec::new());
    }
    let keys = open_keys_any(set, passphrases)?;
    let changes = Changes {
        unarchive: marks.iter().cloned().collect(),
        ..Changes::default()
    };
    write_index_merged(set, &keys, &changes, "", now_ms()).map(|m| m.unmarked)
}

/// Move conversations out of a set into an account's directory: a restore
/// (`inp.kind` names the job), then — with `remove` — the restored ones'
/// entries taken out of the set, each only while it still names the archive
/// it was restored from, its archive kept until `keep_until` for this move's
/// undo. The manifest lists the entries before they leave. With `force` a
/// conversation the account has is replaced by the set's copy (the one here
/// moved into the undo first, [`restore_with`]). Blocking.
pub fn move_out_of_set(
    inp: &RestoreInputs<'_>,
    remove: bool,
    keep_until: i64,
    storage: transfer::StorageRef,
    to_account: Option<String>,
    force: bool,
) -> Result<(RestoreReport, Manifest), BackupError> {
    let keys = open_keys_any(inp.set, inp.passphrases)?;
    let index = read_index(inp.set, &keys)?;
    let (mut report, mut m) = restore_open(inp, &keys, &index, force)?;
    m.storage = Some(storage);
    m.to_account = to_account;
    let undo_dir = inp.undo_root.join(inp.job_id);
    let save = |m: &Manifest| {
        crate::persist::write_json_private(&undo_dir.join("manifest.json"), m)
            .map_err(|e| io("writing", &undo_dir, e))
    };
    if remove && !(report.restored.is_empty() && report.replaced.is_empty()) {
        m.set_entries = report
            .restored
            .iter()
            .chain(&report.replaced)
            .filter_map(|id| index.sessions.get(id).cloned())
            .collect();
        save(&m)?;
        let changes = Changes {
            remove: m
                .set_entries
                .iter()
                .map(|e| (e.id.clone(), e.archive.clone()))
                .collect(),
            keep_until: Some(keep_until),
            ..Changes::default()
        };
        match write_index_merged(inp.set, &keys, &changes, "", now_ms()) {
            Ok(merged) => {
                for e in &m.set_entries {
                    if !merged.removed.contains(&e.id) {
                        report.warnings.push(Warning {
                            id: e.id.clone(),
                            text: "The set has a newer copy since; it stays there.".into(),
                        });
                    }
                }
                m.set_entries.retain(|e| merged.removed.contains(&e.id));
            }
            Err(e) => {
                m.set_entries.clear();
                report.warnings.push(Warning {
                    id: String::new(),
                    text: format!("The conversations stay in the set too: {e}"),
                });
            }
        }
    }
    save(&m)?;
    Ok((report, m))
}

/// Put back into a set the entries a move out of it took out (that move's
/// undo, before the restored files go): only where the set has no entry for
/// the id now (a newer push stands), and only while each archive is still
/// there — if one is gone the set cannot take them back and nothing changes.
/// Returns the conversations put back.
pub fn put_back_entries(
    set: &Set,
    passphrases: &[Secret],
    entries: &[IndexEntry],
) -> Result<Vec<String>, BackupError> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let keys = open_keys_any(set, passphrases)?;
    let index = read_index(set, &keys)?;
    let mut back = Vec::new();
    for e in entries {
        if index.sessions.contains_key(&e.id) {
            continue;
        }
        if !set.session_archive(e).is_some_and(|p| present(&p)) {
            return Err(BackupError::Invalid(format!(
                "the set's archive of {} is gone, so the set cannot take it back",
                e.id
            )));
        }
        back.push(e.clone());
    }
    if back.is_empty() {
        return Ok(Vec::new());
    }
    let changes = Changes {
        put_back: back,
        ..Changes::default()
    };
    write_index_merged(set, &keys, &changes, "", now_ms()).map(|m| m.put_back)
}

// ───────────────────────────── dry runs for Move data ─────────────────────────────

/// A conversation a push into a set would take.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedPush {
    pub id: String,
    pub cwd: Option<String>,
    pub files: usize,
    pub bytes: u64,
}

/// What a push of these conversations into a set would do (Move data's dry
/// run, account → storage): the ones it would take, and why the others would
/// be skipped. Nothing is written. A set that is not there yet takes them
/// all; one that is needs the passphrase to say.
pub fn plan_push_some(
    set: &Set,
    passphrases: &[Secret],
    home: &ClaudeHome,
    ids: &[String],
    machine: &str,
    is_live: &dyn Fn(&str) -> bool,
    moving: bool,
) -> Result<(Vec<PlannedPush>, Vec<Skip>), BackupError> {
    if passphrases.is_empty() {
        return Err(BackupError::NoPassphrase);
    }
    let opened = if set.exists() {
        let keys = open_keys_any(set, passphrases)?;
        let index = read_index(set, &keys)?;
        Some((keys, index))
    } else if set.key_missing() {
        return Err(BackupError::KeyMissing(set.dir.display().to_string()));
    } else {
        None
    };
    let mut planned = Vec::new();
    let mut skipped = Vec::new();
    let mut done: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for id in ids {
        if !done.insert(id.as_str()) {
            continue;
        }
        if !super::ids::is_session_id(id) {
            skipped.push(skip_of(id, "invalid_id", "not a session id"));
            continue;
        }
        if transfer::transcripts_of(home, id).is_empty() {
            skipped.push(skip_of(
                id,
                "not_found",
                "this account has no such conversation",
            ));
            continue;
        }
        if is_live(id) {
            let why = if moving { OPEN_REFUSAL } else { BUSY_REFUSAL };
            skipped.push(skip_of(id, "session_live", why));
            continue;
        }
        let now = match session_now(home, id) {
            Ok(n) => n,
            Err(e) => {
                skipped.push(skip_of(id, e.code(), e.to_string()));
                continue;
            }
        };
        if let Some((keys, index)) = &opened {
            let seen = index.seen.get(machine).and_then(|s| s.get(id));
            match push_step(set, keys, home, &now, index.sessions.get(id), seen, false) {
                Step::Behind => {
                    skipped.push(skip_of(
                        id,
                        "newer_in_set",
                        "the set has a newer copy, from another machine: bring that one here first",
                    ));
                    continue;
                }
                Step::Conflict => {
                    skipped.push(skip_of(
                        id,
                        "conflict",
                        "it changed here and, from another machine, in the set too",
                    ));
                    continue;
                }
                _ => {}
            }
        }
        let bytes = now
            .files
            .iter()
            .filter_map(|f| std::fs::metadata(f).ok())
            .map(|m| m.len())
            .sum();
        planned.push(PlannedPush {
            id: id.clone(),
            cwd: now.cwd.clone(),
            files: now.files.len(),
            bytes,
        });
    }
    Ok((planned, skipped))
}

/// Why a restore leaves out a conversation the account has: the same as the
/// set's copy (nothing to do), or — without `force` — another copy, which a
/// force restore replaces (`newer_in_set`: the set's is newer, `newer_here`:
/// the one here is). `None`: a force restore replaces it.
fn already_here(target: &ClaudeHome, e: &IndexEntry, force: bool) -> Option<Skip> {
    let here = session_now(target, &e.id).ok();
    if here.as_ref().is_some_and(|h| h.same_as(e)) {
        return Some(skip_of(
            &e.id,
            "already_exists",
            "this account has it as the set has it",
        ));
    }
    if force {
        return None;
    }
    let set_newer = here.as_ref().is_none_or(|h| {
        secs(e.newest_mtime) > secs(h.newest_mtime)
            || (secs(e.newest_mtime) == secs(h.newest_mtime)
                && e.transcript_bytes > h.transcript_bytes)
    });
    Some(if set_newer {
        skip_of(
            &e.id,
            "newer_in_set",
            "the set has a newer copy than this account's: choose Replace to take it (the copy \
             here is kept for Undo)",
        )
    } else {
        skip_of(
            &e.id,
            "newer_here",
            "this account's copy is newer than the set's: Replace would take the set's older \
             copy (the one here is kept for Undo)",
        )
    })
}

/// Why a restore leaves a conversation that is open here alone.
pub const OPEN_HERE: &str =
    "it is open here: stop it (or close it where it runs) to bring the set's copy over it";

/// What [`plan_restore`] found: the entries a restore would bring, why the
/// others would be skipped, and the projects with nothing in the set.
pub type RestorePlan = (Vec<IndexEntry>, Vec<Skip>, Vec<String>);

/// What a restore of a set's conversations into a directory would do
/// (Move data's dry run, storage → account). `ids`: these conversations
/// (`None`: every one in the set), plus every conversation of `projects`.
pub fn plan_restore(
    set: &Set,
    passphrases: &[Secret],
    target: &ClaudeHome,
    ids: Option<&[String]>,
    projects: &[String],
    is_live: &dyn Fn(&str) -> bool,
    force: bool,
) -> Result<RestorePlan, BackupError> {
    plan_restore_here(
        set,
        passphrases,
        target,
        ids,
        projects,
        is_live,
        None,
        force,
    )
    .map(|(p, _)| p)
}

/// [`plan_restore`], with the folder each entry goes into on this machine
/// (`here`, its id) by the set's folder pairs: `id → folder`, for the ones a
/// pair maps.
#[allow(clippy::too_many_arguments)]
pub fn plan_restore_here(
    set: &Set,
    passphrases: &[Secret],
    target: &ClaudeHome,
    ids: Option<&[String]>,
    projects: &[String],
    is_live: &dyn Fn(&str) -> bool,
    here: Option<&str>,
    force: bool,
) -> Result<(RestorePlan, BTreeMap<String, String>), BackupError> {
    let keys = open_keys_any(set, passphrases)?;
    let index = read_index(set, &keys)?;
    let plan = plan_restore_in(&index, target, ids, projects, is_live, force)?;
    let mapped = plan
        .0
        .iter()
        .filter_map(|e| mapped_folder(&index, e, here).map(|f| (e.id.clone(), f)))
        .collect();
    Ok((plan, mapped))
}

/// The conversations of `projects` in `index`, by the folder they record
/// ([`paths::same_path`]: a Windows one in any case and with either
/// separator, a trailing separator never counting), and the projects it has
/// none of.
fn of_projects(index: &SetIndex, projects: &[String]) -> (Vec<String>, Vec<String>) {
    let mut ids = Vec::new();
    let mut empty = Vec::new();
    for raw in projects {
        let cwd = paths::trim_end_separators(raw);
        let before = ids.len();
        ids.extend(
            index
                .sessions
                .values()
                .filter(|e| e.cwd.as_deref().is_some_and(|c| paths::same_path(c, cwd)))
                .map(|e| e.id.clone()),
        );
        if ids.len() == before {
            empty.push(cwd.to_string());
        }
    }
    (ids, empty)
}

fn plan_restore_in(
    index: &SetIndex,
    target: &ClaudeHome,
    ids: Option<&[String]>,
    projects: &[String],
    is_live: &dyn Fn(&str) -> bool,
    force: bool,
) -> Result<RestorePlan, BackupError> {
    let mut wanted: Vec<String> = match ids {
        Some(ids) => ids.to_vec(),
        None => index.sessions.keys().cloned().collect(),
    };
    let (of, empty_projects) = of_projects(index, projects);
    wanted.extend(of);
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
    for id in wanted {
        if !done.insert(id.clone()) {
            continue;
        }
        if !super::ids::is_session_id(&id) {
            skipped.push(skip_of(&id, "invalid_id", "not a session id"));
            continue;
        }
        let Some(e) = index.sessions.get(&id) else {
            skipped.push(skip_of(&id, "not_in_set", "not in this set"));
            continue;
        };
        if is_live(&id) {
            skipped.push(skip_of(&id, "session_live", OPEN_HERE));
            continue;
        }
        if !transfer::transcripts_of(target, &id).is_empty() {
            if let Some(why) = already_here(target, e, force) {
                skipped.push(why);
                continue;
            }
        }
        entries.push(e.clone());
    }
    Ok((entries, skipped, empty_projects))
}

// ─────────────────────────────── between two sets ───────────────────────────────

/// What a copy or move between two sets did (docs/ACCOUNTS.md §13.2,
/// storage → storage).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BetweenReport {
    /// In the target set now.
    pub copied: Vec<String>,
    pub skipped: Vec<Skip>,
    pub warnings: Vec<String>,
    pub bytes: u64,
}

/// What a copy or move between two sets needs.
pub struct BetweenInputs<'a> {
    pub from: &'a Set,
    pub to: &'a Set,
    /// The target set's name, for `set.json` when it is made now.
    pub to_name: &'a str,
    pub passphrases: &'a [Secret],
    pub ids: &'a [String],
    /// A move: the entries then leave the source set (their archives kept
    /// until `keep_until`, for the undo).
    pub remove: bool,
    pub keep_until: i64,
    pub undo_root: &'a Path,
    pub job_id: &'a str,
    pub from_ref: transfer::StorageRef,
    pub to_ref: transfer::StorageRef,
    pub progress: &'a Progress,
}

/// One archive of `from` encrypted to `to`'s key as a new file of `to`, then
/// read back and checked: the file is what was written and it decrypts to
/// exactly the source's bytes. Returns the target's entry (the source's, with
/// the new archive).
fn recrypt(
    from: &Set,
    from_keys: &Keys,
    e: &IndexEntry,
    to: &Set,
    to_keys: &Keys,
) -> Result<IndexEntry, BackupError> {
    let bad = |why: String| BackupError::Transfer(transfer::TransferError::VerifyFailed(why));
    let bytes = read_archive(from, e)?;
    if super::secrets::sha256_hex(&bytes) != e.archive_sha256 {
        return Err(BackupError::Invalid(format!(
            "the archive of {} is not the one the index names (truncated or changed)",
            e.id
        )));
    }
    let plain = open_sealed(&from_keys.identity, &bytes)?;
    let plain_sha = super::secrets::sha256_hex(&plain);
    let sealed = seal(&to_keys.recipient, &plain)?;
    let sha = super::secrets::sha256_hex(&sealed);
    let name = format!("{}.{}.tar.gz.age", e.id, &sha[..12]);
    let path = to.sessions_dir().join(&name);
    write_atomic(&path, &sealed)?;
    let check = (|| {
        let back = read_stalling(&path)?;
        if super::secrets::sha256_hex(&back) != sha {
            return Err(bad(format!("{} is not what was written", path.display())));
        }
        let again = open_sealed(&to_keys.identity, &back)?;
        if super::secrets::sha256_hex(&again) != plain_sha {
            return Err(bad(format!(
                "{} does not open to the source's copy",
                path.display()
            )));
        }
        Ok(())
    })();
    if let Err(e) = check {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(IndexEntry {
        archive: name,
        archive_sha256: sha,
        archive_bytes: sealed.len() as u64,
        ..e.clone()
    })
}

/// Copy (or move) conversations from one set to another (§13.2, storage →
/// storage): each archive decrypted with the source set's key, encrypted to
/// the target's and checked (see [`recrypt`]) before the target's index names
/// it; one the target has already, or not in the source, is skipped. A move
/// then takes the entries out of the source, each only while it names the
/// archive that was copied, kept seven days for the undo. The manifest lists
/// what will change before it does. Blocking; `None`: nothing changed.
pub fn between_sets(
    inp: &BetweenInputs<'_>,
) -> Result<(BetweenReport, Option<Manifest>), BackupError> {
    let from_keys = open_keys_any(inp.from, inp.passphrases)?;
    let from_index = read_index(inp.from, &from_keys)?;
    let (to_keys, _) = open_or_create(inp.to, inp.to_name, inp.passphrases)?;
    let to_index = read_index(inp.to, &to_keys)?;
    let mut report = BetweenReport::default();
    let mut changes = Changes::default();
    let mut sources: Vec<IndexEntry> = Vec::new();
    let mut done: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for id in inp.ids {
        if !done.insert(id.as_str()) {
            continue;
        }
        if !super::ids::is_session_id(id) {
            report
                .skipped
                .push(skip_of(id, "invalid_id", "not a session id"));
            continue;
        }
        let Some(e) = from_index.sessions.get(id) else {
            report
                .skipped
                .push(skip_of(id, "not_in_set", "not in the set it comes from"));
            continue;
        };
        if to_index.sessions.contains_key(id) {
            report.skipped.push(skip_of(
                id,
                "already_exists",
                "the target set has it already",
            ));
            continue;
        }
        match recrypt(inp.from, &from_keys, e, inp.to, &to_keys) {
            Ok(entry) => {
                inp.progress.files_done.fetch_add(1, Ordering::Relaxed);
                inp.progress
                    .bytes_done
                    .fetch_add(entry.archive_bytes, Ordering::Relaxed);
                report.bytes += entry.archive_bytes;
                changes.sessions.insert(id.clone(), (entry, None));
                sources.push(e.clone());
            }
            Err(err) => report
                .skipped
                .push(skip_of(id, err.code(), err.to_string())),
        }
    }
    if changes.sessions.is_empty() {
        return Ok((report, None));
    }
    let undo_dir = inp.undo_root.join(inp.job_id);
    std::fs::create_dir_all(&undo_dir).map_err(|e| io("creating", &undo_dir, e))?;
    transfer::private_dir(inp.undo_root);
    transfer::private_dir(&undo_dir);
    let ids: Vec<String> = changes.sessions.keys().cloned().collect();
    let mut m = Manifest {
        sessions: ids.clone(),
        storage: Some(inp.from_ref.clone()),
        storage_to: Some(inp.to_ref.clone()),
        added_set_entries: changes
            .sessions
            .iter()
            .map(|(id, (e, _))| (id.clone(), e.archive.clone()))
            .collect(),
        ..Manifest::new(
            inp.job_id,
            if inp.remove { Mode::Move } else { Mode::Copy },
            What::Session { id: ids[0].clone() },
            inp.from.dir.clone(),
            inp.to.dir.clone(),
        )
    };
    let save = |m: &Manifest| {
        crate::persist::write_json_private(&undo_dir.join("manifest.json"), m)
            .map_err(|e| io("writing", &undo_dir, e))
    };
    save(&m)?;
    let merged = write_index_merged(inp.to, &to_keys, &changes, "", now_ms())?;
    for id in &merged.lost {
        report.skipped.push(skip_of(
            id,
            "conflict",
            "the target set got its own copy meanwhile",
        ));
    }
    m.added_set_entries
        .retain(|(id, _)| !merged.lost.contains(id));
    sources.retain(|e| !merged.lost.contains(&e.id));
    report.copied = sources.iter().map(|e| e.id.clone()).collect();
    m.sessions = report.copied.clone();
    save(&m)?;
    if inp.remove && !sources.is_empty() {
        m.set_entries = sources;
        save(&m)?;
        let out = Changes {
            remove: m
                .set_entries
                .iter()
                .map(|e| (e.id.clone(), e.archive.clone()))
                .collect(),
            keep_until: Some(inp.keep_until),
            ..Changes::default()
        };
        match write_index_merged(inp.from, &from_keys, &out, "", now_ms()) {
            Ok(merged) => {
                for e in &m.set_entries {
                    if !merged.removed.contains(&e.id) {
                        report.warnings.push(format!(
                            "{}: the source set has a newer copy since; it stays there too",
                            e.id
                        ));
                    }
                }
                m.set_entries.retain(|e| merged.removed.contains(&e.id));
            }
            Err(e) => {
                m.set_entries.clear();
                report
                    .warnings
                    .push(format!("The conversations stay in the source set too: {e}"));
            }
        }
        save(&m)?;
    }
    Ok((report, Some(m)))
}

/// Undo a copy or move between two sets: a move's entries back into the
/// source set first (not over a newer one; if it cannot take them nothing is
/// undone), then the copies out of the target set, each only while it still
/// names this job's archive.
pub fn undo_between(m: &Manifest, passphrases: &[Secret]) -> Result<(), BackupError> {
    let (Some(from), Some(to)) = (&m.storage, &m.storage_to) else {
        return Err(BackupError::Invalid("not a copy between sets".into()));
    };
    let source = Set {
        dir: from.dir.clone(),
    };
    let target = Set {
        dir: to.dir.clone(),
    };
    put_back_entries(&source, passphrases, &m.set_entries)?;
    if m.added_set_entries.is_empty() {
        return Ok(());
    }
    let keys = open_keys_any(&target, passphrases)?;
    let changes = Changes {
        remove: m.added_set_entries.iter().cloned().collect(),
        ..Changes::default()
    };
    write_index_merged(&target, &keys, &changes, "", now_ms()).map(|_| ())
}

/// What a copy between two sets would do (Move data's dry run): the source's
/// entries it would take, and why the others would be skipped. `ids`: these
/// (`None`: every one), plus every conversation of `projects`.
pub fn plan_between(
    from: &Set,
    to: &Set,
    passphrases: &[Secret],
    ids: Option<&[String]>,
    projects: &[String],
) -> Result<RestorePlan, BackupError> {
    let keys = open_keys_any(from, passphrases)?;
    let index = read_index(from, &keys)?;
    let theirs = if to.exists() {
        let k = open_keys_any(to, passphrases)?;
        read_index(to, &k)?
    } else if to.key_missing() {
        return Err(BackupError::KeyMissing(to.dir.display().to_string()));
    } else {
        SetIndex::default()
    };
    let mut wanted: Vec<String> = match ids {
        Some(ids) => ids.to_vec(),
        None => index.sessions.keys().cloned().collect(),
    };
    let (of, empty_projects) = of_projects(&index, projects);
    wanted.extend(of);
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let mut done: std::collections::HashSet<String> = std::collections::HashSet::new();
    for id in wanted {
        if !done.insert(id.clone()) {
            continue;
        }
        if !super::ids::is_session_id(&id) {
            skipped.push(skip_of(&id, "invalid_id", "not a session id"));
            continue;
        }
        let Some(e) = index.sessions.get(&id) else {
            skipped.push(skip_of(&id, "not_in_set", "not in the set it comes from"));
            continue;
        };
        if theirs.sessions.contains_key(&id) {
            skipped.push(skip_of(
                &id,
                "already_exists",
                "the target set has it already",
            ));
            continue;
        }
        entries.push(e.clone());
    }
    Ok((entries, skipped, empty_projects))
}

pub mod ops;
pub mod pairs;
pub mod session_pack;
pub mod storage;

#[cfg(test)]
mod tests;
