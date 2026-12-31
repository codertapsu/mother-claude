//! Reading a page in a browser nobody sees: opened, waited for until its scripts
//! have run, and read with the browser extension's own reader
//! (`scripts/page-reader`), in a world of its own that the page's scripts do not
//! reach.

use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::time::Instant;

use super::cdp::{site_of, Cdp, Fault, Stay};

/// `mcPage`: the reader.
const READER: &str = include_str!("../../assets/page-reader.js");
/// The window it has, as a person's: so wide, and so much of it at once.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 1600;
/// The most of a page that one picture shows.
const PICTURE_HEIGHT: f64 = 2400.0;

/// What is to be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Want {
    pub url: String,
    /// Only the first element that matches.
    pub selector: Option<String>,
    pub picture: bool,
}

/// How long things may take.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    /// For the page to load: it is read as it stands then.
    pub load: Duration,
    /// Nothing more is on its way for so long: it is there.
    pub quiet: Duration,
    /// For the last one or two things that are on their way.
    pub patience: Duration,
    /// For what comes as it is scrolled through.
    pub after: Duration,
    /// For an element that is not there yet.
    pub element: Duration,
    /// For a picture: a page that was stopped on its way is never drawn.
    pub picture: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            load: Duration::from_secs(20),
            quiet: Duration::from_millis(300),
            patience: Duration::from_secs(3),
            after: Duration::from_millis(400),
            element: Duration::from_secs(8),
            picture: Duration::from_secs(5),
        }
    }
}

/// What the reader says (`reader.ts`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Said {
    pub title: String,
    pub url: String,
    /// What its server answered (0: that is not known), and what that is.
    pub status: u16,
    pub kind: String,
    pub content: String,
    /// There is no text to be seen, but for its title.
    pub blank: bool,
    pub missing: bool,
    pub invalid: bool,
    #[serde(rename = "box")]
    pub place: Place,
}

/// Where it is on the page, in CSS pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A picture of it (a JPEG, Base64), and how tall what it shows is in full.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub data: String,
    pub width: u32,
    pub height: u32,
    pub of: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Got {
    pub said: Said,
    /// It was not there in full yet.
    pub loading: bool,
    /// It sends its visitors on to this address, of another site: that is not
    /// opened ([`Stay`]).
    pub leads_to: Option<String>,
    pub picture: Option<Picture>,
}

#[derive(Debug)]
pub enum Failed {
    /// The browser could not open it (`net::ERR_…`).
    Net(String),
    /// It went on to this address, which does not open.
    WentOn(String),
    /// The browser does not go through the gate.
    Elsewhere,
    /// It is a file of this type, no page.
    File(String),
    /// The selector is none.
    Selector,
    Browser(Fault),
}

impl From<Fault> for Failed {
    fn from(f: Fault) -> Self {
        Self::Browser(f)
    }
}

fn text<'a>(v: &'a Value, at: &str) -> Option<&'a str> {
    v.pointer(at).and_then(Value::as_str)
}

/// Whether a browser shows this as a page.
fn is_page(mime: &str) -> bool {
    let mime = mime.to_ascii_lowercase();
    mime.is_empty() || mime.starts_with("text/") || mime.contains("xml") || mime.contains("json")
}

/// Reads `want` in a browser that has just started.
pub async fn read(cdp: &mut Cdp, want: &Want, times: Times) -> Result<Got, Failed> {
    let frame = tab(cdp).await?;
    let owner = owner_of(cdp, &want.url).await;
    cdp.stay = Stay::at(&frame, &want.url, owner);
    let pages = json!({ "patterns": [{ "urlPattern": "*", "resourceType": "Document" }] });
    cdp.ask("Fetch.enable", pages).await?;

    let until = Instant::now() + times.load;
    let open = json!({ "url": want.url });
    let opened = cdp.ask("Page.navigate", open).await?;
    if opened.get("isDownload").and_then(Value::as_bool) == Some(true) {
        return Err(Failed::File(String::new()));
    }
    if let Some(why) = text(&opened, "/errorText") {
        let leads_to = cdp.stay.leads_to.take();
        let to = leads_to.ok_or_else(|| Failed::Net(why.to_string()))?;
        return Ok(only_leads(want, to));
    }
    let loader = text(&opened, "/loaderId").map(str::to_string);
    let loading = settled(cdp, &frame, loader, until, times).await?;

    // What waits for being seen comes too. (Nothing is lost when it does not.)
    if run(cdp, &frame, "mcPage.wake()").await.is_ok() {
        cdp.wait(times.after).await?;
    }
    let read = format!("mcPage.page({})", json!(want.selector));
    let until = Instant::now() + times.element;
    let said = loop {
        let said = run(cdp, &frame, &read).await?;
        let said: Said = serde_json::from_value(said)
            .map_err(|e| Failed::Browser(Fault::Said(e.to_string())))?;
        // (However it got there: that was not asked for.)
        let site = site_of(&said.url);
        if !site.is_empty() && site != cdp.stay.site {
            return Ok(only_leads(want, said.url));
        }
        if !is_page(&said.kind) {
            return Err(Failed::File(said.kind));
        }
        if said.invalid {
            return Err(Failed::Selector);
        }
        // (It may have its words by a way of its own, that Chrome does not count as
        // loading. One that sends its visitors away, or says no, has none to come.)
        let to_come = said.blank && cdp.stay.leads_to.is_none() && said.status < 400;
        if !(said.missing || to_come) || Instant::now() >= until {
            break said;
        }
        cdp.wait(times.after).await?;
    };
    let gone = cdp.stay.leads_to.is_some() && said.blank;
    // (Its text is not lost with its picture.)
    let picture = match want.picture && !said.missing && !gone {
        true => tokio::time::timeout(times.picture, picture_of(cdp, said.place)).await,
        false => Ok(Ok(None)),
    };
    let picture = picture.ok().and_then(Result::ok).flatten();
    Ok(Got {
        said,
        loading,
        leads_to: cdp.stay.leads_to.take(),
        picture,
    })
}

/// There is nothing of `want` but that it leads to another site.
fn only_leads(want: &Want, to: String) -> Got {
    let said = Said {
        url: want.url.clone(),
        blank: true,
        ..Said::default()
    };
    Got {
        said,
        leads_to: Some(to),
        ..Got::default()
    }
}

/// An empty tab, as a page is to be opened in; its frame. Nobody is there for what
/// a page may want of a person, so it is told no, or never gets to ask.
async fn tab(cdp: &mut Cdp) -> Result<String, Fault> {
    let blank = json!({ "url": "about:blank" });
    let tab = cdp.ask_browser("Target.createTarget", blank).await?;
    let tab = json!({ "targetId": tab["targetId"], "flatten": true });
    let page = cdp.ask_browser("Target.attachToTarget", tab).await?;
    cdp.page = text(&page, "/sessionId").map(str::to_string);
    // It reads: nothing it is offered is kept.
    let deny = json!({ "behavior": "deny" });
    cdp.ask_browser("Browser.setDownloadBehavior", deny).await?;
    let window = json!({
        "width": WIDTH, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": false,
    });
    for (what, how) in [
        ("Page.enable", json!({})),
        ("Page.setLifecycleEventsEnabled", json!({ "enabled": true })),
        ("Emulation.setDeviceMetricsOverride", window),
        // (Not as this computer happens to be set just then: dark in the evening.)
        (
            "Emulation.setEmulatedMedia",
            json!({ "features": [{ "name": "prefers-color-scheme", "value": "light" }] }),
        ),
        // The system's own window for a key or a fingerprint does not open.
        ("WebAuthn.enable", json!({ "enableUI": false })),
        // (Some pages print themselves: no printer is asked for them.)
        (
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": "window.print = () => {};" }),
        ),
    ] {
        cdp.ask(what, how).await?;
    }
    let tree = cdp.ask("Page.getFrameTree", json!({})).await?;
    let frame = text(&tree, "/frameTree/frame/id").unwrap_or_default();
    Ok(frame.to_string())
}

/// The domain `url` belongs to with all below it, by the browser's own list of the
/// ones where anybody may have a name (`co.uk`, `github.io`): the shortest that it
/// keeps a cookie for; empty when there is none. (They are gone again before a page
/// is opened.)
async fn owner_of(cdp: &mut Cdp, url: &str) -> String {
    let site = site_of(url);
    let parts: Vec<&str> = site.split('.').collect();
    let of = |n: usize| format!(".{}", parts[n..].join("."));
    for domain in (0..parts.len().saturating_sub(1)).rev().take(8).map(of) {
        let cookie = json!({ "name": "mc", "value": "1", "url": url, "domain": domain });
        let _ = cdp.ask("Network.setCookie", cookie).await;
    }
    let all = json!({ "urls": [url] });
    let kept = cdp.ask("Network.getCookies", all).await.unwrap_or_default();
    let _ = cdp.ask("Network.clearBrowserCookies", json!({})).await;
    let kept = kept["cookies"].as_array().into_iter().flatten();
    // (With its dot: for all below it, too.)
    let kept = kept.filter_map(|c| text(c, "/domain")?.strip_prefix('.'));
    let owner = kept.min_by_key(|d| d.len()).map(str::to_string);
    owner.unwrap_or_default()
}

/// Waits until the page in `frame` is there, and nothing more is on its way for a
/// moment. One that goes on to another address is waited for there. Whether
/// something was still on its way: the last one or two things are waited for only
/// so long (some pages keep asking their server), and all of it until `until`.
async fn settled(
    cdp: &mut Cdp,
    frame: &str,
    mut loader: Option<String>,
    until: Instant,
    times: Times,
) -> Result<bool, Failed> {
    // Since when nothing, or at most two things, are on their way.
    let (mut rests, mut few): (Option<Instant>, Option<Instant>) = (None, None);
    // On its way to another address: what is there no longer counts.
    let mut leaving = false;
    loop {
        let there = [
            rests.map(|at| at + times.quiet),
            few.map(|at| at + times.patience),
        ];
        let there = there.into_iter().flatten().filter(|_| !leaving).min();
        let wait = there.map_or(until, |at| at.min(until));
        let Ok(event) = tokio::time::timeout_at(wait, cdp.event()).await else {
            return Ok(leaving || rests.is_none());
        };
        let event = event?;
        let p = &event.params;
        let main = text(p, "/frameId") == Some(frame);
        match event.method.as_str() {
            "Page.frameNavigated" if text(p, "/frame/id") == Some(frame) => {
                if let Some(address) = text(p, "/frame/unreachableUrl") {
                    return Err(Failed::WentOn(address.to_string()));
                }
                loader = text(p, "/frame/loaderId").map(str::to_string);
                (rests, few, leaving) = (None, None, false);
            }
            "Page.frameRequestedNavigation" if main => {
                let here = text(p, "/disposition").is_none_or(|d| d == "currentTab");
                leaving = leaving || here;
            }
            // Nothing came of that: another site, or a file. Chrome may say no more
            // of such a page, and what it shows beside that has a little time.
            "Page.frameStoppedLoading" if main && leaving => {
                leaving = false;
                rests = rests.or(Some(Instant::now() + times.after));
            }
            "Page.lifecycleEvent" if main && text(p, "/loaderId") == loader.as_deref() => {
                let now = Some(Instant::now());
                match text(p, "/name") {
                    Some("networkAlmostIdle") => few = few.or(now),
                    Some("networkIdle") => rests = rests.or(now),
                    _ => {}
                }
            }
            "Inspector.targetCrashed" => {
                return Err(Fault::Said("the page crashed".into()).into());
            }
            _ => {}
        }
    }
}

/// Runs `what` (of `mcPage`) in the page: again when that has just gone on to
/// another address.
async fn run(cdp: &mut Cdp, frame: &str, what: &str) -> Result<Value, Fault> {
    let mut tries = 0;
    loop {
        match run_once(cdp, frame, what).await {
            Err(Fault::Said(_)) if tries < 3 => {
                tries += 1;
                cdp.wait(Duration::from_millis(300)).await?;
            }
            done => return done,
        }
    }
}

async fn run_once(cdp: &mut Cdp, frame: &str, what: &str) -> Result<Value, Fault> {
    let world = json!({ "frameId": frame, "worldName": "mother-claude" });
    let world = cdp.ask("Page.createIsolatedWorld", world).await?;
    let does = json!({
        "expression": format!("{READER}\n{what}"),
        "contextId": world["executionContextId"],
        "returnByValue": true,
        "awaitPromise": true,
    });
    let mut done = cdp.ask("Runtime.evaluate", does).await?;
    if let Some(e) = done.get("exceptionDetails") {
        let said = text(e, "/exception/description").or_else(|| text(e, "/text"));
        let said = said.unwrap_or("it could not be read");
        return Err(Fault::Said(said.lines().next().unwrap_or("").to_string()));
    }
    Ok(done["result"]["value"].take())
}

/// A picture of what is at `place`, from its top; `None`: there is nothing to
/// see.
async fn picture_of(cdp: &mut Cdp, place: Place) -> Result<Option<Picture>, Fault> {
    let width = place.width.min(f64::from(WIDTH)).floor();
    let height = place.height.min(PICTURE_HEIGHT).floor();
    if width < 1.0 || height < 1.0 {
        return Ok(None);
    }
    let shot = json!({
        "format": "jpeg",
        "quality": 80,
        "captureBeyondViewport": true,
        "clip": {
            "x": place.x.max(0.0), "y": place.y.max(0.0),
            "width": width, "height": height, "scale": 1,
        },
    });
    let mut shot = cdp.ask("Page.captureScreenshot", shot).await?;
    let Value::String(data) = shot["data"].take() else {
        return Ok(None);
    };
    Ok(Some(Picture {
        data,
        width: width as u32,
        height: height as u32,
        of: place.height.ceil() as u32,
    }))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::pages::cdp::{In, Out};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    /// What a page is, for a browser that is none.
    #[derive(Clone, Debug)]
    pub struct Shown {
        pub opened: Value,
        /// What happens as it loads (what it asks for first, before it is opened).
        pub events: Vec<(&'static str, Value)>,
        /// What the reader says, one look after the other (the last one stays).
        pub said: Vec<Value>,
    }

    pub const FRAME: &str = "F1";

    pub fn life(name: &str, loader: &str) -> (&'static str, Value) {
        let p = json!({ "frameId": FRAME, "loaderId": loader, "name": name });
        ("Page.lifecycleEvent", p)
    }

    /// The page asks to go on, or stops loading.
    pub fn frame(what: &'static str) -> (&'static str, Value) {
        (what, json!({ "frameId": FRAME }))
    }

    pub fn navigated(loader: &str) -> (&'static str, Value) {
        let frame = json!({ "id": FRAME, "loaderId": loader });
        ("Page.frameNavigated", json!({ "frame": frame }))
    }

    /// It is about to ask for `url`, in its own frame.
    pub fn asks_for(url: &str) -> (&'static str, Value) {
        let request = json!({ "url": url });
        let p = json!({ "requestId": url, "frameId": FRAME, "request": request });
        ("Fetch.requestPaused", p)
    }

    impl Default for Shown {
        fn default() -> Self {
            Self {
                opened: json!({ "frameId": FRAME, "loaderId": "L1", "isDownload": false }),
                events: vec![life("load", "L1"), life("networkIdle", "L1")],
                said: vec![json!({
                    "title": "Docs", "url": "https://docs.test/", "content": "# Docs\n\nHello.",
                    "status": 200, "kind": "text/html",
                    "box": { "x": 0, "y": 0, "width": 1280, "height": 5000 },
                })],
            }
        }
    }

    /// What it was asked for (on a way around) was answered with `status`.
    pub fn answered(url: &str, status: u16) -> (&'static str, Value) {
        let (what, mut p) = asks_for(url);
        p["responseStatusCode"] = json!(status);
        (what, p)
    }

    /// A browser that shows `shown`: its two streams, and what it was asked.
    pub fn browser(shown: Shown) -> (Out, In, tokio::sync::mpsc::UnboundedReceiver<Value>) {
        let (ours, theirs) = tokio::io::duplex(1 << 20);
        let (input, out) = tokio::io::split(ours);
        let (tell, asked) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(answer(theirs, shown, tell));
        (Box::new(out), Box::new(input), asked)
    }

    async fn answer(
        stream: DuplexStream,
        mut shown: Shown,
        tell: tokio::sync::mpsc::UnboundedSender<Value>,
    ) {
        let (input, mut out) = tokio::io::split(stream);
        let mut input = BufReader::new(input);
        loop {
            let mut read = Vec::new();
            if input.read_until(0, &mut read).await.unwrap_or(0) == 0 {
                return;
            }
            read.pop();
            let m: Value = serde_json::from_slice(&read).unwrap();
            let method = m["method"].as_str().unwrap().to_string();
            let mut events = Vec::new();
            let result = match method.as_str() {
                "Target.createTarget" => json!({ "targetId": "T1" }),
                "Target.attachToTarget" => json!({ "sessionId": "S1" }),
                "Page.navigate" => {
                    events = std::mem::take(&mut shown.events);
                    shown.opened.clone()
                }
                "Page.getFrameTree" => json!({ "frameTree": { "frame": { "id": FRAME } } }),
                "Network.getCookies" => json!({ "cookies": [
                    { "domain": ".www.docs.test" }, { "domain": ".docs.test" },
                ] }),
                "Page.createIsolatedWorld" => json!({ "executionContextId": 7 }),
                "Runtime.evaluate" => {
                    let does = m["params"]["expression"].as_str().unwrap();
                    let does = does.lines().last().unwrap();
                    let value = match does.starts_with("mcPage.page(") {
                        true if shown.said.len() > 1 => shown.said.remove(0),
                        true => shown.said[0].clone(),
                        false => Value::Null,
                    };
                    json!({ "result": { "value": value } })
                }
                // (One that is never drawn gets no answer.)
                "Page.captureScreenshot" if shown.said[0]["undrawn"] == true => continue,
                "Page.captureScreenshot" => json!({ "data": "SlBFRw==" }),
                _ => json!({}),
            };
            let event =
                |(method, params)| json!({ "method": method, "params": params, "sessionId": "S1" });
            let asks = |e: &&(&str, Value)| e.0 == "Fetch.requestPaused";
            let first = events.iter().take_while(asks).count();
            let mut say: Vec<Value> = events.into_iter().map(event).collect();
            say.insert(first, json!({ "id": m["id"], "result": result }));
            let _ = tell.send(m);
            for v in say {
                let mut bytes = v.to_string().into_bytes();
                bytes.push(0);
                // (Told no more, it may still tell.)
                let _ = out.write_all(&bytes).await;
            }
        }
    }

    /// Short ones.
    pub fn times() -> Times {
        Times {
            load: Duration::from_millis(700),
            quiet: Duration::from_millis(60),
            patience: Duration::from_millis(200),
            after: Duration::from_millis(20),
            element: Duration::from_millis(400),
            picture: Duration::from_millis(300),
        }
    }

    pub fn want() -> Want {
        Want {
            url: "https://docs.test/".into(),
            ..Want::default()
        }
    }

    async fn reading(shown: Shown, want: Want) -> (Result<Got, Failed>, Vec<Value>) {
        let (out, input, mut asked) = browser(shown);
        let mut cdp = Cdp::new(out, input);
        let got = read(&mut cdp, &want, times()).await;
        drop(cdp);
        let mut all = Vec::new();
        while let Some(m) = asked.recv().await {
            all.push(m);
        }
        (got, all)
    }

    #[tokio::test]
    async fn a_page_is_read_once_it_is_there() {
        let picture = Want {
            picture: true,
            ..want()
        };
        let (got, asked) = reading(Shown::default(), picture).await;
        let got = got.unwrap();
        assert_eq!((got.said.title.as_str(), got.said.status), ("Docs", 200));
        assert_eq!(got.said.content, "# Docs\n\nHello.");
        assert_eq!((got.loading, got.leads_to), (false, None));
        // The top of a page that is longer.
        let picture = got.picture.unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.of),
            (1280, 2400, 5000)
        );
        // One that is never drawn is read all the same.
        let mut undrawn = Shown::default();
        undrawn.said[0]["undrawn"] = json!(true);
        let both = Want {
            picture: true,
            ..want()
        };
        let got = reading(undrawn, both).await.0.unwrap();
        assert_eq!((got.said.title.as_str(), got.picture), ("Docs", None));
        // What the page is told goes to its own session, the rest to the browser.
        let at = |method: &str| asked.iter().position(|m| m["method"] == method).unwrap();
        let of = |method: &str| &asked[at(method)];
        assert_eq!(of("Page.navigate")["sessionId"], "S1");
        assert_eq!(of("Page.navigate")["params"]["url"], "https://docs.test/");
        assert!(of("Browser.setDownloadBehavior").get("sessionId").is_none());
        assert_eq!(
            of("Browser.setDownloadBehavior")["params"]["behavior"],
            "deny"
        );
        assert_eq!(of("Runtime.evaluate")["params"]["contextId"], 7);
        // Before it is opened: nothing of the system's opens for it, and it is
        // asked about before each page it goes to.
        for first in [
            "Fetch.enable",
            "WebAuthn.enable",
            "Emulation.setEmulatedMedia",
            "Page.addScriptToEvaluateOnNewDocument",
        ] {
            assert!(at(first) < at("Page.navigate"), "{first}");
        }
        assert!(!asked
            .iter()
            .any(|m| m["method"] == "Page.handleJavaScriptDialog"));
    }

    #[tokio::test]
    async fn one_that_goes_elsewhere_or_never_rests_is_waited_for() {
        // Sent on once it was there: what the first page says after that no longer
        // counts, and the second one does.
        let shown = Shown {
            events: vec![
                life("load", "L1"),
                frame("Page.frameRequestedNavigation"),
                life("networkAlmostIdle", "L1"),
                life("networkIdle", "L1"),
                navigated("L2"),
                life("networkIdle", "L1"),
                life("load", "L2"),
                ("Page.javascriptDialogOpening", json!({ "type": "confirm" })),
            ],
            ..Shown::default()
        };
        let (got, asked) = reading(shown.clone(), want()).await;
        assert!(got.unwrap().loading, "the second page never came to rest");
        // A page that asks something hears no.
        let dialog = |m: &&Value| m["method"] == "Page.handleJavaScriptDialog";
        let dialog = asked.iter().find(dialog).expect("it is answered");
        assert_eq!(dialog["params"]["accept"], false);
        let mut rests = shown.clone();
        rests.events.push(life("networkIdle", "L2"));
        assert!(!reading(rests, want()).await.0.unwrap().loading);
        // One that keeps asking its server is there all the same, a while later.
        let mut asks = shown;
        asks.events.push(life("networkAlmostIdle", "L2"));
        let began = Instant::now();
        assert!(reading(asks, want()).await.0.unwrap().loading);
        let took = began.elapsed();
        assert!(took >= times().patience && took < times().load, "{took:?}");

        // It wanted to go on, and nothing came of that (a file): it is there.
        let stays = Shown {
            events: vec![
                life("load", "L1"),
                life("networkIdle", "L1"),
                frame("Page.frameRequestedNavigation"),
                frame("Page.frameStoppedLoading"),
            ],
            ..Shown::default()
        };
        let began = Instant::now();
        assert!(!reading(stays, want()).await.0.unwrap().loading);
        assert!(began.elapsed() < times().load);

        // It never gets there: read as it stands, and that is said.
        let shown = Shown {
            events: vec![life("init", "L1")],
            ..Shown::default()
        };
        assert!(reading(shown, want()).await.0.unwrap().loading);

        // Sent on to an address that does not open.
        let gone =
            json!({ "id": FRAME, "loaderId": "L2", "unreachableUrl": "https://docs.test/x" });
        let shown = Shown {
            events: vec![("Page.frameNavigated", json!({ "frame": gone }))],
            ..Shown::default()
        };
        let got = reading(shown, want()).await.0;
        assert!(matches!(got, Err(Failed::WentOn(to)) if to == "https://docs.test/x"));
    }

    #[tokio::test]
    async fn another_site_is_named_and_not_opened() {
        // At once, by its server: there is no page.
        let shown = Shown {
            opened: json!({ "frameId": FRAME, "errorText": "net::ERR_ABORTED" }),
            events: vec![asks_for("https://other.test/a?b=1")],
            ..Shown::default()
        };
        let (got, asked) = reading(shown, want()).await;
        let got = got.unwrap();
        assert_eq!(got.leads_to.as_deref(), Some("https://other.test/a?b=1"));
        assert_eq!(
            (got.said.url.as_str(), got.said.content),
            ("https://docs.test/", "".into())
        );
        assert!(asked.iter().any(|m| m["method"] == "Fetch.failRequest"));
        assert!(!asked.iter().any(|m| m["method"] == "Runtime.evaluate"));
        // Later, by its script: it stays, and is read.
        let shown = Shown {
            events: vec![
                asks_for("https://www.docs.test/"),
                life("load", "L1"),
                frame("Page.frameRequestedNavigation"),
                asks_for("https://other.test/"),
                life("networkIdle", "L1"),
                frame("Page.frameStoppedLoading"),
            ],
            ..Shown::default()
        };
        let got = reading(shown, want()).await.0.unwrap();
        assert_eq!(got.leads_to.as_deref(), Some("https://other.test/"));
        assert_eq!((got.said.title.as_str(), got.loading), ("Docs", false));
        // While it was still being read by the browser, which says no more of it.
        let shown = Shown {
            events: vec![
                asks_for("https://docs.test/"),
                frame("Page.frameRequestedNavigation"),
                asks_for("https://other.test/"),
                frame("Page.frameStoppedLoading"),
            ],
            ..Shown::default()
        };
        let began = Instant::now();
        let got = reading(shown, want()).await.0.unwrap();
        assert!(began.elapsed() < times().load && !got.loading);
        assert_eq!(got.leads_to.as_deref(), Some("https://other.test/"));
        // By way of another of the same owner's, and back.
        let shown = Shown {
            events: vec![
                asks_for("https://docs.test/"),
                asks_for("https://idp.docs.test/check"),
                answered("https://idp.docs.test/check", 302),
                asks_for("https://docs.test/?seen=1"),
                life("networkIdle", "L1"),
            ],
            ..Shown::default()
        };
        let (got, asked) = reading(shown, want()).await;
        let got = got.unwrap();
        assert_eq!((got.said.title.as_str(), got.leads_to), ("Docs", None));
        // (What was asked about owners is forgotten before that.)
        let at = |method: &str| asked.iter().position(|m| m["method"] == method).unwrap();
        assert!(at("Network.clearBrowserCookies") < at("Page.navigate"));
        // A page of that other host's is not opened.
        let shown = Shown {
            opened: json!({ "frameId": FRAME, "errorText": "net::ERR_ABORTED" }),
            events: vec![
                asks_for("https://idp.docs.test/check"),
                answered("https://idp.docs.test/check", 200),
            ],
            ..Shown::default()
        };
        let got = reading(shown, want()).await.0.unwrap();
        assert_eq!(got.leads_to.as_deref(), Some("https://idp.docs.test/check"));
        // Another site's page that came without a question is not handed over.
        let mut came = Shown::default();
        came.said[0]["url"] = json!("https://other.test/b");
        let got = reading(came, want()).await.0.unwrap();
        assert_eq!(got.leads_to.as_deref(), Some("https://other.test/b"));
        assert_eq!((got.said.content, got.picture), (String::new(), None));
    }

    #[tokio::test]
    async fn what_is_no_page_says_what_it_is() {
        let net = Shown {
            opened: json!({ "frameId": FRAME, "errorText": "net::ERR_NAME_NOT_RESOLVED" }),
            ..Shown::default()
        };
        let got = reading(net, want()).await.0;
        assert!(matches!(got, Err(Failed::Net(e)) if e.ends_with("NOT_RESOLVED")));
        let mut pdf = Shown::default();
        pdf.said[0]["kind"] = json!("application/pdf");
        let got = reading(pdf, want()).await.0;
        assert!(matches!(got, Err(Failed::File(t)) if t == "application/pdf"));
        let zip = Shown {
            opened: json!({
                "frameId": FRAME, "errorText": "net::ERR_ABORTED", "isDownload": true,
            }),
            ..Shown::default()
        };
        assert!(matches!(reading(zip, want()).await.0, Err(Failed::File(_))));
        for mime in [
            "",
            "text/plain",
            "application/json",
            "application/xhtml+xml",
            "image/svg+xml",
        ] {
            assert!(is_page(mime), "{mime}");
        }
        assert!(!is_page("image/png") && !is_page("application/zip"));
    }

    #[tokio::test]
    async fn an_element_is_waited_for() {
        let said = |v: Value| {
            let mut said = Shown::default().said[0].clone();
            said.as_object_mut()
                .unwrap()
                .extend(v.as_object().unwrap().clone());
            said
        };
        let part = Want {
            selector: Some("#price \"x\"".into()),
            ..want()
        };
        let late = Shown {
            said: vec![
                said(json!({ "missing": true })),
                said(json!({ "content": "12 €" })),
            ],
            ..Shown::default()
        };
        let (got, asked) = reading(late, part.clone()).await;
        assert_eq!(got.unwrap().said.content, "12 €");
        let looked = asked.iter().rfind(|m| m["method"] == "Runtime.evaluate");
        let looked = looked.unwrap()["params"]["expression"].as_str().unwrap();
        assert!(
            looked.ends_with(r##"mcPage.page("#price \"x\"")"##),
            "quoted"
        );
        let never = Shown {
            said: vec![said(json!({ "missing": true }))],
            ..Shown::default()
        };
        assert!(reading(never, part.clone()).await.0.unwrap().said.missing);
        let none = Shown {
            said: vec![said(json!({ "invalid": true }))],
            ..Shown::default()
        };
        assert!(matches!(reading(none, part).await.0, Err(Failed::Selector)));
    }

    /// Its words may come by a way of their own: a page without any is looked at
    /// again for a while.
    #[tokio::test]
    async fn a_page_without_words_is_looked_at_again() {
        let mut late = Shown::default();
        let mut empty = late.said[0].clone();
        empty["content"] = json!("# Docs");
        empty["blank"] = json!(true);
        late.said.insert(0, empty.clone());
        let (got, asked) = reading(late, want()).await;
        assert_eq!(got.unwrap().said.content, "# Docs\n\nHello.");
        let looks = |asked: &[Value]| {
            let looks = asked.iter().filter(|m| m["method"] == "Runtime.evaluate");
            looks.count()
        };
        assert_eq!(looks(&asked), 3, "once down the page, twice at it");
        // Not one that says no, nor one that sends its visitors away.
        for (status, asks) in [(404, None), (200, Some(asks_for("https://other.test/")))] {
            let mut none = Shown::default();
            none.events.extend(asks);
            none.said = vec![empty.clone()];
            none.said[0]["status"] = json!(status);
            let picture = Want {
                picture: true,
                ..want()
            };
            let (got, asked) = reading(none, picture).await;
            let got = got.unwrap();
            assert_eq!((looks(&asked), got.said.blank), (2, true));
            // (Of a page there is a picture; of what only sends one on there is none.)
            assert_eq!(got.picture.is_some(), status == 404);
        }
    }

    #[tokio::test]
    async fn a_browser_that_ends_is_no_page() {
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        drop(theirs);
        let (input, out) = tokio::io::split(ours);
        let mut cdp = Cdp::new(Box::new(out), Box::new(input));
        let got = read(&mut cdp, &want(), times()).await;
        assert!(matches!(got, Err(Failed::Browser(Fault::Gone(_)))));
    }
}
