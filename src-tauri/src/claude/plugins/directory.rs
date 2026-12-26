//! Anthropic's public directory, for what Claude Code's marketplaces do not
//! list (docs/PLUGINS.md "The directory"): **connectors** — services on the
//! internet, remote MCP servers — and **desktop extensions** — programs for
//! this computer, `.mcpb` files made for the Claude app. `claude plugin list
//! --available` knows neither kind, so a search of it alone never finds them.
//!
//! The whole list is read (four requests, without an account and with
//! nothing of the person's in them) and searched here: what somebody types
//! never leaves the computer. It is held in memory for six hours, and used on
//! when it cannot be read again. Each field is read on its own, so what the
//! directory changes costs that field and not the list; whatever becomes part
//! of a command is checked where it does (`super::connectors`,
//! `super::extensions`).
//!
//! Nothing is asked before the app turns it on
//! ([`Directory::enable_for_real`]): a test names its stand-in.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const DIRECTORY: &str = "https://api.anthropic.com/api/directory";
/// How long the list is used before it is read again.
const FRESH: Duration = Duration::from_secs(6 * 60 * 60);
/// How long after a failed read it is tried again.
const RETRY: Duration = Duration::from_secs(20);
const PAGE: usize = 500;
const PAGES_MAX: usize = 20;
/// The most one answer may be.
const ANSWER_MAX: usize = 32 * 1024 * 1024;
const ANSWER_IN: Duration = Duration::from_secs(30);

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A service on the internet (a remote MCP server).
    Connector,
    /// A program for this computer (a local MCP server in an `.mcpb` file).
    Extension,
}

/// One of the directory's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// One line about it.
    pub summary: String,
    pub description: String,
    pub publisher: Option<String>,
    /// How much it is used, as the directory counts.
    pub popularity: u64,
    /// The names of its tools, where the directory knows them.
    pub tools: Vec<String>,
    pub links: Links,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Connector(Box<Connector>),
    Extension(Extension),
}

/// Its pages, each an `https` address.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub privacy: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    #[default]
    Http,
    Sse,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Transport::Http => "http",
            Transport::Sse => "sse",
        }
    }
}

/// A connector: where it is and what it asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Connector {
    pub transport: Transport,
    /// Its one address, when it has one.
    pub url: Option<String>,
    /// Several to choose from (a region).
    pub choices: Vec<Choice>,
    /// What the person's own address looks like (a regular expression).
    pub pattern: Option<String>,
    /// An address with `${user_config.<key>}` in it, and those keys.
    pub template: Option<String>,
    pub fields: Vec<Field>,
    /// The page that says where one's own address is found.
    pub url_help: Option<String>,
    /// An OAuth client of one's own, where the service wants one.
    pub client: Option<Client>,
    pub signs_in: bool,
    /// The directory lists it for Claude Code, or gives a command for it.
    pub works_here: bool,
    /// The name and the OAuth client its command for Claude Code names.
    pub called: Option<String>,
    pub client_id: Option<String>,
    pub callback_port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub url: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// A part of an address the person knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub key: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    #[serde(skip_serializing)]
    pub pattern: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    /// It does not work without one: so for each but the few that say it does.
    pub required: bool,
    /// It has a secret too.
    pub secret: bool,
    pub secret_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// A desktop extension: the version the directory has, and where it is made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extension {
    pub version: String,
    pub size: u64,
    /// `darwin`, `win32`, `linux`; empty: it does not say.
    pub platforms: Vec<String>,
    /// Its repository's page.
    pub repository: Option<String>,
}

impl Entry {
    pub fn kind(&self) -> Kind {
        match self.what {
            What::Connector(_) => Kind::Connector,
            What::Extension(_) => Kind::Extension,
        }
    }

    pub fn connector(&self) -> Option<&Connector> {
        match &self.what {
            What::Connector(c) => Some(c),
            What::Extension(_) => None,
        }
    }

    pub fn extension(&self) -> Option<&Extension> {
        match &self.what {
            What::Extension(e) => Some(e),
            What::Connector(_) => None,
        }
    }

    /// Its page on claude.ai, where a connector joins the person's Claude
    /// account.
    pub fn page(&self) -> String {
        match self.what {
            What::Connector(_) => format!("https://claude.ai/directory/{}", self.id),
            What::Extension(_) => format!("https://claude.ai/plugins/id/{}", self.id),
        }
    }

    /// The page that opens an extension in the Claude app.
    pub fn app_page(&self) -> Option<String> {
        matches!(self.what, What::Extension(_))
            .then(|| format!("https://claude.ai/desktop/directory/{}", self.id))
    }
}

// ─────────────────────────────── reading one ───────────────────────────────

/// A text field: one that is no text, or empty, is none.
fn text(v: &Value, key: &str, max: usize) -> Option<String> {
    let raw = v.get(key)?.as_str()?;
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .take(max)
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_string())
}

/// `text` on one line.
fn line(v: &Value, key: &str, max: usize) -> Option<String> {
    let t = text(v, key, max)?;
    Some(t.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// An address a browser may be sent to, or a connector may be at.
pub fn https(raw: &str) -> Option<String> {
    https_of(raw, 2000)
}

/// [`https`], up to `max` characters long.
pub fn https_of(raw: &str, max: usize) -> Option<String> {
    let raw = raw.trim();
    if raw.len() > max || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let plain = url.scheme() == "https"
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none();
    plain.then(|| raw.to_string())
}

fn link(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).and_then(https)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn words(v: &Value, key: &str, most: usize) -> Vec<String> {
    list(v, key)
        .iter()
        .filter_map(Value::as_str)
        .take(most)
        .map(|s| s.chars().take(200).collect())
        .collect()
}

/// An entry's id: it becomes part of an address and of a folder's name.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 200
        && !id.starts_with(['.', '-'])
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// An OAuth client's id: never one that reads as an option.
pub fn valid_client_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 300
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_graphic())
        && !id.contains(['<', '>', '"', '\'', '`'])
}

/// One entry of the directory's answer; `None` for one that cannot be used.
fn read(v: &Value) -> Option<Entry> {
    let id = text(v, "id", 200).filter(|id| valid_id(id))?;
    let name = line(v, "name", 120).or_else(|| line(v, "display_name", 120))?;
    let description = text(v, "description", 4000).unwrap_or_default();
    let summary = line(v, "one_liner", 400)
        .unwrap_or_else(|| description.lines().next().unwrap_or("").to_string());
    let author = v.get("author").cloned().unwrap_or_default();
    let what = match (v.get("remote"), v.get("local")) {
        (Some(r), _) if r.is_object() => What::Connector(Box::new(connector(v, r)?)),
        (_, Some(l)) if l.is_object() => What::Extension(Extension {
            version: line(l, "version", 60).unwrap_or_default(),
            size: l.get("size").and_then(Value::as_u64).unwrap_or(0),
            platforms: words(l, "platforms", 10),
            repository: link(l, "repository_url"),
        }),
        _ => return None,
    };
    Some(Entry {
        id,
        name,
        summary,
        description,
        publisher: line(&author, "name", 120),
        popularity: v
            .get("popularity_score")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        tools: words(v, "tool_names", 300),
        links: Links {
            publisher: link(&author, "url"),
            documentation: link(v, "documentation"),
            support: link(v, "support_url").or_else(|| link(v, "support")),
            privacy: link(v, "privacy_policy"),
        },
        what,
    })
}

fn connector(v: &Value, r: &Value) -> Option<Connector> {
    let said = v
        .get("claude_code_copy_text")
        .and_then(Value::as_str)
        .and_then(command_in);
    let required = list(r, "required_fields");
    let field = |name: &str| {
        required
            .iter()
            .find(|f| f.get("field").and_then(Value::as_str) == Some(name))
    };
    let must = |f: &Value| f.get("required").and_then(Value::as_bool) != Some(false);
    let secret = field("custom_oauth_client_secret");
    let client = field("custom_oauth_client_id").map(|f| Client {
        required: must(f),
        secret: secret.is_some(),
        secret_required: secret.is_some_and(must),
        help: link(f, "source_url"),
    });
    let choices: Vec<Choice> = list(r, "url_options")
        .iter()
        .filter_map(|o| {
            let url = link(o, "url")?;
            Some(Choice {
                label: line(o, "label", 120).unwrap_or_else(|| url.clone()),
                description: line(o, "description", 300),
                url,
            })
        })
        .collect();
    let works_with = words(v, "works_with", 20);
    let own = link(r, "url");
    let c = Connector {
        transport: match r.get("transport").and_then(Value::as_str) {
            Some("sse") => Transport::Sse,
            _ => Transport::Http,
        },
        // The address its command for Claude Code names is the one for it.
        url: match (&own, &said) {
            (Some(_), Some(s)) => Some(s.url.clone()),
            _ => own,
        },
        choices,
        pattern: text(r, "url_regex", 1000),
        template: text(r, "url_template", 1000),
        fields: fields(r.get("user_config")),
        url_help: field("url").and_then(|f| link(f, "source_url")),
        client,
        signs_in: r.get("is_authless").and_then(Value::as_bool) != Some(true),
        works_here: said.is_some() || works_with.iter().any(|w| w == "claude-code"),
        called: said.as_ref().map(|s| s.name.clone()),
        client_id: said.as_ref().and_then(|s| s.client_id.clone()),
        callback_port: said.as_ref().and_then(|s| s.callback_port),
    };
    // One nobody can say the address of.
    let there =
        c.url.is_some() || !c.choices.is_empty() || c.pattern.is_some() || c.template.is_some();
    there.then_some(c)
}

fn fields(v: Option<&Value>) -> Vec<Field> {
    let Some(map) = v.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .take(20)
        .map(|(key, f)| Field {
            key: key.chars().take(100).collect(),
            title: line(f, "title", 200).unwrap_or_else(|| key.clone()),
            description: line(f, "description", 600),
            placeholder: line(f, "placeholder", 200),
            pattern: text(f, "pattern", 300),
        })
        .collect()
}

/// What a `claude mcp add` line says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Said {
    name: String,
    url: String,
    client_id: Option<String>,
    callback_port: Option<u16>,
}

/// The first `claude mcp add` line of the directory's text for Claude Code:
/// a few services want the OAuth client and port it names. Nothing of it is
/// ever run.
fn command_in(text: &str) -> Option<Said> {
    let joined = text.replace("\\\r\n", " ").replace("\\\n", " ");
    joined.lines().find_map(|l| {
        let at = l.find("claude mcp add ")?;
        said(&split(&l[at + "claude mcp add ".len()..]))
    })
}

fn said(args: &[String]) -> Option<Said> {
    let (mut client_id, mut callback_port, mut plain) = (None, None, Vec::new());
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--client-id" => client_id = args.next().cloned(),
            "--callback-port" => callback_port = args.next().and_then(|p| p.parse().ok()),
            "--transport" | "-t" | "--scope" | "-s" | "--header" | "-H" | "--env" | "-e" => {
                args.next();
            }
            a if a.starts_with('-') => {}
            a => plain.push(a.to_string()),
        }
    }
    let url = https(plain.get(1)?)?;
    // `YOUR_CLIENT_ID`: a place to fill in, not a client.
    let client_id =
        client_id.filter(|c| valid_client_id(c) && !c.to_ascii_uppercase().contains("YOUR"));
    Some(Said {
        name: plain.swap_remove(0),
        url,
        client_id,
        callback_port,
    })
}

/// A command line's words, quotes taken off.
fn split(line: &str) -> Vec<String> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<String>, None::<char>);
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.get_or_insert_default().push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (None, c) => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

// ─────────────────────────────── the list ───────────────────────────────

/// How the list stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// Read, now or lately.
    Read,
    /// It is being read now (an older one may be used meanwhile).
    Reading,
    /// It could not be read (an older one may still be used).
    Unreachable,
    /// Not asked here.
    #[default]
    Off,
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub entries: Arc<Vec<Entry>>,
    pub standing: Standing,
}

#[derive(Debug, Default)]
struct Held {
    entries: Arc<Vec<Entry>>,
    read_at: Option<Instant>,
    failed_at: Option<Instant>,
}

/// The directory, as last read.
#[derive(Debug, Default)]
pub struct Directory {
    /// Where it is asked; none: nowhere.
    base: Mutex<Option<String>>,
    held: Mutex<Held>,
    /// One read at a time: who comes meanwhile takes its answer.
    reading: tokio::sync::Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Directory {
    /// Ask Anthropic's directory from now on (the app, as it starts).
    pub fn enable_for_real(&self) {
        self.use_base(DIRECTORY);
    }

    /// Ask this address instead (tests).
    pub fn use_base(&self, base: &str) {
        *lock(&self.base) = Some(base.to_string());
        *lock(&self.held) = Held::default();
    }

    /// What is held, when it need not be read (again) now.
    fn ready(&self) -> Option<Listing> {
        if lock(&self.base).is_none() {
            return Some(Listing::default());
        }
        let held = lock(&self.held);
        let young = |at: Option<Instant>, for_: Duration| at.is_some_and(|t| t.elapsed() < for_);
        let standing = if young(held.read_at, FRESH) {
            Standing::Read
        } else if young(held.failed_at, RETRY) {
            Standing::Unreachable
        } else {
            return None;
        };
        Some(Listing {
            entries: held.entries.clone(),
            standing,
        })
    }

    /// Every connector and extension.
    pub async fn listing(&self) -> Listing {
        if let Some(l) = self.ready() {
            return l;
        }
        let _one = self.reading.lock().await;
        if let Some(l) = self.ready() {
            return l;
        }
        let base = lock(&self.base).clone().unwrap_or_default();
        let read = read_all(&base).await;
        let mut held = lock(&self.held);
        let standing = match read {
            Ok(entries) => {
                *held = Held {
                    entries: Arc::new(entries),
                    read_at: Some(Instant::now()),
                    failed_at: None,
                };
                Standing::Read
            }
            Err(e) => {
                tracing::info!(error = %e, "Anthropic's directory could not be read");
                held.failed_at = Some(Instant::now());
                Standing::Unreachable
            }
        };
        Listing {
            entries: held.entries.clone(),
            standing,
        }
    }

    /// One of them.
    pub async fn entry(&self, id: &str) -> Option<Entry> {
        let l = self.listing().await;
        l.entries.iter().find(|e| e.id == id).cloned()
    }

    /// A person asks again: a read that failed just now is no reason to wait.
    pub fn try_again(&self) {
        lock(&self.held).failed_at = None;
    }

    /// The ones known without asking anybody now.
    pub fn known(&self) -> Arc<Vec<Entry>> {
        lock(&self.held).entries.clone()
    }
}

/// How long a search waits for a list that is being read.
const PATIENCE: Duration = Duration::from_secs(8);

/// The list for a search: a slow answer holds nothing up. It goes on being
/// read behind that, and the next search has it.
pub async fn listing(state: &crate::state::AppState) -> Listing {
    let there = state.clone();
    let read = tokio::spawn(async move { there.plugin_directory.listing().await });
    match tokio::time::timeout(PATIENCE, read).await {
        Ok(Ok(l)) => l,
        _ => Listing {
            entries: state.plugin_directory.known(),
            standing: Standing::Reading,
        },
    }
}

/// Both kinds, page by page.
async fn read_all(base: &str) -> Result<Vec<Entry>, String> {
    let client = reqwest::Client::builder()
        .user_agent("mother-claude")
        .connect_timeout(Duration::from_secs(10))
        .timeout(ANSWER_IN)
        .build()
        .map_err(|e| e.to_string())?;
    let mut out: Vec<Entry> = Vec::new();
    for kind in ["remote", "local"] {
        let mut cursor: Option<String> = None;
        for _ in 0..PAGES_MAX {
            let page = page(&client, base, kind, cursor.as_deref()).await?;
            out.extend(list(&page, "servers").iter().filter_map(read));
            cursor = page
                .get("next_cursor")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_string);
            if cursor.is_none() {
                break;
            }
        }
    }
    if out.is_empty() {
        return Err("it names nothing".into());
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(e.id.clone()));
    Ok(out)
}

async fn page(
    client: &reqwest::Client,
    base: &str,
    kind: &str,
    cursor: Option<&str>,
) -> Result<Value, String> {
    let mut url = reqwest::Url::parse(&format!("{base}/servers")).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("type", kind)
        .append_pair("limit", &PAGE.to_string());
    if let Some(c) = cursor {
        url.query_pairs_mut().append_pair("cursor", c);
    }
    let answer = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !answer.status().is_success() {
        return Err(format!("it answered {}", answer.status()));
    }
    let bytes = super::fetch::body(answer, ANSWER_MAX).await?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(super) mod tests;
