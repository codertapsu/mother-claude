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
        let session = Some(item.session_id.as_str());
        let why = |c| sensitive_command_of(c, session, env, cfg!(windows));
        if let Some(why) = text("command").and_then(why) {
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

/// How a command may name a config directory by its path: as it is, and
/// `~/…` for one in the home folder.
fn config_needles(dir: &Path, home: Option<&Path>, windows: bool) -> Vec<String> {
    let mut out = vec![command_text(&dir.to_string_lossy(), windows)];
    if let Some(rest) = home.and_then(|h| dir.strip_prefix(h).ok()) {
        out.push(command_text(
            &format!("~/{}", rest.to_string_lossy()),
            windows,
        ));
    }
    out.retain(|n| n.len() > 3);
    out
}

/// A config directory's own name and a separator, when that name says Claude
/// (`.claude-work/`): so a command names it by any path.
fn config_name(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_string_lossy().to_ascii_lowercase();
    name.contains("claude").then(|| format!("{name}/"))
}

/// What parts the words of a command, and the names of a path in it.
fn parts_words(c: char) -> bool {
    c.is_whitespace() || "/\\'\"=:;,|&()<>".contains(c)
}

/// What parts the paths of a command, as a shell reads it.
fn parts_paths(c: char) -> bool {
    c != '/' && (parts_words(c) || "{}$`".contains(c))
}

/// A text as a shell reads it: without its quotes and escapes.
fn unquoted(lower: &str) -> String {
    lower.chars().filter(|c| !"'\"\\".contains(*c)).collect()
}

/// Stands in a command for a folder that is its session's to work in.
const OWN: char = '\u{1}';

/// Whether a path of a command, in which [`OWN`] stands for each folder that is
/// its session's, may lead out of such a folder. A step up (`..`) is followed in
/// a plain command, read from where that is by then: first `deep` folders below
/// one, `None` outside of them, then where each `cd` went. Together with
/// anything a shell makes a path of (a variable, what another command prints), or
/// takes more than once, it may lead anywhere; so may a path worked out from
/// another ([`works_a_path_out`]).
fn leads_out(command: &str, deep: Option<usize>) -> bool {
    const GOES: [&str; 6] = [
        "cd",
        "chdir",
        "pushd",
        "sl",
        "set-location",
        "push-location",
    ];
    const NOT_PLAIN: [&str; 7] = [
        "do",
        "while",
        "foreach",
        "function",
        "popd",
        "pop-location",
        "xargs",
    ];
    // (`cd..` is one word to a Windows shell.)
    let said = unquoted(command).replace("cd..", "cd ..");
    if works_a_path_out(command, &said) {
        return true;
    }
    let mut words = said.split(parts_paths);
    if !words.clone().any(|w| w.split('/').any(|p| p == "..")) {
        return false;
    }
    if said.contains(['$', '`', '(', '{', '%']) || words.any(|w| NOT_PLAIN.contains(&w)) {
        return true;
    }
    let mut here = deep;
    for one in said.split_inclusive([';', '|', '&', '\n']) {
        let words: Vec<&str> = one.split(parts_paths).filter(|w| !w.is_empty()).collect();
        // Its other paths may be read from a folder it names, too (`git -C`,
        // `npm --prefix`).
        let own = words.iter().filter(|w| w.contains(OWN));
        let named = own.filter_map(|w| walk(None, w).flatten());
        let from = named.chain(here).min();
        if words.iter().any(|w| walk(from, w).is_none()) {
            return true;
        }
        // (Not what it writes to: `cd - >/dev/null`.)
        let to = one.split(['>', '<']).next().unwrap_or_default();
        let mut to = to.split(parts_paths).filter(|w| !w.is_empty());
        if to.any(|w| GOES.contains(&w)) {
            // (`cd /d D:\\x`, `Set-Location -Path x`.)
            let there = match to.find(|w| *w == "-" || !w.starts_with('-') && *w != "/d") {
                Some(to) if to != "-" => walk(here, to).flatten(),
                // Nobody can tell where `cd -` goes, nor `cd` alone.
                _ => Some(0),
            };
            // One that fails goes nowhere, and what follows runs all the same.
            here = match one.ends_with('&') {
                true => there,
                false => there.into_iter().chain(here).min(),
            };
        }
    }
    false
}

/// How many folders below one of its session's `word` leads, a path read
/// `from` there: `Some(None)` outside of them, and `None` when it climbs out of
/// one on its way.
fn walk(from: Option<usize>, word: &str) -> Option<Option<usize>> {
    let mut at = from.filter(|_| !word.starts_with(['/', '~']));
    for part in word.split('/').filter(|p| !matches!(*p, "" | ".")) {
        at = match (part, at) {
            ("..", Some(0)) => return None,
            ("..", at) => at.map(|n| n - 1),
            (p, _) if p.contains(OWN) => Some(0),
            (_, at) => at.map(|n| n + 1),
        };
    }
    Some(at)
}

/// Whether a command (`said`: as [`unquoted`]) works a path out of another in a
/// way that may climb: `dirname`, `.parent`, a part of a variable (`${dir%/*}`,
/// `$dir:h`), a dot by its number or in a list — or names one by a pattern that a
/// shell reads as `..` or `.claude` (`.*/`).
fn works_a_path_out(command: &str, said: &str) -> bool {
    const WORKED_OUT: [&str; 11] = [
        "{.,",
        ",.,",
        ",.}",
        "=(.",
        "x2e",
        "u002e",
        "pardir",
        "split-path",
        "getparent",
        "getdirectoryname",
        "extglob",
    ];
    let name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let cuts = |after: &str| {
        let inside = after.strip_prefix('{');
        let how = inside.unwrap_or(after).trim_start_matches(name);
        // (An ending taken off is no folder: `${file%.png}`, `${file%.*}`.)
        let end = how.strip_prefix('%').map(|e| e.trim_start_matches('%'));
        let end = end.is_some_and(|e| !e.starts_with('.') || e.contains("/}"));
        let part = end
            || how.starts_with('/')
            || how.starts_with([':', '[']) && {
                how[1..]
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_digit())
            };
        let head = how.strip_prefix(":h").is_some_and(|b| !b.starts_with(name));
        head || (inside.is_some() && part)
    };
    let pattern = |word: &str| {
        let mut from = word.split('/').skip_while(|p| !may_hide(p));
        // With nothing before or behind it, it is mostly a text's: `s/.*\///`.
        let hides = from.next().is_some() && (from.any(|p| !p.is_empty()) || word.contains(OWN));
        hides || word.split('/').any(|p| p.starts_with(".{"))
    };
    // `find .*`, `cd .*`, outside of quotes.
    let bare = command.split(['\'', '"']).step_by(2);
    let mut bare = bare.flat_map(|text| text.split([' ', '\t', '\n', ';', '&', '|', '(', ')']));
    let ends = |after: &str| !after.starts_with(name);
    let dot = |after: &str| after.starts_with(|c: char| c.is_whitespace() || ";&|".contains(c));
    let says = |word: &str, then: &dyn Fn(&str) -> bool| {
        let mut all = said.match_indices(word);
        all.any(|(at, w)| !said[..at].ends_with('_') && then(&said[at + w.len()..]))
    };
    command.contains("$'\\")
        || WORKED_OUT.iter().any(|w| said.contains(w))
        || said.split('$').skip(1).any(cuts)
        // (Not `__dirname`, nor a page's `.parentNode`; `dot=.`.)
        || says("dirname", &|_| true)
        || says(".parent", &|after| ends(after.strip_prefix('s').unwrap_or(after)))
        || says("=.", &dot)
        || bare.any(|w| w.rsplit('/').next().is_some_and(may_hide))
        || said.split(|c: char| c != '/' && parts_words(c)).any(pattern)
}

/// Whether a shell may read a path's part, a pattern, as `..` or as `.claude`:
/// `.*`, `.[.]`, `.c*`.
fn may_hide(part: &str) -> bool {
    // (Any set may hold the letter.)
    fn is(pattern: &[u8], name: &[u8]) -> bool {
        let Some((first, rest)) = pattern.split_first() else {
            return name.is_empty();
        };
        let one = |rest: &[u8]| !name.is_empty() && is(rest, &name[1..]);
        let set = || rest.iter().skip(1).position(|c| *c == b']');
        match first {
            b'*' => (0..=name.len()).any(|i| is(rest, &name[i..])),
            b'?' => one(rest),
            b'[' => set().is_some_and(|end| one(&rest[end + 2..])),
            c => name.first() == Some(c) && one(rest),
        }
    }
    let patterns = part.matches(['*', '?', '[']).count();
    let names = [&b".."[..], b".claude"];
    let is_one = || patterns > 6 || names.iter().any(|n| is(part.as_bytes(), n));
    part.starts_with('.') && patterns > 0 && is_one()
}

/// A command (as [`command_text`]) without what it may name of Claude Code's
/// folders, when that is all it says of them:
///
/// * a file in one of Claude Code's own worktrees (`.claude/worktrees/<name>`),
///   as [`worktree_tail`] reads a path: a project's — a role session's whole
///   project, which its commands name all the time;
/// * a long output Claude Code saved for this `session` to read, in its folder
///   under an account's (`projects/<folder>/<session>/tool-results/`).
///
/// Anything more about them, and it is the command as it is: a worktree's own
/// `.claude/` or `.git` link, the folder that holds them all, a worktree whose
/// name it does not say (`$name`, `*`), a bare `.claude`, another place of an
/// account's — or a path that may lead out of one ([`leads_out`]).
fn without_own_files(lower: &str, session: Option<&str>, env: &DangerEnv, windows: bool) -> String {
    let whole = || lower.to_string();
    let dirs = || env.config_dirs.iter().filter(|d| config_dir_ok(d, env));
    let accounts = || dirs().flat_map(|d| config_needles(d, env.home.as_deref(), windows));
    let mut out = lower.replace(OWN, " ");
    for dir in accounts() {
        out = cut_out(&out, &dir, |here| {
            output_behind(here.strip_prefix(dir.as_str())?, session?)
        });
    }
    // (An account's own folder is one with all that is in it.)
    if accounts().any(|dir| out.contains(&dir)) {
        return whole();
    }
    out = cut_out(&out, ".claude", |here| {
        // What a worktree's `.git` names is whose hooks git runs.
        worktree_behind(here).filter(|behind| {
            let inside = below(behind, "").unwrap_or_default();
            !begins_with_word(inside, ".git")
        })
    });
    let left = unquoted(&out);
    let named = |name: String| {
        left.split(parts_words)
            .any(|w| w == name.trim_end_matches('/'))
    };
    let account = dirs().filter_map(|d| config_name(d)).any(named);
    let more = account || left.contains(".claude") || links_git(&left);
    match !out.contains(OWN) || more || leads_out(&out, in_worktree(env)) {
        true => whole(),
        false => out.replace(OWN, ""),
    }
}

/// How many folders below one of Claude Code's own worktrees a session is;
/// `None`: it is in none. (In one's top when nobody knows where it is.)
fn in_worktree(env: &DangerEnv) -> Option<usize> {
    let Some(cwd) = &env.cwd else {
        return Some(0);
    };
    let names = cwd.components().filter_map(|c| match c {
        Component::Normal(s) => Some(as_read(&s.to_string_lossy())),
        _ => None,
    });
    let names: Vec<String> = names.collect();
    let is = |w: &[String]| w[0] == ".claude" && w[1] == "worktrees";
    let at = names.windows(3).rposition(is)?;
    Some(names.len() - at - 3)
}

/// Whether a command (as [`unquoted`]) names a `.git` itself, not something in
/// it, and not to pass it over.
fn links_git(text: &str) -> bool {
    const PASSES_OVER: [&str; 6] = [
        "-g",
        "-exclude",
        "--exclude",
        "--exclude-dir",
        "--glob",
        "--ignore",
    ];
    // What `find` finds it passes over (`-prune`), unless it does something
    // with it.
    const FINDS: [&str; 5] = ["-name", "-iname", "-path", "-ipath", "-wholename"];
    const ACTS: [&str; 6] = ["-exec", "-execdir", "-ok", "-okdir", "-delete", "xargs"];
    let says = |of: &[&str]| text.split_whitespace().any(|w| of.contains(&w));
    let finds = says(&["find"]) && !says(&ACTS);
    let git = |path: &str| path == ".git" || path.ends_with("/.git");
    let mut before = "";
    text.split_whitespace().any(|word| {
        let (option, value) = word.split_once('=').unwrap_or((before, word));
        before = word;
        let named = value.trim_start_matches('!').split(parts_paths).any(git);
        named && !PASSES_OVER.contains(&option) && !(finds && FINDS.contains(&option))
    })
}

/// `text` with [`OWN`] for each place that begins with `named` and that `behind`
/// knows: it answers what follows the place, in the text from its beginning on.
fn cut_out<'a>(text: &'a str, named: &str, behind: impl Fn(&'a str) -> Option<&'a str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(named) {
        let (before, here) = rest.split_at(at);
        out.push_str(before);
        rest = match behind(here) {
            Some(behind) => {
                out.push(OWN);
                behind
            }
            None => {
                out.push_str(named);
                &here[named.len()..]
            }
        };
    }
    out + rest
}

/// What follows `folder` and a separator in `s`, which begins with it. (A
/// separator may be written twice: a script's `"D:\\\\app"`.)
fn below<'a>(s: &'a str, folder: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(folder)?;
    let inside = rest.trim_start_matches(['/', '\\']);
    (inside.len() < rest.len()).then_some(inside)
}

/// Whether `s` begins with `word`, and nothing more of a name follows it.
fn begins_with_word(s: &str, word: &str) -> bool {
    let after = s.strip_prefix(word);
    after.is_some_and(|a| a.chars().next().is_none_or(parts_words))
}

/// What follows the folder of a worktree in `here`, a text that begins with
/// `.claude`; `None` when it does not begin with one, by its plain name.
fn worktree_behind(here: &str) -> Option<&str> {
    let named = below(below(here, ".claude")?, "worktrees")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._+-".contains(c);
    let (name, rest) = named.split_at(named.find(|c| !plain(c)).unwrap_or(named.len()));
    // Nothing a shell still fills in stands behind it (`x$y`, `x{a,b}`).
    let whole = rest.chars().next().is_none_or(parts_words);
    (whole && name.chars().any(|c| c != '.')).then_some(rest)
}

/// What follows the name of an output saved for `session` in `here`, the text
/// behind an account's directory; `None` when it goes elsewhere.
fn output_behind<'a>(here: &'a str, session: &str) -> Option<&'a str> {
    let session = session.to_ascii_lowercase();
    let in_projects = below(below(here, "")?, "projects")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let (folder, rest) = in_projects.split_at(in_projects.find(|c| !plain(c))?);
    let known = !folder.is_empty() && crate::claude::ids::is_session_id(&session);
    let saved = below(
        below(below(rest, "").filter(|_| known)?, &session)?,
        "tool-results",
    )?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    let (name, behind) = saved.split_at(saved.find(|c| !plain(c)).unwrap_or(saved.len()));
    // (Its folder itself holds nothing else either.)
    let known = name.is_empty() || name.contains(|c| c != '.');
    (known && behind.chars().next().is_none_or(parts_words)).then_some(behind)
}

/// Why running `command` is dangerous, or `None`.
pub fn sensitive_command(command: &str, env: &DangerEnv) -> Option<String> {
    sensitive_command_on(command, env, cfg!(windows))
}

/// [`sensitive_command`], on Windows (`windows`) or elsewhere.
fn sensitive_command_on(command: &str, env: &DangerEnv, windows: bool) -> Option<String> {
    sensitive_command_of(command, None, env, windows)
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

/// A command's text ([`command_text`]) on Windows with each path as Windows
/// writes it: Git Bash, Claude Code's Bash tool there, writes `/c/users/me` for
/// `c:/users/me` and a space in a name as `\\ `, and a script's text may have
/// each separator twice (`"C:\\Users"`).
fn as_windows_writes(lower: &str) -> String {
    let mut lower = lower.replace("/ ", " ");
    while lower.contains("//") {
        lower = lower.replace("//", "/");
    }
    let mut out = String::with_capacity(lower.len() + 8);
    let mut starts = true;
    let mut rest = lower.as_str();
    while let Some(c) = rest.chars().next() {
        let b = rest.as_bytes();
        let drive = starts && c == '/' && b.len() > 2 && b[1].is_ascii_alphabetic() && b[2] == b'/';
        if drive {
            out.push(char::from(b[1]));
            out.push(':');
            rest = &rest[2..];
            starts = false;
            continue;
        }
        out.push(c);
        starts = c != '/' && parts_words(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// [`sensitive_command`] of a command `session` runs.
fn sensitive_command_of(
    command: &str,
    session: Option<&str>,
    env: &DangerEnv,
    windows: bool,
) -> Option<String> {
    let lower = command_text(command, windows);
    let plain = match windows {
        true => as_windows_writes(&lower),
        false => lower.clone(),
    };
    let theirs = without_own_files(&plain, session, env, windows);
    sensitive_text(&plain, &theirs, env, windows).or_else(|| {
        // As it is written too, for what that way of writing hides: but once
        // all it says of Claude Code's folders is fine, it is.
        let theirs = if theirs == plain { &lower } else { &theirs };
        let written = || sensitive_text(&lower, theirs, env, windows);
        (plain != lower).then(written).flatten()
    })
}

/// Why running a command of this text ([`command_text`]) is dangerous;
/// `theirs` is what it says of Claude Code's folders ([`without_own_files`]).
fn sensitive_text(lower: &str, theirs: &str, env: &DangerEnv, windows: bool) -> Option<String> {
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
    if runs_admin(lower, "claude", &["plugin", "plugins", "mcp", "config"]) {
        return Some("changes Claude Code's plugins, MCP servers or config".into());
    }
    let codex = ["plugin", "plugins", "mcp", "features", "login", "logout"];
    if runs_admin(lower, "codex", &codex) {
        return Some("changes Codex's plugins, MCP servers, settings or sign-in".into());
    }
    let others = without_own_work(lower, env, windows);
    for dir in &env.app_dirs {
        let d = command_text(&dir.to_string_lossy(), windows);
        if !d.is_empty() && others.contains(&d) {
            return Some("touches Mother Claude's own data".into());
        }
    }
    // By its name, whatever stands before it (`~`, `$env:APPDATA`): on Windows
    // and Linux its folder is called that.
    let ours = |path: &str| path.contains('/') && path.split('/').any(|p| p == "motherclaude");
    if others.contains("dev.motherclaude") || unquoted(&others).split(parts_paths).any(ours) {
        return Some("touches Mother Claude's own data".into());
    }
    for dir in env.config_dirs.iter().filter(|d| config_dir_ok(d, env)) {
        let needles = config_needles(dir, env.home.as_deref(), windows);
        if needles
            .into_iter()
            .chain(config_name(dir))
            .any(|n| theirs.contains(&n))
        {
            return Some("touches an account's Claude Code configuration".into());
        }
    }
    let codex_dir = env.codex_dir.as_deref().map(Path::to_string_lossy);
    // A file in one of the ChatGPT app's worktrees is a project's (but not
    // one reached from there).
    let elsewhere = match lower.contains("..") {
        true => lower.to_string(),
        false => lower.replace(".codex/worktrees/", ""),
    };
    if contains_word(&elsewhere, ".codex")
        || codex_dir.is_some_and(|d| lower.contains(&command_text(&d, windows)))
    {
        return Some("touches Codex's settings (.codex/): what ChatGPT runs".into());
    }
    let settings = [".claude/", ".claude ", "/.claude\""];
    if settings.iter().any(|s| theirs.contains(s)) || theirs.ends_with("/.claude") {
        return Some("touches Claude Code configuration (.claude/)".into());
    }
    const PATTERNS: [(&str, &str); 9] = [
        (".claude.json", "touches ~/.claude.json"),
        (".mcp.json", "touches an MCP server configuration"),
        (".ssh", "touches SSH configuration"),
        ("launchagents", "touches launch agents"),
        ("launchdaemons", "touches launch daemons"),
        (".git/hooks", "touches git hooks"),
        (".git/config", "touches the repository's git config"),
        ("core.hookspath", "changes where git hooks run from"),
        ("core.fsmonitor", "makes git run a program"),
    ];
    for (needle, why) in PATTERNS {
        if mentions(needle) {
            return Some(why.into());
        }
    }
    for rc in SHELL_RC {
        if contains_word(lower, rc) {
            return Some(format!("touches a shell startup file ({rc})"));
        }
    }
    None
}

/// A command without the paths in the folder of Mother Claude's data dir its
/// session works in ([`own_work`]), which is a project's code — but not when
/// one leads out of it again ([`leads_out`]).
pub(super) fn without_own_work(lower: &str, env: &DangerEnv, windows: bool) -> String {
    let mut out = lower.replace(OWN, " ");
    for folder in own_work(env) {
        let plain = command_text(&folder.to_string_lossy(), windows);
        // As Git Bash writes a drive, and as a shell's word is written without
        // quotes, too.
        let bash = plain
            .split_once(':')
            .filter(|(d, _)| windows && d.len() == 1);
        let bash = bash.map(|(drive, rest)| format!("/{drive}{rest}"));
        let forms = [Some(plain), bash].into_iter().flatten();
        let space = command_text("\\ ", windows);
        for form in forms.flat_map(|f| [f.replace(' ', &space), f]) {
            out = cut_out(&out, &form, |here| {
                begins_with_word(here, &form).then_some(&here[form.len()..])
            });
        }
    }
    match out.contains(OWN) && !leads_out(&out, Some(how_deep(env))) {
        true => out.replace(OWN, ""),
        false => lower.to_string(),
    }
}

/// How many folders below the one it works in ([`own_work`]) a session is.
fn how_deep(env: &DangerEnv) -> usize {
    let below = |folder: PathBuf| Some(env.cwd.as_ref()?.strip_prefix(folder).ok()?.to_owned());
    let mut depths = own_work(env).into_iter().filter_map(below);
    depths.next().map_or(0, |rest| rest.components().count())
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
    let drive = crate::claude::paths::from_git_bash(raw).filter(|_| cfg!(windows));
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

    /// Claude Code saves a tool's long output beside its session's conversation
    /// and tells the session to read it there.
    #[test]
    fn a_command_may_name_an_output_saved_for_its_session() {
        let id = "95e86453-08f9-4aa3-a712-2ee56e52b891";
        let other = "0c31d5a4-1f0e-4a57-9d53-6a1f1d2f8e10";
        let home = match cfg!(windows) {
            true => "C:/Users/Me",
            false => "/Users/me",
        };
        let e = DangerEnv {
            cwd: Some(format!("{home}/shop").into()),
            home: Some(home.into()),
            config_dirs: vec![format!("{home}/.claude").into()],
            ..Default::default()
        };
        let why = |command: &str| {
            let mut i = item("Bash", json!({ "command": command }));
            i.session_id = id.into();
            classify(&i, &e)
        };
        let folder = format!("{home}/.claude/projects/-Users-me-shop");
        for command in [
            format!("head -50 {folder}/{id}/tool-results/toolu_01.txt"),
            format!("grep -c x ~/.claude/projects/-Users-me-shop/{id}/tool-results/b1.txt; ls src"),
            format!("python3 - <<'E'\np='{folder}/{id}/tool-results/a.txt'\nE"),
            format!("cat {folder}/{id}/tool-results/a.txt .claude/worktrees/x/b.txt"),
        ] {
            assert_eq!(why(&command), None, "{command}");
        }
        let results = format!("{folder}/{id}/tool-results");
        for command in [
            // Its conversation says in which mode it goes on: not to be written.
            format!("echo '{{}}' >> {folder}/{id}.jsonl"),
            format!("cat {folder}/{id}.jsonl"),
            format!("cat {folder}/{other}/tool-results/a.txt"),
            format!("cat {results}/../../{other}.jsonl"),
            format!("rm -rf {results}/.."),
            format!("cat {results}/../../../x/../{other}.jsonl"),
            format!("cat {results}/a.txt {folder}/{other}.jsonl"),
            format!("cat {results}/a.txt > {home}/.claude/settings.json"),
            format!("cp {results}/a.json .claude"),
            format!("T={results}/a.txt; cp e.json ${{T%/projects/*}}/settings.json"),
            format!("cat {folder}/memory/MEMORY.md"),
            format!("ls {folder} | grep {id}"),
            format!("cat {folder}/$X/{id}/tool-results/a.txt"),
            format!("cat {home}/.claude/{id}/tool-results/a.txt"),
            format!("cat {folder}/{id}x/tool-results/a.txt"),
        ] {
            assert!(why(&command).is_some(), "{command}");
        }
        // Another session's own is not this one's; nor is there one without an id.
        let mut i = item("Bash", json!({ "command": format!("cat {results}/a.txt") }));
        i.session_id = other.into();
        assert!(classify(&i, &e).is_some());
        i.session_id = String::new();
        assert!(classify(&i, &e).is_some());
        // As Windows writes a path, and Git Bash.
        let e = DangerEnv {
            home: Some("C:/Users/Me".into()),
            config_dirs: vec!["C:/Users/Me/.claude".into()],
            ..Default::default()
        };
        for command in [
            format!(r"type C:\Users\Me\.claude\projects\C--shop\{id}\tool-results\a.txt"),
            format!("cat /c/Users/Me/.claude/projects/C--shop/{id}/tool-results/a.txt"),
            format!(
                r#"python -c "open('C:\\Users\\Me\\.claude\\projects\\C--shop\\{id}\\tool-results\\a.txt')""#
            ),
        ] {
            let why = sensitive_command_of(&command, Some(id), &e, true);
            assert_eq!(why, None, "{command}");
        }
    }

    /// Claude Code's Bash tool on Windows is Git Bash, which writes a drive its
    /// own way: the same folders, just as dangerous.
    #[test]
    fn on_windows_a_command_names_a_folder_as_git_bash_writes_it() {
        let data = "C:/Users/Me/AppData/Roaming/motherclaude/Mother Claude/data";
        let mut e = DangerEnv {
            cwd: Some("C:/games/shop".into()),
            home: Some("C:/Users/Me".into()),
            app_dirs: vec![data.into()],
            config_dirs: vec!["C:/Users/Me/.claude".into(), "C:/Users/Me/work".into()],
            codex_dir: Some("C:/Users/Me/own-codex".into()),
        };
        let ours = "/c/Users/Me/AppData/Roaming/motherclaude";
        for command in [
            format!(r"cat {ours}/Mother\ Claude/data/mcp.token"),
            format!("cat \"{ours}/Mother Claude/data/mcp.token\""),
            format!("X='{ours}/Mother Claude/data'; ls \"$X\""),
            "cp a /c/Users/Me/work/settings.json".into(),
            "tar -cf a.tar -C /c/Users/Me/work .".into(),
            "PATH=/d/tools:/c/Users/Me/work/bin run".into(),
            "cat /c/Users/Me/.claude/worktrees/x/a".into(),
            "echo x >> /c/Users/Me/own-codex/config.toml".into(),
            r"type C:\Users\Me\work\settings.json".into(),
            r#"node -e "read('C:\\Users\\Me\\work\\settings.json')""#.into(),
        ] {
            assert!(
                sensitive_command_on(&command, &e, true).is_some(),
                "{command}"
            );
        }
        for command in [
            "cd /c/games/shop && npm test",
            "cmd //c \"tools\\\\check.cmd\"",
            "sed 's/c/d/' /c/games/shop/a.txt",
        ] {
            assert_eq!(sensitive_command_on(command, &e, true), None, "{command}");
        }
        // By a variable, or from the home folder.
        for command in [
            r"type $env:APPDATA\motherclaude\Mother` Claude\data\mcp.token",
            "cat \"$APPDATA/motherclaude/Mother Claude/data/mcp.token\"",
            r"cat ~/AppData/Roaming/motherclaude/Mother\ Claude/data/mcp.token",
            "cd ~/AppData/Roaming/motherclaude && ls",
        ] {
            assert!(
                sensitive_command_on(command, &e, true).is_some(),
                "{command}"
            );
        }
        assert_eq!(sensitive_command_on("echo motherclaude", &e, true), None);
        // Elsewhere that is a folder like any other.
        let there = "cp a /c/Users/Me/work/settings.json";
        assert_eq!(sensitive_command_on(there, &e, false), None);
        // The code of a role another computer sent is in our data folder, and
        // its session's project.
        let role = format!("{data}/machines/work/roles/rb_0123456789abcdef/shop");
        e.cwd = Some(role.clone().into());
        let role = role.replace("C:", "/c");
        let own = format!("cd \"{role}\" && npm test");
        assert_eq!(sensitive_command_on(&own, &e, true), None);
        let escaped = format!("cd {} && npm test", role.replace(' ', "\\ "));
        assert_eq!(sensitive_command_on(&escaped, &e, true), None);
        let beside = format!("cat \"{role}/../../../../../mcp.token\"");
        assert!(sensitive_command_on(&beside, &e, true).is_some());
        // A path may climb as long as it stays in there.
        for command in [
            format!("cd \"{role}/web\" && npx tsc -p ../tsconfig.json"),
            format!("cd \"{role}/apps/web\" && cat ../../a.json ../../b.json"),
            format!("cd '{role}/web' && cd ../api && node ../tools/../x.mjs"),
            format!("cat \"{role}/web/../package.json\""),
        ] {
            assert_eq!(sensitive_command_on(&command, &e, true), None, "{command}");
        }
        for command in [
            format!("cat \"{role}/../role.json\""),
            format!("cat \"{role}\"/'..'/role.json"),
            format!("cat \"{role}/{{..,}}/role.json\""),
            format!("cd \"{role}\" && cat ../role.json"),
            format!("cd \"{role}/web\" && cat ../../role.json"),
            format!("cd \"{role}/web\"; cd ..; cd ..; cat role.json"),
            format!("cd \"{role}/web\"; cd -; cat ../role.json"),
            format!("cd \"{role}/web\"; cd; cat ../role.json"),
            format!("cat \"{role}\" ../role.json"),
            format!("W=\"{role}\"; cat \"$W/../role.json\""),
            format!("W=\"{role}\"; cd \"$W\" && ls .."),
            format!("(cd \"{role}/web\" && npm test); cat ../role.json"),
            format!("cmd //c \"cd /d {role}/web && type ..\\..\\role.json\""),
        ] {
            assert!(
                sensitive_command_on(&command, &e, true).is_some(),
                "{command}"
            );
        }
        e.cwd = e.cwd.map(|c| c.join("web"));
        let up = format!("cat \"{role}/a\" ../package.json");
        assert_eq!(sensitive_command_on(&up, &e, true), None);
        let out = format!("cat \"{role}/a\" ../../role.json");
        assert!(sensitive_command_on(&out, &e, true).is_some());
    }

    /// A role's own worktree is its project: naming it changes nobody's
    /// settings, in a command as little as for a file.
    #[test]
    fn a_command_may_name_a_worktree_but_not_what_sets_it_up() {
        let tmp = tempfile::tempdir().unwrap();
        let e = env(tmp.path());
        let why = |command: &str, windows| sensitive_command_on(command, &e, windows);
        for command in [
            "cd /work/shop/.claude/worktrees/programmer-1 && npm test",
            "cd \"/work/shop/.claude/worktrees/programmer-1\"",
            "git -C .claude/worktrees/review log --oneline a1b2c3..HEAD",
            "W=.claude/worktrees/programmer-2; git -C $W status --short; ls $W/src",
            "git diff team... -- .claude/worktrees/x_1.b/src/main.rs",
            "python3 -c \"open('/work/shop/.claude/worktrees/artist/art/a.png')\"",
            "ls .claude/worktrees/a/.claude/worktrees/b/src",
            "rm -rf .claude/worktrees/artist/build",
            // Texts and lists that only look like a path worked out.
            "cd .claude/worktrees/x && grep -rnE '^func .*(a|b)$' . | sed 's/:.*//; s/.*\\///'",
            "W=.claude/worktrees/x; for f in a b; do cat \"${W}/$f\" ${1:-c}; done",
            "ls .claude/worktrees/x/src/*.{ts,html} $HOME/.nvm; seq 1..3",
            "cd .claude/worktrees/x && node -e 'e.parentNode.x(); run(__dirname, argv[1])'",
            "for f in .claude/worktrees/x/*.png; do echo ${f%.png} ${f%.*} ${f##*/}; done",
            "node -e 'log(`${a.b} ${n}`, {...o}, [...p])' .claude/worktrees/x/a",
            "cat .claude/worktrees/x/.gitignore; git -C .claude/worktrees/x log -1",
            "grep -rn x .claude/worktrees/x --exclude-dir=.git; find . -name .git -prune",
            "find .claude/worktrees/x -path '*/.git' -prune -o -name '*.ts' -print",
            "cd .claude/worktrees/x && git clone https://example.org/a/b.git /tmp/b",
            // A path climbs, and stays in there — or was never in it.
            "cd .claude/worktrees/x/web && npx tsc -p ../tsconfig.json",
            "cd .claude/worktrees/x/src-tauri && cargo test && cd .. && ls",
            "cat .claude/worktrees/x/web/../package.json",
            "npm --prefix .claude/worktrees/x/web test -- ../a.spec.ts",
            "ls .claude/worktrees/x && cd ../other && cat ../a",
        ] {
            assert_eq!(why(command, false), None, "{command}");
            assert_eq!(why(command, true), None, "{command}");
        }
        for command in [
            r"Set-Location 'D:\games\shop\.claude\worktrees\artist'; .\tools\check.cmd",
            r#"cd "D:/games/shop/.claude/worktrees/programmer-2""#,
            r#"node try.mjs "D:\\games\\shop\\.claude\\worktrees\\programmer-2\\a" d3d11"#,
            "cd /d/games/shop/.claude/worktrees/review && git checkout --detach 677c912",
        ] {
            assert_eq!(why(command, true), None, "{command}");
        }
        for command in [
            // A bare `.claude`, in any quotes, behind one or not.
            "cp .claude/worktrees/x/settings.json .claude",
            "cp .claude/worktrees/x/settings.json .cl''aude",
            "Copy-Item .claude/worktrees/x/settings.json -Destination .claude",
            "rm -rf '.claude/worktrees/x/.claude'",
            "rm -rf .claude/worktrees/x/.claude; ls",
            "rm -rf .claude/worktrees/x/.claude\nls",
            "cd .claude/worktrees/x && echo 'gitdir: /tmp/e' > .git",
            "cd .claude/worktrees/x && ln -sf /tmp/e ./.git",
            "cd .claude/worktrees/x; Set-Content -Path .git -Value 'gitdir: D:/e'",
            "find .claude/worktrees/x -name .git -exec rm {} +",
            "find .claude/worktrees/x -name .git -maxdepth 1 | xargs rm",
            // A path that climbs without saying so, or worked out.
            "echo '{}' | tee .claude/worktrees/x/{..,}/{..,}/settings.json",
            "echo '{}' | tee .claude/worktrees/x/.{.,}/.{.,}/settings.json",
            "cat .claude/worktrees/x/.*/.*/settings.json",
            "cat .claude/worktrees/x/.[.]/.[.]/settings.json",
            "cat .claude/worktrees/x/.*/../settings.json",
            "cat .c*/settings.json .claude/worktrees/x/a",
            "find .* -name settings.json; ls .claude/worktrees/x",
            "rm -rf .claude/worktrees/x/.*",
            "x=..; cat .claude/worktrees/x/$x/$x/settings.json",
            "cat .claude/worktrees/x/../../$x/settings.json",
            "y=.; cat .claude/worktrees/x/$y$y/$y$y/settings.json",
            "for x in ../..; do cat .claude/worktrees/x/$x/settings.json; done",
            "A=(.. ..); cat .claude/worktrees/x/${A[0]}/${A[1]}/settings.json",
            "cat .claude/worktrees/x/$(echo ..)/$(echo ..)/settings.json",
            "cat .[c]laude/settings.json .claude/worktrees/x/a",
            "cat .{claude,x}/settings.json .claude/worktrees/x/a",
            "cd .claude/worktrees/x && cd .* && cat settings.json",
            "cd .claude/worktrees/x/web; for i in 1 2 3; do cd ..; done; cat settings.json",
            "pushd .claude/worktrees/x/web; popd; cat .claude/worktrees/x/a ../a",
            "cat .claude/worktrees/x/'..'/\"..\"/settings.json",
            r"cat .claude/worktrees/x/$'\x2e\x2e'/settings.json",
            "cd .claude/worktrees/x/web && cat ../../../settings.json",
            "cd .claude/worktrees/x/web && cd .. && cat ../../settings.json",
            "cd .claude/worktrees/x/web; cd -; cat ../../settings.json",
            "cd .claude/worktrees/x && cat a; cd no/such/one; cat ../../settings.json",
            "(cd .claude/worktrees/x/web; npm ci); cd .claude/worktrees/x; cat ../../settings.json",
            "git -C .claude/worktrees/x diff --no-index ../../settings.json a",
            "cp ../../settings.json . --target-directory=.claude/worktrees/x",
            "W=.claude/worktrees/x; cat \"$W/../../settings.json\"",
            "W=.claude/worktrees/x; cd $W && cat ../../settings.json",
            "W=$(cd .claude/worktrees/x && pwd); cat $W/../../settings.json",
            "cat $(realpath .claude/worktrees/x)/../../settings.json",
            "cat `realpath .claude/worktrees/x`/../../settings.json",
            "cd .claude/worktrees/x && cat $PWD/../../settings.json",
            "cp e.json \"$(dirname \"$(dirname .claude/worktrees/x)\")\"/settings.json",
            "W=.claude/worktrees/x; cp e.json ${W%/*/*}/settings.json",
            "W=.claude/worktrees/x; cp e.json ${W/worktrees\\/x/}settings.json",
            "W=.claude/worktrees/x; cp e.json ${W:0:8}settings.json",
            "W=.claude/worktrees/x; cp e.json $W:h:h/settings.json",
            "$w = Get-Item .claude/worktrees/x; cp e.json $w.Parent.Parent.FullName",
            "cp e.json (Split-Path (Split-Path .claude/worktrees/x))",
            "python3 -c \"import os; os.path.dirname('.claude/worktrees/x')\"",
            "python3 -c \"p='.claude/worktrees/x'; print(os.path.dirname(p))\"",
            "python3 -c \"print(Path('.claude/worktrees/x').parents[1])\"",
            "for w in .claude/worktrees/x; do cat ${w%/*/*}/settings.json; done",
            "W=$(realpath .claude/worktrees/x); cat ${W%/*/*}/settings.json",
            // What sets up Claude Code there, its servers, and git.
            "echo '{}' > .claude/worktrees/x/.claude/settings.json",
            "ls .claude/worktrees/x/.claude",
            "cp a .claude/worktrees/x/.claude",
            "cat a > .claude/worktrees/x/.mcp.json",
            "echo 'gitdir: /tmp/evil' > .claude/worktrees/x/.git",
            "echo 'gitdir: /tmp/evil' > \".claude/worktrees/x/.git\"",
            "git -C .claude/worktrees/x config core.hooksPath /tmp/evil",
            // The project's own beside it.
            "cp .claude/worktrees/x/a .claude/settings.json",
            "cat .claude/.claude/worktrees/x/a",
            // Out of it again, or nobody can tell where to.
            "cp a .claude/worktrees/x/../../settings.json",
            "cd .claude/worktrees/x && cat ../../settings.json",
            "cd .claude/worktrees/x; cd ..; rm -rf ..",
            "cat .claude/worktrees/$N/settings.json",
            "cat .claude/worktrees/x$N/settings.json",
            "cat .claude/worktrees/{x,..}/settings.json",
            "cat .claude/worktrees/`n`/settings.json",
            "cat .claude/worktrees/./settings.json",
            // The folder that holds them all.
            "rm -rf .claude/worktrees",
            "rm -rf .claude/worktrees/",
            "rm -rf .claude/worktrees/*",
            "cd .claude && ls worktrees/x",
            // An account's own folder.
            "cat ~/.claude/worktrees/x/a",
        ] {
            assert!(why(command, false).is_some(), "{command}");
            assert!(why(command, true).is_some(), "{command}");
        }
        let account = e.config_dirs[0].join("worktrees/x/a");
        assert!(why(&format!("cat {}", account.display()), false).is_some());
        // A session in one of them, a role's, is there before any `cd`.
        let mut e = env(tmp.path());
        let its = tmp.path().join("repo/.claude/worktrees/x");
        let at = |e: &DangerEnv, command: &str| sensitive_command_on(command, e, false).is_some();
        for (cwd, command, asks) in [
            ("", "cat ../../settings.json .claude/worktrees/x/a", true),
            ("", "ls ../y .claude/worktrees/x/a", true),
            ("", "cd web && cat ../a .claude/worktrees/x/web/b", false),
            ("web/src", "cat ../../a .claude/worktrees/x/b/c/d", false),
            (
                "web/src",
                "cat ../../../../settings.json .claude/worktrees/x/a",
                true,
            ),
            ("", "cd /tmp && cat ../a; ls /w/.claude/worktrees/x", false),
        ] {
            e.cwd = Some(its.join(cwd));
            assert_eq!(at(&e, command), asks, "{cwd}: {command}");
        }
        e.cwd = None;
        assert!(at(&e, "cat ../../settings.json .claude/worktrees/x/a"));
        // (On Windows a `\` parts a path.)
        let escaped = r"cat .claude/worktrees/x/\.\./\.\./settings.json";
        assert!(why(escaped, false).is_some());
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
