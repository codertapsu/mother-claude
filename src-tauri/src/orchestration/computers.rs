//! The computers a team's checks run on (docs/TEAMS.md "Checks on other
//! computers"). A check of the template may name one (`Check::machine`): a
//! paired computer, a system (`os:windows`), or what it must have
//! (`has:docker`: `machines::choice`). Which computer that is, is
//! settled when the team is started, resumed or changed — this computer
//! when it is one the check names, else the paired one, asked for when
//! several match — kept on the team ([`CheckComputer`]) and confirmed with
//! the commands ([`commands_sha256`]): nobody is asked again at each run.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::templates::{Check, Template};
use crate::machines::choice::Needs;
use crate::machines::resources::peers;
use crate::machines::work::roles::{self, Candidate, MachineSpec};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The computer a check that names one runs on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CheckComputer {
    /// The paired computer's id; absent: this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// Its name when it was settled.
    pub name: String,
    /// What the check asked for then, when that was what a computer must
    /// have (`has:docker`): it keeps this one only while it asks the same.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asked: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Where each check that names a computer runs, by the check's id.
pub type CheckComputers = BTreeMap<String, CheckComputer>;

/// This computer, as [`pick`] reads it.
#[derive(Debug, Clone, Default)]
struct This {
    id: Option<String>,
    name: String,
    os: String,
}

/// Whether the paired computer of that id (`None`: this one) has what a
/// check asks for.
type Has<'a> = &'a dyn Fn(&Needs, Option<&str>) -> bool;

/// Why no computer was settled for a check.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unsettled {
    /// Nothing here is what it names.
    None,
    /// Several are: which one is the person's to say.
    Several(Vec<Candidate>),
    /// The one asked for is not paired, or not what the check names.
    Mismatch(String),
}

/// The computer a check that names `spec` runs on: the one `asked` for (a
/// paired computer's id or name, or this one's), else the one it had
/// (`before`) while it still is what the check names, else this computer
/// when it is, else the one paired computer that is.
fn pick(
    spec: &MachineSpec,
    asked: Option<&str>,
    before: Option<&CheckComputer>,
    this: &This,
    paired: &[Candidate],
    has: Has<'_>,
) -> Result<CheckComputer, Unsettled> {
    let named = |c: &Candidate, n: &str| {
        c.id == n || c.display.eq_ignore_ascii_case(n) || c.name.eq_ignore_ascii_case(n)
    };
    let is_this = |n: &str| this.id.as_deref() == Some(n) || this.name.eq_ignore_ascii_case(n);
    let here = match spec {
        MachineSpec::Os(os) => *os == this.os,
        MachineSpec::Named(n) => is_this(n),
        MachineSpec::Open(needs) => has(needs, None),
    };
    let fits: Vec<&Candidate> = match spec {
        MachineSpec::Os(os) => paired.iter().filter(|c| c.os == *os).collect(),
        MachineSpec::Open(needs) => paired.iter().filter(|c| has(needs, Some(&c.id))).collect(),
        MachineSpec::Named(_) if here => Vec::new(),
        // One computer has that id; names may be shared.
        MachineSpec::Named(n) => match paired.iter().find(|c| c.id == *n) {
            Some(c) => vec![c],
            None => paired.iter().filter(|c| named(c, n)).collect(),
        },
    };
    let settled = pick_one(spec, asked, before, this, here, &fits, paired);
    let words = match spec {
        MachineSpec::Open(needs) => needs.words(),
        _ => String::new(),
    };
    settled.map(|c| CheckComputer { asked: words, ..c })
}

/// [`pick`], once it is known whether this computer is what the check names
/// (`here`) and which paired ones are (`fits`).
fn pick_one(
    spec: &MachineSpec,
    asked: Option<&str>,
    before: Option<&CheckComputer>,
    this: &This,
    here: bool,
    fits: &[&Candidate],
    paired: &[Candidate],
) -> Result<CheckComputer, Unsettled> {
    let named = |c: &Candidate, n: &str| {
        c.id == n || c.display.eq_ignore_ascii_case(n) || c.name.eq_ignore_ascii_case(n)
    };
    let is_this = |n: &str| this.id.as_deref() == Some(n) || this.name.eq_ignore_ascii_case(n);
    let this_one = || CheckComputer {
        name: this.name.clone(),
        ..Default::default()
    };
    let that = |c: &Candidate| CheckComputer {
        machine: Some(c.id.clone()),
        name: c.display.clone(),
        ..Default::default()
    };
    if let Some(a) = asked.map(str::trim).filter(|a| !a.is_empty()) {
        return match fits.iter().find(|c| named(c, a)) {
            Some(c) => Ok(that(c)),
            None if here && is_this(a) => Ok(this_one()),
            None => Err(Unsettled::Mismatch(a.to_string())),
        };
    }
    if let Some(b) = before {
        // One that asked for what a computer has keeps the one that was
        // confirmed with it, whatever that says of itself just now — while
        // it asks the same.
        let open = match spec {
            MachineSpec::Open(needs) => b.asked.is_empty() || b.asked == needs.words(),
            _ => false,
        };
        match &b.machine {
            None if here || open => return Ok(this_one()),
            Some(m) => {
                let mut all = paired.iter().filter(|c| open || fits.contains(c));
                if let Some(c) = all.find(|c| c.id == *m) {
                    return Ok(that(c));
                }
            }
            None => {}
        }
    }
    if here {
        return Ok(this_one());
    }
    match fits {
        [] => Err(Unsettled::None),
        [one] => Ok(that(one)),
        many => Err(Unsettled::Several(many.iter().copied().cloned().collect())),
    }
}

/// What a check names, in words: "a Windows computer", "DESKTOP-PC".
fn wanted(spec: &MachineSpec) -> String {
    match spec {
        MachineSpec::Os(os) => format!("a {} computer", roles::os_label(os)),
        MachineSpec::Named(n) => n.clone(),
        MachineSpec::Open(needs) => needs.words(),
    }
}

/// How a refusal names a check: its title, else its id.
fn called(c: &Check) -> &str {
    match c.title.trim() {
        "" => &c.id,
        t => t,
    }
}

/// This computer.
fn this(state: &AppState) -> This {
    This {
        id: crate::machines::self_id(state),
        name: crate::machines::this_name(state),
        os: crate::machines::protocol::this_os().to_string(),
    }
}

/// Whether a computer has what a check asks for, as it said last (`None`:
/// this one).
fn has(state: &AppState, paired: &[Candidate], needs: &Needs, machine: Option<&str>) -> bool {
    let known = &state.machines.resources;
    let lacks = match machine {
        None => needs.lacks(
            crate::machines::protocol::this_os(),
            known.last_here().as_deref(),
        ),
        Some(id) => {
            let said = known.peers.last(id);
            let os = paired.iter().find(|c| c.id == id).map_or("", |c| &c.os);
            needs.lacks(os, said.as_ref().map(|h| &*h.what))
        }
    };
    lacks.is_none()
}

/// Why a check that names `spec` could not be settled now: nothing here is
/// what it names (a template-time warning; several is the start's to ask).
pub fn warning(state: &AppState, spec: &str) -> Option<String> {
    let spec = roles::parse_spec(spec)?;
    if let MachineSpec::Open(needs) = &spec {
        return crate::machines::choice::warning(state, needs);
    }
    let paired = roles::candidates(state);
    let here = this(state);
    match pick(&spec, None, None, &here, &paired, &|_, _| false) {
        Err(Unsettled::None) => Some(format!(
            "It runs on {}, and none is paired with this computer: pair it in Computers, or \
             change its computer.",
            wanted(&spec)
        )),
        _ => None,
    }
}

/// Settle where the checks of `template` that name a computer run: as
/// `asked` (by check id), else as `before`, else as it follows from what is
/// paired. `422 machine_unknown` when nothing paired is what a check names,
/// `409 choose_computer {check, computers}` when several are, `422
/// machine_mismatch` when the one asked for is not, `422 check_unknown` for
/// a check that is not there or names none.
pub async fn settle(
    state: &AppState,
    template: &Template,
    asked: &BTreeMap<String, String>,
    before: &CheckComputers,
) -> ApiResult<CheckComputers> {
    let checks = template.checks();
    let naming: Vec<(&Check, MachineSpec)> = checks
        .iter()
        .filter_map(|c| Some((c, roles::parse_spec(c.machine_spec()?)?)))
        .collect();
    if let Some(id) = asked
        .keys()
        .find(|id| !naming.iter().any(|(c, _)| c.id == **id))
    {
        return Err(ApiError::unprocessable(
            "check_unknown",
            format!("No check {id:?} of this team names a computer."),
        )
        .with("check", id.clone()));
    }
    if naming.is_empty() {
        return Ok(CheckComputers::new());
    }
    // What each computer has, as it says now.
    if naming
        .iter()
        .any(|(_, s)| matches!(s, MachineSpec::Open(_)))
    {
        peers::all(state, peers::FRESH).await;
    }
    let this = this(state);
    let paired = roles::candidates(state);
    let mut out = CheckComputers::new();
    for (c, spec) in &naming {
        let ask = asked.get(&c.id).map(String::as_str);
        let has = |needs: &Needs, machine: Option<&str>| has(state, &paired, needs, machine);
        let got = pick(spec, ask, before.get(&c.id), &this, &paired, &has);
        let (what, name) = (wanted(spec), called(c));
        let settled = got.map_err(|why| match why {
            Unsettled::None if matches!(spec, MachineSpec::Open(_)) => ApiError::unprocessable(
                "machine_unknown",
                format!(
                    "The check {name} asks for {what}, and none of your computers is known to be \
                     one now: change the check's computer, or see in Computers what each has."
                ),
            ),
            Unsettled::None => ApiError::unprocessable(
                "machine_unknown",
                format!(
                    "The check {name} runs on {what}, and none is paired with this computer: \
                     pair it in Computers, or change the check's computer."
                ),
            ),
            Unsettled::Several(of) => ApiError::conflict(
                "choose_computer",
                format!(
                    "The check {name} runs on {what}, and you have several: {}. Say which.",
                    of.iter()
                        .map(|c| c.display.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )
            .with(
                "computers",
                json!(of
                    .iter()
                    .map(|c| json!({ "id": c.id, "name": c.display, "online": c.online }))
                    .collect::<Vec<_>>()),
            ),
            Unsettled::Mismatch(a) => ApiError::unprocessable(
                "machine_mismatch",
                format!(
                    "The check {name} runs on {what}: {a} is not one paired with this computer."
                ),
            ),
        });
        out.insert(
            c.id.clone(),
            settled.map_err(|e| e.with("check", c.id.clone()))?,
        );
    }
    Ok(out)
}

/// One command as a person confirms it once a check of the team names a
/// computer, or files it brings back.
#[derive(Serialize)]
struct Confirmed<'a> {
    cmd: &'a str,
    /// The paired computer it runs on (its id); `None`: this one.
    machine: Option<&'a str>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    files: &'a [String],
}

/// The SHA-256 of what a person confirms that Mother Claude runs for a team
/// (`Team::gate_sha256`): of the commands alone, as it always was
/// ([`Template::checks_sha256`]), until a check names a computer or files
/// it brings back — then of each command with its computer and its files,
/// so a Mother Claude from before that reads commands nobody confirmed and
/// runs none of them here. `None`: there are none.
pub fn commands_sha256(template: &Template, computers: &CheckComputers) -> Option<String> {
    let checks = template.checks();
    let plain = |c: &Check| c.machine_spec().is_none() && c.artifacts.is_empty();
    if checks.iter().all(plain) {
        return template.checks_sha256();
    }
    let list: Vec<Confirmed> = checks
        .iter()
        .map(|c| Confirmed {
            cmd: &c.cmd,
            machine: match (c.machine_spec(), computers.get(&c.id)) {
                (None, _) => None,
                (Some(_), Some(x)) => x.machine.as_deref(),
                // Settled nowhere: never what somebody confirmed.
                (Some(_), None) => Some("unsettled"),
            },
            files: &c.artifacts,
        })
        .collect();
    let text = serde_json::to_string(&list).unwrap_or_default();
    Some(crate::claude::secrets::sha256_hex(text.as_bytes()))
}

/// Where a check runs, as the Teams page shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckPlace {
    pub check: String,
    /// The paired computer's id; absent: this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    pub name: String,
    /// Why nothing can run there now (it is offline, it has not given this
    /// computer its Run permission, …).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not: Option<String>,
}

/// Why nothing can run on the paired computer `machine` (called `name` when
/// it was settled) now; `None`: it can.
pub fn why_not(state: &AppState, machine: &str, name: &str) -> Option<String> {
    match state.machines.store_read(|f| f.peer(machine).cloned()) {
        Some(peer) => crate::machines::work::source::why_not(state, &peer),
        None => Some(format!("{name} is no longer paired with this computer.")),
    }
}

/// Why the paired computer `machine` cannot send back the files a check
/// names (its Mother Claude is from before that); `None`: it can.
pub fn no_files_from(state: &AppState, machine: &str) -> Option<String> {
    let peer = state.machines.store_read(|f| f.peer(machine).cloned())?;
    let finds = |c: &String| c == crate::machines::work::files::CAPABILITY;
    (!peer.capabilities.iter().any(finds)).then(|| {
        let name = peer.display_name();
        format!("{name} cannot send files back yet: update Mother Claude there.")
    })
}

/// Where the checks that name a computer run, in the template's order.
pub fn places(
    state: &AppState,
    template: &Template,
    computers: &CheckComputers,
) -> Vec<CheckPlace> {
    template
        .checks()
        .iter()
        .filter_map(|c| {
            let x = computers
                .get(&c.id)
                .filter(|_| c.machine_spec().is_some())?;
            Some(CheckPlace {
                check: c.id.clone(),
                machine: x.machine.clone(),
                name: match &x.machine {
                    Some(m) if state.machines.store_read(|f| f.peer(m).is_some()) => {
                        crate::machines::peer_name(state, m)
                    }
                    _ => x.name.clone(),
                },
                why_not: x.machine.as_deref().and_then(|m| {
                    why_not(state, m, &x.name).or_else(|| match c.artifacts.is_empty() {
                        true => None,
                        false => no_files_from(state, m),
                    })
                }),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(id: &str, name: &str, os: &str) -> Candidate {
        Candidate {
            id: id.into(),
            name: name.into(),
            display: name.into(),
            os: os.into(),
            online: false,
            may_run: false,
        }
    }

    fn mac() -> This {
        This {
            id: Some("m0".into()),
            name: "MacBook".into(),
            os: "macos".into(),
        }
    }

    fn settled(spec: &str, asked: Option<&str>, before: Option<&CheckComputer>) -> String {
        let paired = [
            computer("m1", "DESKTOP-PC", "windows"),
            computer("m2", "Laptop", "windows"),
            computer("m3", "Mac mini", "macos"),
            computer("m4", "Server", "linux"),
        ];
        let spec = roles::parse_spec(spec).unwrap();
        // The Mac has Xcode, both PCs have Docker, the server FFmpeg.
        let has = |needs: &Needs, machine: Option<&str>| {
            let there: &[&str] = match machine {
                None => &["xcode"],
                Some("m1" | "m2") => &["docker"],
                Some("m4") => &["ffmpeg"],
                Some(_) => &[],
            };
            needs.has.iter().all(|n| there.contains(&n.as_str()))
        };
        match pick(&spec, asked, before, &mac(), &paired, &has) {
            Ok(c) => format!("{} {}", c.machine.as_deref().unwrap_or("here"), c.name),
            Err(Unsettled::None) => "none".into(),
            Err(Unsettled::Several(of)) => format!("several {}", of.len()),
            Err(Unsettled::Mismatch(a)) => format!("not {a}"),
        }
    }

    #[test]
    fn a_check_runs_here_when_it_may_else_on_the_paired_computer_it_names() {
        // One of that system, off or not: a check waits for it.
        assert_eq!(settled("os:linux", None, None), "m4 Server");
        assert_eq!(settled("desktop-pc", None, None), "m1 DESKTOP-PC");
        assert_eq!(settled("m2", None, None), "m2 Laptop");
        // This computer is a Mac: a check for macOS runs here, unless the
        // other Mac was asked for — which it then keeps.
        assert_eq!(settled("os:macos", None, None), "here MacBook");
        assert_eq!(settled("macbook", None, None), "here MacBook");
        assert_eq!(settled("os:macos", Some("Mac mini"), None), "m3 Mac mini");
        let mini = CheckComputer {
            machine: Some("m3".into()),
            name: "Mac mini".into(),
            ..Default::default()
        };
        assert_eq!(settled("os:macos", None, Some(&mini)), "m3 Mac mini");
        assert_eq!(
            settled("os:macos", Some("MacBook"), Some(&mini)),
            "here MacBook"
        );
        // Several: the person says which, once.
        assert_eq!(settled("os:windows", None, None), "several 2");
        assert_eq!(settled("os:windows", Some("m2"), None), "m2 Laptop");
        // What it had is no longer what it names, or no longer paired.
        assert_eq!(settled("os:windows", None, Some(&mini)), "several 2");
        assert_eq!(settled("os:freebsd", None, Some(&mini)), "none");
        assert_eq!(settled("Old PC", None, None), "none");
        // By what it must have: here when this computer has it, else there.
        assert_eq!(settled("any", None, None), "here MacBook");
        assert_eq!(settled("has:xcode", None, None), "here MacBook");
        assert_eq!(settled("has:ffmpeg", None, None), "m4 Server");
        assert_eq!(settled("has:docker", None, None), "several 2");
        assert_eq!(settled("has:docker", Some("Laptop"), None), "m2 Laptop");
        assert_eq!(settled("has:docker has:xcode", None, None), "none");
        assert_eq!(settled("has:docker", None, Some(&mini)), "m3 Mac mini");
        // The one it had is kept while it is what the check asks for now.
        let docker = CheckComputer {
            machine: Some("m2".into()),
            name: "Laptop".into(),
            asked: "a computer with Docker".into(),
            ..Default::default()
        };
        assert_eq!(settled("has:docker", None, Some(&docker)), "m2 Laptop");
        assert_eq!(settled("has:ffmpeg", None, Some(&docker)), "m4 Server");
        assert_eq!(settled("has:xcode", None, Some(&docker)), "here MacBook");
        assert_eq!(settled("any", None, Some(&docker)), "m2 Laptop");
        // One that is not what the check names is never taken for it.
        assert_eq!(settled("os:windows", Some("Server"), None), "not Server");
        assert_eq!(settled("os:windows", Some("MacBook"), None), "not MacBook");
    }

    #[test]
    fn what_is_confirmed_names_the_computers_once_a_check_does() {
        let mut t = Template::default();
        t.integration.gate = Some("npm test".into());
        t.integration.checks = vec![Check {
            id: "windows".into(),
            cmd: "npm test".into(),
            ..Default::default()
        }];
        let none = CheckComputers::new();
        assert_eq!(commands_sha256(&t, &none), t.checks_sha256());
        t.integration.checks[0].machine = Some("os:windows".into());
        let on = |machine: Option<&str>| {
            let c = CheckComputer {
                machine: machine.map(str::to_string),
                name: "PC".into(),
                ..Default::default()
            };
            commands_sha256(&t, &CheckComputers::from([("windows".into(), c)])).unwrap()
        };
        // An older version reads another list, and runs none of it here.
        assert_ne!(Some(on(Some("m1"))), t.checks_sha256());
        assert_ne!(Some(on(None)), t.checks_sha256());
        // Another computer, or none settled, is not what was confirmed.
        assert_ne!(on(Some("m1")), on(Some("m2")));
        assert_ne!(on(Some("m1")), on(None));
        assert_ne!(commands_sha256(&t, &none).unwrap(), on(None));
        assert_eq!(on(Some("m1")), on(Some("m1")));
        assert_eq!(commands_sha256(&Template::default(), &none), None);
    }

    #[test]
    fn what_is_confirmed_names_the_files_a_check_brings_back() {
        let mut t = Template::default();
        let none = CheckComputers::new();
        let with = |files: &[&str]| Check {
            id: "mac".into(),
            cmd: "make dmg".into(),
            whole: true,
            artifacts: files.iter().map(|f| f.to_string()).collect(),
            ..Default::default()
        };
        t.integration.checks = vec![with(&[])];
        assert_eq!(commands_sha256(&t, &none), t.checks_sha256());
        t.integration.checks = vec![with(&["dist/*.dmg"])];
        let dmg = commands_sha256(&t, &none);
        assert_ne!(dmg, t.checks_sha256(), "unknown to an older version");
        t.integration.checks = vec![with(&["dist/*"])];
        assert_ne!(commands_sha256(&t, &none), dmg);
    }
}
