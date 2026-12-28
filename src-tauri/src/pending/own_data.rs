//! What of Mother Claude's own a call says: its data folder (its tokens, its
//! keys, what it lets sessions do without asking) or a folder that holds it.
//! With those a session could answer its own requests and reach the user's
//! other computers, so it is the one thing nobody is spared being asked about
//! ([`super::unasked`]).
//!
//! It is read from the words of the call, as the shell would read them, and more
//! is taken for it than [`super::classify_dangerous`] names dangerous: a file
//! that only bears the name, the folder above. It stops a mistake; a program
//! that hides what it opens is not told by its words, and would not have been
//! asked about in the first place.

use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

use super::danger::{
    app_dir_forms, as_read, command_text, glob_base, glob_base_on, in_own_skills, is_app_data,
    lexical_path, own_skills, own_work, resolve_existing, searches_app_data, texts, uses_own_skill,
    without_own_work, DangerEnv, READ_TOOLS, SHELL_TOOLS, TEXTS_MAX, WRITE_TOOLS,
};
use super::PendingItem;

/// How a command, a path or an address says Mother Claude's name: in its data
/// folder on every system, in its other files (its caches, what starts it at
/// sign-in) and in the name its keys are kept under.
const OUR_NAME: &str = "motherclaude";

/// Whether `item` says anything of it, whatever else it says. What its session
/// is given to use there (its own work, its own skills) is none of it.
pub(super) fn names(item: &PendingItem, env: &DangerEnv) -> bool {
    let Some(input) = item.input.as_ref() else {
        return false;
    };
    let tool = item.tool_name.as_deref().unwrap_or_default();
    let text = |key: &str| input.get(key).and_then(Value::as_str);
    let skills = own_skills(&item.session_id, env);
    let ours = |p: &str| !p.trim().is_empty() && leads_to_ours(p, env);
    if WRITE_TOOLS.contains(&tool) {
        let keys = ["file_path", "notebook_path", "path"];
        return keys.iter().filter_map(|k| text(k)).any(ours);
    }
    if SHELL_TOOLS.contains(&tool) {
        let windows = cfg!(windows);
        return text("command").is_some_and(|c| {
            !uses_own_skill(c, &skills, env, windows) && command_names(c, env, windows)
        });
    }
    if READ_TOOLS.contains(&tool) {
        let paths = [
            text("file_path"),
            text("notebook_path"),
            text("path"),
            // (Grep's is no path.)
            text("pattern").filter(|_| tool == "Glob").map(glob_base),
        ];
        let shown = |p: &&str| !in_own_skills(p, &skills, env);
        let sweeps = matches!(tool, "Grep" | "Glob" | "LS");
        let root = |p: &str| sweeps && searches_app_data(&lexical_path(p, env), env).is_some();
        let named = paths.into_iter().flatten().filter(shown);
        return named.into_iter().any(|p| ours(p) || root(p))
            || (sweeps && text("path").is_none() && root(""));
    }
    // Another tool may do anything with what it is told.
    let mut all = Vec::new();
    texts(input, &mut all);
    let folders = Folders::of(env);
    let path = |t: &str| t.len() <= 4096 && t.contains(['/', '\\']);
    all.len() > TEXTS_MAX
        || all
            .into_iter()
            .any(|t| says_ours(t) || (path(t) && (ours(t) || folders.has(t, env))))
}

/// `raw` is, or leads to, a file of Mother Claude's own.
fn leads_to_ours(raw: &str, env: &DangerEnv) -> bool {
    let lexical = lexical_path(raw, env);
    let resolved = resolve_existing(&lexical);
    let work = own_work(env);
    let named = |c: Component| says_ours(&as_read(&c.as_os_str().to_string_lossy()));
    [lexical, resolved].iter().any(|p| {
        !work.iter().any(|w| p.starts_with(w)) && (is_app_data(p, env) || p.components().any(named))
    })
}

fn says_ours(text: &str) -> bool {
    text.to_ascii_lowercase().contains(OUR_NAME)
}

/// `command` names it, or a folder that holds it (`rm -rf ~/Library`), as far as
/// its words tell.
fn command_names(command: &str, env: &DangerEnv, windows: bool) -> bool {
    let lower = command_text(command, windows);
    let others = without_own_work(&lower, env, windows);
    let whole = |d: &PathBuf| others.contains(&command_text(&d.to_string_lossy(), windows));
    if others.contains(OUR_NAME) || app_dir_forms(env).iter().any(whole) {
        return true;
    }
    let folders = Folders::of(env);
    let mut words = Vec::new();
    let read = read_words(&without_texts(command), windows, true, 0, &mut words);
    let mut before = String::new();
    for w in &words {
        // `cmd /c`: a switch, not the drive Git Bash calls so.
        let cmd = before.trim_end_matches(".exe").ends_with("cmd");
        let switch = windows && cmd && w.text.len() == 2;
        before = w.text.to_ascii_lowercase();
        if !switch && folders.named_by(w, env, windows) {
            return true;
        }
    }
    // A quote that never closes: more is taken for a folder than is one.
    !read && folders.written_in(&others, env)
}

// ─── the folders it is in ──────────────────────────────────────────────────────

/// Mother Claude's data folder and the ones above it, with the folder of it a
/// session works in left out, each by its names as a disk that takes any case
/// reads them.
struct Folders {
    ours: Vec<Vec<String>>,
    work: Vec<Vec<String>>,
    /// The session works above it, in it, or nobody knows where: a plain word
    /// may name one of them.
    near: bool,
}

impl Folders {
    fn of(env: &DangerEnv) -> Folders {
        let ours: Vec<Vec<String>> = app_dir_forms(env).iter().map(|d| names_of(d)).collect();
        let near = env.cwd.as_deref().is_none_or(|cwd| {
            let here = names_of(cwd);
            let near = |d: &Vec<String>| d.starts_with(&here) || here.starts_with(d);
            ours.iter().any(near)
        });
        Folders {
            ours,
            work: own_work(env).iter().map(|d| names_of(d)).collect(),
            near,
        }
    }

    /// `path` is one of them, or in it.
    fn holds(&self, path: &Path) -> bool {
        let path = names_of(path);
        // (Empty: in a session's folder nobody knows.)
        let above = |d: &Vec<String>| !path.is_empty() && d.starts_with(&path);
        let inside = |d: &Vec<String>| path.starts_with(d);
        self.ours.iter().any(|d| above(d) || inside(d)) && !self.work.iter().any(inside)
    }

    /// `raw`, a path of its own, is.
    fn has(&self, raw: &str, env: &DangerEnv) -> bool {
        self.holds(&lexical_path(raw, env))
    }

    /// The word `w` of a command names one of them: as it stands, behind the `=`
    /// of a variable or an option, or as one of a list.
    fn named_by(&self, w: &Word, env: &DangerEnv, windows: bool) -> bool {
        // A lone sign in a text is one (`tr / _`, `3 / 4`, `~ 5 min`), and what
        // begins a comment of some program's code is no folder.
        let sign = matches!(w.text.as_str(), "/" | "~" | "." | "..") && (w.quoted || w.phrase);
        let slashes = w.text.len() > 1 && w.text.bytes().all(|b| b == b'/');
        if sign || slashes || !w.text.contains(|c| !"[]{}".contains(c)) {
            return false;
        }
        let text = written_out(&w.text, env);
        let behind = text.split_once('=').map(|(_, v)| v.to_string());
        let whole = [Some(text.clone()), behind].into_iter().flatten();
        let listed = whole.clone().flat_map(|t| list_of(&t, windows));
        let listed = listed.filter(|p| p.contains(['/', '\\', '~']));
        whole.chain(listed).any(|t| {
            let t = t.trim();
            if t.is_empty() || !(self.near || t.contains(['/', '\\', '~', '.', '*', ':'])) {
                return false;
            }
            let base = match glob_base_on(t, windows) {
                // `/*`: all of it.
                "" if t.starts_with('/') => "/",
                base => base,
            };
            let path = lexical_path(base, env);
            // (Windows has a second, short name for a folder: `LIBRAR~1`.)
            let short = (windows && t.contains('~')).then(|| resolve_existing(&path));
            self.holds(&path) || short.is_some_and(|p| self.holds(&p))
        })
    }

    /// The text `lower` has one of them below the home folder written in it,
    /// whatever stands around it.
    fn written_in(&self, lower: &str, env: &DangerEnv) -> bool {
        let Some(home) = env.home.as_deref().map(names_of) else {
            return false;
        };
        self.ours
            .iter()
            .filter_map(|d| d.strip_prefix(&home[..]))
            .any(|below| {
                (1..=below.len()).any(|n| {
                    let path = below[..n].join("/");
                    let escaped = path.replace(' ', "\\ ");
                    [path, escaped]
                        .iter()
                        .any(|p| lower.contains(&format!("/{p}")))
                })
            })
    }
}

/// What a word lists (`~/a:~/b`, `a,b`). On Windows the `:` behind a drive's
/// letter is its path's: `C:\a:/b` lists two.
fn list_of(word: &str, windows: bool) -> Vec<String> {
    let mut listed = Vec::new();
    for item in word.split(',') {
        let mut parts = item.split(':').peekable();
        while let Some(part) = parts.next() {
            let drive = windows && part.len() == 1 && part.as_bytes()[0].is_ascii_alphabetic();
            let path = parts.next_if(|next| drive && next.starts_with(['/', '\\']));
            listed.push(match path {
                Some(path) => format!("{part}:{path}"),
                None => part.to_string(),
            });
        }
    }
    listed
}

/// The names a path is made of, as a disk that takes any case reads them.
fn names_of(path: &Path) -> Vec<String> {
    let read = |c: Component| as_read(&c.as_os_str().to_string_lossy());
    path.components().map(read).collect()
}

/// `word` with what names the home folder in it, the session's own, or one in
/// which Mother Claude's data may lie, written out: `$HOME`, `${HOME:?}`, `~me`,
/// `$env:APPDATA`, `%APPDATA%`.
fn written_out(word: &str, env: &DangerEnv) -> String {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| {
        let names = "HOME|USERPROFILE|APPDATA|LOCALAPPDATA|XDG_DATA_HOME|XDG_CONFIG_HOME|PWD";
        let forms = [
            format!(r"\$\{{(?:env:)?({names})\b[^}}]*\}}"),
            format!(r"\$(?:env:)?({names})\b"),
            format!("%({names})%"),
            // (`~me`. Another one's is no more a session's to touch.)
            r"^~[a-z_][\w.-]*".to_string(),
        ];
        Regex::new(&format!("(?i){}", forms.join("|"))).expect("a pattern of our own")
    });
    let text = |p: Option<&Path>, else_: &str| {
        p.map_or_else(|| else_.to_string(), |p| p.to_string_lossy().into_owned())
    };
    let home = text(env.home.as_deref(), "~");
    let to = |found: &Captures| {
        let name = found.iter().skip(1).flatten().next();
        let name = name.map(|n| n.as_str().to_ascii_uppercase());
        let below = match name.as_deref() {
            Some("PWD") => return text(env.cwd.as_deref(), "."),
            Some("APPDATA") => "/AppData/Roaming",
            Some("LOCALAPPDATA") => "/AppData/Local",
            Some("XDG_DATA_HOME") => "/.local/share",
            Some("XDG_CONFIG_HOME") => "/.config",
            _ => "",
        };
        format!("{home}{below}")
    };
    NAMED.replace_all(word, to).into_owned()
}

// ─── a command's words ─────────────────────────────────────────────────────────

/// A word of a command, its quotes taken off.
#[derive(Debug, PartialEq, Eq)]
struct Word {
    text: String,
    /// All of it stood in quotes.
    quoted: bool,
    /// Of a text in quotes that nothing says is run: a message, a pattern.
    phrase: bool,
}

/// The most scripts within a script that are looked into.
const DEPTH: u8 = 3;

/// Reads the words of `command` as a shell does — quotes joined to what they stand
/// at, a comment left out — into `out`, and the ones of each script in it: `$(…)`,
/// backticks, what `-c` or `eval` is given (`runs`), and any other text in quotes as
/// a phrase. A `\` is part of a path on Windows (`windows`), but before a space.
/// Whether every quote closes.
fn read_words(command: &str, windows: bool, runs: bool, depth: u8, out: &mut Vec<Word>) -> bool {
    let c: Vec<char> = command.chars().collect();
    let mut closed = true;
    let mut i = 0;
    // The word being read, and how much of it stood in quotes.
    let (mut word, mut bare, mut quotes) = (String::new(), 0, 0);
    let mut scripts: Vec<String> = Vec::new();
    let end = |word: &mut String, bare: &mut usize, quotes: &mut usize, out: &mut Vec<Word>| {
        if *quotes == 0 && word.is_empty() {
            return true;
        }
        let (text, quoted) = (std::mem::take(word), *quotes > 0 && *bare == 0);
        let script = quoted && text.contains(char::is_whitespace);
        let given = out.last().map(|w| w.text.to_ascii_lowercase());
        (*bare, *quotes) = (0, 0);
        let inner = text.clone();
        out.push(Word {
            text,
            quoted,
            phrase: !runs,
        });
        if !script || depth >= DEPTH {
            return true;
        }
        // (`-c`, `-lc`, PowerShell's `-Command`.)
        let told = given.is_some_and(|g| {
            g == "eval" || g == "-command" || (g.starts_with('-') && g.ends_with('c'))
        });
        read_words(&inner, windows, told, depth + 1, out)
    };
    // The end of `$(…)` from the `(` at `at`.
    let matching = |at: usize| {
        let mut open = 0usize;
        c[at..].iter().position(|ch| {
            match ch {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            open == 0
        })
    };
    let mut quote = None::<char>;
    while i < c.len() {
        let next = c.get(i + 1).copied();
        match (quote, c[i]) {
            // What a shell fills in: its script is read by itself, and stands as
            // something nobody knows.
            (None | Some('"'), '$') if next == Some('(') => {
                let Some(n) = matching(i + 1) else {
                    closed = false;
                    i += 2;
                    continue;
                };
                scripts.push(c[i + 2..i + 1 + n].iter().collect());
                word.push('$');
                i += n + 2;
                continue;
            }
            (None | Some('"'), '`') if !windows => {
                let Some(n) = c[i + 1..].iter().position(|ch| *ch == '`') else {
                    closed = false;
                    i += 1;
                    continue;
                };
                scripts.push(c[i + 1..i + 1 + n].iter().collect());
                word.push('$');
                i += n + 2;
                continue;
            }
            (Some(q), ch) if ch == q => quote = None,
            (Some('"'), '\\') if !windows && next.is_some_and(|n| "\"\\$`".contains(n)) => {
                word.push(c[i + 1]);
                i += 1;
            }
            (Some(_), ch) => word.push(ch),
            (None, '\'' | '"') => {
                quote = Some(c[i]);
                quotes += 1;
            }
            (None, '\\') if !windows || next.is_some_and(char::is_whitespace) => {
                // (At a line's end it only joins the next one.)
                if next != Some('\n') {
                    word.extend(next);
                    bare += 1;
                }
                i += 1;
            }
            (None, '#') if word.is_empty() && quotes == 0 => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            (None, ch) if ch.is_whitespace() || ";|&<>()".contains(ch) => {
                closed &= end(&mut word, &mut bare, &mut quotes, out);
            }
            (None, ch) => {
                word.push(ch);
                bare += 1;
            }
        }
        i += 1;
    }
    closed &= quote.is_none();
    closed &= end(&mut word, &mut bare, &mut quotes, out);
    for s in scripts {
        closed &= depth >= DEPTH || read_words(&s, windows, runs, depth + 1, out);
    }
    closed
}

/// The shells, and what runs one.
const SHELLS: [&str; 9] = [
    "sh", "bash", "zsh", "dash", "ksh", "fish", "ssh", "eval", "source",
];

/// `command` without the texts it only writes down: the words of what `cat` or
/// `tee` is given as a here-document name no folder — unless a shell fills them in,
/// or runs something in the same command. Of another program's code, `a / b` and
/// `~x` are its operators.
fn without_texts(command: &str) -> String {
    static START: LazyLock<Regex> = LazyLock::new(|| {
        // (Not `<<<`.)
        Regex::new(r#"(?:^|[^<])(<<-?\s*(?:'(\w+)'|"(\w+)"|(\w+)))"#).expect("a pattern of our own")
    });
    let shell = |text: &str| {
        let words = text.split(|c: char| c.is_whitespace() || ";|&(){}".contains(c));
        let mut names = words.map(|w| w.rsplit('/').next().unwrap_or(w));
        names.any(|w| SHELLS.contains(&w))
    };
    let mut out = String::new();
    let mut texts = String::new();
    let mut lines = command.lines();
    while let Some(line) = lines.next() {
        out.push_str(line);
        out.push('\n');
        let Some(found) = START.captures(line) else {
            continue;
        };
        let start = found.get(1).map_or(0, |all| all.start());
        let quoted = found.get(4).is_none();
        let end = found.iter().skip(2).flatten().next();
        let end = end.map_or("", |e| e.as_str());
        let last = line[..start].rsplit([';', '|', '&', '(', '{']).next();
        let last = last.unwrap_or_default();
        // (`X=1 cat`: the first that sets nothing.)
        let program = last.split_whitespace().find(|w| !w.contains('='));
        let ends = |l: &&str| l.trim_start_matches('\t') != end;
        let text: Vec<&str> = lines.by_ref().take_while(ends).collect();
        let filled = !quoted && text.iter().any(|l| l.contains("$(") || l.contains('`'));
        if shell(last) || line.contains('|') || filled {
            text.iter().for_each(|l| out.extend([*l, "\n"]));
        } else if matches!(program, Some("cat" | "tee")) {
            text.iter().for_each(|l| texts.extend([*l, "\n"]));
        } else {
            let code = text.iter().flat_map(|l| l.split_whitespace());
            let code = code.filter(|w| !["/", "~"].contains(w));
            code.for_each(|w| out.extend([w, " "]));
            out.push('\n');
        }
    }
    if shell(&out) {
        out.push_str(&texts);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(command: &str, windows: bool) -> Vec<String> {
        let mut out = Vec::new();
        assert!(read_words(command, windows, true, 0, &mut out), "{command}");
        out.into_iter().map(|w| w.text).collect()
    }

    /// Words as the shell makes them: what a quote stands at belongs to it, and an
    /// operator ends one, but not within quotes.
    #[test]
    fn a_commands_words_are_read_as_the_shell_reads_them() {
        for (command, are) in [
            (r#"rm -rf "$DIR"/*"#, vec!["rm", "-rf", "$DIR/*"]),
            (
                r#"rm -rf "$(pwd)"/x;ls"#,
                vec!["rm", "-rf", "$/x", "ls", "pwd"],
            ),
            (
                r"rm -rf ~/Library/Application\ Support; mkdir x",
                vec!["rm", "-rf", "~/Library/Application Support", "mkdir", "x"],
            ),
            (r#"D="$HOME/a b" # don't"#, vec!["D=$HOME/a b"]),
            ("tr '/' '-' <a>b", vec!["tr", "/", "-", "a", "b"]),
            ("a#b `rm x` 2>&1", vec!["a#b", "$", "2", "1", "rm", "x"]),
            (
                r#"echo "a \"b\" \$c" ''"#,
                vec!["echo", r#"a "b" $c"#, "a", "b", "$c", ""],
            ),
        ] {
            assert_eq!(words(command, false), are, "{command}");
        }
        let there = words(r#"rm C:\a\b "$env:X\y z""#, true);
        assert_eq!(there[..3], ["rm", r"C:\a\b", r"$env:X\y z"]);
        let mut out = Vec::new();
        assert!(!read_words("echo 'a", false, true, 0, &mut out));
        assert!(!read_words("echo $(a", false, true, 0, &mut out));
    }

    /// What a word lists is told from the drive its paths begin with.
    #[test]
    fn a_list_is_told_from_a_drive() {
        for (word, windows, are) in [
            ("~/a:/b:ro", false, vec!["~/a", "/b", "ro"]),
            ("a,b/c", false, vec!["a", "b/c"]),
            ("c:/a", false, vec!["c", "/a"]),
            ("~/a:/b", true, vec!["~/a", "/b"]),
            (r"C:\a:/b", true, vec![r"C:\a", "/b"]),
            (
                r"C:\a,d:/b:C:/x:ro",
                true,
                vec![r"C:\a", "d:/b", "C:/x", "ro"],
            ),
            ("x:~/a", true, vec!["x", "~/a"]),
        ] {
            assert_eq!(list_of(word, windows), are, "{word}");
        }
    }

    /// A text in quotes is a phrase, unless something says it is run.
    #[test]
    fn a_script_within_a_command_is_told_from_a_phrase() {
        let phrase = |command: &str, word: &str| {
            let mut out = Vec::new();
            assert!(read_words(command, false, true, 0, &mut out));
            let found = out.iter().rfind(|w| w.text == word);
            found.unwrap_or_else(|| panic!("{command}: {out:?}")).phrase
        };
        assert!(phrase("git commit -m 'a / b'", "/"));
        assert!(!phrase("bash -c 'rm -rf /'", "/"));
        assert!(!phrase("zsh -lc \"cd / && ls\"", "/"));
        assert!(!phrase("eval 'rm -rf /'", "/"));
        assert!(!phrase("echo \"$(rm -rf /)\"", "/"));
        assert!(phrase("echo 'it is $(rm -rf /)' now", "/"));
    }

    /// What a command only writes down is left out, what it runs is not.
    #[test]
    fn a_text_is_told_from_a_script() {
        for (command, kept) in [
            ("cat > a <<'EOF'\nx / y\nEOF\nls", false),
            ("X=1 tee a <<EOF\nx / y\nEOF", false),
            ("cat > a <<EOF\n$(x) / y\nEOF", true),
            ("cat > a <<'EOF' | sort\nx / y\nEOF", true),
            ("cat > a.sh <<'EOF'\nx / y\nEOF\nbash a.sh", true),
            ("cat > a.sh <<'EOF'\nx / y\nEOF\nsource a.sh", true),
            ("timeout 60 bash <<'EOF'\nx / y\nEOF", true),
            ("X=1 /bin/sh <<'EOF'\nx / y\nEOF", true),
            ("python3 - <<'EOF'\nx / y\nEOF", false),
            ("cat > a <<< hello\nx / y", true),
        ] {
            let read = without_texts(command);
            let has = read.split_whitespace().any(|w| w == "/");
            assert_eq!(has, kept, "{command}: {read}");
        }
        assert!(without_texts("python3 - <<'EOF'\nx = a\nEOF\nls").contains("x = a"));
    }
}
