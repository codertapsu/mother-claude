//! What large files hash to, remembered while they stay as they are
//! (docs/TEAMS.md "Deliverables"): a page that looks at a film, or waits for
//! one, asks again and again, and hashing a film takes seconds. One file is
//! hashed at a time, beside whoever asked ([`hash_within`]), who waits for it
//! as long as they choose.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use sha2::{Digest, Sha256};

use super::check::hex;

/// The largest file hashed.
pub const HASHED_MAX: u64 = 4 << 30;
/// One of at most this size is hashed at once, and not remembered.
const AT_ONCE: u64 = 8 << 20;
/// Files remembered at most: the one asked for longest ago goes first.
const KEPT: usize = 200;
/// One that could not be read (a program still writes it, its drive is away)
/// is tried again this much later.
const FAILED: Duration = Duration::from_secs(5);

/// What a file hashes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hash {
    /// Its SHA-256.
    Is(String),
    /// Not known yet: it is being hashed, and there once asked again.
    Soon,
    /// It cannot be read, or is larger than [`HASHED_MAX`].
    Not,
}

impl Hash {
    pub fn known(self) -> Option<String> {
        match self {
            Self::Is(sha) => Some(sha),
            Self::Soon | Self::Not => None,
        }
    }
}

/// A file's size and time: while they stay, so does what it holds.
type Print = (u64, Option<SystemTime>);

struct Known {
    print: Print,
    /// `None`: being hashed. Its hash — or none, as it could not be read then.
    hash: Option<(Option<String>, Instant)>,
    asked: Instant,
}

impl Known {
    /// It is this file (`print`), being hashed or read.
    fn holds(&self, print: Print) -> bool {
        let failed = |h: &(Option<String>, Instant)| h.0.is_none() && h.1.elapsed() >= FAILED;
        self.print == print && !self.hash.as_ref().is_some_and(failed)
    }
}

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Known>>> = LazyLock::new(Mutex::default);
static NEWS: Condvar = Condvar::new();

fn known() -> MutexGuard<'static, HashMap<PathBuf, Known>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn print_of(path: &Path) -> Option<Print> {
    let meta = std::fs::metadata(path).ok()?;
    meta.is_file().then(|| (meta.len(), meta.modified().ok()))
}

/// The SHA-256 of the file at `path` as it is now, waited for `wait` at most
/// (blocking): a large one goes on being hashed beside, and is remembered.
pub fn hash_within(path: &Path, wait: Duration) -> Hash {
    let Some(print) = print_of(path).filter(|p| p.0 <= HASHED_MAX) else {
        return Hash::Not;
    };
    if print.0 <= AT_ONCE {
        return sha256_of(path).map_or(Hash::Not, Hash::Is);
    }
    let until = Instant::now() + wait;
    let mut all = known();
    match all.get_mut(path).filter(|k| k.holds(print)) {
        Some(k) => k.asked = Instant::now(),
        None => {
            if all.len() >= KEPT {
                let oldest = all.iter().min_by_key(|(_, k)| k.asked);
                if let Some(oldest) = oldest.map(|(p, _)| p.clone()) {
                    all.remove(&oldest);
                }
            }
            let fresh = Known {
                print,
                hash: None,
                asked: Instant::now(),
            };
            all.insert(path.to_path_buf(), fresh);
            let file = path.to_path_buf();
            let beside = std::thread::Builder::new().name("hash".into());
            if beside.spawn(move || hash(&file, print)).is_err() {
                all.remove(path);
                return Hash::Not;
            }
        }
    }
    loop {
        // (Another print: the file changed, and somebody asked for it anew.)
        let Some(k) = all.get(path).filter(|k| k.print == print) else {
            return Hash::Soon;
        };
        if let Some((hash, _)) = &k.hash {
            return hash.clone().map_or(Hash::Not, Hash::Is);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Hash::Soon;
        }
        let waited = NEWS.wait_timeout(all, left);
        all = waited.unwrap_or_else(PoisonError::into_inner).0;
    }
}

/// Hashes the file at `path` and remembers it, unless it changed meanwhile.
fn hash(path: &Path, print: Print) {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // (Written on while it waited for its turn, it is another file by now.)
    let same = || print_of(path) == Some(print);
    let sha = same().then(|| sha256_of(path));
    drop(one);
    let sha = sha.filter(|_| same());
    let mut all = known();
    if let Some(k) = all.get_mut(path).filter(|k| k.print == print) {
        match sha {
            Some(sha) => k.hash = Some((sha, Instant::now())),
            None => {
                all.remove(path);
            }
        }
    }
    drop(all);
    NEWS.notify_all();
}

/// The SHA-256 of the file at `path`, read at most [`HASHED_MAX`] bytes
/// far; `None` when it cannot be read.
fn sha256_of(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut reader = file.take(HASHED_MAX);
    let mut buf = vec![0u8; 256 << 10];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buf[..n]),
            Err(_) => return None,
        }
    }
    Some(hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::code::check::sha256_hex;

    #[test]
    fn a_large_file_is_hashed_beside_and_remembered_while_it_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.mp4");
        let body = |b: u8| vec![b; usize::try_from(AT_ONCE).unwrap() + 1];
        std::fs::write(&path, body(1)).unwrap();
        let long = Duration::from_secs(60);
        assert_eq!(hash_within(&path, long), Hash::Is(sha256_hex(&body(1))));
        // Remembered: nobody waits for it.
        let now = Duration::ZERO;
        assert_eq!(hash_within(&path, now), Hash::Is(sha256_hex(&body(1))));
        // Another film in its place is another hash: soon, then there.
        let mut other = body(2);
        other.push(2);
        std::fs::write(&path, &other).unwrap();
        assert_eq!(hash_within(&path, now), Hash::Soon);
        assert_eq!(hash_within(&path, long), Hash::Is(sha256_hex(&other)));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(hash_within(&path, long), Hash::Not);
        std::fs::write(&path, b"small").unwrap();
        assert_eq!(hash_within(&path, now), Hash::Is(sha256_hex(b"small")));
    }

    /// One that cannot be read once is not unreadable for good.
    #[cfg(unix)]
    #[test]
    fn a_file_that_could_not_be_read_is_tried_again() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.mp4");
        let body = vec![3u8; usize::try_from(AT_ONCE).unwrap() + 1];
        std::fs::write(&path, &body).unwrap();
        let may = |mode| std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&path, may(0o000)).unwrap();
        let long = Duration::from_secs(60);
        if std::fs::File::open(&path).is_ok() {
            return; // (As root nothing is unreadable.)
        }
        assert_eq!(hash_within(&path, long), Hash::Not);
        std::fs::set_permissions(&path, may(0o600)).unwrap();
        // (Its size and time are the same: a moment later it is read.)
        if let Some(k) = known().get_mut(&path) {
            let (hash, at) = k.hash.take().unwrap();
            k.hash = Some((hash, at.checked_sub(FAILED).unwrap()));
        }
        assert_eq!(hash_within(&path, long), Hash::Is(sha256_hex(&body)));
    }
}
