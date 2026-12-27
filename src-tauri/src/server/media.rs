//! Files a page plays or saves without reading them whole: a film or a
//! recording a team delivered, or any other file of its results
//! (docs/TEAMS.md "Deliverables").
//!
//! A page's player and its download send no token, so the page asks for a
//! **ticket** first, over a route that knows who asks
//! ([`Tickets::issue`]). The ticket stands for one file, for whoever asked,
//! over the way they asked (the LAN, a tunnel, this computer), and ends an
//! hour after its last use, after twelve in any case, and with its device's
//! pairing, also in the middle of an answer. It lives in memory as its
//! SHA-256, and in the query of `GET /api/media?ticket=…`, which no log
//! writes.
//!
//! The file is served as it is on disk, in the parts the player asks for
//! (`Range`), as the type its first bytes told — and no longer once it is
//! another one than when the ticket was made.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

use axum::body::{Body, Bytes};
use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use serde::Deserialize;
use tower_http::services::ServeFile;

use super::context::{ClientContext, Ingress, Principal};
use super::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Where a ticket's file is served.
pub const PATH: &str = "/api/media";
/// A ticket nobody used for this long ends, by the clock on the wall, which
/// goes on while a computer sleeps (milliseconds).
const IDLE: i64 = 60 * 60 * 1000;
/// And any after this.
const LONGEST: i64 = 12 * 60 * 60 * 1000;
/// Tickets kept at most: the one used longest ago goes first.
const MAX_TICKETS: usize = 200;
/// What a file no player plays is served as.
pub const ANY: &str = "application/octet-stream";

/// A file to play or save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Served {
    /// Where it is, its links resolved.
    pub path: PathBuf,
    /// What it is saved as.
    pub name: String,
    pub mime: &'static str,
    /// It is called by what it holds (a copy of Mother Claude's own, an object
    /// of Git LFS's): the same file, whenever it was last written.
    pub by_content: bool,
}

impl Served {
    /// What it is now; `None`: there is no such file.
    fn print(&self) -> Option<Print> {
        let meta = std::fs::symlink_metadata(&self.path).ok()?;
        meta.is_file().then(|| Print {
            size: meta.len(),
            modified: meta.modified().ok().filter(|_| !self.by_content),
        })
    }
}

/// What a file was when its ticket was made.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Print {
    size: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug, Clone)]
struct Ticket {
    file: Served,
    print: Print,
    /// Whose it is, and over which way they asked.
    device: Option<String>,
    ingress: Ingress,
    made: i64,
    used: i64,
}

impl Ticket {
    fn ended(&self, now: i64) -> bool {
        now - self.used >= IDLE || now - self.made >= LONGEST
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The tickets given out, by their SHA-256.
#[derive(Debug, Default)]
pub struct Tickets {
    all: Mutex<HashMap<String, Ticket>>,
}

impl Tickets {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Ticket>> {
        self.all.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// A ticket for `file`, for whoever `ctx` is: the page's address of it.
    /// `None` when there is no such file, or nobody it could be for.
    pub fn issue(&self, ctx: &ClientContext, file: Served) -> Option<String> {
        let device = match &ctx.principal {
            Principal::Device { id, .. } => Some(id.clone()),
            Principal::Desktop | Principal::LocalScript => None,
            _ => return None,
        };
        let now = now();
        let ticket = super::auth::random_token("mct_");
        let kept = Ticket {
            print: file.print()?,
            file,
            device,
            ingress: ctx.effective_ingress,
            made: now,
            used: now,
        };
        let mut all = self.lock();
        all.retain(|_, t| !t.ended(now));
        while all.len() >= MAX_TICKETS {
            let oldest = all.iter().min_by_key(|(_, t)| t.used);
            let Some(oldest) = oldest.map(|(k, _)| k.clone()) else {
                break;
            };
            all.remove(&oldest);
        }
        all.insert(super::auth::sha256_hex(&ticket), kept);
        Some(format!("{PATH}?ticket={ticket}"))
    }

    /// The file `ticket` stands for, for a request `ctx`; it counts as used.
    /// `Err`: gone (`false`), or another file by now (`true`).
    fn find(&self, state: &AppState, ctx: &ClientContext, ticket: &str) -> Result<Ticket, bool> {
        let key = super::auth::sha256_hex(ticket.trim());
        let now = now();
        let found = {
            let mut all = self.lock();
            if all.get(&key).is_some_and(|t| t.ended(now)) {
                all.remove(&key);
            }
            let t = all.get_mut(&key).ok_or(false)?;
            t.used = now;
            t.clone()
        };
        let theirs = match &found.device {
            Some(id) => state.devices.is_active(id),
            None => ctx.local,
        };
        if !theirs || ctx.effective_ingress != found.ingress {
            return Err(false);
        }
        match found.file.print().as_ref() == Some(&found.print) {
            true => Ok(found),
            false => Err(true),
        }
    }

    /// The file the desktop window's own ticket stands for: what its Save
    /// dialog copies (`save_media` in `lib.rs`).
    pub fn for_desktop(&self, address: &str) -> Option<Served> {
        let ticket = address.strip_prefix(&format!("{PATH}?ticket="))?;
        let all = self.lock();
        let t = all.get(&super::auth::sha256_hex(ticket))?;
        let still = !t.ended(now()) && t.file.print().as_ref() == Some(&t.print);
        (t.device.is_none() && still).then(|| t.file.clone())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct MediaQuery {
    pub ticket: String,
    /// Saved, not played.
    pub save: Option<String>,
}

/// `GET /api/media?ticket=&save=`: the file of a ticket, whole or the part
/// the `Range` header names. No other credential is read.
pub async fn get(
    ctx: ClientContext,
    State(state): State<AppState>,
    Query(q): Query<MediaQuery>,
    req: Request,
) -> ApiResult<Response> {
    let Ticket { file, device, .. } =
        state
            .media
            .find(&state, &ctx, &q.ticket)
            .map_err(|changed| match changed {
                true => ApiError::conflict(
                    "media_changed",
                    "The file changed since it was opened: open it again.",
                ),
                false => ApiError::not_found(
                    "media_gone",
                    "This address of the file has ended: open it again.",
                ),
            })?;
    let served = ServeFile::new(&file.path).try_call(req).await;
    let served = served.map_err(|e| ApiError::internal(e.to_string()))?;
    if served.status() == StatusCode::NOT_FOUND {
        return Err(ApiError::not_found("media_gone", "The file is gone."));
    }
    // Cut off as soon as its device is no longer paired.
    let theirs = move || device.as_deref().is_none_or(|d| state.devices.is_active(d));
    let parts = |b| Body::new(b).into_data_stream();
    let mut out = served
        .map(|b| Body::from_stream(parts(b).map(move |part| still(theirs(), part))))
        .into_response();
    let headers = out.headers_mut();
    let mut set = |name, value: &str| {
        if let Ok(v) = HeaderValue::from_str(value) {
            headers.insert(name, v);
        }
    };
    set(header::CONTENT_TYPE, file.mime);
    set(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(header::CACHE_CONTROL, "private, no-store");
    // Opened by itself it plays, and nothing in it runs.
    set(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; media-src 'self'; sandbox",
    );
    if q.save.is_some() || file.mime == ANY {
        set(header::CONTENT_DISPOSITION, &saved_as(&file.name));
    }
    Ok(out)
}

/// A part of an answer, while whoever asked may still have it.
fn still(theirs: bool, part: Result<Bytes, axum::Error>) -> std::io::Result<Bytes> {
    match theirs {
        true => part.map_err(std::io::Error::other),
        false => Err(std::io::Error::other("the device is no longer paired")),
    }
}

/// The header that has a browser save what it gets as `name`: in ASCII, and
/// as it is (RFC 6266).
pub fn saved_as(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            ' '..='~' if !matches!(c, '"' | '\\' | '%') => c,
            _ => '_',
        })
        .collect();
    let whole: String = name
        .bytes()
        .map(|b| match b {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{whole}")
}

/// What a player plays of a file that begins with `head`, told by its first
/// bytes: `(its type, a film)`, else a recording without a picture. MP4 and
/// WebM; M4A, MP3 and WAV.
pub fn plays(head: &[u8]) -> Option<(&'static str, bool)> {
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        let brand = &head[8..12];
        return match brand {
            b"M4A " | b"M4B " => Some(("audio/mp4", false)),
            // A picture in the same container, or QuickTime's own, which
            // not every window plays.
            b"qt  " | b"heic" | b"heix" | b"mif1" | b"msf1" | b"avif" | b"avis" | b"crx " => None,
            _ => Some(("video/mp4", true)),
        };
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        // Matroska says in its header which kind it is.
        let webm = head.windows(4).any(|w| w == b"webm");
        return webm.then_some(("video/webm", true));
    }
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        return Some(("audio/wav", false));
    }
    let mp3 = head.starts_with(b"ID3")
        || matches!(head, [0xFF, b, ..] if matches!(b, 0xFB | 0xFA | 0xF3 | 0xF2));
    mp3.then_some(("audio/mpeg", false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_film_and_a_recording_are_told_by_their_first_bytes() {
        let mp4 = |brand: &[u8]| {
            let mut b = vec![0, 0, 0, 0x20];
            b.extend_from_slice(b"ftyp");
            b.extend_from_slice(brand);
            b.extend_from_slice(&[0, 0, 2, 0]);
            b
        };
        for brand in [b"isom", b"mp42", b"avc1", b"M4V ", b"iso5"] {
            assert_eq!(plays(&mp4(brand)), Some(("video/mp4", true)));
        }
        assert_eq!(plays(&mp4(b"M4A ")), Some(("audio/mp4", false)));
        for other in [b"qt  ", b"heic", b"avif"] {
            assert_eq!(plays(&mp4(other)), None);
        }
        let ebml = |kind: &[u8]| {
            let mut b = vec![0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x84];
            b.extend_from_slice(kind);
            b
        };
        assert_eq!(plays(&ebml(b"webm")), Some(("video/webm", true)));
        assert_eq!(plays(&ebml(b"matroska")), None);
        assert_eq!(plays(b"RIFF\x24\0\0\0WAVEfmt "), Some(("audio/wav", false)));
        assert_eq!(plays(b"RIFF\x24\0\0\0WEBPVP8 "), None);
        assert_eq!(plays(b"ID3\x04\0"), Some(("audio/mpeg", false)));
        assert_eq!(plays(&[0xFF, 0xFB, 0x90, 0]), Some(("audio/mpeg", false)));
        for other in [
            b"".as_slice(),
            b"<!doctype html>",
            b"%PDF-1.7",
            b"PK\x03\x04",
        ] {
            assert_eq!(plays(other), None);
        }
    }

    #[test]
    fn a_file_is_saved_under_its_own_name() {
        assert_eq!(
            saved_as("film.mp4"),
            "attachment; filename=\"film.mp4\"; filename*=UTF-8''film.mp4"
        );
        assert_eq!(
            saved_as("Phim số \"1\".mp4"),
            "attachment; filename=\"Phim s_ _1_.mp4\"; filename*=UTF-8''Phim%20s%E1%BB%91%20%221\
             %22.mp4"
        );
    }
}
