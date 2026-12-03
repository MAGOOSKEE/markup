//! Loading pictures from the web, once the person has allowed it.
//!
//! A page that someone else wrote can ask for any address. These rules keep that from becoming a
//! way to reach things on this computer or in its network, or to wear it down:
//!
//! * Only `https` addresses are fetched, and only after consent. Nothing is sent but the address.
//! * Addresses that carry a name and password, or that point at a name that only means something
//!   on this computer or its network, are refused before anything happens.
//! * Every connection, including each one that a redirect leads to, is checked after the name has
//!   been looked up. Addresses that belong to this computer or to private networks are refused, so
//!   a public name that points at the router does not work.
//! * What comes back must be an image, must stay under a size limit and a time limit, and is
//!   decoded with limits. No cookies are kept and no program name beyond a generic one is sent.

use crate::pictures;
use eframe::egui;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

/// How many pictures are fetched at once.
const AT_ONCE: usize = 4;
/// How many different pictures one page may ask for.
const PER_PAGE: usize = 80;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_ADDRESS: usize = 2000;

/// What is allowed. The real one is `strict`. The others exist so that the rules can be tested
/// against a server on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub allow_http: bool,
    pub allow_private: bool,
}

impl Policy {
    pub const fn strict() -> Self {
        Self { allow_http: false, allow_private: false }
    }

    #[cfg(test)]
    pub const fn local_testing() -> Self {
        Self { allow_http: true, allow_private: true }
    }
}

/// Whether an address belongs on the public internet.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || a == 0
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    // Forms that carry an IPv4 address inside them are judged by that address.
    let embedded = |hi: u16, lo: u16| Ipv4Addr::new((hi >> 8) as u8, hi as u8, (lo >> 8) as u8, lo as u8);
    if s[..6] == [0, 0, 0, 0, 0, 0] {
        return false; // the unspecified and loopback addresses, and the old IPv4 compatible form
    }
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(embedded(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return public_v4(embedded(s[1], s[2]));
    }
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local
        || (s[0] & 0xffc0) == 0xfe80 // link local
        || (s[0] & 0xffc0) == 0xfec0 // site local
        || (s[0] == 0x2001 && s[1] == 0) // Teredo
        || (s[0] == 0x2001 && s[1] == 0xdb8) // documentation
        || s[0] == 0x100) // discard
}

/// Whether the address may be fetched at all. This is only the part that can be judged from the
/// text. What the name turns out to point at is checked when the connection is made.
pub fn check_address(url: &str, policy: Policy) -> Result<(), String> {
    if url.len() > MAX_ADDRESS || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("This address is not one that Markup loads.".to_owned());
    }
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("https://") && !(policy.allow_http && lower.starts_with("http://")) {
        return Err(if lower.starts_with("http://") {
            "This address is not secure, since it starts with http, so it is not loaded.".to_owned()
        } else {
            "This is not a web address.".to_owned()
        });
    }
    let host = markup_core::web_host(url).ok_or("This address is not one that Markup loads.")?;
    if policy.allow_private {
        return Ok(());
    }
    let name = host.as_str();
    let on_this_network = name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".local")
        || name.ends_with(".internal")
        || name.ends_with(".lan")
        || name.ends_with(".home.arpa")
        || !name.contains('.') && name.parse::<IpAddr>().is_err();
    if on_this_network {
        return Err("This address is on this computer or its own network, so it is not loaded.".to_owned());
    }
    if let Ok(ip) = name.parse::<IpAddr>()
        && !is_public(ip)
    {
        return Err("This address is on this computer or its own network, so it is not loaded.".to_owned());
    }
    Ok(())
}

/// Looks names up as usual and then drops every answer that is not on the public internet.
#[derive(Debug)]
struct GuardedResolver {
    inner: DefaultResolver,
    policy: Policy,
}

impl Resolver for GuardedResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.inner.resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        for address in found.iter().filter(|a| self.policy.allow_private || is_public(a.ip())) {
            kept.push(*address);
        }
        if kept.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(kept) }
    }
}

fn agent(policy: Policy) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(!policy.allow_http)
        .max_redirects(4)
        .timeout_global(Some(TIMEOUT))
        .user_agent("Markup-pictures")
        // A proxy would look up the name itself, which would get around the check of the answer.
        .proxy(None)
        .build();
    ureq::Agent::with_parts(
        config,
        DefaultConnector::new(),
        GuardedResolver { inner: DefaultResolver::default(), policy },
    )
}

fn describe(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(404 | 410) => "The site has no picture at this address.".to_owned(),
        ureq::Error::StatusCode(code) => format!("The site answered with an error ({code})."),
        ureq::Error::HostNotFound => "The address could not be found, or is not one that Markup loads.".to_owned(),
        ureq::Error::Timeout(_) => "The site took too long to answer.".to_owned(),
        ureq::Error::BodyExceedsLimit(_) => "The picture is too large.".to_owned(),
        ureq::Error::TooManyRedirects => "The address sends visitors around in circles.".to_owned(),
        _ => "The picture could not be loaded.".to_owned(),
    }
}

/// Fetches the bytes of a picture. The caller decodes them, with limits of its own.
pub fn fetch(url: &str, policy: Policy) -> Result<Vec<u8>, String> {
    check_address(url, policy)?;
    let mut response = agent(policy)
        .get(url)
        .header("Accept", "image/svg+xml,image/png,image/jpeg,image/gif,image/webp,image/*;q=0.5")
        .call()
        .map_err(|e| describe(&e))?;
    let kind = response.body().mime_type().unwrap_or("").to_ascii_lowercase();
    if !(kind.is_empty() || kind.starts_with("image/") || kind == "application/octet-stream") {
        return Err("The address does not lead to a picture.".to_owned());
    }
    response.body_mut().with_config().limit(pictures::MAX_BYTES).read_to_vec().map_err(|e| describe(&e))
}

pub enum State {
    Loading,
    Ready { texture: egui::TextureHandle, natural: egui::Vec2 },
    Failed(String),
}

type Finished = (String, Result<(egui::TextureHandle, egui::Vec2), String>);

/// Fetches pictures in the background, a few at a time, and remembers how each one went.
pub struct Fetcher {
    policy: Policy,
    states: HashMap<String, State>,
    waiting: VecDeque<String>,
    running: usize,
    tx: Sender<Finished>,
    rx: Receiver<Finished>,
    /// How many requests have been made, so that a page cannot ask for more than a few dozen.
    asked: usize,
}

impl Default for Fetcher {
    fn default() -> Self {
        Self::new(Policy::strict())
    }
}

impl Fetcher {
    pub fn new(policy: Policy) -> Self {
        let (tx, rx) = channel();
        Self { policy, states: HashMap::new(), waiting: VecDeque::new(), running: 0, tx, rx, asked: 0 }
    }

    #[cfg(test)]
    pub fn set_policy(&mut self, policy: Policy) {
        self.policy = policy;
    }

    #[cfg(test)]
    pub fn state(&self, url: &str) -> Option<&State> {
        self.states.get(url)
    }

    /// Starts loading a picture unless that has been done, and says how it stands.
    pub fn request(&mut self, ctx: &egui::Context, url: &str) -> &State {
        if !self.states.contains_key(url) {
            let state = if self.asked >= PER_PAGE {
                State::Failed("This page asks for too many pictures from the web.".to_owned())
            } else {
                match check_address(url, self.policy) {
                    Ok(()) => {
                        self.asked += 1;
                        self.waiting.push_back(url.to_owned());
                        State::Loading
                    }
                    Err(reason) => State::Failed(reason),
                }
            };
            self.states.insert(url.to_owned(), state);
            self.start(ctx);
        }
        &self.states[url]
    }

    fn start(&mut self, ctx: &egui::Context) {
        while self.running < AT_ONCE {
            let Some(url) = self.waiting.pop_front() else { return };
            self.running += 1;
            let (tx, ctx, policy) = (self.tx.clone(), ctx.clone(), self.policy);
            std::thread::spawn(move || {
                let result = fetch(&url, policy).and_then(|bytes| pictures::decode(&bytes)).map(|d| {
                    let texture = ctx.load_texture(url.clone(), d.image, egui::TextureOptions::LINEAR);
                    (texture, d.natural)
                });
                let _ = tx.send((url, result));
                ctx.request_repaint();
            });
        }
    }

    /// Takes in what the background work has finished. Returns whether anything changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        let mut changed = false;
        while let Ok((url, result)) = self.rx.try_recv() {
            self.running = self.running.saturating_sub(1);
            // A page that was closed meanwhile has nobody waiting for its pictures.
            if let Some(state) = self.states.get_mut(&url) {
                *state = match result {
                    Ok((texture, natural)) => State::Ready { texture, natural },
                    Err(reason) => State::Failed(reason),
                };
                changed = true;
            }
        }
        if changed {
            self.start(ctx);
        }
        changed
    }

    /// Forgets everything, as when another document is opened.
    pub fn clear(&mut self) {
        self.states.clear();
        self.waiting.clear();
        self.asked = 0;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn only_addresses_on_the_public_internet_are_public() {
        let public = [
            "8.8.8.8",
            "93.184.216.34",
            "1.1.1.1",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
            "100.63.255.255",
            "172.32.0.1",
            "192.169.0.1",
        ];
        for ip in public {
            assert!(is_public(ip.parse().expect(ip)), "{ip} is public");
        }
        let private = [
            "127.0.0.1",
            "127.255.255.254",
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "192.0.0.1",
            "192.0.2.5",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.9",
            "224.0.0.1",
            "239.255.255.255",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "fec0::1",
            "2001:db8::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:192.168.0.1",
            "64:ff9b::7f00:1",
            "64:ff9b::a00:1",
            "2002:7f00:1::1",
            "2002:c0a8:101::1",
            "::127.0.0.1",
        ];
        for ip in private {
            assert!(!is_public(ip.parse().expect(ip)), "{ip} is not public");
        }
    }

    #[test]
    fn addresses_are_judged_before_anything_is_sent() {
        let strict = Policy::strict();
        for good in [
            "https://img.shields.io/badge/a-b-blue",
            "https://github.com/o/r/badge.svg?x=1",
            "https://a.example:8443/p.png",
            "HTTPS://A.EXAMPLE/p.png",
        ] {
            assert!(check_address(good, strict).is_ok(), "{good}");
        }
        let refused = [
            "http://img.shields.io/a.svg",
            "ftp://a.example/a.png",
            "file:///C:/a.png",
            "data:image/png;base64,AAAA",
            "docs/a.png",
            "https://localhost/a.png",
            "https://app.localhost/a.png",
            "https://printer.local/a.png",
            "https://nas.lan/a.png",
            "https://router.home.arpa/a.png",
            "https://db.internal/a.png",
            "https://intranet/a.png",
            "https://127.0.0.1/a.png",
            "https://127.0.0.1:8080/a.png",
            "https://10.1.2.3/a.png",
            "https://192.168.0.1/a.png",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/a.png",
            "https://[fe80::1]/a.png",
            "https://[::ffff:127.0.0.1]/a.png",
            "https://user:secret@a.example/a.png",
            "https://good.example@evil.example/a.png",
            "https:///a.png",
            "https://a.example/a b.png",
            "https://a.example/a\n.png",
        ];
        for bad in refused {
            assert!(check_address(bad, strict).is_err(), "{bad:?} should be refused");
        }
        assert!(check_address(&format!("https://a.example/{}", "x".repeat(2500)), strict).is_err());
        let msg = check_address("http://a.example/a.png", strict).expect_err("http");
        assert!(msg.contains("not secure"), "{msg}");
    }

    /// A small server. Each answer is given for the path it is asked for.
    pub(crate) fn serve(hits: Arc<AtomicUsize>, answers: Vec<(&'static str, String, Vec<u8>)>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binds");
        let port = listener.local_addr().expect("address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { return };
                hits.fetch_add(1, Ordering::SeqCst);
                let mut request = [0u8; 4096];
                let n = s.read(&mut request).unwrap_or(0);
                let first = String::from_utf8_lossy(&request[..n]).lines().next().unwrap_or("").to_owned();
                let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let found = answers.iter().find(|(p, ..)| *p == path);
                let (head, body) = match found {
                    Some((_, head, body)) => (head.clone(), body.clone()),
                    None => ("HTTP/1.1 404 Not Found\\r\\nConnection: close".replace("\\r\\n", "\r\n"), Vec::new()),
                };
                let _ = write!(s, "{head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            }
        });
        port
    }

    pub(crate) fn png() -> Vec<u8> {
        let mut out = Vec::new();
        let img = image::RgbaImage::from_pixel(30, 20, image::Rgba([200, 30, 30, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).expect("encodes");
        out
    }

    pub(crate) const OK_PNG: &str = "HTTP/1.1 200 OK\r\nContent-Type: image/png";

    #[test]
    fn a_picture_is_fetched_and_only_what_is_a_picture_is_accepted() {
        let hits = Arc::new(AtomicUsize::new(0));
        let port = serve(
            hits.clone(),
            vec![
                ("/a.png", OK_PNG.to_owned(), png()),
                ("/page.html", "HTTP/1.1 200 OK\r\nContent-Type: text/html".to_owned(), b"<html>no</html>".to_vec()),
                ("/blob", "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream".to_owned(), png()),
                ("/moved", "HTTP/1.1 302 Found\r\nLocation: /a.png".to_owned(), Vec::new()),
                ("/huge.png", OK_PNG.to_owned(), vec![0u8; pictures::MAX_BYTES as usize + 10]),
            ],
        );
        let here = Policy::local_testing();
        let base = format!("http://127.0.0.1:{port}");
        assert_eq!(fetch(&format!("{base}/a.png"), here).expect("a picture"), png());
        assert!(fetch(&format!("{base}/blob"), here).is_ok(), "servers that do not say what it is");
        assert_eq!(fetch(&format!("{base}/moved"), here).expect("followed"), png());
        let page = fetch(&format!("{base}/page.html"), here).expect_err("a web page");
        assert!(page.contains("not lead to a picture"), "{page}");
        let missing = fetch(&format!("{base}/nothing"), here).expect_err("404");
        assert!(missing.contains("no picture"), "{missing}");
        let huge = fetch(&format!("{base}/huge.png"), here).expect_err("too big");
        assert!(huge.contains("too large"), "{huge}");
        // Without the test allowance this computer is out of reach, with no request made.
        let before = hits.load(Ordering::SeqCst);
        assert!(fetch(&format!("{base}/a.png"), Policy::strict()).is_err());
        assert_eq!(hits.load(Ordering::SeqCst), before);
    }

    #[test]
    fn a_name_that_points_at_this_computer_is_refused_at_the_connection() {
        // Allowed by name, as any public name would be, but it resolves to this computer. The
        // server must not be reached, and the failure must be the refusal, not a refused connection.
        let hits = Arc::new(AtomicUsize::new(0));
        let port = serve(hits.clone(), vec![("/a.png", OK_PNG.to_owned(), png())]);
        let policy = Policy { allow_http: true, allow_private: false };
        let error = agent(policy).get(format!("http://localhost:{port}/a.png")).call().expect_err("refused");
        assert!(matches!(error, ureq::Error::HostNotFound), "{error:?}");
        assert_eq!(hits.load(Ordering::SeqCst), 0, "nothing reached the server");
        let open = agent(Policy::local_testing()).get(format!("http://localhost:{port}/a.png")).call();
        assert!(open.is_ok(), "the same request is fine once private addresses are allowed");
    }

    #[test]
    fn a_redirect_cannot_lead_somewhere_that_is_not_allowed() {
        let hits = Arc::new(AtomicUsize::new(0));
        let secret = Arc::new(AtomicUsize::new(0));
        let inner = serve(secret.clone(), vec![("/secret.png", OK_PNG.to_owned(), png())]);
        let outer = serve(
            hits.clone(),
            vec![("/go", format!("HTTP/1.1 302 Found\r\nLocation: http://localhost:{inner}/secret.png"), Vec::new())],
        );
        // The first stop is allowed to be on this computer for the test, the second is not.
        let policy = Policy { allow_http: true, allow_private: false };
        let error = agent(policy).get(format!("http://localhost:{outer}/go")).call().expect_err("refused");
        assert!(matches!(error, ureq::Error::HostNotFound), "{error:?}");
        assert_eq!(secret.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn the_fetcher_loads_in_the_background_and_remembers_each_answer() {
        let hits = Arc::new(AtomicUsize::new(0));
        let port = serve(hits.clone(), vec![("/a.png", OK_PNG.to_owned(), png())]);
        let ctx = egui::Context::default();
        let mut fetcher = Fetcher::new(Policy::local_testing());
        let url = format!("http://127.0.0.1:{port}/a.png");
        let missing = format!("http://127.0.0.1:{port}/none.png");
        assert!(matches!(fetcher.request(&ctx, &url), State::Loading));
        assert!(matches!(fetcher.request(&ctx, &missing), State::Loading));
        for _ in 0..200 {
            fetcher.poll(&ctx);
            if !matches!(fetcher.state(&url), Some(State::Loading))
                && !matches!(fetcher.state(&missing), Some(State::Loading))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        match fetcher.state(&url) {
            Some(State::Ready { natural, .. }) => assert_eq!(*natural, egui::vec2(30.0, 20.0)),
            _ => panic!("the picture should have loaded"),
        }
        assert!(matches!(fetcher.state(&missing), Some(State::Failed(_))));
        let seen = hits.load(Ordering::SeqCst);
        fetcher.request(&ctx, &url);
        fetcher.request(&ctx, &missing);
        assert_eq!(hits.load(Ordering::SeqCst), seen, "each address is asked for once");
        fetcher.clear();
        assert!(fetcher.state(&url).is_none());
    }

    #[test]
    fn a_page_cannot_ask_for_endless_pictures_and_refused_ones_cost_nothing() {
        let ctx = egui::Context::default();
        let mut fetcher = Fetcher::new(Policy::strict());
        // Refused addresses are answered on the spot and do not count against the page.
        for n in 0..200 {
            assert!(matches!(fetcher.request(&ctx, &format!("http://insecure.example/{n}.png")), State::Failed(_)));
        }
        assert_eq!(fetcher.asked, 0);
        assert!(matches!(fetcher.request(&ctx, "https://127.0.0.1/a.png"), State::Failed(_)));
        // Valid ones are limited. Nothing here can be reached, because the policy is the strict one
        // and the names do not exist, so the threads end quickly.
        let mut failed_for_count = 0;
        for n in 0..(PER_PAGE + 20) {
            if let State::Failed(reason) = fetcher.request(&ctx, &format!("https://picture-{n}.invalid/a.png"))
                && reason.contains("too many")
            {
                failed_for_count += 1;
            }
        }
        assert_eq!(failed_for_count, 20);
    }
}
