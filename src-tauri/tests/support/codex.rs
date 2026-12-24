//! A fake `codex app-server` (`tests/fixtures/fake-codex.py`): what it plays
//! and what it was asked. The ChatGPT installed on this computer is never
//! started.
#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// A fake Codex with a folder of its own.
pub struct Fake {
    pub dir: PathBuf,
}

impl Fake {
    pub fn new(options: Value) -> Self {
        let dir = super::kept::tempdir().unwrap().keep();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake-codex.py");
        let program = dir.join("codex");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nFAKE_CODEX_DIR='{}' exec python3 '{}' \"$@\"\n",
                dir.display(),
                fixture.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let fake = Self { dir };
        fake.plays(options);
        fake
    }

    /// What its next start plays.
    pub fn plays(&self, options: Value) {
        std::fs::write(self.dir.join("options.json"), options.to_string()).unwrap();
    }

    pub fn program(&self) -> PathBuf {
        self.dir.join("codex")
    }

    pub fn log(&self, key: &str) -> Vec<Value> {
        std::fs::read_to_string(self.dir.join("log.jsonl"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter_map(|v| v.get(key).cloned())
            .collect()
    }

    /// The methods it was called with.
    pub fn called(&self) -> Vec<String> {
        self.log("in")
            .iter()
            .filter_map(|m| m["method"].as_str().map(str::to_string))
            .collect()
    }

    pub fn starts(&self) -> usize {
        self.log("start").len()
    }
}
