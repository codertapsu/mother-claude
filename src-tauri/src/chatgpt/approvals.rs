//! What ChatGPT asks before it goes beyond what it may do, as cards
//! (docs/CHATGPT.md): a command outside its sandbox, a change outside its
//! folder, more access, a question of its own, an app's tool.
//!
//! Each becomes an item of `crate::pending` (`source: chat-gpt`), so the
//! dashboard, the phone, the saved permissions and the rules about dangerous
//! actions treat it as they treat Claude's. Nothing is allowed because it
//! could not be asked: a question nobody answers, or that this build does not
//! know, is refused.
//!
//! A conversation that is a role of a team asks its team's guard first
//! ([`guard::chatgpt_asks`]): what is not the role's to change is refused
//! with the reason, its own files are changed without a card.

use std::path::Path;
use std::time::Duration;

use serde_json::{json, Map, Value};

use super::events;
use super::rpc::Asked;
use crate::claude::model::{
    NoticeLevel, PendingItem, PendingKind, PendingSource, Question, QuestionOption,
};
use crate::orchestration::guard::{self, Answer, Asks};
use crate::pending::{self, Decision, WaitEnd};
use crate::server::ws;
use crate::state::AppState;

/// The name on the card of an ask for more access. Not a tool: no saved
/// permission answers it (`pending::rules`).
pub const ACCESS: &str = "Access";

/// The name on the card of a site its commands want to reach: a permission of
/// its own, as the one for web pages is for reading them alone
/// (`pending::rules`).
pub const NETWORK: &str = "Network";

/// Files a small card names; the full one shows them all.
const NAMED_MAX: usize = 5;
/// Changed lines one card shows, over all its files; it says how many more
/// there are.
const LINES_MAX: usize = 2000;
/// How long a refusal waits for its reason to be told first.
const TELL_WAIT: Duration = Duration::from_secs(10);

/// Why changing these files is dangerous, the first reason found.
pub(crate) fn danger_of(paths: &[String], cwd: Option<&str>) -> Option<String> {
    paths.iter().find_map(|p| {
        let one = PendingItem {
            tool_name: Some("Edit".into()),
            input: Some(json!({ "file_path": p })),
            ..PendingItem::default()
        };
        pending::classify_dangerous(&one, cwd)
    })
}

/// Access Codex asks for, in words a person can judge (an answer's
/// `permissions`, a command's `additionalPermissions`).
#[derive(Debug, Default, Clone, PartialEq)]
struct Wants {
    write: Vec<String>,
    read: Vec<String>,
    /// Left out of both.
    never: Vec<String>,
    network: bool,
    /// It asks for something that has no words here.
    unnamed: bool,
    /// What has words, as Codex asked it: what a yes gives.
    grant: Value,
}

impl Wants {
    fn of(asked: Option<&Value>, cwd: Option<&str>) -> Self {
        let mut w = Self::default();
        let mut grant = Map::new();
        let network = asked.and_then(|a| a.pointer("/network/enabled"));
        if network.and_then(Value::as_bool) == Some(true) {
            w.network = true;
            grant.insert("network".into(), json!({ "enabled": true }));
        }
        let files = asked.and_then(|a| a.get("fileSystem"));
        let list = |key: &str| {
            let list = files.and_then(|f| f.get(key)).and_then(Value::as_array);
            list.cloned().unwrap_or_default()
        };
        let mut given = Map::new();
        for (key, named) in [("write", &mut w.write), ("read", &mut w.read)] {
            named.extend(list(key).iter().filter_map(Value::as_str).map(String::from));
            if !named.is_empty() {
                given.insert(key.into(), json!(named));
            }
        }
        let mut entries = Vec::new();
        for e in list("entries") {
            let place = e.get("path").and_then(|p| place_named(p, cwd));
            let (place, named) = match (text(&e, "access"), place) {
                (Some("write"), Some(p)) => (p, &mut w.write),
                (Some("read"), Some(p)) => (p, &mut w.read),
                (Some("deny"), Some(p)) => (p, &mut w.never),
                // It only narrows the rest: kept, also without words.
                (Some("deny"), None) => {
                    entries.push(e);
                    continue;
                }
                _ => {
                    w.unnamed = true;
                    continue;
                }
            };
            if !named.contains(&place) {
                named.push(place);
            }
            entries.push(e);
        }
        if !entries.is_empty() {
            given.insert("entries".into(), json!(entries));
            let depth = files.and_then(|f| f.get("globScanMaxDepth"));
            if let Some(depth) = depth.filter(|d| !d.is_null()) {
                given.insert("globScanMaxDepth".into(), depth.clone());
            }
        }
        if !given.is_empty() {
            grant.insert("fileSystem".into(), Value::Object(given));
        }
        w.grant = Value::Object(grant);
        w
    }

    fn is_empty(&self) -> bool {
        self.write.is_empty() && self.read.is_empty() && !self.network
    }

    fn says(&self) -> String {
        let mut out = Vec::new();
        if !self.write.is_empty() {
            out.push(format!("change files in {}", self.write.join(", ")));
        }
        if !self.read.is_empty() {
            out.push(format!("read {}", self.read.join(", ")));
        }
        if !self.never.is_empty() {
            out.push(format!("but not {}", self.never.join(", ")));
        }
        if self.network {
            out.push("use the network".into());
        }
        out.join("; ")
    }

    /// Why giving it is dangerous: a folder counts as what it holds.
    fn danger(&self, cwd: Option<&str>) -> Option<String> {
        let env = pending::DangerEnv::current(cwd);
        let write = |p: &String| pending::sensitive_folder(p, &env);
        let read = |p: &String| pending::sensitive_reads(p, &env);
        let writes = self.write.iter().find_map(write);
        writes
            .map(|what| format!("It could change {what}."))
            .or_else(|| {
                let reads = self.read.iter().find_map(read);
                reads.map(|what| format!("It could read {what}."))
            })
    }

    fn shown(&self) -> Value {
        json!({
            "write": self.write, "read": self.read, "never": self.never,
            "network": self.network,
        })
    }
}

/// A place of Codex's sandbox as a person reads it.
fn place_named(path: &Value, cwd: Option<&str>) -> Option<String> {
    let place = path.get("value").unwrap_or(&Value::Null);
    match (text(path, "type")?, text(place, "kind")) {
        ("path", _) => text(path, "path").map(String::from),
        ("glob_pattern", _) => text(path, "pattern").map(String::from),
        ("special", Some("root")) => Some("/".into()),
        ("special", Some("slash_tmp")) => Some("/tmp".into()),
        ("special", Some("tmpdir")) => Some(std::env::temp_dir().to_string_lossy().into_owned()),
        ("special", Some("project_roots")) => {
            let folder = Path::new(cwd?).join(text(place, "subpath").unwrap_or(""));
            Some(folder.to_string_lossy().into_owned())
        }
        _ => None,
    }
}

/// The same folder, also when one of the two goes through a link.
fn same_folder(a: &str, b: &str) -> bool {
    let real = |p: &str| crate::claude::paths::canonicalize(Path::new(p)).ok();
    a == b || real(a).is_some_and(|a| Some(a) == real(b))
}

/// Why a command is dangerous for the folder it runs in: a place that must
/// not be changed, which the command itself then need not name.
fn runs_in_danger(folder: &str) -> Option<String> {
    let in_it = |name: &str| Path::new(folder).join(name).to_string_lossy().into_owned();
    danger_of(&[in_it("x"), in_it("config")], None)
        .map(|_| format!("The command runs in {folder}: what it does there matters."))
}

/// What to answer Codex, for allowed and refused.
#[derive(Debug, Clone, PartialEq)]
enum Reply {
    /// `{decision}`: a command, a change.
    Decision,
    /// The access the card names, for this turn.
    Access(Value),
    /// Answers by question id.
    Answers(Vec<(String, String)>),
    /// An app's or a server's own form.
    Form,
}

fn text<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// A question of Codex as a card, and how its answer goes back. `None`: one
/// this build does not know.
fn item_for(
    method: &str,
    params: &Value,
    owner: &str,
    running: Option<&Value>,
    cwd: Option<&str>,
) -> Option<(PendingItem, Reply)> {
    let base = |kind: PendingKind, title: String| PendingItem {
        session_id: owner.to_string(),
        kind,
        source: PendingSource::ChatGpt,
        tool_use_id: text(params, "itemId").map(str::to_string),
        title,
        ..PendingItem::default()
    };
    let reason = text(params, "reason").map(|r| clip(r, 600));
    match method {
        "item/commandExecution/requestApproval" => {
            // It wants to reach a site from inside its sandbox.
            let host = params
                .get("networkApprovalContext")
                .and_then(|n| text(n, "host"));
            if let Some(host) = host {
                let mut item = base(
                    PendingKind::Permission,
                    format!("ChatGPT wants to reach {host}"),
                );
                item.tool_name = Some(NETWORK.into());
                item.input = Some(json!({
                    "url": format!("https://{host}/"), "description": reason,
                }));
                item.detail = reason.or_else(|| Some(host.to_string()));
                return Some((item, Reply::Decision));
            }
            let command = events::plain_command(text(params, "command").unwrap_or(""));
            let runs_in = text(params, "cwd").or(cwd);
            let elsewhere = runs_in.filter(|f| !cwd.is_some_and(|cwd| same_folder(f, cwd)));
            let more = Wants::of(params.get("additionalPermissions"), runs_in);
            // A yes to it is a yes to all of that: nothing without words.
            if command.trim().is_empty() || more.unnamed {
                return None;
            }
            let title = match text(params, "kind") {
                Some("writeStdin") => "ChatGPT wants to type into a command that runs",
                _ => "ChatGPT wants to run a command",
            };
            let mut item = base(PendingKind::Permission, title.into());
            item.tool_name = Some("Bash".into());
            item.dangerous_reason = more
                .danger(runs_in)
                .or_else(|| elsewhere.and_then(runs_in_danger));
            item.dangerous = item.dangerous_reason.is_some();
            // What it would run, never only why: the small cards and the
            // phone's notification show nothing else.
            let mut says = vec![clip(&command, 600)];
            let mut input = json!({ "command": command });
            if let Some(folder) = elsewhere {
                says.push(format!("In {folder}"));
                input["cwd"] = json!(folder);
            }
            if !more.is_empty() {
                says.push(format!("It may also {}", clip(&more.says(), 600)));
                input["access"] = more.shown();
            }
            if let Some(why) = reason {
                input["description"] = json!(why);
            }
            item.detail = Some(says.join("\n"));
            item.input = Some(input);
            Some((item, Reply::Decision))
        }
        "item/fileChange/requestApproval" => {
            let changes: Vec<&Value> = running
                .and_then(|i| i.get("changes"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|c| text(c, "path").is_some())
                .collect();
            let root = text(params, "grantRoot");
            // Every file it touches: a moved one at both ends.
            let mut paths = Vec::new();
            let mut names = Vec::new();
            let mut shown = Vec::new();
            let mut room = LINES_MAX;
            for c in &changes {
                let path = text(c, "path").unwrap_or("");
                let to = events::moved_to(c, cwd);
                let (hunks, lines, more) = events::change_hunks(c, room);
                room -= lines;
                paths.push(path.to_string());
                paths.extend(to.clone());
                names.push(match &to {
                    Some(to) => format!("{path} → {to}"),
                    None => path.to_string(),
                });
                shown.push(json!({ "path": path, "to": to, "hunks": hunks, "more": more }));
            }
            // A card is as dangerous as the worst file it changes.
            let env = pending::DangerEnv::current(cwd);
            let whole = root.and_then(|r| pending::sensitive_folder(r, &env));
            let item_danger = danger_of(&paths, cwd)
                .or_else(|| whole.map(|what| format!("It could change {what}.")));
            paths.extend(root.map(String::from));
            names.extend(root.map(String::from));
            // Nobody can judge a change without its files.
            if paths.is_empty() {
                return None;
            }
            let mut item = base(
                PendingKind::Permission,
                match names.len() {
                    1 => "ChatGPT wants to change a file".into(),
                    n => format!("ChatGPT wants to change {n} files"),
                },
            );
            item.tool_name = Some("Edit".into());
            item.dangerous_reason = item_danger;
            item.dangerous = item.dangerous_reason.is_some();
            let left = names.len().saturating_sub(NAMED_MAX);
            names.truncate(NAMED_MAX);
            if left > 0 {
                names.push(format!("… +{left}"));
            }
            item.detail = Some(names.join("\n"));
            item.input = Some(json!({
                "file_path": paths.first(), "files": paths, "changes": shown,
                "description": reason,
            }));
            Some((item, Reply::Decision))
        }
        "item/permissions/requestApproval" => {
            let cwd = text(params, "cwd").or(cwd);
            // Only what the card names is given, not what this build has no
            // words for.
            let wants = Wants::of(params.get("permissions"), cwd);
            if wants.is_empty() {
                return None;
            }
            let mut item = base(
                PendingKind::Permission,
                "ChatGPT asks for more access for this answer".into(),
            );
            item.tool_name = Some(ACCESS.into());
            // The rules about sensitive places hold for each it names.
            item.dangerous_reason = wants.danger(cwd);
            item.dangerous = item.dangerous_reason.is_some();
            item.detail = Some(match &reason {
                Some(r) => format!("{}\n{r}", clip(&wants.says(), 1200)),
                None => clip(&wants.says(), 1200),
            });
            let mut input = wants.shown();
            input["description"] = json!(reason);
            item.input = Some(input);
            Some((item, Reply::Access(wants.grant)))
        }
        "item/tool/requestUserInput" => {
            let questions: Vec<(String, Question)> = params
                .get("questions")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|q| {
                    let id = text(q, "id")?.to_string();
                    Some((
                        id,
                        Question {
                            question: text(q, "question")?.to_string(),
                            header: text(q, "header").map(str::to_string),
                            options: q
                                .get("options")
                                .and_then(Value::as_array)
                                .into_iter()
                                .flatten()
                                .filter_map(|o| {
                                    Some(QuestionOption {
                                        label: text(o, "label")?.to_string(),
                                        description: text(o, "description").map(str::to_string),
                                    })
                                })
                                .collect(),
                            multi_select: false,
                        },
                    ))
                })
                .collect();
            let first = questions.first()?.1.question.clone();
            let mut item = base(PendingKind::Question, clip(&first, 240));
            item.tool_name = Some("AskUserQuestion".into());
            let ids = questions
                .iter()
                .map(|(id, q)| (id.clone(), q.question.clone()))
                .collect();
            item.questions = Some(questions.into_iter().map(|(_, q)| q).collect());
            Some((item, Reply::Answers(ids)))
        }
        "mcpServer/elicitation/request" => {
            let server = text(params, "serverName").unwrap_or("An app");
            let message = text(params, "message").map(|m| clip(m, 600));
            let mode = text(params, "mode").unwrap_or("");
            // A page to open, or a check of who the person is: that is the
            // ChatGPT app's to do.
            if !matches!(mode, "form" | "openai/form" | "openaiForm") {
                return None;
            }
            let meta = params.get("_meta").unwrap_or(&Value::Null);
            let fields = params
                .get("requestedSchema")
                .and_then(|s| s.get("properties"))
                .and_then(Value::as_object)
                .map_or(0, serde_json::Map::len);
            // An app's tool waits for a yes: nothing to fill in. Only one that
            // says which tool it is is a permission: the yes may be kept, and
            // that is for this tool alone.
            let tool = text(meta, "tool_name")
                .or_else(|| text(meta, "tool_title"))
                .filter(|_| text(meta, "codex_approval_kind").is_some());
            if let Some(tool) = tool {
                let mut item = base(
                    PendingKind::Permission,
                    format!(
                        "ChatGPT wants to use {}",
                        text(meta, "connector_name").unwrap_or(server)
                    ),
                );
                item.tool_name = Some(format!("mcp__{server}__{tool}"));
                item.detail = message;
                item.input = Some(
                    meta.get("tool_params")
                        .filter(|p| p.is_object())
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                );
                return Some((item, Reply::Form));
            }
            // A form to fill in, or a plain yes or no: a question either way,
            // which no permission answers.
            let title = if fields == 0 {
                format!("{server} asks")
            } else {
                format!("{server} asks for input")
            };
            let mut item = base(PendingKind::Elicitation, title);
            item.detail = message.clone();
            item.input = Some(json!({
                "mcpServerName": server,
                "mode": "form",
                "message": message,
                "requestedSchema": params.get("requestedSchema").cloned().unwrap_or(Value::Null),
            }));
            Some((item, Reply::Form))
        }
        _ => None,
    }
}

/// The answer in Codex's words.
fn reply_of(reply: &Reply, decision: &Decision) -> Value {
    let yes = decision.is_allow();
    match reply {
        Reply::Decision => json!({ "decision": match (yes, decision.interrupt) {
            (true, _) => "accept",
            (false, false) => "decline",
            (false, true) => "cancel",
        } }),
        Reply::Access(grant) => {
            let granted = if yes { grant.clone() } else { json!({}) };
            json!({ "permissions": granted, "scope": "turn" })
        }
        Reply::Answers(ids) => {
            let given = decision.answers.as_ref();
            let answers: serde_json::Map<String, Value> = ids
                .iter()
                .map(|(id, question)| {
                    let said = given
                        .and_then(|a| a.get(question))
                        .filter(|_| yes)
                        .cloned()
                        .or_else(|| decision.message.clone().filter(|m| !m.trim().is_empty()));
                    let said: Vec<String> = said.into_iter().collect();
                    (id.clone(), json!({ "answers": said }))
                })
                .collect();
            json!({ "answers": answers })
        }
        Reply::Form => {
            if yes {
                let content = decision
                    .content
                    .clone()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                json!({ "action": "accept", "content": content, "_meta": null })
            } else {
                json!({ "action": "decline", "content": null, "_meta": null })
            }
        }
    }
}

/// What the guard of its team says to what a role asks, before anybody is
/// ([`Answer::Ask`]: a person answers it, as in any other conversation).
fn guarded(
    state: &AppState,
    id: &str,
    method: &str,
    params: &Value,
    item: &PendingItem,
    cwd: Option<&str>,
) -> Answer {
    let input = item.input.as_ref().unwrap_or(&Value::Null);
    let places = |at: &str| -> Vec<String> {
        let named = input.pointer(at).and_then(Value::as_array);
        let named = named.into_iter().flatten().filter_map(Value::as_str);
        named.map(str::to_string).collect()
    };
    let asks = |asks: Asks<'_>, folder| guard::chatgpt_asks(state, id, asks, folder);
    match (method, item.tool_name.as_deref()) {
        ("item/fileChange/requestApproval", _) => {
            if let Some(root) = text(params, "grantRoot") {
                let write = [root.to_string()];
                return asks(Asks::Access { write: &write }, cwd);
            }
            let (files, dangerous) = (places("/files"), item.dangerous);
            let files = &files;
            asks(Asks::Changes { files, dangerous }, cwd)
        }
        // (Not one that only wants to reach a site.)
        ("item/commandExecution/requestApproval", Some("Bash")) => {
            let command = text(input, "command").unwrap_or("");
            let more = &places("/access/write");
            let folder = text(input, "cwd").or(cwd);
            asks(Asks::Command { command, more }, folder)
        }
        ("item/permissions/requestApproval", _) => {
            let write = &places("/write");
            asks(Asks::Access { write }, cwd)
        }
        _ => Answer::Ask,
    }
}

/// A no's reason as the conversation reads it: an agent's question is asked
/// about there by what it was for.
fn why_not(agent: Option<&str>, why: &str) -> String {
    match agent {
        Some(what) => format!("About what an agent of yours asked (“{what}”): {why}"),
        None => why.to_string(),
    }
}

/// Codex asks something about a conversation, or an agent of one does. On
/// the reader: the card waits in a task of its own.
pub async fn asked(state: &AppState, asked: Asked, method: &str, params: Value) {
    let threads = &state.chatgpt.threads;
    let thread = text(&params, "threadId").unwrap_or("").to_string();
    // The change it is about, as long as Codex makes it.
    let running = text(&params, "itemId").and_then(|item| threads.running_item(&thread, item));
    let owner = threads.owner_of(&thread);
    threads.cards.expect(&asked, &thread);
    let (state, method) = (state.clone(), method.to_string());
    tokio::spawn(async move {
        let threads = &state.chatgpt.threads;
        let owner = match owner {
            // A picture for a session of Claude's asks nobody.
            None if !state.chatgpt.drawing.has(&thread) => {
                super::threads::find_owner(&state, asked.process(), &thread).await
            }
            known => known,
        };
        let cwd = owner.as_deref().and_then(|id| threads.cwd_of(id));
        let made = owner
            .as_deref()
            .and_then(|id| item_for(&method, &params, id, running.as_ref(), cwd.as_deref()));
        let Some((mut item, reply)) = made else {
            tracing::debug!(
                method,
                "Codex asked something Mother Claude does not answer"
            );
            if threads.cards.take(&asked) {
                let why = "Mother Claude does not answer this.";
                state.chatgpt.rpc.refuse(&asked, why).await;
            }
            return;
        };
        let id = item.session_id.clone();
        let mut agent = None;
        if id != thread {
            // Its card outlives the conversation's own turn.
            item.agent_id = Some(thread);
            let what = item.detail.as_deref().unwrap_or(&item.title);
            agent = Some(clip(what.lines().next().unwrap_or(""), 200));
        }
        let verdict = guarded(&state, &id, &method, &params, &item, cwd.as_deref());
        if verdict != Answer::Ask {
            let mut decision = Decision::allow();
            if let Answer::Deny(why) = verdict {
                // Codex takes a no without a reason, so the reason goes in
                // before it: ChatGPT reads the two together.
                let why = why_not(agent.as_deref(), &why);
                let told = super::threads::tell_open(&state, &id, &why);
                if !matches!(tokio::time::timeout(TELL_WAIT, told).await, Ok(true)) {
                    tracing::debug!(session = %id, "why the guard refused was not told");
                }
                decision = Decision::deny(None);
            }
            if threads.cards.take(&asked) {
                let answer = reply_of(&reply, &decision);
                state.chatgpt.rpc.answer(&asked, answer).await;
            }
            return;
        }
        let (guard, rx) = pending::raise(&state, item).await;
        if !threads.cards.put(&asked, guard.id()) {
            // Codex went on without the answer while the card was made.
            return;
        }
        let end = pending::wait_end(rx, pending::DEFAULT_TIMEOUT).await;
        let waits = threads.cards.take(&asked);
        let decision = match end {
            WaitEnd::Decided(d) => d,
            WaitEnd::TimedOut => {
                guard.expire();
                Decision::deny(None)
            }
            // Withdrawn: the turn ended, or Codex has its answer.
            WaitEnd::Closed if !waits => return,
            // By somebody else, and Codex still waits.
            WaitEnd::Closed => Decision::deny(None),
        };
        state
            .chatgpt
            .rpc
            .answer(&asked, reply_of(&reply, &decision))
            .await;
        if decision.is_allow() || matches!(reply, Reply::Answers(_)) {
            return;
        }
        let said = if decision.interrupt {
            // Only a command's or a change's no ends the turn by itself.
            match reply {
                Reply::Decision => Ok(()),
                _ => super::threads::interrupt(&state, &id).await,
            }
        } else if let Some(why) = decision.message.filter(|m| !m.trim().is_empty()) {
            // Codex takes a no without a reason: the reason is a message to
            // the conversation, with the right of who wrote it.
            let why = why_not(agent.as_deref(), &why);
            super::threads::send(&state, decision.may_dangerous, &id, &why, &[])
                .await
                .map(|_| ())
        } else {
            Ok(())
        };
        if let Err(e) = said {
            tracing::debug!(session = %id, code = %e.code, "what came with a no was not told");
            let text = format!(
                "ChatGPT has the no, but the rest of the answer did not reach it: {}",
                e.message
            );
            ws::publish_notice(&state, NoticeLevel::Warning, text, Some(&id));
        }
    });
}

/// `serverRequest/resolved`: Codex does not wait for this answer any more.
pub async fn resolved(state: &AppState, process: u64, params: &Value) {
    let Some(request) = params.get("requestId") else {
        return;
    };
    let cards = &state.chatgpt.threads.cards;
    for card in cards.take_request(process, request) {
        pending::withdraw(state, &card, "answered elsewhere").await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01a2a2ff-6ce1-7232-b145-765a21c1fc48";

    fn made(method: &str, params: Value) -> (PendingItem, Reply) {
        item_for(method, &params, ID, None, Some("/work")).expect("a card")
    }

    #[test]
    fn a_command_is_asked_as_claudes_are() {
        let (item, reply) = made(
            "item/commandExecution/requestApproval",
            json!({ "itemId": "exec-1", "reason": "It needs the network.",
                "command": "/bin/zsh -lc 'curl -sI https://example.com | head -1'" }),
        );
        assert_eq!(item.tool_name.as_deref(), Some("Bash"));
        assert_eq!(item.source, PendingSource::ChatGpt);
        assert_eq!(item.tool_use_id.as_deref(), Some("exec-1"));
        let command = "curl -sI https://example.com | head -1";
        assert_eq!(item.detail.as_deref(), Some(command), "never only why");
        let input = item.input.unwrap();
        assert_eq!(input["command"], command);
        assert_eq!(input["description"], "It needs the network.");
        assert_eq!(
            reply_of(&reply, &Decision::allow()),
            json!({ "decision": "accept" })
        );
        assert_eq!(
            reply_of(&reply, &Decision::deny(None)),
            json!({ "decision": "decline" })
        );
        let stop = Decision {
            interrupt: true,
            ..Decision::deny(None)
        };
        assert_eq!(reply_of(&reply, &stop), json!({ "decision": "cancel" }));
    }

    #[test]
    fn a_site_is_asked_by_its_name() {
        let (item, _) = made(
            "item/commandExecution/requestApproval",
            json!({ "command": "curl x", "networkApprovalContext": { "host": "docs.rs", "protocol": "https" } }),
        );
        assert_eq!(item.title, "ChatGPT wants to reach docs.rs");
        assert_eq!(item.input.unwrap()["url"], "https://docs.rs/");
        // (No permission to read web pages answers it.)
        assert_eq!(item.tool_name.as_deref(), Some("Network"));
    }

    #[test]
    fn a_command_says_where_it_runs_and_what_comes_with_it() {
        let (item, reply) = made(
            "item/commandExecution/requestApproval",
            json!({ "command": "make install", "cwd": "/elsewhere/lib",
                "additionalPermissions": { "network": { "enabled": true },
                    "fileSystem": { "write": ["/opt/lib"] } } }),
        );
        assert_eq!(
            item.detail.as_deref(),
            Some(
                "make install\nIn /elsewhere/lib\nIt may also change files in /opt/lib; use the \
                 network"
            )
        );
        let input = item.input.unwrap();
        assert_eq!(input["cwd"], "/elsewhere/lib");
        assert_eq!(input["access"]["write"], json!(["/opt/lib"]));
        assert!(!item.dangerous);
        assert_eq!(reply, Reply::Decision);
        // In its own folder it need not say so.
        let (item, _) = made(
            "item/commandExecution/requestApproval",
            json!({ "command": "ls", "cwd": "/work" }),
        );
        assert_eq!(item.detail.as_deref(), Some("ls"));
        assert_eq!(item.input.unwrap(), json!({ "command": "ls" }));
        // Nor when it is the same one by another way.
        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let (real, link) = (dir.path().join("app"), dir.path().join("link"));
            std::fs::create_dir(&real).unwrap();
            std::os::unix::fs::symlink(&real, &link).unwrap();
            let params = json!({ "command": "ls", "cwd": link });
            let method = "item/commandExecution/requestApproval";
            let (item, _) = item_for(method, &params, ID, None, real.to_str()).unwrap();
            assert_eq!(item.detail.as_deref(), Some("ls"));
        }
        // As dangerous as where it runs and what comes with it.
        for params in [
            json!({ "command": "tee pre-commit", "cwd": "/work/.git/hooks" }),
            json!({ "command": "tee config", "cwd": "/home/x/.ssh" }),
            json!({ "command": "make", "additionalPermissions": {
                "fileSystem": { "write": ["/work/.git/hooks"] } } }),
        ] {
            let (item, _) = made("item/commandExecution/requestApproval", params.clone());
            assert!(
                item.dangerous && item.dangerous_reason.is_some(),
                "{params}"
            );
        }
        let (item, _) = made(
            "item/commandExecution/requestApproval",
            json!({ "command": "write_stdin --session-id 3 y", "kind": "writeStdin" }),
        );
        assert_eq!(item.title, "ChatGPT wants to type into a command that runs");
        // What it cannot say, it does not ask.
        for params in [
            json!({ "command": null, "reason": "Trust me." }),
            json!({ "command": "ls", "additionalPermissions": { "fileSystem": { "entries": [
                { "access": "write", "path": { "type": "new", "x": 1 } }] } } }),
        ] {
            let method = "item/commandExecution/requestApproval";
            assert!(
                item_for(method, &params, ID, None, Some("/work")).is_none(),
                "{params}"
            );
        }
    }

    /// A path (or what names some) as a Mac writes it, on Windows too.
    fn plain(s: &str) -> String {
        s.replace('\\', "/")
    }

    fn change(changes: Value, params: Value) -> Option<PendingItem> {
        let running = json!({ "changes": changes });
        let method = "item/fileChange/requestApproval";
        item_for(method, &params, ID, Some(&running), Some("/work")).map(|(item, _)| item)
    }

    #[test]
    fn a_change_is_as_dangerous_as_its_worst_file() {
        let card = |second: &str| {
            let first =
                json!({ "path": "/work/a.txt", "kind": { "type": "add" }, "diff": "hello\n" });
            change(json!([first, { "path": second }]), json!({})).unwrap()
        };
        let item = card("/work/.git/hooks/pre-commit");
        assert_eq!(item.title, "ChatGPT wants to change 2 files");
        assert!(item.dangerous && item.dangerous_reason.is_some());
        let item = card("/work/b.txt");
        assert!(!item.dangerous);
        let input = item.input.unwrap();
        assert_eq!(item.detail.as_deref(), Some("/work/a.txt\n/work/b.txt"));
        assert_eq!(input["files"], json!(["/work/a.txt", "/work/b.txt"]));
        assert_eq!(input["changes"][0]["hunks"][0]["lines"], json!(["+hello"]));
        assert_eq!(input["changes"][0]["more"], 0);
    }

    #[test]
    fn a_move_is_a_change_at_both_ends() {
        let to = |to: &str| {
            let kind = json!({ "type": "update", "move_path": to });
            let changes = json!([{ "path": "/work/run.sh", "kind": kind, "diff": "" }]);
            change(changes, json!({})).unwrap()
        };
        let item = to("bin/run.sh");
        assert_eq!(item.title, "ChatGPT wants to change a file");
        let says = plain(item.detail.as_deref().unwrap());
        assert_eq!(says, "/work/run.sh → /work/bin/run.sh");
        assert!(!item.dangerous);
        let input = item.input.unwrap();
        let named = |v: &Value| plain(v.as_str().unwrap());
        assert_eq!(input["files"][0], "/work/run.sh");
        assert_eq!(named(&input["files"][1]), "/work/bin/run.sh");
        assert_eq!(named(&input["changes"][0]["to"]), "/work/bin/run.sh");
        assert!(to("/work/.git/hooks/pre-commit").dangerous);
        assert!(to(".git/hooks/pre-commit").dangerous, "from its folder");
    }

    #[test]
    fn a_change_names_every_file_and_says_what_it_leaves_out() {
        let long = "x\n".repeat(LINES_MAX - 10);
        let file = |name: &str| json!({ "path": name, "kind": { "type": "add" }, "diff": long });
        let item = change(json!([file("/work/a"), file("/work/b")]), json!({})).unwrap();
        let changes = &item.input.unwrap()["changes"];
        assert_eq!(changes[0]["more"], 0);
        assert_eq!(changes[1]["more"], LINES_MAX - 20);
        let many: Vec<Value> = (0..7).map(|n| file(&format!("/work/{n}"))).collect();
        let item = change(json!(many), json!({})).unwrap();
        assert!(item.detail.unwrap().ends_with("/work/4\n… +2"));
        // One that names none is no card: there is nothing to judge.
        assert!(change(json!([]), json!({ "reason": "Trust me." })).is_none());
        // A whole folder counts as what it holds.
        let root = |r: &str| change(json!([]), json!({ "grantRoot": r })).unwrap();
        assert!(root("/work/.git/hooks").dangerous && root("/").dangerous);
        assert!(!root("/work/sub").dangerous);
    }

    #[test]
    fn more_access_is_given_as_named_and_for_this_turn() {
        let ask = |permissions: Value| {
            let params = json!({ "permissions": permissions, "reason": null });
            let method = "item/permissions/requestApproval";
            item_for(method, &params, ID, None, Some("/work"))
        };
        let (item, reply) = ask(json!({ "network": { "enabled": true },
            "fileSystem": { "read": null, "write": ["/other"] } }))
        .unwrap();
        assert_eq!(item.tool_name.as_deref(), Some(ACCESS));
        assert!(!item.dangerous);
        assert_eq!(
            item.input.unwrap(),
            json!({ "write": ["/other"], "read": [], "never": [], "network": true,
                "description": null })
        );
        let says = "change files in /other; use the network";
        assert_eq!(item.detail.as_deref(), Some(says));
        let given =
            json!({ "network": { "enabled": true }, "fileSystem": { "write": ["/other"] } });
        assert_eq!(
            reply_of(&reply, &Decision::allow()),
            json!({ "permissions": given, "scope": "turn" })
        );
        assert_eq!(
            reply_of(&reply, &Decision::deny(None)),
            json!({ "permissions": {}, "scope": "turn" })
        );
        assert!(ask(json!({})).is_none());
    }

    #[test]
    fn more_access_is_named_in_its_newer_form_too() {
        let entry = |access: &str, path: Value| json!({ "access": access, "path": path });
        let place = |kind: &str| json!({ "type": "special", "value": { "kind": kind } });
        let ask = |entries: Value| {
            let params = json!({ "cwd": "/work", "permissions": { "fileSystem": {
                "write": ["/other"], "globScanMaxDepth": 3, "entries": entries } } });
            made("item/permissions/requestApproval", params)
        };
        let known = json!([
            entry("write", json!({ "type": "path", "path": "/other" })),
            entry(
                "write",
                json!({ "type": "special",
                "value": { "kind": "project_roots", "subpath": "out" } })
            ),
            entry(
                "read",
                json!({ "type": "glob_pattern", "pattern": "/data/**" })
            ),
            entry("deny", json!({ "type": "path", "path": "/other/keys" })),
        ]);
        let (item, reply) = ask(known.clone());
        let says = "change files in /other, /work/out; read /data/**; but not /other/keys";
        assert_eq!(plain(item.detail.as_deref().unwrap()), says);
        assert!(!item.dangerous);
        assert_eq!(
            reply_of(&reply, &Decision::allow())["permissions"],
            json!({ "fileSystem": { "write": ["/other"], "entries": known, "globScanMaxDepth": 3 } })
        );
        // Everything is as dangerous as what it holds, and what has no words
        // here is not given.
        let odd = entry(
            "write",
            json!({ "type": "special", "value": { "kind": "unknown", "path": "x" } }),
        );
        let (item, reply) = ask(json!([entry("write", place("root")), odd]));
        assert!(item.dangerous);
        let given = reply_of(&reply, &Decision::allow());
        assert_eq!(
            given["permissions"]["fileSystem"]["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn its_questions_are_answered_by_their_ids() {
        let (item, reply) = made(
            "item/tool/requestUserInput",
            json!({ "questions": [
                { "id": "q1", "header": "Tone", "question": "Which tone?", "isOther": true,
                  "options": [{ "label": "Warm", "description": "Friendly" }] },
                { "id": "q2", "question": "How long?", "options": null } ] }),
        );
        assert_eq!(item.kind, PendingKind::Question);
        assert_eq!(item.questions.as_ref().unwrap().len(), 2);
        let said = Decision {
            answers: Some([("Which tone?".to_string(), "Warm".to_string())].into()),
            ..Decision::allow()
        };
        assert_eq!(
            reply_of(&reply, &said),
            json!({ "answers": { "q1": { "answers": ["Warm"] }, "q2": { "answers": [] } } })
        );
    }

    #[test]
    fn an_apps_tool_is_a_yes_or_no() {
        let (item, reply) = made(
            "mcpServer/elicitation/request",
            json!({ "serverName": "codex_apps", "mode": "form", "message": "Create the issue?",
                "_meta": { "codex_approval_kind": "mcp_tool_call", "tool_name": "issue_create",
                    "connector_name": "GitHub", "tool_params": { "title": "x" } },
                "requestedSchema": { "type": "object", "properties": {} } }),
        );
        assert_eq!(item.kind, PendingKind::Permission);
        assert_eq!(item.title, "ChatGPT wants to use GitHub");
        assert_eq!(
            item.tool_name.as_deref(),
            Some("mcp__codex_apps__issue_create")
        );
        assert_eq!(reply_of(&reply, &Decision::allow())["action"], "accept");
        assert_eq!(reply_of(&reply, &Decision::deny(None))["action"], "decline");

        let (item, _) = made(
            "mcpServer/elicitation/request",
            json!({ "serverName": "x", "mode": "form", "message": "Which one?",
                "requestedSchema": { "type": "object", "properties": { "a": { "type": "string" } } } }),
        );
        assert_eq!(item.kind, PendingKind::Elicitation);
        assert_eq!(item.input.unwrap()["message"], "Which one?");

        // A plain yes or no is a question of its own each time: a permission
        // for one would answer every later one of that server unseen.
        for meta in [
            json!({}),
            json!({ "codex_approval_kind": "mcp_tool_call" }),
            json!({ "tool_name": "drop" }),
        ] {
            let (item, reply) = made(
                "mcpServer/elicitation/request",
                json!({ "serverName": "db", "mode": "form", "message": "Drop table users?",
                    "_meta": meta, "requestedSchema": { "type": "object", "properties": {} } }),
            );
            assert_eq!(item.kind, PendingKind::Elicitation);
            assert_eq!(item.tool_name, None);
            assert_eq!(item.title, "db asks");
            assert_eq!(item.detail.as_deref(), Some("Drop table users?"));
            assert_eq!(reply_of(&reply, &Decision::allow())["action"], "accept");
            assert_eq!(reply_of(&reply, &Decision::deny(None))["action"], "decline");
        }
    }

    #[test]
    fn what_it_does_not_know_is_no_card() {
        for (method, params) in [
            ("item/tool/call", json!({})),
            (
                "mcpServer/elicitation/request",
                json!({ "mode": "url", "url": "https://x" }),
            ),
            ("item/tool/requestUserInput", json!({ "questions": [] })),
            ("something/new", json!({})),
        ] {
            assert!(
                item_for(method, &params, ID, None, None).is_none(),
                "{method}"
            );
        }
    }
}
