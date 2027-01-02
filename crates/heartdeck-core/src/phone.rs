//! The big screen for a phone or a TV in the same local network. Off until the user turns it on.
//!
//! This server is separate from [`crate::server`], which only this computer can reach. It has one
//! page, one feed with a pulse in it and one that takes the pulse of a phone, all behind a secret key that is a part of the link.
//! The connection is not encrypted: a phone does not trust certificates of a home computer.

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Path, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use qrcodegen::{QrCode, QrCodeEcc};
use serde::Serialize;
use tokio::{
    net::TcpListener,
    runtime::Handle,
    sync::watch,
    time::{interval, sleep, sleep_until, timeout, Instant},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{
    bridge::{Hub, Said, SILENCE},
    people::Person,
    run,
    settings::Language,
    state::{HrState, Status},
    workout::{self, Board},
};

const PORTS: std::ops::RangeInclusive<u16> = 47820..=47839;
/// How often a taken port is tried again and the addresses of the computer are read.
const LOOK: Duration = Duration::from_secs(3);
/// The page takes a longer silence for a lost connection.
const REPEAT: Duration = Duration::from_secs(3);
const MAX_CLIENTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct PhoneStatus {
    pub on: bool,
    pub port: Option<u16>,
    /// The port is taken by another program. Retried until it is free.
    pub busy: bool,
    /// Connected phones.
    pub clients: usize,
    /// Names of the phones and watches that send a heart rate here.
    pub bridges: Vec<String>,
    /// One for every network the computer is in, the most likely one first.
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Link {
    pub url: String,
    /// The QR code of the link: an SVG path of dark squares, and how many of them make a side.
    pub path: String,
    pub size: i32,
}

impl Link {
    fn new(address: Ipv4Addr, port: u16, key: &str) -> Self {
        let url = format!("http://{address}:{port}/{key}/");
        let code = QrCode::encode_text(&url, QrCodeEcc::Medium).expect("a short link fits");
        let size = code.size();
        let path = (0..size)
            .flat_map(|y| (0..size).map(move |x| (x, y)))
            .filter(|&(x, y)| code.get_module(x, y))
            .map(|(x, y)| format!("M{x} {y}h1v1h-1z"))
            .collect();
        Self { url, path, size }
    }
}

/// The secret part of the link. Easy to type on a TV: no letters that look like others.
pub fn new_key() -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    let letter = |byte: &u8| char::from(LETTERS[usize::from(byte % 32)]);
    bytes.iter().map(letter).collect()
}

/// What the page shows.
#[derive(Clone)]
pub struct Outputs {
    pub heart: watch::Receiver<HrState>,
    pub language: watch::Receiver<Language>,
    pub workout: watch::Receiver<Option<workout::State>>,
    pub run: watch::Receiver<Option<run::Board>>,
    pub people: watch::Receiver<Vec<Person>>,
    /// Takes the heart rate from phones.
    pub hub: Arc<Hub>,
}

/// Stops when dropped or switched off.
#[derive(Default)]
pub struct Phone {
    status: watch::Sender<PhoneStatus>,
    stop: Option<DropGuard>,
}

#[derive(Clone)]
struct Feed {
    outputs: Outputs,
    status: watch::Sender<PhoneStatus>,
    stop: CancellationToken,
    key: String,
}

impl Phone {
    pub fn subscribe(&self) -> watch::Receiver<PhoneStatus> {
        self.status.subscribe()
    }

    /// Starts on the given port or on the first free one. Replaces what ran before, so phones
    /// with an old key are disconnected.
    pub fn start(&mut self, runtime: &Handle, port: Option<u16>, key: &str, outputs: Outputs) {
        self.stop();
        // An empty key would open the page to everybody.
        if key.is_empty() {
            return;
        }
        let stop = CancellationToken::new();
        // Every start has its own status: a phone that is just leaving is not counted in the new one.
        let feed = Feed {
            outputs,
            status: self.status.clone(),
            stop: stop.clone(),
            key: key.into(),
        };
        self.stop = Some(stop.clone().drop_guard());
        self.status.send_replace(PhoneStatus {
            on: true,
            port,
            ..Default::default()
        });
        runtime.spawn(async move {
            stop.run_until_cancelled(run(port, feed)).await;
        });
    }

    pub fn stop(&mut self) {
        self.stop = None;
        self.status.send_replace(PhoneStatus::default());
    }
}

async fn run(port: Option<u16>, feed: Feed) {
    let listener = loop {
        if let Some(listener) = bind(port).await {
            break listener;
        }
        feed.update(|s| s.busy = true);
        sleep(LOOK).await;
    };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else {
        return;
    };
    let service = router(feed.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let addresses = async {
        let mut before = None;
        loop {
            let now = tokio::task::spawn_blocking(addresses).await;
            let now = now.unwrap_or_default();
            if before.as_ref() != Some(&now) {
                let links = now.iter().map(|a| Link::new(*a, port, &feed.key)).collect();
                feed.update(|s| {
                    s.port = Some(port);
                    s.busy = false;
                    s.links = links;
                });
                before = Some(now);
            }
            sleep(LOOK).await;
        }
    };
    tokio::select! {
        result = axum::serve(listener, service) => {
            if let Err(error) = result {
                log::warn!("the page for phones stopped: {error}");
            }
        }
        () = addresses => {}
    }
}

async fn bind(port: Option<u16>) -> Option<TcpListener> {
    let candidates = port.map_or(PORTS, |port| port..=port);
    for port in candidates {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).await {
            return Some(listener);
        }
    }
    None
}

impl Feed {
    /// Leaves the status alone after a stop: by then it may belong to the next start.
    fn update(&self, change: impl FnOnce(&mut PhoneStatus)) {
        self.status.send_if_modified(|status| {
            if self.stop.is_cancelled() {
                return false;
            }
            let before = status.clone();
            change(status);
            *status != before
        });
    }
}

/// Addresses of this computer that a phone nearby may reach.
fn addresses() -> Vec<Ipv4Addr> {
    // Nothing is sent. The system only tells which of its addresses it would send from. The
    // target is outside the local network, because macOS asks the user about targets inside.
    let main = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect(("192.0.2.1", 9))?;
            socket.local_addr()
        })
        .map(|address| address.ip());
    let mut found: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if ip.is_private() => {
                let main = main.as_ref().is_ok_and(|main| *main == ip);
                Some((is_virtual(&interface.name), !main, ip))
            }
            _ => None,
        })
        .collect();
    found.sort();
    found.dedup();
    found.into_iter().map(|(_, _, ip)| ip).collect()
}

/// Networks of virtual machines and VPNs, where no phone is.
fn is_virtual(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "vethernet",
        "virtual",
        "vbox",
        "vmware",
        "vmnet",
        "docker",
        "hyper-v",
        "wsl",
        "vpn",
        "wireguard",
        "openvpn",
        "tailscale",
        "zerotier",
        "hamachi",
        "radmin",
    ]
    .iter()
    .any(|part| name.contains(part))
        || ["utun", "tun", "tap", "wg", "br-", "veth", "ppp"]
            .iter()
            .any(|start| name.starts_with(start))
}

fn router(feed: Feed) -> Router {
    const HTML: &str = "text/html; charset=utf-8";
    const CSS: &str = "text/css; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    let file = |kind: &'static str, body: &'static [u8]| {
        get(move || async move { ([(header::CONTENT_TYPE, kind)], body) })
    };
    // The same relative paths as in the `ui` folder, so one page serves both the phone and the
    // window of the program.
    Router::new()
        // A link typed by hand often loses its last slash.
        .route(
            "/{key}",
            get(|Path(key): Path<String>| async move { Redirect::to(&format!("/{key}/")) }),
        )
        .route(
            "/{key}/",
            file(HTML, include_bytes!("../../../ui/big.html")),
        )
        .route(
            "/{key}/big.css",
            file(CSS, include_bytes!("../../../ui/big.css")),
        )
        .route(
            "/{key}/big.js",
            file(JS, include_bytes!("../../../ui/big.js")),
        )
        .route(
            "/{key}/awake.js",
            file(JS, include_bytes!("../../../ui/awake.js")),
        )
        .route(
            "/{key}/people.js",
            file(JS, include_bytes!("../../../ui/people.js")),
        )
        .route(
            "/{key}/signal.js",
            file(JS, include_bytes!("../../../ui/signal.js")),
        )
        .route(
            "/{key}/track.js",
            file(JS, include_bytes!("../../../ui/track.js")),
        )
        .route(
            "/{key}/i18n.js",
            file(JS, include_bytes!("../../../ui/i18n.js")),
        )
        .route(
            "/{key}/overlay/font.woff2",
            file(
                "font/woff2",
                include_bytes!("../../../ui/overlay/font.woff2"),
            ),
        )
        .route("/{key}/ws", get(stream))
        .route("/{key}/bridge", get(bridge))
        .layer(middleware::from_fn_with_state(feed.clone(), guard))
        .with_state(feed)
}

/// Lets in only those who know the key, and only from the local network even if the computer has
/// a public address. The answer to everybody else does not tell what is here.
///
/// `Host` has to be an address: a name could belong to a site that points it at this computer.
/// `Origin` keeps scripts of other pages away from the feed.
async fn guard(
    State(feed): State<Feed>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let key = request.uri().path().split('/').nth(1);
    let near = matches!(peer.ip(), IpAddr::V4(ip) if ip.is_private() || ip.is_loopback());
    let known = near && key == Some(feed.key.as_str()) && !feed.stop.is_cancelled();
    let Some(host) = address(request.headers()).filter(|_| known) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; media-src data:; \
         connect-src ws://{host}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    );
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
        // The address of the page has the key in it.
        (header::REFERRER_POLICY, "no-referrer"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

/// The `Host` header, if it and `Origin` are as they have to be. The web sockets of iPhones leave
/// the port out.
fn address(headers: &HeaderMap) -> Option<SocketAddr> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let host: SocketAddr =
        (host.parse().ok()).or_else(|| Some((host.parse::<IpAddr>().ok()?, 80).into()))?;
    let own = format!("http://{host}");
    let origin = headers.get(header::ORIGIN);
    origin.is_none_or(|o| o == own.as_str()).then_some(host)
}

/// Only what the page draws. The name of the sensor and the like stay on the computer.
#[derive(Serialize)]
struct Update {
    status: Status,
    bpm: Option<u16>,
    zone: Option<u8>,
    percent: Option<u16>,
    language: Language,
    workout: Option<Board>,
    run: Option<run::Board>,
    /// Everybody, if there are several. With the names the user gave them.
    people: Vec<Person>,
}

async fn stream(State(feed): State<Feed>, upgrade: WebSocketUpgrade) -> Response {
    if feed.status.borrow().clients >= MAX_CLIENTS {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    upgrade
        .max_message_size(1024)
        .on_upgrade(move |socket| async move {
            feed.update(|s| s.clients += 1);
            let stop = feed.stop.clone();
            stop.run_until_cancelled(push(socket, feed.outputs.clone()))
                .await;
            feed.update(|s| s.clients = s.clients.saturating_sub(1));
        })
}

/// Takes the heart rate of a phone. See `docs/phone-protocol.md`.
async fn bridge(State(feed): State<Feed>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(1024)
        .on_upgrade(move |socket| async move {
            let hub = feed.outputs.hub.clone();
            let tell = || feed.update(|s| s.bridges = hub.names().borrow().clone());
            feed.stop
                .run_until_cancelled(receive(socket, &hub, tell))
                .await;
            tell();
        })
}

async fn receive(mut socket: WebSocket, hub: &Arc<Hub>, entered: impl Fn()) {
    let first = timeout(SILENCE, said(&mut socket)).await;
    let Ok(Some(Said::Hello(hello))) = first else {
        return;
    };
    let Some(mut visit) = hub.enter(&hello) else {
        return;
    };
    entered();
    let mut repeat = interval(REPEAT);
    let mut silence = Instant::now() + SILENCE;
    loop {
        tokio::select! {
            said = said(&mut socket) => match said {
                Some(said) if visit.hear(&said) => {
                    silence = Instant::now() + SILENCE;
                    continue;
                }
                _ => return,
            },
            // A phone that has left the network says no goodbye.
            () = sleep_until(silence) => return,
            _ = repeat.tick() => {}
            () = visit.changed() => {}
        }
        let Ok(json) = serde_json::to_string(&visit.answer()) else {
            return;
        };
        let sent = timeout(
            Duration::from_secs(5),
            socket.send(Message::Text(json.into())),
        );
        if !matches!(sent.await, Ok(Ok(()))) {
            return;
        }
    }
}

/// The next thing a phone says. Nothing after the end or after something that is not ours.
async fn said(socket: &mut WebSocket) -> Option<Said> {
    match socket.recv().await?.ok()? {
        Message::Text(text) => serde_json::from_str(&text).ok(),
        Message::Ping(_) | Message::Pong(_) => Some(Said::Here),
        Message::Binary(_) | Message::Close(_) => None,
    }
}

/// Sends every change, and the current state again when nothing changes: a phone that has left
/// the network gets no notice of that, only silence.
async fn push(mut socket: WebSocket, mut outputs: Outputs) {
    let mut repeat = interval(REPEAT);
    loop {
        let update = {
            let heart = outputs.heart.borrow_and_update();
            Update {
                status: heart.status,
                bpm: heart.bpm,
                zone: heart.zone,
                percent: heart.percent,
                language: *outputs.language.borrow_and_update(),
                workout: outputs
                    .workout
                    .borrow_and_update()
                    .as_ref()
                    .map(|workout| workout.board.clone()),
                run: outputs.run.borrow_and_update().clone(),
                people: outputs.people.borrow_and_update().clone(),
            }
        };
        let Ok(json) = serde_json::to_string(&update) else {
            return;
        };
        let sent = timeout(
            Duration::from_secs(5),
            socket.send(Message::Text(json.into())),
        );
        if !matches!(sent.await, Ok(Ok(()))) {
            return;
        }
        repeat.reset();
        tokio::select! {
            changed = outputs.heart.changed() => if changed.is_err() { return },
            changed = outputs.language.changed() => if changed.is_err() { return },
            changed = outputs.workout.changed() => if changed.is_err() { return },
            changed = outputs.run.changed() => if changed.is_err() { return },
            changed = outputs.people.changed() => if changed.is_err() { return },
            _ = repeat.tick() => {}
            incoming = socket.recv() => if !matches!(incoming, Some(Ok(_))) { return },
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{client::IntoClientRequest, Error as WsError},
    };

    use super::*;
    use crate::{
        ble::{Kind, LinkEvent, Radio},
        hrs::Measurement,
        state::Publisher,
        workout::{Plan, Workout},
    };

    const KEY: &str = "abcdefghjkmn";

    struct Bench {
        phone: Phone,
        heart: watch::Sender<HrState>,
        language: watch::Sender<Language>,
        workout: Workout,
        run: watch::Sender<Option<run::Board>>,
        people: watch::Sender<Vec<Person>>,
        hub: Arc<Hub>,
        port: u16,
    }

    impl Bench {
        async fn new() -> Self {
            let heart = watch::Sender::new(HrState::default());
            let language = watch::Sender::new(Language::Ru);
            let mut bench = Self {
                phone: Phone::default(),
                heart,
                language,
                workout: Workout::default(),
                run: watch::Sender::default(),
                people: watch::Sender::default(),
                hub: Arc::default(),
                port: 0,
            };
            bench.start(KEY).await;
            bench
        }

        async fn start(&mut self, key: &str) {
            let outputs = Outputs {
                heart: self.heart.subscribe(),
                language: self.language.subscribe(),
                workout: self.workout.subscribe(),
                run: self.run.subscribe(),
                people: self.people.subscribe(),
                hub: self.hub.clone(),
            };
            // Any free port, so that tests do not get in each other's way.
            self.phone.start(&Handle::current(), Some(0), key, outputs);
            let ready = |s: &PhoneStatus| s.port.is_some_and(|port| port != 0);
            self.port = self.wait(ready).await.port.unwrap();
        }

        async fn wait(&self, ready: impl FnMut(&PhoneStatus) -> bool) -> PhoneStatus {
            let mut status = self.phone.subscribe();
            let found = timeout(Duration::from_secs(10), status.wait_for(ready)).await;
            let status = found.expect("the status in time").unwrap();
            status.clone()
        }

        fn beat(&self, bpm: u16) {
            Publisher::new(self.heart.clone()).measurement(Measurement {
                bpm,
                ..Default::default()
            });
        }

        async fn get(&self, path: &str, headers: &[(&str, &str)]) -> (u16, String) {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            let mut request = client.get(format!("http://127.0.0.1:{}{path}", self.port));
            for (name, value) in headers {
                request = request.header(*name, *value);
            }
            let response = request.send().await.unwrap();
            let status = response.status().as_u16();
            let body = response.bytes().await.unwrap();
            (status, String::from_utf8_lossy(&body).into_owned())
        }

        /// The connection of the app.
        async fn bridge(&self, key: &str) -> Result<Socket, u16> {
            self.open(&format!("{key}/bridge"), None).await
        }

        async fn socket(&self, key: &str, origin: Option<&str>) -> Result<Socket, u16> {
            self.open(&format!("{key}/ws"), origin).await
        }

        async fn open(&self, path: &str, origin: Option<&str>) -> Result<Socket, u16> {
            let url = format!("ws://127.0.0.1:{}/{path}", self.port);
            let mut request = url.into_client_request().unwrap();
            if let Some(origin) = origin {
                let origin = origin.parse().unwrap();
                request.headers_mut().insert("origin", origin);
            }
            match connect_async(request).await {
                Ok((socket, _)) => Ok(socket),
                Err(WsError::Http(response)) => Err(response.status().as_u16()),
                Err(error) => panic!("{error}"),
            }
        }
    }

    type Socket = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;

    async fn next_json(
        socket: &mut (impl StreamExt<Item = Result<tokio_tungstenite::tungstenite::Message, WsError>>
                  + Unpin),
    ) -> serde_json::Value {
        let message = timeout(Duration::from_secs(10), socket.next()).await;
        let message = message.expect("a message in time").unwrap().unwrap();
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn the_key_opens_the_page_and_everything_it_loads() {
        let b = Bench::new().await;
        let (status, page) = b.get(&format!("/{KEY}/"), &[]).await;
        assert_eq!(status, 200);
        let mut files: Vec<_> = page
            .split('"')
            .filter(|part| part.ends_with(".js") || part.ends_with(".css"))
            .collect();
        assert!(files.len() >= 4, "{files:?}");
        files.push("overlay/font.woff2");
        for file in files {
            assert_eq!(b.get(&format!("/{KEY}/{file}"), &[]).await.0, 200, "{file}");
        }
        // Without the slash at the end, too.
        assert_eq!(b.get(&format!("/{KEY}"), &[]).await, (200, page));
    }

    #[tokio::test]
    async fn without_the_key_there_is_nothing() {
        let b = Bench::new().await;
        for path in [
            "/",
            "//",
            "//ws",
            "/ws",
            "/abcdefghjkmo/",
            "/abc/",
            "/api/heart",
            &format!("/x/{KEY}/"),
            &format!("/{KEY}/api/heart"),
            &format!("/{KEY}/../settings.json"),
        ] {
            let (status, body) = b.get(path, &[]).await;
            assert_eq!((status, body.as_str()), (404, ""), "{path}");
        }
        assert_eq!(b.socket("wrong", None).await.err(), Some(404));
    }

    #[tokio::test]
    async fn other_web_pages_cannot_read_the_pulse() {
        let b = Bench::new().await;
        let page = format!("/{KEY}/");
        for foreign in [
            ("host", "evil.example"),
            ("host", "localhost:47820"),
            ("origin", "https://evil.example"),
            ("origin", "null"),
        ] {
            assert_eq!(b.get(&page, &[foreign]).await.0, 404, "{foreign:?}");
        }
        // An iPhone asks like this.
        assert_eq!(b.get(&page, &[("host", "127.0.0.1")]).await.0, 200);
        let own = format!("http://127.0.0.1:{}", b.port);
        assert!(b.socket(KEY, Some(&own)).await.is_ok());
        let foreign = b.socket(KEY, Some("https://evil.example")).await;
        assert_eq!(foreign.err(), Some(404));
    }

    #[tokio::test]
    async fn sends_the_pulse_without_the_name_of_the_sensor() {
        let mut b = Bench::new().await;
        let publisher = Publisher::new(b.heart.clone());
        publisher.reset(None, Some("Belt 14491".into()), Status::Searching);
        b.beat(72);
        let mut socket = b.socket(KEY, None).await.unwrap();
        let first = next_json(&mut socket).await;
        let expected = serde_json::json!({
            "status": "connected", "bpm": 72, "zone": 1, "percent": 39, "language": "ru",
            "run": null, "workout": null, "people": []
        });
        assert_eq!(first, expected);
        assert_eq!(b.wait(|s| s.clients == 1).await.clients, 1);
        b.beat(150);
        assert_eq!(next_json(&mut socket).await["zone"], 4);
        b.language.send_replace(Language::En);
        assert_eq!(next_json(&mut socket).await["language"], "en");
        // Nothing changes, and the phone still hears that the computer is there.
        assert_eq!(next_json(&mut socket).await["bpm"], 150);
        b.workout.start(Plan::default(), 0);
        let workout = next_json(&mut socket).await["workout"].take();
        assert_eq!(
            (&workout["phase"], &workout["left_s"]),
            (&"warm_up".into(), &300.into())
        );
        drop(socket);
        b.wait(|s| s.clients == 0).await;
    }

    #[tokio::test]
    async fn takes_the_pulse_of_a_phone() {
        use tokio_tungstenite::tungstenite::Message;
        let b = Bench::new().await;
        assert_eq!(b.bridge("wrong").await.err(), Some(404));
        let mut wishes = b.hub.wishes();
        let mut app = b.bridge(KEY).await.unwrap();
        let hello = r#"{"type":"hello","id":"a1b2c3d4","name":"Pixel"}"#;
        app.send(Message::text(hello)).await.unwrap();
        assert_eq!(next_json(&mut app).await["used"], false);
        let status = b.wait(|s| !s.bridges.is_empty()).await;
        assert_eq!((status.bridges, status.clients), (vec!["Pixel".into()], 0));

        app.send(Message::text(r#"{"type":"use"}"#)).await.unwrap();
        let wish = wishes.recv().await.unwrap();
        b.hub.set_used(vec![wish.id.clone()]);
        while next_json(&mut app).await["used"] == false {}
        let mut link = b.hub.connect(&wish.id, Kind::Heart).await.unwrap();
        app.send(Message::text(r#"{"type":"heart","bpm":88}"#))
            .await
            .unwrap();
        let beat = timeout(Duration::from_secs(10), link.events.recv()).await;
        assert_eq!(beat.unwrap(), Some(LinkEvent::Data(vec![0, 88])));

        app.close(None).await.unwrap();
        b.wait(|s| s.bridges.is_empty()).await;
        // Somebody who does not introduce themselves is not listened to.
        let mut rude = b.bridge(KEY).await.unwrap();
        rude.send(Message::text(r#"{"type":"heart","bpm":88}"#))
            .await
            .unwrap();
        let closed = async { while let Some(Ok(_)) = rude.next().await {} };
        timeout(Duration::from_secs(10), closed).await.unwrap();
    }

    #[tokio::test]
    async fn a_new_key_and_switching_off_disconnect_phones() {
        let mut b = Bench::new().await;
        let mut old = b.socket(KEY, None).await.unwrap();
        next_json(&mut old).await;
        b.start("npqrstuvwxyz").await;
        let closed = async { while let Some(Ok(_)) = old.next().await {} };
        timeout(Duration::from_secs(10), closed).await.unwrap();
        assert_eq!(b.socket(KEY, None).await.err(), Some(404));
        let mut socket = b.socket("npqrstuvwxyz", None).await.unwrap();
        next_json(&mut socket).await;
        assert_eq!(b.wait(|s| s.clients > 0).await.clients, 1);

        b.phone.stop();
        let closed = async { while let Some(Ok(_)) = socket.next().await {} };
        timeout(Duration::from_secs(10), closed).await.unwrap();
        assert_eq!(*b.phone.subscribe().borrow(), PhoneStatus::default());
        let address = (Ipv4Addr::LOCALHOST, b.port);
        for _ in 0..50 {
            if tokio::net::TcpStream::connect(address).await.is_err() {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
        panic!("the port is still open");
    }

    #[tokio::test]
    async fn an_empty_key_starts_nothing() {
        let outputs = Outputs {
            heart: watch::Sender::new(HrState::default()).subscribe(),
            language: watch::Sender::new(Language::Ru).subscribe(),
            workout: Workout::default().subscribe(),
            run: watch::Sender::default().subscribe(),
            people: watch::Sender::default().subscribe(),
            hub: Arc::default(),
        };
        let mut phone = Phone::default();
        phone.start(&Handle::current(), Some(0), "", outputs);
        assert!(!phone.subscribe().borrow().on);
    }

    #[tokio::test]
    async fn opens_by_the_address_in_the_link() {
        let b = Bench::new().await;
        for link in b.wait(|_| true).await.links {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            assert_eq!(client.get(&link.url).send().await.unwrap().status(), 200);
        }
    }

    #[test]
    fn keys_are_different_and_long() {
        let (a, b) = (new_key(), new_key());
        assert_ne!(a, b);
        assert_eq!(a.len(), 12);
    }

    #[test]
    fn the_code_has_its_three_corners() {
        let link = Link::new(Ipv4Addr::new(192, 168, 1, 20), 47820, KEY);
        assert_eq!(link.url, format!("http://192.168.1.20:47820/{KEY}/"));
        let last = link.size - 7;
        for corner in [
            "M0 0h".to_string(),
            format!("M{last} 0h"),
            format!("M0 {last}h"),
        ] {
            assert!(link.path.contains(&corner));
        }
    }

    #[test]
    fn networks_without_phones() {
        for name in ["vEthernet (WSL)", "docker0", "utun4", "Radmin VPN", "tun0"] {
            assert!(is_virtual(name), "{name}");
        }
        for name in [
            "Wi-Fi",
            "Ethernet",
            "Беспроводная сеть",
            "en0",
            "wlan0",
            "eth0",
        ] {
            assert!(!is_virtual(name), "{name}");
        }
    }
}
