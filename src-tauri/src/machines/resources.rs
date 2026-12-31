//! What a computer has (docs/PLAN-TOGETHER.md, docs/MACHINES.md "What each
//! computer has"): its processors and memory and how much of them is free
//! now, the programs a run can use there, its ChatGPT, and how full each
//! Claude plan is.
//!
//! * **Names, versions and numbers only**: never a path, a file, the
//!   environment, an email or an account's id. It goes to this computer's own
//!   dashboard (`GET /api/host/resources`) and to a paired computer that may
//!   see its sessions, and is never written to disk.
//! * **The load** is the scheduler's own sample of every five seconds
//!   (`orchestration::host`); nothing is measured for a question.
//! * **The programs** ([`programs`]) are a fixed list looked for on the
//!   `PATH` a run has, asked for their versions once an hour — and only on a
//!   computer that is paired, or whose user looks.
//! * **ChatGPT and the plans** are what is known already: a question about
//!   this computer starts no Codex and reads no plan, but for ChatGPT's
//!   account when nothing was read of it for half an hour.

use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::grants::Grant;
use super::holds::{self, Shown};
use crate::chatgpt::routes::Standing;
use crate::claude::model::{PlanUsage, PlanWindow, SessionStatus};
use crate::orchestration::board::clock;
use crate::orchestration::host::GIB;
use crate::orchestration::{capacity, host, launcher};
use crate::server::auth::Authed;
use crate::server::context::ClientContext;
use crate::server::error::ApiResult;
use crate::state::AppState;

pub mod peers;
pub mod programs;

pub use programs::{Program, Programs};

/// The capability of a computer that says what it has.
pub const CAPABILITY: &str = "resources";
/// Where a paired one asks it.
pub const PEER_PATH: &str = "/peer/resources";

/// The dashboard's routes (merged into `/api` by `machines::routes`).
pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/host/resources", get(get_here))
        .route("/machines/resources", get(get_all))
}

/// The paired computers' (merged into the peer router).
pub fn peer_router() -> Router<AppState> {
    Router::new().route(PEER_PATH, get(peer_get))
}

/// `GET /api/host/resources`: [`Resources`] of this computer.
async fn get_here(Authed(_): Authed, State(state): State<AppState>) -> Json<Resources> {
    Json(here(&state).await)
}

/// `GET /api/machines/resources`: every computer's, as each said within the
/// last twenty seconds or says now.
async fn get_all(Authed(_): Authed, State(state): State<AppState>) -> Json<peers::Computers> {
    Json(peers::all(&state, peers::FRESH).await)
}

/// `GET /peer/resources`: this computer's, for a paired one that may see its
/// sessions, while Machines is on here.
async fn peer_get(ctx: ClientContext, State(state): State<AppState>) -> ApiResult<Json<Resources>> {
    super::serving(&state)?;
    let from = super::routes::granted(&state, &ctx, Grant::View)?;
    // (What a third computer's sessions do is not this one's to say.)
    let held = holds::taken_here(&state, Some(&from));
    let here = here(&state).await;
    Ok(Json(Resources { held, ..here }))
}

/// A computer as others see it. Read tolerantly: another version may say
/// more, or less.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Resources {
    /// Epoch ms by that computer's clock.
    pub at: i64,
    pub hardware: Hardware,
    pub room: Room,
    /// What of the known list is there; none while they are looked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub programs: Option<Vec<Program>>,
    pub chatgpt: ChatGptThere,
    /// Its Claude sign-ins, the Default first.
    pub claude: Vec<ClaudeThere>,
    /// What one session uses alone there now.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<Shown>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hardware {
    /// Logical processors.
    pub cpus: usize,
    /// `arm64`, `x86_64`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub arch: String,
    /// Bytes; 0 before the first sample.
    pub memory: u64,
}

/// What of it is free now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Room {
    /// Memory a new process can get without swapping, in bytes.
    pub free_memory: u64,
    /// Percent of its processors in use over the last half minute.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<f64>,
    /// Bytes free on the disk Mother Claude keeps its work folders on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_disk: Option<u64>,
    /// Sessions open there, and those of them that work.
    pub sessions: usize,
    pub working: usize,
    /// How many more sessions fit there now, by its memory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fits: Option<usize>,
    /// How many more roles of teams start there now: by its memory, and its
    /// user's limit on them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub places: Option<usize>,
}

/// ChatGPT on a computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatGptThere {
    /// [`Standing`] in its own words (`ready`, `off`, `missing`, …); empty
    /// from a computer that does not say.
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The plan makes pictures.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub images: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<PlanWindow>,
    /// The plan is used up for now, until the window that is full resets: that
    /// hour (epoch ms), when OpenAI says it (an older Mother Claude does not).
    pub used_up: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used_up_until: Option<i64>,
    /// The models whose own limit is reached, whatever the plan's says.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub used_up_models: Vec<ModelUsedUp>,
}

/// A model of ChatGPT's whose own limit is reached.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelUsedUp {
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
}

impl ChatGptThere {
    /// Turned on, signed in and answering.
    pub fn is_ready(&self) -> bool {
        self.state == "ready"
    }
}

/// A Claude sign-in on a computer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClaudeThere {
    /// The name its user gave the account.
    pub account: String,
    /// How full its plan is, as last read; empty when nothing is known.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub windows: Vec<PlanWindow>,
    /// Epoch ms of that reading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
}

impl Resources {
    /// As another computer sent it, kept to a sensible size and to what can
    /// be shown.
    fn tidy(mut self) -> Self {
        let short = |s: &mut String, max: usize| {
            *s = s.chars().filter(|c| !c.is_control()).take(max).collect();
        };
        let plain = |w: &mut Vec<PlanWindow>| {
            w.truncate(12);
            for w in w.iter_mut() {
                short(&mut w.key, 60);
                short(&mut w.label, 60);
            }
        };
        short(&mut self.hardware.arch, 20);
        self.room.busy = self.room.busy.map(|b| b.clamp(0.0, 100.0));
        if let Some(programs) = &mut self.programs {
            programs.truncate(100);
            for p in programs {
                short(&mut p.name, 40);
                short(&mut p.label, 40);
                p.version.iter_mut().for_each(|v| short(v, 40));
            }
        }
        short(&mut self.chatgpt.state, 20);
        self.chatgpt.plan.iter_mut().for_each(|p| short(p, 40));
        plain(&mut self.chatgpt.windows);
        self.chatgpt.used_up_models.truncate(12);
        for m in &mut self.chatgpt.used_up_models {
            short(&mut m.model, 80);
        }
        self.claude.truncate(40);
        for c in &mut self.claude {
            short(&mut c.account, 80);
            plain(&mut c.windows);
        }
        self.held.truncate(40);
        self.held = self.held.into_iter().map(Shown::tidy).collect();
        self
    }

    /// The short form a session reads (`machine_list`): gigabytes and
    /// percent, a program's version by its name.
    pub fn for_session(&self) -> Value {
        let gb = |bytes: u64| (bytes as f64 / GIB as f64 * 10.0).round() / 10.0;
        let used = |windows: &[PlanWindow]| {
            let used = windows
                .iter()
                .map(|w| (w.key.clone(), json!(w.pct.round() as i64)));
            Value::Object(used.collect())
        };
        let programs = self.programs.as_ref().map(|programs| {
            let said = programs.iter().map(|p| {
                let version = p.version.as_deref().unwrap_or("installed");
                let said = match p.running {
                    Some(false) => json!(format!("{version}, its engine is not running")),
                    _ => json!(version),
                };
                (p.name.clone(), said)
            });
            Value::Object(said.collect())
        });
        let measured = self.hardware.memory > 0;
        let held = self.held.iter().map(|h| {
            json!({
                "name": h.name,
                "by": h.by,
                "on": h.on,
                "until": clock(h.until),
                "note": h.note,
            })
        });
        let held: Vec<Value> = held.collect();
        let mut said = json!({
            "processors": self.hardware.cpus,
            "processorKind": self.hardware.arch,
            "processorsBusyPercent": self.room.busy.map(f64::round),
            "memoryGb": measured.then(|| gb(self.hardware.memory)),
            "freeMemoryGb": measured.then(|| gb(self.room.free_memory)),
            "freeDiskGb": self.room.free_disk.map(gb),
            "sessionsOpen": self.room.sessions,
            "sessionsWorking": self.room.working,
            "moreSessionsThatFit": self.room.fits,
            "programs": programs,
            "chatgpt": {
                "state": self.chatgpt.state,
                "plan": self.chatgpt.plan,
                "makesPictures": self.chatgpt.images,
                "usedPercent": used(&self.chatgpt.windows),
                "usedUp": self.chatgpt.used_up,
                "usedUpUntil": self.chatgpt.used_up_until.map(clock),
            },
            "claude": self
                .claude
                .iter()
                .map(|c| json!({ "account": c.account, "usedPercent": used(&c.windows) }))
                .collect::<Vec<_>>(),
        });
        if !held.is_empty() {
            said["held"] = json!(held);
        }
        said
    }

    /// Whether the same can be done there as with `other`: what is on it and
    /// answers, however busy it is.
    fn can_do_the_same(&self, other: &Self) -> bool {
        let chatgpt = |c: &ChatGptThere| {
            let models = c.used_up_models.iter().map(|m| m.model.clone());
            let models: Vec<String> = models.collect();
            (c.state.clone(), c.images, c.used_up, models)
        };
        self.programs == other.programs && chatgpt(&self.chatgpt) == chatgpt(&other.chatgpt)
    }
}

/// The standing in the word the API uses for it.
fn word(standing: Standing) -> String {
    serde_json::to_value(standing)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn windows_of(usage: &PlanUsage) -> Vec<PlanWindow> {
    match usage.available {
        true => usage.windows.clone(),
        false => Vec::new(),
    }
}

/// This computer, as it is now.
pub async fn here(state: &AppState) -> Resources {
    let sample = state.scheduler.host.last();
    let limits = state.scheduler.limits();
    let (sessions, working) = {
        let snap = state.snapshot.read().await;
        let open = |s: SessionStatus| {
            !matches!(
                s,
                SessionStatus::Ended | SessionStatus::Failed | SessionStatus::Stopped
            )
        };
        snap.sessions
            .iter()
            .filter(|s| open(s.status))
            .fold((0, 0), |(all, busy), s| {
                (
                    all + 1,
                    busy + usize::from(s.status == SessionStatus::Working),
                )
            })
    };
    let fits = capacity::memory_facts(&sample, &limits)
        .map(|m| host::headroom(m.available, m.reserve, m.estimate).min(host::HARDWARE_CAP_MAX));
    let roles = launcher::running_workers(state).await;
    let workers = roles.iter().filter(|w| !w.lead).count();
    let places = fits.map(|n| n.min(limits.user_cap.saturating_sub(workers)));
    let disk = state.auth.config_dir.clone();
    let free_disk = match disk {
        Some(dir) => tokio::task::spawn_blocking(move || super::setup::checks::free_space(&dir))
            .await
            .ok()
            .flatten(),
        None => None,
    };
    let chatgpt = {
        let v = crate::chatgpt::routes::known(state).await;
        ChatGptThere {
            state: word(v.state),
            plan: v.account.and_then(|a| a.plan),
            images: v.images,
            windows: v.usage.as_ref().map(windows_of).unwrap_or_default(),
            used_up: v.used_up,
            used_up_until: v.used_up_until,
            used_up_models: state.chatgpt.account.models_used_up(),
        }
    };
    let claude = state
        .accounts
        .accounts()
        .into_iter()
        .map(|a| {
            let usage = crate::claude::usage::current_for(state, &a.id);
            ClaudeThere {
                account: a.name,
                windows: windows_of(&usage),
                read_at: usage.stream_at.max(usage.fetched_at),
            }
        })
        .collect();
    let now = Resources {
        at: chrono::Utc::now().timestamp_millis(),
        hardware: Hardware {
            cpus: sample.cpus,
            arch: arch().to_string(),
            memory: sample.total_memory,
        },
        room: Room {
            free_memory: sample.available_memory,
            busy: sample.busy,
            free_disk,
            sessions,
            working,
            fits,
            places,
        },
        programs: state.machines.resources.programs(state).await,
        chatgpt,
        claude,
        held: holds::taken_here(state, None),
    };
    let kept = &state.machines.resources.here;
    *kept.write().unwrap_or_else(|p| p.into_inner()) = Some(Arc::new(now.clone()));
    now
}

/// The processor's kind, in the name people use for it.
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    }
}

/// What this computer keeps in memory about itself and the paired ones.
#[derive(Debug, Default)]
pub struct Inventory {
    programs: Programs,
    /// The paired ones' last answers.
    pub peers: peers::Peers,
    /// This computer's, as last read.
    here: std::sync::RwLock<Option<Arc<Resources>>>,
}

impl Inventory {
    /// From now on, look for programs for real (the app, at startup).
    pub fn enable_for_real(&self) {
        self.programs.enable_for_real();
    }

    /// Say these are the programs here (tests).
    #[doc(hidden)]
    pub fn use_programs(&self, programs: Vec<Program>) {
        self.programs.use_these(programs);
    }

    /// Look for the programs here in the background when that was never done,
    /// or is an hour ago.
    pub fn look_if_old(&self, state: &AppState) {
        self.programs.look_if_old(state);
    }

    /// Look for one of them now, whatever was known of it: somebody says they
    /// just installed it.
    pub async fn look_again(&self, program: &str) {
        self.programs.look_again(program).await;
    }

    /// What this computer has, as it was last read ([`here`]); none before
    /// the first time. For somebody who waits for nothing.
    pub fn last_here(&self) -> Option<Arc<Resources>> {
        self.here.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The programs here, as last looked for; none before the first look.
    pub async fn programs(&self, state: &AppState) -> Option<Vec<Program>> {
        self.programs.known(state).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_version_is_read_as_far_as_it_goes() {
        let r: Resources = serde_json::from_value(json!({
            "at": 5, "hardware": { "cpus": 8, "gpus": ["x"] },
            "room": { "freeMemory": 10 }, "chatgpt": { "state": "resting" },
            "claude": [{ "account": "Default" }], "robots": 3,
        }))
        .unwrap();
        assert_eq!((r.hardware.cpus, r.room.free_memory), (8, 10));
        assert!(!r.chatgpt.is_ready());
        assert_eq!(r.claude[0].account, "Default");
        assert_eq!(r.programs, None);
        assert_eq!(
            serde_json::from_value::<Resources>(json!({})).unwrap(),
            Resources::default()
        );
    }

    #[test]
    fn what_another_computer_sent_is_kept_to_a_sensible_size() {
        let window = json!({ "key": "k", "label": "five\nhours", "pct": 3.0 });
        let r: Resources = serde_json::from_value(json!({
            "room": { "busy": 700.0 },
            "programs": vec![json!({ "name": "x".repeat(300), "version": "1\u{1b}[31m" }); 500],
            "claude": [{ "account": "A".repeat(500), "windows": vec![window; 40] }],
            "held": vec![json!({ "name": "s\nx".repeat(100), "until": 5 }); 90],
        }))
        .unwrap();
        let r = r.tidy();
        assert_eq!(r.room.busy, Some(100.0));
        let programs = r.programs.unwrap();
        assert_eq!((programs.len(), programs[0].name.len()), (100, 40));
        assert_eq!(programs[0].version.as_deref(), Some("1[31m"));
        assert_eq!(
            (r.claude[0].account.len(), r.claude[0].windows.len()),
            (80, 12)
        );
        assert_eq!(r.claude[0].windows[0].label, "fivehours");
        assert_eq!((r.held.len(), r.held[0].name.len()), (40, 80));
        assert!(!r.held[0].name.contains('\n'));
    }

    #[test]
    fn a_session_reads_it_in_gigabytes_and_percent() {
        let program = |name: &str, version: Option<&str>, running| Program {
            name: name.into(),
            version: version.map(Into::into),
            running,
            ..Default::default()
        };
        let r = Resources {
            hardware: Hardware {
                cpus: 12,
                memory: 64 * GIB,
                ..Default::default()
            },
            room: Room {
                free_memory: 41 * GIB + GIB / 4,
                busy: Some(6.6),
                ..Default::default()
            },
            programs: Some(vec![
                program("git", Some("2.54.0"), None),
                program("docker", Some("29.1"), Some(false)),
                program("adb", None, None),
            ]),
            claude: vec![ClaudeThere {
                account: "Work".into(),
                windows: vec![PlanWindow {
                    key: "five_hour".into(),
                    pct: 42.4,
                    ..Default::default()
                }],
                read_at: None,
            }],
            ..Default::default()
        };
        let v = r.for_session();
        assert_eq!(
            (&v["memoryGb"], &v["freeMemoryGb"]),
            (&json!(64.0), &json!(41.3))
        );
        assert_eq!(v["processorsBusyPercent"], 7.0);
        assert_eq!(
            v["programs"],
            json!({ "git": "2.54.0", "docker": "29.1, its engine is not running", "adb": "installed" })
        );
        assert_eq!(
            v["claude"],
            json!([{ "account": "Work", "usedPercent": { "five_hour": 42 } }])
        );
        assert!(v.get("held").is_none(), "nothing is taken there");
        let taken = Resources {
            held: vec![Shown {
                name: "test server".into(),
                by: "shop/tester".into(),
                until: 1_700_000_000_000,
                ..Default::default()
            }],
            ..r
        };
        let v = taken.for_session();
        assert_eq!(v["held"][0]["by"], "shop/tester", "{v}");
        assert!(v["held"][0]["until"].is_string(), "a time as people say it");
        // Nothing measured: nothing claimed.
        let v = Resources::default().for_session();
        assert_eq!(
            (&v["freeMemoryGb"], &v["programs"]),
            (&Value::Null, &Value::Null)
        );
    }

    #[test]
    fn a_computer_that_is_busier_can_still_do_the_same() {
        let with = |state: &str, free| Resources {
            chatgpt: ChatGptThere {
                state: state.into(),
                ..Default::default()
            },
            room: Room {
                free_memory: free,
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(with("ready", 1).can_do_the_same(&with("ready", 9)));
        assert!(!with("ready", 1).can_do_the_same(&with("signedOut", 1)));
    }

    #[test]
    fn a_standing_is_said_in_its_own_word() {
        assert_eq!(word(Standing::Ready), "ready");
        assert_eq!(word(Standing::SignedOut), "signedOut");
    }
}
