use std::io;
use std::net::IpAddr;

use serde_json::json;

use super::read::tests::{asks_for, browser, life, times, Shown, FRAME};
use super::*;
use crate::server::push::endpoint::{BoxFut, HostLookup};
use crate::state::{Inner, ServerConfig};

const SESSION: &str = "11111111-1111-4222-8333-444455556666";

fn state() -> AppState {
    let home = crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-none"));
    let auth = crate::server::auth::Auth::ephemeral();
    let config = ServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
    };
    Inner::new(home, config, auth)
}

/// `docs.test` is a public address, `router.test` one of the home's.
struct Names;

impl HostLookup for Names {
    fn lookup(&self, host: String) -> BoxFut<io::Result<Vec<IpAddr>>> {
        Box::pin(async move {
            match host.as_str() {
                "docs.test" => Ok(vec![IpAddr::from([93, 184, 215, 14])]),
                "router.test" => Ok(vec![IpAddr::from([192, 168, 1, 1])]),
                _ => Err(io::Error::other("no such name")),
            }
        })
    }
}

/// A browser that shows `shown`, and asks its way out for `leads_to` first, as a
/// real one does.
fn shows(state: &AppState, shown: Shown, leads_to: &'static str) {
    let stand_in: StandIn = Arc::new(move |port| {
        let shown = shown.clone();
        if !leads_to.is_empty() {
            // (Before the page is there: its first request.)
            let mut to = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let ask = format!("CONNECT {leads_to}:443 HTTP/1.1\r\n\r\n");
            io::Write::write_all(&mut to, ask.as_bytes()).unwrap();
            to.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let _ = io::Read::read(&mut to, &mut [0; 64]);
        }
        let (out, input, _) = browser(shown);
        (out, input)
    });
    let ways = Ways {
        lookup: Arc::new(Names),
        ..Ways::default()
    };
    state.pages.use_browser(stand_in, ways, times());
}

async fn call(state: &AppState, args: Value) -> Result<ToolOutput, ToolError> {
    let caller = Caller {
        session_id: Some(SESSION.into()),
        owned: true,
        ..Caller::default()
    };
    let ctx = ToolCtx {
        state: state.clone(),
        caller,
    };
    page_read(ctx, args).await
}

fn text(out: &ToolOutput) -> String {
    let texts = out.content.iter().filter_map(|c| match c {
        Content::Text { text } => Some(text.as_str()),
        Content::Image { .. } => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

#[test]
fn it_is_known_however_a_session_names_it() {
    for tool in [
        "page_read",
        "mcp__plugin_mother-claude_mc__page_read",
        "mcp__mother_claude__page_read",
    ] {
        assert!(is_tool(tool), "{tool}");
        assert_eq!(crate::pending::rules::family_of(tool), "WebFetch");
    }
    for tool in ["mcp__other__page_read", "browser_read", "WebFetch"] {
        assert!(!is_tool(tool), "{tool}");
    }
    assert!(crate::mcp::registry().get(TOOL).is_some());
    assert!(crate::chatgpt::tools::offers(TOOL));
}

#[test]
fn it_takes_the_address_of_a_page_and_no_other() {
    for (raw, url) in [
        ("https://docs.rs/tokio", "https://docs.rs/tokio"),
        ("docs.rs/tokio", "https://docs.rs/tokio"),
        ("http://example.org", "http://example.org/"),
    ] {
        assert_eq!(address(raw).unwrap(), url);
    }
    for no in [
        "file:///etc/passwd",
        "chrome://settings",
        "javascript:alert(1)",
        "https://me:secret@example.org/",
        "data://text/html,x",
        "https://",
    ] {
        let e = address(no).unwrap_err();
        assert_eq!(e.code, "invalid_arguments", "{no}");
        assert!(!e.message.contains("secret"));
    }
    let asked = Asked::read(&json!({ "url": "docs.rs", "maxChars": 9, "selector": " " })).unwrap();
    assert_eq!((asked.chars, asked.want.selector), (100, None));
    for no in [
        json!({}),
        json!({ "url": 3 }),
        json!({ "url": "docs.rs", "picture": "yes" }),
        json!({ "url": "docs.rs", "from": -1 }),
        json!({ "url": "docs.rs", "selector": "x".repeat(2_000) }),
    ] {
        assert!(Asked::read(&no).is_err(), "{no}");
    }
}

#[tokio::test]
async fn a_public_page_is_read_and_noted_without_its_query() {
    let st = state();
    // Without a browser for it there is no such tool.
    assert!(!st.pages.can_read() && !crate::mcp::sessions::listed(&st, TOOL));
    let e = call(&st, json!({ "url": "docs.test" })).await.unwrap_err();
    assert_eq!(e.code, "no_browser");

    shows(&st, Shown::default(), "");
    assert!(crate::mcp::sessions::listed(&st, TOOL));
    let args = json!({ "url": "https://docs.test/?token=abc", "picture": true });
    let out = call(&st, args).await.unwrap();
    let said = text(&out);
    assert!(
        said.starts_with("Page: Docs — https://docs.test/\n\n# Docs\n\nHello."),
        "{said}"
    );
    assert!(
        said.contains("shows the first 2400 of its 5000 pixels"),
        "{said}"
    );
    let picture =
        |c: &Content| matches!(c, Content::Image { mime_type, .. } if mime_type == "image/jpeg");
    assert!(out.content.iter().any(picture));
    let noted = st.extension.activity.recent(Some(SESSION), 9);
    assert_eq!(
        (noted[0].tool.as_str(), noted[0].outcome.as_str()),
        (TOOL, "ok")
    );
    assert_eq!(noted[0].page.as_deref(), Some("https://docs.test"));
    assert_eq!(noted[1].code.as_deref(), Some("no_browser"));

    // A part of a long one, and where to go on.
    let args = json!({ "url": "docs.test", "from": 8, "maxChars": 100 });
    let said = text(&call(&st, args).await.unwrap());
    assert!(said.ends_with("\n\nHello."), "{said}");
    let mut long = Shown::default();
    long.said[0]["content"] = json!("é".repeat(250));
    shows(&st, long, "");
    let args = json!({ "url": "docs.test", "from": 100, "maxChars": 100 });
    let said = text(&call(&st, args).await.unwrap());
    assert!(said.contains(&format!("\n\n{}\n\n", "é".repeat(100))));
    assert!(
        said.ends_with("(200 of 250 characters: go on with from: 200)"),
        "{said}"
    );
}

// (The stand-in waits for the gate, which needs a thread of its own then.)
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_not_public_or_not_there_says_so() {
    let st = state();
    let tunnel = |url: &str| Shown {
        opened: json!({ "frameId": FRAME, "errorText": "net::ERR_TUNNEL_CONNECTION_FAILED", "url": url }),
        ..Shown::default()
    };
    // It leads to something at home, also by way of another address.
    for url in ["https://router.test/admin?x=1", "https://docs.test/go"] {
        shows(&st, tunnel(url), "router.test");
        let e = call(&st, json!({ "url": url })).await.unwrap_err();
        assert_eq!(e.code, "not_public", "{url}");
        assert!(
            e.message.starts_with("router.test is on this computer"),
            "{e:?}"
        );
        let noted = st.extension.activity.recent(None, 1).remove(0);
        assert_eq!(
            (noted.outcome.as_str(), noted.page.is_some()),
            ("refused", true)
        );
    }
    // Without encryption the shut gate shows as an empty page.
    let mut shut = Shown::default();
    shut.said[0]["status"] = json!(403);
    shut.said[0]["url"] = json!("http://router.test/");
    shut.said[0]["content"] = json!("");
    shows(&st, shut, "router.test");
    let e = call(&st, json!({ "url": "http://router.test/" })).await;
    assert_eq!(e.unwrap_err().code, "not_public");
    shows(&st, tunnel(""), "nowhere.test");
    let e = call(&st, json!({ "url": "https://nowhere.test" })).await;
    assert_eq!(e.unwrap_err().code, "no_such_site");
    let bad = Shown {
        opened: json!({ "frameId": FRAME, "errorText": "net::ERR_CERT_DATE_INVALID" }),
        ..Shown::default()
    };
    shows(&st, bad, "");
    let e = call(&st, json!({ "url": "https://docs.test" }))
        .await
        .unwrap_err();
    assert_eq!(e.code, "not_secure");

    // A page that turns such visitors away is told, with what may help.
    let mut away = Shown::default();
    away.said[0]["status"] = json!(403);
    away.said[0]["content"] = json!("Just a moment…");
    shows(&st, away, "");
    let said = text(&call(&st, json!({ "url": "docs.test" })).await.unwrap());
    assert!(
        said.contains("(HTTP 403)") && said.contains("browser_ tools"),
        "{said}"
    );
}

/// A permission is for one site: what it leads to is asked for by its own name.
#[tokio::test]
async fn a_page_that_sends_on_to_another_site_says_where_to() {
    let st = state();
    let there = Shown {
        opened: json!({ "frameId": FRAME, "errorText": "net::ERR_ABORTED" }),
        events: vec![asks_for("https://other.test/a?b=1")],
        ..Shown::default()
    };
    shows(&st, there, "");
    let args = json!({ "url": "docs.test/go", "picture": true });
    let out = call(&st, args).await.unwrap();
    assert_eq!(
        text(&out),
        "Page: https://docs.test/go\nIt sends its visitors on to another site: call page_read \
         with https://other.test/a?b=1 to read what is there."
    );
    let noted = st.extension.activity.recent(None, 1).remove(0);
    assert_eq!(noted.page.as_deref(), Some("https://docs.test/go"));
    // Its own words are told too, when it has some.
    let mut later = Shown {
        events: vec![asks_for("https://other.test/"), life("networkIdle", "L1")],
        ..Shown::default()
    };
    later.said[0]["content"] = json!("We have moved.");
    shows(&st, later, "");
    let said = text(&call(&st, json!({ "url": "docs.test" })).await.unwrap());
    assert!(
        said.contains("call page_read with https://other.test/ to"),
        "{said}"
    );
    assert!(said.ends_with("\n\nWe have moved."), "{said}");
}

/// Where an administrator chose the browser's way to the web, it is sent nowhere.
#[tokio::test]
async fn a_browser_that_goes_another_way_opens_nothing() {
    let soon = Duration::from_millis(200);
    let gate = Gate::open(Ways::default()).await.unwrap();
    let (out, input, mut asked) = browser(Shown::default());
    let mut cdp = Cdp::new(out, input);
    let went = through(&mut cdp, &gate, soon).await;
    assert!(matches!(went, Err(Failed::Elsewhere)));
    let e = because(Failed::Elsewhere, &Want::default(), &gate);
    assert_eq!(e.code, "browser_managed");
    // One that goes through it has asked it for its own page.
    assert_eq!(asked.recv().await.unwrap()["method"], "Browser.getVersion");
    let mut to = tokio::net::TcpStream::connect(("127.0.0.1", gate.port))
        .await
        .unwrap();
    let ask = format!("GET {} HTTP/1.1\r\n\r\n", gate.own_address());
    tokio::io::AsyncWriteExt::write_all(&mut to, ask.as_bytes())
        .await
        .unwrap();
    assert!(through(&mut cdp, &gate, soon).await.is_ok());
}

/// It waits for a person's answer as long as a card does, and says who gave it.
#[tokio::test]
async fn a_call_has_time_for_a_persons_answer() {
    let tools = crate::mcp::registry();
    let limit = tools.get(TOOL).and_then(|t| t.limit).unwrap();
    assert!(limit > crate::mcp::sessions::APPROVAL_TIMEOUT + CALL_FOR);
}

/// A ChatGPT conversation Mother Claude does not know reads nothing.
#[tokio::test]
async fn a_chatgpt_conversation_is_asked_for_by_name() {
    let st = state();
    shows(&st, Shown::default(), "");
    let caller = Caller {
        assistant: Some(Assistant::ChatGpt),
        session_id: Some(SESSION.into()),
        ..Caller::default()
    };
    let e = may(&st, &caller, &Want::default()).await.unwrap_err();
    assert_eq!(e.code, "unknown_caller");
}

/// A site on this computer: one page made by its script, and others that do what
/// a page may do to who reads it.
async fn site(udp: std::net::SocketAddr) -> u16 {
    use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE, LOCATION};
    use axum::http::StatusCode;
    use axum::response::Html;
    use axum::routing::get;
    use futures_util::FutureExt as _;
    const PAGE: &str = "<!doctype html><title>Colours</title>\
        <nav><a href=/>Home</a></nav><main id=m><h1>Colours</h1>\
        <img alt='A blue button' src='/a_(1).png'></main>\
        <p id=low style='margin-top:4000px'>Low</p><script>\
        alert('hello');\
        setTimeout(() => {\
          const p = document.createElement('p'); p.id = 'late';\
          p.textContent = 'The button is blue, and this was written by a script. '.repeat(9);\
          document.getElementById('m').append(p);\
        }, 400);\
        new IntersectionObserver((seen) => seen.forEach((s) => {\
          if (s.isIntersecting) document.getElementById('m').append('Seen at last.');\
        })).observe(document.getElementById('low'));\
        </script>";
    let file = |kind: &'static str| {
        move || async move {
            let as_file = "attachment; filename=x.bin";
            ([(CONTENT_TYPE, kind), (CONTENT_DISPOSITION, as_file)], "x")
        }
    };
    const PDF: &str = "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
        2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
        3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\n\
        trailer<</Root 1 0 R>>";
    const OTHER: &str = "location = 'http://localhost:' + location.port + '/'";
    // A page that says something, and then does something.
    let does = |script: String| {
        let page = format!("<title>It</title><p>This stays.</p><script>{script}</script>");
        get(move || async move { Html(page) })
    };
    let then = |script: &str| {
        does(format!(
            "onload = () => setTimeout(() => {{ {script} }}, 50)"
        ))
    };
    let head = |script: &str| {
        let page = format!("<title>It</title><script>{script}</script><body><p>This stays.</p>");
        get(move || async move { Html(page) })
    };
    let app = axum::Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(1_500)).await;
                Html(PAGE)
            }),
        )
        .route(
            "/moved",
            get(|| async { (StatusCode::FOUND, [(LOCATION, "/")]) }),
        )
        .route("/sent", does("location.replace('/')".into()))
        .route(
            "/later",
            does("onload = () => { location = '/slow' }".into()),
        )
        .route(
            "/refresh",
            get(|| async {
                Html("<meta http-equiv=refresh content='0;url=/slow'><p>Wait …</p>")
            }),
        )
        .route(
            "/gone",
            get(|| async { (StatusCode::NOT_FOUND, Html("<p>Nothing here</p>")) }),
        )
        .route("/a.zip", get(file("application/zip")))
        .route(
            "/a.pdf",
            get(|| async { ([(CONTENT_TYPE, "application/pdf")], PDF) }),
        )
        .route(
            "/a.png",
            get(|| async { ([(CONTENT_TYPE, "image/png")], "x") }),
        )
        // What it says comes from its server, a while later; or never.
        .route("/data", get(|| tokio::time::sleep(Duration::from_secs(2)).map(|()| "Come.")))
        .route("/never", get(|| tokio::time::sleep(Duration::from_secs(60))))
        .route(
            "/fetches",
            does("fetch('/data').then((r) => r.text()).then((t) => document.body.append(t))".into()),
        )
        .route("/stuck", does("new Image().src = '/never'".into()))
        // It shows nothing at first, and what comes is not loaded.
        .route(
            "/alone",
            get(|| async {
                Html(
                    "<title>It</title><body><script>\
                     setTimeout(() => document.body.append('Come late.'), 2500)</script>",
                )
            }),
        )
        .route("/file", then("location = '/a.zip'"))
        .route("/print", then("print()"))
        .route("/mail", then("location = 'mailto:nobody@example.org'"))
        .route(
            "/key",
            then("navigator.credentials.get({ publicKey: { challenge: new Uint8Array(32) } })"),
        )
        // (Stopped before there is anything to see: such a page is never drawn.)
        .route("/head", head(OTHER))
        .route("/head-file", head("location = '/a.zip'"))
        .route("/off", then(OTHER))
        .route("/at-once", does(OTHER.into()))
        // It has the other site's page ready before it goes there.
        .route(
            "/ahead",
            does(format!(
                "const s = document.createElement('script'); s.type = 'speculationrules';\
                 s.textContent = JSON.stringify({{ prefetch: [{{ source: 'list',\
                 urls: ['http://localhost:' + location.port + '/'] }}] }}); document.body.append(s);\
                 fetch('/data'); setTimeout(() => {{ {OTHER} }}, 1000)"
            )),
        )
        .route("/detour", get(|h| to(h, "www.", "idp.", "/back")))
        .route("/back", get(|h| to(h, "idp.", "www.", "/")))
        .route("/below", get(|h| to(h, "www.", "idp.", "/")))
        .route(
            "/away",
            get(|headers: axum::http::HeaderMap| async move {
                let host = headers["host"].to_str().unwrap();
                let to = format!("http://{}/", host.replace("127.0.0.1", "localhost"));
                (StatusCode::FOUND, [(LOCATION, to)])
            }),
        )
        .route(
            "/half",
            does("document.write('Half a face: ' + '\u{1f600}'.slice(0, 1))".into()),
        )
        .route(
            "/flood",
            does("for (let i = 0; i < 20; i++) fetch('data:,' + 'x'.repeat(5e6))".into()),
        )
        .route(
            "/call",
            does(format!(
                "const c = new RTCPeerConnection({{ iceServers: [{{ urls: 'stun:{udp}' }}] }});\
                 c.createDataChannel('x'); c.createOffer().then((o) => c.setLocalDescription(o))"
            )),
        );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await });
    port
}

/// On to `path`, with `with` in place of `from` in its host's name.
async fn to(
    headers: axum::http::HeaderMap,
    from: &str,
    with: &str,
    path: &str,
) -> impl axum::response::IntoResponse {
    let host = headers["host"].to_str().unwrap().replacen(from, with, 1);
    let to = format!("http://{host}{path}");
    let headers = [(axum::http::header::LOCATION, to)];
    (axum::http::StatusCode::FOUND, headers)
}

/// Every name is this computer's.
struct Here;

impl HostLookup for Here {
    fn lookup(&self, _: String) -> BoxFut<io::Result<Vec<IpAddr>>> {
        Box::pin(async { Ok(vec![IpAddr::from([127, 0, 0, 1])]) })
    }
}

/// The browsers of this computer, by hand:
/// `cargo test --lib -- --ignored the_browser_here`.
#[tokio::test]
#[ignore = "starts the browsers of this computer"]
async fn the_browser_here_reads_a_page_made_by_a_script() {
    // An address of this computer's own that a call between browsers may lead to.
    let udp = tokio::net::UdpSocket::bind("0.0.0.0:0").await.unwrap();
    let own = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    own.connect("192.0.2.1:9").unwrap();
    let udp_at = (
        own.local_addr().unwrap().ip(),
        udp.local_addr().unwrap().port(),
    )
        .into();
    let (dir, port) = (tempfile::tempdir().unwrap(), site(udp_at).await);
    let mut browsers = 0;
    for program in chrome::installed() {
        println!("== {} ({})", program.name, program.path.display());
        reads_all(&program, dir.path(), port).await;
        let mut came = [0; 99];
        let nothing = tokio::time::timeout(Duration::from_secs(1), udp.recv_from(&mut came));
        assert!(nothing.await.is_err(), "a page went around the gate");
        browsers += 1;
    }
    assert!(browsers > 0, "Chrome, Edge, Brave or Chromium");
    // As the app has it, nothing of this computer is reached.
    let st = state();
    st.pages.enable_for_real();
    let at_home = json!({ "url": format!("http://127.0.0.1:{port}/") });
    let e = call(&st, at_home).await.unwrap_err();
    assert_eq!(e.code, "not_public", "{e:?}");
    // Each goes with its folder.
    let left = || std::fs::read_dir(dir.path().join("pages")).map_or(0, Iterator::count);
    for _ in 0..60 {
        if left() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(left(), 0);
}

/// One browser, and the site it reads.
struct Reads<'a> {
    program: &'a chrome::Program,
    dir: &'a Path,
    gate: Gate,
    port: u16,
}

impl Reads<'_> {
    async fn page(&self, path: &str, part: Option<&str>, picture: bool) -> Result<Got, Failed> {
        let (host, path) = path.rsplit_once(' ').unwrap_or(("127.0.0.1", path));
        let want = Want {
            url: format!("http://{host}:{}{path}", self.port),
            selector: part.map(str::to_string),
            picture,
        };
        let (program, all) = (&self.program.path, self.dir.join("pages"));
        let began = Instant::now();
        let got = read_with(program, &all, &self.gate, &want, Times::default()).await;
        let took = began.elapsed();
        println!("{path} in {took:?}");
        // (Never as long as a page that does not come to rest.)
        assert!(took < Times::default().load, "{path}");
        got.unwrap()
    }
}

async fn reads_all(program: &chrome::Program, dir: &Path, port: u16) {
    let gate = Gate::open(Ways {
        lookup: Arc::new(Here),
        may: |ip| ip.is_loopback(),
    });
    let gate = gate.await.unwrap();
    let reads = Reads {
        program,
        dir,
        gate,
        port,
    };
    for path in ["/", "/moved", "/sent", "/later", "/refresh"] {
        let got = reads.page(path, None, path == "/").await.unwrap();
        let said = &got.said.content;
        assert!(
            said.starts_with("# Colours\n\n![A blue button]\n\nThe button is blue"),
            "{path}: {said}"
        );
        assert!(said.contains("Seen at last."), "{path}: {said}");
        assert!(!said.contains("Home"), "the navigation is left out: {said}");
        assert_eq!((got.said.status, got.loading), (200, false), "{path}");
        assert_eq!((got.said.kind.as_str(), got.leads_to), ("text/html", None));
        if let Some(p) = got.picture {
            use base64::Engine as _;
            let jpeg = base64::engine::general_purpose::STANDARD
                .decode(&p.data)
                .unwrap();
            assert!(jpeg.starts_with(&[0xff, 0xd8, 0xff]) && jpeg.len() > 5_000);
            assert_eq!((p.width, p.height), (1280, 2400));
        }
    }
    let part = reads.page("/", Some("#late"), true).await.unwrap();
    assert!(part.said.content.starts_with("The button is blue"));
    assert!(part.picture.unwrap().height < 400);
    assert!(matches!(
        reads.page("/", Some("#["), false).await,
        Err(Failed::Selector)
    ));
    let gone = reads.page("/gone", None, false).await.unwrap();
    assert_eq!(
        (gone.said.status, gone.said.content.contains("Nothing here")),
        (404, true)
    );
    for file in ["/a.zip", "/a.png", "/a.pdf"] {
        let got = reads.page(file, None, false).await;
        assert!(matches!(got, Err(Failed::File(_))), "{file}: {got:?}");
    }
    // Whatever a page does, it is read as it is, and nothing here opens for it.
    for path in [
        "/file", "/print", "/mail", "/key", "/half", "/flood", "/call",
    ] {
        let got = reads.page(path, None, false).await.unwrap();
        assert!(got.said.content.contains("This stays."), "{path}: {got:?}");
        assert_eq!((got.loading, got.leads_to), (false, None), "{path}");
        assert_eq!(got.said.content.contains("face: \u{fffd}"), path == "/half");
    }
    // What comes late is waited for, and what never comes is not.
    let late = reads.page("/fetches", None, false).await.unwrap();
    assert!(
        late.said.content.contains("Come.") && !late.loading,
        "{late:?}"
    );
    let stuck = reads.page("/stuck", None, false).await.unwrap();
    assert!(
        stuck.said.content.contains("This stays.") && stuck.loading,
        "{stuck:?}"
    );
    let alone = reads.page("/alone", None, false).await.unwrap();
    assert!(alone.said.content.contains("Come late."), "{alone:?}");
    // By way of another host of the same owner's, and back; but never read there.
    let back = reads.page("www.site.test /detour", None, false).await;
    let back = back.unwrap();
    assert!(back.said.content.starts_with("# Colours") && back.leads_to.is_none());
    let below = reads.page("www.site.test /below", None, false).await;
    let below = below.unwrap();
    let there = format!("http://idp.site.test:{port}/");
    assert_eq!(
        (below.leads_to, below.said.content),
        (Some(there), String::new())
    );
    // Nor is that a way around which the address itself tells.
    let told = "www.site.test /detour?to=https%3A%2F%2Fidp.site.test";
    let told = reads.page(told, None, false).await.unwrap().leads_to;
    assert_eq!(told, Some(format!("http://idp.site.test:{port}/back")));
    // Another site is named, whoever sends one there, and not opened.
    let other = format!("http://localhost:{port}/");
    let away = reads.page("/away", None, false).await.unwrap();
    assert_eq!(
        (away.leads_to.as_ref(), away.said.content),
        (Some(&other), String::new())
    );
    for path in ["/off", "/at-once", "/ahead"] {
        let off = reads.page(path, None, true).await.unwrap();
        assert!(off.said.content.contains("This stays."), "{path}: {off:?}");
        assert_eq!((off.leads_to.as_ref(), off.loading), (Some(&other), false));
    }
    // (Of one that leaves in its head the browser keeps no more than that.)
    let head = reads.page("/head", None, true).await.unwrap();
    assert_eq!(
        (head.leads_to.as_ref(), head.loading),
        (Some(&other), false)
    );
    let undrawn = reads.page("/head-file", None, true).await.unwrap();
    assert_eq!((undrawn.said.title.as_str(), undrawn.picture), ("It", None));
    // One whose call is gone ends, too.
    let left = tokio::time::timeout(Duration::from_millis(700), reads.page("/slow", None, false));
    assert!(left.await.is_err());
}
