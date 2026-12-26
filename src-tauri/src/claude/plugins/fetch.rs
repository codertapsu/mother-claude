//! Reading from the internet for the Plugins page: answers have a most, files
//! go to disk as they come, and a request says nothing about the person.

use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt as _;

/// The whole of an answer, up to `max` bytes.
pub async fn body(mut answer: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(plain)? {
        if out.len() + chunk.len() > max {
            return Err("the answer is too long".into());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// An error without the address it was about.
pub fn plain(e: reqwest::Error) -> String {
    e.without_url().to_string()
}

/// A client for GitHub: sent on only within it. `base` stands in for it in a
/// test.
pub fn github(base: Option<&str>) -> Result<reqwest::Client, String> {
    let host = |u: &reqwest::Url| u.host_str().map(str::to_ascii_lowercase);
    let own = base
        .and_then(|b| reqwest::Url::parse(b).ok())
        .and_then(|u| host(&u));
    let policy = reqwest::redirect::Policy::custom(move |a| {
        let to = host(a.url()).unwrap_or_default();
        let github = a.url().scheme() == "https"
            && (to == "github.com"
                || to == "api.github.com"
                || to.ends_with(".githubusercontent.com"));
        if a.previous().len() > 5 || !(github || own.as_deref() == Some(to.as_str())) {
            a.stop()
        } else {
            a.follow()
        }
    });
    reqwest::Client::builder()
        .user_agent("mother-claude")
        .connect_timeout(Duration::from_secs(15))
        // A stalled download ends; one that comes slowly may take its time.
        .read_timeout(Duration::from_secs(60))
        .redirect(policy)
        .build()
        .map_err(plain)
}

/// A file being written, and what it is.
pub struct Sink {
    file: tokio::fs::File,
    hash: Sha256,
    pub bytes: u64,
    max: u64,
}

impl Sink {
    /// A new file, up to `max` bytes.
    pub async fn create(path: &Path, max: u64) -> Result<Self, String> {
        let mut o = tokio::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        o.mode(0o600);
        let file = o.open(path).await.map_err(|e| e.to_string())?;
        Ok(Self {
            file,
            hash: Sha256::new(),
            bytes: 0,
            max,
        })
    }

    pub async fn take(&mut self, chunk: &[u8]) -> Result<(), String> {
        self.bytes += chunk.len() as u64;
        if self.bytes > self.max {
            return Err(format!(
                "it is larger than {} MB, the most Mother Claude takes",
                self.max / (1024 * 1024)
            ));
        }
        self.hash.update(chunk);
        self.file.write_all(chunk).await.map_err(|e| e.to_string())
    }

    /// Its SHA-256, once all of it is on disk.
    pub async fn finish(mut self) -> Result<String, String> {
        self.file.flush().await.map_err(|e| e.to_string())?;
        Ok(crate::claude::skills::files::hex(&self.hash.finalize()))
    }
}
