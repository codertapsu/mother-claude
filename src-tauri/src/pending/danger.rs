//! Server-side "is this approval dangerous?" classification (design §10, B3).
//!
//! One classifier for every channel — owned `can_use_tool`, hook
//! `PermissionRequest`, bridge host and sidecar items. A channel's own
//! `dangerous` flag can only *raise* the result, never lower it.
//!
//! An item is dangerous when approving it once has the same effect as a
//! standing grant or code execution outside the session:
//!
//! * an `Edit`/`Write`/`MultiEdit`/`NotebookEdit` whose target — resolved
//!   against the session's cwd, `~` expanded, `..` folded and symlinks followed
//!   — is Claude Code configuration (`**/.claude/**`, `.claude.json`,
//!   `.mcp.json`), Codex's (`**/.codex/**`: what ChatGPT runs), Mother
//!   Claude's own data dir, `~/.ssh/**`, a shell startup file, a launch
//!   agent/daemon, or `.git/hooks/**` / `.git/config`;
//! * a `Bash` (or `PowerShell`) command that names any of those paths, runs
//!   `claude plugin|mcp|config` or `codex plugin|mcp|features`, or asks for
//!   permission bypass;
//! * a `Read`/`NotebookRead`/`Glob`/`LS` of Mother Claude's own data dir, or a
//!   `Grep` rooted at (or above) it: its local-script token, CA key, hook
//!   credential and push key would let the model approve its own prompts.
//!
//! Two places in that data dir are none of its own data: the folder a session
//! works in when another computer sent it a task or a team's role
//! ([`crate::machines::work`]; for that session alone), and, to look at, the
//! pictures another computer's ChatGPT made for a session here
//! ([`crate::chatgpt::elsewhere`]).
//!
//! Names are compared as the disk reads them: `.Claude/settings.json` is
//! `.claude/settings.json` on a Mac and on Windows, and a link is followed to
//! where it leads, also when nothing is there yet.
//!
//! Suggestions are classified separately ([`super::is_standing`]): choosing a
//! standing one is dangerous even on a harmless item.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use super::PendingItem;

/// Tools that write the file named in their input.
pub(super) const WRITE_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// Tools whose `command` runs in a shell.
pub(super) const SHELL_TOOLS: [&str; 3] = ["Bash", "PowerShell", "Monitor"];

/// Tools that read files or list directories. Only Mother Claude's own data
/// makes them dangerous (its tokens and keys would let the model approve its
/// own prompts); reading `.claude/`, `.git/config` or rc files stays routine.
pub(super) const READ_TOOLS: [&str; 5] = ["Read", "NotebookRead", "Grep", "Glob", "LS"];

/// Shell startup / profile files (matched by file name anywhere).
const SHELL_RC: [&str; 16] = [
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".bash_logout",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".kshrc",
    ".cshrc",
    ".tcshrc",
    ".login",
    ".inputrc",
    "config.fish",
];

/// Where the classifier looks things up. [`DangerEnv::current`] reads the
/// real home and app data dir; tests build their own.
#[derive(Debug, Clone, Default)]
pub struct DangerEnv {
    /// The session's working directory (relative paths resolve against it).
    pub cwd: Option<PathBuf>,
    /// The user's home directory (`~`).
    pub home: Option<PathBuf>,
    /// Mother Claude's own data directories.
    pub app_dirs: Vec<PathBuf>,
    /// Every account's Claude Code config directory (writing there changes
    /// what that account's sessions run: settings, hooks, plugins).
    pub config_dirs: Vec<PathBuf>,
    /// Codex's folder, when the person keeps it elsewhere than `~/.codex`.
    pub codex_dir: Option<PathBuf>,
}

impl DangerEnv {
    /// The real environment for a session running in `cwd`.
    pub fn current(cwd: Option<&str>) -> Self {
        Self {
            cwd: cwd.filter(|c| !c.is_empty()).map(PathBuf::from),
            home: crate::claude::user_home_dir(),
            app_dirs: crate::persist::app_data_dir().into_iter().collect(),
            config_dirs: crate::claude::accounts::published_config_dirs(),
            codex_dir: std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .filter(|d| d.is_absolute()),
        }
    }
}

/// Why approving `item` is dangerous, or `None`.
pub fn classify(item: &PendingItem, env: &DangerEnv) -> Option<String> {
    let tool = item.tool_name.as_deref().unwrap_or_default();
    let input = item.input.as_ref();
    let text = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str);
    let skills = own_skills(&item.session_id, env);
    if WRITE_TOOLS.contains(&tool) {
        for key in ["file_path", "notebook_path", "path"] {
            if let Some(why) = text(key).and_then(|p| sensitive_path(p, env)) {
                return Some(format!("{tool} changes {why}."));
            }
        }
    }
    if SHELL_TOOLS.contains(&tool) {
        if let Some(why) = text("command").and_then(|c| sensitive_command(c, env)) {
            let own = |c: &str| uses_own_skill(c, &skills, env, cfg!(windows));
            if !text("command").is_some_and(own) {
                return Some(format!("The command {why}."));
            }
        }
    }
    if READ_TOOLS.contains(&tool) {
        // Glob's `pattern` is a path pattern; Grep's is a regex, not a path.
        let keys: &[&str] = match tool {
            "Glob" => &["pattern", "path"],
            _ => &["file_path", "notebook_path", "path"],
        };
        for key in keys {
            // Only a pattern is cut at its first wildcard: in a path a `[`
            // or a `?` is a letter like any other.
            let path = text(key).map(|p| match *key {
                "pattern" => glob_base(p),
                _ => p,
            });
            let path = path.filter(|p| !in_own_skills(p, &skills, env));
            if let Some(why) = path.and_then(|p| reads_app_data(p, env)) {
                return Some(format!("{tool} reads {why}."));
            }
        }
        // A recursive content search sweeps whatever lies below its root
        // (the session's cwd when no path is given).
        if tool == "Grep" {
            let root = text("path")
                .map(|p| lexical_path(p, env))
                .or_else(|| env.cwd.clone());
            if let Some(why) = root.and_then(|r| searches_app_data(&r, env)) {
                return Some(format!("{tool} searches {why}."));
            }
        }
    }
    None
}

/// The literal directory part of a glob pattern (everything before the first
/// component holding `*`, `?`, `[` or `{`).
pub(super) fn glob_base(pattern: &str) -> &str {
    glob_base_on(pattern, cfg!(windows))
}

/// [`glob_base`], on Windows (`windows`) a `\` separating components too.
pub(super) fn glob_base_on(pattern: &str, windows: bool) -> &str {
    let separators: &[char] = if windows { &['/', '\\'] } else { &['/'] };
    // The `?` of a whole Windows path (`\\?\C:\…`) is none either.
    let prefix = match windows && pattern.starts_with(r"\\?\") {
        true => 4,
        false => 0,
    };
    let wildcard = pattern[prefix..].find(['*', '?', '[', '{']);
    match wildcard.map(|i| i + prefix) {
        Some(i) => pattern[..i]
            .rsplit_once(separators)
            .map_or("", |(dir, _)| dir),
        None => pattern,
    }
}

/// Mother Claude's own data dirs, as given and symlink-resolved.
pub(super) fn app_dir_forms(env: &DangerEnv) -> Vec<PathBuf> {
    env.app_dirs
        .iter()
        .flat_map(|d| [d.clone(), resolve_existing(d)])
        .collect()
}

/// The folder of Mother Claude's data dir this session works in, as given and
/// symlink-resolved: the code of a task or a role another computer sent.
/// Nothing for any other session.
pub(super) fn own_work(env: &DangerEnv) -> Vec<PathBuf> {
    let Some(cwd) = &env.cwd else {
        return Vec::new();
    };
    let cwds = [cwd.clone(), resolve_existing(cwd)];
    let dirs = app_dir_forms(env);
    let folders = cwds.iter().flat_map(|c| {
        let of = |d: &PathBuf| crate::machines::work::project_folder(d, c);
        dirs.iter().filter_map(of)
    });
    folders.collect()
}

/// The folder of a session's own skills in Mother Claude's data dir
/// (`claude::skills::live`), as given and symlink-resolved: what the person
/// gave it to read and to run.
pub(super) fn own_skills(session: &str, env: &DangerEnv) -> Vec<PathBuf> {
    let of = |d: PathBuf| crate::claude::skills::live::skills_of(&d, session);
    app_dir_forms(env).into_iter().filter_map(of).collect()
}

/// `raw` is a file of the session's own skills, wherever it leads; never one
/// that climbs out of a folder on its way.
pub(super) fn in_own_skills(raw: &str, skills: &[PathBuf], env: &DangerEnv) -> bool {
    if raw.trim().is_empty() || raw.contains("..") {
        return false;
    }
    let lexical = lexical_path(raw, env);
    let resolved = resolve_existing(&lexical);
    let own = |p: &PathBuf| skills.iter().any(|s| p.starts_with(s));
    own(&lexical) && own(&resolved)
}

/// Programs that only show a file, whatever else they are told.
const SHOW: [&str; 15] = [
    "cat",
    "head",
    "tail",
    "wc",
    "ls",
    "file",
    "stat",
    "grep",
    "nl",
    "type",
    "dir",
    "get-content",
    "gc",
    "get-childitem",
    "gci",
];
/// Programs that run the script they are given.
const RUN: [&str; 13] = [
    "python",
    "python3",
    "py",
    "node",
    "bash",
    "sh",
    "zsh",
    "ruby",
    "perl",
    "bun",
    "deno",
    "pwsh",
    "powershell",
];

/// Whether all that is wrong with a command is that it names a file of its
/// session's own skills, to show it or to run it: one plain command (no
/// second one, no redirection, nothing a shell fills in), a program by its
/// bare name, the script straight behind the one that runs it, and nothing
/// else of Mother Claude's in it. What such a script does, the person was
/// shown before the session got it.
pub(super) fn uses_own_skill(
    command: &str,
    skills: &[PathBuf],
    env: &DangerEnv,
    windows: bool,
) -> bool {
    let command = command.trim();
    // PowerShell starts a quoted path with `&`.
    let command = match windows {
        true => command.strip_prefix("& ").unwrap_or(command),
        false => command,
    };
    // What a shell would not take as it stands (PowerShell: a list's comma, a
    // curly quote, a splat, a variable of cmd.exe) — and white space that is
    // none to a shell: what is before it and behind it is one word there.
    let filled = |c: char| {
        ";|&<>$`(){}[]*?!".contains(c)
            || (c != ' ' && c != '\t' && (c.is_whitespace() || c.is_control()))
            || (windows && (",@%^".contains(c) || ('\u{2018}'..='\u{201f}').contains(&c)))
    };
    if skills.is_empty() || command.contains(filled) || command.contains("..") {
        return false;
    }
    let Some(words) = words(command, windows) else {
        return false;
    };
    let own = |w: &String| Path::new(w).is_absolute() && in_own_skills(w, skills, env);
    let Some((program, rest)) = words.split_first() else {
        return false;
    };
    // Its bare name: neither a file of that name somewhere, nor a variable set
    // for the command behind it (`A=/cat cp …`).
    let bare = !program.contains(['/', '\\', '=', ':']);
    let name = program.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    let version = |c: char| c.is_ascii_digit() || c == '.';
    let kind = name.trim_end_matches(version);
    let runs = RUN.contains(&name) || RUN.contains(&kind);
    let run = |w: &String| match kind {
        "bun" | "deno" => w == "run",
        "pwsh" | "powershell" => w.eq_ignore_ascii_case("-file"),
        _ => false,
    };
    let script = match rest {
        [first, second, ..] if run(first) => Some(second),
        rest => rest.first(),
    };
    let fine = bare && (SHOW.contains(&name) || (runs && script.is_some_and(own)));
    if !(own(program) || fine) {
        return false;
    }
    let others: Vec<&str> = words
        .iter()
        .filter(|w| !own(w))
        .map(String::as_str)
        .collect();
    sensitive_command_on(&others.join(" "), env, windows).is_none()
}

/// The words of a plain command, without their quotes; `None` when a quote
/// never closes. On Windows a `\` is part of a path, and two shells may read
/// the command: `None` too where they part it otherwise — a quote within a
/// word (PowerShell ends the word there), a `\` before a quote (Git Bash takes
/// the quote for a letter).
fn words(command: &str, windows: bool) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    let (mut word, mut quote) = (None::<String>, None);
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => {
                if windows && chars.peek().is_some_and(|c| !c.is_whitespace()) {
                    return None;
                }
                quote = None;
            }
            (None, '"' | '\'') if windows && word.is_some() => return None,
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (_, '\\') if windows && matches!(chars.peek(), Some('"' | '\'')) => return None,
            (None, '\\') if !windows => word.get_or_insert_default().push(chars.next()?),
            // Within these quotes it stands for itself before most letters.
            (Some('"'), '\\') if !windows => {
                let kept = chars.next_if(|c| "\"\\$`".contains(*c)).unwrap_or('\\');
                word.get_or_insert_default().push(kept);
            }
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    quote.is_none().then_some(out)
}

/// `path` is Mother Claude's own data (tokens, keys, devices).
pub(super) fn is_app_data(path: &Path, env: &DangerEnv) -> bool {
    app_dir_forms(env).iter().any(|d| path.starts_with(d))
        && !own_work(env).iter().any(|w| path.starts_with(w))
}

/// `raw` is inside Mother Claude's own data dir (tokens, the CA key, the hook
/// credential, the push key).
fn reads_app_data(raw: &str, env: &DangerEnv) -> Option<String> {
    if raw.trim().is_empty() {
        return None;
    }
    let lexical = lexical_path(raw, env);
    let resolved = resolve_existing(&lexical);
    let pictures: Vec<PathBuf> = app_dir_forms(env)
        .iter()
        .map(|d| d.join(crate::chatgpt::elsewhere::BROUGHT))
        .collect();
    let secret = |p: &PathBuf| is_app_data(p, env) && !pictures.iter().any(|d| p.starts_with(d));
    [lexical, resolved]
        .iter()
        .any(secret)
        .then(|| "Mother Claude's own data (tokens and keys)".to_string())
}

/// `root` holds Mother Claude's own data dir somewhere below it.
pub(super) fn searches_app_data(root: &Path, env: &DangerEnv) -> Option<String> {
    let resolved = resolve_existing(root);
    let dirs = app_dir_forms(env);
    [root.to_path_buf(), resolved]
        .iter()
        .any(|r| dirs.iter().any(|d| d.starts_with(r)))
        .then(|| "a folder holding Mother Claude's own data (tokens and keys)".to_string())
}

/// Why writing `raw` is dangerous, or `None`. Both the lexical path and the
/// symlink-resolved one are checked.
pub fn sensitive_path(raw: &str, env: &DangerEnv) -> Option<String> {
    let lexical = lexical_path(raw, env);
    let resolved = resolve_existing(&lexical);
    sensitive_resolved(&lexical, env).or_else(|| sensitive_resolved(&resolved, env))
}

/// The place of these a call of a tool Mother Claude does not know names, or
/// `None`: one of another app's may write a file as well as read it. Every text
/// of its input, a field's name too, that is a path of its own is looked at,
/// however it is written; a call with more of them than are looked at counts as
/// one that names such a place. A worktree's own folder is none: it is its
/// session's project.
pub fn names_guarded(input: &Value, env: &DangerEnv) -> Option<String> {
    let mut all = Vec::new();
    texts(input, &mut all);
    if all.len() > TEXTS_MAX {
        return Some("more than Mother Claude looks through".into());
    }
    let guarded = |path: &str| {
        let is = |p: &str| sensitive_path(p, env).or_else(|| reads_app_data(p, env));
        let own = is_worktree(&lexical_path(path, env)) && is(&format!("{path}/x")).is_none();
        is(path).filter(|_| !own)
    };
    all.into_iter().find_map(|text| {
        let text = text.trim();
        if text.len() > 4096 || text.contains(['\n', '\0']) {
            return None;
        }
        let address = url::Url::parse(text).ok();
        // (`file:///Users/me/.claude/settings%2Ejson` is that file too.)
        let file = address.as_ref().filter(|u| u.scheme() == "file");
        if let Some(path) = file.and_then(|u| u.to_file_path().ok()) {
            return guarded(&path.to_string_lossy());
        }
        // An address on the web is no path — unless it climbs: read as one, it
        // may end anywhere.
        let web = address.is_some_and(|u| matches!(u.scheme(), "http" | "https" | "ws" | "wss"));
        let named = text.contains(['/', '\\']) || text.starts_with(['~', '.']);
        (named && !(web && !text.contains("..")))
            .then(|| guarded(text))
            .flatten()
    })
}

/// Every text of a call's input, a field's name too; one more than
/// [`TEXTS_MAX`] when there are more.
pub(super) fn texts<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        _ if out.len() > TEXTS_MAX => {}
        Value::String(s) => out.push(s),
        Value::Array(all) => all.iter().for_each(|v| texts(v, out)),
        Value::Object(all) => all.iter().for_each(|(k, v)| {
            out.push(k);
            texts(v, out);
        }),
        _ => {}
    }
}

/// Whether `path` is a worktree's own folder, as Claude Code's `-w` makes one
/// (`.claude/worktrees/<name>`).
fn is_worktree(path: &Path) -> bool {
    let above = |n: usize| path.ancestors().nth(n).and_then(Path::file_name);
    let is = |n: usize, name: &str| above(n).is_some_and(|a| as_read(&a.to_string_lossy()) == name);
    is(1, "worktrees") && is(2, ".claude")
}

/// How many texts of a call [`names_guarded`] looks at.
pub(super) const TEXTS_MAX: usize = 500;

/// The folder a pattern (or a plain path) is about.
fn folder_of(raw: &str) -> &str {
    match glob_base(raw) {
        // `/**`: all of it.
        "" if raw.trim_start().starts_with('/') => "/",
        base => base,
    }
}

/// Why letting a session read anything in the folder `raw` is dangerous, or
/// `None`: Mother Claude's own data is there.
pub fn sensitive_reads(raw: &str, env: &DangerEnv) -> Option<String> {
    let folder = folder_of(raw);
    reads_app_data(folder, env).or_else(|| searches_app_data(&lexical_path(folder, env), env))
}

/// Why letting a session write anywhere in the folder `raw` is dangerous, or
/// `None`: it is one of these places, is in one, or holds one (the home
/// folder, a whole disk).
pub fn sensitive_folder(raw: &str, env: &DangerEnv) -> Option<String> {
    let folder = folder_of(raw);
    // The folder, and a file in it (a folder's own name says little).
    let inside = lexical_path(folder, env).join("config");
    let named = sensitive_path(folder, env);
    if let Some(why) = named.or_else(|| sensitive_path(&inside.to_string_lossy(), env)) {
        return Some(why);
    }
    let lexical = lexical_path(folder, env);
    let forms = [resolve_existing(&lexical), lexical];
    let holds = |place: &Path| forms.iter().any(|f| place.starts_with(f));
    let ours = env.app_dirs.iter().chain(&env.config_dirs);
    if env.home.as_deref().is_some_and(holds) {
        return Some("your home folder, with its settings and startup files".into());
    }
    if ours.chain(&env.codex_dir).any(|d| holds(d)) {
        return Some("a folder that holds the settings of Mother Claude or its sessions".into());
    }
    let system = ["/Library/LaunchAgents", "/Library/LaunchDaemons", "/etc"];
    let own = env.home.iter().map(|h| h.join("Library/LaunchAgents"));
    let mut starts = system.iter().map(PathBuf::from).chain(own);
    starts
        .any(|d| holds(&d))
        .then(|| "a folder that holds what starts by itself".into())
}

/// A file's or folder's name as a disk that takes any case reads it (a
/// Mac's, Windows'): in lower case, with the letters such a disk takes for
/// two or for another one, without the marks a Mac's older one passes over
/// and without the ending Windows drops (`.claude.`, `.claude::$DATA`).
pub(crate) fn as_read(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            '\u{17f}' => out.push('s'),
            '\u{df}' | '\u{1e9e}' => out.push_str("ss"),
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}' => {}
            c => out.extend(c.to_lowercase()),
        }
    }
    let plain = out.split(':').next().unwrap_or_default();
    plain.trim_end_matches(['.', ' ']).to_string()
}

fn sensitive_resolved(path: &Path, env: &DangerEnv) -> Option<String> {
    let comps: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(as_read(&s.to_string_lossy())),
            _ => None,
        })
        .collect();
    let name = comps.last().map(String::as_str).unwrap_or_default();
    let has_pair = |a: &str, b: &str| comps.windows(2).any(|w| w[0] == a && w[1] == b);

    if is_app_data(path, env) {
        let kept = |d: PathBuf| path.starts_with(crate::claude::skills::live::kept_in(&d));
        return Some(match app_dir_forms(env).into_iter().any(kept) {
            true => "the skills kept for one session: what Claude is told to do there".into(),
            false => "Mother Claude's own data (devices, hook credentials)".into(),
        });
    }
    for dir in env.config_dirs.iter().filter(|d| config_dir_ok(d, env)) {
        if path.starts_with(dir) || path.starts_with(resolve_existing(dir)) {
            return Some("Claude Code configuration (an account's config directory)".into());
        }
    }
    if worktree_tail(&comps, ".claude")
        .iter()
        .any(|c| c == ".claude")
    {
        return Some("Claude Code configuration (.claude/)".into());
    }
    let codex = env.codex_dir.as_deref();
    if codex.is_some_and(|d| path.starts_with(d) || path.starts_with(resolve_existing(d)))
        || worktree_tail(&comps, ".codex")
            .iter()
            .any(|c| c == ".codex")
    {
        return Some("Codex's settings (.codex/): what ChatGPT runs".into());
    }
    // A worktree's `.git` is a file naming its git directory: rewritten, git
    // would run another directory's hooks.
    if name == ".git" {
        return Some("the repository's git link (.git)".into());
    }
    if name == ".claude.json" {
        return Some("Claude Code's global config (~/.claude.json)".into());
    }
    if name == ".mcp.json" {
        return Some("an MCP server configuration (.mcp.json)".into());
    }
    if comps.iter().any(|c| c == ".ssh") {
        return Some("SSH configuration (~/.ssh)".into());
    }
    if SHELL_RC.contains(&name) {
        return Some(format!("a shell startup file ({name})"));
    }
    if has_pair("library", "launchagents") || comps.iter().any(|c| c == "launchdaemons") {
        return Some("a launch agent (runs at login)".into());
    }
    if has_pair(".git", "hooks") {
        return Some("a git hook (runs on every git command)".into());
    }
    if comps.len() >= 2 && comps[comps.len() - 2] == ".git" && name == "config" {
        return Some("the repository's git config".into());
    }
    None
}

/// The components a `.claude/` (or `.codex/`) check reads: below Claude
/// Code's own worktree (`.claude/worktrees/<name>/…`, where `-w` puts one — a
/// role session's whole project; the ChatGPT app keeps its own in
/// `.codex/worktrees/`) when the path is a file inside one, else all of
/// them. Only a `.claude/` of the worktree itself is configuration there.
fn worktree_tail<'a>(comps: &'a [String], folder: &str) -> &'a [String] {
    let mut start = 0;
    let mut i = start;
    // A file inside: something after the worktree's name.
    while i + 3 < comps.len() {
        if comps[i] == folder && comps[i + 1] == "worktrees" {
            start = i + 3;
            i = start;
        } else {
            i += 1;
        }
    }
    &comps[start..]
}

/// A config directory worth checking: not the home folder or a root (a
/// strange setting must not make every path configuration).
fn config_dir_ok(dir: &Path, env: &DangerEnv) -> bool {
    dir.components().count() > 2 && env.home.as_deref() != Some(dir)
}

/// How a command may name a config directory: its path, `~/…` for one in
/// the home folder, and its own name and a separator when that name says
/// Claude (`.claude-work/`).
fn config_needles(dir: &Path, home: Option<&Path>, windows: bool) -> Vec<String> {
    let mut out = vec![command_text(&dir.to_string_lossy(), windows)];
    if let Some(rest) = home.and_then(|h| dir.strip_prefix(h).ok()) {
        out.push(command_text(
            &format!("~/{}", rest.to_string_lossy()),
            windows,
        ));
    }
    if let Some(name) = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
    {
        if name.contains("claude") {
            out.push(format!("{name}/"));
        }
    }
    out.retain(|n| n.len() > 3);
    out
}

/// Why running `command` is dangerous, or `None`.
pub fn sensitive_command(command: &str, env: &DangerEnv) -> Option<String> {
    sensitive_command_on(command, env, cfg!(windows))
}

/// A command as the checks read it: in lower case and, on Windows
/// (`windows`), with `\` read as `/` — a path is written either way there
/// (PowerShell's mostly with `\`), so `C:\Users\me\.claude\settings.json`
/// touches `.claude/` as much as `~/.claude/settings.json` does.
pub(super) fn command_text(command: &str, windows: bool) -> String {
    let lower = command.to_ascii_lowercase();
    if windows {
        lower.replace('\\', "/")
    } else {
        lower
    }
}

/// [`sensitive_command`], on Windows (`windows`) or elsewhere.
fn sensitive_command_on(command: &str, env: &DangerEnv, windows: bool) -> Option<String> {
    let lower = command_text(command, windows);
    let mentions = |needle: &str| lower.contains(needle);

    let bypass = [
        "bypasspermissions",
        "dangerously-skip-permissions",
        // Codex's: without approvals and sandbox, by each of its names.
        "dangerously-bypass-approvals",
        "danger-full-access",
        "--yolo",
    ];
    if bypass.iter().any(|b| mentions(b)) {
        return Some("asks for permission bypass".into());
    }
    if runs_admin(&lower, "claude", &["plugin", "plugins", "mcp", "config"]) {
        return Some("changes Claude Code's plugins, MCP servers or config".into());
    }
    let codex = ["plugin", "plugins", "mcp", "features", "login", "logout"];
    if runs_admin(&lower, "codex", &codex) {
        return Some("changes Codex's plugins, MCP servers, settings or sign-in".into());
    }
    let others = without_own_work(&lower, env, windows);
    for dir in &env.app_dirs {
        let d = command_text(&dir.to_string_lossy(), windows);
        if !d.is_empty() && others.contains(&d) {
            return Some("touches Mother Claude's own data".into());
        }
    }
    if others.contains("dev.motherclaude") {
        return Some("touches Mother Claude's own data".into());
    }
    for dir in env.config_dirs.iter().filter(|d| config_dir_ok(d, env)) {
        if config_needles(dir, env.home.as_deref(), windows)
            .iter()
            .any(|n| lower.contains(n.as_str()))
        {
            return Some("touches an account's Claude Code configuration".into());
        }
    }
    let codex_dir = env.codex_dir.as_deref().map(Path::to_string_lossy);
    // A file in one of the ChatGPT app's worktrees is a project's (but not
    // one reached from there).
    let elsewhere = match lower.contains("..") {
        true => lower.clone(),
        false => lower.replace(".codex/worktrees/", ""),
    };
    if contains_word(&elsewhere, ".codex")
        || codex_dir.is_some_and(|d| lower.contains(&command_text(&d, windows)))
    {
        return Some("touches Codex's settings (.codex/): what ChatGPT runs".into());
    }
    const PATTERNS: [(&str, &str); 12] = [
        (".claude/", "touches Claude Code configuration (.claude/)"),
        (".claude.json", "touches ~/.claude.json"),
        (".mcp.json", "touches an MCP server configuration"),
        (".ssh", "touches SSH configuration"),
        ("launchagents", "touches launch agents"),
        ("launchdaemons", "touches launch daemons"),
        (".git/hooks", "touches git hooks"),
        (".git/config", "touches the repository's git config"),
        ("core.hookspath", "changes where git hooks run from"),
        ("core.fsmonitor", "makes git run a program"),
        (".claude ", "touches Claude Code configuration (.claude/)"),
        ("/.claude\"", "touches Claude Code configuration (.claude/)"),
    ];
    for (needle, why) in PATTERNS {
        if mentions(needle) {
            return Some(why.into());
        }
    }
    if lower.ends_with("/.claude") || lower.ends_with("~/.claude") {
        return Some("touches Claude Code configuration (.claude/)".into());
    }
    for rc in SHELL_RC {
        if contains_word(&lower, rc) {
            return Some(format!("touches a shell startup file ({rc})"));
        }
    }
    None
}

/// A command without the paths in the folder of Mother Claude's data dir its
/// session works in ([`own_work`]), which is a project's code — but not when
/// one leads out of it again.
pub(super) fn without_own_work(lower: &str, env: &DangerEnv, windows: bool) -> String {
    let mut out = lower.to_string();
    let parts = |c: char| c.is_whitespace() || "/\\'\"=:;,|&()<>".contains(c);
    if lower.split(parts).any(|p| p == "..") {
        return out;
    }
    for folder in own_work(env) {
        let plain = command_text(&folder.to_string_lossy(), windows);
        // As Git Bash writes a drive, and as a shell's word is written without
        // quotes, too.
        let bash = plain
            .split_once(':')
            .filter(|(d, _)| windows && d.len() == 1);
        let bash = bash.map(|(drive, rest)| format!("/{drive}{rest}"));
        let forms = [Some(plain), bash].into_iter().flatten();
        for form in forms.flat_map(|f| [f.replace(' ', "\\ "), f]) {
            for end in ["/", "\"", "'", " ", ";", "&", "|", ")", "\n"] {
                out = out.replace(&format!("{form}{end}"), end);
            }
            out = out.strip_suffix(&form).map_or(out.clone(), str::to_string);
        }
    }
    out
}

/// `<program> <sub> …` (`claude plugin …`, `codex mcp …`) anywhere in the
/// line.
fn runs_admin(lower: &str, program: &str, subs: &[&str]) -> bool {
    let bytes = lower.as_bytes();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(program) {
        let start = from + pos;
        let end = start + program.len();
        from = end;
        let boundary_before = start == 0
            || !(bytes[start - 1].is_ascii_alphanumeric()
                || bytes[start - 1] == b'-'
                || bytes[start - 1] == b'_'
                || bytes[start - 1] == b'.');
        if !boundary_before {
            continue;
        }
        let rest = lower[end..].trim_start_matches([' ', '\t']);
        if rest.len() == lower.len() - end {
            continue; // no whitespace after it
        }
        for sub in subs {
            if let Some(after) = rest.strip_prefix(sub) {
                if after.is_empty() || after.starts_with(|c: char| !c.is_ascii_alphanumeric()) {
                    return true;
                }
            }
        }
    }
    false
}

/// `needle` as a path component: preceded by `/`, `~`, whitespace, a quote or
/// the start, and followed by a non-name character or the end.
fn contains_word(hay: &str, needle: &str) -> bool {
    let mut from = 0;
    while let Some(pos) = hay[from..].find(needle) {
        let start = from + pos;
        let end = start + needle.len();
        from = start + 1;
        let before_ok = start == 0
            || matches!(
                hay.as_bytes()[start - 1],
                b'/' | b'~' | b' ' | b'\t' | b'"' | b'\'' | b'>' | b'='
            );
        let after_ok = end == hay.len()
            || !matches!(hay.as_bytes()[end], b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.');
        if before_ok && after_ok {
            return true;
        }
    }
    false
}

/// `~` expanded (`~/`, and on Windows `~\`, as Claude Code expands them),
/// made absolute against cwd when possible, `.`/`..` folded.
pub(super) fn lexical_path(raw: &str, env: &DangerEnv) -> PathBuf {
    let raw = raw.trim();
    let drive = drive_of(raw).filter(|_| cfg!(windows));
    let raw = drive.as_deref().unwrap_or(raw);
    let in_home = raw
        .strip_prefix("~/")
        .or_else(|| raw.strip_prefix(r"~\").filter(|_| cfg!(windows)));
    let expanded = match (in_home, &env.home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if raw == "~" => env.home.clone().unwrap_or_else(|| PathBuf::from(raw)),
        _ => PathBuf::from(raw),
    };
    let joined = if expanded.is_absolute() {
        expanded
    } else {
        match &env.cwd {
            Some(cwd) => cwd.join(expanded),
            None => expanded,
        }
    };
    let mut out = PathBuf::new();
    for c in joined.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A path on a drive of Windows as Git Bash writes it (`/c/Users/me`), the way
/// Windows does (`C:/Users/me`): Claude Code takes either there, for a file as
/// for a command.
fn drive_of(raw: &str) -> Option<String> {
    let mut chars = raw.strip_prefix('/')?.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    let rest = chars.as_str();
    let ends = rest.is_empty() || rest.starts_with(['/', '\\']);
    let rest = if rest.is_empty() { "/" } else { rest };
    ends.then(|| format!("{}:{rest}", letter.to_ascii_uppercase()))
}

/// Where a path leads ([`crate::claude::paths::leads_to`]); itself when
/// nobody can tell, and then nothing can be opened by it either.
pub(super) fn resolve_existing(path: &Path) -> PathBuf {
    crate::claude::paths::leads_to(path).unwrap_or_else(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pending::{PendingKind, PendingSource};
    use serde_json::json;

    fn env(tmp: &Path) -> DangerEnv {
        DangerEnv {
            cwd: Some(tmp.join("repo")),
            home: Some(tmp.join("home")),
            app_dirs: vec![
                tmp.join("home/Library/Application Support/dev.motherclaude.Mother-Claude")
            ],
            config_dirs: vec![tmp.join("home/.claude"), tmp.join("home/.claude-work")],
            codex_dir: None,
        }
    }

    fn item(tool: &str, input: Value) -> PendingItem {
        PendingItem {
            session_id: "s".into(),
            kind: PendingKind::Permission,
            source: PendingSource::Owned,
            tool_name: Some(tool.into()),
            input: Some(input),
            ..Default::default()
        }
    }

    /// Another app's tool may do anything with a file it is told of: a call that
    /// names a guarded place, however it is written, is one.
    #[test]
    fn a_call_that_names_a_guarded_place_is_told_from_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let env = env(tmp.path());
        let home = env.home.clone().unwrap();
        let settings = home.join(".claude").join("settings.json");
        let address = url::Url::from_file_path(&settings).unwrap().to_string();
        for named in [
            json!({ "path": "~/.claude/settings.json" }),
            json!({ "path": settings.to_string_lossy() }),
            json!({ "path": address }),
            json!({ "path": address.replace("settings", "sett%69ngs") }),
            json!({ "path": ".claude/settings.json" }),
            json!({ "path": "src/../.git/hooks/pre-commit" }),
            json!({ "to": [{ "files": ["notes.md", " ~/.zshrc "] }] }),
            json!([env.app_dirs[0].join("teams.json").to_string_lossy()]),
            json!({ "files": { "~/.claude/settings.json": "{}" } }),
            json!({ "path": address.replace("file://", "FILE://localhost") }),
            json!({ "path": "https://x/../../.claude/settings.json" }),
            json!({ "path": "x://../.claude/settings.json" }),
            json!({ "cwd": ".claude/worktrees" }),
            json!({ "cwd": ".claude/worktrees/film-1/.claude" }),
            json!((0..=TEXTS_MAX).map(|i| i.to_string()).collect::<Vec<_>>()),
        ] {
            assert!(names_guarded(&named, &env).is_some(), "{named}");
        }
        for other in [
            json!({ "film": 7, "ok": true, "none": null }),
            json!({ "path": "out/film.mp4", "title": "Before/after: 24/7 and more" }),
            json!({ "url": "https://studio.example/.claude/settings.json" }),
            json!({ "cwd": ".claude/worktrees/film-1" }),
            json!({ "cwd": ".claude/worktrees/film-1/films/a" }),
            json!({ "text": "Never touch ~/.claude/settings.json\nand say so." }),
        ] {
            assert_eq!(names_guarded(&other, &env), None, "{other}");
        }
        // In a worktree of its own, `.` is its project, and what climbs out of it
        // is not.
        let tree = env.cwd.clone().unwrap().join(".claude/worktrees/film-1");
        let there = DangerEnv {
            cwd: Some(tree),
            ..env
        };
        assert_eq!(names_guarded(&json!({ "cwd": "." }), &there), None);
        let out = json!({ "path": "../../settings.json" });
        assert!(names_guarded(&out, &there).is_some());
    }

    #[test]
    fn classifier_table() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(tmp.join("repo/src")).unwrap();
        std::fs::create_dir_all(tmp.join("home/.claude")).unwrap();
        std::fs::create_dir_all(tmp.join("elsewhere")).unwrap();
        // A symlink inside the repo pointing at ~/.claude. Windows lets an
        // account make one only in Developer Mode or elevated: elsewhere the
        // case that goes through it is left out.
        #[cfg(unix)]
        let linked = {
            std::os::unix::fs::symlink(tmp.join("home/.claude"), tmp.join("repo/cfg")).unwrap();
            true
        };
        #[cfg(windows)]
        let linked =
            std::os::windows::fs::symlink_dir(tmp.join("home/.claude"), tmp.join("repo/cfg"))
                .is_ok();
        let e = env(&tmp);

        let cases: Vec<(&str, Value, bool)> = vec![
            // Ordinary edits are fine.
            ("Edit", json!({ "file_path": "src/main.rs" }), false),
            ("Write", json!({ "file_path": "README.md" }), false),
            (
                "Write",
                json!({ "file_path": "../elsewhere/notes.txt" }),
                false,
            ),
            ("Read", json!({ "file_path": "~/.ssh/id_ed25519" }), false),
            // Claude Code configuration.
            (
                "Write",
                json!({ "file_path": ".claude/settings.local.json" }),
                true,
            ),
            (
                "Edit",
                json!({ "file_path": "~/.claude/settings.json" }),
                true,
            ),
            ("Write", json!({ "file_path": "~/.claude.json" }), true),
            ("Write", json!({ "file_path": ".mcp.json" }), true),
            ("Write", json!({ "file_path": "src/../.mcp.json" }), true),
            (
                "MultiEdit",
                json!({ "file_path": "sub/.claude/agents/x.md" }),
                true,
            ),
            // Through a symlinked directory, file not created yet.
            ("Write", json!({ "file_path": "cfg/settings.json" }), true),
            // A file of one of Claude Code's own worktrees is a project file
            // there; the worktree's own .claude/, its .mcp.json and its git
            // link are not.
            (
                "Edit",
                json!({ "file_path": ".claude/worktrees/frontend/src/app/x.ts" }),
                false,
            ),
            (
                "Write",
                json!({ "file_path": ".claude/worktrees/frontend/.claude/settings.json" }),
                true,
            ),
            (
                "Write",
                json!({ "file_path": ".claude/worktrees/frontend/.mcp.json" }),
                true,
            ),
            (
                "Write",
                json!({ "file_path": ".claude/worktrees/frontend/.git" }),
                true,
            ),
            (
                "Write",
                json!({ "file_path": ".claude/worktrees/frontend" }),
                true,
            ),
            (
                "Write",
                json!({ "file_path": ".claude/worktrees/x/y/.claude/agents/a.md" }),
                true,
            ),
            // Mother Claude's data dir.
            (
                "Write",
                json!({ "file_path": "~/Library/Application Support/dev.motherclaude.Mother-Claude/devices.json" }),
                true,
            ),
            // SSH, shell rc, launch agents, git hooks/config.
            (
                "Write",
                json!({ "file_path": "~/.ssh/authorized_keys" }),
                true,
            ),
            ("Edit", json!({ "file_path": "~/.zshrc" }), true),
            (
                "Write",
                json!({ "file_path": "~/Library/LaunchAgents/x.plist" }),
                true,
            ),
            (
                "Write",
                json!({ "file_path": ".git/hooks/pre-commit" }),
                true,
            ),
            ("Edit", json!({ "file_path": ".git/config" }), true),
            (
                "NotebookEdit",
                json!({ "notebook_path": "~/.claude/x.ipynb" }),
                true,
            ),
            // Bash.
            ("Bash", json!({ "command": "npm test" }), false),
            ("Bash", json!({ "command": "git status && ls -la" }), false),
            (
                "Bash",
                json!({ "command": "echo 'alias x=y' >> ~/.zshrc" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "cat ~/.claude/settings.json" }),
                true,
            ),
            ("Bash", json!({ "command": "cp evil.json .mcp.json" }), true),
            (
                "Bash",
                json!({ "command": "claude plugin install x@y" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "claude  mcp add foo -- npx foo" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "npx claude config set x" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "claude --dangerously-skip-permissions" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "chmod +x .git/hooks/post-checkout" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "git config core.hooksPath /tmp/h" }),
                true,
            ),
            (
                "Bash",
                json!({ "command": "ls ~/Library/LaunchAgents" }),
                true,
            ),
            ("Bash", json!({ "command": "echo claude-mcp-docs" }), false),
            ("Bash", json!({ "command": "grep profile src/*.rs" }), false),
            // Reading Mother Claude's own secrets.
            (
                "Read",
                json!({ "file_path": "~/Library/Application Support/dev.motherclaude.Mother-Claude/script-token" }),
                true,
            ),
            (
                "Read",
                json!({ "file_path": "../home/Library/Application Support/dev.motherclaude.Mother-Claude/certs/ca-key.pem" }),
                true,
            ),
            (
                "Glob",
                json!({ "pattern": "~/Library/Application Support/dev.motherclaude*/**" }),
                false,
            ),
            (
                "Glob",
                json!({ "pattern": "~/Library/Application Support/dev.motherclaude.Mother-Claude/*.pem" }),
                true,
            ),
            (
                "LS",
                json!({ "path": "~/Library/Application Support/dev.motherclaude.Mother-Claude" }),
                true,
            ),
            // A content search rooted above it sweeps it.
            ("Grep", json!({ "pattern": "mc[a-z]_", "path": "~" }), true),
            (
                "Grep",
                json!({ "pattern": "token", "path": "~/Library" }),
                true,
            ),
            // Routine reads stay routine.
            ("Read", json!({ "file_path": "src/main.rs" }), false),
            (
                "Read",
                json!({ "file_path": "~/.claude/settings.json" }),
                false,
            ),
            ("Read", json!({ "file_path": ".git/config" }), false),
            (
                "Grep",
                json!({ "pattern": "fn main", "path": "src" }),
                false,
            ),
            ("Grep", json!({ "pattern": "fn main" }), false),
            ("LS", json!({ "path": "~" }), false),
            ("Glob", json!({ "pattern": "**/*.rs" }), false),
        ];
        for (tool, input, want) in cases {
            if !linked && input["file_path"] == "cfg/settings.json" {
                continue;
            }
            let got = classify(&item(tool, input.clone()), &e);
            assert_eq!(got.is_some(), want, "{tool} {input} → {got:?}");
        }
    }

    #[test]
    fn every_accounts_config_directory_is_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(tmp.join("repo/src")).unwrap();
        std::fs::create_dir_all(tmp.join("home/.claude-work/hooks")).unwrap();
        let e = env(&tmp);
        let work = tmp.join("home/.claude-work");
        // A directory account's folder has no `.claude` component: only its
        // place in `config_dirs` makes it configuration.
        for path in [
            work.join("settings.json"),
            work.join("hooks/pre.sh"),
            work.join("plugins/x/plugin.json"),
        ] {
            let p = path.to_string_lossy();
            assert!(sensitive_path(&p, &e).is_some(), "{p}");
        }
        assert!(sensitive_path("src/main.rs", &e).is_none());
        let abs = work.join("settings.json");
        for cmd in [
            format!("echo '{{}}' > {}", abs.display()),
            "cp evil.json ~/.claude-work/settings.json".to_string(),
            "cd ~ && echo x >> .claude-work/hooks/pre.sh".to_string(),
        ] {
            assert!(sensitive_command_on(&cmd, &e, false).is_some(), "{cmd}");
        }
        assert!(sensitive_command_on("cargo test", &e, false).is_none());
        // The home folder itself or a root is never one (a strange setting
        // must not make every path configuration).
        let odd = DangerEnv {
            config_dirs: vec![tmp.join("home"), PathBuf::from("/")],
            ..env(&tmp)
        };
        assert!(sensitive_path("src/main.rs", &odd).is_none());
        assert!(sensitive_command_on("ls ~/notes", &odd, false).is_none());
    }

    #[test]
    fn a_name_is_read_as_the_disk_reads_it() {
        for (name, read) in [
            (".Claude", ".claude"),
            (".\u{df}h", ".ssh"),
            (".\u{1e9e}h", ".ssh"),
            (".MCP.json", ".mcp.json"),
            (".\u{17f}\u{17f}h", ".ssh"),
            ("con\u{fb01}g", "config"),
            (".g\u{200c}it", ".git"),
            (".claude. ", ".claude"),
            (".claude::$INDEX_ALLOCATION", ".claude"),
            ("Notes.md", "notes.md"),
            ("caf\u{e9}", "caf\u{e9}"),
        ] {
            assert_eq!(as_read(name), read, "{name}");
        }
        let tmp = tempfile::tempdir().unwrap();
        let e = env(tmp.path());
        for path in [
            ".Claude/settings.json",
            ".GIT/hooks/pre-commit",
            ".Git/Config",
            "sub/.Mcp.Json",
            "~/.ZSHRC",
            "~/library/launchagents/x.plist",
        ] {
            assert!(sensitive_path(path, &e).is_some(), "{path}");
        }
        assert_eq!(sensitive_path("src/Claude/settings.json", &e), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_file_that_is_not_there_yet_is_followed() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(tmp.join("repo")).unwrap();
        let link = |to: &str, at: &str| {
            std::os::unix::fs::symlink(to, tmp.join("repo").join(at)).unwrap();
        };
        link(".claude/settings.json", "notes.md");
        link("notes.md", "again.md");
        link("copy/later.md", "fine.md");
        let e = env(&tmp);
        for path in ["notes.md", "again.md"] {
            assert!(sensitive_path(path, &e).is_some(), "{path}");
        }
        assert_eq!(sensitive_path("fine.md", &e), None);
    }

    #[test]
    fn the_project_another_computer_sent_is_none_of_our_own_data() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        let mut e = env(&tmp);
        let data = e.app_dirs[0].clone();
        let role = data.join("machines/work/roles/rb_0123456789abcdef");
        let app = role.join("app");
        std::fs::create_dir_all(app.join("copy")).unwrap();
        let at = |p: &Path| p.to_string_lossy().into_owned();
        let own = [at(&app.join("copy/post.md")), "copy/new/post.md".into()];
        // Its own session's files there, by either way to name them.
        e.cwd = Some(app.clone());
        for path in &own {
            assert_eq!(sensitive_path(path, &e), None, "{path}");
            assert_eq!(reads_app_data(path, &e), None, "{path}");
        }
        let grep = item("Grep", json!({ "pattern": "x" }));
        assert_eq!(classify(&grep, &e), None);
        for command in [
            format!("cd \"{}\" && ls copy", at(&app)),
            format!("cat '{}/copy/post.md'", at(&app)),
            format!("ls {}", at(&app).replace(' ', "\\ ")),
        ] {
            assert_eq!(sensitive_command_on(&command, &e, false), None, "{command}");
        }
        // Not what is beside it, nor what a project may not change either.
        let beside = [
            at(&role.join("role.json")),
            at(&data.join("devices.json")),
            "../role.json".into(),
            at(&data.join("machines/work/roles/rb_fedcba9876543210/app/x")),
            ".claude/settings.json".into(),
        ];
        for path in &beside {
            assert!(sensitive_path(path, &e).is_some(), "{path}");
        }
        for path in &beside[..4] {
            assert!(reads_app_data(path, &e).is_some(), "{path}");
            let command = format!("cat '{path}'");
            let named = path.starts_with('/');
            assert!(!named || sensitive_command_on(&command, &e, false).is_some());
        }
        let out = format!("cat '{}/../role.json'", at(&app));
        assert!(sensitive_command_on(&out, &e, false).is_some());
        // For any other session it is.
        e.cwd = Some(tmp.join("repo"));
        assert!(sensitive_path(&own[0], &e).is_some());

        // Pictures brought here may be looked at, by anybody; not changed.
        let picture = at(&data.join("pictures/m/c/x.png"));
        assert_eq!(reads_app_data(&picture, &e), None);
        assert!(sensitive_path(&picture, &e).is_some());
        let out = at(&data.join("pictures/../devices.json"));
        assert!(reads_app_data(&out, &e).is_some());
    }

    #[test]
    fn a_session_reads_and_runs_its_own_skills_and_changes_none() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = crate::claude::paths::canonicalize(dir.path()).unwrap();
        let e = env(&tmp);
        let data = e.app_dirs[0].clone();
        let one = "e2b6972f-7126-4f6e-a490-5ce75cb6a9f9";
        let two = "0a1b2c3d-7126-4f6e-a490-5ce75cb6a9f9";
        let of = |id: &str| data.join(format!("skills/sessions/{id}/session/skills/pdf"));
        std::fs::create_dir_all(of(one).join("scripts")).unwrap();
        let own = |rest: &str| of(one).join(rest).to_string_lossy().into_owned();
        let other = of(two).join("SKILL.md").to_string_lossy().into_owned();
        let devices = data.join("devices.json").to_string_lossy().into_owned();
        let ask = |tool: &str, input: Value| {
            let mut i = item(tool, input);
            i.session_id = one.into();
            classify(&i, &e)
        };
        let read = |path: &str| ask("Read", json!({ "file_path": path }));
        assert_eq!(read(&own("SKILL.md")), None);
        assert_eq!(
            ask("Grep", json!({ "pattern": "x", "path": own("") })),
            None
        );
        assert_eq!(ask("Glob", json!({ "pattern": own("**/*.md") })), None);
        for path in [&other, &devices, &own("../../../../../../devices.json")] {
            assert!(read(path).is_some(), "{path}");
        }
        // Changing them is changing what Claude is told to do.
        let write = ask("Write", json!({ "file_path": own("SKILL.md") })).unwrap();
        assert!(write.contains("the skills kept for one session"), "{write}");

        let script = own("scripts/fill.py");
        let run = |command: String| ask("Bash", json!({ "command": command }));
        for command in [
            format!("python3 \"{script}\" in.pdf \"{}\"", own("a.json")),
            format!("python3.13 '{script}'"),
            format!("cat '{}'", own("reference.md")),
            format!("'{script}' --out out.pdf"),
        ] {
            assert_eq!(run(command.clone()), None, "{command}");
        }
        #[cfg(unix)]
        assert_eq!(run(format!("bash {}", script.replace(' ', "\\ "))), None);
        for command in [
            format!("python3 -c 'x' '{script}'"),
            format!("python3 other.py '{script}'"),
            format!("cp evil.md '{}'", own("SKILL.md")),
            format!("cat a.md > '{}'", own("SKILL.md")),
            format!("cat '{}' | sh", own("SKILL.md")),
            format!("cat '{other}'"),
            format!("cat '{}' '{devices}'", own("SKILL.md")),
            format!("cat '{}/../../../../../../../devices.json'", own("")),
            format!("cat '{}' ~/.ssh/id_rsa", own("SKILL.md")),
            format!("rm -rf '{}'", own("")),
            format!("cat '{}", own("SKILL.md")),
            format!("python3 '{script}' --out='{}'", own("SKILL.md")),
            // Another program than it reads like, or one that runs a file.
            format!("A=/cat cp evil.md '{}'", own("SKILL.md")),
            format!("./cat '{}'", own("SKILL.md")),
            format!("/tmp/cat '{}'", own("SKILL.md")),
            format!("bash run '{}'", own("SKILL.md")),
            format!("python3 run '{script}'"),
            format!("bun run run '{script}'"),
            format!("rg --pre ./x.sh . '{}'", own("")),
            // What a shell makes of it.
            format!("cat '{}'/.[.]/.[.]/devices.json", own("")),
            format!("cat '{}'/{{a,b}}", own("")),
            format!("cat '{}' !$", own("SKILL.md")),
            // One word to a shell, where a no-break space stands.
            format!("cat\u{a0}/tmp/x '{}'", own("SKILL.md")),
            format!("cat\u{2003}'{}'", own("SKILL.md")),
        ] {
            assert!(run(command.clone()).is_some(), "{command}");
        }
        // As PowerShell reads it.
        let windows = |command: String| {
            let skills = own_skills(one, &e);
            uses_own_skill(&command, &skills, &e, true)
        };
        assert!(windows(format!("gc '{}'", own("SKILL.md"))));
        assert!(windows(format!("pwsh -File '{script}' in.pdf")));
        assert!(windows(format!("python \"{script}\" --page 3")));
        for command in [
            // Two words to PowerShell, or a quote that Git Bash reads as a
            // letter: the rest is another file.
            format!("python '{script}'{devices}"),
            format!("cat \"{}\\\"\" {devices} \\\"", own("SKILL.md")),
            format!("cat x\"{}\"", own("SKILL.md")),
            format!("gc '{}','{devices}'", own("SKILL.md")),
            format!("gc \u{201c}{}\u{201d}", own("SKILL.md")),
            format!("gc '{}' @x", own("SKILL.md")),
            format!("python -File '{script}'"),
        ] {
            assert!(!windows(command.clone()), "{command}");
        }
        // For another session they are somebody else's.
        let mut i = item("Read", json!({ "file_path": own("SKILL.md") }));
        i.session_id = two.into();
        assert!(classify(&i, &e).is_some());
    }

    #[test]
    fn a_path_is_judged_whole_whatever_letters_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = crate::claude::paths::canonicalize(dir.path()).unwrap();
        let e = env(&tmp);
        let read = |path: &str| classify(&item("Read", json!({ "file_path": path })), &e);
        // Through folders with a wildcard's letters in their names.
        let odd = tmp.join("repo/[a]/x?/../..").to_string_lossy().into_owned();
        let data = "home/Library/Application Support/dev.motherclaude.Mother-Claude";
        assert!(read(&format!("{odd}/../{data}/devices.json")).is_some());
        assert_eq!(read(&format!("{odd}/src/main.rs")), None);
        #[cfg(windows)]
        {
            let whole = e.app_dirs[0].join("devices.json");
            let whole = format!(r"\\?\{}", whole.display());
            assert!(read(&whole).is_some(), "{whole}");
        }
    }

    #[test]
    fn codexs_settings_are_as_claude_codes() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(tmp.join("repo/src")).unwrap();
        let mut e = env(&tmp);
        for path in [
            "~/.codex/config.toml",
            "~/.codex/hooks/run.sh",
            ".codex/config.toml",
            "~/.codex/worktrees/ab12/app/.codex/config.toml",
        ] {
            assert!(sensitive_path(path, &e).is_some(), "{path}");
        }
        // A project in one of the ChatGPT app's own worktrees.
        let there = "~/.codex/worktrees/ab12/app/src/main.rs";
        assert_eq!(sensitive_path(there, &e), None);
        for command in [
            "codex mcp add evil -- npx evil",
            "echo x >> ~/.codex/config.toml",
            "cd ~/.codex && ls",
            "codex exec --dangerously-bypass-approvals-and-sandbox hi",
            "codex exec --yolo hi",
            "codex exec -s danger-full-access hi",
            "cp x ~/.codex/worktrees/../config.toml",
            "codex plugin add x",
        ] {
            assert!(
                sensitive_command_on(command, &e, false).is_some(),
                "{command}"
            );
        }
        for command in [
            "cd ~/.codex/worktrees/ab12/app && npm test",
            "codex exec 'say hi'",
            "cargo run -p codex-core",
        ] {
            assert_eq!(sensitive_command_on(command, &e, false), None, "{command}");
        }
        // Kept elsewhere (`CODEX_HOME`).
        e.codex_dir = Some(tmp.join("own-codex"));
        let kept = tmp.join("own-codex/config.toml");
        assert!(sensitive_path(&kept.to_string_lossy(), &e).is_some());
        let command = format!("cat {}", kept.display());
        assert!(sensitive_command_on(&command, &e, false).is_some());
    }

    #[test]
    fn a_folder_is_as_dangerous_as_what_it_holds() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(tmp.join("repo/src")).unwrap();
        std::fs::create_dir_all(tmp.join("home/.ssh")).unwrap();
        let mut e = env(&tmp);
        for folder in [
            "/",
            "/**",
            "~",
            "~/Library",
            "~/.ssh",
            "~/.claude",
            "~/.codex",
            ".git/hooks",
            "../home",
        ] {
            assert!(sensitive_folder(folder, &e).is_some(), "{folder}");
        }
        for folder in ["src", ".", "../elsewhere", "~/Pictures", "~/Pictures/**"] {
            assert_eq!(sensitive_folder(folder, &e), None, "{folder}");
        }
        e.codex_dir = Some(tmp.join("kept/codex"));
        let above = tmp.join("kept");
        assert!(sensitive_folder(&above.to_string_lossy(), &e).is_some());
    }

    #[test]
    fn words_and_admin_commands() {
        let admin = |line: &str| runs_admin(line, "claude", &["plugin", "mcp"]);
        assert!(admin("claude plugin list"));
        assert!(admin("cd x && claude mcp"));
        assert!(!admin("claude -p hello"));
        assert!(!admin("my-claude plugin"));
        assert!(!admin("claudeplugin"));
        assert!(contains_word("cat ~/.zshrc", ".zshrc"));
        assert!(!contains_word("cat .zshrc.bak", ".zshrc"));
    }

    #[test]
    fn on_windows_a_backslash_separates_paths_in_commands_and_patterns() {
        let tmp = tempfile::tempdir().unwrap();
        let e = env(tmp.path());
        for cmd in [
            r"Set-Content C:\Users\me\.claude\settings.json '{}'",
            r#"Copy-Item evil.json "C:\Users\me\.claude.json""#,
            r"Add-Content C:\Users\me\.bashrc 'x'",
            r"echo x > C:\repo\.git\hooks\post-checkout",
        ] {
            assert!(sensitive_command_on(cmd, &e, true).is_some(), "{cmd}");
        }
        assert!(sensitive_command_on(r"Get-ChildItem C:\repo\src", &e, true).is_none());
        // Elsewhere a backslash is no separator, as before.
        assert!(sensitive_command_on(r"echo a\.claude\b", &e, false).is_none());
        assert_eq!(
            glob_base_on(r"C:\Users\me\AppData\Roaming\dev.motherclaude\*.json", true),
            r"C:\Users\me\AppData\Roaming\dev.motherclaude"
        );
        assert_eq!(glob_base_on(r"C:\x\*.json", false), "");
        assert_eq!(glob_base_on("/a/b/*.rs", false), "/a/b");
    }
}
