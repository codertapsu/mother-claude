//! Naming a computer by what it is and has instead of by its name
//! (docs/MACHINES.md "Where there is room"): `any`, `has:docker`,
//! `has:chatgpt`, a system (`os:windows`), or several of them together
//! (`os:windows has:docker`). What a computer has is what it said last
//! (`machines::resources`).

use super::protocol::this_os;
use super::resources::{programs, Resources};
use super::work::roles;
use crate::state::AppState;

/// The word for any computer.
pub const ANY: &str = "any";
/// ChatGPT, as `has:` names it.
pub const CHATGPT: &str = "chatgpt";
/// The most things one may ask for.
pub const HAS_MAX: usize = 6;
/// What a computer must be and have.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// `windows`, `macos`, `linux`.
    pub os: Option<String>,
    /// Programs by their names in the list ([`programs`]), and [`CHATGPT`];
    /// one the list does not know as it was written.
    pub has: Vec<String>,
}

impl Needs {
    /// As somebody writes it; `None` for the name or id of a computer.
    pub fn read(text: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut words = text.split_whitespace().peekable();
        words.peek()?;
        for word in words {
            if let Some(os) = word.strip_prefix("os:") {
                out.os = Some(os.to_ascii_lowercase());
            } else if let Some(what) = word.strip_prefix("has:") {
                let what = what.to_ascii_lowercase();
                let known = programs::name_of(&what).map(str::to_string);
                let name = known.unwrap_or(what);
                if !out.has.contains(&name) {
                    out.has.push(name);
                }
            } else if word != ANY {
                return None;
            }
        }
        Some(out)
    }

    /// What is wrong with it: a system or a program nobody can say is there.
    pub fn problem(&self) -> Option<String> {
        if let Some(os) = self.os.as_deref() {
            if !roles::OSES.contains(&os) {
                return Some("Use os:windows, os:macos or os:linux.".into());
            }
        }
        if self.has.len() > HAS_MAX {
            return Some(format!("Ask for at most {HAS_MAX} things."));
        }
        let unknown = |n: &&String| *n != CHATGPT && programs::name_of(n).is_none();
        self.has.iter().find(unknown).map(|n| {
            format!(
                "Mother Claude does not look for {n:?}. has: takes one of these: {CHATGPT}, {}.",
                programs::names().join(", ")
            )
        })
    }

    /// In words: "any computer", "a Windows computer with Docker".
    pub fn words(&self) -> String {
        let kind = match self.os.as_deref() {
            Some(os) => format!("a {} computer", roles::os_label(os)),
            None if self.has.is_empty() => return "any computer".into(),
            None => "a computer".into(),
        };
        let has: Vec<String> = self.has.iter().map(|n| label(n)).collect();
        match has.is_empty() {
            true => kind,
            false => format!(
                "{kind} with {}",
                crate::orchestration::charter::and_list(has)
            ),
        }
    }

    /// What a computer of `os` that has `what` lacks of it, for a sentence
    /// that begins with its name; `None`: nothing.
    pub fn lacks(&self, os: &str, what: Option<&Resources>) -> Option<String> {
        if self.os.as_deref().is_some_and(|o| o != os) {
            return Some(format!("runs {}", roles::os_label(os)));
        }
        if self.has.is_empty() {
            return None;
        }
        let Some(what) = what else {
            return Some("has not said what it has yet".into());
        };
        self.has.iter().find_map(|name| {
            if name == CHATGPT {
                let c = &what.chatgpt;
                return match (c.is_ready(), c.used_up) {
                    (true, false) => None,
                    (true, true) => Some("has used up its ChatGPT plan for now".into()),
                    (false, _) => Some("has no ChatGPT that is ready".into()),
                };
            }
            let Some(programs) = &what.programs else {
                return Some("is still looking for its programs".into());
            };
            match programs.iter().find(|p| p.name == *name) {
                None => Some(format!("has no {}", label(name))),
                Some(p) if p.running == Some(false) => {
                    Some(format!("has {}, which is not running", p.label))
                }
                Some(_) => None,
            }
        })
    }
}

/// The name people know a thing by.
fn label(name: &str) -> String {
    match name {
        CHATGPT => "ChatGPT".into(),
        _ => programs::label_of(name).unwrap_or(name).to_string(),
    }
}

/// Why nothing of the user's is known to be what `needs` asks for (a
/// warning in a template; at a start it is looked for again). Quiet while
/// something has not said what it has.
pub fn warning(state: &AppState, needs: &Needs) -> Option<String> {
    let last = &state.machines.resources.peers;
    let peers = state.machines.store_read(|f| f.peers.clone());
    let mut fits = peers.iter().map(|p| {
        let heard = last.last(&p.id);
        // (What it has is not known: it may.)
        heard.is_none()
            || needs
                .lacks(&p.os, heard.as_ref().map(|h| &*h.what))
                .is_none()
    });
    let here = state.machines.resources.last_here();
    let this = here.is_none() || needs.lacks(this_os(), here.as_deref()).is_none();
    (!this && !fits.any(|f| f)).then(|| {
        format!(
            "It asks for {}, and none of your computers is known to be one now.",
            needs.words()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn needs(text: &str) -> Needs {
        Needs::read(text).unwrap_or_else(|| panic!("{text:?} names a computer"))
    }

    #[test]
    fn a_computer_is_named_by_what_it_is_and_has_or_by_its_name() {
        assert_eq!(needs(" any "), Needs::default());
        let docker = needs("os:Windows has:Docker has:docker");
        assert_eq!(docker.os.as_deref(), Some("windows"));
        assert_eq!(docker.has, ["docker"]);
        // By any of its names.
        assert_eq!(needs("has:rust has:nodejs").has, ["cargo", "node"]);
        for name in [
            "",
            "DESKTOP-PC",
            "any PC",
            "My has:docker Mac",
            "os:windows PC",
        ] {
            assert_eq!(Needs::read(name), None, "{name:?}");
        }
        assert_eq!(needs("any").words(), "any computer");
        assert_eq!(docker.words(), "a Windows computer with Docker");
        assert_eq!(
            needs("has:chatgpt has:node has:rust").words(),
            "a computer with ChatGPT, Node.js and Rust"
        );
        assert_eq!(docker.problem(), None);
        assert!(needs("os:beos").problem().unwrap().contains("os:windows"));
        let why = needs("has:docker has:gimp").problem().unwrap();
        assert!(
            why.contains("\"gimp\"") && why.contains("chatgpt, git, docker"),
            "{why}"
        );
    }

    #[test]
    fn what_a_computer_lacks_is_said_of_it() {
        let has = |v: serde_json::Value| serde_json::from_value::<Resources>(v).unwrap();
        let there = has(json!({
            "programs": [
                { "name": "docker", "label": "Docker", "running": false },
                { "name": "node", "label": "Node.js", "version": "24.1.0" },
            ],
            "chatgpt": { "state": "ready", "usedUp": true },
        }));
        let lacks = |text: &str| needs(text).lacks("macos", Some(&there));
        assert_eq!(lacks("any"), None);
        assert_eq!(lacks("os:macos has:node"), None);
        assert_eq!(lacks("os:windows").unwrap(), "runs macOS");
        assert_eq!(lacks("has:go").unwrap(), "has no Go");
        assert_eq!(
            lacks("has:docker").unwrap(),
            "has Docker, which is not running"
        );
        assert!(lacks("has:chatgpt").unwrap().contains("used up"));
        // Nothing is asked of one that said nothing yet but what it runs.
        assert_eq!(needs("os:macos").lacks("macos", None), None);
        assert!(needs("has:node")
            .lacks("macos", None)
            .unwrap()
            .contains("not said"));
        let looking = has(json!({}));
        assert!(needs("has:node")
            .lacks("macos", Some(&looking))
            .unwrap()
            .contains("still"));
    }
}
