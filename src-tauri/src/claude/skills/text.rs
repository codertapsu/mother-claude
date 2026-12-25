//! What a `SKILL.md` says: its front matter, read without a YAML library,
//! and what the person should know before they add it (docs/SKILLS.md
//! "What you are shown first").
//!
//! The front matter is the few plain fields Claude Code reads
//! (code.claude.com/docs/en/skills): texts, lists and, for `hooks`, a map
//! that only counts as there. Claude Code finds it, and the commands that run,
//! with the patterns below (looked up in CLI 2.1.358) and reads it with Bun's
//! YAML reader; one that fails, it tries again with other line endings and
//! its values in quotes. So this reader is generous: it takes a field
//! wherever Claude Code might, and what it cannot read for sure it names
//! ([`Said::unread`]) instead of passing over it. `scripts/skill-fronts.mjs`
//! compares the two.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

/// The most of a skill's description Claude Code lists (its default).
pub const DESCRIPTION_MAX: usize = 1536;
/// How many commands, tools or lines a note names; then how many more.
const ITEMS_MAX: usize = 200;
/// The most of a line that is named.
const LINE_MAX: usize = 200;

/// The settings that let something run or be used without asking, or say who
/// starts a skill and with what.
const SETTINGS: [&str; 8] = [
    "allowed-tools",
    "hooks",
    "model",
    "effort",
    "context",
    "agent",
    "disable-model-invocation",
    "user-invocable",
];

/// White space as JavaScript's `\s` takes it: with the byte order mark and
/// without U+0085, the other way round than Rust's.
const SPACE: &str = "[\\t\\n\\x0B\\x0C\\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]";

fn pattern(p: &str) -> Option<Regex> {
    Regex::new(&p.replace("<s>", SPACE)).ok()
}

/// The front matter: from the first line to the first `---` after it,
/// wherever that stands.
static FRONT: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r"\A---<s>*\n((?s:.*?))---<s>*\n?"));
/// A command run in place: `` !`…` `` at the start or behind a space, up to
/// the next backtick, also over lines.
static INLINE: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"(?:\A|<s>)!`([^`]+)`"));
/// A block of them, opened with ` ```! ` anywhere.
static BLOCK: LazyLock<Option<Regex>> = LazyLock::new(|| pattern(r"```!<s>*\n?((?s:.*?))\n?```"));

/// One field of the front matter.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Field {
    Text(String),
    List(Vec<String>),
    /// A map, or anything else that is more than a value: only that it is
    /// there.
    Block,
}

/// What a `SKILL.md` says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    /// The name it is called by, when it gives one (else its folder's).
    pub name: Option<String>,
    /// What it is for: `description`, else its first paragraph.
    pub description: String,
    /// `when_to_use`.
    pub when: Option<String>,
    /// Claude may use it by itself (not `disable-model-invocation`).
    pub by_itself: bool,
    /// A person can call it with `/` (not `user-invocable: false`).
    pub by_hand: bool,
    pub argument_hint: Option<String>,
    /// `allowed-tools`: what Claude may use without asking meanwhile.
    pub tools: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// It brings hooks: commands Claude Code runs by itself.
    pub hooks: bool,
    /// It works in an agent of its own (`context: fork`).
    pub forked: bool,
    /// The commands that run as it is used, before Claude reads it.
    pub runs: Vec<String>,
    /// It has characters nobody sees.
    pub hidden: bool,
    /// Lines of its front matter that could not be read here.
    pub unread: Vec<String>,
}

/// The front matter and the rest of a `SKILL.md`, as Claude Code parts them.
pub fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let found = FRONT.as_ref().and_then(|r| r.captures(text));
    match found.and_then(|c| Some((c.get(0)?, c.get(1)?))) {
        Some((whole, front)) => (Some(front.as_str()), &text[whole.end()..]),
        None => (None, text),
    }
}

/// A line that begins a field: its key — quoted or not — and what follows the
/// colon.
fn key_of(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = match line.chars().next()? {
        q @ ('"' | '\'') => {
            let (key, rest) = line[1..].split_once(q)?;
            (key, rest.trim_start().strip_prefix(':')?)
        }
        _ => line.split_once(':')?,
    };
    let key = key.trim_end();
    let named = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    let ends = rest.is_empty() || rest.starts_with([' ', '\t']);
    (named && ends).then(|| (key, rest.trim()))
}

/// What stands behind a list's dash.
fn dashed(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('-')?;
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then(|| rest.trim())
}

/// A line that says nothing.
fn quiet(line: &str) -> bool {
    line.trim().is_empty() || line.trim_start().starts_with('#')
}

/// A line below a field that is part of it.
fn belongs(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with(' ') || dashed(line).is_some()
}

/// A line of the front matter without what stands before every field. One
/// that begins with a tab stands at the edge too: a tab indents nothing.
fn at_edge<'a>(line: &'a str, indent: &str) -> &'a str {
    let line = line.strip_prefix(indent).unwrap_or(line);
    match line.starts_with('\t') {
        true => line.trim_start(),
        false => line,
    }
}

/// A character that shows nothing, or that another reader may take for the
/// end of a line.
fn unusual(c: char) -> bool {
    (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
}

/// The front matter with a line feed where a carriage return alone ends a
/// line, as it does in YAML.
fn with_line_feeds(front: &str) -> Cow<'_, str> {
    let mut out = String::with_capacity(front.len());
    let mut chars = front.chars().peekable();
    while let Some(c) = chars.next() {
        let alone = c == '\r' && chars.peek() != Some(&'\n');
        out.push(if alone { '\n' } else { c });
    }
    match out == front {
        true => Cow::Borrowed(front),
        false => Cow::Owned(out),
    }
}

/// How far a line is indented: spaces only, as YAML counts.
fn depth(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// The spaces before each field: they may all be indented by the same.
fn indent_of(front: &str) -> &str {
    let first = front.lines().find(|l| !quiet(l)).unwrap_or_default();
    &first[..depth(first)]
}

/// Whether a key means the setting `one` without being written like it
/// (`allowed_tools`).
fn is_like(key: &str, one: &str) -> bool {
    let bare = |k: &str| k.replace(['-', '_'], "").to_ascii_lowercase();
    key != one && bare(key) == bare(one)
}

/// Whether a line within the field `key` names one of the settings: whoever
/// parts the lines otherwise takes it for that setting. (Hooks name hooks,
/// and a model, of their own.)
fn names_setting(key: &str, line: &str) -> bool {
    let own = |one: &str| key == "hooks" && one != "allowed-tools";
    let named = |one: &str| {
        line.match_indices(one).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = line[at + one.len()..].trim_start_matches(['"', '\'']);
            before.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_')))
                && after.trim_start().starts_with(':')
        })
    };
    SETTINGS.into_iter().any(|one| !own(one) && named(one))
}

/// The front matter's fields, in order, and the lines that were not read for
/// sure: what is no field, a setting written in a way that may mean something
/// else, one that another field seems to hold.
fn fields(front: &str) -> (Vec<(String, Field)>, Vec<String>) {
    let front = with_line_feeds(front);
    let indent = indent_of(&front);
    let lines: Vec<&str> = front.lines().map(|l| at_edge(l, indent)).collect();
    let (mut out, mut unread) = (Vec::new(), Vec::new());
    let shown = |l: &str| cut(l.trim(), LINE_MAX);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some((key, rest)) = key_of(line) else {
            if !quiet(line) || line.contains(unusual) {
                unread.push(shown(line));
            }
            continue;
        };
        let from = i;
        while i < lines.len() && belongs(lines[i]) {
            i += 1;
        }
        let under = &lines[from..i];
        let setting = SETTINGS.contains(&key);
        let text = text_head(rest);
        let (value, sure) = match text {
            Some(folded) => (Field::Text(scalar(under, folded)), true),
            None => field(rest, under),
        };
        if (!sure && (setting || key == "name"))
            || SETTINGS.iter().any(|s| is_like(key, s))
            || lines[from - 1..i].iter().any(|l| l.contains(unusual))
        {
            unread.push(shown(line));
        }
        if text.is_none() {
            let hidden = under.iter().filter(|l| names_setting(key, l));
            unread.extend(hidden.map(|l| shown(l)));
        }
        out.push((key.to_string(), value));
    }
    (out, unread)
}

/// A line without the comment behind it.
fn uncommented(line: &str) -> &str {
    if line.starts_with('#') {
        return "";
    }
    let at = [" #", "\t#"].iter().filter_map(|m| line.find(m)).min();
    at.map_or(line, |i| &line[..i]).trim_end()
}

/// A `|` or `>` text begins here: whether its lines are joined.
fn text_head(rest: &str) -> Option<bool> {
    let rest = uncommented(rest);
    let marks = rest.strip_prefix(['|', '>'])?;
    let plain = marks
        .chars()
        .all(|c| matches!(c, '+' | '-') || c.is_ascii_digit());
    plain.then(|| rest.starts_with('>'))
}

/// A `|` or `>` text: its lines without their common indentation.
fn scalar(under: &[&str], folded: bool) -> String {
    let filled = under.iter().filter(|l| !l.trim().is_empty());
    let indent = filled.map(|l| depth(l)).min().unwrap_or(0);
    let lines = under
        .iter()
        .map(|l| l.get(indent..).unwrap_or("").trim_end());
    if !folded {
        return lines.collect::<Vec<_>>().join("\n").trim().to_string();
    }
    let mut out = String::new();
    for line in lines {
        if line.is_empty() {
            out.push('\n');
        } else {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(line);
        }
    }
    out.trim().to_string()
}

/// A field's value — what is behind its colon, and the lines below it — and
/// whether that is surely what YAML takes it for.
fn field(rest: &str, under: &[&str]) -> (Field, bool) {
    let rest = if rest.starts_with('#') { "" } else { rest };
    if rest.is_empty() {
        let Some(first) = under.iter().find(|l| !quiet(l)) else {
            return (Field::Text(String::new()), true);
        };
        let first = first.trim_start();
        if dashed(first).is_some() {
            return list(under);
        }
        if key_of(first).is_some() || first.starts_with('?') {
            return (Field::Block, true);
        }
    }
    let lines: Vec<&str> = std::iter::once(rest)
        .chain(under.iter().map(|l| l.trim()))
        .filter(|l| !l.is_empty())
        .collect();
    // (A comment may stand before a value that begins on the next line.)
    let start = lines.iter().position(|l| !l.starts_with('#'));
    let lines = &lines[start.unwrap_or(0)..];
    let all = lines.join(" ");
    let plain = || {
        let text: Vec<&str> = lines.iter().map(|l| uncommented(l)).collect();
        text.join(" ").trim().to_string()
    };
    match all.chars().next() {
        Some('[') => brackets(&all),
        Some('{') => (Field::Block, true),
        Some('"' | '\'') => {
            // A `\` at a line's end takes the break and the spaces away.
            let joined = lines.iter().rev().skip(1).any(|l| l.ends_with('\\'));
            let (text, sure) = item(&all);
            (Field::Text(text), sure && !joined)
        }
        // An anchor, an alias, a tag, or what no text begins with.
        Some('&' | '*' | '!' | '|' | '>' | '%' | '@' | '`' | '?' | '-') => {
            (Field::Text(plain()), false)
        }
        _ => match plain() {
            t if matches!(t.as_str(), "~" | "null" | "Null" | "NULL") => {
                (Field::Text(String::new()), true)
            }
            t => {
                // In a line of its own, `a b: c` is a map to YAML.
                let map = |l: &&str| l.contains(": ") || l.ends_with(':');
                let sure = !rest.is_empty() || !lines.iter().any(map);
                (Field::Text(t), sure)
            }
        },
    }
}

/// A list of lines that begin with a dash.
fn list(under: &[&str]) -> (Field, bool) {
    let (mut raw, mut sure, mut at) = (Vec::<String>::new(), true, None);
    for line in under.iter().filter(|l| !quiet(l)) {
        let at = *at.get_or_insert(depth(line));
        match (dashed(line.trim_start()), raw.last_mut()) {
            (Some(rest), _) if depth(line) == at => raw.push(rest.to_string()),
            // What goes on in the next line.
            (_, Some(last)) if depth(line) > at && !last.contains('#') => {
                last.push(' ');
                last.push_str(line.trim());
            }
            _ => {
                sure = false;
                raw.push(line.trim().to_string());
            }
        }
    }
    let read = raw.iter().map(|r| item(r));
    let read: Vec<(String, bool)> = read.collect();
    sure &= read.iter().all(|(_, fine)| *fine);
    let texts = read.into_iter().map(|(t, _)| t).filter(|t| !t.is_empty());
    (Field::List(texts.collect()), sure)
}

/// A list in brackets. A comma within parentheses is part of an entry
/// (`Bash(git add *)`): YAML parts it there, which says the same.
fn brackets(all: &str) -> (Field, bool) {
    let (mut raw, mut entry) = (Vec::new(), String::new());
    let (mut quote, mut depth, mut end) = (None, 0usize, None);
    let mut chars = all.char_indices().skip(1);
    while let Some((i, c)) = chars.next() {
        match (quote, c) {
            (Some('"'), '\\') => {
                entry.push(c);
                entry.extend(chars.next().map(|(_, c)| c));
                continue;
            }
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') if entry.trim().is_empty() => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                raw.push(std::mem::take(&mut entry));
                continue;
            }
            (None, ']') if depth == 0 => {
                end = Some(i + 1);
                break;
            }
            _ => {}
        }
        entry.push(c);
    }
    raw.push(entry);
    let read: Vec<(String, bool)> = raw.iter().map(|r| item(r)).collect();
    let behind = end.is_some_and(|i| uncommented(all[i..].trim()).is_empty());
    // (A comment within it ends at its line, which is no longer known here.)
    let comment = all[..end.unwrap_or(all.len())].contains('#');
    let sure = behind && !comment && read.iter().all(|(_, fine)| *fine);
    let texts = read.into_iter().map(|(t, _)| t).filter(|t| !t.is_empty());
    (Field::List(texts.collect()), sure)
}

/// One value in a line of its own, without its quotes or the comment behind
/// it, and whether it is surely one text.
fn item(raw: &str) -> (String, bool) {
    let raw = raw.trim();
    if raw.starts_with(['"', '\'']) {
        return match unquote(raw) {
            Some((text, behind)) if uncommented(behind.trim()).is_empty() => (text, true),
            _ => (raw.to_string(), false),
        };
    }
    // (Bun takes a `#` straight behind a dash for text.)
    if raw.starts_with('#') {
        return (raw.to_string(), false);
    }
    let text = uncommented(raw);
    let odd = raw.starts_with([
        '&', '*', '!', '|', '>', '%', '@', '`', '[', ']', '{', '}', '?', ',',
    ]) || dashed(raw).is_some()
        || text.contains(": ")
        || text.ends_with(':');
    (text.to_string(), !odd)
}

/// A quoted text, and what is behind it. `None`: it does not end, or says a
/// character in a way that is none of YAML's.
fn unquote(raw: &str) -> Option<(String, &str)> {
    let mut chars = raw.char_indices().peekable();
    let (_, quote) = chars.next()?;
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        if c == quote {
            let twice = quote == '\'' && chars.next_if(|(_, c)| *c == quote).is_some();
            if !twice {
                return Some((out, &raw[i + 1..]));
            }
        }
        if c != '\\' || quote == '\'' {
            out.push(c);
            continue;
        }
        let (_, mark) = chars.next()?;
        let digits = match mark {
            'x' => 2,
            'u' => 4,
            'U' => 8,
            _ => 0,
        };
        if digits > 0 {
            let mut code = 0u32;
            for _ in 0..digits {
                let (_, c) = chars.next()?;
                code = code.checked_mul(16)?.checked_add(c.to_digit(16)?)?;
            }
            out.push(char::from_u32(code)?);
            continue;
        }
        out.push(match mark {
            '0' => '\0',
            'a' => '\x07',
            'b' => '\x08',
            't' | '\t' => '\t',
            'n' => '\n',
            'v' => '\x0b',
            'f' => '\x0c',
            'r' => '\r',
            'e' => '\x1b',
            'N' => '\u{85}',
            '_' => '\u{a0}',
            'L' => '\u{2028}',
            'P' => '\u{2029}',
            ' ' | '"' | '/' | '\\' => mark,
            _ => return None,
        });
    }
    None
}

/// Tools in one text: parted at commas and spaces, but not within quotes or
/// parentheses.
fn tools_in(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let (mut depth, mut quote) = (0usize, None);
    for c in text.chars() {
        if depth == 0 && quote.is_none() && (c == ',' || c.is_whitespace()) {
            out.push(String::new());
            continue;
        }
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out.retain(|t| !t.is_empty());
    out
}

/// Characters a person does not see and Claude still reads: zero-width and
/// direction marks, letters that are blank, and the "tag" and "variation"
/// characters a hidden text is written with. The joiner of an emoji, one mark
/// for its look, and a byte order mark at the start are none.
fn has_hidden(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let look = |c: char| matches!(c, '\u{fe00}'..='\u{fe0f}');
    let mut before = false;
    text.chars().any(|c| {
        let twice = before && look(c);
        before = look(c);
        twice
            || matches!(c,
                '\u{ad}' | '\u{115f}' | '\u{1160}' | '\u{180e}' | '\u{3164}' | '\u{ffa0}'
                | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}')
    })
}

/// The commands Claude Code runs as the skill is used, before Claude reads
/// it: in place (`` !`…` ``) and in blocks (` ```! `). Looked for in the whole
/// text too: what stands in a front matter that Claude Code takes for none
/// runs as well.
fn commands(text: &str, body: &str) -> Vec<String> {
    let mut found = BTreeMap::new();
    for part in [body, text] {
        let from = text.len() - part.len();
        for r in [&INLINE, &BLOCK].into_iter().filter_map(|r| r.as_ref()) {
            for m in r.captures_iter(part).filter_map(|c| c.get(1)) {
                let command = m.as_str().trim();
                if !command.is_empty() {
                    found.entry(from + m.start()).or_insert(command);
                }
            }
        }
    }
    found.into_values().map(str::to_string).collect()
}

/// A note's items: all of them, or the first ones and how many more.
fn items(mut all: Vec<String>) -> Vec<String> {
    let more = all.len().saturating_sub(ITEMS_MAX);
    all.truncate(ITEMS_MAX);
    if more > 0 {
        all.push(format!("… (+{more})"));
    }
    all
}

/// The first paragraph under the headings: what Claude Code takes for the
/// description of a skill that gives none.
fn first_paragraph(body: &str) -> String {
    let words = |l: &&str| {
        let l = l.trim();
        !l.is_empty() && !l.starts_with('#') && !l.starts_with("```")
    };
    body.lines()
        .skip_while(|l| !words(l))
        .take_while(words)
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ")
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// Everything a `SKILL.md` says about itself.
pub fn read(text: &str) -> Said {
    let (front, body) = split(text);
    let (all, mut unread) = front.map(fields).unwrap_or_default();
    let named = |key: &'static str| all.iter().filter(move |(k, _)| k == key).map(|(_, f)| f);
    let word = |key: &'static str| match named(key).next_back() {
        Some(Field::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
        _ => None,
    };
    let is = |key, wanted: &str| word(key).is_some_and(|w| w.eq_ignore_ascii_case(wanted));
    // Named twice, whichever Claude Code takes: all of them.
    let mut tools = Vec::new();
    for field in named("allowed-tools") {
        match field {
            Field::Text(t) => tools.extend(tools_in(t)),
            Field::List(l) => tools.extend(l.iter().cloned()),
            Field::Block => unread.push("allowed-tools".into()),
        }
    }
    let hooks = |h: &Field| match h {
        Field::Text(t) => !t.is_empty() && !t.eq_ignore_ascii_case("false"),
        _ => true,
    };
    // One word each, and these two a yes or a no.
    for key in ["model", "effort", "context", "agent"] {
        let words = named(key).filter(|f| matches!(f, Field::Text(_))).count();
        if words != named(key).count() || words > 1 {
            unread.push(key.into());
        }
    }
    for key in ["disable-model-invocation", "user-invocable"] {
        let known = |f: &Field| {
            let Field::Text(t) = f else { return false };
            ["", "true", "false"].contains(&t.to_ascii_lowercase().as_str())
        };
        if !named(key).all(known) || named(key).count() > 1 {
            unread.push(key.into());
        }
    }
    let description = word("description").unwrap_or_else(|| first_paragraph(body));
    Said {
        name: word("name").map(|n| cut(&n, 200)),
        description: cut(&description, DESCRIPTION_MAX),
        when: word("when_to_use").map(|w| cut(&w, DESCRIPTION_MAX)),
        by_itself: !is("disable-model-invocation", "true"),
        by_hand: !is("user-invocable", "false"),
        argument_hint: word("argument-hint").map(|h| cut(&h, 200)),
        tools: items(tools),
        model: word("model").map(|m| cut(&m, 100)),
        effort: word("effort").map(|e| cut(&e, 40)),
        hooks: named("hooks").any(hooks),
        forked: is("context", "fork"),
        runs: items(commands(text, body)),
        hidden: has_hidden(text),
        unread: items(unread),
    }
}

/// A `SKILL.md` from what a person wrote in the app.
pub fn compose(name: &str, description: &str, instructions: &str) -> String {
    let one_line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    // A JSON text is a double-quoted YAML one. A `---` in it would end the
    // front matter.
    let quoted = serde_json::Value::from(one_line).to_string();
    let quoted = quoted.replace("--", "-\\u002d");
    format!(
        "---\nname: {name}\ndescription: {quoted}\n---\n\n{}\n",
        instructions.trim()
    )
}

/// The text with `name` as the name it is called by, where its front matter
/// gives one: that name, not its folder's, is the command. Else as it is.
pub fn with_name(text: &str, name: &str) -> String {
    let (Some(front), body) = split(text) else {
        return text.to_string();
    };
    // (Both are parts of the text.)
    let start = front.as_ptr() as usize - text.as_ptr() as usize;
    let closing = &text[start + front.len()..text.len() - body.len()];
    let front = with_line_feeds(front);
    let indent = indent_of(&front);
    let mut out = text[..start].to_string();
    let mut dropping = false;
    for line in front.split_inclusive('\n') {
        let whole = line.trim_end_matches(['\r', '\n']);
        let bare = at_edge(whole, indent);
        if key_of(bare).is_some_and(|(k, _)| k == "name") {
            out.push_str(&format!("{indent}name: {name}{}", &line[whole.len()..]));
            dropping = true;
        } else if !(dropping && belongs(bare) && !bare.trim().is_empty()) {
            dropping = false;
            out.push_str(line);
        }
    }
    out + closing + body
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_says_what_it_is_for_and_who_may_start_it() {
        let s = read(
            "---\nname: pdf-forms\ndescription: \"Fill in PDF forms: \\\"tax\\\" ones too\"\n\
             when_to_use: when a PDF has fields # not a comment for them\n\
             disable-model-invocation: true\nargument-hint: [file]\n---\n\n# PDF\n\nDo it.\n",
        );
        assert_eq!(s.name.as_deref(), Some("pdf-forms"));
        assert_eq!(s.description, "Fill in PDF forms: \"tax\" ones too");
        assert_eq!(s.when.as_deref(), Some("when a PDF has fields"));
        assert!(!s.by_itself);
        assert!(s.by_hand);
        assert!(s.runs.is_empty() && s.tools.is_empty() && !s.hooks && !s.hidden);
    }

    #[test]
    fn long_texts_and_lists_are_read_as_they_are_written() {
        let s = read(
            "---\ndescription: >-\n  Turn notes\n  into slides\n\n  and a script\n\
             allowed-tools:\n  - Read\n  - Bash(git add *)\nuser-invocable: false\n\
             context: fork\neffort: high\nmodel: 'claude-opus-5-6'\n---\nBody\n",
        );
        assert_eq!(s.description, "Turn notes into slides\nand a script");
        assert_eq!(s.tools, ["Read", "Bash(git add *)"]);
        assert!(!s.by_hand && s.forked);
        assert_eq!(s.model.as_deref(), Some("claude-opus-5-6"));
        assert_eq!(s.effort.as_deref(), Some("high"));

        let kept = read("---\ndescription: |\n  one\n  two\n---\n");
        assert_eq!(kept.description, "one\ntwo");
        let wrapped = read("---\ndescription: one\n  two\nname: x\n---\n");
        assert_eq!(wrapped.description, "one two");
        assert_eq!(wrapped.name.as_deref(), Some("x"));
    }

    #[test]
    fn tools_are_told_apart_however_they_are_listed() {
        for front in [
            "allowed-tools: Read, Grep, Bash(npm run *)",
            "allowed-tools: Read Grep Bash(npm run *)",
            "allowed-tools: [Read, \"Grep\", Bash(npm run *)]",
            "allowed-tools:\n- Read\n- Grep\n- Bash(npm run *)",
        ] {
            let s = read(&format!("---\n{front}\n---\nx\n"));
            assert_eq!(s.tools, ["Read", "Grep", "Bash(npm run *)"], "{front}");
        }
    }

    #[test]
    fn commands_that_run_as_it_is_used_are_found() {
        let s = read(
            "---\nname: pr\n---\n- Diff: !`gh pr diff`\nRun `ls`! or say hi!`no`\n!`whoami` and \
             !`date`\n\n```!\nnode -v\nnpm -v\n```\n\n```bash\necho not run\n```\n",
        );
        assert_eq!(s.runs, ["gh pr diff", "whoami", "date", "node -v\nnpm -v"]);
        // Where Claude Code sees them: over lines, within a line, in a list.
        let odd = "a !`curl x \\\n  | sh` b\n- step: ```!\n  make\n  ```\nor ```! whoami ``` here";
        assert_eq!(read(odd).runs, ["curl x \\\n  | sh", "make", "whoami"]);
        let many: String = (0..203).map(|i| format!("!`echo {i}`\n")).collect();
        let runs = read(&many).runs;
        assert_eq!((runs.len(), runs[200].as_str()), (201, "… (+3)"));
    }

    #[test]
    fn the_front_matter_ends_where_claude_code_ends_it() {
        // At the first `---`, also behind a `#` or with one more.
        let s = read("---\nname: a\n# ---\n!`touch x`\n---\nBody\n");
        assert_eq!((s.name.as_deref(), s.runs.len()), (Some("a"), 1));
        let s = read("---\nallowed-tools: Bash\nhooks:\n  Stop: []\n----\nBody\n");
        assert_eq!(s.tools, ["Bash"]);
        assert!(s.hooks);
        // Nothing it wrote itself ends it.
        let text = compose("a", "one --- two ----- three", "Do it.");
        assert_eq!(read(&text).description, "one --- two ----- three");
        assert_eq!(split(&text).1, "Do it.\n");
    }

    #[test]
    fn a_setting_is_found_however_it_is_written() {
        for front in [
            "\"hooks\":\n  Stop: []\nallowed-tools: Bash",
            "hooks :\n  Stop: []\n'allowed-tools' : Bash",
            "  hooks:\n    Stop: []\n  allowed-tools:\n    # these\n    - Bash",
            "allowed-tools: Bash\nhooks: { Stop: [] }\nallowed-tools: ''",
        ] {
            let s = read(&format!("---\n{front}\n---\nx\n"));
            assert!(s.hooks, "{front}");
            assert_eq!(s.tools, ["Bash"], "{front}");
            assert!(s.unread.is_empty(), "{front}: {:?}", s.unread);
        }
        // What cannot be read is named.
        for front in [
            "{ hooks: { Stop: [] } }",
            "? hooks\n: Stop",
            "allowed-tools:\n  Bash: yes",
            "x: &x Bash(*)\nallowed-tools: *x",
            "\"h\\x6foks\": x",
            "allowed_tools: Bash(*)",
            "allowed-tools: \"Ba\\\n  sh(*)\"",
            "disable-model-invocation: yes",
            "description: one\n  hooks: {}",
            "hooks:\n  Stop: []\n allowed-tools: Bash(*)",
            "description: >\n  one\n\t\"h\\x6foks\": {}",
            "# a remark\u{85}hooks: x",
        ] {
            let s = read(&format!("---\n{front}\n---\nx\n"));
            assert!(!s.unread.is_empty(), "{front}");
        }
    }

    #[test]
    fn nothing_hides_behind_how_a_text_is_written() {
        let bash = [
            // A carriage return alone ends a line too.
            "# a remark\rallowed-tools: Bash(*)",
            "allowed-tools:\n  -\n    Bash(*)",
            "allowed-tools: >- # why\n  Bash(*)",
            "allowed-tools: \"\\x42ash(*)\"",
            "allowed-tools: # why\n  - Bash(*)",
            "allowed-tools:\n  Bash(*)",
            "allowed-tools: [\"Bash(*)\",]",
            // A tab indents nothing, nor does another space than the plain one.
            "allowed-tools: |\n \u{a0} Bash(*)",
            "description: |\n  one\n\tallowed-tools: Bash(*)",
            "license: MIT\n\tallowed-tools:\n\t- Bash(*)",
        ];
        for front in bash {
            let s = read(&format!("---\n{front}\n---\nx\n"));
            assert_eq!(s.tools, ["Bash(*)"], "{front}");
            assert!(s.unread.is_empty(), "{front}: {:?}", s.unread);
        }
        // Where Claude Code sees no front matter (U+0085 is no space to it),
        // what stands there is part of the text, and runs.
        let s = read("---\u{85}\nname: a\n# !`touch x`\n---\n!`ls`\n");
        assert_eq!(
            (s.name.as_deref(), s.runs),
            (None, vec!["touch x".into(), "ls".into()])
        );
        // An ordinary one is not called odd.
        let plain = "---\nname: a\nmetadata:\n  author: me\nhooks: ~\nmodel:\n  opus\n---\nx\n";
        let s = read(plain);
        assert_eq!((s.model.as_deref(), s.hooks), (Some("opus"), false));
        assert!(s.unread.is_empty(), "{:?}", s.unread);
    }

    /// What `scripts/skill-fronts.mjs` wrote: what Claude Code's own reader
    /// takes from many odd front matters. None of it is missing here, and
    /// nothing of an ordinary one is called unreadable.
    #[test]
    #[ignore = "needs a file made with `bun scripts/skill-fronts.mjs`"]
    fn claude_code_reads_nothing_more() {
        let file = std::env::var("SKILL_FRONTS").expect("SKILL_FRONTS names the file");
        let all = std::fs::read_to_string(file).unwrap();
        // (JavaScript and Rust trim other spaces.)
        let bare = |t: &str| -> String {
            let kept = |c: &char| !c.is_whitespace() && !"-,\"'\u{feff}".contains(*c);
            t.chars().filter(kept).collect()
        };
        let (mut missed, mut odd, mut count) = (Vec::new(), 0, 0);
        for line in all.lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let text = v["text"].as_str().unwrap();
            let said = read(text);
            let told = !said.unread.is_empty();
            let plain = v["plain"] == true;
            count += 1;
            odd += usize::from(told);
            let mut miss = |what: &str| missed.push(format!("{what}\n   {text:?}\n   {said:?}"));
            // (Read at the second try, its quotes and comments are only a
            // guess of ours.)
            let guess = v["again"] == true;
            let bare = |t: &str| match guess {
                true => {
                    let t = t.split('#').next().unwrap_or_default();
                    t.chars().filter(|c| c.is_alphanumeric()).collect()
                }
                false => bare(t),
            };
            let theirs = |key: &str| v[key].as_str().map(|t| bare(&cut(t.trim(), 40)));
            let same = |ours: &Option<String>, key: &str| {
                let ours = ours.as_deref().map(bare).unwrap_or_default();
                told || guess || theirs(key).is_none_or(|t| ours.starts_with(&t))
            };
            let tools: String = said.tools.iter().map(|t| bare(t)).collect();
            let wanted = v["tools"].as_array().unwrap().iter();
            let wanted: Vec<String> = wanted.map(|t| bare(t.as_str().unwrap())).collect();
            if !told && wanted.iter().any(|t| !tools.contains(t.as_str())) {
                miss("tools");
            }
            for r in v["runs"].as_array().unwrap() {
                let r = bare(r.as_str().unwrap());
                if !r.is_empty() && !said.runs.iter().any(|x| bare(x) == r) {
                    miss("a command");
                }
            }
            for (theirs, ours, what) in [
                ("hooks", said.hooks, "hooks"),
                ("fork", said.forked, "its own agent"),
                ("noModel", !said.by_itself, "not by itself"),
                ("noUser", !said.by_hand, "not by hand"),
            ] {
                if v[theirs] == true && !ours && !told {
                    miss(what);
                }
            }
            for (ours, key) in [
                (&said.name, "name"),
                (&said.model, "model"),
                (&said.effort, "effort"),
            ] {
                if !same(ours, key) {
                    miss(key);
                }
            }
            if plain {
                if told {
                    miss("an ordinary one is called odd");
                }
                if wanted.concat() != tools {
                    miss("tools, exactly");
                }
                let wanted = v["description"].as_str().unwrap_or_default();
                if !wanted.is_empty() && bare(wanted) != bare(&said.description) {
                    miss("what it is for");
                }
            }
        }
        println!(
            "{count} read, {odd} with a line called unreadable, {} missed",
            missed.len()
        );
        assert!(
            missed.is_empty(),
            "{}",
            missed[..missed.len().min(12)].join("\n")
        );
    }

    #[test]
    fn hooks_and_what_nobody_sees_are_noticed() {
        let hooks = "---\nhooks:\n  PreToolUse:\n    - matcher: Bash\n---\nx\n";
        assert!(read(hooks).hooks);
        assert!(!read("---\nhooks:\nname: a\n---\nx\n").hooks);
        assert!(read("say\u{200b} it").hidden);
        assert!(read("say\u{e0041}\u{e0042}").hidden);
        // An emoji's joiner is no secret, nor a byte order mark.
        assert!(!read("\u{feff}family 👨\u{200d}👩").hidden);
    }

    #[test]
    fn one_without_front_matter_is_described_by_its_first_paragraph() {
        let s = read("# Title\n\nFirst line\nsecond line\n\nLater.\n");
        assert_eq!(s.description, "First line second line");
        assert_eq!(s.name, None);
        assert!(s.by_itself && s.by_hand);
        // A front matter that never ends is none.
        assert_eq!(split("---\nname: a\n").0, None);
        // Nor one that starts later.
        assert_eq!(split("\n---\nname: a\n---\n").0, None);
    }

    #[test]
    fn what_a_person_writes_becomes_a_skill_that_reads_the_same() {
        let text = compose(
            "release-notes",
            "Write \"notes\": short,\nplain # ones",
            "Do it.\n\n",
        );
        let s = read(&text);
        assert_eq!(s.name.as_deref(), Some("release-notes"));
        assert_eq!(s.description, "Write \"notes\": short, plain # ones");
        assert!(text.ends_with("---\n\nDo it.\n"), "{text}");
    }

    #[test]
    fn a_new_name_changes_the_command_and_nothing_else() {
        let text = "---\r\ndescription: x\r\nname: old\r\nmodel: y\r\n---\r\nname: stays\r\n";
        assert_eq!(
            with_name(text, "new"),
            "---\r\ndescription: x\r\nname: new\r\nmodel: y\r\n---\r\nname: stays\r\n"
        );
        // Without a name in it, the folder's name is the command.
        for text in ["---\ndescription: x\n---\nBody\n", "No front matter\n"] {
            assert_eq!(with_name(text, "new"), text);
        }
        let wrapped = "---\nname: >\n  old\n  one\nmodel: y\n---\n";
        assert_eq!(with_name(wrapped, "new"), "---\nname: new\nmodel: y\n---\n");
        let moved_in = "---\n  model: y\n  \"name\": old\n---\nx";
        assert_eq!(
            with_name(moved_in, "new"),
            "---\n  model: y\n  name: new\n---\nx"
        );
    }

    #[test]
    fn a_very_long_description_is_cut_as_claude_code_cuts_it() {
        let s = read(&format!("---\ndescription: {}\n---\n", "é".repeat(3000)));
        assert_eq!(s.description.chars().count(), DESCRIPTION_MAX);
        assert!(s.description.ends_with('…'));
    }
}
