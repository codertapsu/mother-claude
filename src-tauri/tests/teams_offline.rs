//! Whole teams with the REAL Claude Code, offline and free (docs/TEAMS.md):
//! Mother Claude's own server with everything the app starts, the roles real
//! `claude` processes, and a pretend model on this computer that plays each
//! role from what the team's tools and Mother Claude really say. Two teams work
//! at once from their brief to done, every role without permission prompts and
//! *Never ask* on: one whose roles have worktrees, whose lead merges their
//! work, and a campaign's, whose roles share the folder.
//!
//! `#[ignore]`d: it needs `claude` installed, though no sign-in and no token — a
//! made-up key, a home and a config directory of its own, and no address but
//! this computer's. It starts some fifteen sessions for a few seconds:
//! `cargo test --manifest-path src-tauri/Cargo.toml --test teams_offline -- --ignored --nocapture`
//! (`MC_OFFLINE_LOG=<file>`: what each role was told and did).

// Tests start their programs directly; the app's own code goes through
// `proc`, which keeps console windows from flashing up on Windows.
#![allow(clippy::disallowed_methods)]

#[path = "support/kept.rs"]
mod kept;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use mother_claude_lib::claude::paths::canonical_or_given;
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server::{self, auth::Auth};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use regex::Regex;
use serde_json::{json, Value};

// ─────────────────────────────── the plays ───────────────────────────────

/// A task a lead writes, and what its role leaves.
struct Piece {
    title: &'static str,
    role: &'static str,
    class: &'static str,
    /// The files it delivers, relative to its role's folder.
    files: &'static [&'static str],
    /// The pieces of the same goal it builds on, by their place.
    after: &'static [usize],
    /// It waits once for something outside of the team before it goes on.
    waits: bool,
    /// The lead sends its first version back.
    back: bool,
}

const fn piece(
    title: &'static str,
    role: &'static str,
    files: &'static [&'static str],
    after: &'static [usize],
) -> Piece {
    Piece {
        title,
        role,
        class: "other",
        files,
        after,
        waits: false,
        back: false,
    }
}

/// What a team does with its brief: its goals, one after the other.
struct Play {
    /// Its folder's name, by which the model knows whom it plays.
    folder: &'static str,
    template: &'static str,
    /// Where the lead writes a goal's plan.
    plans: &'static str,
    /// Its roles share the folder: the lead commits what they leave.
    shared: bool,
    /// Every role that is started without permission prompts.
    roles: &'static [&'static str],
    goals: &'static [(&'static str, &'static [Piece])],
    /// The goal whose final review asks for changes at first, and what the lead
    /// then has made.
    fix: Option<(u64, Piece)>,
}

const SHOP: Play = Play {
    folder: "shop",
    template: "software-delivery",
    plans: "docs",
    shared: false,
    roles: &["lead", "frontend", "backend", "scout", "reviewer"],
    goals: &[(
        "Saved filters and a health route",
        &[
            Piece {
                class: "implement",
                ..piece("Filters: the API", "backend", &["src/api/filters.js"], &[])
            },
            Piece {
                class: "implement",
                ..piece(
                    "Filters: the page",
                    "frontend",
                    &["src/app/filters.js"],
                    &[0],
                )
            },
            Piece {
                class: "implement",
                ..piece("A health route", "backend", &["src/api/health.js"], &[])
            },
        ],
    )],
    fix: None,
};

/// Every task of the class "other", as the template tells its lead: also what
/// the brand reviewer reads before it gives the goal its final review.
const STUDIO: Play = Play {
    folder: "studio",
    template: "campaign-studio",
    plans: "campaign",
    shared: true,
    roles: &[
        "director",
        "market",
        "audience",
        "copywriter",
        "social",
        "designer",
        "film-researcher",
        "producer",
        "reader",
        "filmmaker",
        "brand-reviewer",
    ],
    goals: &[
        (
            "What to tell",
            &[
                piece("The market", "market", &["research/market/found.md"], &[]),
                piece(
                    "The people",
                    "audience",
                    &["research/audience/found.md"],
                    &[],
                ),
                piece(
                    "The strategy",
                    "director",
                    &["campaign/strategy.md"],
                    &[0, 1],
                ),
                piece("Read the strategy", "brand-reviewer", &[], &[2]),
            ],
        ),
        (
            "The pieces",
            &[
                piece("The post", "social", &["social/page/01-launch.txt"], &[]),
                piece("Its picture", "designer", &["art/page/01-launch.png"], &[0]),
                Piece {
                    back: true,
                    ..piece("The script", "producer", &["scripts/launch.md"], &[])
                },
                piece("Read the script", "reader", &[], &[2]),
                Piece {
                    waits: true,
                    ..piece(
                        "The film",
                        "filmmaker",
                        // (The film itself is one git ignores.)
                        &["films/launch/film.mp4", "films/launch/result.md"],
                        &[3],
                    )
                },
                piece("Read them together", "brand-reviewer", &[], &[1, 4]),
            ],
        ),
    ],
    fix: Some((
        2,
        piece(
            "Its first line",
            "social",
            &["social/page/01-launch.txt"],
            &[],
        ),
    )),
};

impl Play {
    fn piece(&'static self, title: &str) -> Option<&'static Piece> {
        let planned = self.goals.iter().flat_map(|(_, pieces)| pieces.iter());
        let all = planned.chain(self.fix.iter().map(|(_, piece)| piece));
        all.into_iter().find(|p| p.title == title)
    }
}

// ─────────────────────────────── the pretend model ───────────────────────────────

const TOOLS: &str = "mcp__plugin_mother-claude_mc__";

/// The next call of a tool: its name and its input.
type Call = (String, Value);

fn tool(name: &str, input: Value) -> Call {
    (format!("{TOOLS}{name}"), input)
}

fn bash(command: impl Into<String>) -> Call {
    ("Bash".into(), json!({ "command": command.into() }))
}

/// A call made in this turn, and what came back.
struct Step {
    name: String,
    out: String,
}

impl Step {
    fn is(&self, name: &str) -> bool {
        self.name.strip_prefix(TOOLS) == Some(name)
    }

    /// The JSON it answered, whatever stands around it.
    fn json(&self) -> Value {
        let whole = serde_json::from_str(&self.out).ok();
        let inner = || {
            let (a, b) = (self.out.find('{')?, self.out.rfind('}')?);
            serde_json::from_str(self.out.get(a..=b)?).ok()
        };
        whole.or_else(inner).unwrap_or(Value::Null)
    }
}

/// One turn of a role, as its request to the model tells it.
struct Turn {
    role: String,
    play: &'static Play,
    cwd: String,
    prompt: String,
    steps: Vec<Step>,
    tools: HashSet<String>,
    /// Its last call looked a tool up.
    searched: bool,
}

/// The texts of a message or a system prompt.
fn texts(content: &Value) -> Vec<&str> {
    match content {
        Value::String(s) => vec![s],
        Value::Array(parts) => parts
            .iter()
            .filter(|p| p["type"] == "text")
            .filter_map(|p| p["text"].as_str())
            .collect(),
        _ => Vec::new(),
    }
}

fn first(re: &str, text: &str) -> Option<String> {
    let found = Regex::new(re).unwrap().captures(text)?;
    Some(found.get(1)?.as_str().trim().to_string())
}

impl Turn {
    /// `None`: a request that is no role's (a title, a summary).
    fn read(body: &Value) -> Option<Self> {
        let system = texts(&body["system"]).join("\n");
        let role = first(r#"You are the .+? role \("([\w-]+)"\) of a team"#, &system)?;
        let tools: HashSet<String> = body["tools"]
            .as_array()?
            .iter()
            .filter_map(|t| Some(t["name"].as_str()?.to_string()))
            .collect();
        let messages = body["messages"].as_array()?;
        let said = |m: &Value| -> Vec<String> {
            let own = |t: &&str| !t.trim_start().starts_with("<system-reminder>");
            let all = texts(&m["content"]).into_iter().filter(own);
            all.map(str::to_string).collect()
        };
        let everything = messages.iter().map(|m| texts(&m["content"]).join("\n"));
        let everything = std::iter::once(system)
            .chain(everything)
            .collect::<Vec<_>>();
        let cwd = first(
            r"Primary working directory: ([^\n]+)",
            &everything.join("\n"),
        )?;
        let cwd = cwd.split(" (was ").next().unwrap_or_default().to_string();
        // The last message starts its turn: what it did since follows. One that
        // comes while it works is read there, as a task handed back to it.
        let (mut prompt, mut calls) = (String::new(), Vec::<(String, Step)>::new());
        for m in messages {
            let mut answers = false;
            for part in m["content"].as_array().into_iter().flatten() {
                let text = |k: &str| part[k].as_str().unwrap_or_default().to_string();
                if part["type"] == "tool_use" {
                    let (name, out) = (text("name"), String::new());
                    calls.push((text("id"), Step { name, out }));
                } else if part["type"] == "tool_result" {
                    answers = true;
                    let of = text("tool_use_id");
                    if let Some((_, step)) = calls.iter_mut().find(|(id, _)| *id == of) {
                        step.out = texts(&part["content"]).join("\n");
                    }
                }
            }
            let new = said(m).join("\n");
            let back = new.contains("[Mother Claude · board] Look at task");
            if m["role"] == "user" && !new.is_empty() && (!answers || back) {
                (prompt, calls) = (new, Vec::new());
            }
        }
        if prompt.is_empty() {
            return None;
        }
        let searched = calls.last().is_some_and(|(_, s)| s.name == "ToolSearch");
        calls.retain(|(_, s)| s.name != "ToolSearch");
        let within = |p: &&&'static Play| {
            let here = format!("/{}/", p.folder);
            format!("{}/", cwd.replace('\\', "/")).contains(&here)
        };
        Some(Self {
            role,
            play: [&SHOP, &STUDIO].iter().find(within)?,
            prompt,
            steps: calls.into_iter().map(|(_, s)| s).collect(),
            tools,
            searched,
            cwd,
        })
    }

    fn write(&self, file: &str) -> Call {
        let path = Path::new(&self.cwd).join(file);
        let version = uuid::Uuid::new_v4();
        let content = format!("// {file}, by the {} role: {version}\n", self.role);
        let input = json!({ "file_path": path.to_string_lossy(), "content": content });
        ("Write".into(), input)
    }

    /// Everything a piece takes from its packet to its report. `waited`: it was
    /// set aside once already.
    fn work(&self, id: u64, piece: &Piece, waited: bool) -> Vec<Call> {
        let mut out = vec![tool("task_get", json!({ "id": id }))];
        if piece.waits && !waited {
            let note = "The film is being made: look at it again.";
            let aside = json!({ "id": id, "later": "5m", "note": note });
            out.push(tool("task_update", aside));
            return out;
        }
        // The commands its packet opens with, to the letter.
        let git = Regex::new(r"(?m)^\s*(git [^\n]+)$").unwrap();
        let words = Regex::new(r"^git (merge <|is\b|ignores\b)").unwrap();
        let begin = git
            .captures_iter(&self.prompt)
            .map(|c| c[1].trim().to_string());
        out.extend(begin.filter(|c| !words.is_match(c)).map(bash));
        out.extend(piece.files.iter().map(|f| self.write(f)));
        if !self.play.shared {
            out.push(bash(format!(
                "git add -A && git commit -q -m 'feat: task {id}' && git log --oneline -1 | cat"
            )));
        }
        let done = json!({
            "id": id, "outcome": "done", "summary": format!("{} is there.", piece.title),
            "changedFiles": piece.files,
            "acceptance": [{ "item": 1, "status": "passed", "note": "read it again" }],
        });
        out.push(tool("task_done", done));
        out
    }

    /// The verdict on `what` (`{"id": 3}`, `{"goal": 1}`): its change read first.
    /// `back`: it asks for changes.
    fn verdict(&self, what: Value, read: Option<&Step>, back: bool) -> Vec<Call> {
        let mut out = vec![tool("task_diff", what.clone())];
        if self.play.shared && self.play.goals[0].1[2].role == self.role {
            out.push(bash(
                "git add -A && git commit -q -m 'feat: a piece' || true",
            ));
        }
        let mut say = what;
        say["verdict"] = json!("approve");
        say["summary"] = json!("Read whole: it does what was asked.");
        if back {
            say["verdict"] = json!("changes");
            say["summary"] = json!("Its beginning says nothing.");
            let line = "Say in the first line what somebody gets.";
            say["findings"] = json!([{ "severity": "important", "text": line }]);
        }
        let head = read.map(Step::json).unwrap_or_default();
        if head["head"].is_string() {
            say["head"] = head["head"].clone();
        }
        out.push(tool("task_review", say));
        out
    }

    /// What the lead does next, by the first of its own moves.
    fn lead(&self, once: &HashSet<String>) -> Option<Call> {
        let status = || tool("team_status", json!({}));
        let Some(at) = self.steps.iter().rposition(|s| s.is("team_status")) else {
            return Some(status());
        };
        let moves = self.steps[at].json();
        let next = moves["yourMoves"].get(0)?;
        let what = next["what"].as_str()?;
        let since = &self.steps[at + 1..];
        let (goal, task) = (next["goal"].as_u64(), next["task"].as_u64());
        let calls = if let Some(g) = first(r"^Plan goal (\d+)", what) {
            self.plan(g.parse().ok()?, since)
        } else if let Some(title) = first(r"^Finish task \d+ «(.+?)»", what) {
            self.work(task?, self.play.piece(&title)?, once.contains(&title))
        } else if let Some(commit) = first(
            r"is done\.[\s\S]*?\bgit merge[^\n]*?\b([0-9a-f]{7,40})\b",
            what,
        ) {
            vec![bash(format!("git merge --no-edit {commit}"))]
        } else if let (Some(t), true) = (task, what.contains("task_review")) {
            let piece = first(r"«(.+?)»", what).and_then(|title| self.play.piece(&title));
            let back = piece.is_some_and(|p| p.back) && !once.contains(&format!("id {t}"));
            self.verdict(json!({ "id": t }), since.first(), back)
        } else if let Some(g) = goal.filter(|_| what.contains("asked for changes: write")) {
            let (_, piece) = self.play.fix.as_ref()?;
            vec![self.task(piece, g, &[])]
        } else if let (Some(g), true) = (goal, what.contains("task_review {")) {
            self.verdict(json!({ "goal": g }), since.first(), false)
        } else {
            let over = |s: &str| s.contains(" is approved.") || s.contains(" work has ended.");
            let g = goal.filter(|_| over(what))?;
            let report = "Everything asked for is there.";
            let done = json!({ "id": g, "status": "done", "report": report });
            vec![tool("team_goal", done)]
        };
        Some(calls.into_iter().nth(since.len()).unwrap_or_else(status))
    }

    /// The plan of goal `g`: written and committed, the next goal opened after
    /// it, its tasks filed, then set active.
    fn plan(&self, g: u64, since: &[Step]) -> Vec<Call> {
        let goals = self.play.goals;
        let Some((title, pieces)) = goals.get(g as usize - 1) else {
            return Vec::new();
        };
        let file = format!("{}/plan-{g}.md", self.play.plans);
        let mut out = vec![
            self.write(&file),
            bash(format!(
                "git add {file} && git commit -q -m 'docs: the plan of goal {g}'"
            )),
            tool("team_goal", json!({ "id": g, "planRef": file })),
        ];
        if let Some((next, _)) = goals.get(g as usize) {
            let brief = format!("After \"{title}\": {next}.");
            let goal = json!({ "title": next, "brief": brief, "after": [g] });
            out.push(tool("team_goal", goal));
        }
        let made: Vec<Value> = since
            .iter()
            .filter(|s| s.is("task_create"))
            .map(|s| s.json()["task"]["id"].clone())
            .collect();
        out.extend(pieces.iter().map(|p| self.task(p, g, &made)));
        out.push(tool("team_goal", json!({ "id": g, "status": "active" })));
        out
    }

    /// The task of `piece` for goal `g`; `made`: the ids of the pieces before it.
    fn task(&self, piece: &Piece, g: u64, made: &[Value]) -> Call {
        let on = piece.after.iter().filter_map(|i| made.get(*i));
        let task = json!({
            "title": piece.title, "goal": format!("Make \"{}\".", piece.title),
            "role": piece.role, "class": piece.class, "files": piece.files,
            "deliverables": piece.files, "goalId": g,
            "acceptance": ["It is there and it is right."],
            "dependsOn": on.collect::<Vec<_>>(),
        });
        tool("task_create", task)
    }

    /// What a worker does with the task it holds.
    fn worker(&self, once: &HashSet<String>) -> Option<Call> {
        let Some((listed, rest)) = self.steps.split_first() else {
            return Some(tool("task_list", json!({ "mine": true })));
        };
        let listed = listed.json();
        let held = listed["tasks"]
            .as_array()?
            .iter()
            .find(|t| matches!(t["status"].as_str(), Some("claimed" | "in_progress")))?;
        let (id, title) = (held["id"].as_u64()?, held["title"].as_str()?);
        if rest.last().is_some_and(|s| s.is("task_update")) {
            return None;
        }
        if let Some(piece) = self.play.piece(title) {
            let calls = self.work(id, piece, once.contains(title));
            return calls.into_iter().nth(rest.len());
        }
        // A review Mother Claude opened.
        let Some((packet, rest)) = rest.split_first() else {
            return Some(tool("task_get", json!({ "id": id })));
        };
        let packet = &packet.json()["task"];
        let what = match packet["reviewOf"].as_u64() {
            Some(of) => json!({ "id": of }),
            None => json!({ "goal": packet["reviewOfGoal"].as_u64()? }),
        };
        let its = self.play.fix.as_ref().map(|(g, _)| *g);
        let goal = what["goal"].as_u64().filter(|g| its == Some(*g));
        let back = goal.is_some_and(|g| !once.contains(&format!("goal {g}")));
        let calls = self.verdict(what, rest.first(), back);
        calls.into_iter().nth(rest.len())
    }

    /// The next call, or none: the turn is over.
    fn next(&self, once: &HashSet<String>) -> Option<Call> {
        let call = if let Some(command) = first(r"(?m)^RUN ([^\n]+)", &self.prompt) {
            self.steps.is_empty().then(|| bash(command))
        } else if self.play.roles[0] == self.role {
            self.lead(once)
        } else {
            self.worker(once)
        }?;
        // A tool Claude Code names only: looked up first.
        match self.tools.contains(&call.0) {
            true => Some(call),
            false if self.searched => None,
            false => {
                let query = format!("select:{}", call.0);
                Some((
                    "ToolSearch".into(),
                    json!({ "query": query, "max_results": 3 }),
                ))
            }
        }
    }
}

/// What the model remembers: what it does only once (a piece set aside, by its
/// title; a review that asked for changes, `id 7` or `goal 2`), and what was
/// said.
struct Model {
    once: Mutex<HashSet<String>>,
    log: Mutex<Vec<String>>,
    since: Instant,
}

impl Model {
    fn answer(&self, body: &Value) -> Option<Call> {
        let turn = Turn::read(body)?;
        let mut once = self.once.lock().unwrap();
        let call = turn.next(&once);
        if let Some((_, input)) = call.as_ref().filter(|(_, i)| i["later"] == "5m") {
            let id = input["id"].as_u64();
            let listed = turn.steps.first().map(Step::json).unwrap_or_default();
            let held = listed["tasks"].as_array().cloned().unwrap_or_default();
            let its = held.iter().find(|t| t["id"].as_u64() == id);
            once.extend(its.and_then(|t| Some(t["title"].as_str()?.to_string())));
        }
        if let Some((_, input)) = call.as_ref().filter(|(_, i)| i["verdict"] == "changes") {
            let of = ["id", "goal"].into_iter().find(|k| input[k].is_u64());
            once.extend(of.map(|k| format!("{k} {}", input[k])));
        }
        let short = |s: &str, n: usize| s.replace('\n', " ⏎ ").chars().take(n).collect::<String>();
        let last = turn.steps.last().map_or_else(
            || format!("«{}»", short(&turn.prompt, 300)),
            |s| format!("{}: {}", s.name.replace(TOOLS, ""), short(&s.out, 300)),
        );
        let does = call
            .as_ref()
            .map_or("(ends its turn)".into(), |(name, input)| {
                format!(
                    "{} {}",
                    name.replace(TOOLS, ""),
                    short(&input.to_string(), 200)
                )
            });
        let at = self.since.elapsed().as_secs();
        let line = format!(
            "{}/{} {at} s | {last} → {does}",
            turn.play.folder, turn.role
        );
        let mut log = self.log.lock().unwrap();
        log.push(line);
        if let Some(to) = std::env::var_os("MC_OFFLINE_LOG") {
            std::fs::write(to, log.join("\n")).unwrap();
        }
        call
    }
}

/// `POST /v1/messages`, streamed or not; anything else is not there.
async fn messages(State(model): State<Arc<Model>>, uri: axum::http::Uri, body: String) -> Response {
    if !uri.path().ends_with("/v1/messages") {
        return (StatusCode::NOT_FOUND, "{}").into_response();
    }
    let body: Value = serde_json::from_str(&body).unwrap_or_default();
    let call = model.answer(&body);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let (mut block, input) = match call {
        Some((name, input)) => (
            json!({ "type": "tool_use", "id": format!("toolu_{}", &id[..20]), "name": name, "input": {} }),
            Some(input),
        ),
        None => (json!({ "type": "text", "text": "" }), None),
    };
    let stop = if input.is_some() {
        "tool_use"
    } else {
        "end_turn"
    };
    let mut message = json!({
        "id": format!("msg_{}", &id[..12]), "type": "message", "role": "assistant",
        "model": body["model"], "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": { "input_tokens": 10, "output_tokens": 1 },
    });
    if body["stream"] != true {
        match input {
            Some(input) => block["input"] = input,
            None => block["text"] = json!("OK"),
        }
        message["content"] = json!([block]);
        message["stop_reason"] = json!(stop);
        return axum::Json(message).into_response();
    }
    let delta = match &input {
        Some(input) => json!({ "type": "input_json_delta", "partial_json": input.to_string() }),
        None => json!({ "type": "text_delta", "text": "OK" }),
    };
    let ends = json!({ "stop_reason": stop, "stop_sequence": null });
    let events = [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": ends, "usage": { "output_tokens": 2 } }),
        json!({ "type": "message_stop" }),
    ];
    let event = |e: &Value| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap());
    let kind = [(header::CONTENT_TYPE, "text/event-stream")];
    (kind, events.iter().map(event).collect::<String>()).into_response()
}

// ─────────────────────────────── the app around it ───────────────────────────────

/// The person's Claude Code, found before their home is out of reach.
fn claude() -> PathBuf {
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    dirs.extend(std::env::home_dir().map(|h| h.join(".local").join("bin")));
    let found = dirs.iter().map(|d| d.join(name)).find(|p| p.is_file());
    found.expect("Claude Code is not installed here")
}

/// This process, and so every program it starts, is cut off from the person's
/// Claude Code: a home and a config directory of the test's own, a made-up
/// key, and the pretend model for an address.
fn cut_off(home: &Path, config: &Path, model: &str) {
    let claude = claude();
    let theirs = |k: &str| {
        let of = ["ANTHROPIC_", "CLAUDE", "MOTHER_CLAUDE_", "AWS_", "GOOGLE_"];
        // (Where Git Bash is on this computer.)
        of.iter().any(|p| k.starts_with(p)) && k != "CLAUDE_CODE_GIT_BASH_PATH"
    };
    for (key, _) in std::env::vars_os() {
        if key.to_str().is_some_and(theirs) {
            std::env::remove_var(key);
        }
    }
    std::env::set_var("MOTHER_CLAUDE_CLI", claude);
    for key in ["HOME", "USERPROFILE"] {
        std::env::set_var(key, home);
    }
    std::env::set_var("CLAUDE_CONFIG_DIR", config);
    for (key, value) in [
        ("ANTHROPIC_BASE_URL", model),
        ("ANTHROPIC_API_KEY", "sk-ant-offline"),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
        ("DISABLE_AUTOUPDATER", "1"),
        ("DISABLE_TELEMETRY", "1"),
    ] {
        std::env::set_var(key, value);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(dir).output();
    let out = out.unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args:?}: {said}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A project with one commit.
fn project(work: &Path, play: &Play) -> PathBuf {
    let dir = work.join(play.folder);
    std::fs::create_dir_all(dir.join("src").join("api")).unwrap();
    std::fs::write(dir.join("README.md"), "# A test\n").unwrap();
    std::fs::write(dir.join("src/api/index.js"), "export {};\n").unwrap();
    std::fs::write(dir.join(".gitignore"), ".claude/worktrees/\n*.mp4\n").unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["config", "user.name", "team"]);
    git(&dir, &["config", "user.email", "team@example.invalid"]);
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "first"]);
    dir
}

struct App {
    st: AppState,
    base: String,
    http: reqwest::Client,
    model: Arc<Model>,
    /// What a person was asked, by session.
    asked: Arc<Mutex<Vec<Value>>>,
    since: Instant,
}

impl App {
    async fn call(&self, method: reqwest::Method, path: &str, body: Value) -> (u16, Value) {
        let url = format!("{}/api{path}", self.base);
        let token = &self.st.auth.token;
        let request = self.http.request(method, url).bearer_auth(token);
        let request = match body.is_null() {
            true => request,
            false => request.json(&body),
        };
        let answer = request.send().await.unwrap();
        let status = answer.status().as_u16();
        (status, answer.json().await.unwrap_or_default())
    }

    async fn get(&self, path: &str) -> Value {
        self.call(reqwest::Method::GET, path, Value::Null).await.1
    }

    async fn post(&self, path: &str, body: Value) -> Value {
        let (status, answer) = self.call(reqwest::Method::POST, path, body).await;
        assert!(status < 300, "POST {path}: {status} {answer}");
        answer
    }

    /// Wait until `f` finds something, at most `secs`; else say what happened.
    async fn until<T, F>(&self, what: &str, secs: u64, mut f: F) -> T
    where
        F: AsyncFnMut(&App) -> Option<T>,
    {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(found) = f(self).await {
                eprintln!("{:>4} s  {what}", self.since.elapsed().as_secs());
                return found;
            }
            if Instant::now() > end {
                let log = self.model.log.lock().unwrap();
                let last = |play: &Play| {
                    let its = format!("{}/", play.folder);
                    let its: Vec<_> = log
                        .iter()
                        .filter(|l| l.starts_with(&its))
                        .cloned()
                        .collect();
                    its[its.len().saturating_sub(25)..].join("\n")
                };
                let (shop, studio) = (last(&SHOP), last(&STUDIO));
                panic!("not within {secs} s: {what}\n\n{shop}\n\n{studio}");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    async fn tasks(&self, team: &str) -> Vec<Value> {
        let all = self.get(&format!("/teams/{team}/tasks")).await;
        all["tasks"].as_array().cloned().unwrap_or_default()
    }

    async fn goals(&self, team: &str) -> Vec<Value> {
        let all = self.get(&format!("/teams/{team}/goals")).await;
        all["goals"].as_array().cloned().unwrap_or_default()
    }

    async fn role(&self, team: &str, role: &str) -> Value {
        let team = self.get(&format!("/teams/{team}")).await;
        let roles = team["roles"].as_array().cloned().unwrap_or_default();
        let its = roles.into_iter().find(|r| r["id"] == role);
        its.unwrap_or_else(|| panic!("no role {role}: {team}"))
    }

    fn runs(&self, session: &str) -> bool {
        self.st.control.live().iter().any(|l| l.id == session)
    }

    async fn start(&self, play: &Play, project: &Path) -> String {
        let free = json!({ "permissionMode": "bypassPermissions" });
        let overrides: serde_json::Map<String, Value> = play
            .roles
            .iter()
            .map(|r| (r.to_string(), free.clone()))
            .collect();
        let body = json!({
            "project": project, "template": play.template, "brief": play.goals[0].0,
            "approvals": { "plan": "lead", "finish": "lead" },
            "overrides": overrides, "unasked": true,
        });
        let team = self.post("/teams", body).await;
        team["id"].as_str().unwrap().to_string()
    }
}

/// The app, as it starts its server, over folders of the test's own.
async fn app(home: &Path, config: &Path, data: &Path) -> App {
    let model = Arc::new(Model {
        once: Default::default(),
        log: Default::default(),
        since: Instant::now(),
    });
    let there = axum::Router::new()
        .fallback(messages)
        .layer(DefaultBodyLimit::disable())
        .with_state(model.clone());
    let at = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    cut_off(
        home,
        config,
        &format!("http://{}", at.local_addr().unwrap()),
    );
    tokio::spawn(async move { axum::serve(at, there).await.unwrap() });

    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let mut auth = Auth::ephemeral();
    auth.config_dir = Some(data.to_path_buf());
    let host = "127.0.0.1".into();
    let st = Inner::new(
        // (As the app finds one the person set with `CLAUDE_CONFIG_DIR`.)
        ClaudeHome::for_account_dir(config.to_path_buf()),
        ServerConfig { host, port },
        auth,
    );
    let serving = st.clone();
    tokio::spawn(async move { server::serve(serving).await.unwrap() });
    let app = App {
        base: format!("http://127.0.0.1:{port}"),
        http: reqwest::Client::new(),
        model,
        asked: Default::default(),
        since: Instant::now(),
        st,
    };
    let up = async |a: &App| {
        let url = format!("{}/api/teams", a.base);
        let request = a.http.get(url).bearer_auth(&a.st.auth.token);
        request
            .send()
            .await
            .ok()?
            .status()
            .is_success()
            .then_some(())
    };
    app.until("the server answers", 30, up).await;
    app
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "starts the real claude CLI many times (offline: no sign-in, no tokens)"]
async fn whole_teams_work_from_their_brief_to_done_and_ask_nobody() {
    let dir = kept::tempdir().unwrap();
    let base = canonical_or_given(dir.path());
    let [home, config, data, work] = ["home", "config", "data", "work"].map(|n| base.join(n));
    for d in [&home, &config, &work] {
        std::fs::create_dir_all(d).unwrap();
    }
    let app = app(&home, &config, &data).await;
    // Both teams at once.
    let places = json!({ "userCap": 16, "projectCap": 16 });
    let put = app.call(reqwest::Method::PUT, "/capacity/settings", places);
    assert_eq!(put.await.0, 200);
    let watching = {
        let (st, asked) = (app.st.clone(), app.asked.clone());
        tokio::spawn(async move {
            loop {
                for item in st.pending.all() {
                    let item = serde_json::to_value(item).unwrap();
                    let mut asked = asked.lock().unwrap();
                    if !asked.iter().any(|a| a["id"] == item["id"]) {
                        asked.push(item);
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
    };
    let (shop_at, studio_at) = (project(&work, &SHOP), project(&work, &STUDIO));
    let shop = app.start(&SHOP, &shop_at).await;
    let studio = app.start(&STUDIO, &studio_at).await;

    // The film is set aside until its user says that it goes on.
    let aside = async |a: &App| {
        let all = a.tasks(&studio).await;
        let its = all.into_iter().find(|t| t["wait"]["kind"] == "later")?;
        its["id"].as_u64()
    };
    let film = app.until("the film is set aside", 150, aside).await;
    let path = format!("/teams/{studio}/tasks/{film}");
    let now = json!({ "later": "now" });
    let said = app.call(reqwest::Method::PATCH, &path, now).await;
    assert_eq!(said.0, 200, "{}", said.1);

    for (team, play) in [(&shop, &SHOP), (&studio, &STUDIO)] {
        let done = async |a: &App| {
            let goals = a.goals(team).await;
            let ended = goals.iter().filter(|g| g["status"] == "done").count();
            (ended == play.goals.len()).then_some(goals)
        };
        let what = format!("the {} team's goals are done", play.folder);
        let goals = app.until(&what, 150, done).await;
        // The role its template names gave each goal's final review.
        let by = if play.shared {
            "brand-reviewer"
        } else {
            "lead"
        };
        for g in &goals {
            let last = g["review"]["verdicts"].as_array().and_then(|v| v.last());
            let last = last.unwrap_or_else(|| panic!("no verdict: {g}"));
            assert!(last["by"].as_str().unwrap().contains(by), "{last}");
        }
        if let Some((g, _)) = &play.fix {
            let said = goals.iter().find(|x| x["id"] == *g).unwrap();
            let said = said["review"]["verdicts"].as_array().unwrap();
            let said: Vec<_> = said.iter().map(|v| v["verdict"].clone()).collect();
            assert_eq!(said, ["changes", "approve"]);
        }
        for t in app.tasks(team).await {
            assert_eq!(t["status"], "done", "{t}");
            // Nobody stopped without a word.
            assert!(t["resultAskedAt"].is_null(), "{t}");
            // What it changed, but for the film git ignores: also in a folder
            // others work and commit in.
            if let Some(p) = play.piece(t["title"].as_str().unwrap()) {
                let its = p.files.iter().filter(|f| !f.ends_with(".mp4")).count();
                let read = t["result"]["changed"]["files"].as_u64().unwrap_or(0);
                assert_eq!(read, its as u64, "{t}");
            }
        }
    }
    for (at, play) in [(&shop_at, &SHOP), (&studio_at, &STUDIO)] {
        for f in play
            .goals
            .iter()
            .flat_map(|(_, p)| p.iter())
            .flat_map(|p| p.files)
        {
            assert!(at.join(f).is_file(), "{f} is in {}", at.display());
        }
        let left = git(at, &["status", "--short"]);
        assert_eq!(left, "", "everything is committed in {}", at.display());
    }

    // A role that was stopped goes on as that role once somebody writes to it,
    // also when its worktree is gone.
    let backend = app.role(&shop, "backend").await["sessionId"].clone();
    let backend = backend.as_str().unwrap().to_string();
    let worktree = shop_at.join(".claude").join("worktrees").join("backend");
    for gone in [false, true] {
        let _ = app.st.control.kill(&backend).await;
        let stopped = async |a: &App| (!a.runs(&backend)).then_some(());
        app.until("the backend's session is stopped", 30, stopped)
            .await;
        if gone {
            let gone = async |_: &App| std::fs::remove_dir_all(&worktree).ok();
            app.until("its worktree is deleted", 30, gone).await;
        }
        let mark = work.join(format!("went-on-{gone}"));
        let to = mark.to_string_lossy().replace('\\', "/");
        let text = format!("RUN git rev-parse --show-toplevel > '{to}'");
        app.post(
            &format!("/sessions/{backend}/message"),
            json!({ "text": text }),
        )
        .await;
        let went = async |_: &App| {
            let said = std::fs::read_to_string(&mark).ok()?;
            (!said.trim().is_empty()).then(|| said.trim().to_string())
        };
        let went = app.until("a message starts it again", 60, went).await;
        assert!(went.ends_with("/.claude/worktrees/backend"), "{went}");
    }

    // Nobody was asked, and the guard refused nothing.
    watching.abort();
    let asked = app.asked.lock().unwrap().clone();
    assert!(asked.is_empty(), "a person was asked: {asked:#?}");
    let refused: Vec<_> = app
        .st
        .devices
        .audit
        .recent(1000)
        .into_iter()
        .filter(|e| ["team.guard.deny", "team.unanswered"].contains(&e.action.as_str()))
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");

    for team in [&shop, &studio] {
        app.post(&format!("/teams/{team}/stop"), json!({})).await;
    }
    let ended = async |a: &App| a.st.control.live().is_empty().then_some(());
    app.until("every session has ended", 60, ended).await;
}
