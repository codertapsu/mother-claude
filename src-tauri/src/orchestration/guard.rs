//! The ownership guard (docs/TEAMS.md "The guard"; plan §8): a role session
//! changes only the files its role owns.
//!
//! For a role session, an `Edit`/`Write`/`MultiEdit`/`NotebookEdit` whose
//! target is outside the role's path globs is denied with the reason told to
//! the model, and so is a `Bash` or `PowerShell` command whose write targets
//! are detectably outside (redirections, `cp`/`mv`/`rm`/`touch`/`mkdir`/
//! `tee`/`sed -i`/…, the common PowerShell cmdlets; a target computed by a
//! variable, a glob or a subshell is not detectable and passes). A read-only
//! role writes nothing. The OS temp folders and `/dev/*` belong to no role.
//!
//! In a copy of its own a role may also change and delete what git ignores
//! there ([`but_leftovers`]): what its own runs left, which no glob names and
//! which reaches no commit and no other role.
//!
//! The globs are relative to the role's base: its worktree
//! (`<project>/.claude/worktrees/<role>`) for a role that runs in one, else
//! the project root; they read like Claude Code's own path rules (gitignore
//! style): `src/app/**`, `docs/`, and a pattern without a `/` (`*.md`)
//! matches a name at any depth. Paths are compared as their own form says —
//! a Windows path (`C:\…`, `\\server\share\…`) without regard to case or to
//! which separator, a Mac's exactly — so both forms are checked the same on
//! either machine; on this machine's own paths the symlink-resolved form must
//! pass too.
//!
//! The same callback lets the git commands a task's packet opens with run
//! without a permission card ([`owned_start_command`]): Mother Claude wrote
//! them itself.
//!
//! Where it runs: owned sessions register a `PreToolUse` callback in
//! `initialize` (`hooks`), which the CLI asks before every matching tool call
//! in every permission mode — `can_use_tool` alone is never asked in
//! `acceptEdits` for an edit (verified, docs/TEAMS.md "Spike") — and
//! `can_use_tool` checks again; foreign sessions that took a role go through
//! the plugin's `PreToolUse` decide hook; a role ChatGPT runs changes
//! nothing by itself, so what it would change is asked, and answered here
//! first ([`chatgpt_asks`], `chatgpt::approvals`). Every denial is audited
//! (`team.guard.deny`: session, role, tool, target — never the content or
//! the command) and told to the desktop.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::extension::upload::secret_file;
use crate::machines::code::GitRunner;
use crate::machines::moves::ignored::ignored_by_git;
use crate::pending::{sensitive_path, DangerEnv};
use crate::server::hooks::HookPayload;
use crate::state::AppState;

/// The id of the `PreToolUse` callback a role session registers.
pub const HOOK_CALLBACK_ID: &str = "mc_team_guard";
/// The tools the callback is asked for.
pub const GUARDED_MATCHER: &str = "Edit|Write|MultiEdit|NotebookEdit|Bash|PowerShell";
/// And the tools of the user's other MCP servers, for what a team may use of
/// them ([`super::outside`]): never Mother Claude's own.
pub const OTHER_APPS_MATCHER: &str = "^mcp__(?!plugin_mother-claude_mc__).+";
const WRITE_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const SHELL_TOOLS: [&str; 2] = ["Bash", "PowerShell"];

/// What the guard holds a role session to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub team: String,
    pub role: String,
    pub role_title: String,
    /// The folder its globs are relative to (its worktree or the project).
    pub base: String,
    /// That folder is a checkout of its own (a worktree, or its copy on a
    /// computer that runs it for another one's team): nobody else works there.
    pub own_copy: bool,
    pub globs: Vec<String>,
    /// What its team owns there, when it works for another team: a file must
    /// be one of these too. Empty: no limit.
    pub owns: Vec<String>,
    pub read_only: bool,
    /// The lead's session name, when the role has a lead to write to (the
    /// reason then says so): `None` for the lead itself and for a role
    /// this computer runs for a team whose computer carries no team
    /// messages.
    pub lead_name: Option<String>,
    /// For the lead of a team that works for another: that team's label,
    /// whose lead it asks for a change outside its own team's part.
    pub leading: Option<String>,
}

impl Rule {
    /// Whether it limits anything.
    pub fn limits(&self) -> bool {
        self.read_only || !self.globs.is_empty() || !self.owns.is_empty()
    }
}

// ─────────────────────────────── paths ───────────────────────────────

/// An absolute path as its own form writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parts {
    windows: bool,
    /// `/`, `C:` or `\\server\share`.
    root: String,
    comps: Vec<String>,
}

impl Parts {
    /// Parse an absolute path (Mac/Linux `/…`, Windows `C:\…`, `C:/…`,
    /// `\\server\share\…`, `\\?\…`); `None` for a relative one.
    pub fn absolute(p: &str) -> Option<Parts> {
        let p = p.trim();
        let p = if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = p.strip_prefix(r"\\?\") {
            rest.to_string()
        } else {
            p.to_string()
        };
        if crate::claude::paths::is_windows_absolute(&p) {
            let (root, rest) = if let Some(unc) = p.strip_prefix(r"\\") {
                let mut it = unc.splitn(3, ['\\', '/']);
                let server = it.next().unwrap_or_default();
                let share = it.next().unwrap_or_default();
                (
                    format!(r"\\{server}\{share}"),
                    it.next().unwrap_or_default().to_string(),
                )
            } else {
                (p[..2].to_string(), p[2..].to_string())
            };
            let mut out = Parts {
                windows: true,
                root,
                comps: Vec::new(),
            };
            out.push_rel(&rest);
            return Some(out);
        }
        if let Some(rest) = p.strip_prefix('/') {
            let mut out = Parts {
                windows: false,
                root: "/".into(),
                comps: Vec::new(),
            };
            out.push_rel(rest);
            return Some(out);
        }
        None
    }

    /// Append a relative path, folding `.` and `..` (never above the root).
    fn push_rel(&mut self, rel: &str) {
        let seps: &[char] = if self.windows { &['/', '\\'] } else { &['/'] };
        for c in rel.split(seps) {
            match c {
                "" | "." => {}
                ".." => {
                    self.comps.pop();
                }
                other => self.comps.push(other.to_string()),
            }
        }
    }

    fn same(&self, a: &str, b: &str) -> bool {
        if self.windows {
            a.to_lowercase() == b.to_lowercase()
        } else {
            a == b
        }
    }

    /// The components of `self` below `base`, or `None` when it is not
    /// inside it.
    pub fn below(&self, base: &Parts) -> Option<Vec<String>> {
        if self.windows != base.windows || !self.same(&self.root, &base.root) {
            return None;
        }
        if base.comps.len() > self.comps.len() {
            return None;
        }
        for (a, b) in base.comps.iter().zip(&self.comps) {
            if !self.same(a, b) {
                return None;
            }
        }
        Some(self.comps[base.comps.len()..].to_vec())
    }

    fn starts_with(&self, prefix: &[&str]) -> bool {
        self.comps.len() >= prefix.len()
            && prefix.iter().zip(&self.comps).all(|(p, c)| self.same(p, c))
    }

    /// As written for a person.
    pub fn display(&self) -> String {
        if self.windows {
            let sep = if self.root.ends_with('\\') { "" } else { "\\" };
            format!("{}{sep}{}", self.root, self.comps.join("\\"))
        } else {
            format!("/{}", self.comps.join("/"))
        }
    }
}

/// `raw` (absolute, `~/…` or relative to `cwd`) as an absolute path. On
/// Windows, which `cwd` and `home` tell, `/c/Users/me` is `C:\Users\me`: the
/// Bash tool is Git Bash there, and the file tools take its paths too.
pub fn resolve(raw: &str, cwd: Option<&Parts>, home: Option<&Parts>) -> Option<Parts> {
    let windows = [cwd, home].into_iter().flatten().any(|p| p.windows);
    // (Folded first: `/c/../d` is the drive D. `//c/x` is a share, not one.)
    let share = raw.trim().starts_with("//");
    let unix = Parts::absolute(raw).filter(|p| windows && !share && !p.windows);
    let drive = unix.and_then(|p| crate::claude::paths::from_git_bash(&p.display()));
    resolve_as_written(drive.as_deref().unwrap_or(raw), cwd, home)
}

/// [`resolve`], where Git Bash's paths mean nothing: PowerShell takes
/// `/c/Users/me` for a folder `c` of the drive it is on.
fn resolve_as_written(raw: &str, cwd: Option<&Parts>, home: Option<&Parts>) -> Option<Parts> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some(p) = Parts::absolute(raw) {
        return Some(p);
    }
    let home_rel = raw
        .strip_prefix("~/")
        .or_else(|| raw.strip_prefix(r"~\"))
        .or((raw == "~").then_some(""));
    if let (Some(rest), Some(home)) = (home_rel, home) {
        let mut out = home.clone();
        out.push_rel(rest);
        return Some(out);
    }
    if raw.starts_with('~') {
        return None; // ~user: not ours to guess
    }
    let mut out = cwd?.clone();
    out.push_rel(raw);
    Some(out)
}

/// A device rather than a file: `/dev/*`, Windows' `NUL` in any folder.
fn device(p: &Parts) -> bool {
    if p.windows {
        p.comps
            .last()
            .is_some_and(|c| c.eq_ignore_ascii_case("nul"))
    } else {
        p.starts_with(&["dev"])
    }
}

/// Folders that belong to no role: the OS temp folders.
fn exempt(p: &Parts) -> bool {
    if !p.windows {
        for prefix in [
            &["tmp"][..],
            &["private", "tmp"],
            &["var", "tmp"],
            &["var", "folders"],
            &["private", "var", "folders"],
        ] {
            if p.starts_with(prefix) {
                return true;
            }
        }
    }
    let temp = std::env::temp_dir();
    [
        temp.clone(),
        crate::claude::paths::canonical_or_given(&temp),
    ]
    .iter()
    .filter_map(|t| Parts::absolute(&t.to_string_lossy()))
    .filter(|t| !t.comps.is_empty())
    .any(|t| p.below(&t).is_some())
}

/// Where the files runs brought are (`<project>/.mother-claude/artifacts/`,
/// `machine_output`), for a path there in the project the role's folder is or
/// lies in: whether it is in one run's own folder. Git ignores those and they
/// are nobody's work: a role takes them from there, and tidies up.
fn in_a_runs(rule: &Rule, t: &Parts) -> Option<bool> {
    let there = |w: &[String]| t.same(&w[0], ".mother-claude") && t.same(&w[1], "artifacts");
    let at = t.comps.windows(2).position(there)?;
    let project = Parts {
        comps: t.comps[..at].to_vec(),
        ..t.clone()
    };
    Parts::absolute(&rule.base)?.below(&project)?;
    let run = t.comps.get(at + 2);
    Some(run.is_some_and(|r| crate::machines::work::is_run_id(r)))
}

/// Whether `t` is in the folder of a run whose files were brought here.
fn brought(rule: &Rule, t: &Parts) -> bool {
    in_a_runs(rule, t) == Some(true)
}

// ─────────────────────────────── globs ───────────────────────────────

/// One path component against one glob segment (`*`, `?`, `[a-z]`, `[!x]`).
fn segment_matches(pat: &[char], name: &[char]) -> bool {
    let (mut p, mut n) = (0usize, 0usize);
    let (mut star_p, mut star_n) = (None::<usize>, 0usize);
    while n < name.len() {
        if p < pat.len() {
            match pat[p] {
                '*' => {
                    star_p = Some(p);
                    star_n = n;
                    p += 1;
                    continue;
                }
                '?' => {
                    p += 1;
                    n += 1;
                    continue;
                }
                '[' => {
                    if let Some((matched, next)) = class_matches(pat, p, name[n]) {
                        if matched {
                            p = next;
                            n += 1;
                            continue;
                        }
                    } else if pat[p] == name[n] {
                        p += 1;
                        n += 1;
                        continue;
                    }
                }
                c if c == name[n] => {
                    p += 1;
                    n += 1;
                    continue;
                }
                _ => {}
            }
        }
        match star_p {
            Some(sp) => {
                p = sp + 1;
                star_n += 1;
                n = star_n;
            }
            None => return false,
        }
    }
    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

/// A `[…]` class at `pat[at]`: whether `c` is in it and where the pattern
/// goes on; `None` when the class is not closed (a literal `[`).
fn class_matches(pat: &[char], at: usize, c: char) -> Option<(bool, usize)> {
    let mut i = at + 1;
    let negate = i < pat.len() && (pat[i] == '!' || pat[i] == '^');
    if negate {
        i += 1;
    }
    let mut found = false;
    let mut first = true;
    while i < pat.len() && (pat[i] != ']' || first) {
        first = false;
        if i + 2 < pat.len() && pat[i + 1] == '-' && pat[i + 2] != ']' {
            if pat[i] <= c && c <= pat[i + 2] {
                found = true;
            }
            i += 3;
        } else {
            if pat[i] == c {
                found = true;
            }
            i += 1;
        }
    }
    if i >= pat.len() {
        return None;
    }
    Some((found != negate, i + 1))
}

fn fold(s: &str, case: bool) -> Vec<char> {
    if case {
        s.to_lowercase().chars().collect()
    } else {
        s.chars().collect()
    }
}

/// Glob segments against components, `**` matching any number of them. In a
/// loop, as a glob may come from a file of any repository: one of many `**`
/// neither runs out of stack nor out of time.
fn segments_match(pat: &[String], comps: &[String], fold_case: bool) -> bool {
    let (mut p, mut c) = (0, 0);
    // The last `**`, and the component after those it takes.
    let mut last: Option<(usize, usize)> = None;
    while c < comps.len() {
        match pat.get(p) {
            Some(seg) if seg == "**" => {
                last = Some((p, c));
                p += 1;
            }
            Some(seg) if segment_matches(&fold(seg, fold_case), &fold(&comps[c], fold_case)) => {
                p += 1;
                c += 1;
            }
            _ => {
                // It takes one more, and the rest starts over after it.
                let Some((star, to)) = last else {
                    return false;
                };
                last = Some((star, to + 1));
                (p, c) = (star + 1, to + 1);
            }
        }
    }
    pat[p..].iter().all(|seg| seg == "**")
}

/// Whether a path below the base (`rel`, its components) is one a glob
/// names: the glob names it or a folder it is in. A glob without a `/`
/// (other than a trailing one) matches a name at any depth.
pub fn glob_matches(glob: &str, rel: &[String], fold_case: bool) -> bool {
    let g = glob.trim().replace('\\', "/");
    let g = g.strip_prefix("./").unwrap_or(&g);
    let anchored_root = g.starts_with('/');
    let g = g.trim_start_matches('/').trim_end_matches('/');
    if g.is_empty() || rel.is_empty() {
        return false;
    }
    if !anchored_root && !g.contains('/') {
        let pat = fold(g, fold_case);
        return rel
            .iter()
            .any(|c| segment_matches(&pat, &fold(c, fold_case)));
    }
    let pat: Vec<String> = g
        .split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    // The glob names the path itself or one of the folders it is in.
    (1..=rel.len()).any(|n| segments_match(&pat, &rel[..n], fold_case))
}

// ─────────────────────────────── shell commands ───────────────────────────────

/// One word of a command line: its value, and whether it is literal (no
/// variable, command substitution or unquoted glob).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Word(String, bool),
    /// `;`, `&&`, `||`, `|`, `&`, a line break.
    Sep,
    /// `(` and `)`: a subshell (its `cd` stays inside).
    Open,
    Close,
    /// A redirection writing to the next word (`>`, `>>`, `&>`, `2>`, …).
    WriteTo,
    /// A redirection that writes to no file (`2>&1`, `>&2`, `<`, `<<<`).
    Other,
    /// `<<DELIM`: a here-document follows on the next lines.
    HereDoc,
}

/// Split a command line into words and operators, shell style. PowerShell
/// (`ps`) escapes with a backtick, and a `\` is a path separator there.
fn tokenize(cmd: &str, ps: bool) -> Vec<Tok> {
    let chars: Vec<char> = cmd.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut word = String::new();
    let mut literal = true;
    let mut in_word = false;
    let flush = |out: &mut Vec<Tok>, word: &mut String, literal: &mut bool, in_word: &mut bool| {
        if *in_word {
            out.push(Tok::Word(std::mem::take(word), *literal));
        }
        *literal = true;
        *in_word = false;
    };
    let mut heredocs: Vec<(String, bool)> = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                i += 1;
            }
            '\n' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                out.push(Tok::Sep);
                i += 1;
                // Here-documents: their bodies are not commands.
                for (delim, strip) in heredocs.drain(..) {
                    loop {
                        let start = i;
                        while i < chars.len() && chars[i] != '\n' {
                            i += 1;
                        }
                        let line: String = chars[start..i].iter().collect();
                        i = (i + 1).min(chars.len());
                        let line = if strip {
                            line.trim_start_matches('\t')
                        } else {
                            &line
                        };
                        if line == delim || i >= chars.len() {
                            break;
                        }
                    }
                }
            }
            '#' if !in_word => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            '\'' => {
                in_word = true;
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    word.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '"' => {
                in_word = true;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    let escape = if ps { '`' } else { '\\' };
                    if chars[i] == escape && i + 1 < chars.len() {
                        i += 1;
                    } else if chars[i] == '$' || (!ps && chars[i] == '`') {
                        literal = false;
                    }
                    word.push(chars[i]);
                    i += 1;
                }
                i += 1;
            }
            '`' if ps => {
                in_word = true;
                if i + 1 < chars.len() {
                    word.push(chars[i + 1]);
                }
                i += 2;
            }
            '\\' if !ps => {
                in_word = true;
                if i + 1 < chars.len() {
                    if chars[i + 1] != '\n' {
                        word.push(chars[i + 1]);
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            '$' | '`' => {
                in_word = true;
                literal = false;
                if c == '$' && chars.get(i + 1) == Some(&'(') {
                    // $( … ): skip to the matching parenthesis.
                    let mut depth = 0;
                    while i < chars.len() {
                        match chars[i] {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    i += 1;
                                    break;
                                }
                            }
                            _ => {}
                        }
                        word.push(chars[i]);
                        i += 1;
                    }
                } else if c == '`' {
                    word.push(c);
                    i += 1;
                    while i < chars.len() && chars[i] != '`' {
                        word.push(chars[i]);
                        i += 1;
                    }
                    i += 1;
                } else {
                    word.push(c);
                    i += 1;
                }
            }
            '*' | '?' | '[' => {
                in_word = true;
                literal = false;
                word.push(c);
                i += 1;
            }
            ';' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                out.push(Tok::Sep);
                i += 1;
            }
            '(' | ')' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                out.push(if c == '(' { Tok::Open } else { Tok::Close });
                i += 1;
            }
            '|' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                out.push(Tok::Sep);
                i += if chars.get(i + 1) == Some(&'|') { 2 } else { 1 };
            }
            '&' => {
                if chars.get(i + 1) == Some(&'&') {
                    flush(&mut out, &mut word, &mut literal, &mut in_word);
                    out.push(Tok::Sep);
                    i += 2;
                } else if chars.get(i + 1) == Some(&'>') {
                    // &> / &>>
                    flush(&mut out, &mut word, &mut literal, &mut in_word);
                    i += 2;
                    if chars.get(i) == Some(&'>') {
                        i += 1;
                    }
                    out.push(Tok::WriteTo);
                } else {
                    flush(&mut out, &mut word, &mut literal, &mut in_word);
                    out.push(Tok::Sep);
                    i += 1;
                }
            }
            '>' => {
                // A file-descriptor number right before it belongs to it.
                if in_word
                    && literal
                    && !word.is_empty()
                    && word.chars().all(|d| d.is_ascii_digit())
                {
                    word.clear();
                    in_word = false;
                } else {
                    flush(&mut out, &mut word, &mut literal, &mut in_word);
                }
                i += 1;
                if matches!(chars.get(i), Some('>') | Some('|')) {
                    i += 1;
                }
                if chars.get(i) == Some(&'&') {
                    // >&2, >&-: a descriptor, not a file.
                    i += 1;
                    while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '-') {
                        i += 1;
                    }
                    out.push(Tok::Other);
                } else {
                    out.push(Tok::WriteTo);
                }
            }
            '<' => {
                flush(&mut out, &mut word, &mut literal, &mut in_word);
                i += 1;
                if chars.get(i) == Some(&'<') {
                    i += 1;
                    if chars.get(i) == Some(&'<') {
                        i += 1;
                        out.push(Tok::Other);
                    } else {
                        let strip = chars.get(i) == Some(&'-');
                        if strip {
                            i += 1;
                        }
                        while i < chars.len() && chars[i] == ' ' {
                            i += 1;
                        }
                        let start = i;
                        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != ';' {
                            i += 1;
                        }
                        let delim: String = chars[start..i]
                            .iter()
                            .filter(|c| **c != '\'' && **c != '"')
                            .collect();
                        heredocs.push((delim, strip));
                        out.push(Tok::HereDoc);
                    }
                } else {
                    if chars.get(i) == Some(&'&') {
                        i += 1;
                    }
                    out.push(Tok::Other);
                }
            }
            _ => {
                in_word = true;
                word.push(c);
                i += 1;
            }
        }
    }
    flush(&mut out, &mut word, &mut literal, &mut in_word);
    out
}

/// A write target a command names: the word, and whether it is literal.
type Target = (String, bool);

/// Words of one simple command, after redirections were taken out.
fn command_targets(words: &[(String, bool)]) -> Vec<Target> {
    // Skip environment assignments and wrappers.
    let mut i = 0;
    while i < words.len() {
        let w = &words[i].0;
        let assignment = w.contains('=')
            && !w.starts_with('-')
            && w.split('=').next().is_some_and(|n| {
                !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
        let wrapper = matches!(
            w.as_str(),
            "sudo" | "env" | "command" | "nohup" | "time" | "nice" | "exec" | "builtin"
        );
        if assignment || wrapper {
            i += 1;
        } else {
            break;
        }
    }
    let Some((cmd, _)) = words.get(i) else {
        return Vec::new();
    };
    let name = cmd.rsplit(['/', '\\']).next().unwrap_or(cmd).to_lowercase();
    let args = &words[i + 1..];
    // Not options, and not empty (`sed -i '' …` on a Mac).
    let plain: Vec<&(String, bool)> = args
        .iter()
        .filter(|(w, _)| !w.starts_with('-') && !w.is_empty())
        .collect();
    let value_of = |flags: &[&str]| -> Vec<Target> {
        let mut out = Vec::new();
        for (k, (w, lit)) in args.iter().enumerate() {
            for f in flags {
                if w == f {
                    if let Some(next) = args.get(k + 1) {
                        out.push(next.clone());
                    }
                } else if let Some(v) = w.strip_prefix(&format!("{f}=")) {
                    out.push((v.to_string(), *lit));
                }
            }
        }
        out
    };
    match name.as_str() {
        // Where it goes, and what is gone from where it was.
        "mv" => {
            let mut all = value_of(&["-t", "--target-directory"]);
            if all.is_empty() && plain.len() < 2 {
                return Vec::new();
            }
            let suffix = value_of(&["-S", "--suffix"]);
            all.extend(plain.into_iter().filter(|w| !suffix.contains(w)).cloned());
            all
        }
        "cp" | "install" | "rsync" => {
            let explicit = value_of(&["-t", "--target-directory"]);
            if !explicit.is_empty() {
                return explicit;
            }
            if plain.len() >= 2 {
                let last = plain[plain.len() - 1].clone();
                // host:path is not a local file (a Windows drive is).
                if last.0.contains(':') && !crate::claude::paths::is_windows_absolute(&last.0) {
                    return Vec::new();
                }
                return vec![last];
            }
            Vec::new()
        }
        "rm" | "rmdir" | "unlink" | "touch" | "mkdir" | "shred" | "tee" => {
            plain.into_iter().cloned().collect()
        }
        "truncate" => {
            let sizes = value_of(&["-s", "--size"]);
            plain
                .into_iter()
                .filter(|w| !sizes.contains(w))
                .cloned()
                .collect()
        }
        "chmod" | "chown" | "chgrp" => plain.into_iter().skip(1).cloned().collect(),
        "ln" => {
            if plain.len() >= 2 {
                vec![plain[plain.len() - 1].clone()]
            } else {
                Vec::new()
            }
        }
        "sed" => {
            let in_place = args
                .iter()
                .any(|(w, _)| w.starts_with("-i") || w.starts_with("--in-place"));
            if !in_place {
                return Vec::new();
            }
            let scripts = value_of(&["-e", "--expression", "-f", "--file"]);
            let mut files: Vec<Target> = plain
                .into_iter()
                .filter(|w| !scripts.contains(w))
                .cloned()
                .collect();
            if scripts.is_empty() && !files.is_empty() {
                files.remove(0); // the script
            }
            files
        }
        "perl" => {
            // `-i`, `-pi`, `-i.bak`; not `-Mstrict` or `-Ilib` (they take a
            // value).
            let in_place = args.iter().any(|(w, _)| {
                let Some(flags) = w.strip_prefix('-').filter(|f| !f.starts_with('-')) else {
                    return false;
                };
                !flags.starts_with(['M', 'm', 'I', 'e', 'E', 'x', 'd', 'D', 'C'])
                    && flags.contains('i')
            });
            if !in_place {
                return Vec::new();
            }
            let code = value_of(&["-e", "-E"]);
            let mut files: Vec<Target> = plain
                .into_iter()
                .filter(|w| !code.contains(w))
                .cloned()
                .collect();
            if code.is_empty() && !files.is_empty() {
                files.remove(0);
            }
            files
        }
        "dd" => args
            .iter()
            .filter_map(|(w, lit)| w.strip_prefix("of=").map(|v| (v.to_string(), *lit)))
            .collect(),
        "curl" => value_of(&["-o", "--output"]),
        "wget" => value_of(&["-O", "--output-document"]),
        // PowerShell (the PowerShell tool, or Windows' own aliases).
        "set-content" | "add-content" | "out-file" | "new-item" | "ni" | "remove-item"
        | "clear-content" | "del" | "erase" | "rd" | "ri" => {
            let named = ps_value(args, &["-path", "-literalpath", "-filepath"]);
            if !named.is_empty() {
                return named;
            }
            ps_positional(args).into_iter().take(1).collect()
        }
        "move-item" | "move" | "mi" => {
            let mut rest = ps_positional(args).into_iter();
            let mut place = |names: &[&str]| match ps_value(args, names) {
                named if named.is_empty() => rest.next().into_iter().collect(),
                named => named,
            };
            let mut all = place(&["-path", "-literalpath"]);
            all.extend(place(&["-destination"]));
            all
        }
        "copy-item" | "copy" | "cpi" => {
            let named = ps_value(args, &["-destination"]);
            if !named.is_empty() {
                return named;
            }
            ps_positional(args).into_iter().skip(1).take(1).collect()
        }
        "rename-item" | "ren" | "rni" => {
            let named = ps_value(args, &["-path", "-literalpath"]);
            if !named.is_empty() {
                return named;
            }
            ps_positional(args).into_iter().take(1).collect()
        }
        _ => Vec::new(),
    }
}

/// The values of PowerShell parameters (case-insensitive names).
fn ps_value(args: &[(String, bool)], names: &[&str]) -> Vec<Target> {
    let mut out = Vec::new();
    for (k, (w, _)) in args.iter().enumerate() {
        let lower = w.to_lowercase();
        let name = lower.split(':').next().unwrap_or(&lower);
        if names.contains(&name) {
            if let Some((_, v)) = w.split_once(':') {
                out.push((v.to_string(), true));
            } else if let Some(next) = args.get(k + 1) {
                out.push(next.clone());
            }
        }
    }
    out
}

/// PowerShell's positional arguments: words that are not parameters or the
/// value of one.
fn ps_positional(args: &[(String, bool)]) -> Vec<Target> {
    let mut out = Vec::new();
    let mut skip = false;
    for (w, lit) in args {
        if skip {
            skip = false;
            continue;
        }
        if w.starts_with('-') {
            // A switch takes no value; a parameter with one is followed by it.
            let lower = w.to_lowercase();
            skip = !matches!(
                lower.as_str(),
                "-force" | "-recurse" | "-whatif" | "-confirm" | "-nonewline" | "-append"
            ) && !w.contains(':');
            continue;
        }
        out.push((w.clone(), *lit));
    }
    out
}

/// How a shell reads a path: [`resolve`], or PowerShell's own way.
type Reads = fn(&str, Option<&Parts>, Option<&Parts>) -> Option<Parts>;

/// One target resolved against the working directory it is relative to;
/// computed ones are not detectable and are left out.
fn push_target(
    target: &Target,
    cur: Option<&Parts>,
    home: Option<&Parts>,
    reads: Reads,
    out: &mut Vec<Parts>,
) {
    if target.1 {
        out.extend(reads(&target.0, cur, home));
    }
}

/// The end of one simple command: a `cd` moves the working directory (a
/// literal folder; anything else makes it unknown, so only absolute targets
/// stay detectable), any other command adds its targets.
fn finish_command(
    words: &mut Vec<(String, bool)>,
    cur: &mut Option<Parts>,
    home: Option<&Parts>,
    reads: Reads,
    out: &mut Vec<Parts>,
) {
    if words.is_empty() {
        return;
    }
    let first = words[0].0.to_lowercase();
    if first == "cd" || first == "set-location" || first == "sl" || first == "chdir" {
        *cur = match words.get(1) {
            Some((dir, true)) if dir != "-" => reads(dir, cur.as_ref(), home),
            Some(_) => None,
            None => home.cloned(),
        };
    } else if first == "pushd" || first == "popd" || first == "push-location" {
        *cur = None;
    } else {
        for t in command_targets(words) {
            push_target(&t, cur.as_ref(), home, reads, out);
        }
    }
    words.clear();
}

/// The files a command line writes, resolved against the working directory
/// each part of it runs in (`cd` moves it; a subshell's `cd` stays inside
/// the subshell). `ps`: a PowerShell command line.
pub fn write_targets(cmd: &str, cwd: Option<&Parts>, home: Option<&Parts>, ps: bool) -> Vec<Parts> {
    let mut out = Vec::new();
    let mut cur: Option<Parts> = cwd.cloned();
    let mut saved: Vec<Option<Parts>> = Vec::new();
    let mut words: Vec<(String, bool)> = Vec::new();
    let mut pending_write = false;
    let reads: Reads = if ps { resolve_as_written } else { resolve };
    for tok in tokenize(cmd, ps) {
        match tok {
            Tok::Word(w, lit) => {
                if pending_write {
                    push_target(&(w, lit), cur.as_ref(), home, reads, &mut out);
                    pending_write = false;
                } else {
                    words.push((w, lit));
                }
            }
            Tok::WriteTo => pending_write = true,
            // The next word is its operand, not an argument.
            Tok::Other | Tok::HereDoc => pending_write = false,
            Tok::Sep => {
                finish_command(&mut words, &mut cur, home, reads, &mut out);
                pending_write = false;
            }
            Tok::Open => {
                finish_command(&mut words, &mut cur, home, reads, &mut out);
                saved.push(cur.clone());
            }
            Tok::Close => {
                finish_command(&mut words, &mut cur, home, reads, &mut out);
                // Unbalanced: whatever it was, the cwd is not known now.
                cur = saved.pop().unwrap_or(None);
            }
        }
    }
    finish_command(&mut words, &mut cur, home, reads, &mut out);
    out
}

// ─────────────────────────────── the verdict ───────────────────────────────

/// How a refusal starts when it is the team's limit, not the role's.
const TEAM_OWNS: &str = "this team owns";

/// Why Claude Code's own memory is refused: nobody can give a role that one.
const MEMORY: &str = "Claude Code's own memory is not a role's to change";

/// Whether `t` is in the memory Claude Code keeps for a project
/// (`<config dir>/projects/<its folder>/memory/`), which its instructions have
/// every session write to.
fn claude_memory(t: &Parts) -> bool {
    let folder = |name: &str| match t.windows {
        true => name.get(1..3) == Some("--"),
        false => name.starts_with('-'),
    };
    let is = |w: &[String]| t.same(&w[0], "projects") && folder(&w[1]) && t.same(&w[2], "memory");
    t.comps.windows(3).any(is)
}

/// Why a path is outside a rule, or `None` when the rule allows it. Inside
/// the role's base its globs decide (wherever the base is, a temp folder
/// included), but for what a run brought there; outside it, the temp folders
/// and `/dev` are nobody's.
fn outside(rule: &Rule, target: &Parts) -> Option<String> {
    let read_only = || {
        format!(
            "the {} role is read-only in this team: it changes no files",
            rule.role_title
        )
    };
    if device(target) || brought(rule, target) {
        return None;
    }
    let base = Parts::absolute(&rule.base);
    // Whose limit it is, and what that leaves.
    let role = (
        format!("the {} role may change", rule.role_title),
        &rule.globs,
    );
    let team = (TEAM_OWNS.to_string(), &rule.owns);
    let Some(rel) = base.as_ref().and_then(|b| target.below(b)) else {
        if exempt(target) {
            return None;
        }
        if rule.read_only {
            return Some(read_only());
        }
        let (who, globs) = [role, team].into_iter().find(|(_, g)| !g.is_empty())?;
        return Some(format!(
            "{who} only {} inside {}, and {} is not in that folder",
            globs.join(", "),
            base.map(|b| b.display())
                .unwrap_or_else(|| rule.base.clone()),
            target.display()
        ));
    };
    if rule.read_only {
        return Some(read_only());
    }
    let (who, globs) = [role, team].into_iter().find(|(_, globs)| {
        let names = |g: &String| glob_matches(g, &rel, target.windows);
        !globs.is_empty() && !globs.iter().any(names)
    })?;
    let shown = if rel.is_empty() {
        ".".to_string()
    } else {
        rel.join("/")
    };
    // (One that unpacks beside a run's folder may do so in it.)
    let near = match in_a_runs(rule, target) {
        Some(false) => {
            "; what a run brought lies in .mother-claude/artifacts/<run>/, and in there you may \
             write"
        }
        _ => "",
    };
    Some(format!(
        "{who} only {} (relative to {}), and {shown} is outside them{near}",
        globs.join(", "),
        base.map(|b| b.display()).unwrap_or_default()
    ))
}

/// This machine's form of a path with its symlinks resolved, whether it is
/// there or not ([`crate::claude::paths::leads_to`]).
fn resolved_here(p: &Parts) -> Option<Parts> {
    if p.windows != cfg!(windows) {
        return None;
    }
    let real = crate::claude::paths::leads_to(Path::new(&p.display()))?;
    Parts::absolute(&real.to_string_lossy())
}

/// A denial: why, and the path it was about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Denial {
    pub reason: String,
    pub target: String,
}

/// Whether `rule` lets a tool call through. `cwd` and `home` resolve
/// relative paths.
pub fn check(
    rule: &Rule,
    tool: &str,
    input: &Value,
    cwd: Option<&str>,
    home: Option<&str>,
) -> Option<Denial> {
    let mut no = refused(rule, tool, input, cwd, home).into_iter();
    no.next().map(|(_, denial)| denial)
}

/// What of a tool call `rule` refuses: each place it would change, and why
/// not.
fn refused(
    rule: &Rule,
    tool: &str,
    input: &Value,
    cwd: Option<&str>,
    home: Option<&str>,
) -> Vec<(Parts, Denial)> {
    if !rule.limits() {
        return Vec::new();
    }
    let cwd = cwd.and_then(Parts::absolute);
    let home = home.and_then(Parts::absolute);
    let targets: Vec<Parts> = if WRITE_TOOLS.contains(&tool) {
        ["file_path", "notebook_path", "path"]
            .iter()
            .filter_map(|k| input.get(*k).and_then(Value::as_str))
            .filter_map(|p| resolve(p, cwd.as_ref(), home.as_ref()))
            .take(1)
            .collect()
    } else if SHELL_TOOLS.contains(&tool) {
        match input.get("command").and_then(Value::as_str) {
            Some(cmd) => write_targets(cmd, cwd.as_ref(), home.as_ref(), tool == "PowerShell"),
            None => Vec::new(),
        }
    } else {
        return Vec::new();
    };
    let no = |t: Parts| Some((t.clone(), why_not(rule, &t)?));
    targets.into_iter().filter_map(no).collect()
}

/// `t` as a path in the role's folder, when it names that folder by another
/// name: a team may know its folder by a link to it, and Claude Code names it by
/// where that leads. `None`: it does not.
fn by_its_base(rule: &Rule, t: &Parts) -> Option<Parts> {
    let base = Parts::absolute(&rule.base)?;
    if t.below(&base).is_some() {
        return None;
    }
    let real = resolved_here(&base)?;
    let leads_there = |n: &usize| {
        let folder = Parts {
            comps: t.comps[..*n].to_vec(),
            ..t.clone()
        };
        resolved_here(&folder).is_some_and(|f| f == real)
    };
    let at = (1..=t.comps.len()).find(leads_there)?;
    let mut named = base;
    named.comps.extend_from_slice(&t.comps[at..]);
    Some(named)
}

/// Why `rule` refuses a change of `t`.
fn why_not(rule: &Rule, t: &Parts) -> Option<Denial> {
    let denial = |reason: String| Denial {
        reason,
        target: t.display(),
    };
    // As it is named, in the role's folder whatever that is called.
    let named = by_its_base(rule, t);
    if let Some(why) = outside(rule, named.as_ref().unwrap_or(t)) {
        let memory = claude_memory(t).then(|| MEMORY.to_string());
        return Some(denial(memory.unwrap_or(why)));
    }
    // The symlink-resolved form must pass too (this machine's paths).
    let real = resolved_here(t)?;
    let base = Parts::absolute(&rule.base).and_then(|b| resolved_here(&b))?;
    let real_rule = Rule {
        base: base.display(),
        ..rule.clone()
    };
    let why = outside(&real_rule, &real)?;
    Some(denial(format!("{why} (through a symbolic link)")))
}

/// What of `no` stands. In a copy of its own a role may change, and delete,
/// what git ignores there though none of its paths names it: what its own runs
/// left (`build/`), which reaches no commit and no other role. Git is asked
/// only about a call that would be refused.
async fn but_leftovers(state: &AppState, rule: &Rule, no: Vec<(Parts, Denial)>) -> Option<Denial> {
    let env = DangerEnv::current(Some(&rule.base));
    let named = |(t, _): &(Parts, Denial)| leftover_name(rule, t, &env);
    let names: Vec<Option<String>> = no.iter().map(named).collect();
    let asked: Vec<String> = names.iter().flatten().cloned().collect();
    let ignored = match asked.is_empty() {
        true => HashSet::new(),
        false => {
            let (git, base) = (state.machines.moves.git(), PathBuf::from(&rule.base));
            tokio::task::spawn_blocking(move || ignored_in(&git, &base, asked))
                .await
                .unwrap_or_default()
        }
    };
    let stands = |name: &Option<String>| name.as_ref().is_none_or(|n| !ignored.contains(n));
    let mut each = no.into_iter().zip(names);
    each.find(|(_, name)| stands(name))
        .map(|((_, denial), _)| denial)
}

/// `t` as git names it in the role's own copy, when it may be what a run left
/// there: in that copy, also by where its links lead; nothing that sets up
/// Claude Code, git or a shell, and no name that usually holds a secret.
fn leftover_name(rule: &Rule, t: &Parts, env: &DangerEnv) -> Option<String> {
    if !rule.own_copy || rule.read_only {
        return None;
    }
    let base = Parts::absolute(&rule.base)?;
    let name = t.below(&base).filter(|below| !below.is_empty())?;
    resolved_here(t)?.below(&resolved_here(&base)?)?;
    let kept =
        sensitive_path(&t.display(), env).is_some() || name.iter().any(|part| secret_file(part));
    (!kept).then(|| name.join("/"))
}

/// Which of `names` git ignores in the checkout `base` (blocking): none when it
/// cannot tell. One that is not there yet counts as the folder it may become
/// (`build/` names no file).
fn ignored_in(git: &GitRunner, base: &Path, names: Vec<String>) -> HashSet<String> {
    let there = |name: &str| base.join(name).symlink_metadata().is_ok();
    let folders = names.iter().filter(|n| !there(n)).map(|n| format!("{n}/"));
    let asked: Vec<String> = names.iter().cloned().chain(folders).collect();
    let ignored = ignored_by_git(git, base, &asked).unwrap_or_else(|e| {
        tracing::debug!("what git ignores in a role's copy could not be read: {e}");
        Vec::new()
    });
    let ignored: HashSet<String> = ignored.into_iter().collect();
    let its = |n: &String| ignored.contains(n) || ignored.contains(&format!("{n}/"));
    names.into_iter().filter(its).collect()
}

/// What the model reads when a call is denied.
pub fn message(rule: &Rule, tool: &str, d: &Denial) -> String {
    // A role whose lead team_send reaches writes to it; any role can say so
    // on its task.
    let ask = match (&rule.lead_name, &rule.leading) {
        _ if d.reason == MEMORY => " Put what is worth keeping in your result, in a message or in \
                                    the project's own files."
            .to_string(),
        (Some(_), _) => {
            " If the change is needed, ask the lead (team_send, to: \"lead\") or say so with \
             task_update."
                .to_string()
        }
        (None, Some(team)) if d.reason.starts_with(TEAM_OWNS) => format!(
            " If the change is needed, ask the lead of the {team} team for it (team_send, to: \
             \"{team}/lead\")."
        ),
        _ => " If the change is needed, say so with task_update.".to_string(),
    };
    format!(
        "Mother Claude's team guard stopped this {tool}: {}.{ask}",
        d.reason
    )
}

// ─────────────────────────────── where it runs ───────────────────────────────

/// The `hooks` an owned role session registers in `initialize`.
pub fn initialize_hooks() -> Value {
    let asked = |matcher| json!({ "matcher": matcher, "hookCallbackIds": [HOOK_CALLBACK_ID] });
    json!({ "PreToolUse": [asked(GUARDED_MATCHER), asked(OTHER_APPS_MATCHER)] })
}

/// The `PreToolUse` answer that denies a call with a reason.
pub fn deny_output(reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }
    })
}

/// The `PreToolUse` answer that lets a call run without asking.
fn allow_output(reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "allow",
            "permissionDecisionReason": reason,
        }
    })
}

/// The `PreToolUse` answer that has a person asked, in any mode: Claude Code
/// sends its `can_use_tool` then (verified on CLI 2.1.358, also in `dontAsk`,
/// `auto` and `bypassPermissions`).
fn ask_output(reason: &str) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "ask",
            "permissionDecisionReason": reason,
        }
    })
}

fn home_dir() -> Option<String> {
    crate::claude::user_home_dir().map(|h| h.to_string_lossy().into_owned())
}

/// The rule session `session` is held to: as a role of a team here, or as
/// one this computer runs for another computer's team (`true`; its globs
/// relative to its folder here).
fn rule_of(state: &AppState, session: &str) -> Option<(Rule, bool)> {
    match crate::machines::work::roles::guard_rule(state, session) {
        Some(rule) => Some((rule, true)),
        None => Some((state.teams.guard_rule(session)?, false)),
    }
}

/// Count a denial, audit it and tell the desktop.
fn note(state: &AppState, session: &str, held: &(Rule, bool), tool: &str, denial: &Denial) {
    let (rule, hosted) = held;
    if *hosted {
        crate::machines::work::roles::note_denial(state, session);
    } else {
        state.teams.note_denial(&rule.team, &rule.role);
    }
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "team.guard.deny".into(),
            principal: Some("session".into()),
            detail: Some(json!({
                "session": session,
                "team": rule.team,
                "role": rule.role,
                "tool": tool,
                "target": denial.target,
            })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
    let shown = Path::new(&denial.target)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| denial.target.clone());
    crate::server::ws::publish_notice(
        state,
        crate::claude::model::NoticeLevel::Warning,
        format!(
            "Team guard: the {} role tried to change {shown} outside its paths; denied.",
            rule.role_title
        ),
        Some(session),
    );
    tracing::info!(session = %session, role = %rule.role, tool = %tool, "team guard denied a call");
}

/// Decide a call of session `session`; a denial is audited and told to the
/// desktop. The model's message, or `None` to let it through.
pub async fn decide(
    state: &AppState,
    session: &str,
    tool: &str,
    input: &Value,
    cwd: Option<&str>,
) -> Option<String> {
    let held = rule_of(state, session)?;
    let no = refused(&held.0, tool, input, cwd, home_dir().as_deref());
    if no.is_empty() {
        return None;
    }
    let denial = but_leftovers(state, &held.0, no).await?;
    note(state, session, &held, tool, &denial);
    Some(message(&held.0, tool, &denial))
}

/// What a role ChatGPT runs asks for: by itself it changes nothing.
#[derive(Debug, Clone, Copy)]
pub enum Asks<'a> {
    /// To change files, all at once; `dangerous`: one of them is.
    Changes {
        files: &'a [String],
        dangerous: bool,
    },
    /// To run a command outside its sandbox, which may change files in
    /// `more` besides.
    Command {
        command: &'a str,
        more: &'a [String],
    },
    /// To change what it likes in these places for a while.
    Access { write: &'a [String] },
}

/// What the guard says to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// A person decides, as in any conversation.
    Ask,
    /// It is the role's work: nobody is asked.
    Allow,
    /// Why not, as the model reads it.
    Deny(String),
}

/// Answer what conversation `session` asks for, which works in `folder`,
/// when it is a role of a team (docs/TEAMS.md "Who runs a role"): any other
/// asks a person.
///
/// * Files outside its paths are refused, and with one of them the whole
///   change: ChatGPT makes it whole or not at all.
/// * Files in its own folder are its work, which nobody is asked about, as
///   for a Claude role that accepts its edits.
/// * What goes further is a person's: a file outside that folder, one that
///   is dangerous to change, every command — and all of it while they
///   paused what is allowed without asking.
/// * A role whose paths are limited gets no place to change files in by
///   itself: nobody would check them.
pub fn chatgpt_asks(
    state: &AppState,
    session: &str,
    asks: Asks<'_>,
    folder: Option<&str>,
) -> Answer {
    if !super::runner::is_role(state, session) {
        return Answer::Ask;
    }
    let held = rule_of(state, session);
    let home = home_dir();
    let stops = |tool: &str, input: Value| {
        let (rule, _) = held.as_ref()?;
        check(rule, tool, &input, folder, home.as_deref())
    };
    // A place is the role's when whatever is in it is.
    let not_its = |place: &String| {
        let inside = Path::new(place).join("any").join("file");
        stops("Edit", json!({ "file_path": inside.to_string_lossy() })).map(|d| Denial {
            reason: match held.as_ref().is_some_and(|(rule, _)| rule.read_only) {
                true => d.reason,
                false => format!("it could change files in {place}, which are not all the role's"),
            },
            target: place.clone(),
        })
    };
    let (what, denial) = match asks {
        Asks::Changes { files, .. } => {
            let no = |file: &String| stops("Edit", json!({ "file_path": file }));
            ("change", files.iter().find_map(no))
        }
        Asks::Command { command, more } => {
            let shell = if cfg!(windows) { "PowerShell" } else { "Bash" };
            let no = stops(shell, json!({ "command": command }));
            ("command", no.or_else(|| more.iter().find_map(not_its)))
        }
        Asks::Access { write } => {
            let one_by_one = |place: &String| Denial {
                reason: "a role's changes are checked file by file, so it gets no folder to \
                         change by itself: make the change itself, or ask to run the one command \
                         that needs it"
                    .into(),
                target: place.clone(),
            };
            let limited = held.is_some();
            let no = write.first().filter(|_| limited).map(one_by_one);
            ("access", no)
        }
    };
    if let (Some(held), Some(denial)) = (&held, &denial) {
        note(state, session, held, what, denial);
        let mut text = message(&held.0, what, denial);
        if matches!(asks, Asks::Changes { files, .. } if files.len() > 1) {
            text.push_str(" None of the files was changed: ask for the others without it.");
        }
        return Answer::Deny(text);
    }
    match asks {
        Asks::Changes { files, dangerous } => {
            let own = |file: &String| folder.is_some_and(|f| is_inside(f, file));
            let its_work = !files.is_empty() && files.iter().all(own) && !dangerous;
            match its_work && !state.rules.paused() {
                true => Answer::Allow,
                false => Answer::Ask,
            }
        }
        _ => Answer::Ask,
    }
}

/// Where session `session` saves something nobody named a place for, in its
/// folder `cwd`: the `usual` place, else the first of its role's own that it
/// may write in.
pub fn place_for(state: &AppState, session: &str, cwd: &str, usual: &str) -> String {
    let Some((rule, _)) = rule_of(state, session) else {
        return usual.to_string();
    };
    let its = |folder: &&str| {
        let file = Path::new(cwd).join(folder).join("x");
        let input = json!({ "file_path": file.to_string_lossy() });
        check(&rule, "Write", &input, Some(cwd), None).is_none()
    };
    let own = rule
        .globs
        .iter()
        .chain(&rule.owns)
        .filter_map(|g| folder_named(g));
    let mut places = std::iter::once(usual).chain(own);
    places.find(its).unwrap_or(usual).to_string()
}

/// The folder a glob is about, up to its first wildcard: `copy/**` and
/// `copy/` say `copy`; one that names a file, or any at all, says none.
fn folder_named(glob: &str) -> Option<&str> {
    let glob = glob.trim().trim_start_matches("./").trim_start_matches('/');
    let end = match glob.find(['*', '?', '[']) {
        Some(at) => glob[..at].rfind('/')?,
        None => glob.strip_suffix('/')?.len(),
    };
    Some(&glob[..end]).filter(|f| !f.is_empty())
}

/// Whether `path` (a relative one starts in `folder`) is in `folder`, by
/// where their links lead: not when nobody can tell.
fn is_inside(folder: &str, path: &str) -> bool {
    let Some(base) = Parts::absolute(folder) else {
        return false;
    };
    let Some(file) = resolve(path, Some(&base), None) else {
        return false;
    };
    match (resolved_here(&base), resolved_here(&file)) {
        (Some(base), Some(file)) => file.below(&base).is_some(),
        _ => false,
    }
}

/// An owned session's `hook_callback` (registered by [`initialize_hooks`]):
/// the hook output.
pub async fn owned_hook_callback(state: &AppState, session: &str, req: &Value) -> Value {
    if req.get("callback_id").and_then(Value::as_str) != Some(HOOK_CALLBACK_ID) {
        return json!({});
    }
    let input = req.get("input").cloned().unwrap_or(Value::Null);
    if input.get("hook_event_name").and_then(Value::as_str) != Some("PreToolUse") {
        return json!({});
    }
    let tool = input
        .get("tool_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let tool_input = input.get("tool_input").cloned().unwrap_or(Value::Null);
    if tool.starts_with("mcp__") {
        use super::outside::{says, Verdict};
        let text = |k: &str| input.get(k).and_then(Value::as_str);
        let mode = text("permission_mode").unwrap_or_default();
        return match says(state, session, tool, &tool_input, text("cwd"), mode) {
            Some(Verdict::Allowed(who)) => allow_output(&format!("One of {who} without asking.")),
            Some(Verdict::Asks(why)) => ask_output(&why),
            None => json!({}),
        };
    }
    let cwd = input
        .get("cwd")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| state.control.cwd_of(session));
    match decide(state, session, tool, &tool_input, cwd.as_deref()).await {
        Some(text) => deny_output(&text),
        None => json!({}),
    }
}

/// An owned role session's `hook_callback` for a git command its task's
/// packet opened with ([`super::work::starts_with`]): the answer that lets
/// it run without a card, and the call it is for. Only that command to the
/// letter, in the foreground and with nothing else asked for, only in the
/// folder the callback itself names, and not while the user paused the
/// permissions, as everything asks then. `None`: decided as any other call
/// is.
pub async fn owned_start_command(
    state: &AppState,
    session: &str,
    req: &Value,
) -> Option<(Value, Option<String>)> {
    if req.get("callback_id").and_then(Value::as_str) != Some(HOOK_CALLBACK_ID) {
        return None;
    }
    let input = req.get("input")?;
    let text = |k: &str| input.get(k).and_then(Value::as_str);
    if text("hook_event_name") != Some("PreToolUse") || !SHELL_TOOLS.contains(&text("tool_name")?) {
        return None;
    }
    let call = input.get("tool_input").and_then(Value::as_object)?;
    let known = |k: &String| matches!(k.as_str(), "command" | "description" | "timeout");
    let command = call.get("command").and_then(Value::as_str)?;
    if !call.keys().all(known) || state.rules.paused() {
        return None;
    }
    let cwd = text("cwd").filter(|c| !c.is_empty())?;
    let task = super::work::starts_with(state, session, command, Path::new(cwd)).await?;
    state
        .devices
        .audit
        .record(crate::server::devices::audit::AuditEntry {
            action: "team.start.run".into(),
            principal: Some("session".into()),
            detail: Some(json!({ "session": session, "task": task, "command": command })),
            ..crate::server::devices::audit::AuditEntry::now()
        });
    let id = input
        .get("tool_use_id")
        .or_else(|| req.get("tool_use_id"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let why = format!("Mother Claude gave task {task} this command.");
    Some((allow_output(&why), id))
}

/// An owned session's `can_use_tool` request: the denial message, if the
/// guard denies it (the second line behind the hook callback).
pub async fn owned_can_use_tool(state: &AppState, session: &str, req: &Value) -> Option<String> {
    let tool = req.get("tool_name").and_then(Value::as_str)?;
    let input = req.get("input").cloned().unwrap_or(Value::Null);
    let cwd = state.control.cwd_of(session);
    decide(state, session, tool, &input, cwd.as_deref()).await
}

/// A foreign role session's `PreToolUse` hook: the deny answer, if any. Its
/// cwd comes from the live roster, never from the hook body.
pub async fn foreign_pre_tool_use(state: &AppState, p: &HookPayload) -> Option<Value> {
    let tool = p.tool_name.as_deref()?;
    if !WRITE_TOOLS.contains(&tool) && !SHELL_TOOLS.contains(&tool) {
        return None;
    }
    // Cheap first: only a session bound to a role is checked.
    state.teams.guard_rule(&p.session_id)?;
    let input = p.tool_input.clone().unwrap_or(Value::Null);
    let cwd = state
        .live
        .get(&p.session_id)
        .and_then(|l| l.cwd)
        .filter(|c| !c.is_empty());
    let denied = decide(state, &p.session_id, tool, &input, cwd.as_deref()).await;
    denied.map(|text| deny_output(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(base: &str, globs: &[&str]) -> Rule {
        Rule {
            team: "tm".into(),
            role: "frontend".into(),
            role_title: "Frontend".into(),
            base: base.into(),
            own_copy: false,
            globs: globs.iter().map(|g| g.to_string()).collect(),
            owns: Vec::new(),
            read_only: false,
            lead_name: Some("app/lead".into()),
            leading: None,
        }
    }

    fn comps(s: &str) -> Vec<String> {
        s.split('/').map(str::to_string).collect()
    }

    #[test]
    fn globs_read_like_claude_codes_path_rules() {
        let yes = [
            ("src/app/**", "src/app/login.ts"),
            ("src/app/**", "src/app/deep/x/y.ts"),
            ("src/app", "src/app/login.ts"),
            ("src/app/", "src/app/a.ts"),
            ("./src/app/**", "src/app/a.ts"),
            ("/src/**", "src/a.ts"),
            ("*.md", "README.md"),
            ("*.md", "docs/guide/intro.md"),
            ("docs/**", "docs/a/b.md"),
            ("**/*.test.ts", "src/x/y.test.ts"),
            ("src/*.rs", "src/main.rs"),
            ("src/[a-c]*.rs", "src/build.rs"),
            ("lib?.c", "lib1.c"),
            ("**", "anything/at/all"),
        ];
        for (g, p) in yes {
            assert!(glob_matches(g, &comps(p), false), "{g} should match {p}");
        }
        let no = [
            ("src/app/**", "src/server/x.rs"),
            ("src/app/**", "src/application/x.ts"),
            ("src/*.rs", "src/nested/main.rs"),
            ("docs/**", "src/docs.rs"),
            ("*.md", "README.markdown"),
            ("src/[!a-c]*.rs", "src/build.rs"),
            ("", "x"),
        ];
        for (g, p) in no {
            assert!(
                !glob_matches(g, &comps(p), false),
                "{g} should not match {p}"
            );
        }
        // Windows paths compare without regard to case.
        // One no repository should hold, and any may.
        let deep = comps(&"a/".repeat(200));
        let many = format!("{}x.ts", "**/".repeat(20_000));
        assert!(glob_matches(&many, &comps("a/b/x.ts"), false));
        assert!(!glob_matches(&many, &deep, false));
        let slow = format!("{}b", "**/a/".repeat(60));
        assert!(!glob_matches(&slow, &deep, false));
        assert!(glob_matches("src/App/**", &comps("SRC/app/x.ts"), true));
        assert!(!glob_matches("src/App/**", &comps("SRC/app/x.ts"), false));
        assert!(glob_matches(r"src\app\**", &comps("src/app/x.ts"), false));
    }

    #[test]
    fn both_path_forms_are_read_by_their_own_rules() {
        let mac = Parts::absolute("/Users/me/app/./src/../src/a.ts").unwrap();
        assert_eq!(mac.display(), "/Users/me/app/src/a.ts");
        let win = Parts::absolute(r"C:\Users\Me\App\src/a.ts").unwrap();
        assert_eq!(win.display(), r"C:\Users\Me\App\src\a.ts");
        let base = Parts::absolute("c:/users/me/app").unwrap();
        assert_eq!(win.below(&base).unwrap(), comps("src/a.ts"));
        let unc = Parts::absolute(r"\\nas\share\proj\x.md").unwrap();
        let unc_base = Parts::absolute(r"\\NAS\Share\proj").unwrap();
        assert_eq!(unc.below(&unc_base).unwrap(), comps("x.md"));
        let verbatim = Parts::absolute(r"\\?\C:\Users\me\app\x").unwrap();
        assert_eq!(verbatim.below(&base).unwrap(), comps("x"));
        // A Mac path is case-sensitive, and the forms never mix.
        assert!(Parts::absolute("/users/me/app/x")
            .unwrap()
            .below(&Parts::absolute("/Users/me/app").unwrap())
            .is_none());
        assert!(win.below(&mac).is_none());
        assert!(Parts::absolute("src/a.ts").is_none());
        assert!(Parts::absolute(r"D:dev").is_none());
        // Relative and ~ paths resolve against the cwd and home of the form.
        let cwd = Parts::absolute(r"C:\work\app").unwrap();
        let home = Parts::absolute(r"C:\Users\me").unwrap();
        assert_eq!(
            resolve(r"..\other\x.ts", Some(&cwd), Some(&home))
                .unwrap()
                .display(),
            r"C:\work\other\x.ts"
        );
        assert_eq!(
            resolve(r"~\notes.md", Some(&cwd), Some(&home))
                .unwrap()
                .display(),
            r"C:\Users\me\notes.md"
        );
        assert!(resolve("~bob/x", Some(&cwd), Some(&home)).is_none());
        // As Git Bash writes a drive: only where the paths are Windows'.
        let win = |p: &str| resolve(p, Some(&cwd), None).unwrap().display();
        assert_eq!(win("/c/Users/me/x.ts"), r"C:\Users\me\x.ts");
        assert_eq!(win("/D/dev"), r"D:\dev");
        assert_eq!(win("/d"), r"D:\");
        assert_eq!(win("/c/../d/dev"), r"D:\dev");
        assert_eq!(win("/c/../games/x"), "/games/x", "on no drive");
        assert_eq!(win("//c/games/x"), "/c/games/x", "a share: on no drive");
        assert_eq!(win("/tmp/x"), "/tmp/x");
        assert_eq!(win("/usr/bin/x"), "/usr/bin/x");
        let mac = Parts::absolute("/w/app").unwrap();
        assert_eq!(resolve("/c/x", Some(&mac), None).unwrap().display(), "/c/x");
        assert!(resolve("x", None, None).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_where_its_links_lead_also_one_not_there_yet() {
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        let (app, out) = (dir.path().join("app"), dir.path().join("out"));
        for folder in [app.join("copy"), out.clone()] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let link = |to: &str, at: &str| std::os::unix::fs::symlink(to, app.join(at)).unwrap();
        link("../out", "away");
        // To a file nobody made yet: a write through it makes that one.
        link("../../out/new.md", "copy/new.md");
        link("post.md", "copy/alias.md");
        link("loop-b", "loop-a");
        link("loop-a", "loop-b");
        let own = |file: &str| {
            let at = app.join(file);
            is_inside(app.to_str().unwrap(), at.to_str().unwrap())
        };
        for file in ["a.md", "copy/deep/er/a.md", "copy/alias.md"] {
            assert!(own(file), "{file}");
        }
        for file in ["away/a.md", "copy/new.md", "../out/a.md", "../app2/a.md"] {
            assert!(!own(file), "{file}");
        }
        assert!(is_inside(app.to_str().unwrap(), "copy/a.md"), "in it");
        assert!(!is_inside(app.to_str().unwrap(), "../out/a.md"));
        // By another name of the same folder.
        let alias = dir.path().join("alias");
        std::os::unix::fs::symlink(&app, &alias).unwrap();
        assert!(is_inside(
            alias.to_str().unwrap(),
            app.join("copy/a.md").to_str().unwrap()
        ));
        // The guard sees it the same way.
        let r = rule(app.to_str().unwrap(), &["copy/**"]);
        let edit = |file: &str| {
            let input = json!({ "file_path": app.join(file).to_string_lossy() });
            check(&r, "Edit", &input, None, None)
        };
        assert!(edit("copy/a.md").is_none());
        let no = edit("copy/new.md").expect("it leads out");
        assert!(
            no.reason.contains("through a symbolic link"),
            "{}",
            no.reason
        );
    }

    #[test]
    fn a_glob_names_the_folder_it_is_about() {
        for (glob, folder) in [
            ("copy/**", Some("copy")),
            ("./campaign/pictures/", Some("campaign/pictures")),
            ("/src/app/**/*.png", Some("src/app")),
            ("src/lib?/x", Some("src")),
            ("*.md", None),
            ("**", None),
            ("docs/plan.md", None),
        ] {
            assert_eq!(folder_named(glob), folder, "{glob}");
        }
    }

    #[test]
    fn edits_outside_a_roles_paths_are_denied_on_both_forms() {
        for (base, inside, outside_path, other_folder) in [
            (
                "/Users/me/app",
                "/Users/me/app/src/app/login.ts",
                "/Users/me/app/src-tauri/src/main.rs",
                "/Users/me/elsewhere/x.ts",
            ),
            (
                r"C:\Users\Me\App",
                r"c:\users\me\app\SRC\app\login.ts",
                r"C:\Users\Me\App\src-tauri\src\main.rs",
                r"D:\elsewhere\x.ts",
            ),
        ] {
            let r = rule(base, &["src/app/**", "*.md"]);
            let edit = |p: &str| json!({ "file_path": p, "old_string": "a", "new_string": "b" });
            assert_eq!(
                check(&r, "Edit", &edit(inside), None, None),
                None,
                "{inside}"
            );
            let d = check(&r, "Write", &edit(outside_path), None, None).unwrap();
            assert!(d.reason.contains("outside them"), "{}", d.reason);
            assert!(d.reason.contains("src-tauri/src/main.rs"), "{}", d.reason);
            let d = check(&r, "MultiEdit", &edit(other_folder), None, None).unwrap();
            assert!(d.reason.contains("not in that folder"), "{}", d.reason);
            // Markdown at any depth is the role's.
            let md = format!("{base}/docs/notes.md");
            assert_eq!(check(&r, "Edit", &edit(&md), None, None), None, "{md}");
            // A notebook too.
            let nb = json!({ "notebook_path": outside_path });
            assert!(check(&r, "NotebookEdit", &nb, None, None).is_some());
            // Reads are never the guard's business.
            assert_eq!(check(&r, "Read", &edit(outside_path), None, None), None);
        }
        // A worktree role's base is its worktree.
        let wt = rule("/Users/me/app/.claude/worktrees/frontend", &["src/app/**"]);
        let main_checkout = json!({ "file_path": "/Users/me/app/src/app/login.ts" });
        assert!(check(&wt, "Edit", &main_checkout, None, None).is_some());
        let own =
            json!({ "file_path": "/Users/me/app/.claude/worktrees/frontend/src/app/login.ts" });
        assert_eq!(check(&wt, "Edit", &own, None, None), None);
        // No globs: no limit; read-only: nothing at all.
        let free = rule("/Users/me/app", &[]);
        assert_eq!(check(&free, "Write", &main_checkout, None, None), None);
        let ro = Rule {
            read_only: true,
            ..free
        };
        let d = check(&ro, "Write", &main_checkout, None, None).unwrap();
        assert!(d.reason.contains("read-only"));
        // Temp folders and /dev belong to nobody.
        let tmp = json!({ "file_path": "/tmp/scratch.txt" });
        assert_eq!(check(&ro, "Write", &tmp, None, None), None);
    }

    #[test]
    fn a_role_that_writes_to_claude_codes_memory_hears_where_its_notes_go() {
        for (base, note, another) in [
            (
                "/Users/me/app",
                "/Users/me/.claude/projects/-Users-me-app/memory/build.md",
                "/Users/me/projects/game/memory/build.md",
            ),
            (
                r"C:\Users\Me\App",
                r"c:\Users\Me\.claude\projects\C--Users-Me-App\memory\MEMORY.md",
                r"C:\Users\Me\projects\game\memory\build.md",
            ),
        ] {
            let worker = rule(base, &["src/**"]);
            let lead = Rule {
                lead_name: None,
                ..worker.clone()
            };
            let reader = Rule {
                read_only: true,
                ..worker.clone()
            };
            let say = |r: &Rule, p: &str| {
                let write = json!({ "file_path": p, "content": "x" });
                message(r, "Write", &check(r, "Write", &write, None, None).unwrap())
            };
            for r in [&worker, &lead, &reader] {
                assert_eq!(
                    say(r, note),
                    "Mother Claude's team guard stopped this Write: Claude Code's own memory is \
                     not a role's to change. Put what is worth keeping in your result, in a \
                     message or in the project's own files."
                );
            }
            // Any other folder of that name is a file elsewhere, as ever.
            assert!(say(&worker, another).contains("not in that folder. If the change is needed"));
            // A role nothing is refused writes there as any session does.
            let write = json!({ "file_path": note, "content": "x" });
            assert_eq!(check(&rule(base, &[]), "Write", &write, None, None), None);
        }
    }

    #[test]
    fn a_led_teams_roles_keep_to_what_the_team_owns_besides_their_own_paths() {
        let base = "/Users/me/shop-pay";
        let write = |p: &str| json!({ "file_path": format!("{base}/{p}") });
        let why = |r: &Rule, p: &str| check(r, "Write", &write(p), None, None).map(|d| d.reason);
        let owns = vec!["apps/pay/**".to_string()];
        // A role without paths of its own: the team's.
        let lead = Rule {
            owns: owns.clone(),
            ..rule(base, &[])
        };
        assert_eq!(why(&lead, "apps/pay/index.ts"), None);
        assert_eq!(
            why(&lead, "package.json").unwrap(),
            "this team owns only apps/pay/** (relative to /Users/me/shop-pay), and package.json \
             is outside them"
        );
        // Its lead asks the one of the team it works for; a role, its lead.
        let theirs = Rule {
            lead_name: None,
            leading: Some("shop".into()),
            ..lead.clone()
        };
        let say = |r: &Rule| {
            let d = check(r, "Write", &write("package.json"), None, None).unwrap();
            message(r, "Write", &d)
        };
        assert!(
            say(&theirs).ends_with(
                "If the change is needed, ask the lead of the shop team for it (team_send, to: \
                 \"shop/lead\")."
            ),
            "{}",
            say(&theirs)
        );
        assert!(say(&lead).contains("ask the lead (team_send, to: \"lead\")"));
        // What its own paths leave out is no other team's to change.
        let own = Rule {
            globs: vec!["docs/**".into()],
            ..theirs
        };
        assert!(!say(&own).contains("shop/lead"), "{}", say(&own));
        let elsewhere = json!({ "file_path": "/Users/me/shop/apps/pay/index.ts" });
        let d = check(&lead, "Write", &elsewhere, None, None).unwrap();
        assert!(
            d.reason
                .starts_with("this team owns only apps/pay/** inside /Users/me/shop-pay, and"),
            "{}",
            d.reason
        );
        // With its own: a file must be one of both.
        let docs = Rule {
            owns,
            ..rule(base, &["*.md", "apps/shop/**"])
        };
        assert_eq!(why(&docs, "apps/pay/README.md"), None);
        assert!(why(&docs, "apps/pay/index.ts")
            .unwrap()
            .starts_with("the Frontend role may change only *.md, apps/shop/**"));
        for theirs in ["README.md", "apps/shop/index.ts"] {
            assert!(
                why(&docs, theirs).unwrap().starts_with("this team owns"),
                "{theirs}"
            );
        }
        // A shell is held the same way.
        let sh = json!({ "command": "echo x > ../../package.json" });
        let cwd = format!("{base}/apps/pay");
        assert!(check(&lead, "Bash", &sh, Some(&cwd), None).is_some());
    }

    #[test]
    fn shell_write_targets_are_found() {
        let cwd = Parts::absolute("/w/app").unwrap();
        let t = |cmd: &str| -> Vec<String> {
            write_targets(cmd, Some(&cwd), None, false)
                .iter()
                .map(Parts::display)
                .collect()
        };
        assert_eq!(t("npm test"), Vec::<String>::new());
        // A subshell's cd stays inside it.
        assert_eq!(
            t("(cd sub && touch a) && touch b"),
            vec!["/w/app/sub/a", "/w/app/b"]
        );
        // The Mac's `sed -i ''`.
        assert_eq!(t("sed -i '' 's/a/b/' f1"), vec!["/w/app/f1"]);
        assert_eq!(t("perl -Mstrict -e 'print 1' f1"), Vec::<String>::new());
        assert_eq!(t("echo hi > out.txt"), vec!["/w/app/out.txt"]);
        assert_eq!(t("echo hi >> ../log.txt 2>&1"), vec!["/w/log.txt"]);
        assert_eq!(t("cargo build 2> err.log"), vec!["/w/app/err.log"]);
        assert_eq!(t("make &> /w/app/build.log"), vec!["/w/app/build.log"]);
        assert_eq!(t("ls 2>/dev/null"), vec!["/dev/null"]);
        assert_eq!(t("cp a.ts b.ts src/"), vec!["/w/app/src"]);
        assert_eq!(t("cp -t dest a b"), vec!["/w/app/dest"]);
        assert_eq!(
            t("mv -f old.rs new.rs"),
            vec!["/w/app/old.rs", "/w/app/new.rs"]
        );
        assert_eq!(t("rm -rf build dist"), vec!["/w/app/build", "/w/app/dist"]);
        assert_eq!(
            t("mkdir -p a/b && touch a/b/c"),
            vec!["/w/app/a/b", "/w/app/a/b/c"]
        );
        assert_eq!(t("cat x | tee -a copy.txt"), vec!["/w/app/copy.txt"]);
        assert_eq!(t("sed -i 's/a/b/' f1 f2"), vec!["/w/app/f1", "/w/app/f2"]);
        assert_eq!(t("sed -i.bak -e 's/a/b/' f1"), vec!["/w/app/f1"]);
        assert_eq!(t("sed 's/a/b/' f1"), Vec::<String>::new());
        assert_eq!(t("perl -pi -e 's/a/b/' f1"), vec!["/w/app/f1"]);
        assert_eq!(
            t("dd if=/dev/zero of=disk.img bs=1M"),
            vec!["/w/app/disk.img"]
        );
        assert_eq!(t("curl -o page.html https://x"), vec!["/w/app/page.html"]);
        assert_eq!(t("chmod +x run.sh"), vec!["/w/app/run.sh"]);
        assert_eq!(t("ln -s target link"), vec!["/w/app/link"]);
        assert_eq!(t("FOO=1 sudo touch /etc/x"), vec!["/etc/x"]);
        // cd moves the cwd; an unknown cd keeps only absolute targets.
        assert_eq!(t("cd ../other && echo x > a.txt"), vec!["/w/other/a.txt"]);
        assert_eq!(
            t("cd $DIR && echo x > a.txt; echo y > /abs/b"),
            vec!["/abs/b"]
        );
        // Computed targets are not detectable.
        assert_eq!(t("echo x > \"$OUT\""), Vec::<String>::new());
        assert_eq!(t("rm src/*.ts"), Vec::<String>::new());
        assert_eq!(t("echo x > $(mktemp)"), Vec::<String>::new());
        // Quotes and escapes.
        assert_eq!(
            t("echo 'a > b' > \"my file.txt\""),
            vec!["/w/app/my file.txt"]
        );
        assert_eq!(t(r"touch my\ file"), vec!["/w/app/my file"]);
        // Comments and here-documents are not commands.
        assert_eq!(t("ls # > nope.txt"), Vec::<String>::new());
        assert_eq!(
            t("cat > notes.md <<'EOF'\nrm -rf /\necho > /etc/passwd\nEOF\necho done > d.txt"),
            vec!["/w/app/notes.md", "/w/app/d.txt"]
        );
        // rsync to another host is not a local file.
        assert_eq!(t("rsync -a out/ host:/srv/"), Vec::<String>::new());
    }

    #[test]
    fn powershell_and_windows_shell_targets_are_found() {
        let cwd = Parts::absolute(r"C:\w\app").unwrap();
        let t = |cmd: &str| -> Vec<String> {
            write_targets(cmd, Some(&cwd), None, true)
                .iter()
                .map(Parts::display)
                .collect()
        };
        // A backtick escapes in PowerShell; a backslash separates.
        assert_eq!(
            t("Set-Content my` file.txt 'x'"),
            vec![r"C:\w\app\my file.txt"]
        );
        assert_eq!(
            t(r"Set-Content -Path C:\w\app\src\x.ts -Value 'a'"),
            vec![r"C:\w\app\src\x.ts"]
        );
        assert_eq!(t(r"Out-File -FilePath ..\log.txt"), vec![r"C:\w\log.txt"]);
        assert_eq!(
            t(r"New-Item -ItemType File notes.md"),
            vec![r"C:\w\app\notes.md"]
        );
        assert_eq!(
            t(r"Copy-Item a.ts -Destination D:\out\a.ts"),
            vec![r"D:\out\a.ts"]
        );
        assert_eq!(t(r"Remove-Item -Recurse build"), vec![r"C:\w\app\build"]);
        // What is moved is gone from where it was.
        let moved = vec![r"C:\w\app\a.ts", r"C:\w\app\old\a.ts"];
        assert_eq!(t(r"Move-Item a.ts old\a.ts"), moved);
        assert_eq!(
            t(r"Move-Item -Destination old\a.ts -Force -Path a.ts"),
            moved
        );
        assert_eq!(t(r"move a.ts -Destination old\a.ts"), moved);
        assert_eq!(t(r"echo x > NUL"), vec![r"C:\w\app\NUL"]);
        let r = rule(r"C:\w\app", &["src/**"]);
        let cmd = |c: &str| json!({ "command": c });
        assert_eq!(
            check(
                &r,
                "PowerShell",
                &cmd(r"Set-Content src\a.ts 'x'"),
                Some(r"C:\w\app"),
                None
            ),
            None
        );
        assert!(check(
            &r,
            "PowerShell",
            &cmd(r"Set-Content docs\a.md 'x'"),
            Some(r"C:\w\app"),
            None
        )
        .is_some());
        // NUL is nobody's.
        assert_eq!(
            check(&r, "Bash", &cmd("dir > NUL"), Some(r"C:\w\app"), None),
            None
        );
    }

    /// A role on Windows whose Bash is Git Bash: its own folder is its own and
    /// the temp folder nobody's however they are written, and what is another
    /// role's stays so.
    #[test]
    fn paths_as_git_bash_writes_them_are_the_same_files() {
        let r = rule(r"D:\games\shop", &["design/**"]);
        let (cwd, home) = (Some(r"D:\games\shop"), Some(r"C:\Users\me"));
        let bash = |c: &str| check(&r, "Bash", &json!({ "command": c }), cwd, home);
        let write = |p: &str| check(&r, "Write", &json!({ "file_path": p }), cwd, home);
        assert_eq!(bash("mkdir -p /d/games/shop/design/try/ios"), None);
        assert_eq!(bash("cd /d/games/shop/design && echo x > notes.md"), None);
        assert_eq!(write("/d/games/shop/design/icon.svg"), None);
        for cmd in [
            "echo x > /d/games/shop/src/main.gd",
            "cd /d/games/shop/src && rm main.gd",
            "rm -rf /d/games/other",
            "cp a.png /c/Users/me/Desktop/a.png",
        ] {
            assert!(bash(cmd).is_some(), "{cmd}");
        }
        let d = write("/d/games/shop/src/main.gd").unwrap();
        assert_eq!(d.target, r"D:\games\shop\src\main.gd");
        assert!(d.reason.contains("src/main.gd is outside them"), "{d:?}");
        assert_eq!(bash("rm -rf /tmp/kit && ls > /dev/null"), None);
        // PowerShell takes the same words for a folder of the drive it is on.
        let ps = json!({ "command": "Set-Content /d/games/shop/design/a.md 'x'" });
        assert!(check(&r, "PowerShell", &ps, cwd, home).is_some());
    }

    /// What a run left may be the role's only in a copy of its own, never a
    /// read-only role's, and never what sets up its tools, usually holds a
    /// secret, or is not in that copy at all.
    #[test]
    fn what_a_run_left_is_a_roles_only_in_a_copy_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::claude::paths::canonical_or_given(dir.path());
        let base = base.to_string_lossy().into_owned();
        let env = DangerEnv::current(Some(&base));
        let cwd = Parts::absolute(&base);
        let name = |r: &Rule, path: &str| {
            let t = resolve(path, cwd.as_ref(), None).unwrap();
            leftover_name(r, &t, &env)
        };
        let shared = rule(&base, &["src/**"]);
        let own = Rule {
            own_copy: true,
            ..shared.clone()
        };
        let reads = Rule {
            read_only: true,
            ..own.clone()
        };
        assert_eq!(name(&own, "build/a").as_deref(), Some("build/a"));
        assert_eq!(name(&shared, "build/a"), None);
        assert_eq!(name(&reads, "build/a"), None);
        for kept in [
            ".",
            "../build",
            "build/../../x",
            ".claude/settings.local.json",
            ".mcp.json",
            ".env",
            "build/id_rsa",
        ] {
            assert_eq!(name(&own, kept), None, "{kept}");
        }
    }

    /// This computer's temp folder, as Git Bash writes it.
    #[test]
    #[cfg(windows)]
    fn the_temp_folder_as_git_bash_writes_it_is_nobodys() {
        let r = rule(r"C:\w\app", &["src/**"]);
        let temp = std::env::temp_dir().join("kit").join("a.png");
        let temp = temp.to_string_lossy().replace('\\', "/");
        let (drive, rest) = temp.split_once(':').unwrap();
        let cmd = format!("rm -rf '/{}{rest}'", drive.to_lowercase());
        let input = json!({ "command": cmd });
        assert_eq!(check(&r, "Bash", &input, Some(r"C:\w\app"), None), None);
    }

    /// A file that is moved is gone from where it was: moving one that is not
    /// the role's into its own folder is no way to be rid of it.
    #[test]
    fn a_move_changes_both_ends() {
        let r = rule("/w/app", &["src/app/**"]);
        let run = |c: &str| check(&r, "Bash", &json!({ "command": c }), Some("/w/app"), None);
        for its in [
            "mv src/app/a.ts src/app/b.ts",
            "mv -S .bak src/app/a.ts src/app/b.ts",
            "mv -t src/app /tmp/a.ts /tmp/b.ts",
            "cp src/server/a.rs src/app/a.rs",
        ] {
            assert_eq!(run(its), None, "{its}");
        }
        for not_its in [
            "mv src/server/a.rs src/app/a.rs",
            "mv src/app/x.ts src/server/a.rs src/app/deep/",
            "mv -t src/app src/server/a.rs",
            "mv --target-directory=src/app src/server/a.rs",
        ] {
            let d = run(not_its).unwrap_or_else(|| panic!("{not_its}"));
            assert_eq!(d.target, "/w/app/src/server/a.rs", "{not_its}");
        }
    }

    /// What a run on another computer brought is nobody's work: every role
    /// takes it from there and tidies up, in its own project alone.
    #[test]
    fn what_a_run_brought_is_nobodys() {
        let of = |project: &str| format!("{project}/.mother-claude/artifacts/run_0123456789abcdef");
        let shared = rule("/w/app", &["art/**"]);
        let apart = rule("/w/app/.claude/worktrees/ui", &["art/**"]);
        let reader = Rule {
            read_only: true,
            ..rule("/w/app", &[])
        };
        let run = |r: &Rule, c: String| {
            let input = json!({ "command": c });
            check(r, "Bash", &input, Some(&r.base), None)
        };
        for r in [&shared, &apart, &reader] {
            let there = of("/w/app");
            for c in [
                format!("mv {there}/out/a.png /tmp/a.png"),
                format!("rm -rf {there}"),
            ] {
                assert_eq!(run(r, c.clone()), None, "{}: {c}", r.base);
            }
            let elsewhere = format!("rm -rf {}", of("/w/other"));
            assert!(run(r, elsewhere).is_some(), "{}", r.base);
        }
        let taken = format!("mv {}/a.png art/a.png", of("/w/app"));
        assert_eq!(run(&shared, taken), None);
        // Beside a run's folder is not in it, and the refusal says so.
        for (not_its, near) in [
            ("rm -rf .mother-claude/artifacts", true),
            ("mkdir -p .mother-claude/artifacts/mine", true),
            ("rm .mother-claude/recipe.json", false),
            ("touch notes.md", false),
        ] {
            let d = run(&shared, not_its.into()).unwrap_or_else(|| panic!("{not_its}"));
            let says = d
                .reason
                .contains("artifacts/<run>/, and in there you may write");
            assert_eq!(says, near, "{not_its}: {}", d.reason);
        }
    }

    #[test]
    fn shell_commands_are_judged_by_their_targets() {
        let r = rule("/w/app", &["src/app/**"]);
        let cmd = |c: &str| json!({ "command": c });
        let cwd = Some("/w/app");
        assert_eq!(
            check(&r, "Bash", &cmd("npm test && git status"), cwd, None),
            None
        );
        assert_eq!(
            check(&r, "Bash", &cmd("echo x > src/app/a.ts"), cwd, None),
            None
        );
        assert_eq!(
            check(&r, "Bash", &cmd("npm test > /tmp/out.txt 2>&1"), cwd, None),
            None
        );
        let d = check(&r, "Bash", &cmd("echo x > src/server/a.rs"), cwd, None).unwrap();
        assert!(d.reason.contains("src/server/a.rs"));
        assert!(check(
            &r,
            "Bash",
            &cmd("cd src/app && mv a.ts ../../README.md"),
            cwd,
            None
        )
        .is_some());
        assert_eq!(
            check(&r, "Bash", &cmd("cd src/app && mv a.ts b.ts"), cwd, None),
            None
        );
        let m = message(&r, "Bash", &d);
        assert!(m.starts_with("Mother Claude's team guard stopped this Bash:"));
        assert!(m.contains("ask the lead (team_send, to: \"lead\")"));
        let alone = Rule {
            lead_name: None,
            ..r.clone()
        };
        assert!(!message(&alone, "Bash", &d).contains("team_send"));
    }

    #[test]
    fn a_project_in_a_temp_folder_is_still_guarded() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("app");
        let r = rule(&base.to_string_lossy(), &["src/app/**"]);
        let inside = json!({ "file_path": base.join("src/server/a.rs").to_string_lossy() });
        assert!(check(&r, "Write", &inside, None, None).is_some());
        // Temp outside the project stays nobody's.
        let other = json!({ "file_path": dir.path().join("scratch.txt").to_string_lossy() });
        assert_eq!(check(&r, "Write", &other, None, None), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_out_of_the_roles_folder_is_seen_through() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("app");
        std::fs::create_dir_all(root.join("src/app")).unwrap();
        std::fs::create_dir_all(root.join("secret")).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), root.join("src/app/link")).unwrap();
        let r = rule(&root.to_string_lossy(), &["src/app/**"]);
        let through = json!({ "file_path": root.join("src/app/link/x.ts").to_string_lossy() });
        let d = check(&r, "Write", &through, None, None).unwrap();
        assert!(d.reason.contains("through a symbolic link"), "{}", d.reason);
        assert!(d.reason.contains("secret/x.ts"), "{}", d.reason);
        let plain = json!({ "file_path": root.join("src/app/x.ts").to_string_lossy() });
        assert_eq!(check(&r, "Write", &plain, None, None), None);
        // Nor does one lead out of what a run brought.
        let run = root.join(".mother-claude/artifacts/run_0123456789abcdef");
        std::fs::create_dir_all(&run).unwrap();
        std::os::unix::fs::symlink(root.join("secret"), run.join("link")).unwrap();
        let at = |p: &str| json!({ "file_path": run.join(p).to_string_lossy() });
        assert_eq!(check(&r, "Write", &at("x.ts"), None, None), None);
        assert!(check(&r, "Write", &at("link/x.ts"), None, None).is_some());
    }

    /// A team started through a link to its folder knows it by that name, while
    /// Claude Code names files by where it leads: its own files are, and no
    /// others. (Not in a temp folder, which is nobody's.)
    #[cfg(unix)]
    #[test]
    fn a_folder_known_by_a_link_is_where_it_leads() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        std::fs::create_dir_all(&target).unwrap();
        let dir = tempfile::tempdir_in(std::fs::canonicalize(&target).unwrap()).unwrap();
        let (root, link) = (dir.path().join("app"), dir.path().join("link"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::os::unix::fs::symlink(&root, &link).unwrap();
        for base in [&root, &link] {
            let r = rule(&base.to_string_lossy(), &["src/**"]);
            for at in [&root, &link] {
                let write = |file: &str| {
                    let input = json!({ "file_path": at.join(file).to_string_lossy() });
                    check(&r, "Write", &input, None, None)
                };
                assert_eq!(write("src/x.ts"), None, "{} by {}", r.base, at.display());
                assert!(write("x.ts").is_some(), "{} by {}", r.base, at.display());
            }
        }
    }

    #[test]
    fn the_hook_answers_have_the_documented_shape() {
        let h = initialize_hooks();
        assert_eq!(h["PreToolUse"][0]["matcher"], GUARDED_MATCHER);
        assert_eq!(h["PreToolUse"][0]["hookCallbackIds"][0], HOOK_CALLBACK_ID);
        // The tools of other MCP servers too, and never Mother Claude's own.
        assert_eq!(h["PreToolUse"][1]["matcher"], OTHER_APPS_MATCHER);
        let ours = crate::mcp::plugin::TOOL_PREFIX.trim_start_matches("mcp__");
        assert!(OTHER_APPS_MATCHER.contains(&format!("(?!{ours})")));
        let a = ask_output("why");
        assert_eq!(a["hookSpecificOutput"]["permissionDecision"], "ask");
        let d = deny_output("no");
        assert_eq!(d["hookSpecificOutput"]["hookEventName"], "PreToolUse");
        assert_eq!(d["hookSpecificOutput"]["permissionDecision"], "deny");
        assert_eq!(d["hookSpecificOutput"]["permissionDecisionReason"], "no");
    }
}
