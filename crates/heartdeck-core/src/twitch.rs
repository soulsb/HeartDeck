//! Twitch: viewers ask for the heart rate in the chat, and moments of a high heart rate get a
//! marker in the recording of the stream. Nothing is sent before the user signs in.
//!
//! Sign-in is the device code flow: the user confirms a short code on the site of Twitch, so
//! HeartDeck never sees a password and has no secret of its own.

use std::{fs, path::PathBuf, time::Duration};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::{
    sync::{mpsc, watch},
    time::{sleep, timeout, Instant},
};

use crate::{settings::Language, state::HrState};

/// Number of the application registered with Twitch. Without one there is no such feature.
const APPLICATION: &str = "";
const SCOPES: &str = "user:read:chat user:write:chat channel:manage:broadcast";
const COMMANDS: [(&str, Language); 5] = [
    ("!пульс", Language::Ru),
    ("!hr", Language::En),
    ("!bpm", Language::En),
    ("!pulse", Language::En),
    ("!heart", Language::En),
];
/// The chat gets at most one answer in this time, however many people ask.
const ANSWER_EVERY: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(15);

/// The variable lets developers try their own application.
pub fn application() -> Option<String> {
    let id = std::env::var("HEARTDECK_TWITCH_ID").unwrap_or(APPLICATION.into());
    (!id.is_empty()).then_some(id)
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TwitchStatus {
    #[default]
    Off,
    Connecting,
    /// Waits until the user confirms the code on the page.
    Code {
        code: String,
        page: String,
    },
    Connected {
        login: String,
    },
    /// The user has to sign in again.
    Refused,
}

#[derive(Serialize, Deserialize, Clone)]
struct Tokens {
    access_token: String,
    refresh_token: String,
}

enum Trouble {
    /// Twitch does not know the user any more.
    SignedOut,
    Other(String),
}

impl From<reqwest::Error> for Trouble {
    fn from(error: reqwest::Error) -> Self {
        // The address may hold secrets.
        Self::Other(error.without_url().to_string())
    }
}

#[derive(Clone)]
struct Addresses {
    id: String,
    api: String,
    events: String,
}

impl Default for Addresses {
    fn default() -> Self {
        Self {
            id: "https://id.twitch.tv/oauth2".into(),
            api: "https://api.twitch.tv/helix".into(),
            events: "wss://eventsub.wss.twitch.tv/ws".into(),
        }
    }
}

pub struct Twitch {
    application: String,
    /// Where the sign-in is kept. Apart from the settings, which people show to each other.
    file: PathBuf,
    addresses: Addresses,
    http: reqwest::Client,
    status: watch::Sender<TwitchStatus>,
    tokens: Option<Tokens>,
}

/// Forgets the sign-in on this computer.
pub fn sign_out(file: &std::path::Path) {
    let _ = fs::remove_file(file);
}

impl Twitch {
    pub fn new(application: String, file: PathBuf, status: watch::Sender<TwitchStatus>) -> Self {
        let tokens = fs::read(&file).ok();
        Self {
            application,
            tokens: tokens.and_then(|text| serde_json::from_slice(&text).ok()),
            file,
            addresses: Addresses::default(),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .build()
                .unwrap_or_default(),
            status,
        }
    }

    /// Works until it is dropped. `marks` brings heart rates worth a marker.
    pub async fn run(
        mut self,
        heart: watch::Receiver<HrState>,
        mut marks: mpsc::Receiver<u16>,
        language: Language,
    ) {
        loop {
            self.status.send_replace(TwitchStatus::Connecting);
            let result = match self.tokens {
                None => self.sign_in().await,
                Some(_) => self.serve(&heart, &mut marks, language).await,
            };
            match result {
                Ok(()) => continue,
                Err(Trouble::SignedOut) => {
                    self.tokens = None;
                    sign_out(&self.file);
                    self.status.send_replace(TwitchStatus::Refused);
                    return;
                }
                Err(Trouble::Other(error)) => log::info!("Twitch: {error}"),
            }
            sleep(RETRY).await;
        }
    }

    async fn sign_in(&mut self) -> Result<(), Trouble> {
        let form = [("client_id", self.application.as_str()), ("scopes", SCOPES)];
        let device = format!("{}/device", self.addresses.id);
        let answer = self.http.post(device).form(&form).send().await?;
        let answer: Value = answer.error_for_status()?.json().await?;
        let text = |name: &str| answer[name].as_str().unwrap_or_default().to_string();
        let device_code = text("device_code");
        self.status.send_replace(TwitchStatus::Code {
            code: text("user_code"),
            page: text("verification_uri"),
        });
        let interval = Duration::from_secs(answer["interval"].as_u64().unwrap_or(5).max(1));
        let end =
            Instant::now() + Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(1800));
        while Instant::now() < end {
            sleep(interval).await;
            let form = [
                ("client_id", self.application.as_str()),
                ("scopes", SCOPES),
                ("device_code", &device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ];
            // The internet may be gone for a moment while the user types the code.
            let Ok(answer) = self.token(&form).await else {
                continue;
            };
            match answer {
                Ok(tokens) => {
                    self.keep(tokens);
                    return Ok(());
                }
                Err(message) if message == "authorization_pending" => {}
                Err(_) => return Err(Trouble::SignedOut),
            }
        }
        Err(Trouble::SignedOut)
    }

    /// The inner error is the answer of Twitch.
    async fn token(&self, form: &[(&str, &str)]) -> Result<Result<Tokens, String>, Trouble> {
        let url = format!("{}/token", self.addresses.id);
        let answer = self.http.post(url).form(form).send().await?;
        if answer.status().is_server_error() {
            return Err(Trouble::Other(answer.status().to_string()));
        }
        let answer: Value = answer.json().await?;
        Ok(serde_json::from_value(answer.clone())
            .map_err(|_| answer["message"].as_str().unwrap_or_default().to_string()))
    }

    fn keep(&mut self, tokens: Tokens) {
        if let Err(error) = write_private(&self.file, &tokens) {
            log::warn!("the Twitch sign-in is not saved: {error}");
        }
        self.tokens = Some(tokens);
    }

    async fn refresh(&mut self) -> Result<(), Trouble> {
        let old = self.tokens.clone().ok_or(Trouble::SignedOut)?;
        let form = [
            ("client_id", self.application.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", &old.refresh_token),
        ];
        match self.token(&form).await? {
            Ok(tokens) => {
                self.keep(tokens);
                Ok(())
            }
            Err(_) => Err(Trouble::SignedOut),
        }
    }

    /// Sends a request and signs in again behind the scenes if the four hours are over.
    async fn call(&mut self, path: &str, body: Option<&Value>) -> Result<Value, Trouble> {
        for attempt in 0..2 {
            let token = self.tokens.as_ref().map_or("", |t| &t.access_token);
            let request = match body {
                Some(body) => self
                    .http
                    .post(format!("{}/{path}", self.addresses.api))
                    .json(body),
                None => self.http.get(format!("{}/{path}", self.addresses.api)),
            };
            let answer = request
                .bearer_auth(token)
                .header("Client-Id", &self.application)
                .send()
                .await?;
            let status = answer.status();
            if status.as_u16() == 401 && attempt == 0 {
                self.refresh().await?;
                continue;
            }
            let answer: Value = answer.json().await.unwrap_or_default();
            if status.is_success() {
                return Ok(answer);
            }
            let path = path.split('?').next().unwrap_or(path);
            let reason = answer["message"].as_str().unwrap_or_default();
            return Err(Trouble::Other(format!("{path}: {status} {reason}")));
        }
        Err(Trouble::SignedOut)
    }

    async fn serve(
        &mut self,
        heart: &watch::Receiver<HrState>,
        marks: &mut mpsc::Receiver<u16>,
        language: Language,
    ) -> Result<(), Trouble> {
        let me = self.call("users", None).await?["data"][0].clone();
        let text = |name: &str| me[name].as_str().unwrap_or_default().to_string();
        let (id, login) = (text("id"), text("login"));
        if id.is_empty() {
            return Err(Trouble::SignedOut);
        }
        let mut address = self.addresses.events.clone();
        let mut subscribed = false;
        let mut answered: Option<Instant> = None;
        // Moments from before the connection are no news.
        while marks.try_recv().is_ok() {}
        'connection: loop {
            let connect = tokio_tungstenite::connect_async(&address);
            let socket = timeout(Duration::from_secs(15), connect).await;
            let (mut socket, _) = socket
                .map_err(|_| Trouble::Other("no answer".into()))?
                .map_err(|e| Trouble::Other(e.to_string()))?;
            // Twitch says how long it may be silent. A little more is given for the way.
            let mut silence = Duration::from_secs(20);
            loop {
                let message = tokio::select! {
                    message = timeout(silence, socket.next()) => message,
                    Some(bpm) = marks.recv() => {
                        let description = match language {
                            Language::Ru => format!("Пульс {bpm}"),
                            Language::En => format!("Heart rate {bpm}"),
                        };
                        let body = json!({ "user_id": id, "description": description });
                        // There is nothing to mark when no stream is running.
                        if let Err(Trouble::Other(e)) = self.call("streams/markers", Some(&body)).await {
                            log::info!("Twitch: no marker: {e}");
                        }
                        continue;
                    }
                };
                let message = match message {
                    Ok(Some(Ok(message))) => message,
                    _ => return Err(Trouble::Other("the connection is lost".into())),
                };
                let Ok(text) = message.to_text() else {
                    continue;
                };
                let Ok(message) = serde_json::from_str::<Value>(text) else {
                    continue;
                };
                let session = &message["payload"]["session"];
                match message["metadata"]["message_type"]
                    .as_str()
                    .unwrap_or_default()
                {
                    "session_welcome" => {
                        let seconds = session["keepalive_timeout_seconds"].as_u64();
                        silence = Duration::from_secs(seconds.unwrap_or(10) + 10);
                        if !subscribed {
                            let body = json!({
                                "type": "channel.chat.message",
                                "version": "1",
                                "condition": { "broadcaster_user_id": id, "user_id": id },
                                "transport": { "method": "websocket", "session_id": session["id"] }
                            });
                            self.call("eventsub/subscriptions", Some(&body)).await?;
                            subscribed = true;
                        }
                        self.status.send_replace(TwitchStatus::Connected {
                            login: login.clone(),
                        });
                    }
                    // Twitch moves connections between its computers and keeps the subscription.
                    "session_reconnect" => {
                        if let Some(url) = session["reconnect_url"].as_str() {
                            address = url.into();
                            continue 'connection;
                        }
                    }
                    "revocation" => return Err(Trouble::SignedOut),
                    "notification" => {
                        let event = &message["payload"]["event"];
                        let text = event["message"]["text"].as_str().unwrap_or_default();
                        let recently = answered.is_some_and(|at| at.elapsed() < ANSWER_EVERY);
                        let Some(answer) = answer(text, heart.borrow().bpm) else {
                            continue;
                        };
                        if recently {
                            continue;
                        }
                        answered = Some(Instant::now());
                        let body = json!({
                            "broadcaster_id": id,
                            "sender_id": id,
                            "message": answer,
                            "reply_parent_message_id": event["message_id"]
                        });
                        if let Err(Trouble::Other(e)) =
                            self.call("chat/messages", Some(&body)).await
                        {
                            log::info!("Twitch: no answer in the chat: {e}");
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn answer(message: &str, bpm: Option<u16>) -> Option<String> {
    let first = message.split_whitespace().next()?.to_lowercase();
    let (_, language) = COMMANDS.iter().find(|(command, _)| *command == first)?;
    Some(match (language, bpm) {
        (Language::Ru, Some(bpm)) => format!("❤ {bpm} уд/мин"),
        (Language::Ru, None) => "Сейчас пульса нет: датчик не подключён".into(),
        (Language::En, Some(bpm)) => format!("❤ {bpm} bpm"),
        (Language::En, None) => "No heart rate right now: the sensor is not connected".into(),
    })
}

fn write_private(file: &std::path::Path, tokens: &Tokens) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    serde_json::to_writer(options.open(file)?, tokens).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{
        extract::{
            ws::{Message, WebSocketUpgrade},
            Form, State,
        },
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
        routing::{get, post},
        Json, Router,
    };

    use super::*;

    /// Stands in for Twitch: remembers the requests and lets the test write to the chat.
    #[derive(Clone)]
    struct Fake {
        requests: Arc<Mutex<Vec<(String, Value)>>>,
        chat: tokio::sync::broadcast::Sender<Value>,
        polls: Arc<Mutex<u32>>,
    }

    type Fields = Form<std::collections::HashMap<String, String>>;

    async fn token(State(fake): State<Fake>, Form(form): Fields) -> Response {
        let tokens = |access: &str| {
            Json(json!({ "access_token": access, "refresh_token": "next", "expires_in": 14400 }))
        };
        if form["grant_type"] == "refresh_token" {
            return if form["refresh_token"] == "next" {
                tokens("fresh").into_response()
            } else {
                let error = Json(json!({ "status": 400, "message": "Invalid refresh token" }));
                (StatusCode::BAD_REQUEST, error).into_response()
            };
        }
        let mut polls = fake.polls.lock().unwrap();
        *polls += 1;
        if *polls < 2 {
            let wait = Json(json!({ "status": 400, "message": "authorization_pending" }));
            return (StatusCode::BAD_REQUEST, wait).into_response();
        }
        // This one is already too old, so the first call has to refresh it.
        tokens("old").into_response()
    }

    fn known(headers: &HeaderMap) -> bool {
        headers["authorization"] == "Bearer fresh" && headers["client-id"] == "app"
    }

    async fn users(headers: HeaderMap) -> Response {
        if !known(&headers) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        Json(json!({ "data": [{ "id": "7", "login": "sultan" }] })).into_response()
    }

    async fn events(State(fake): State<Fake>, upgrade: WebSocketUpgrade) -> Response {
        upgrade.on_upgrade(move |mut socket| async move {
            let mut chat = fake.chat.subscribe();
            let welcome = json!({
                "metadata": { "message_type": "session_welcome" },
                "payload": { "session": { "id": "s1", "keepalive_timeout_seconds": 10 } }
            });
            let _ = socket.send(Message::Text(welcome.to_string().into())).await;
            while let Ok(message) = chat.recv().await {
                let sent = socket.send(Message::Text(message.to_string().into())).await;
                if sent.is_err() {
                    return;
                }
            }
        })
    }

    async fn fake() -> (Fake, Addresses) {
        let fake = Fake {
            requests: Arc::default(),
            chat: tokio::sync::broadcast::Sender::new(16),
            polls: Arc::default(),
        };
        let remember = |name: &'static str| {
            post(
                move |State(fake): State<Fake>, headers: HeaderMap, Json(body): Json<Value>| async move {
                    assert!(known(&headers));
                    fake.requests.lock().unwrap().push((name.into(), body));
                    Json(json!({}))
                },
            )
        };
        let device = || async {
            Json(json!({
                "device_code": "d", "user_code": "ABCD-EFGH", "interval": 1, "expires_in": 60,
                "verification_uri": "https://www.twitch.tv/activate?device-code=ABCD-EFGH"
            }))
        };
        let router = Router::new()
            .route("/device", post(device))
            .route("/token", post(token))
            .route("/users", get(users))
            .route("/ws", get(events))
            .route("/eventsub/subscriptions", remember("subscribe"))
            .route("/chat/messages", remember("chat"))
            .route("/streams/markers", remember("marker"))
            .with_state(fake.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let http = format!("http://{address}");
        let addresses = Addresses {
            id: http.clone(),
            api: http,
            events: format!("ws://{address}/ws"),
        };
        (fake, addresses)
    }

    impl Fake {
        fn says(&self, text: &str) {
            let message = json!({
                "metadata": { "message_type": "notification" },
                "payload": { "event": { "message_id": "m1", "message": { "text": text } } }
            });
            self.chat.send(message).unwrap();
        }

        async fn request(&self, name: &str) -> Value {
            for _ in 0..100 {
                let found = {
                    let mut requests = self.requests.lock().unwrap();
                    let place = requests.iter().position(|(n, _)| n == name);
                    place.map(|i| requests.remove(i).1)
                };
                if let Some(body) = found {
                    return body;
                }
                sleep(Duration::from_millis(50)).await;
            }
            panic!("no {name}");
        }
    }

    fn twitch(file: PathBuf, addresses: Addresses) -> (Twitch, watch::Receiver<TwitchStatus>) {
        let status = watch::Sender::new(TwitchStatus::Off);
        let seen = status.subscribe();
        let mut twitch = Twitch::new("app".into(), file, status);
        twitch.addresses = addresses;
        twitch.http = reqwest::Client::builder().no_proxy().build().unwrap();
        (twitch, seen)
    }

    #[tokio::test]
    async fn from_the_sign_in_to_the_chat_and_the_marker() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("twitch.json");
        let (fake, addresses) = fake().await;
        let (twitch, mut status) = twitch(file.clone(), addresses);
        let heart = watch::Sender::new(HrState {
            bpm: Some(137),
            ..HrState::default()
        });
        let (mark, marks) = mpsc::channel(4);
        let task = tokio::spawn(twitch.run(heart.subscribe(), marks, Language::Ru));

        let code = status.wait_for(|s| matches!(s, TwitchStatus::Code { .. }));
        let TwitchStatus::Code { code, .. } = code.await.unwrap().clone() else {
            unreachable!()
        };
        assert_eq!(code, "ABCD-EFGH");
        let connected = status.wait_for(|s| matches!(s, TwitchStatus::Connected { .. }));
        timeout(Duration::from_secs(10), connected)
            .await
            .unwrap()
            .unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("fresh"));
        let subscription = fake.request("subscribe").await;
        assert_eq!(subscription["transport"]["session_id"], "s1");

        fake.says("hello !пульс");
        fake.says("!Пульс пожалуйста");
        fake.says("!hr");
        let answer = fake.request("chat").await;
        assert_eq!(answer["message"], "❤ 137 уд/мин");
        assert_eq!(answer["reply_parent_message_id"], "m1");
        mark.send(150).await.unwrap();
        assert_eq!(fake.request("marker").await["description"], "Пульс 150");
        // Two of the three messages got no answer: no command, and too soon.
        assert!(fake.requests.lock().unwrap().is_empty());
        task.abort();
    }

    #[tokio::test]
    async fn an_old_sign_in_has_to_be_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("twitch.json");
        fs::write(&file, r#"{"access_token":"old","refresh_token":"used"}"#).unwrap();
        let (_fake, addresses) = fake().await;
        let (twitch, status) = twitch(file.clone(), addresses);
        let heart = watch::Sender::new(HrState::default());
        let run = twitch.run(heart.subscribe(), mpsc::channel(1).1, Language::En);
        timeout(Duration::from_secs(10), run).await.unwrap();
        assert_eq!(*status.borrow(), TwitchStatus::Refused);
        assert!(!file.exists());
    }

    #[test]
    fn answers() {
        assert_eq!(answer("!HR", Some(90)).as_deref(), Some("❤ 90 bpm"));
        assert!(answer("!пульс", None).unwrap().contains("датчик"));
        assert_eq!(answer("!hrm", Some(90)), None);
        assert_eq!(answer("", Some(90)), None);
    }
}
