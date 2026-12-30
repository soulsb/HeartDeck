//! The page for OBS and the local data feed. The format is described in `docs/local-api.md`.
//!
//! Only this computer can connect, and a web page opened in a browser cannot read
//! the heart rate: see [`guard`].

use std::{net::Ipv4Addr, time::Duration};

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, Request, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpListener,
    runtime::Handle,
    sync::watch,
    time::{interval, sleep, timeout},
};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{state::HrState, themes::View};

/// Tried in this order when no port has been chosen yet.
const PORTS: std::ops::RangeInclusive<u16> = 47800..=47819;
const RETRY: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ServerStatus {
    pub port: Option<u16>,
    /// The port is taken by another program. Retried until it is free.
    pub busy: bool,
    /// Connected OBS pages and other programs.
    pub clients: usize,
}

/// Stops when dropped.
pub struct Server {
    status: watch::Sender<ServerStatus>,
    _stop: Option<DropGuard>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            status: watch::Sender::new(ServerStatus::default()),
            _stop: None,
        }
    }
}

impl Server {
    pub fn subscribe(&self) -> watch::Receiver<ServerStatus> {
        self.status.subscribe()
    }

    /// Starts on the given port, or on the first free one except `avoid`. Replaces the
    /// server that ran before.
    pub fn start(
        &mut self,
        runtime: &Handle,
        port: Option<u16>,
        avoid: Option<u16>,
        heart: watch::Receiver<HrState>,
        view: watch::Receiver<View>,
    ) {
        let stop = CancellationToken::new();
        let feed = Feed {
            heart,
            view,
            status: self.status.clone(),
            stop: stop.clone(),
        };
        // The old server goes first, otherwise it would hold the port.
        self._stop = Some(stop.drop_guard());
        self.status.send_modify(|s| {
            s.port = port;
            s.busy = false;
        });
        runtime.spawn(async move {
            let stop = feed.stop.clone();
            stop.run_until_cancelled(run(port, avoid, feed)).await;
        });
    }
}

async fn run(port: Option<u16>, avoid: Option<u16>, feed: Feed) {
    let listener = loop {
        if let Some(listener) = bind(port, avoid).await {
            break listener;
        }
        feed.status
            .send_if_modified(|s| !std::mem::replace(&mut s.busy, true));
        sleep(RETRY).await;
    };
    let port = listener.local_addr().map(|a| a.port()).ok();
    feed.status.send_modify(|s| {
        s.port = port;
        s.busy = false;
    });
    if let Err(error) = axum::serve(listener, router(feed)).await {
        log::warn!("the OBS page stopped: {error}");
    }
}

async fn bind(port: Option<u16>, avoid: Option<u16>) -> Option<TcpListener> {
    let candidates = match port {
        Some(port) => port..=port,
        None => PORTS,
    };
    for port in candidates.filter(|p| Some(*p) != avoid) {
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            return Some(listener);
        }
    }
    None
}

#[derive(Clone)]
struct Feed {
    heart: watch::Receiver<HrState>,
    view: watch::Receiver<View>,
    status: watch::Sender<ServerStatus>,
    stop: CancellationToken,
}

fn router(feed: Feed) -> Router {
    const HTML: &str = "text/html; charset=utf-8";
    const CSS: &str = "text/css; charset=utf-8";
    const JS: &str = "text/javascript; charset=utf-8";
    let file = |kind: &'static str, body: &'static str| {
        get(move || async move { ([(header::CONTENT_TYPE, kind)], body) })
    };
    Router::new()
        .route(
            "/",
            file(HTML, include_str!("../../../ui/overlay/index.html")),
        )
        .route(
            "/overlay.css",
            file(CSS, include_str!("../../../ui/overlay/overlay.css")),
        )
        .route(
            "/overlay.js",
            file(JS, include_str!("../../../ui/overlay/overlay.js")),
        )
        .route(
            "/stage.js",
            file(JS, include_str!("../../../ui/overlay/stage.js")),
        )
        .route(
            "/offline.js",
            file(JS, include_str!("../../../ui/overlay/offline.js")),
        )
        .route("/api/heart", get(current))
        .route("/ws", get(stream))
        .layer(middleware::from_fn(guard))
        .with_state(feed)
}

/// Any web page may send requests to 127.0.0.1, so listening locally is not enough:
/// - a foreign `Host` means a site has pointed its own name at this computer (DNS rebinding);
/// - a foreign `Origin` means a script of another page. Browsers do not protect WebSockets
///   from that, the server has to. Programs outside a browser send no `Origin`;
/// - `Sec-Fetch-Site` covers requests that carry no `Origin`, such as `<script src>`.
///
/// The response headers keep the page out of foreign frames.
async fn guard(request: Request, next: Next) -> Response {
    if !allowed(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let host = request.headers()[header::HOST].to_str().unwrap_or_default();
    let policy = format!(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src data:; worker-src 'self'; \
         connect-src 'self' ws://{host}; frame-ancestors 'none'"
    );
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    if let Ok(policy) = HeaderValue::from_str(&policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    for (name, value) in [
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-cache"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    response
}

fn allowed(headers: &HeaderMap) -> bool {
    let text = |name: &str| headers.get(name).map(|v| v.to_str().unwrap_or("?"));
    let Some(host) = text("host") else {
        return false;
    };
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    let own_origin = format!("http://{host}");
    matches!(name, "127.0.0.1" | "localhost")
        && text("origin").is_none_or(|origin| origin == own_origin)
        && matches!(text("sec-fetch-site"), None | Some("same-origin" | "none"))
}

#[derive(Serialize)]
struct Update<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    /// Grows when the format changes in a way that breaks readers.
    version: u32,
    #[serde(flatten)]
    heart: &'a HrState,
}

impl<'a> Update<'a> {
    fn new(heart: &'a HrState) -> Self {
        Self {
            kind: "heart",
            version: 1,
            heart,
        }
    }
}

#[derive(Serialize)]
struct LookUpdate<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    version: u32,
    #[serde(flatten)]
    view: &'a View,
}

async fn current(State(feed): State<Feed>) -> Response {
    let heart = feed.heart.borrow().clone();
    Json(Update::new(&heart)).into_response()
}

#[derive(Deserialize)]
struct StreamOptions {
    /// Present when the client draws the theme and needs to know how.
    look: Option<String>,
}

async fn stream(
    State(feed): State<Feed>,
    Query(options): Query<StreamOptions>,
    upgrade: WebSocketUpgrade,
) -> Response {
    let view = options.look.is_some().then_some(feed.view);
    // Nothing useful comes from clients, so there is no reason to accept much.
    upgrade
        .max_message_size(1024)
        .on_upgrade(move |socket| async move {
            feed.status.send_modify(|s| s.clients += 1);
            let stop = feed.stop.clone();
            stop.run_until_cancelled(push(socket, feed.heart, view))
                .await;
            feed.status.send_modify(|s| s.clients -= 1);
        })
}

/// Sends the current state at once and then every change. A slow reader skips to the
/// latest state instead of getting a growing queue.
async fn push(
    mut socket: WebSocket,
    mut heart: watch::Receiver<HrState>,
    mut view: Option<watch::Receiver<View>>,
) {
    heart.mark_changed();
    if let Some(view) = &mut view {
        view.mark_changed();
    }
    let mut ping = interval(PING);
    loop {
        let message = tokio::select! {
            // The look goes first, so the page never draws a pulse in the wrong theme.
            biased;
            changed = async {
                match &mut view {
                    Some(view) => view.changed().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(view) = view.as_mut().filter(|_| changed.is_ok()) else {
                    return;
                };
                let view = view.borrow_and_update().clone();
                match serde_json::to_string(&LookUpdate { kind: "look", version: 1, view: &view }) {
                    Ok(json) => Message::Text(json.into()),
                    Err(_) => return,
                }
            }
            changed = heart.changed() => {
                if changed.is_err() {
                    return;
                }
                let state = heart.borrow_and_update().clone();
                match serde_json::to_string(&Update::new(&state)) {
                    Ok(json) => Message::Text(json.into()),
                    Err(_) => return,
                }
            }
            _ = ping.tick() => Message::Ping(Default::default()),
            incoming = socket.recv() => match incoming {
                Some(Ok(_)) => continue,
                _ => return,
            },
        };
        match timeout(Duration::from_secs(5), socket.send(message)).await {
            Ok(Ok(())) => {}
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use futures_util::StreamExt;
    use tokio_tungstenite::{
        connect_async,
        tungstenite::{client::IntoClientRequest, Error as WsError},
    };

    use super::*;
    use crate::{hrs::Measurement, state::Publisher};

    struct Bench {
        server: Server,
        heart: watch::Sender<HrState>,
        port: u16,
    }

    fn view() -> watch::Receiver<View> {
        let themes = crate::themes::Themes::new("/nonexistent".into());
        let sender = watch::Sender::new(themes.views(&Default::default()).obs);
        let view = sender.subscribe();
        // The program keeps the sender for as long as it runs.
        std::mem::forget(sender);
        view
    }

    async fn bench() -> Bench {
        let heart = watch::Sender::new(HrState::default());
        let mut server = Server::default();
        server.start(&Handle::current(), None, None, heart.subscribe(), view());
        let port = listening(&server).await;
        Bench {
            server,
            heart,
            port,
        }
    }

    async fn listening(server: &Server) -> u16 {
        let mut status = server.subscribe();
        let ready = status.wait_for(|s| s.port.is_some() && !s.busy);
        let port = timeout(Duration::from_secs(10), ready).await;
        let status = port.expect("the server starts").unwrap().clone();
        status.port.unwrap()
    }

    fn beat(heart: &watch::Sender<HrState>, bpm: u16) {
        Publisher::new(heart.clone()).measurement(Measurement {
            bpm,
            ..Default::default()
        });
    }

    async fn status(port: u16, path: &str, headers: &[(&str, &str)]) -> u16 {
        let mut request = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://127.0.0.1:{port}{path}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        request.send().await.unwrap().status().as_u16()
    }

    async fn next_json(
        socket: &mut (impl StreamExt<Item = Result<tokio_tungstenite::tungstenite::Message, WsError>>
                  + Unpin),
    ) -> serde_json::Value {
        loop {
            let message = timeout(Duration::from_secs(10), socket.next()).await;
            let message = message.expect("a message in time").unwrap().unwrap();
            if message.is_text() {
                return serde_json::from_str(message.to_text().unwrap()).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn sends_the_state_at_once_and_then_every_change() {
        let b = bench().await;
        beat(&b.heart, 72);
        let url = format!("ws://127.0.0.1:{}/ws", b.port);
        let (mut socket, _) = connect_async(url).await.unwrap();
        let first = next_json(&mut socket).await;
        assert_eq!(
            (&first["type"], &first["version"], &first["bpm"]),
            (&"heart".into(), &1.into(), &72.into())
        );
        assert_eq!(b.server.subscribe().borrow().clients, 1);
        beat(&b.heart, 73);
        assert_eq!(next_json(&mut socket).await["bpm"], 73);
        drop(socket);
        let mut status = b.server.subscribe();
        timeout(Duration::from_secs(10), status.wait_for(|s| s.clients == 0))
            .await
            .expect("the client is forgotten")
            .unwrap();
    }

    #[tokio::test]
    async fn the_look_is_sent_only_when_asked_for() {
        let b = bench().await;
        let url = format!("ws://127.0.0.1:{}/ws", b.port);
        let (mut page, _) = connect_async(format!("{url}?look=1")).await.unwrap();
        let look = next_json(&mut page).await;
        assert_eq!(
            (&look["type"], &look["theme"]["id"]),
            (&"look".into(), &"heart".into())
        );
        assert_eq!(next_json(&mut page).await["type"], "heart");
        let (mut other, _) = connect_async(url).await.unwrap();
        assert_eq!(next_json(&mut other).await["type"], "heart");
    }

    #[tokio::test]
    async fn other_web_pages_cannot_read_the_pulse() {
        let b = bench().await;
        let own = format!("http://127.0.0.1:{}", b.port);
        for path in ["/", "/api/heart"] {
            assert_eq!(status(b.port, path, &[]).await, 200);
            assert_eq!(status(b.port, path, &[("origin", &own)]).await, 200);
            for foreign in [
                ("origin", "https://evil.example"),
                ("origin", "null"),
                ("origin", "http://127.0.0.1:1"),
                ("host", "evil.example"),
                ("host", "127.0.0.1.evil.example:47800"),
                ("sec-fetch-site", "cross-site"),
                ("sec-fetch-site", "same-site"),
            ] {
                assert_eq!(status(b.port, path, &[foreign]).await, 403, "{foreign:?}");
            }
        }
        let connect = |origin: Option<String>| async {
            let mut request = format!("ws://127.0.0.1:{}/ws", b.port)
                .into_client_request()
                .unwrap();
            if let Some(origin) = origin {
                request
                    .headers_mut()
                    .insert("origin", origin.parse().unwrap());
            }
            match connect_async(request).await {
                Ok(_) => 101,
                Err(WsError::Http(response)) => response.status().as_u16(),
                Err(error) => panic!("{error}"),
            }
        };
        assert_eq!(connect(None).await, 101);
        assert_eq!(connect(Some(own.clone())).await, 101);
        assert_eq!(connect(Some("https://evil.example".into())).await, 403);
    }

    #[tokio::test]
    async fn is_not_reachable_from_the_network() {
        let b = bench().await;
        // Any address of this computer other than loopback stands in for the network.
        let socket = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
        if socket.connect("192.0.2.1:9").is_err() {
            return;
        }
        let address = socket.local_addr().unwrap().ip();
        if address.is_loopback() {
            return;
        }
        let connection = timeout(
            Duration::from_secs(3),
            tokio::net::TcpStream::connect((address, b.port)),
        )
        .await;
        assert!(!matches!(connection, Ok(Ok(_))));
    }

    #[tokio::test]
    async fn keeps_its_port_and_waits_while_it_is_taken() {
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = other.local_addr().unwrap().port();
        let heart = watch::Sender::new(HrState::default());
        let mut server = Server::default();
        server.start(
            &Handle::current(),
            Some(port),
            None,
            heart.subscribe(),
            view(),
        );
        let mut status = server.subscribe();
        let busy = timeout(Duration::from_secs(10), status.wait_for(|s| s.busy)).await;
        assert_eq!(busy.unwrap().unwrap().port, Some(port));
        drop(other);
        assert_eq!(listening(&server).await, port);
    }

    #[tokio::test]
    async fn restart_on_the_same_port_and_move_to_another() {
        let mut b = bench().await;
        let url = format!("ws://127.0.0.1:{}/ws", b.port);
        let (mut socket, _) = connect_async(url).await.unwrap();
        next_json(&mut socket).await;
        b.server.start(
            &Handle::current(),
            None,
            Some(b.port),
            b.heart.subscribe(),
            view(),
        );
        // Old connections are closed, so pages notice and reconnect.
        let closed = async { while let Some(Ok(_)) = socket.next().await {} };
        timeout(Duration::from_secs(10), closed).await.unwrap();
        let mut status = b.server.subscribe();
        let moved = status.wait_for(|s| s.port.is_some_and(|p| p != b.port));
        timeout(Duration::from_secs(10), moved)
            .await
            .unwrap()
            .unwrap();
    }
}
