//! What a `SKILL.md` says: its front matter, read without a YAML library,
//! and what the person should know before they add it (docs/SKILLS.md
//! "What you are shown first").
//!
//! The front matter is the few plain fields Claude Code reads
//! (code.claude.com/docs/en/skills, CLI 2.1.358): texts, lists and, for
//! `hooks`, a map that only counts as there. A field this cannot read is
//! passed over: it says less then, never something wrong.

/// The most of a skill's description Claude Code lists (its default).
pub const DESCRIPTION_MAX: usize = 1536;
/// How many commands or tools a note names.
const ITEMS_MAX: usize = 40;

/// One field of the front matter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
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
}

/// The front matter and the rest of a `SKILL.md`. The front matter starts
/// on the file's first line, as Claude Code has it.
pub fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|l| l.trim_end() == "---") else {
        return (None, text);
    };
    let start = first.len();
    let mut at = start;
    for line in lines {
        if line.trim_end() == "---" {
            return (Some(&text[start..at]), &text[at + line.len()..]);
        }
        at += line.len();
    }
    (None, text)
}

/// A line that begins a field: its key and what follows the colon.
fn key_of(line: &str) -> Option<(&str, &str)> {
    let (key, rest) = line.split_once(':')?;
    let named = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    let ends = rest.is_empty() || rest.starts_with([' ', '\t']);
    (named && ends).then(|| (key, rest.trim()))
}

/// The front matter's fields, in order.
pub fn fields(front: &str) -> Vec<(String, Field)> {
    let lines: Vec<&str> = front.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        let Some((key, rest)) = key_of(line) else {
            continue;
        };
        let from = i;
        while i < lines.len() && belongs(lines[i]) {
            i += 1;
        }
        out.push((key.to_string(), field(rest, &lines[from..i])));
    }
    out
}

/// A line below a field that is part of it.
fn belongs(line: &str) -> bool {
    line.trim().is_empty() || line.starts_with([' ', '\t']) || line == "-" || line.starts_with("- ")
}

fn field(rest: &str, under: &[&str]) -> Field {
    let filled = || under.iter().map(|l| l.trim()).filter(|l| !l.is_empty());
    let mut marks = rest.chars();
    let first = marks.next();
    if matches!(first, Some('|' | '>'))
        && marks.all(|c| matches!(c, '+' | '-') || c.is_ascii_digit())
    {
        return Field::Text(scalar(under, first == Some('>')));
    }
    match first {
        None => match filled().next() {
            None => Field::Text(String::new()),
            Some(l) if l == "-" || l.starts_with("- ") => Field::List(
                filled()
                    .filter_map(|l| l.strip_prefix("- "))
                    .map(value)
                    .collect(),
            ),
            Some(_) => Field::Block,
        },
        Some('[') => {
            let all = std::iter::once(rest)
                .chain(filled())
                .collect::<Vec<_>>()
                .join(" ");
            let inside = all.trim_start_matches('[');
            let inside = inside.rsplit_once(']').map_or(inside, |(i, _)| i);
            Field::List(parts(inside, false))
        }
        Some('{') => Field::Block,
        Some(_) => {
            let all = std::iter::once(rest)
                .chain(filled())
                .collect::<Vec<_>>()
                .join(" ");
            Field::Text(value(&all))
        }
    }
}

/// A `|` or `>` text: its lines without their common indentation.
fn scalar(under: &[&str], folded: bool) -> String {
    let indent = under
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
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

/// One value: a quoted text without its quotes, a plain one without the
/// comment behind it.
fn value(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix('\'') {
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\'' {
                out.push(c);
            } else if chars.peek() == Some(&'\'') {
                out.push('\'');
                chars.next();
            } else {
                break;
            }
        }
        return out;
    }
    if let Some(rest) = raw.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).collect();
                        let c = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                        out.push(c.unwrap_or('\u{fffd}'));
                    }
                    Some(c) => out.push(c),
                    None => break,
                },
                c => out.push(c),
            }
        }
        return out;
    }
    let plain = raw.find(" #").map_or(raw, |i| &raw[..i]);
    plain.trim_end().to_string()
}

/// The parts of a list in one line: at commas — and, with `spaces`, at
/// spaces — but not within quotes or parentheses (`Bash(git add *)`).
fn parts(line: &str, spaces: bool) -> Vec<String> {
    let mut out = vec![String::new()];
    let (mut depth, mut quote) = (0usize, None);
    for c in line.chars() {
        let ends = depth == 0 && quote.is_none() && (c == ',' || (spaces && c.is_whitespace()));
        if ends {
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
    out.iter()
        .map(|p| value(p))
        .filter(|p| !p.is_empty())
        .collect()
}

/// Characters a person does not see and Claude still reads: zero-width and
/// direction marks, and the "tag" letters a hidden text is written with. The
/// joiner of an emoji and a byte order mark at the start are none.
fn has_hidden(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.chars().any(|c| {
        matches!(c,
            '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
            | '\u{e0000}'..='\u{e007f}')
    })
}

/// The commands Claude Code runs as the skill is used: `` !`command` `` at a
/// line's start or behind a space, and fenced blocks opened with ` ```! `.
fn commands(body: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut block: Option<Vec<&str>> = None;
    for line in body.lines() {
        let bare = line.trim_start();
        if let Some(lines) = &mut block {
            if bare.starts_with("```") {
                out.push(lines.join("\n").trim().to_string());
                block = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if let Some(rest) = bare.strip_prefix("```!") {
            block = Some(vec![rest]);
            continue;
        }
        let mut from = 0;
        while let Some(at) = line[from..].find("!`").map(|i| from + i) {
            let rest = &line[at + 2..];
            let starts = line[..at]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace);
            match rest.find('`').filter(|_| starts) {
                Some(end) => {
                    out.push(rest[..end].trim().to_string());
                    from = at + 2 + end + 1;
                }
                None => from = at + 2,
            }
        }
    }
    // One that never closes runs to the end.
    out.extend(block.map(|lines| lines.join("\n").trim().to_string()));
    out.retain(|c| !c.is_empty());
    out.truncate(ITEMS_MAX);
    out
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
    let all = front.map(fields).unwrap_or_default();
    let get = |key: &str| all.iter().rev().find(|(k, _)| k == key).map(|(_, f)| f);
    let word = |key: &str| match get(key) {
        Some(Field::Text(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
        _ => None,
    };
    let is = |key: &str, wanted: &str| word(key).is_some_and(|w| w.eq_ignore_ascii_case(wanted));
    let mut tools = match get("allowed-tools") {
        Some(Field::Text(t)) => parts(t, true),
        Some(Field::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    tools.truncate(ITEMS_MAX);
    let description = word("description").unwrap_or_else(|| first_paragraph(body));
    Said {
        name: word("name").map(|n| cut(&n, 200)),
        description: cut(&description, DESCRIPTION_MAX),
        when: word("when_to_use").map(|w| cut(&w, DESCRIPTION_MAX)),
        by_itself: !is("disable-model-invocation", "true"),
        by_hand: !is("user-invocable", "false"),
        argument_hint: word("argument-hint").map(|h| cut(&h, 200)),
        tools,
        model: word("model").map(|m| cut(&m, 100)),
        effort: word("effort").map(|e| cut(&e, 40)),
        hooks: get("hooks").is_some_and(|h| *h != Field::Text(String::new())),
        forked: is("context", "fork"),
        runs: commands(body),
        hidden: has_hidden(text),
    }
}

/// A `SKILL.md` from what a person wrote in the app.
pub fn compose(name: &str, description: &str, instructions: &str) -> String {
    let one_line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    // A JSON text is a double-quoted YAML one.
    let quoted = serde_json::Value::from(one_line).to_string();
    format!(
        "---\nname: {name}\ndescription: {quoted}\n---\n\n{}\n",
        instructions.trim()
    )
}

/// The text with `name` as the name it is called by, where its front matter
/// gives one: that name, not its folder's, is the command. Else as it is.
pub fn with_name(text: &str, name: &str) -> String {
    let (Some(front), _) = split(text) else {
        return text.to_string();
    };
    let start = text.find(front).unwrap_or(0);
    let mut out = text[..start].to_string();
    let mut dropping = false;
    for line in front.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if key_of(bare).is_some_and(|(k, _)| k == "name") {
            out.push_str(&format!("name: {name}{}", &line[bare.len()..]));
            dropping = true;
        } else if !(dropping && belongs(bare) && !bare.trim().is_empty()) {
            dropping = false;
            out.push_str(line);
        }
    }
    out.push_str(&text[start + front.len()..]);
    out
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
        // A block that never closes still counts.
        assert_eq!(read("```!\nrm -rf x\n").runs, ["rm -rf x"]);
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
    }

    #[test]
    fn a_very_long_description_is_cut_as_claude_code_cuts_it() {
        let s = read(&format!("---\ndescription: {}\n---\n", "é".repeat(3000)));
        assert_eq!(s.description.chars().count(), DESCRIPTION_MAX);
        assert!(s.description.ends_with('…'));
    }
}
