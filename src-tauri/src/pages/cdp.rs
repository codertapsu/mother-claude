//! What the browser is told and answers: Chrome's DevTools protocol, over the
//! two pipes it was started with (never a port, which others on this computer
//! could use as well). A message is JSON, with a zero byte at its end.

use std::collections::VecDeque;
use std::io;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use super::gate::NOBODY;

pub type Out = Box<dyn AsyncWrite + Send + Unpin>;
pub type In = Box<dyn AsyncRead + Send + Unpin>;

/// The longest message: a page's text and a picture of it are far shorter.
const MESSAGE_MAX: usize = 64 * 1024 * 1024;
/// What is told while an answer is waited for and is not for anybody here is
/// dropped; of the rest so much is kept (a page decides how much there is).
const EVENTS: [&str; 5] = [
    "Page.lifecycleEvent",
    "Page.frameNavigated",
    "Page.frameRequestedNavigation",
    "Page.frameStoppedLoading",
    "Inspector.targetCrashed",
];
const EVENTS_MAX: usize = 8 * 1024 * 1024;

/// Why the browser did not do it.
#[derive(Debug)]
pub enum Fault {
    /// It is gone.
    Gone(String),
    /// It says so itself.
    Said(String),
}

impl From<io::Error> for Fault {
    fn from(e: io::Error) -> Self {
        Self::Gone(e.to_string())
    }
}

/// Something that happened in the browser.
#[derive(Debug)]
pub struct Event {
    pub method: String,
    pub params: Value,
    /// Of the message it came in.
    size: usize,
}

/// What a page may lead to, in its own frame: the site it was opened at. Another
/// one is asked for by name, as the person's permissions are for one each.
#[derive(Debug, Default)]
pub struct Stay {
    pub frame: String,
    pub site: String,
    /// Whose it is, the domain (`example.org`; empty: that is not known).
    pub owner: String,
    /// What the address that was asked for says behind its host, decoded.
    asked: String,
    /// Where it would have led instead, the last time.
    pub leads_to: Option<String>,
}

/// Where the page's own frame is about to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Stays,
    /// To another host of the same owner's, which may send it back at once, without
    /// a page of its own (`idp.example.org` looks who comes to `www.example.org`).
    Around,
    Elsewhere,
}

impl Stay {
    pub fn at(frame: &str, url: &str, owner: String) -> Self {
        let behind = url::Url::parse(url).map(|u| u[url::Position::AfterPort..].to_string());
        Self {
            frame: frame.to_string(),
            site: site_of(url),
            owner,
            asked: decoded(&behind.unwrap_or_default()),
            leads_to: None,
        }
    }

    fn way(&self, url: &str) -> Way {
        let to = site_of(url);
        if to == self.site {
            return Way::Stays;
        }
        let below = to.strip_suffix(&self.owner).map(|h| h.ends_with('.'));
        let owners = !self.owner.is_empty() && (to == self.owner || below == Some(true));
        // (Where the address itself says to go is no way around: that is the
        // session's word, `google.com/url?q=https://script.google.com/…`.)
        let told = self.asked.contains("//") || self.asked.contains(&to);
        match owners && !told {
            true => Way::Around,
            false => Way::Elsewhere,
        }
    }
}

/// An address in small letters, with nothing in it encoded, however often it was.
fn decoded(url: &str) -> String {
    let mut url = url.to_string();
    for _ in 0..8 {
        let once = percent_encoding::percent_decode_str(&url).decode_utf8_lossy();
        if once == url {
            break;
        }
        url = once.into_owned();
    }
    url.to_lowercase()
}

/// The site of an address: its host, `www.` or not.
pub fn site_of(url: &str) -> String {
    let of = url::Url::parse(url).map(|u| u.origin());
    let Ok(url::Origin::Tuple(_, host, _)) = of else {
        return String::new();
    };
    let host = host.to_string().to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

pub struct Cdp {
    out: Out,
    input: BufReader<In>,
    /// A message that is not here in full yet.
    part: Vec<u8>,
    /// The page's session: what is told goes to it (none yet: to the browser).
    pub page: Option<String>,
    /// Where the page's own frame stays (`Fetch.enable` asks about each page).
    pub stay: Stay,
    next: u64,
    events: VecDeque<Event>,
    /// Of the kept ones, all together.
    size: usize,
}

impl Cdp {
    pub fn new(out: Out, input: In) -> Self {
        Self {
            out,
            input: BufReader::with_capacity(64 * 1024, input),
            part: Vec::new(),
            page: None,
            stay: Stay::default(),
            next: 0,
            events: VecDeque::new(),
            size: 0,
        }
    }

    async fn tell(&mut self, method: &str, params: Value, page: bool) -> Result<u64, Fault> {
        self.next += 1;
        let mut m = json!({ "id": self.next, "method": method, "params": params });
        if let Some(page) = self.page.as_ref().filter(|_| page) {
            m["sessionId"] = json!(page);
        }
        let mut bytes = m.to_string().into_bytes();
        bytes.push(0);
        self.out.write_all(&bytes).await?;
        self.out.flush().await?;
        Ok(self.next)
    }

    /// The next message, and how long it is. (Who gives up waiting loses nothing:
    /// what has come of it stays in `part`.)
    async fn hear(&mut self) -> Result<(Value, usize), Fault> {
        loop {
            let read = self.input.fill_buf().await?;
            if read.is_empty() {
                return Err(Fault::Gone("it ended".into()));
            }
            let end = read.iter().position(|b| *b == 0);
            let here = end.unwrap_or(read.len());
            if self.part.len() + here > MESSAGE_MAX {
                return Err(Fault::Gone("it said too much at once".into()));
            }
            self.part.extend_from_slice(&read[..here]);
            self.input.consume(here + usize::from(end.is_some()));
            if end.is_some() {
                break;
            }
        }
        let read = std::mem::take(&mut self.part);
        let said = serde_json::from_slice(&read);
        let said = said.or_else(|_| serde_json::from_slice(&whole_characters(&read)));
        let said = said.map_err(|e| Fault::Gone(e.to_string()))?;
        Ok((said, read.len()))
    }

    /// Asks the page (or, before there is one, the browser) and waits for the
    /// answer.
    pub async fn ask(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.ask_of(method, params, true).await
    }

    /// Asks the browser itself.
    pub async fn ask_browser(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.ask_of(method, params, false).await
    }

    async fn ask_of(&mut self, method: &str, params: Value, page: bool) -> Result<Value, Fault> {
        let id = self.tell(method, params, page).await?;
        loop {
            let (mut m, size) = self.hear().await?;
            if m.get("id").and_then(Value::as_u64) != Some(id) {
                self.note(m, size).await?;
                continue;
            }
            if let Some(e) = m.get("error") {
                let said = e.get("message").and_then(Value::as_str);
                let said = said.unwrap_or("no reason given");
                return Err(Fault::Said(format!("{method}: {said}")));
            }
            return Ok(m["result"].take());
        }
    }

    /// The next thing that happens there, of what is kept.
    pub async fn event(&mut self) -> Result<Event, Fault> {
        loop {
            if let Some(e) = self.events.pop_front() {
                self.size -= e.size;
                return Ok(e);
            }
            let (m, size) = self.hear().await?;
            self.note(m, size).await?;
        }
    }

    /// Lets some time pass. What it asks meanwhile is answered: a page waits for
    /// that.
    pub async fn wait(&mut self, time: Duration) -> Result<(), Fault> {
        let until = tokio::time::Instant::now() + time;
        while let Ok(heard) = tokio::time::timeout_at(until, self.hear()).await {
            let (m, size) = heard?;
            self.note(m, size).await?;
        }
        Ok(())
    }

    async fn note(&mut self, mut m: Value, size: usize) -> Result<(), Fault> {
        let method = m.get("method").and_then(Value::as_str);
        let Some(method) = method.map(str::to_string) else {
            return Ok(());
        };
        let params = m["params"].take();
        match method.as_str() {
            "Page.javascriptDialogOpening" => {
                // Nobody sees it: a page that asks hears no, one that wants to be
                // left is left.
                let leave = params.get("type").and_then(Value::as_str) == Some("beforeunload");
                let answer = json!({ "accept": leave });
                self.tell("Page.handleJavaScriptDialog", answer, true)
                    .await?;
            }
            "Fetch.requestPaused" => self.lead(&params).await?,
            kept if EVENTS.contains(&kept) && self.size + size <= EVENTS_MAX => {
                self.size += size;
                self.events.push_back(Event {
                    method,
                    params,
                    size,
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// A page is about to be asked for, or (on a way around) was answered: not in
    /// the page's own frame when it is one of another site.
    async fn lead(&mut self, asks: &Value) -> Result<(), Fault> {
        let text = |at: &str| asks.pointer(at).and_then(Value::as_str);
        let id = json!(text("/requestId"));
        let to = text("/request/url").unwrap_or_default();
        let way = match text("/frameId") == Some(&self.stay.frame) {
            true => self.stay.way(to),
            false => Way::Stays,
        };
        let status = asks.get("responseStatusCode").and_then(Value::as_u64);
        let failed = asks.get("responseErrorReason").is_some();
        let goes = ("Fetch.continueRequest", json!({ "requestId": id }));
        let (does, how) = match (way, status) {
            (Way::Stays, _) | (Way::Around, Some(300..=399)) => goes,
            (Way::Around, None) if failed => goes,
            (Way::Around, None) => {
                let look = json!({ "requestId": id, "interceptResponse": true });
                ("Fetch.continueRequest", look)
            }
            (Way::Around, Some(_)) | (Way::Elsewhere, _) => {
                // (That is where `mailto:` goes: `chrome::BEGINS`.)
                if site_of(to) != NOBODY {
                    let part = text("/request/urlFragment").unwrap_or_default();
                    self.stay.leads_to = Some(format!("{to}{part}"));
                }
                let not = json!({ "requestId": id, "errorReason": "Aborted" });
                ("Fetch.failRequest", not)
            }
        };
        self.tell(does, how, true).await.map(|_| ())
    }
}

/// JSON with `\ufffd` for each half of a character: a script that cuts a text
/// apart leaves such halves, Chrome writes them down (`\ud83d`), and no text here
/// can hold them.
fn whole_characters(json: &[u8]) -> Vec<u8> {
    let half = |at: usize| -> Option<u16> {
        let code = json.get(at..at + 6)?.strip_prefix(b"\\u")?;
        let code = u16::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok()?;
        (0xd800..0xe000).contains(&code).then_some(code)
    };
    let mut to = Vec::with_capacity(json.len());
    let mut at = 0;
    while at < json.len() {
        let long = match (json[at], half(at), half(at + 6)) {
            (_, Some(0xd800..0xdc00), Some(0xdc00..)) => 12,
            (_, Some(_), _) => {
                to.extend_from_slice(b"\\ufffd");
                at += 6;
                continue;
            }
            (b'\\', ..) => 2,
            _ => 1,
        };
        let end = (at + long).min(json.len());
        to.extend_from_slice(&json[at..end]);
        at = end;
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, DuplexStream};

    fn pair() -> (Cdp, DuplexStream) {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let (input, out) = tokio::io::split(ours);
        (Cdp::new(Box::new(out), Box::new(input)), theirs)
    }

    #[test]
    fn half_a_character_costs_no_page() {
        for (said, heard) in [
            (r#""a\ud83db""#, "a\u{fffd}b"),
            (r#""\ude00\ud83d""#, "\u{fffd}\u{fffd}"),
            (r#""\ud83d\ud83d\ude00""#, "\u{fffd}\u{1f600}"),
            // (That is no character: a backslash, then letters.)
            (r#""\\ud83d \\\ud83d""#, "\\ud83d \\\u{fffd}"),
            (r#""é\n\u00e9\ud83d""#, "é\né\u{fffd}"),
        ] {
            assert!(serde_json::from_str::<Value>(said).is_err(), "{said}");
            let whole = whole_characters(said.as_bytes());
            let whole: String = serde_json::from_slice(&whole).unwrap();
            assert_eq!(whole, heard, "{said}");
        }
    }

    #[tokio::test]
    async fn only_what_is_waited_for_is_kept_and_not_without_end() {
        let (mut cdp, mut there) = pair();
        let tell = tokio::spawn(async move {
            let long = "x".repeat(3 << 20);
            for method in ["Network.requestWillBeSent", "Page.frameNavigated"] {
                for n in 0..4 {
                    let p = json!({ "n": n, "url": long });
                    let m = json!({ "method": method, "params": p });
                    there.write_all(m.to_string().as_bytes()).await.unwrap();
                    there.write_all(&[0]).await.unwrap();
                }
            }
            let cut = br#"{"id":1,"result":{"says":"\ud83d"}}"#;
            there.write_all(cut).await.unwrap();
            there.write_all(&[0]).await.unwrap();
            there
        });
        let got = cdp.ask("Page.enable", json!({})).await.unwrap();
        assert_eq!(got["says"], "\u{fffd}");
        // (Two of three megabytes each: the third would be too much.)
        assert_eq!((cdp.events.len(), cdp.size > 6 << 20), (2, true));
        for n in 0..2 {
            let e = cdp.event().await.unwrap();
            assert_eq!(
                (e.method.as_str(), &e.params["n"]),
                ("Page.frameNavigated", &json!(n))
            );
        }
        assert_eq!(cdp.size, 0);
        drop(tell.await.unwrap());
        assert!(matches!(cdp.event().await, Err(Fault::Gone(_))));
    }

    #[tokio::test]
    async fn a_page_stays_on_its_site() {
        let same = |a: &str, b: &str| site_of(a) == site_of(b);
        assert!(same("http://docs.rs/a", "https://www.Docs.rs./b?c"));
        assert!(!same("https://docs.rs/", "https://docs.rs.evil.test/"));
        assert!(!same("https://github.com/", "https://gist.github.com/"));
        assert!(same("https://docs.rs/", "blob:https://docs.rs/6f1c"));
        assert_eq!(site_of("data:text/html,x"), "");
        let (mut cdp, mut there) = pair();
        cdp.stay = Stay::at("F1", "https://docs.test/", "docs.test".into());
        for (to, way) in [
            ("https://docs.test/a", Way::Stays),
            ("https://idp.docs.test/check?to=docs.test", Way::Around),
            ("https://notdocs.test/", Way::Elsewhere),
            ("https://test/", Way::Elsewhere),
        ] {
            assert_eq!(cdp.stay.way(to), way, "{to}");
        }
        // Nobody's: `gov.uk` is no owner of `www.gov.uk`.
        let alone = Stay::at("F1", "https://www.docs.test/", String::new());
        assert_eq!(alone.way("https://docs.test/"), Way::Stays);
        assert_eq!(alone.way("https://idp.docs.test/"), Way::Elsewhere);
        // What the address itself names is no way around, however it is written.
        for asked in [
            "https://www.docs.test/url?q=https://Run.docs.test/x?d=1",
            "https://www.docs.test/url?q=https%3A%2F%2Frun%2Edocs%2Etest%2Fx",
            "https://www.docs.test/url?q=https%253A%252F%252Frun%25252Edocs.test%252Fx",
            "https://www.docs.test/amp/s/run.docs.test/x",
        ] {
            let stay = Stay::at("F1", asked, "docs.test".into());
            assert_eq!(
                stay.way("https://run.docs.test/x"),
                Way::Elsewhere,
                "{asked}"
            );
        }
        let stay = Stay::at("F1", "https://a.docs.test/b?c=d%2Fe", "docs.test".into());
        assert_eq!(stay.way("https://docs.test/x"), Way::Around);
        let asks = |id: &str, frame: &str, url: &str| {
            let request = json!({ "url": url, "urlFragment": "#/docs" });
            let p = json!({ "requestId": id, "frameId": frame, "request": request });
            json!({ "method": "Fetch.requestPaused", "params": p }).to_string() + "\0"
        };
        let around = |id: &str, says: Value| {
            let request = json!({ "url": "https://idp.docs.test/" });
            let mut p = json!({ "requestId": id, "frameId": "F1", "request": request });
            p.as_object_mut()
                .unwrap()
                .extend(says.as_object().unwrap().clone());
            json!({ "method": "Fetch.requestPaused", "params": p }).to_string() + "\0"
        };
        for m in [
            asks("a", "F1", "https://www.docs.test/b"),
            asks("b", "F2", "https://ads.test/"),
            asks("c", "F1", "https://other.test/?x=1"),
            asks("d", "F1", "https://nobody.invalid/?u=mailto%3Aa%40b.test"),
            around("e", json!({})),
            around("f", json!({ "responseStatusCode": 302 })),
            around("g", json!({ "responseErrorReason": "NameNotResolved" })),
        ] {
            there.write_all(m.as_bytes()).await.unwrap();
        }
        // (Answered while time passes, too: a page waits for that.)
        cdp.wait(Duration::from_millis(50)).await.unwrap();
        assert_eq!(
            cdp.stay.leads_to.as_deref(),
            Some("https://other.test/?x=1#/docs")
        );
        drop(cdp);
        let mut said = String::new();
        there.read_to_string(&mut said).await.unwrap();
        let said = said.split_terminator('\0');
        let said: Vec<Value> = said.map(|m| serde_json::from_str(m).unwrap()).collect();
        let did = |n: usize| {
            (
                said[n]["method"].as_str(),
                said[n]["params"]["requestId"].as_str(),
            )
        };
        assert_eq!(did(0), (Some("Fetch.continueRequest"), Some("a")));
        assert_eq!(did(1), (Some("Fetch.continueRequest"), Some("b")));
        assert_eq!(did(2), (Some("Fetch.failRequest"), Some("c")));
        assert_eq!(did(3), (Some("Fetch.failRequest"), Some("d")));
        // Around by another host: its answer is looked at, and may only send on.
        assert_eq!(did(4), (Some("Fetch.continueRequest"), Some("e")));
        assert_eq!(said[4]["params"]["interceptResponse"], true);
        for (n, id) in [(5, "f"), (6, "g")] {
            assert_eq!(did(n), (Some("Fetch.continueRequest"), Some(id)));
            assert!(said[n]["params"].get("interceptResponse").is_none());
        }
        let (mut cdp, mut there) = pair();
        cdp.stay = Stay::at("F1", "https://docs.test/", "docs.test".into());
        let page = around("h", json!({ "responseStatusCode": 200 }));
        there.write_all(page.as_bytes()).await.unwrap();
        cdp.wait(Duration::from_millis(50)).await.unwrap();
        assert_eq!(cdp.stay.leads_to.as_deref(), Some("https://idp.docs.test/"));
    }
}
