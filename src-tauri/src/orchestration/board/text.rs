//! Text as the board keeps and says it.

/// The last `max` characters of `s`, cleaned as the board keeps text
/// ([`clean`] keeps the first ones).
pub(super) fn tail_of(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let kept = kept.trim();
    let n = kept.chars().count();
    kept.chars().skip(n.saturating_sub(max)).collect()
}

/// `note` after a space ("within 30 min", "by desktop"), or nothing.
pub(super) fn spaced(note: &Option<String>) -> String {
    note.as_deref().map(|n| format!(" {n}")).unwrap_or_default()
}

/// Tasks as the board's texts name them: "task 3", "tasks 3, 4".
pub fn tasks_named(ids: &[u64]) -> String {
    let list: Vec<String> = ids.iter().map(u64::to_string).collect();
    match list.as_slice() {
        [one] => format!("task {one}"),
        _ => format!("tasks {}", list.join(", ")),
    }
}

/// Goals as the board's texts name them: "goal 3", "goals 3, 4".
pub fn goals_named(ids: &[u64]) -> String {
    let list: Vec<String> = ids.iter().map(u64::to_string).collect();
    match list.as_slice() {
        [one] => format!("goal {one}"),
        _ => format!("goals {}", list.join(", ")),
    }
}

/// "it" for one, "them" for more.
pub fn it_them(n: usize) -> &'static str {
    if n == 1 {
        "it"
    } else {
        "them"
    }
}

/// How many times, in words: "once", "twice", "3 times".
pub fn times(n: u8) -> String {
    match n {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// A commit as a line names it: its first 12 characters.
pub fn short_commit(commit: &str) -> &str {
    &commit[..12.min(commit.len())]
}

/// `text` with every `[Mother Claude` opened up (`[ Mother Claude`): only
/// Mother Claude's own first line of a message carries its mark, so what a
/// role writes cannot pass for a notice, an assignment or the user's word.
pub fn unmarked(text: &str) -> String {
    const MARK: &str = "[mother claude";
    let lower = text.to_ascii_lowercase();
    if !lower.contains(MARK) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < text.len() {
        if lower[i..].starts_with(MARK) {
            out.push_str("[ ");
            i += 1;
        } else {
            let ch = text[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8().max(1);
        }
    }
    out
}

/// Text as the board keeps it: control characters out (line breaks and
/// tabs stay), trimmed, at most `max` characters.
pub fn clean(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    kept.trim().chars().take(max).collect()
}

pub(super) fn clean_list(items: &[String], max_items: usize, max_len: usize) -> Vec<String> {
    items
        .iter()
        .map(|s| clean(s, max_len))
        .filter(|s| !s.is_empty())
        .take(max_items)
        .collect()
}

/// The first eight characters of a session id.
pub fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}
