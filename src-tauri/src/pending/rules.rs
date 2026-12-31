//! Permissions: what Claude may do without asking (docs/PERMISSIONS.md).
//!
//! A rule names a kind of action — a session's tool call (a tool family:
//! `Bash`, `PowerShell`, `Edit` (Edit, Write, MultiEdit, NotebookEdit),
//! `Read` (Read, Glob, Grep, LS), `WebFetch` (and `page_read`), `WebSearch`,
//! `Network` (what a ChatGPT conversation's commands reach), or one exact
//! tool), a command a session runs on another computer, a task it hands to
//! one, talking to other sessions (`session_read`, `session_send`,
//! `session_ask`, `session_start`) — and where it applies: one session,
//! every session in a project folder, or the whole computer (for runs and
//! tasks: the computer they run on). Patterns narrow it: the first words
//! of a command (at a word
//! boundary, as the standing grants for runs had it: `cargo test` covers
//! `cargo test --lib`, never `cargo test-foo`, and no pattern covers a
//! command holding a shell metacharacter), files as globs relative to the
//! session's folder, or sites.
//!
//! [`super::raise`] asks [`Rules::covering`] before it shows a card, and a
//! rule's answer is an *allow* as if the user had given it (the resolution
//! names the rule, `ResolverKind::Permission`). A rule never covers a
//! dangerous item — the classifier's word is final, so those always ask —
//! nor anything while the rules are paused. The one exception is talking
//! to a session that runs without permission prompts: a rule for talking to
//! other sessions that says so (`ungated`, saved only with the dangerous
//! right) covers it; and what Claude Code itself still asks in Bypass
//! permissions, where the user never wants to be asked (`RuleKind::Unasked`,
//! read by [`super::unasked`] alone). What goes between Claude and ChatGPT
//! leaves for the
//! other one's company, so only a rule that says so (`crossing`, saved from
//! a card that said it, or in Settings) covers that either. Answering a card
//! with `remember` makes one: for one
//! session by anyone who may answer it, for a project or the computer only
//! with the dangerous right (a standing grant, [`super::is_dangerous`]).
//!
//! Talking to other sessions has no patterns but one: the other session of
//! a rule *between two sessions* (its own session and the one its pattern
//! names, both ways; `PatternKind::Session`, for one session only). The
//! same rules answer Claude Code's own prompt for Mother Claude's session
//! tools ([`session_tool_ask`]), so a call they cover asks nothing at all;
//! rules for runs and tasks on another computer answer the ones for its
//! tools there ([`machine_tool_asks`]).
//!
//! Kept in `<app data>/permissions.json` (0600, written whole and
//! atomically), read entry by entry: one this build cannot read is skipped.
//! The standing grants for runs of v0.11–v0.13
//! (`machines/run-grants.json`) are taken over once, as rules for their
//! project.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chatgpt::approvals::NETWORK;
use crate::claude::model::{
    GrantOffer, PatternKind, PendingItem, PendingKind, PendingSource, RuleKind, RuleScope,
};
use crate::machines::work::grants as cmd;
use crate::orchestration::copies::counts_as;

/// The file, in the app data dir.
pub const FILE: &str = "permissions.json";
/// Its format.
pub const VERSION: u32 = 1;
/// Rules kept at most (the least recently used goes first).
pub const MAX_RULES: usize = 500;
/// Patterns of one rule at most.
pub const MAX_PATTERNS: usize = 20;
/// The longest pattern.
pub const MAX_PATTERN: usize = 200;
/// A rule for one session that nothing used for this long is dropped:
/// transcripts are pruned after 30 days.
pub const SESSION_RULE_MS: i64 = 30 * 24 * 3600 * 1000;

/// One rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    /// `pr_` and 12 hex characters.
    pub id: String,
    pub kind: RuleKind,
    /// `kind: tool`: the tool family ([`family_of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Empty: any.
    #[serde(default)]
    pub patterns: Vec<String>,
    pub scope: RuleScope,
    /// The session it was made in (what `scope: session` names).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub session_name: String,
    /// Its project folder (what `scope: project` names).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project_name: String,
    /// `kind: run | task`: the computer they run on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub machine_name: String,
    /// `kind: sessions`: it also covers talking to sessions that run without
    /// permission prompts (whatever they are told runs with nobody
    /// approving it), which is dangerous — saved only with the dangerous
    /// right.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ungated: bool,
    /// `kind: sessions`: it also covers what goes between Claude and
    /// ChatGPT (the other one's company then sees it).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub crossing: bool,
    /// `kind: sessions` between two sessions: the other one's name, as it
    /// was when the rule was made (its pattern is its id).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub with_name: String,
    /// Epoch ms.
    pub created_at: i64,
    /// Who saved it (a name).
    #[serde(default)]
    pub created_by: String,
    #[serde(default)]
    pub used_at: Option<i64>,
    #[serde(default)]
    pub uses: u64,
}

/// What a card asks, as a rule reads it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ask<'a> {
    pub kind: RuleKind,
    /// `kind: tool`: the tool's exact name.
    pub tool: Option<&'a str>,
    pub session: &'a str,
    /// The session's folder: what path patterns are relative to.
    pub folder: Option<&'a str>,
    /// Its project folder ([`project_of`] for a tool call, the project's top
    /// for a run or a task): what `scope: project` compares.
    pub project: Option<&'a str>,
    /// `kind: run | task`: the computer.
    pub machine: Option<&'a str>,
    /// What patterns read: the command, the file, the site; talking to
    /// other sessions: the session it talks to (`None`: a start).
    pub subject: Option<&'a str>,
    /// One call that changes several files ([`others_of`]): the others.
    /// Patterns must name each of them.
    pub others: &'a [String],
    /// `kind: sessions`: the session it talks to runs without permission
    /// prompts — only an `ungated` rule covers it.
    pub unprompted: bool,
    /// `kind: sessions`: one of the two is Claude's, the other ChatGPT's —
    /// only a `crossing` rule covers it.
    pub crossing: bool,
    /// `kind: sessions`: Claude Code's own prompt for a session tool, before
    /// the session it talks to is known (Mother Claude's card decides that
    /// next): a rule between two sessions covers its two sessions' calls.
    /// `kind: run | task`: a look at one that was allowed already, on
    /// whichever computer it is.
    pub any_target: bool,
}

/// Why a rule could not be made or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleError {
    /// A pattern, a scope or the request does not fit (422).
    Invalid(String),
    NotFound,
}

impl std::fmt::Display for RuleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuleError::Invalid(m) => f.write_str(m),
            RuleError::NotFound => f.write_str("No such permission."),
        }
    }
}

pub fn is_rule_id(s: &str) -> bool {
    s.strip_prefix("pr_")
        .is_some_and(|h| h.len() == 12 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn new_rule_id() -> String {
    let hex: String = crate::server::auth::random_bytes(6)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("pr_{hex}")
}

fn now() -> i64 {
    crate::claude::registry::now_ms()
}

// ─────────────────────────────── what a rule names ───────────────────────────────

/// The family a tool's calls belong to — what a rule for it names: the
/// file-changing tools are one, the file-reading ones another; and a web page is
/// one, whichever way it is read.
pub fn family_of(tool: &str) -> &str {
    match tool {
        page if crate::pages::is_tool(page) => "WebFetch",
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => "Edit",
        "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" => "Read",
        other => other,
    }
}

/// What a pattern names for a rule of `kind` (`tool`: its family); `None`:
/// it takes none.
pub fn pattern_kind(kind: RuleKind, tool: Option<&str>) -> Option<PatternKind> {
    match kind {
        RuleKind::Run => Some(PatternKind::Command),
        RuleKind::Sessions => Some(PatternKind::Session),
        RuleKind::Task | RuleKind::Unasked => None,
        RuleKind::Tool => match tool? {
            "Bash" | "PowerShell" => Some(PatternKind::Command),
            "Edit" | "Read" => Some(PatternKind::Path),
            "WebFetch" | NETWORK => Some(PatternKind::Domain),
            _ => None,
        },
    }
}

/// The host of a URL (`docs.rs/tokio` is one), lower case, without a trailing dot.
fn host_of(url: &str) -> Option<String> {
    let u = url::Url::parse(&crate::pages::in_full(url)).ok()?;
    let h = u.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    (!h.is_empty()).then_some(h)
}

/// What a tool call's patterns read: its command, its file, its site.
pub fn subject_of(tool: &str, input: &Value) -> Option<String> {
    let s = |k: &str| {
        input
            .get(k)
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .map(str::to_string)
    };
    match family_of(tool) {
        "Bash" | "PowerShell" => s("command"),
        "Edit" => s("file_path").or_else(|| s("notebook_path")),
        "Read" => s("file_path")
            .or_else(|| s("notebook_path"))
            .or_else(|| s("path")),
        "WebFetch" | NETWORK => s("url").and_then(|u| host_of(&u)),
        _ => None,
    }
}

/// Every file of a change of several (`files`: a ChatGPT conversation asks
/// about them together, `chatgpt::approvals`): a pattern that names one says
/// nothing about the rest.
pub fn others_of(tool: &str, input: &Value) -> Vec<String> {
    if family_of(tool) != "Edit" {
        return Vec::new();
    }
    input
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        // Not a name: one no pattern matches.
        .map(|f| f.as_str().unwrap_or_default().to_string())
        .collect()
}

/// `pattern` as rules keep it, or why it cannot be one.
pub fn clean_pattern(kind: PatternKind, raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("A pattern can't be empty.".into());
    }
    if t.chars().count() > MAX_PATTERN {
        return Err(format!("A pattern has at most {MAX_PATTERN} characters."));
    }
    match kind {
        PatternKind::Command => {
            // `cargo test *` and `cargo test*` mean what `cargo test` does.
            let t = t.strip_suffix('*').map(str::trim_end).unwrap_or(t);
            if cmd::has_metachar(t) {
                return Err(
                    "A command pattern can't hold ; & | ` $ ( ) { } < > or a line break.".into(),
                );
            }
            let p = cmd::clean_prefix(t)
                .ok_or_else(|| "Name the command's first words, e.g. cargo test.".to_string())?;
            let first = p.split(' ').next().unwrap_or_default();
            if cmd::is_shell(first) {
                return Err(format!(
                    "{first} runs whatever it is given: allow every command instead, or name the \
                     program it runs."
                ));
            }
            if cmd::is_interpreter(first) && !p.contains(' ') {
                return Err(format!(
                    "{first} alone runs any code: add what it runs, e.g. {first} -m pytest or \
                     {first} scripts/build.js."
                ));
            }
            Ok(p)
        }
        PatternKind::Path => {
            let t = t.replace('\\', "/");
            let t = t.strip_prefix("./").unwrap_or(&t).to_string();
            if !crate::orchestration::templates::is_inside_relative(&t) {
                return Err(
                    "A file pattern is relative to the session's folder (no leading /, ~ or ..), \
                     e.g. src/** or *.md."
                        .into(),
                );
            }
            if t.matches("**").count() > 4 {
                return Err("A file pattern has at most four **.".into());
            }
            Ok(t)
        }
        PatternKind::Domain => {
            let t = t.to_ascii_lowercase();
            // A pasted address: its host.
            let t = if t.contains("://") {
                host_of(&t).ok_or_else(|| "Name a site, e.g. docs.rs.".to_string())?
            } else {
                t.trim_end_matches('/').trim_end_matches('.').to_string()
            };
            let host = t.strip_prefix("*.").unwrap_or(&t);
            let ok = !host.is_empty()
                && host.len() <= 253
                && (host.contains('.') || host == "localhost")
                && host.split('.').all(|l| {
                    !l.is_empty()
                        && !l.starts_with('-')
                        && !l.ends_with('-')
                        && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                });
            if !ok {
                return Err("Name a site, e.g. docs.rs or *.github.com.".into());
            }
            Ok(t)
        }
        PatternKind::Session => {
            let t = t.to_ascii_lowercase();
            if !crate::claude::ids::is_session_id(&t) {
                return Err("Name the other session by its id.".into());
            }
            Ok(t)
        }
    }
}

/// The patterns as a rule keeps them (each cleaned, each once), or why not.
pub fn clean_patterns(kind: Option<PatternKind>, raw: &[String]) -> Result<Vec<String>, String> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let Some(kind) = kind else {
        return Err("This kind of permission takes no patterns.".into());
    };
    if raw.len() > MAX_PATTERNS {
        return Err(format!("At most {MAX_PATTERNS} patterns."));
    }
    let mut out: Vec<String> = Vec::new();
    for p in raw {
        let c = clean_pattern(kind, p)?;
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok(out)
}

/// Whether `file` (absolute, or relative to `base`) is one a path pattern
/// names: inside `base` (the session's folder), the glob naming it or a
/// folder it is in.
fn path_matches(pattern: &str, file: &str, base: &str) -> bool {
    use crate::orchestration::guard::{glob_matches, resolve, Parts};
    let Some(root) = Parts::absolute(base) else {
        return false;
    };
    let Some(p) = resolve(file, Some(&root), None) else {
        return false;
    };
    let Some(rel) = p.below(&root) else {
        return false;
    };
    glob_matches(
        pattern,
        &rel,
        crate::claude::paths::is_windows_absolute(base),
    )
}

/// `docs.rs` names that site; `*.github.com` its subdomains.
fn domain_matches(pattern: &str, host: &str) -> bool {
    match pattern.strip_prefix("*.") {
        Some(suffix) => host
            .strip_suffix(suffix)
            .is_some_and(|rest| rest.ends_with('.') && rest.len() > 1),
        None => host == pattern,
    }
}

/// Whether one of `patterns` names all that `ask` is about.
fn patterns_match(kind: PatternKind, patterns: &[String], ask: &Ask) -> bool {
    let named = |subject: &str| {
        patterns
            .iter()
            .any(|p| pattern_matches(kind, p, subject, ask.folder))
    };
    ask.subject.is_some_and(named) && ask.others.iter().all(|o| named(o))
}

fn pattern_matches(kind: PatternKind, pattern: &str, subject: &str, folder: Option<&str>) -> bool {
    match kind {
        PatternKind::Command => cmd::prefix_matches(pattern, subject),
        PatternKind::Path => folder.is_some_and(|base| path_matches(pattern, subject, base)),
        PatternKind::Domain => domain_matches(pattern, subject),
        PatternKind::Session => pattern == subject,
    }
}

/// Whether a rule between two sessions (its own session and the ones its
/// patterns name) allows what `a` asks: one of them talking to the other,
/// either way — never a start, never a third session.
fn between_applies(r: &Rule, a: &Ask) -> bool {
    let Some(mine) = r.session.as_deref() else {
        return false;
    };
    let named = |id: &str| r.patterns.iter().any(|p| p == id);
    if a.any_target {
        return a.session == mine || named(a.session);
    }
    let Some(to) = a.subject else {
        return false;
    };
    (a.session == mine && named(to)) || (named(a.session) && to == mine)
}

/// How narrow a scope is: the narrowest rule that allows something is the
/// one credited with it.
fn rank(s: RuleScope) -> u8 {
    match s {
        RuleScope::Session => 3,
        RuleScope::Project => 2,
        RuleScope::Computer => 1,
    }
}

/// Whether `r` allows what `a` asks.
pub fn applies(r: &Rule, a: &Ask) -> bool {
    if r.kind != a.kind {
        return false;
    }
    match r.kind {
        RuleKind::Tool => {
            if r.tool.as_deref() != a.tool.map(family_of) || r.machine.is_some() {
                return false;
            }
        }
        RuleKind::Run | RuleKind::Task => {
            if r.machine.is_none() || (!a.any_target && r.machine.as_deref() != a.machine) {
                return false;
            }
        }
        // Whichever session it talks to, here or on another computer.
        RuleKind::Sessions => {
            if r.machine.is_some() || r.tool.is_some() {
                return false;
            }
            // A session that runs without permission prompts: only a rule
            // that says so.
            if a.unprompted && !r.ungated {
                return false;
            }
            // Between Claude and ChatGPT: only one that says so.
            if a.crossing && !r.crossing {
                return false;
            }
            if !r.patterns.is_empty() {
                return r.scope == RuleScope::Session && between_applies(r, a);
            }
        }
        // Whatever the call is: [`super::unasked`] says which may go so.
        RuleKind::Unasked => {
            if r.machine.is_some() || r.tool.is_some() {
                return false;
            }
        }
    }
    let here = match r.scope {
        RuleScope::Session => r.session.as_deref() == Some(a.session),
        RuleScope::Project => match (r.project.as_deref(), a.project) {
            (Some(p), Some(q)) => {
                crate::claude::paths::same_path(p, q)
                    || crate::claude::paths::same_path(p, &counts_as(q))
            }
            _ => false,
        },
        RuleScope::Computer => true,
    };
    if !here {
        return false;
    }
    if r.patterns.is_empty() || a.any_target {
        return true;
    }
    match pattern_kind(r.kind, r.tool.as_deref()) {
        Some(kind) => patterns_match(kind, &r.patterns, a),
        None => false,
    }
}

// ─────────────────────────────── words ───────────────────────────────

/// What a rule's kind allows, in words ("commands", "file edits",
/// "commands on MacBook").
pub fn what(kind: RuleKind, tool: Option<&str>, machine_name: &str) -> String {
    match kind {
        RuleKind::Run => format!("commands on {machine_name}"),
        RuleKind::Task => format!("tasks on {machine_name}"),
        RuleKind::Sessions => "talking to other sessions".into(),
        RuleKind::Unasked => "never asking in Bypass permissions".into(),
        RuleKind::Tool => match tool.unwrap_or_default() {
            "Bash" => "commands".into(),
            "PowerShell" => "PowerShell commands".into(),
            "Edit" => "file edits".into(),
            "Read" => "file reads".into(),
            "WebFetch" => "web pages".into(),
            NETWORK => "sites its commands reach".into(),
            "WebSearch" => "web searches".into(),
            other => format!("{other} calls"),
        },
    }
}

/// One line for a rule: what it allows, like which patterns, where
/// ("commands like cargo test in shop").
pub fn describe(r: &Rule) -> String {
    if r.kind == RuleKind::Sessions && !r.patterns.is_empty() {
        let quoted = |n: &str, or: &str| {
            if n.trim().is_empty() {
                or.to_string()
            } else {
                format!("“{n}”")
            }
        };
        return format!(
            "talking between {} and {}{}",
            quoted(&r.session_name, "this session"),
            quoted(&r.with_name, "another session"),
            if r.ungated {
                ", even without permission prompts"
            } else {
                ""
            }
        );
    }
    let what = what(r.kind, r.tool.as_deref(), &r.machine_name);
    let like = if r.patterns.is_empty() {
        String::new()
    } else {
        format!(" like {}", r.patterns.join(", "))
    };
    let place = match (r.kind, r.scope) {
        // Who talks: the session, its project's sessions, any session here.
        (RuleKind::Sessions, RuleScope::Session) => "from this session".to_string(),
        (RuleKind::Sessions, RuleScope::Project) if !r.project_name.is_empty() => {
            format!("from {}", r.project_name)
        }
        (RuleKind::Sessions, RuleScope::Project) => "from this project".to_string(),
        (RuleKind::Sessions, RuleScope::Computer) => format!(
            "from any session on this {}",
            crate::claude::paths::machine_noun()
        ),
        (_, RuleScope::Session) => "in this session".to_string(),
        (_, RuleScope::Project) if !r.project_name.is_empty() => format!("in {}", r.project_name),
        (_, RuleScope::Project) => "in this project".to_string(),
        (RuleKind::Tool | RuleKind::Unasked, RuleScope::Computer) => format!(
            "everywhere on this {}",
            crate::claude::paths::machine_noun()
        ),
        (RuleKind::Run | RuleKind::Task, RuleScope::Computer) => "from any project".to_string(),
    };
    let also = if r.crossing {
        ", also between Claude and ChatGPT"
    } else {
        ""
    };
    let even = if r.ungated {
        ", even to sessions without permission prompts"
    } else {
        ""
    };
    format!("{what}{like} {place}{also}{even}")
}

// ─────────────────────────────── offers ───────────────────────────────

/// The project folder a session's folder belongs to: the repository's top
/// above it (a worktree under `.claude/worktrees/` belongs to the project
/// it is in), else the folder itself. A copy of a project counts as that
/// project ([`counts_as`]).
pub fn project_of(folder: &str) -> String {
    counts_as(&top_of(folder))
}

fn top_of(folder: &str) -> String {
    let p = Path::new(folder);
    // `<project>/.claude/worktrees/<name>`: the project.
    let comps: Vec<_> = p.components().collect();
    for i in 0..comps.len().saturating_sub(2) {
        let a = comps[i].as_os_str().to_string_lossy();
        let b = comps[i + 1].as_os_str().to_string_lossy();
        if a == ".claude" && b == "worktrees" && i > 0 {
            let top: PathBuf = comps[..i].iter().collect();
            return top.display().to_string();
        }
    }
    let mut cur = Some(p);
    while let Some(dir) = cur {
        if dir.join(".git").exists() {
            return dir.display().to_string();
        }
        cur = dir.parent();
    }
    folder.to_string()
}

/// The patterns a card offers to start from: the command's first words,
/// the file's folder, the site.
pub fn suggest(
    kind: Option<PatternKind>,
    subject: Option<&str>,
    folder: Option<&str>,
) -> Vec<String> {
    let (Some(kind), Some(subject)) = (kind, subject) else {
        return Vec::new();
    };
    match kind {
        PatternKind::Command => cmd::suggested_prefix(subject).into_iter().collect(),
        PatternKind::Domain | PatternKind::Session => vec![subject.to_string()],
        PatternKind::Path => {
            use crate::orchestration::guard::{resolve, Parts};
            let Some(root) = folder.and_then(Parts::absolute) else {
                return Vec::new();
            };
            let Some(rel) = resolve(subject, Some(&root), None).and_then(|p| p.below(&root)) else {
                return Vec::new();
            };
            let pattern = match rel.split_last() {
                Some((_, dirs)) if !dirs.is_empty() => format!("{}/**", dirs.join("/")),
                Some((name, _)) => name.clone(),
                None => return Vec::new(),
            };
            clean_pattern(PatternKind::Path, &pattern)
                .ok()
                .into_iter()
                .collect()
        }
    }
}

/// The patterns that name every file of a change: each file's own, each
/// once — none at all when one of them has none (a file outside the folder).
fn suggest_all(
    kind: Option<PatternKind>,
    subject: Option<&str>,
    others: &[String],
    folder: Option<&str>,
) -> Vec<String> {
    let mut out = suggest(kind, subject, folder);
    if out.is_empty() {
        return out;
    }
    for other in others {
        let Some(p) = suggest(kind, Some(other), folder).pop() else {
            return Vec::new();
        };
        if !out.contains(&p) {
            out.push(p);
        }
    }
    if out.len() > MAX_PATTERNS {
        return Vec::new();
    }
    out
}

/// The sources whose tool calls a rule may answer (runs and tasks bring
/// their own offer; the browser's are always dangerous and have grants of
/// their own; an observed prompt cannot be answered).
pub(super) fn tool_source(s: PendingSource) -> bool {
    matches!(
        s,
        PendingSource::Owned
            | PendingSource::Hook
            | PendingSource::Bridge
            | PendingSource::Sidecar
            | PendingSource::ChatGpt
    )
}

/// Whether the answer to `item` can be remembered: a tool's call it can —
/// not a ChatGPT conversation's ask for more access, which is about one
/// answer and may name folders and the network together.
fn rememberable(item: &PendingItem) -> bool {
    item.kind == PendingKind::Permission
        && tool_source(item.source)
        && !(item.source == PendingSource::ChatGpt
            && item.tool_name.as_deref() == Some(crate::chatgpt::approvals::ACCESS))
}

/// Mother Claude's own tools a session finds, reads, messages, asks and
/// starts other sessions with, or has ChatGPT make a picture with
/// (`mcp::sessions`), by the name Claude Code asks about them.
pub fn is_session_tool(tool: &str) -> bool {
    always_crosses(tool)
        || tool
            .strip_prefix(crate::mcp::plugin::TOOL_PREFIX)
            .is_some_and(|t| {
                matches!(
                    t,
                    "session_list"
                        | "session_read"
                        | "session_send"
                        | "session_ask"
                        | "session_start"
                )
            })
}

/// The one of them whose every call goes from Claude to ChatGPT.
fn always_crosses(tool: &str) -> bool {
    tool.strip_prefix(crate::mcp::plugin::TOOL_PREFIX) == Some("image_create")
}

/// Claude Code's own prompt for one of Mother Claude's session tools, as a
/// rule for talking to other sessions reads it: whichever session it is
/// about (Mother Claude's own card for the call decides that, and whether
/// it is dangerous), from this session in `project`.
pub fn session_tool_ask<'a>(item: &'a PendingItem, project: Option<&'a str>) -> Option<Ask<'a>> {
    if item.kind != PendingKind::Permission || !tool_source(item.source) {
        return None;
    }
    let tool = item.tool_name.as_deref()?;
    if !is_session_tool(tool) {
        return None;
    }
    Some(Ask {
        kind: RuleKind::Sessions,
        session: &item.session_id,
        folder: project,
        project,
        any_target: true,
        crossing: always_crosses(tool),
        ..Default::default()
    })
}

/// Claude Code's own prompt for one of Mother Claude's tools for the user's
/// other computers, as a rule for runs or tasks there reads it, so what the
/// rule covers asks nothing at all: `machine_run` with its command and
/// `machine_task` on the computer `machine` (its id), and the tools that
/// look at one or stop it, whichever it is — as is one that is still to be
/// chosen (`any`, `has:docker`). Mother Claude's own ask for the run or the
/// task still decides on its own.
pub fn machine_tool_asks<'a>(
    item: &'a PendingItem,
    project: Option<&'a str>,
    machine: Option<&'a str>,
) -> Vec<Ask<'a>> {
    let tool = item
        .tool_name
        .as_deref()
        .and_then(|t| t.strip_prefix(crate::mcp::plugin::TOOL_PREFIX));
    let (Some(tool), true) = (
        tool,
        item.kind == PendingKind::Permission && tool_source(item.source),
    ) else {
        return Vec::new();
    };
    let input = |k: &str| item.input.as_ref()?.get(k)?.as_str();
    let ask = |kind: RuleKind| Ask {
        kind,
        session: &item.session_id,
        folder: project,
        project,
        ..Default::default()
    };
    let open = machine.is_some_and(|m| crate::machines::choice::Needs::read(m).is_some());
    match (tool, machine) {
        ("machine_run" | "machine_task", Some(_)) if open => vec![Ask {
            any_target: true,
            ..ask(match tool {
                "machine_run" => RuleKind::Run,
                _ => RuleKind::Task,
            })
        }],
        ("machine_run", Some(m)) => vec![Ask {
            machine: Some(m),
            subject: input("command").map(str::trim),
            ..ask(RuleKind::Run)
        }],
        ("machine_task", Some(m)) => vec![Ask {
            machine: Some(m),
            ..ask(RuleKind::Task)
        }],
        ("machine_output", _) if brings_files(item) => Vec::new(),
        (
            "machine_list" | "machine_wait" | "machine_output" | "machine_cancel" | "machine_hold",
            _,
        ) => [RuleKind::Run, RuleKind::Task]
            .map(|kind| Ask {
                any_target: true,
                ..ask(kind)
            })
            .into(),
        _ => Vec::new(),
    }
}

/// Mother Claude's `machine_output` with a folder for the files of a run
/// (`into`): not a look at a run, but a change of the session's own files,
/// whichever they are.
fn brings_files(item: &PendingItem) -> bool {
    let tool = item.tool_name.as_deref().unwrap_or_default();
    let into = item.input.as_ref().and_then(|i| i.get("into"));
    tool.strip_prefix(crate::mcp::plugin::TOOL_PREFIX) == Some("machine_output")
        && into
            .and_then(Value::as_str)
            .is_some_and(|i| !i.trim().is_empty())
}

/// The tool a call counts as.
fn tool_of(item: &PendingItem) -> Option<&str> {
    match brings_files(item) {
        true => Some("Write"),
        false => item.tool_name.as_deref().filter(|t| !t.is_empty()),
    }
}

/// What a session's tool call asks, as rules read it (`folder`: the
/// session's, `project`: [`project_of`] it, `subject`: [`subject_of`],
/// `others`: [`others_of`]).
pub fn ask_of<'a>(
    item: &'a PendingItem,
    folder: Option<&'a str>,
    project: Option<&'a str>,
    subject: Option<&'a str>,
    others: &'a [String],
) -> Option<Ask<'a>> {
    if !rememberable(item) {
        return None;
    }
    let tool = tool_of(item)?;
    Some(Ask {
        kind: RuleKind::Tool,
        tool: Some(tool),
        session: &item.session_id,
        folder,
        project,
        machine: None,
        subject,
        others,
        ..Default::default()
    })
}

/// The offer on a session's tool-call card: its tool family, the patterns
/// to start from, the session and its project; blocked when it is
/// dangerous.
pub fn tool_offer(
    item: &PendingItem,
    folder: Option<&str>,
    session_name: Option<String>,
) -> Option<GrantOffer> {
    if !rememberable(item) {
        return None;
    }
    let tool = tool_of(item)?;
    let project = folder.map(project_of);
    if is_session_tool(tool) {
        // Mother Claude's session tools: remembered as talking to other
        // sessions, which also answers Mother Claude's own card for them.
        return Some(GrantOffer {
            kind: RuleKind::Sessions,
            session: item.session_id.clone(),
            session_name,
            project_name: project
                .as_deref()
                .map(crate::machines::setup::folders::name_of),
            project,
            crossing: always_crosses(tool),
            blocked: item
                .dangerous
                .then(|| "Dangerous actions always ask: this one can't be remembered.".to_string()),
            ..Default::default()
        });
    }
    let family = family_of(tool).to_string();
    let kind = pattern_kind(RuleKind::Tool, Some(&family));
    let subject = item.input.as_ref().and_then(|i| subject_of(tool, i));
    let others = item
        .input
        .as_ref()
        .map(|i| others_of(tool, i))
        .unwrap_or_default();
    Some(GrantOffer {
        kind: RuleKind::Tool,
        suggested: suggest_all(kind, subject.as_deref(), &others, folder),
        patterns: kind,
        tool: Some(family),
        session: item.session_id.clone(),
        session_name,
        project_name: project
            .as_deref()
            .map(crate::machines::setup::folders::name_of),
        project,
        machine: None,
        machine_name: None,
        blocked: item
            .dangerous
            .then(|| "Dangerous actions always ask: this one can't be remembered.".to_string()),
        ..Default::default()
    })
}

/// A rule from a card's offer, the scope and the patterns its answer chose
/// (`by`: who saved it).
pub fn rule_from_offer(
    offer: &GrantOffer,
    scope: RuleScope,
    patterns: &[String],
    by: &str,
) -> Result<Rule, RuleError> {
    if let Some(why) = &offer.blocked {
        return Err(RuleError::Invalid(why.clone()));
    }
    if scope == RuleScope::Project && offer.project.is_none() {
        return Err(RuleError::Invalid(
            "This session has no project folder: choose this session or every project.".into(),
        ));
    }
    if matches!(offer.kind, RuleKind::Run | RuleKind::Task) && offer.machine.is_none() {
        return Err(RuleError::Invalid(
            "The card names no computer to allow.".into(),
        ));
    }
    let patterns = clean_patterns(pattern_kind(offer.kind, offer.tool.as_deref()), patterns)
        .map_err(RuleError::Invalid)?;
    let (ungated, with_name) = if offer.kind != RuleKind::Sessions {
        (false, String::new())
    } else if patterns.is_empty() {
        (offer.ungated, String::new())
    } else {
        // Between this session and the one the card talks to: that one
        // only, and for this session only.
        let with = offer
            .with
            .as_ref()
            .filter(|w| patterns.len() == 1 && patterns[0] == w.id.to_ascii_lowercase())
            .ok_or_else(|| {
                RuleError::Invalid(
                    "This card can only remember talking with the session it names.".into(),
                )
            })?;
        if scope != RuleScope::Session {
            return Err(RuleError::Invalid(
                "Talking with one session is remembered for this session only.".into(),
            ));
        }
        (with.ungated, with.name.clone())
    };
    Ok(Rule {
        id: new_rule_id(),
        kind: offer.kind,
        tool: offer.tool.clone().filter(|_| offer.kind == RuleKind::Tool),
        patterns,
        scope,
        session: Some(offer.session.clone()),
        session_name: offer.session_name.clone().unwrap_or_default(),
        project: offer.project.clone(),
        project_name: offer.project_name.clone().unwrap_or_default(),
        // Only runs and tasks name a computer (talking to sessions reaches
        // whichever the session asks for).
        machine: offer
            .machine
            .clone()
            .filter(|_| matches!(offer.kind, RuleKind::Run | RuleKind::Task)),
        machine_name: offer.machine_name.clone().unwrap_or_default(),
        ungated,
        crossing: offer.crossing && offer.kind == RuleKind::Sessions,
        with_name: crate::server::devices::sanitize_label(&with_name, 120),
        created_at: now(),
        created_by: crate::server::devices::sanitize_label(by, 64),
        used_at: None,
        uses: 0,
    })
}

/// *Never ask*, from a card of a session in Bypass permissions (`offer`):
/// for that session, or every one of its project. For the whole computer it is
/// chosen in Settings ([`unasked_everywhere`]).
pub fn never_ask(offer: &GrantOffer, rem: &super::Remember, by: &str) -> Result<Rule, RuleError> {
    let why = match (offer.unasked, rem.scope) {
        (false, _) => {
            "Only what Claude Code asks a session in Bypass permissions can go without asking, and \
             never what touches Mother Claude's own data."
        }
        (_, RuleScope::Computer) => "For every session here, turn it on in Settings.",
        _ if !rem.patterns.is_empty() => "Never asking takes no patterns.",
        _ => "",
    };
    if !why.is_empty() {
        return Err(RuleError::Invalid(why.into()));
    }
    let plain = GrantOffer {
        kind: RuleKind::Unasked,
        tool: None,
        blocked: None,
        machine: None,
        machine_name: None,
        ..offer.clone()
    };
    rule_from_offer(&plain, rem.scope, &[], by)
}

/// *Never ask*, for every session on this computer that runs in Bypass
/// permissions (Settings).
pub fn unasked_everywhere(by: &str) -> Rule {
    Rule {
        kind: RuleKind::Unasked,
        ..sessions_everywhere(false, false, by)
    }
}

/// Every session on this computer may talk to the others without asking
/// (Settings › Sessions working together) — `ungated`: sessions that run
/// without permission prompts too; `crossing`: also between Claude and
/// ChatGPT. Made without a card, as [`unasked_everywhere`] is.
pub fn sessions_everywhere(ungated: bool, crossing: bool, by: &str) -> Rule {
    Rule {
        id: new_rule_id(),
        kind: RuleKind::Sessions,
        tool: None,
        patterns: Vec::new(),
        scope: RuleScope::Computer,
        session: None,
        session_name: String::new(),
        project: None,
        project_name: String::new(),
        machine: None,
        machine_name: String::new(),
        ungated,
        crossing,
        with_name: String::new(),
        created_at: now(),
        created_by: crate::server::devices::sanitize_label(by, 64),
        used_at: None,
        uses: 0,
    }
}

/// Whether remembering the answer this way covers sessions that run without
/// permission prompts (`Rule::ungated`): a dangerous answer.
pub fn remembers_ungated(offer: &GrantOffer, scope: RuleScope, patterns: &[String]) -> bool {
    rule_from_offer(offer, scope, patterns, "").is_ok_and(|r| r.ungated)
}

/// What to change of a rule; what is left out stays.
#[derive(Clone, Copy, Debug, Default)]
pub struct Change<'a> {
    pub patterns: Option<&'a [String]>,
    pub scope: Option<RuleScope>,
    pub ungated: Option<bool>,
    pub crossing: Option<bool>,
}

/// `r` changed as `to` says, and whether it then allows more than before —
/// a wider scope, patterns removed or added, sessions without permission
/// prompts or what goes between Claude and ChatGPT included (which needs
/// the dangerous right).
pub fn changed(r: &Rule, to: Change) -> Result<(Rule, bool), RuleError> {
    let mut next = r.clone();
    if let Some(p) = to.patterns {
        next.patterns = clean_patterns(pattern_kind(next.kind, next.tool.as_deref()), p)
            .map_err(RuleError::Invalid)?;
        // Between two sessions: the other one stays (its name is kept);
        // dropping it lets this session talk to any.
        if next.kind == RuleKind::Sessions
            && !next.patterns.is_empty()
            && next.patterns != r.patterns
        {
            return Err(RuleError::Invalid(
                "A permission between two sessions can't name another one: remove it, and allow \
                 the other from its card."
                    .into(),
            ));
        }
        if next.patterns.is_empty() {
            next.with_name.clear();
        }
    }
    if let Some(c) = to.crossing {
        if c && next.kind != RuleKind::Sessions {
            return Err(RuleError::Invalid(
                "Only talking to other sessions can include what goes between Claude and ChatGPT."
                    .into(),
            ));
        }
        next.crossing = c;
    }
    if let Some(u) = to.ungated {
        if u && next.kind != RuleKind::Sessions {
            return Err(RuleError::Invalid(
                "Only talking to other sessions can include sessions without permission prompts."
                    .into(),
            ));
        }
        next.ungated = u;
    }
    if let Some(s) = to.scope {
        let anchored = match s {
            RuleScope::Session => next.session.is_some(),
            RuleScope::Project => next.project.is_some(),
            RuleScope::Computer => true,
        };
        if !anchored {
            return Err(RuleError::Invalid(match s {
                RuleScope::Session => {
                    "This permission was not made in a session: it can't be narrowed to one.".into()
                }
                _ => "This permission has no project folder.".into(),
            }));
        }
        next.scope = s;
    }
    if next.kind == RuleKind::Sessions
        && !next.patterns.is_empty()
        && next.scope != RuleScope::Session
    {
        return Err(RuleError::Invalid(
            "Talking with one session is for that session only: drop it to allow a project or \
             everywhere."
                .into(),
        ));
    }
    let wider_place = rank(next.scope) < rank(r.scope);
    // No patterns allow anything: from there every change narrows it.
    let wider_patterns = !r.patterns.is_empty()
        && (next.patterns.is_empty() || next.patterns.iter().any(|p| !r.patterns.contains(p)));
    let wider_reach = !includes(r, &next);
    Ok((next, wider_place || wider_patterns || wider_reach))
}
// ─────────────────────────────── the store ───────────────────────────────

#[derive(Default, Serialize, Deserialize)]
struct FileShape {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    rules: Vec<Value>,
}

#[derive(Default)]
struct Kept {
    rules: Vec<Rule>,
    paused: bool,
}

/// The rules (`AppState::rules`).
pub struct Rules {
    path: Option<PathBuf>,
    kept: Mutex<Kept>,
}

impl std::fmt::Debug for Rules {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rules").finish_non_exhaustive()
    }
}

/// Whether a rule read from the file holds together.
fn readable(r: &Rule) -> bool {
    let anchored = match r.scope {
        RuleScope::Session => r.session.as_deref().is_some_and(|s| !s.is_empty()),
        RuleScope::Project => r.project.as_deref().is_some_and(|p| !p.is_empty()),
        RuleScope::Computer => true,
    };
    let kind_ok = match r.kind {
        RuleKind::Tool => {
            r.machine.is_none()
                && r.tool
                    .as_deref()
                    .is_some_and(|t| !t.is_empty() && t.len() <= 200)
        }
        RuleKind::Run | RuleKind::Task => r
            .machine
            .as_deref()
            .is_some_and(crate::machines::ids::is_machine_id),
        // Patterns only between two sessions, for one of them.
        RuleKind::Sessions => {
            r.machine.is_none()
                && r.tool.is_none()
                && (r.patterns.is_empty() || r.scope == RuleScope::Session)
        }
        RuleKind::Unasked => r.machine.is_none() && r.tool.is_none(),
    };
    let patterns_ok = clean_patterns(pattern_kind(r.kind, r.tool.as_deref()), &r.patterns)
        .is_ok_and(|c| c == r.patterns);
    let reach_ok = !(r.ungated || r.crossing) || r.kind == RuleKind::Sessions;
    is_rule_id(&r.id) && anchored && kind_ok && patterns_ok && reach_ok
}

/// Whether `a` reaches at least the sessions `b` does: the ones without
/// permission prompts, and the ones of the other assistant.
fn includes(a: &Rule, b: &Rule) -> bool {
    (a.ungated || !b.ungated) && (a.crossing || !b.crossing)
}

/// The two sessions of a rule between two sessions, in order (`None`: it is
/// not one).
fn between(r: &Rule) -> Option<Vec<&str>> {
    if r.kind != RuleKind::Sessions || r.patterns.is_empty() {
        return None;
    }
    let mut ids: Vec<&str> = r.patterns.iter().map(String::as_str).collect();
    ids.push(r.session.as_deref()?);
    ids.sort_unstable();
    ids.dedup();
    Some(ids)
}

/// Whether `a` and `b` name the same thing the same way (whom they reach,
/// [`includes`], aside): a rule between two sessions is the same from either
/// of them.
fn same_thing(a: &Rule, b: &Rule) -> bool {
    if a.kind != b.kind || a.tool != b.tool || a.machine != b.machine {
        return false;
    }
    if let (Some(x), Some(y)) = (between(a), between(b)) {
        return x == y;
    }
    let sorted = |r: &Rule| {
        let mut p = r.patterns.clone();
        p.sort();
        p
    };
    a.scope == b.scope
        && sorted(a) == sorted(b)
        && match b.scope {
            RuleScope::Session => a.session == b.session,
            RuleScope::Project => matches!(
                (&a.project, &b.project),
                (Some(x), Some(y)) if crate::claude::paths::same_path(x, y)
            ),
            RuleScope::Computer => true,
        }
}

/// The standing grants for runs of v0.11–v0.13, as rules for their project.
fn import_run_grants(data_dir: &Path) -> Vec<Rule> {
    cmd::legacy(data_dir)
        .into_iter()
        .map(|g| Rule {
            id: new_rule_id(),
            kind: RuleKind::Run,
            tool: None,
            patterns: vec![g.prefix],
            scope: RuleScope::Project,
            session: None,
            session_name: String::new(),
            project: Some(g.project),
            project_name: g.project_name,
            machine: Some(g.machine),
            machine_name: String::new(),
            ungated: false,
            crossing: false,
            with_name: String::new(),
            created_at: g.created_at,
            created_by: g.created_by,
            used_at: g.used_at,
            uses: g.uses,
        })
        .filter(readable)
        .collect()
}

impl Rules {
    /// Reads the rules (`data_dir: None`: kept in memory only, for tests).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let mut kept = Kept::default();
        let exists = path.as_deref().is_some_and(Path::exists);
        if exists {
            let shape: FileShape = path
                .as_deref()
                .and_then(crate::persist::read_json)
                .unwrap_or_default();
            kept.paused = shape.paused;
            let cutoff = now() - SESSION_RULE_MS;
            kept.rules = shape
                .rules
                .into_iter()
                .filter_map(|v| serde_json::from_value::<Rule>(v).ok())
                .filter(readable)
                .filter(|r| {
                    r.scope != RuleScope::Session || r.used_at.unwrap_or(r.created_at) >= cutoff
                })
                .take(MAX_RULES)
                .collect();
        } else if let Some(dir) = data_dir {
            kept.rules = import_run_grants(dir);
        }
        let rules = Self {
            path,
            kept: Mutex::new(kept),
        };
        if !exists && data_dir.is_some() {
            let k = rules.lock();
            if !k.rules.is_empty() {
                rules.save(&k);
                tracing::info!(
                    count = k.rules.len(),
                    "the standing grants for runs are permissions now"
                );
            }
        }
        rules
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, k: &Kept) {
        let Some(path) = &self.path else { return };
        let shape = FileShape {
            version: VERSION,
            paused: k.paused,
            rules: k
                .rules
                .iter()
                .filter_map(|r| serde_json::to_value(r).ok())
                .collect(),
        };
        if let Err(e) = crate::persist::write_json_private(path, &shape) {
            tracing::warn!(error = %e, "the permissions could not be saved");
        }
    }

    /// Every rule (the newest first) and whether they are paused.
    pub fn list(&self) -> (Vec<Rule>, bool) {
        let k = self.lock();
        let mut l = k.rules.clone();
        l.sort_by_key(|r| std::cmp::Reverse(r.created_at));
        (l, k.paused)
    }

    pub fn get(&self, id: &str) -> Option<Rule> {
        self.lock().rules.iter().find(|r| r.id == id).cloned()
    }

    pub fn paused(&self) -> bool {
        self.lock().paused
    }

    /// Pauses (every request asks; the rules are kept) or resumes them.
    pub fn set_paused(&self, paused: bool) {
        let mut k = self.lock();
        if k.paused != paused {
            k.paused = paused;
            self.save(&k);
        }
    }

    /// The narrowest rule that allows `ask`, counted as used; `None` while
    /// paused.
    pub fn covering(&self, ask: &Ask) -> Option<Rule> {
        let mut k = self.lock();
        if k.paused {
            return None;
        }
        let at = k
            .rules
            .iter()
            .enumerate()
            .filter(|(_, r)| applies(r, ask))
            .max_by_key(|(_, r)| (rank(r.scope), r.patterns.is_empty() as u8 ^ 1))
            .map(|(i, _)| i)?;
        let r = &mut k.rules[at];
        r.used_at = Some(now());
        r.uses += 1;
        let out = r.clone();
        self.save(&k);
        Some(out)
    }

    /// Whether a rule would allow `ask` (nothing counted).
    pub fn would_cover(&self, ask: &Ask) -> bool {
        let k = self.lock();
        !k.paused && k.rules.iter().any(|r| applies(r, ask))
    }

    /// Whether there is a rule for `ask`, paused or not.
    pub fn has(&self, ask: &Ask) -> bool {
        self.lock().rules.iter().any(|r| applies(r, ask))
    }

    /// Keeps `rule` — or the one there already naming the same thing, the
    /// same way, reaching as far or (from now on) as far as `rule`. The one
    /// kept. Two that reach in different directions both stay: one that did
    /// both would allow what nobody allowed.
    pub fn add(&self, rule: Rule) -> Rule {
        let mut k = self.lock();
        let same = k
            .rules
            .iter()
            .position(|r| same_thing(r, &rule) && (includes(r, &rule) || includes(&rule, r)));
        if let Some(at) = same {
            if !includes(&k.rules[at], &rule) {
                k.rules[at].ungated = rule.ungated;
                k.rules[at].crossing = rule.crossing;
                let out = k.rules[at].clone();
                self.save(&k);
                return out;
            }
            return k.rules[at].clone();
        }
        if k.rules.len() >= MAX_RULES {
            // The one used (or made) longest ago makes room.
            if let Some(old) = k
                .rules
                .iter()
                .enumerate()
                .min_by_key(|(_, r)| r.used_at.unwrap_or(r.created_at))
                .map(|(i, _)| i)
            {
                k.rules.remove(old);
            }
        }
        k.rules.push(rule.clone());
        self.save(&k);
        rule
    }

    /// Changes a rule ([`changed`]). The rule as it is now, and whether it
    /// allows more than before.
    pub fn update(&self, id: &str, to: Change) -> Result<(Rule, bool), RuleError> {
        let mut k = self.lock();
        let r = k
            .rules
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(RuleError::NotFound)?;
        let (next, widened) = changed(r, to)?;
        *r = next.clone();
        self.save(&k);
        Ok((next, widened))
    }

    /// Removes one: it, when it was there.
    pub fn remove(&self, id: &str) -> Option<Rule> {
        let mut k = self.lock();
        let at = k.rules.iter().position(|r| r.id == id)?;
        let r = k.rules.remove(at);
        self.save(&k);
        Some(r)
    }
}

/// One rule as the Permissions page shows it (`machineName`: the paired
/// computer's name now).
pub fn view(state: &crate::state::AppState, r: &Rule) -> Value {
    let machine_name = r
        .machine
        .as_deref()
        .map(|m| crate::machines::peer_name(state, m))
        .unwrap_or_default();
    json!({
        "id": r.id,
        "kind": r.kind,
        "tool": r.tool,
        "patterns": r.patterns,
        "patternKind": pattern_kind(r.kind, r.tool.as_deref()),
        "scope": r.scope,
        "session": r.session,
        "sessionName": (!r.session_name.is_empty()).then_some(&r.session_name),
        "project": r.project,
        "projectName": (!r.project_name.is_empty()).then_some(&r.project_name),
        "machine": r.machine,
        "machineName": (!machine_name.is_empty()).then_some(machine_name),
        "ungated": r.ungated.then_some(true),
        "crossing": r.crossing.then_some(true),
        "withName": (!r.with_name.is_empty()).then_some(&r.with_name),
        "createdAt": r.created_at,
        "createdBy": r.created_by,
        "usedAt": r.used_at,
        "uses": r.uses,
    })
}

/// What an audit line keeps of a rule: never a pattern's text (a command
/// can carry anything), only how many and their SHA-256.
pub fn audit_detail(r: &Rule) -> Value {
    json!({
        "rule": r.id,
        "kind": r.kind,
        "tool": r.tool,
        "scope": r.scope,
        "project": r.project_name,
        "machine": r.machine,
        "ungated": r.ungated,
        "crossing": r.crossing,
        "patterns": r.patterns.len(),
        "patternsSha256": r.patterns.iter().map(|p| crate::machines::work::command_sha256(p)).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests;
