//! The `machine_*` tools of Mother Claude's MCP server (docs/MCP.md
//! "Machines", docs/PLAN-MACHINES.md Phase 4): a session runs commands on
//! another of the user's computers at its own code.
//!
//! * `machine_list` — the computers this session may use: name, OS, shell,
//!   online, whether this computer may run there (their `run` grant),
//!   versions, and what each has, this one too (`machines::resources`).
//! * `machine_run {machine, command, cwd?, timeout?, artifacts?}` — the run;
//!   an approval here unless a permission covers it; waits up to 10
//!   minutes.
//! * `machine_hold {name, machine?, for?, note?, wait?, release?}` — what only
//!   one session may use at a time on a computer (`machines::holds`): taken,
//!   waited for, given back; `machine_run`'s `hold` for the time of a run.
//! * `machine_wait {id, timeout?}`, `machine_output {id, from?, max?}` /
//!   `{id, artifact, into?, replace?}`, `machine_cancel {id}`.
//! * `machine_task {machine, task, permissionMode?, model?, effort?}` — an
//!   owned Claude Code session there, in its own worktree at this session's
//!   code; an approval here every time; waits up to 10 minutes for its turn
//!   to end, then answers the branch its work became here and its summary.
//!   `machine_wait` and `machine_cancel` take a task's id (`task_…`) too.
//!
//! A failure is an `isError` result that says why, never a protocol error;
//! nothing here panics.

use std::time::Duration;

use serde_json::{json, Value};

use super::{fetch, source, tasks};
use crate::machines::grants::Grant;
use crate::machines::{holds, resources};
use crate::mcp::{Registry, ToolAnnotations, ToolCtx, ToolDef, ToolError, ToolOutput};

/// The longest `machine_run` may take here: an approval (10 minutes), the
/// code's transfer, the wait (10 minutes).
const RUN_LIMIT: Duration = Duration::from_secs(60 * 60);
const WAIT_LIMIT: Duration = Duration::from_secs(11 * 60);
const OUTPUT_LIMIT: Duration = Duration::from_secs(20 * 60);

fn def(name: &str, title: &str, description: &str, schema: Value, a: ToolAnnotations) -> ToolDef {
    ToolDef {
        name: name.into(),
        title: Some(title.into()),
        description: description.into(),
        input_schema: schema,
        annotations: Some(a),
    }
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn id_of(args: &Value) -> Result<String, ToolError> {
    text(args, "id")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ToolError::invalid(
                "Name the run or task: {\"id\": \"run_…\"} or {\"id\": \"task_…\"} \
                 (machine_run or machine_task said it).",
            )
        })
}

fn number(args: &Value, key: &str) -> Result<Option<i64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
            .map(Some)
            .ok_or_else(|| ToolError::invalid(format!("`{key}` is a whole number."))),
    }
}

/// How a tool's `machine` names the computer.
const MACHINE: &str = "The computer: its name or id, as machine_list gives them. Or what it must \
have, and Mother Claude chooses the one with the most room now: \"any\", \"has:docker\", \
\"os:windows\", also together (\"os:windows has:docker\"); has: takes the programs machine_list \
names, and chatgpt.";

pub fn register(r: &mut Registry) {
    r.add(
        def(
            "machine_list",
            "Your other computers",
            "List the user's other computers paired in Mother Claude (Computers) that this \
             session could run commands on or hand tasks to: each one's name, OS, shell (write \
             commands for it: zsh on a Mac, PowerShell on Windows), whether it is online, whether \
             this computer may run commands there now (its Run permission for this one: mayRun) \
             and hand it tasks (mayTask), and its versions. `has` says what each one has, this \
             computer included: how much memory and disk is free and how busy its processors \
             are, the programs on it with their versions (Docker, Node.js, Xcode, …), whether \
             ChatGPT is ready there, how full each Claude plan is, and what one session uses \
             alone there now (held; machine_hold): use it to choose the one \
             that can do the work and has room for it.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            ToolAnnotations {
                read_only_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        |ctx: ToolCtx, _args: Value| async move { Ok(ToolOutput::json(list(&ctx).await)) },
    );
    r.add_with_limit(
        def(
            "machine_run",
            "Run a command on another computer",
            "Run a command on another of the user's computers, at this session's code — e.g. \
             build and test the Windows version from a Mac. Mother Claude snapshots this \
             project's working tree (uncommitted and untracked files included, ignored ones \
             not), sends it, and runs the command there in a kept work folder: a git worktree \
             of that computer's checkout, so build caches the project ignores (target/, \
             node_modules/) survive between runs; that computer's own checkout is never \
             touched, and a project it does not have comes with the run. The user approves each run (or a permission they saved covers it). Write the \
             command for that computer's shell (machine_list). Waits up to 10 minutes and \
             returns the exit code, the duration and the output's last 64 KiB — or 'still \
             running' with the run's id: then machine_wait, machine_output, machine_cancel.",
            json!({
                "type": "object",
                "properties": {
                    "machine": {
                        "type": "string",
                        "description": MACHINE
                    },
                    "command": {
                        "type": "string",
                        "description": "The command line, written for that computer's shell."
                    },
                    "cwd": {
                        "type": "string",
                        "description": "Where to run it, relative to the project's top (default: the folder this session works in)."
                    },
                    "timeout": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": super::MAX_TIMEOUT_SECS,
                        "description": "Seconds before the run is stopped, with everything it started (default 1800, at most 7200)."
                    },
                    "artifacts": {
                        "type": "string",
                        "description": "A glob of files the run makes, relative to the project's top (e.g. target/release/*.exe): listed with their sizes when it ends (500 at most); bring one here, or all of them, with machine_output's `artifact`."
                    },
                    "hold": {
                        "type": "string",
                        "maxLength": holds::NAME_MAX,
                        "description": "What only one session may use at a time there, by the name the others know it by (a test server, a phone; see machine_hold): the run waits for its turn, and has it until it ends. The wait counts in its timeout."
                    }
                },
                "required": ["machine", "command"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                open_world_hint: Some(true),
                ..Default::default()
            },
        ),
        Some(RUN_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let ask = source::Ask {
                machine: text(&args, "machine").unwrap_or_default(),
                command: text(&args, "command").unwrap_or_default(),
                cwd: text(&args, "cwd"),
                timeout_secs: match number(&args, "timeout")? {
                    Some(n) if n > 0 => Some(n as u64),
                    Some(_) => return Err(ToolError::invalid("`timeout` is at least 1 second.")),
                    None => None,
                },
                artifacts: text(&args, "artifacts"),
                hold: text(&args, "hold"),
            };
            if ask.machine.trim().is_empty() {
                return Err(ToolError::invalid(
                    "Name the computer: {\"machine\": \"DESKTOP-PC\"} (machine_list names them), or \
                     what it must have: {\"machine\": \"has:docker\"}.",
                ));
            }
            source::run(&ctx.state, &ctx.caller, ask)
                .await
                .map(ToolOutput::text)
        },
    );
    r.add_with_limit(
        def(
            "machine_hold",
            "Use a thing alone for a while",
            "Take turns on what only one session can use at a time on a computer: a test server, a \
             port, a phone, a build folder. Take it before you use it, by the name the others \
             know it by, and give it back (release: true) as soon as you are done. Whoever \
             asks meanwhile hears who has it, until when and what for, and may wait for its \
             turn. It ends by itself at its time, and when this session ends. Nothing is \
             locked: it holds among sessions that ask, so agree on the name first (a \
             team's lead writes it in the tasks). machine_list says what is taken on each \
             computer; for one command there, machine_run has `hold`.",
            json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "maxLength": holds::NAME_MAX,
                        "description": "What it is, as everybody calls it: \"test server 5720\". However it is written: case and spaces do not count."
                    },
                    "machine": {
                        "type": "string",
                        "description": "The computer it is on, by its name or id (machine_list). Left out: the one this session runs on."
                    },
                    "for": {
                        "type": "string",
                        "description": "For how long at most, \"5m\" to \"12h\" (default \"30m\"). Taken again while you have it, it runs anew from then."
                    },
                    "note": {
                        "type": "string",
                        "maxLength": holds::NOTE_MAX,
                        "description": "What for, in a few words: who waits for it reads that."
                    },
                    "wait": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": holds::WAIT_MAX_SECS,
                        "description": "Seconds to wait for your turn while somebody else has it (default 0: you hear who, at once)."
                    },
                    "release": {
                        "type": "boolean",
                        "description": "true: give it back."
                    }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            },
        ),
        Some(WAIT_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let secs = number(&args, "wait")?.unwrap_or(0);
            let wanted = holds::Wanted {
                machine: text(&args, "machine"),
                name: text(&args, "name").unwrap_or_default(),
                for_ms: match text(&args, "for") {
                    Some(t) => holds::span(&t).map_err(ToolError::invalid)?,
                    None => holds::FOR_MS,
                },
                note: text(&args, "note"),
                wait_secs: u64::try_from(secs)
                    .map_err(|_| ToolError::invalid("`wait` is 0 or more seconds."))?,
                release: args.get("release").and_then(Value::as_bool) == Some(true),
            };
            holds::hold(&ctx.state, &ctx.caller, wanted)
                .await
                .map(ToolOutput::json)
        },
    );
    r.add_with_limit(
        def(
            "machine_task",
            "Hand a task to a Claude Code session on another computer",
            "Hand a task to a new Claude Code session on another of the user's computers — e.g. \
             a Windows-only change from a Mac. Mother Claude snapshots this project's working \
             tree (uncommitted and untracked files included, ignored ones not), sends it, and \
             starts a session there in its own git worktree at that code (that computer's own \
             checkout is never touched, and a project it does not have comes with the task), with \
             your task as its prompt. Write the task as a full \
             prompt: that session knows nothing of this conversation. The user approves each \
             task. When its turn ends, its commits and the changes it left uncommitted come back \
             as the branch mother-claude/<computer>/<task> in this repository — never checked \
             out or merged — with its last message as the summary; a task that changed nothing \
             makes no branch. Waits up to 10 minutes, then answers 'still running' with the \
             task's id: then machine_wait or machine_cancel. The session there stays an \
             ordinary session: the user can drive it from either computer, and a later end \
             moves the branch forward.",
            json!({
                "type": "object",
                "properties": {
                    "machine": {
                        "type": "string",
                        "description": MACHINE
                    },
                    "task": {
                        "type": "string",
                        "description": "What the session there should do, as a full prompt (at most 64 KiB)."
                    },
                    "permissionMode": {
                        "type": "string",
                        "enum": crate::claude::owned::PERMISSION_MODES,
                        "description": "The session's permission mode (default: default, which asks before edits and commands; bypassPermissions and dontAsk need the user's dangerous right on both computers)."
                    },
                    "model": {
                        "type": "string",
                        "description": "The model it runs (default: that computer's)."
                    },
                    "effort": {
                        "type": "string",
                        "enum": crate::claude::owned::EFFORT_LEVELS,
                        "description": "Its reasoning effort (default: the model's)."
                    }
                },
                "required": ["machine", "task"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                open_world_hint: Some(true),
                ..Default::default()
            },
        ),
        Some(RUN_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let ask = tasks::source::Ask {
                machine: text(&args, "machine").unwrap_or_default(),
                task: text(&args, "task").unwrap_or_default(),
                permission_mode: text(&args, "permissionMode"),
                model: text(&args, "model"),
                effort: text(&args, "effort"),
            };
            if ask.machine.trim().is_empty() {
                return Err(ToolError::invalid(
                    "Name the computer: {\"machine\": \"DESKTOP-PC\"} (machine_list names them), or \
                     what it must have: {\"machine\": \"has:docker\"}.",
                ));
            }
            tasks::source::hand_over(&ctx.state, &ctx.caller, ask)
                .await
                .map(ToolOutput::text)
        },
    );
    r.add_with_limit(
        def(
            "machine_wait",
            "Wait for a run or a task",
            "Wait for a run machine_run started, or a task machine_task handed over, to end (at \
             most `timeout` seconds, 600 by default and at most), then return what that tool \
             would have: a run's exit code, duration and output's last 64 KiB; a task's branch, \
             what it changed and its summary — or 'still running'. A task that ended runs again \
             when someone sends its session another message: waiting again answers its next end.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The run's id (run_…) or the task's (task_…)." },
                    "timeout": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": super::WAIT_SECS,
                        "description": "Seconds to wait at most (default 600)."
                    }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(WAIT_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let id = id_of(&args)?;
            let secs = number(&args, "timeout")?.map(|n| n.max(1) as u64);
            if tasks::is_task_id(&id) {
                return tasks::source::wait(&ctx.state, &ctx.caller, &id, secs)
                    .await
                    .map(ToolOutput::text);
            }
            source::wait(&ctx.state, &ctx.caller, &id, secs)
                .await
                .map(ToolOutput::text)
        },
    );
    r.add_with_limit(
        def(
            "machine_output",
            "A run's output, or files it made",
            "Read a run's whole output, which the computer that ran it keeps for a day: a page \
             of at most `max` bytes (64 KiB by default) from byte `from` (0: the start; \
             negative: from the end). Or bring files the run listed (its `artifacts`, 64 MiB \
             each at most) into this project: give `artifact` the path of one, or a glob for \
             all that match. They go to .mother-claude/artifacts/<run>/ (git ignores it), or to \
             the folder of this session's you name in `into`: no need to pack them first.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The run's id (run_…)." },
                    "from": { "type": "integer", "description": "The byte to start at (0: the start; negative: that many bytes before the end)." },
                    "max": { "type": "integer", "minimum": 1024, "maximum": 262144, "description": "Bytes at most (default 65536)." },
                    "artifact": { "type": "string", "description": "A file the run listed (its path), or a glob for several of them (out/**, *.png; a folder is all in it), to bring into this project instead of reading output." },
                    "into": { "type": "string", "description": "With artifact: the folder they go to, inside the folder this session works in, such as material/pictures. Each keeps its path below the glob's own folders (out/** puts out/a/1.png at <into>/a/1.png), a single file its name." },
                    "replace": { "type": "boolean", "description": "With into: write over files that are there already. Without it those stay, and the answer names them." }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(OUTPUT_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let id = id_of(&args)?;
            let given = |key: &str| text(&args, key).filter(|p| !p.trim().is_empty());
            if let Some(which) = given("artifact") {
                let want = fetch::Wanted {
                    which,
                    into: given("into"),
                    replace: args.get("replace").and_then(Value::as_bool) == Some(true),
                };
                return fetch::fetch(&ctx.state, &ctx.caller, &id, want)
                    .await
                    .map(ToolOutput::text);
            }
            if given("into").is_some() {
                return Err(ToolError::invalid(
                    "Say which files go into that folder: artifact, a path the run listed or a \
                     glob such as \"out/**\".",
                ));
            }
            let from = number(&args, "from")?;
            let max = number(&args, "max")?.map(|n| n.max(0) as u64);
            source::output(&ctx.state, &ctx.caller, &id, from, max)
                .await
                .map(ToolOutput::text)
        },
    );
    r.add(
        def(
            "machine_cancel",
            "Stop a run or a task",
            "Stop a run machine_run started — the command and everything it started end on \
             that computer — or a task machine_task handed over: its session there is stopped \
             (what it did so far still comes back as its branch). Returns how it stands.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string", "description": "The run's id (run_…) or the task's (task_…)." } },
                "required": ["id"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
            },
        ),
        |ctx: ToolCtx, args: Value| async move {
            let id = id_of(&args)?;
            if tasks::is_task_id(&id) {
                return tasks::source::cancel(&ctx.state, &ctx.caller, &id)
                    .await
                    .map(ToolOutput::text);
            }
            source::cancel(&ctx.state, &ctx.caller, &id)
                .await
                .map(ToolOutput::text)
        },
    );
}

/// `machine_list`'s answer.
pub async fn list(ctx: &ToolCtx) -> Value {
    let state = &ctx.state;
    let peers = state.machines.store_read(|f| f.peers.clone());
    let have = resources::peers::all(state, resources::peers::FRESH).await;
    let has = |c: Option<&resources::peers::Computer>| {
        c.and_then(|c| c.has.as_ref()).map(|r| r.for_session())
    };
    let machines: Vec<Value> = peers
        .iter()
        .map(|p| {
            let link = state.machines.link(&p.id);
            let shell = super::shell::ShellKind::parse(p.shell.as_deref().unwrap_or_default());
            let why = source::why_not(state, p);
            let why_task = tasks::source::why_not(state, p);
            json!({
                "id": p.id,
                "name": p.display_name(),
                "os": p.os,
                "osVersion": p.os_version,
                "shell": shell.map(|s| s.as_str()),
                "shellLabel": shell.map(|s| s.label()).or(match p.os.as_str() {
                    "windows" => Some("PowerShell"),
                    "macos" => Some("zsh"),
                    _ => None,
                }),
                "online": link.online,
                "path": link.path,
                "theirGrants": p.their_grants.map(|g| json!({ "run": g.get(Grant::Run) })),
                "mayRun": why.is_none(),
                "why": why,
                "mayTask": why_task.is_none(),
                "whyNotTask": why_task.filter(|_| why.is_none()),
                "versions": p.versions,
                "has": has(have.machines.iter().find(|c| c.machine == p.id)),
            })
        })
        .collect();
    let here = super::shell::Shell::here();
    json!({
        "machinesOn": state.machines.enabled(),
        "thisComputer": {
            "name": crate::machines::this_name(state),
            "os": crate::machines::protocol::this_os(),
            "shell": here.kind.as_str(),
            "has": has(Some(&have.here)),
        },
        "machines": machines,
    })
}
