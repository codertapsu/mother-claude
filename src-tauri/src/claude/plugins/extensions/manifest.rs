//! A desktop extension's `manifest.json` (the MCPB format, versions 0.1 to
//! 0.4, `dxt_version` before 0.2), and the plugin of Claude Code it becomes
//! (docs/PLUGINS.md "How an extension becomes a plugin").
//!
//! The Claude app starts an extension's program with the settings filled in.
//! Claude Code starts a plugin's, so the same line is written into a
//! `plugin.json`, with what the two do differently made good:
//!
//! * the program runs in the session's folder there (a plugin's `cwd` is not
//!   heeded, CLI 2.1.358): a path relative to the extension is written whole,
//!   and `uv` is told its folder;
//! * a setting nobody filled in is left out, with the option before it — an
//!   empty text in its place would be taken for a value;
//! * a secret never stands in the file: it is a `userConfig` of the plugin,
//!   which Claude Code keeps in its own store and fills in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// The system a program is started on, as manifests call them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub fn here() -> Self {
        if cfg!(windows) {
            System::Windows
        } else if cfg!(target_os = "macos") {
            System::Mac
        } else {
            System::Linux
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            System::Mac => "darwin",
            System::Windows => "win32",
            System::Linux => "linux",
        }
    }

    pub fn label(id: &str) -> &str {
        match id {
            "darwin" => "macOS",
            "win32" => "Windows",
            "linux" => "Linux",
            other => other,
        }
    }
}

/// Why an extension of `platforms` (none: it does not say) does not run on
/// `system`.
pub fn not_for(platforms: &[String], system: System) -> Option<String> {
    if platforms.is_empty() || platforms.iter().any(|p| p == system.id()) {
        return None;
    }
    let names: Vec<&str> = platforms.iter().map(|p| System::label(p)).collect();
    Some(format!("It is made for {} only.", names.join(" and ")))
}

/// The person's folders a manifest may name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    pub home: String,
    pub desktop: String,
    pub documents: String,
    pub downloads: String,
}

impl Folders {
    pub fn below(home: &Path) -> Self {
        let at = |name: &str| home.join(name).to_string_lossy().into_owned();
        Self {
            home: home.to_string_lossy().into_owned(),
            desktop: at("Desktop"),
            documents: at("Documents"),
            downloads: at("Downloads"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub title: String,
    pub version: String,
    pub description: String,
    pub publisher: Option<String>,
    pub homepage: Option<String>,
    /// `node`, `python`, `uv` or `binary`.
    pub kind: String,
    /// The program's own file, relative to the extension.
    pub entry: String,
    pub starts: Starts,
    /// What is different on a system.
    pub on: BTreeMap<String, Starts>,
    pub settings: Vec<Setting>,
    pub tools: Vec<Tool>,
    pub platforms: Vec<String>,
    /// The versions of Node.js and Python it asks for (`>=20.0.0`).
    pub runtimes: BTreeMap<String, String>,
}

/// How a program is started, before anything is filled in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Starts {
    pub command: Option<String>,
    pub args: Option<Vec<String>>,
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tool {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    #[default]
    Text,
    Number,
    Switch,
    File,
    Folder,
}

/// Something the person is asked for.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub key: String,
    pub kind: SettingKind,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub required: bool,
    /// It goes into Claude Code's own store, never into a file here.
    pub secret: bool,
    /// Several of them.
    pub multiple: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

impl Eq for Setting {}

// ─────────────────────────────── reading ───────────────────────────────

fn text(v: &Value, key: &str, max: usize) -> Option<String> {
    let t: String = v.get(key)?.as_str()?.chars().take(max).collect();
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn line(v: &Value, key: &str, max: usize) -> Option<String> {
    let t = text(v, key, max)?;
    Some(t.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// A manifest. `Err`: why it is none this app can run.
pub fn parse(bytes: &[u8]) -> Result<Manifest, String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("Its manifest.json could not be read: {e}."))?;
    let name = line(&v, "name", 200).ok_or("Its manifest.json names no extension.")?;
    let server = v
        .get("server")
        .filter(|s| s.is_object())
        .ok_or("Its manifest.json names no program.")?;
    let config = server.get("mcp_config").cloned().unwrap_or_default();
    let starts = starts(&config)?;
    let mut on = BTreeMap::new();
    let overrides = config.get("platform_overrides");
    for (system, o) in overrides.and_then(Value::as_object).into_iter().flatten() {
        on.insert(system.clone(), self::starts(o)?);
    }
    let kind = line(server, "type", 40).unwrap_or_default();
    let entry = text(server, "entry_point", 500).unwrap_or_default();
    if starts.command.is_none() && on.is_empty() && (kind != "uv" || entry.is_empty()) {
        return Err("Its manifest.json does not say how to start it.".into());
    }
    let compatible = v.get("compatibility").cloned().unwrap_or_default();
    let platforms = compatible.get("platforms").and_then(Value::as_array);
    let runtimes = compatible.get("runtimes").and_then(Value::as_object);
    let author = v.get("author").cloned().unwrap_or_default();
    Ok(Manifest {
        title: line(&v, "display_name", 120).unwrap_or_else(|| name.chars().take(120).collect()),
        name,
        version: line(&v, "version", 60).unwrap_or_default(),
        description: text(&v, "description", 2000).unwrap_or_default(),
        publisher: line(&author, "name", 120),
        homepage: v
            .get("homepage")
            .and_then(Value::as_str)
            .and_then(super::super::directory::https),
        kind,
        entry,
        starts,
        on,
        settings: settings(v.get("user_config"))?,
        tools: v
            .get("tools")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .take(500)
            .filter_map(|t| {
                Some(Tool {
                    name: line(t, "name", 200)?,
                    description: line(t, "description", 400).unwrap_or_default(),
                })
            })
            .collect(),
        platforms: platforms
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        runtimes: runtimes
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect(),
    })
}

fn starts(v: &Value) -> Result<Starts, String> {
    let odd = || "Its manifest.json does not say how to start it in a way this app knows.";
    let args = match v.get("args") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) => Some(
            a.iter()
                .map(|x| match x {
                    Value::String(s) => Ok(s.clone()),
                    Value::Number(n) => Ok(n.to_string()),
                    Value::Bool(b) => Ok(b.to_string()),
                    _ => Err(odd()),
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Some(_) => return Err(odd().into()),
    };
    let mut env = BTreeMap::new();
    for (k, x) in v
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let named = !k.is_empty()
            && !k.starts_with(|c: char| c.is_ascii_digit())
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let value = match x {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            Value::Null => continue,
            _ => return Err(odd().into()),
        };
        if !named {
            return Err(odd().into());
        }
        env.insert(k.clone(), value);
    }
    Ok(Starts {
        command: text(v, "command", 1000),
        args,
        env,
    })
}

/// A setting whose name says it is a secret, though its manifest does not.
fn names_a_secret(key: &str) -> bool {
    let k = key.to_ascii_lowercase().replace(['-', '.'], "_");
    let ends = ["api_key", "apikey", "token", "secret", "password", "passwd"];
    ends.iter().any(|e| k.ends_with(e))
}

fn settings(v: Option<&Value>) -> Result<Vec<Setting>, String> {
    let mut out: Vec<Setting> = Vec::new();
    for (key, s) in v.and_then(Value::as_object).into_iter().flatten() {
        if out.len() >= 100 || key.len() > 200 || key.contains(['}', '$']) {
            return Err("Its manifest.json asks for settings this app does not know.".into());
        }
        let kind = match s.get("type").and_then(Value::as_str) {
            Some("number") => SettingKind::Number,
            Some("boolean") => SettingKind::Switch,
            Some("file") => SettingKind::File,
            Some("directory") => SettingKind::Folder,
            _ => SettingKind::Text,
        };
        let yes = |k: &str| s.get(k).and_then(Value::as_bool) == Some(true);
        let (multiple, sensitive) = (yes("multiple"), yes("sensitive"));
        if multiple && sensitive {
            return Err(
                "It asks for a list of secrets, which Claude Code has no place to keep.".into(),
            );
        }
        let secret = match kind {
            SettingKind::Text => !multiple && (sensitive || names_a_secret(key)),
            SettingKind::Number => sensitive,
            _ => false,
        };
        out.push(Setting {
            key: key.clone(),
            kind,
            title: line(s, "title", 200).unwrap_or_else(|| key.clone()),
            description: line(s, "description", 1000).unwrap_or_default(),
            required: yes("required"),
            secret,
            multiple,
            default: s
                .get("default")
                .filter(|d| !d.is_null() && **d != json!("") && **d != json!([]))
                .cloned(),
            min: s.get("min").and_then(Value::as_f64),
            max: s.get("max").and_then(Value::as_f64),
        });
    }
    let mut names = BTreeSet::new();
    let secrets = out.iter().filter(|s| s.secret);
    if !secrets
        .map(|s| option_name(&s.key))
        .all(|n| names.insert(n))
    {
        return Err("Its manifest.json gives two of its settings one name.".into());
    }
    Ok(out)
}

// ─────────────────────────────── what the person gives ───────────────────────────────

/// A value of a setting, checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Given {
    One(String),
    Many(Vec<String>),
}

/// The settings the person filled in: plain ones, and secrets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answers {
    pub plain: BTreeMap<String, Given>,
    /// The secrets given now.
    pub secrets: BTreeMap<String, String>,
    /// The secrets Claude Code has: given now, or before.
    pub kept: BTreeSet<String>,
}

/// Longest text a setting takes.
const VALUE_MAX: usize = 8000;

fn one(s: &Setting, v: &Value) -> Result<Option<String>, String> {
    let bad = |why: &str| Err(format!("{}: {why}", s.title));
    let t = match v {
        Value::Null => return Ok(None),
        Value::String(t) => t.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return bad("this is not a value for it."),
    };
    if t.is_empty() {
        return Ok(None);
    }
    if t.len() > VALUE_MAX || t.chars().any(char::is_control) {
        return bad("one line of text, please.");
    }
    if t.contains("${") {
        return bad("${ has a meaning of its own for Claude Code and cannot be part of it.");
    }
    match s.kind {
        SettingKind::Number => {
            let n: f64 = match t.parse::<f64>() {
                Ok(n) if n.is_finite() => n,
                _ => return bad("a number, please."),
            };
            if s.min.is_some_and(|m| n < m) || s.max.is_some_and(|m| n > m) {
                let edge = |e: Option<f64>| e.map_or("…".to_string(), |e| e.to_string());
                return bad(&format!("from {} to {}.", edge(s.min), edge(s.max)));
            }
        }
        SettingKind::Switch if t != "true" && t != "false" => return bad("on or off, please."),
        _ => {}
    }
    Ok(Some(t))
}

/// What the person gave for `settings`, checked; `had`: the secrets Claude
/// Code has already, each used on. (It has no way to delete one alone: they go
/// when the plugin is uninstalled.) `Err`: what is missing or wrong.
pub fn answers(
    settings: &[Setting],
    given: &Map<String, Value>,
    had: &BTreeSet<String>,
) -> Result<Answers, String> {
    let mut out = Answers::default();
    for s in settings {
        let v = given.get(&s.key).unwrap_or(&Value::Null);
        if s.secret {
            if let Some(t) = one(s, v)? {
                out.secrets.insert(s.key.clone(), t);
            }
            if out.secrets.contains_key(&s.key) || had.contains(&s.key) {
                out.kept.insert(s.key.clone());
            } else if s.required && s.default.is_none() {
                return Err(format!("{} is missing.", s.title));
            }
            continue;
        }
        let value = if s.multiple {
            let several: Vec<Value> = match v {
                Value::Array(a) => a.clone(),
                Value::Null => Vec::new(),
                other => vec![other.clone()],
            };
            let several = several
                .iter()
                .map(|v| one(s, v))
                .collect::<Result<Vec<_>, _>>()?;
            let several: Vec<String> = several.into_iter().flatten().collect();
            (!several.is_empty()).then_some(Given::Many(several))
        } else {
            one(s, v)?.map(Given::One)
        };
        match value {
            Some(v) => {
                out.plain.insert(s.key.clone(), v);
            }
            // One nobody touched is off, as it looks.
            None if s.required && s.default.is_none() && s.kind == SettingKind::Switch => {
                let off = Given::One("false".into());
                out.plain.insert(s.key.clone(), off);
            }
            None if s.required && s.default.is_none() => {
                return Err(format!("{} is missing.", s.title));
            }
            None => {}
        }
    }
    Ok(out)
}

// ─────────────────────────────── the plugin ───────────────────────────────

/// Where the extension's files are in the plugin, as `plugin.json` says it.
pub(super) const BUNDLE: &str = "${CLAUDE_PLUGIN_ROOT}/bundle";
/// The one server of the plugin: its tools are
/// `mcp__plugin_<name>_server__<tool>`.
pub const SERVER: &str = "server";

/// The program and what it gets, as Claude Code is told.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// What stands for a setting where it is filled in.
enum Filled {
    /// Whole, with everything it named.
    Text(String),
    /// It is one setting that nobody filled in.
    Nothing,
    /// It is one setting with several values.
    Several(Vec<String>),
}

struct Filling<'a> {
    answers: &'a Answers,
    settings: &'a [Setting],
    folders: &'a Folders,
    system: System,
    /// What stands for the extension's own folder.
    bundle: &'a str,
}

/// The name a secret has among the plugin's settings: Claude Code takes
/// letters, digits and `_`.
pub fn option_name(key: &str) -> String {
    let mut out: String = key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if !out.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.insert_str(0, "s_");
    }
    out
}

impl Filling<'_> {
    /// A default may name a folder (`${HOME}/Documents`).
    fn default_of(&self, s: &Setting) -> Result<Option<Given>, String> {
        let Some(d) = &s.default else {
            return Ok(None);
        };
        let plain = |v: &Value| -> Result<String, String> {
            let t = match v {
                Value::String(t) => t.clone(),
                other => other.to_string(),
            };
            self.names(&t, false)
        };
        Ok(Some(match d {
            Value::Array(a) => Given::Many(a.iter().map(plain).collect::<Result<_, _>>()?),
            other => Given::One(plain(other)?),
        }))
    }

    fn value(&self, key: &str) -> Result<Option<Given>, String> {
        let s = self.settings.iter().find(|s| s.key == key);
        let s =
            s.ok_or_else(|| format!("Its manifest.json uses a setting ({key}) it does not name."))?;
        if s.secret && self.answers.kept.contains(key) {
            let named = format!("${{user_config.{}}}", option_name(key));
            return Ok(Some(Given::One(named)));
        }
        match self.answers.plain.get(key) {
            Some(g) => Ok(Some(g.clone())),
            None => self.default_of(s),
        }
    }

    /// Everything `${…}` in `t` but the person's settings (with `settings`,
    /// those too, nothing where one is not filled in).
    fn names(&self, t: &str, settings: bool) -> Result<String, String> {
        let (mut out, mut rest) = (String::new(), t);
        while let Some(at) = rest.find("${") {
            out.push_str(&rest[..at]);
            let Some(end) = rest[at..].find('}').map(|e| at + e) else {
                out.push_str(&rest[at..]);
                return Ok(out);
            };
            let name = &rest[at + 2..end];
            let slash = if self.system == System::Windows {
                "\\"
            } else {
                "/"
            };
            match name {
                "__dirname" => out.push_str(self.bundle),
                "HOME" => out.push_str(&self.folders.home),
                "DESKTOP" => out.push_str(&self.folders.desktop),
                "DOCUMENTS" => out.push_str(&self.folders.documents),
                "DOWNLOADS" => out.push_str(&self.folders.downloads),
                "/" | "pathSeparator" => out.push_str(slash),
                _ => match name.strip_prefix("user_config.").filter(|_| settings) {
                    Some(key) => match self.value(key)? {
                        Some(Given::One(v)) => out.push_str(&v),
                        Some(Given::Many(v)) => out.push_str(&v.join(",")),
                        None => {}
                    },
                    None => {
                        return Err(format!(
                            "It uses ${{{name}}}, which only the Claude app knows."
                        ))
                    }
                },
            }
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    /// The setting `t` is, when it is that and nothing else.
    fn alone(t: &str) -> Option<&str> {
        let key = t.strip_prefix("${user_config.")?.strip_suffix('}')?;
        (!key.contains(['}', '$'])).then_some(key)
    }

    fn fill(&self, t: &str) -> Result<Filled, String> {
        // `--key=${user_config.key}` without that key is no option at all.
        let (option, value) = match t.split_once('=') {
            Some((o, v)) if o.starts_with('-') && !o.contains("${") => (Some(o), v),
            _ => (None, t),
        };
        if let Some(key) = Self::alone(value) {
            return Ok(match (self.value(key)?, option) {
                (None, _) => Filled::Nothing,
                (Some(Given::One(v)), None) => Filled::Text(v),
                (Some(Given::One(v)), Some(o)) => Filled::Text(format!("{o}={v}")),
                (Some(Given::Many(v)), None) => Filled::Several(v),
                (Some(Given::Many(v)), Some(o)) => {
                    Filled::Several(v.into_iter().map(|v| format!("{o}={v}")).collect())
                }
            });
        }
        self.names(t, true).map(Filled::Text)
    }
}

/// `node`, for `/usr/bin/node` and `node.exe`.
fn stem(command: &str) -> String {
    let file = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let file = file.to_ascii_lowercase();
    let ends = [".exe", ".cmd", ".bat"];
    let bare = ends.iter().find_map(|e| file.strip_suffix(e));
    bare.unwrap_or(&file).to_string()
}

/// Commands Windows has only as scripts of its command prompt.
fn is_script_of_npm(stem: &str) -> bool {
    matches!(stem, "npx" | "npm" | "pnpm" | "pnpx" | "yarn")
}

/// Characters the command prompt gives a meaning, also between quotes.
fn upsets_cmd(arg: &str) -> bool {
    arg.contains(['&', '|', '<', '>', '^', '%', '!', '"', '\n'])
}

/// What `uv` is told of its folder by the extension itself, before what it
/// runs: `(--directory, --project)`.
fn uv_is_told(args: &[String]) -> (bool, bool) {
    let runs = args
        .iter()
        .position(|a| a.ends_with(".py") || a == "-m" || a == "--");
    let own = &args[..runs.unwrap_or(args.len())];
    let says = |option: &str| {
        own.iter()
            .any(|a| a == option || a.strip_prefix(option).is_some_and(|r| r.starts_with('=')))
    };
    (says("--directory"), says("--project"))
}

fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '\\']) || path.starts_with("${") || path.as_bytes().get(1) == Some(&b':')
}

impl Manifest {
    /// How it starts on `system`: its own words for it over the general ones.
    fn started_on(&self, system: System) -> Starts {
        let mut s = self.starts.clone();
        if let Some(o) = self.on.get(system.id()) {
            s.command = o.command.clone().or(s.command);
            s.args = o.args.clone().or(s.args);
            s.env.extend(o.env.clone());
        }
        s
    }

    /// The line that starts it, filled in. `has`: whether there is a file or a
    /// folder at this path of the extension's own.
    pub fn line(
        &self,
        answers: &Answers,
        folders: &Folders,
        system: System,
        has: &dyn Fn(&str) -> bool,
    ) -> Result<Line, String> {
        let f = Filling {
            answers,
            settings: &self.settings,
            folders,
            system,
            bundle: BUNDLE,
        };
        let starts = self.started_on(system);
        let (command, args) = match starts.command {
            Some(c) => (c, starts.args.unwrap_or_default()),
            // A `uv` extension may leave the rest to who starts it.
            None if self.kind == "uv" && !self.entry.is_empty() => (
                "uv".to_string(),
                vec!["run".to_string(), self.entry.clone()],
            ),
            None => {
                return Err(format!(
                    "Its manifest.json does not say how to start it on {}.",
                    System::label(system.id())
                ))
            }
        };
        let mut command = f.names(&command, true)?;
        if command.trim().is_empty() {
            return Err("What it runs is a setting that is not filled in.".into());
        }
        let inside = command.contains(['/', '\\']) && !is_absolute(&command);
        if inside {
            command = format!("{BUNDLE}/{}", tidy(&command));
        }
        if let Some(own) = command.strip_prefix(BUNDLE) {
            let own = own.trim_start_matches(['/', '\\']).to_string();
            if own.split(['/', '\\']).any(|p| p == "..") {
                return Err("What it runs is not one of its own files.".into());
            }
            // Programs of its own are named without `.exe` here and there.
            if system == System::Windows && !has(&own) && has(&format!("{own}.exe")) {
                command.push_str(".exe");
            } else if !has(&own) {
                return Err(format!("What it runs ({own}) is not among its files."));
            }
        }
        let name = stem(&command);
        let uv = name == "uv";
        let (directory, project) = uv_is_told(&args);
        // `uv` goes to its folder, and finds the rest from there.
        let whole = !uv || (project && !directory);

        let mut out: Vec<String> = Vec::new();
        for (i, a) in args.iter().enumerate() {
            match f.fill(a)? {
                Filled::Text(t) if whole && self.is_own(&t, has) => {
                    out.push(format!("{BUNDLE}/{}", tidy(&t)));
                }
                Filled::Text(t) => out.push(t),
                Filled::Several(v) => out.extend(v),
                // `--key ${user_config.key}` without that key: neither.
                Filled::Nothing => {
                    let several = Filling::alone(a)
                        .and_then(|k| self.settings.iter().find(|s| s.key == k))
                        .is_some_and(|s| s.multiple);
                    let option = |o: &&String| o.starts_with('-') && !o.contains('=');
                    let before = i.checked_sub(1).map(|b| &args[b]).filter(option);
                    if !several && before.is_some() && out.last() == before {
                        out.pop();
                    }
                }
            }
        }
        // It finds its project in the folder it is started in.
        if uv && !directory && !project {
            out.splice(0..0, ["--directory".to_string(), BUNDLE.to_string()]);
        }
        if system == System::Windows && is_script_of_npm(&name) {
            if let Some(a) = out.iter().find(|a| upsets_cmd(a)) {
                return Err(format!(
                    "Windows cannot hand “{}” to {name} safely.",
                    a.chars().take(60).collect::<String>()
                ));
            }
            // Claude Code fills a secret in: it is looked at here, and never
            // told.
            for (key, _) in answers.secrets.iter().filter(|(_, v)| upsets_cmd(v)) {
                let named = format!("${{user_config.{}}}", option_name(key));
                if out.iter().any(|a| a.contains(&named)) {
                    let s = self.settings.iter().find(|s| s.key == *key);
                    let title = s.map_or(key.as_str(), |s| s.title.as_str());
                    return Err(format!(
                        "{title}: it has a character Windows cannot hand to {name} safely."
                    ));
                }
            }
            out.splice(0..0, ["/c".to_string(), command]);
            command = "cmd".into();
        }

        let mut env = BTreeMap::new();
        for (k, v) in &starts.env {
            match f.fill(v)? {
                Filled::Text(t) if self.is_own(&t, has) => {
                    env.insert(k.clone(), format!("{BUNDLE}/{}", tidy(&t)));
                }
                Filled::Text(t) => {
                    env.insert(k.clone(), t);
                }
                Filled::Several(v) => {
                    env.insert(k.clone(), v.join(","));
                }
                Filled::Nothing => {}
            }
        }
        Ok(Line {
            command,
            args: out,
            env,
        })
    }

    /// Whether a text names a file or folder of the extension, from its folder
    /// (which is not the one it is started in).
    fn is_own(&self, arg: &str, has: &dyn Fn(&str) -> bool) -> bool {
        let named = arg.contains(['/', '\\']) || arg == self.entry;
        let climbs = arg.split(['/', '\\']).any(|p| p == "..");
        named && !climbs && !arg.starts_with('-') && !is_absolute(arg) && has(&tidy(arg))
    }

    /// The plugin of Claude Code it becomes.
    pub fn plugin(&self, name: &str, line: &Line, answers: &Answers) -> Value {
        let must = |s: &Setting| s.required && s.default.is_none();
        let secrets = self.settings.iter().filter(|s| s.secret);
        let options: Map<String, Value> = secrets
            .filter(|s| must(s) || answers.kept.contains(&s.key))
            .map(|s| {
                let says = if s.description.is_empty() {
                    &s.title
                } else {
                    &s.description
                };
                let mut option = json!({
                    "type": "string",
                    "title": s.title,
                    "description": says,
                    "sensitive": true,
                    "required": must(s),
                });
                // For the accounts that gave none.
                if let Some(d) = s.default.as_ref().and_then(Value::as_str) {
                    option["default"] = json!(d);
                }
                (option_name(&s.key), option)
            })
            .collect();
        let mut v = json!({
            "name": name,
            "version": plugin_version(&self.version),
            "description": self.description.lines().next().unwrap_or_default(),
            "mcpServers": {
                SERVER: { "command": line.command, "args": line.args, "env": line.env }
            },
        });
        if let Some(p) = &self.publisher {
            v["author"] = json!({ "name": p });
        }
        if let Some(h) = &self.homepage {
            v["homepage"] = json!(h);
        }
        if !options.is_empty() {
            v["userConfig"] = Value::Object(options);
        }
        v
    }

    /// What runs, for a person to read: `node server/index.js`. Its settings
    /// are named, not filled in.
    pub fn started_as(&self, system: System) -> String {
        let s = self.started_on(system);
        let mut words = match s.command {
            Some(c) => vec![c],
            None => vec!["uv".into(), "run".into(), self.entry.clone()],
        };
        words.extend(s.args.unwrap_or_default());
        let mut line = words.join(" ").replace("${__dirname}/", "");
        line = line.replace("${__dirname}", ".");
        for s in &self.settings {
            line = line.replace(
                &format!("${{user_config.{}}}", s.key),
                &format!("<{}>", s.title),
            );
        }
        line.chars().take(1000).collect()
    }

    /// Whether what starts it gets its parts from the internet, the first
    /// time at least.
    pub fn downloads(&self, system: System) -> bool {
        let command = self.started_on(system).command;
        let name = stem(&command.unwrap_or_else(|| self.kind.clone()));
        let args = self.started_on(system).args.unwrap_or_default();
        matches!(name.as_str(), "uv" | "uvx" | "npx" | "pnpx" | "pipx")
            || args.iter().any(|a| a == "pipx")
    }

    /// The program it needs on this computer, as `machines::resources` calls
    /// it, and the versions it asks for; none for one it brings along, or that
    /// a setting names.
    pub fn needs(&self, system: System) -> Option<(String, Option<String>)> {
        let command = self.started_on(system).command;
        let command = command.unwrap_or_else(|| self.kind.clone());
        if command.contains(['/', '\\']) || command.contains("${") {
            return None;
        }
        let name = stem(&command);
        let (program, runtime) = match name.as_str() {
            "node" | "npx" | "npm" => ("node", "node"),
            "python" | "python3" | "pip" | "pipx" => ("python", "python"),
            "uv" | "uvx" => ("uv", ""),
            other => (other, other),
        };
        Some((program.to_string(), self.runtimes.get(runtime).cloned()))
    }
}

/// A path of the extension's own, `/` between its parts.
fn tidy(path: &str) -> String {
    let p = path.replace('\\', "/");
    p.trim_start_matches("./").to_string()
}

/// A version Claude Code can name a folder after.
fn plugin_version(v: &str) -> String {
    let v: String = v
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
        .take(40)
        .collect();
    let v = v.trim_start_matches(['.', '-', '+']);
    if v.is_empty() {
        "1.0.0".into()
    } else {
        v.to_string()
    }
}

/// A part of what makes a version a trial one: a number, or (after all
/// numbers, as semantic versions are ordered) a word.
type Trial = (u8, u64, String);

/// A version's numbers, and what makes it a trial one: `v2.0.0-beta.1`.
/// `None` for what is no version.
fn version_parts(v: &str) -> Option<(Vec<u64>, Vec<Trial>)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('+').next()?;
    let (numbers, trial) = v.split_once('-').unwrap_or((v, ""));
    let numbers: Option<Vec<u64>> = numbers.split('.').map(|p| p.parse().ok()).collect();
    let trial = trial.split('.').filter(|p| !p.is_empty());
    let trial = trial.map(|p| match p.parse() {
        Ok(n) => (0, n, String::new()),
        Err(_) => (1, 0, p.to_string()),
    });
    Some((numbers?, trial.collect()))
}

/// Whether version `a` came after `b`; not, when that cannot be told.
pub fn is_later(a: &str, b: &str) -> bool {
    let (Some((a, a_trial)), Some((b, b_trial))) = (version_parts(a), version_parts(b)) else {
        return false;
    };
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    for i in 0..a.len().max(b.len()) {
        if at(&a, i) != at(&b, i) {
            return at(&a, i) > at(&b, i);
        }
    }
    match (a_trial.is_empty(), b_trial.is_empty()) {
        (true, false) => true,
        (false, false) => a_trial > b_trial,
        _ => false,
    }
}

/// Whether a version is a trial one by its own name (`4.0.0-beta.14`).
pub fn is_trial(v: &str) -> bool {
    version_parts(v).is_some_and(|(_, trial)| trial.iter().any(|(word, _, _)| *word == 1))
}

/// Whether version `has` is what `wants` asks for: `>=20.0.0` (also with a
/// second condition behind it). Anything else is not held against it.
pub fn is_enough(has: &str, wants: &str) -> bool {
    let numbers = |v: &str| -> Vec<u64> {
        v.split(['.', '-', '+'])
            .map_while(|p| p.trim().parse().ok())
            .collect()
    };
    let least = wants
        .split([',', ' '])
        .find_map(|p| p.trim().strip_prefix(">="))
        .map(numbers)
        .unwrap_or_default();
    let has = numbers(has);
    if least.is_empty() || has.is_empty() {
        return true;
    }
    let at = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
    for i in 0..least.len().max(has.len()) {
        match at(&has, i).cmp(&at(&least, i)) {
            std::cmp::Ordering::Equal => {}
            other => return other.is_gt(),
        }
    }
    true
}

#[cfg(test)]
mod tests;
