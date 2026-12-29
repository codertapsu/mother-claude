//! Text as the board keeps and says it.

use super::BoardError;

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
/// tabs stay), trimmed, at most `max` characters, the last a "…" where it is
/// cut. Only what Mother Claude puts together itself is ever cut: what a role
/// or a person wrote [`fits`] first.
pub fn clean(s: &str, max: usize) -> String {
    let kept: String = s
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .collect();
    let kept = kept.trim();
    if kept.chars().count() <= max {
        return kept.to_string();
    }
    let cut: String = kept.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", cut.trim_end())
}

/// Refuses a text longer than the board keeps, by its name (`what`, as a
/// sentence begins), rather than drop its end unsaid: whoever builds on half a
/// finding does not know that it is half.
pub fn fits(what: &str, s: &str, max: usize) -> Result<(), BoardError> {
    let n = clean(s, usize::MAX).chars().count();
    if n <= max {
        return Ok(());
    }
    Err(BoardError::Invalid(format!(
        "{what} is {n} characters: at most {max}. Nothing was saved. Say it shorter, split it, \
         or name a file its reader has for the rest."
    )))
}

/// [`fits`], for each of a list (`one`: what an item is called), which has at
/// most `most`.
pub(super) fn all_fit(
    one: &str,
    items: &[String],
    most: usize,
    max: usize,
) -> Result<(), BoardError> {
    let n = items.iter().filter(|s| !s.trim().is_empty()).count();
    if n > most {
        return Err(BoardError::Invalid(format!(
            "{one}: {n} are given, and the board keeps {most}. Nothing was saved. Give the ones \
             that matter most, or put several in one."
        )));
    }
    let mut each = items.iter().enumerate();
    each.try_for_each(|(i, s)| fits(&format!("{one} {}", i + 1), s, max))
}

/// `text` on one line, and whether it was longer than `max` characters: then
/// it is its beginning, with a "…".
pub fn one_line(text: &str, max: usize) -> (String, bool) {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return (one, false);
    }
    let cut: String = one.chars().take(max).collect();
    (format!("{}…", cut.trim_end()), true)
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
