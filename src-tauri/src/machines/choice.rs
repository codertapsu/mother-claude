//! Which of the user's computers something goes to when nobody names one
//! (docs/MACHINES.md "Where there is room"): by what it must have, then by
//! how much room there is.
//!
//! * **What is asked** ([`Needs`]): `any`, `has:docker`, `has:chatgpt`, a
//!   system (`os:windows`), or several of them together
//!   (`os:windows has:docker`).
//! * **Who can take it** ([`why_not`]): this computer, and a paired one that
//!   is on, lets this one run there and lists [`CAPABILITY`]: a project it
//!   does not have travels with the work. Each by what it said it has
//!   (`machines::resources`), asked again when that is older than twenty
//!   seconds.
//! * **The choice** ([`choose`]): the one with the most room now — how many
//!   more sessions fit by its memory, by an idle processor each and, for a
//!   role of a team, by its limit on them — and this one when it has as
//!   much. What was sent there in the last half minute counts already.
//!   It comes with a sentence that says why.
//! * Nothing that runs moves, and one that nothing can take waits and says
//!   why: never a computer that is off or does not allow it.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::protocol::this_os;
use super::resources::{peers, programs, Resources};
use super::store::PeerRecord;
use super::work::{repos, roles, source};
use crate::mcp::sessions::target::Place;
use crate::state::AppState;

/// The capability of a computer that takes work nobody named it for: it
/// says what it has, and makes room for a project it does not have
/// ([`repos`]).
pub const CAPABILITY: &str = repos::CAPABILITY;
/// The word for any computer.
pub const ANY: &str = "any";
/// ChatGPT, as `has:` names it.
pub const CHATGPT: &str = "chatgpt";
/// The most things one may ask for.
pub const HAS_MAX: usize = 6;
/// How long what was sent to a computer counts there before its own numbers
/// show it.
const ON_ITS_WAY: Duration = Duration::from_secs(30);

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

/// What goes there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A role of a team, which its computer's limit on them counts.
    Role,
    /// A command, or a task's session.
    Work,
}

/// How many more fit on a computer that has `what`.
fn room(has: &Resources, what: What) -> usize {
    let by_memory = has.room.fits.unwrap_or(0);
    let by_limit = match what {
        What::Role => has.room.places.unwrap_or(by_memory),
        What::Work => by_memory,
    };
    let busy = has.room.busy.unwrap_or(50.0);
    let idle = has.hardware.cpus as f64 * (100.0 - busy) / 100.0;
    by_memory.min(by_limit).min(idle.max(0.0) as usize)
}

/// The computer chosen, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub place: Place,
    /// A sentence without its end: "DESKTOP-PC has the most room now (12
    /// more fit there, 2 here)".
    pub why: String,
}

/// What was sent to the paired computers lately.
#[derive(Debug, Default)]
pub struct Sent {
    lately: Mutex<Vec<(String, Instant)>>,
}

impl Sent {
    fn lately(&self) -> MutexGuard<'_, Vec<(String, Instant)>> {
        let mut all = self.lately.lock().unwrap_or_else(|p| p.into_inner());
        all.retain(|(_, at)| at.elapsed() < ON_ITS_WAY);
        all
    }

    /// Something goes to `machine` now.
    pub fn note(&self, machine: &str) {
        self.lately().push((machine.to_string(), Instant::now()));
    }

    fn to(&self, machine: &str) -> usize {
        self.lately().iter().filter(|(m, _)| m == machine).count()
    }
}

/// Why nothing nobody named it for goes to `peer` now; `None`: it can.
pub fn why_not(state: &AppState, peer: &PeerRecord) -> Option<String> {
    source::why_not(state, peer).or_else(|| {
        let lists = peer.capabilities.iter().any(|c| c == CAPABILITY);
        (!lists).then(|| {
            format!(
                "Update Mother Claude on {}: it takes no work nobody named it for yet.",
                peer.display_name()
            )
        })
    })
}

/// One of them as a choice weighs it.
struct Weighed {
    place: Place,
    name: String,
    room: usize,
}

/// The computer `needs` is found on with the most room now, for `what`.
/// `travels`: whether it can leave this computer at all; `refuses`: what
/// else keeps it from a paired one. Else why none, in words that name each.
pub(crate) async fn choose(
    state: &AppState,
    needs: &Needs,
    what: What,
    travels: bool,
    refuses: &(dyn Fn(&PeerRecord) -> Option<String> + Sync),
) -> Result<Choice, String> {
    if let Some(why) = needs.problem() {
        return Err(why);
    }
    let sent = &state.machines.sent;
    let known = peers::all(state, peers::FRESH).await;
    let mut can: Vec<Weighed> = Vec::new();
    let mut no: Vec<String> = Vec::new();
    let here = known.here.has.as_deref();
    match needs.lacks(this_os(), here) {
        None => can.push(Weighed {
            place: Place::Here,
            name: known.here.name.clone(),
            room: here.map_or(0, |h| room(h, what)),
        }),
        Some(why) => no.push(format!("{} {why}", known.here.name)),
    }
    if travels && state.machines.enabled() {
        for peer in state.machines.store_read(|f| f.peers.clone()) {
            let said = known.machines.iter().find(|c| c.machine == peer.id);
            let has = said.and_then(|c| c.has.as_deref().filter(|_| c.silent.is_none()));
            let name = peer.display_name().to_string();
            if let Some(why) = why_not(state, &peer).or_else(|| refuses(&peer)) {
                no.push(why.trim_end_matches('.').to_string());
            } else if let Some(why) = needs.lacks(&peer.os, has) {
                no.push(format!("{name} {why}"));
            } else {
                can.push(Weighed {
                    room: has
                        .map_or(0, |h| room(h, what))
                        .saturating_sub(sent.to(&peer.id)),
                    place: Place::Peer {
                        id: peer.id.clone(),
                        name: name.clone(),
                    },
                    name,
                });
            }
        }
    }
    pick(can, needs).ok_or_else(|| none(needs, &no, travels))
}

/// The one with the most room, this computer when it has as much (it comes
/// first), and why.
fn pick(can: Vec<Weighed>, needs: &Needs) -> Option<Choice> {
    let most = can.iter().map(|c| c.room).max()?;
    let i = can.iter().position(|c| c.room == most)?;
    let is_here = |c: &Weighed| c.place == Place::Here;
    let here = can.iter().find(|c| is_here(c)).map(|c| c.room);
    let chosen = &can[i];
    let name = &chosen.name;
    let why = match (can.len(), here) {
        (1, _) if needs.has.is_empty() && needs.os.is_none() => {
            format!("{name} is the only computer that can take it now")
        }
        (1, _) => format!(
            "{name} is the only one that can take it now, as {}",
            needs.words()
        ),
        (_, Some(h)) if !is_here(chosen) => {
            format!("{name} has the most room now ({most} more fit there, {h} here)")
        }
        (_, Some(_)) => format!("{name} has as much room as any other now ({most} more fit)"),
        (_, None) => format!("{name} has the most room now ({most} more fit there)"),
    };
    Some(Choice {
        place: chosen.place.clone(),
        why,
    })
}

/// Why no computer can take it.
fn none(needs: &Needs, no: &[String], travels: bool) -> String {
    let each = match no.is_empty() {
        true => String::new(),
        false => format!(": {}", no.join("; ")),
    };
    let only = match travels {
        true => "",
        false => " Its folder is in no git repository, so it stays on this computer.",
    };
    format!(
        "No computer of yours can take it now{each}. It asks for {}.{only}",
        needs.words()
    )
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
    fn the_one_with_the_most_room_is_chosen_and_this_one_when_it_has_as_much() {
        let has = |cpus: usize, busy: f64, fits: usize, places: usize| {
            let v = json!({
                "hardware": { "cpus": cpus },
                "room": { "busy": busy, "fits": fits, "places": places },
            });
            serde_json::from_value::<Resources>(v).unwrap()
        };
        // Memory, idle processors, and for a role the limit on them.
        assert_eq!(room(&has(10, 20.0, 12, 3), What::Role), 3);
        assert_eq!(room(&has(10, 20.0, 12, 3), What::Work), 8);
        assert_eq!(room(&has(32, 50.0, 5, 9), What::Work), 5);
        assert_eq!(room(&Resources::default(), What::Role), 0);

        let one = |id: &str, room: usize| Weighed {
            place: match id {
                "" => Place::Here,
                id => Place::Peer {
                    id: id.into(),
                    name: id.to_uppercase(),
                },
            },
            name: if id.is_empty() {
                "Mac".into()
            } else {
                id.to_uppercase()
            },
            room,
        };
        let chosen = |can: Vec<Weighed>, asks: &str| {
            let c = pick(can, &needs(asks)).unwrap();
            (c.place.machine().unwrap_or("here").to_string(), c.why)
        };
        let (at, why) = chosen(vec![one("", 2), one("pc", 12), one("mini", 5)], "any");
        assert_eq!(at, "pc");
        assert_eq!(why, "PC has the most room now (12 more fit there, 2 here)");
        assert_eq!(chosen(vec![one("", 5), one("pc", 5)], "any").0, "here");
        let (at, why) = chosen(vec![one("pc", 0)], "has:docker");
        assert_eq!(at, "pc");
        assert_eq!(
            why,
            "PC is the only one that can take it now, as a computer with Docker"
        );
        assert_eq!(pick(Vec::new(), &needs("any")), None);
        let why = none(
            &needs("has:docker"),
            &["Mac has no Docker".into(), "PC is offline".into()],
            true,
        );
        assert_eq!(
            why,
            "No computer of yours can take it now: Mac has no Docker; PC is offline. It asks for \
             a computer with Docker."
        );
    }

    #[test]
    fn what_was_just_sent_there_counts() {
        let sent = Sent::default();
        sent.note("pc");
        sent.note("pc");
        assert_eq!((sent.to("pc"), sent.to("mini")), (2, 0));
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
