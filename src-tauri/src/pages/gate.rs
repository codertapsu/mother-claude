//! The only way out for the browser that reads a page: a proxy of its own on
//! this computer (`--proxy-server`), which reaches public addresses alone,
//! whatever the page, a redirect or a script of it asks for. So no address of a
//! session's leads to something on this computer or its network. That the browser
//! does go through it is seen before it is sent anywhere ([`Gate::passed`]).
//!
//! Names are looked up here, and the address that was looked at is the one that
//! is reached: a name that says another one in between changes nothing. What
//! goes through a tunnel is not looked at: a site's encryption ends in the
//! browser. A page without encryption is asked for one request at a time, and
//! what its server says to a proxy never reaches the browser ([`once`]).

use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};

use crate::server::push::endpoint::{is_public_ip, HostLookup, SystemLookup};

/// The longest head of a request.
const HEAD_MAX: usize = 64 * 1024;
/// For the browser's request, a name, and an address that answers.
const HEAD_FOR: Duration = Duration::from_secs(15);
const NAME_FOR: Duration = Duration::from_secs(8);
const CONNECT_FOR: Duration = Duration::from_secs(10);
/// The next address of a name is tried beside one that takes longer.
const NEXT_AFTER: Duration = Duration::from_millis(300);
/// Hosts remembered of one page.
const HOSTS_MAX: usize = 200;
/// A name of nothing (RFC 2606), for what the browser is to send nowhere
/// (`chrome::BEGINS`): nobody looks it up, and it is no page's.
pub const NOBODY: &str = "nobody.invalid";
/// Where an Edge tells Microsoft each address it opens, whatever its settings say:
/// kept shut, as nobody else is to hear what is read.
const TELLS: &str = ".smartscreen.microsoft.com";

/// How names are looked up, and which addresses may be reached.
#[derive(Clone)]
pub struct Ways {
    pub lookup: Arc<dyn HostLookup>,
    pub may: fn(IpAddr) -> bool,
}

impl Default for Ways {
    fn default() -> Self {
        Self {
            lookup: Arc::new(SystemLookup),
            may: elsewhere,
        }
    }
}

/// Whether `ip` is a public address, and of nothing here: with IPv6 this
/// computer, its router and whatever else is at home have one each.
fn elsewhere(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    is_public_ip(ip) && !own_towards(ip).is_some_and(|own| beside(own, ip))
}

/// The address this computer would reach `ip` from: that one itself where it is
/// one of its own. (Nothing is sent.)
fn own_towards(ip: IpAddr) -> Option<IpAddr> {
    let any: IpAddr = match ip {
        IpAddr::V4(_) => Ipv4Addr::UNSPECIFIED.into(),
        IpAddr::V6(_) => Ipv6Addr::UNSPECIFIED.into(),
    };
    let socket = std::net::UdpSocket::bind((any, 0)).ok()?;
    socket.connect((ip, 443)).ok()?;
    socket.local_addr().ok().map(|a| a.ip().to_canonical())
}

/// Whether two addresses are of one network: a home gets a /56 of IPv6 at most,
/// and where a computer has a public IPv4 address its neighbours are in its /24.
fn beside(a: IpAddr, b: IpAddr) -> bool {
    match (a, b) {
        (IpAddr::V4(a), IpAddr::V4(b)) => a.octets()[..3] == b.octets()[..3],
        (IpAddr::V6(a), IpAddr::V6(b)) => a.octets()[..7] == b.octets()[..7],
        _ => false,
    }
}

/// Why nothing came from a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is on this computer or its network, or no real address.
    NotPublic,
    NoSuchHost,
    Unreachable,
}

/// The hosts nothing came from.
type Missed = Arc<Mutex<Vec<(String, Why)>>>;

fn locked(missed: &Missed) -> MutexGuard<'_, Vec<(String, Why)>> {
    missed.lock().unwrap_or_else(|p| p.into_inner())
}

/// An open gate; closed, with all that goes through it, when it is dropped.
pub struct Gate {
    pub port: u16,
    missed: Missed,
    own: Own,
    task: JoinHandle<()>,
}

/// A host nobody else knows, and whether it was asked for.
#[derive(Clone)]
struct Own {
    host: Arc<str>,
    asked: Arc<Notify>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Gate {
    pub async fn open(ways: Ways) -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let missed = Missed::default();
        let own = Own {
            host: format!("{}.invalid", uuid::Uuid::new_v4().simple()).into(),
            asked: Arc::default(),
        };
        let (of, mine) = (missed.clone(), own.clone());
        let task = tokio::spawn(async move {
            // (They go with it.)
            let mut open = JoinSet::new();
            loop {
                tokio::select! {
                    came = listener.accept() => match came {
                        Ok((client, _)) => {
                            open.spawn(pass(client, ways.clone(), of.clone(), mine.clone()));
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                    },
                    Some(_) = open.join_next() => {}
                }
            }
        });
        Ok(Self {
            port,
            missed,
            own,
            task,
        })
    }

    /// An address only this gate has a page for, an empty one: a browser that
    /// begins there and goes through it is seen here ([`Self::passed`]).
    pub fn own_address(&self) -> String {
        format!("http://{}/", self.own.host)
    }

    /// Waits until the browser has asked for [`Self::own_address`].
    pub async fn passed(&self) {
        self.own.asked.notified().await;
    }

    /// Why nothing came from `host`, when that is so.
    pub fn why(&self, host: &str) -> Option<Why> {
        let bare = bare(host);
        let missed = locked(&self.missed);
        let of = missed.iter().rev().find(|(h, _)| *h == bare);
        of.map(|(_, why)| *why)
    }

    /// The last host nothing came from.
    pub fn last(&self) -> Option<(String, Why)> {
        locked(&self.missed).last().cloned()
    }
}

/// A host as names are compared: no brackets, no dot at its end.
fn bare(host: &str) -> String {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// One connection of the browser's, to its end.
async fn pass(mut client: TcpStream, ways: Ways, missed: Missed, own: Own) {
    let read = tokio::time::timeout(HEAD_FOR, head_of(&mut client, Vec::new())).await;
    let Ok(Ok(Some((head, rest)))) = read else {
        return;
    };
    let Some(asked) = Asked::read(&head) else {
        let _ = client.write_all(&refusal(400)).await;
        return;
    };
    let host = bare(&asked.host);
    if host == *own.host {
        own.asked.notify_one();
        let _ = client.write_all(&refusal(200)).await;
        return;
    }
    if host == NOBODY || host.ends_with(TELLS) {
        let _ = client.write_all(&refusal(502)).await;
        return;
    }
    let mut server = match reach(&ways, &asked.host, asked.port).await {
        Ok(server) => server,
        Err(why) => {
            {
                let mut missed = locked(&missed);
                if missed.len() < HOSTS_MAX {
                    missed.push((host, why));
                }
            }
            let status = if why == Why::NotPublic { 403 } else { 502 };
            let _ = client.write_all(&refusal(status)).await;
            return;
        }
    };
    let Some(plain) = asked.plain else {
        let ok = b"HTTP/1.1 200 Connection established\r\n\r\n";
        if client.write_all(ok).await.is_ok() && server.write_all(&rest).await.is_ok() {
            let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
        }
        return;
    };
    let _ = once(&mut client, &mut server, plain, &rest).await;
}

/// One request without encryption, and its answer: nothing more goes to that
/// server on this connection. Nor does the browser hear what a server says to a
/// proxy: asked for a password by its proxy, it answers as the person who is
/// signed in to this computer (Windows).
async fn once(
    client: &mut TcpStream,
    server: &mut TcpStream,
    plain: Plain,
    rest: &[u8],
) -> io::Result<()> {
    server.write_all(&plain.head).await?;
    let here = rest
        .len()
        .min(usize::try_from(plain.body).unwrap_or(usize::MAX));
    server.write_all(&rest[..here]).await?;
    let more = plain.body - here as u64;
    if more > 0 {
        tokio::io::copy(&mut (&mut *client).take(more), server).await?;
    }
    let mut read = Vec::new();
    loop {
        let Some((head, rest)) = head_of(server, read).await? else {
            return client.write_all(&refusal(502)).await;
        };
        let (status, head) = answer(&head);
        match status {
            // (Something in between, which nobody waits for.)
            100..=199 => read = rest,
            0 | 407 => return client.write_all(&refusal(502)).await,
            _ => {
                client.write_all(&head).await?;
                client.write_all(&rest).await?;
                break;
            }
        }
    }
    tokio::io::copy(server, client).await.map(|_| ())
}

/// An answer of the gate's own, with nothing in it.
fn refusal(status: u16) -> Vec<u8> {
    let kind = "Content-Type: text/html\r\nContent-Length: 0\r\nConnection: close";
    format!("HTTP/1.1 {status} -\r\n{kind}\r\n\r\n").into_bytes()
}

/// The head of a request or an answer, and what came behind it (`read`: what is
/// here already); `None`: there is none.
async fn head_of(
    from: &mut TcpStream,
    mut read: Vec<u8>,
) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    loop {
        // (Some servers end a line without its \r.)
        let ends = |end: &[u8]| {
            let at = read.windows(end.len()).position(|w| w == end);
            at.map(|at| at + end.len())
        };
        if let Some(end) = ends(b"\n\r\n").into_iter().chain(ends(b"\n\n")).min() {
            let rest = read.split_off(end);
            return Ok(Some((read, rest)));
        }
        if read.len() > HEAD_MAX || from.read_buf(&mut read).await? == 0 {
            return Ok(None);
        }
    }
}

/// The lines of a head, its first one too.
fn lines(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let lines = head.split(|b| *b == b'\n').map(<[u8]>::trim_ascii_end);
    lines.filter(|l| !l.is_empty())
}

/// A header's name, in small letters, and what it says.
fn header(line: &[u8]) -> (String, &[u8]) {
    let at = line.iter().position(|b| *b == b':').unwrap_or(line.len());
    let name = String::from_utf8_lossy(&line[..at])
        .trim()
        .to_ascii_lowercase();
    (name, line.get(at + 1..).unwrap_or_default().trim_ascii())
}

/// Whether a header is for this connection or its proxy only.
fn of_a_hop(name: &str) -> bool {
    matches!(name, "connection" | "keep-alive") || name.starts_with("proxy-")
}

/// `first` and the headers of `head` that go on, for a connection that ends with
/// this.
fn passed_on(first: &[u8], head: &[u8]) -> Vec<u8> {
    let mut to = first.to_vec();
    to.extend_from_slice(b"\r\n");
    for line in lines(head).skip(1).filter(|l| !of_a_hop(&header(l).0)) {
        to.extend_from_slice(line);
        to.extend_from_slice(b"\r\n");
    }
    to.extend_from_slice(b"Connection: close\r\n\r\n");
    to
}

/// What a server answers: its status (0: it says none), and the head as the
/// browser hears it.
fn answer(head: &[u8]) -> (u16, Vec<u8>) {
    let first = lines(head).next().unwrap_or_default();
    let status = first.split(|b| *b == b' ').nth(1).unwrap_or_default();
    let status = std::str::from_utf8(status)
        .ok()
        .and_then(|s| s.parse().ok());
    (status.unwrap_or(0), passed_on(first, head))
}

/// Where a request goes.
#[derive(Debug, PartialEq, Eq)]
struct Asked {
    host: String,
    port: u16,
    /// `None`: a tunnel, which the browser speaks through itself.
    plain: Option<Plain>,
}

/// A request without encryption, as its server is told it.
#[derive(Debug, PartialEq, Eq)]
struct Plain {
    head: Vec<u8>,
    /// How much comes behind its head.
    body: u64,
}

impl Asked {
    fn read(head: &[u8]) -> Option<Self> {
        let first = std::str::from_utf8(lines(head).next()?).ok()?;
        let mut first = first.split(' ');
        let (method, target) = (first.next()?, first.next()?);
        if method == "CONNECT" {
            let (host, port) = target.rsplit_once(':')?;
            return Some(Self {
                host: host.to_string(),
                port: port.parse().ok().filter(|p| *p > 0)?,
                plain: None,
            });
        }
        let url = url::Url::parse(target)
            .ok()
            .filter(|u| u.scheme() == "http")?;
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        let mut body = 0;
        for (name, says) in lines(head).skip(1).map(header) {
            match name.as_str() {
                "content-length" => body = std::str::from_utf8(says).ok()?.parse().ok()?,
                // (A browser says how long it is.)
                "transfer-encoding" => return None,
                _ => {}
            }
        }
        // (The next request may go elsewhere: one for each connection.)
        let first = format!("{method} {path} HTTP/1.1");
        Some(Self {
            host: url.host_str()?.to_string(),
            port: url.port_or_known_default()?,
            plain: Some(Plain {
                head: passed_on(first.as_bytes(), head),
                body,
            }),
        })
    }
}

async fn reach(ways: &Ways, host: &str, port: u16) -> Result<TcpStream, Why> {
    let host = bare(host);
    let found = match host.parse::<IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => {
            let named = tokio::time::timeout(NAME_FOR, ways.lookup.lookup(host)).await;
            named.ok().and_then(Result::ok).unwrap_or_default()
        }
    };
    if found.is_empty() {
        return Err(Why::NoSuchHost);
    }
    let open: Vec<IpAddr> = found.into_iter().filter(|ip| (ways.may)(*ip)).collect();
    if open.is_empty() {
        return Err(Why::NotPublic);
    }
    let mut tries = JoinSet::new();
    for (n, ip) in open.into_iter().take(6).enumerate() {
        tries.spawn(async move {
            tokio::time::sleep(NEXT_AFTER * n as u32).await;
            TcpStream::connect((ip, port)).await
        });
    }
    let first = async {
        while let Some(done) = tries.join_next().await {
            if let Ok(Ok(server)) = done {
                return Some(server);
            }
        }
        None
    };
    let server = tokio::time::timeout(CONNECT_FOR, first).await;
    server.ok().flatten().ok_or(Why::Unreachable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::push::endpoint::BoxFut;

    /// `here.test` is this computer, `mixed.test` that and a public address, and
    /// no other name is known.
    struct Names;

    impl HostLookup for Names {
        fn lookup(&self, host: String) -> BoxFut<io::Result<Vec<IpAddr>>> {
            Box::pin(async move {
                let here = IpAddr::from([127, 0, 0, 1]);
                match host.as_str() {
                    "here.test" => Ok(vec![here]),
                    "mixed.test" => Ok(vec![IpAddr::from([10, 0, 0, 7]), here]),
                    _ => Err(io::Error::other("no such name")),
                }
            })
        }
    }

    /// A server that answers what `says` makes of what it was asked, and tells
    /// what came behind that on the same connection.
    async fn server(
        says: fn(&str) -> String,
    ) -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, more) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((mut c, _)) = listener.accept().await {
                let tell = tell.clone();
                tokio::spawn(async move {
                    let Ok(Some((asked, mut behind))) = head_of(&mut c, Vec::new()).await else {
                        return;
                    };
                    let asked = String::from_utf8(asked).unwrap();
                    let _ = c.write_all(says(&asked).as_bytes()).await;
                    let wait = Duration::from_millis(300);
                    let _ = tokio::time::timeout(wait, c.read_to_end(&mut behind)).await;
                    let _ = tell.send(String::from_utf8(behind).unwrap());
                });
            }
        });
        (port, more)
    }

    fn echo(asked: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nX-A: b\r\n\r\nGOT {asked}")
    }

    /// The test's own names, and where they may lead.
    async fn gate(may: fn(IpAddr) -> bool) -> Gate {
        let lookup = Arc::new(Names);
        Gate::open(Ways { lookup, may }).await.unwrap()
    }

    fn here(ip: IpAddr) -> bool {
        ip.is_loopback()
    }

    /// What the browser gets for `sent`.
    async fn through(gate: &Gate, sent: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", gate.port)).await.unwrap();
        c.write_all(sent.as_bytes()).await.unwrap();
        let mut got = Vec::new();
        let read = tokio::time::timeout(Duration::from_secs(10), c.read_to_end(&mut got));
        read.await.expect("it ends").unwrap();
        String::from_utf8(got).unwrap()
    }

    #[tokio::test]
    async fn nothing_on_this_computer_or_its_network_is_reached() {
        let (port, _) = server(echo).await;
        let gate = gate(elsewhere).await;
        let hosts = [
            "127.0.0.1",
            "[::1]",
            "10.0.0.7",
            "192.168.1.1",
            "169.254.169.254",
            "here.test",
            "mixed.test",
            "0.0.0.0",
            "[::ffff:127.0.0.1]",
        ];
        for host in hosts {
            let got = through(&gate, &format!("CONNECT {host}:{port} HTTP/1.1\r\n\r\n")).await;
            assert!(got.starts_with("HTTP/1.1 403"), "{host}: {got}");
            assert_eq!(gate.why(host), Some(Why::NotPublic), "{host}");
            let plain = format!("GET http://{host}:{port}/a HTTP/1.1\r\nHost: {host}\r\n\r\n");
            assert!(through(&gate, &plain).await.starts_with("HTTP/1.1 403"));
        }
        let got = through(&gate, "CONNECT nowhere.test:443 HTTP/1.1\r\n\r\n").await;
        assert!(got.starts_with("HTTP/1.1 502"), "{got}");
        assert_eq!(gate.why("Nowhere.test."), Some(Why::NoSuchHost));
        assert_eq!(gate.why("docs.rs"), None);
        // What goes to nobody, or tells Microsoft what is read, is no page's.
        let last = gate.last();
        for host in [NOBODY, "nav-edge.smartscreen.microsoft.com"] {
            let got = through(&gate, &format!("CONNECT {host}:443 HTTP/1.1\r\n\r\n")).await;
            assert!(got.starts_with("HTTP/1.1 502"), "{host}: {got}");
            assert_eq!((gate.why(host), gate.last()), (None, last.clone()));
        }
        for no in [
            "GET /a HTTP/1.1",
            "CONNECT here.test HTTP/1.1",
            "GET file:///etc/hosts X",
            "POST http://docs.rs/ HTTP/1.1\r\nTransfer-Encoding: chunked",
            "POST http://docs.rs/ HTTP/1.1\r\nContent-Length: -1",
        ] {
            let got = through(&gate, &format!("{no}\r\n\r\n")).await;
            assert!(got.starts_with("HTTP/1.1 400"), "{no}: {got}");
        }
    }

    /// With IPv6 what is at home has public addresses, too.
    #[test]
    fn a_public_address_of_this_network_is_no_public_page() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let own = ip("2001:db8:c6a1:7700:1c2d:3e4f:5a6b:7c8d");
        for (other, home) in [
            ("2001:db8:c6a1:7700:1c2d:3e4f:5a6b:7c8d", true),
            ("2001:db8:c6a1:7700::1", true),
            // (Another part of the same home: the router's guests, or its own.)
            ("2001:db8:c6a1:7742::1", true),
            ("2001:db8:c6a1:7800::1", false),
            ("2001:db8::1", false),
            ("198.51.100.7", false),
        ] {
            assert_eq!(beside(own, ip(other)), home, "{other}");
        }
        assert!(beside(ip("198.51.100.7"), ip("198.51.100.200")));
        assert!(!beside(ip("198.51.100.7"), ip("198.51.101.7")));
        // One of this computer's own is reached from itself.
        assert_eq!(own_towards(ip("127.0.0.1")), Some(ip("127.0.0.1")));
        assert!(!elsewhere(ip("::ffff:192.168.1.1")));
    }

    #[tokio::test]
    async fn what_may_be_reached_is_told_as_a_site_is() {
        let (port, _) = server(echo).await;
        let gate = gate(here).await;
        // A tunnel: the browser speaks through it.
        let tunnel = format!("CONNECT mixed.test:{port} HTTP/1.1\r\nHost: x\r\n\r\nHI\r\n\r\n");
        let got = through(&gate, &tunnel).await;
        assert!(got.starts_with("HTTP/1.1 200"), "{got}");
        assert!(got.ends_with("GOT HI\r\n\r\n"), "{got}");
        // A page without encryption: asked for as its server knows it, once.
        let plain = format!(
            "GET http://here.test:{port}/a?b=1 HTTP/1.1\r\nHost: here.test\r\n\
             Proxy-Connection: keep-alive\r\nAccept: */*\r\n\r\nbody"
        );
        let got = through(&gate, &plain).await;
        let says = "HTTP/1.1 200 OK\r\nX-A: b\r\nConnection: close\r\n\r\n\
                    GOT GET /a?b=1 HTTP/1.1\r\nHost: here.test\r\nAccept: */*\r\n\
                    Connection: close\r\n\r\n";
        assert_eq!(got, says);
        assert_eq!(gate.why("here.test"), None);
        // An address nothing listens at.
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let shut = listener.local_addr().unwrap().port();
        drop(listener);
        let got = through(&gate, &format!("CONNECT here.test:{shut} HTTP/1.1\r\n\r\n")).await;
        assert!(got.starts_with("HTTP/1.1 502"), "{got}");
        assert_eq!(gate.why("here.test"), Some(Why::Unreachable));
        // It goes with who opened it.
        let port = gate.port;
        drop(gate);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    }

    /// A site that plays the browser's proxy and asks it who the person is.
    #[tokio::test]
    async fn no_site_is_told_who_is_signed_in_to_this_computer() {
        fn asks(_: &str) -> String {
            "HTTP/1.1 407 Who\r\nProxy-Authenticate: NTLM\r\nContent-Length: 0\r\n\r\n".into()
        }
        let ask = |port: u16, says: &str| {
            format!("GET http://here.test:{port}/ HTTP/1.1\r\nHost: here.test\r\n{says}\r\n")
        };
        let who = "Proxy-Authorization: NTLM TlRMTVNTUAAB\r\n";
        let gate = gate(here).await;
        // It never hears the question.
        let (port, _) = server(asks).await;
        let got = through(&gate, &ask(port, "")).await;
        assert!(got.starts_with("HTTP/1.1 502"), "{got}");
        assert!(!got.contains("NTLM"), "{got}");
        // What it says to its proxy goes nowhere, on a connection of its own or on
        // one that a site keeps open.
        let (port, mut behind) = server(echo).await;
        let got = through(&gate, &ask(port, who)).await;
        assert!(got.contains("GOT GET /") && !got.contains("NTLM"), "{got}");
        assert_eq!(behind.recv().await.unwrap(), "");
        let mut c = TcpStream::connect(("127.0.0.1", gate.port)).await.unwrap();
        c.write_all(ask(port, "").as_bytes()).await.unwrap();
        c.read_exact(&mut [0; 15]).await.unwrap();
        c.write_all(ask(port, who).as_bytes()).await.unwrap();
        assert_eq!(behind.recv().await.unwrap(), "");
        let hides = "HTTP/1.1 200 OK\r\nProxy-Authenticate: NTLM\r\nKeep-Alive: 5\r\nA: b\r\n\r\n";
        let (status, heard) = answer(hides.as_bytes());
        let heard = String::from_utf8(heard).unwrap();
        assert_eq!(status, 200);
        assert_eq!(
            heard,
            "HTTP/1.1 200 OK\r\nA: b\r\nConnection: close\r\n\r\n"
        );
    }

    #[tokio::test]
    async fn a_form_arrives_whole_and_an_answer_may_come_in_parts() {
        // What it says in between is left out, and its lines may end as they like.
        fn slowly(_: &str) -> String {
            let first = "HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\n";
            format!("{first}HTTP/1.1 201 Made\nX: Caf\u{e9}\n\nThere")
        }
        let (port, mut behind) = server(slowly).await;
        let gate = gate(here).await;
        let mut c = TcpStream::connect(("127.0.0.1", gate.port)).await.unwrap();
        let head = format!(
            "POST http://here.test:{port}/ HTTP/1.1\r\nHost: x\r\nContent-Length: 9\r\n\r\n1234"
        );
        c.write_all(head.as_bytes()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        c.write_all(b"56789").await.unwrap();
        let mut got = String::new();
        c.read_to_string(&mut got).await.unwrap();
        let says = "HTTP/1.1 201 Made\r\nX: Café\r\nConnection: close\r\n\r\nThere";
        assert_eq!(got, says);
        assert_eq!(behind.recv().await.unwrap(), "123456789");
    }

    #[tokio::test]
    async fn a_browser_that_goes_through_it_is_seen() {
        let gate = gate(elsewhere).await;
        let soon = Duration::from_millis(100);
        assert!(tokio::time::timeout(soon, gate.passed()).await.is_err());
        let own = gate.own_address();
        through(&gate, "CONNECT other.invalid:80 HTTP/1.1\r\n\r\n").await;
        assert!(tokio::time::timeout(soon, gate.passed()).await.is_err());
        let got = through(&gate, &format!("GET {own} HTTP/1.1\r\n\r\n")).await;
        assert!(got.starts_with("HTTP/1.1 200"), "{got}");
        tokio::time::timeout(soon, gate.passed())
            .await
            .expect("it was asked for");
    }
}
