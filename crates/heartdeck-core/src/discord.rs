//! The heart rate in the Discord status, through the Discord program running on this computer.
//! Discord then shows it to other people, so this is off until the user switches it on.

use std::{io, time::Duration};

use serde_json::{json, Value};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::watch,
    time::{sleep, timeout, Instant},
};

use crate::state::HrState;

/// Number of the application registered with Discord. Without one there is no such feature.
const APPLICATION: &str = "";
/// Discord drops changes that come more often.
const EVERY: Duration = Duration::from_secs(15);
const RETRY: Duration = Duration::from_secs(20);
const LARGEST: u32 = 64 * 1024;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

/// The variable lets developers try their own application.
pub fn application() -> Option<String> {
    let id = std::env::var("HEARTDECK_DISCORD_ID").unwrap_or(APPLICATION.into());
    (!id.is_empty()).then_some(id)
}

#[cfg(windows)]
type Pipe = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(unix)]
type Pipe = tokio::net::UnixStream;

#[cfg(windows)]
async fn open() -> Option<Pipe> {
    let options = tokio::net::windows::named_pipe::ClientOptions::new();
    (0..10).find_map(|n| options.open(format!(r"\\.\pipe\discord-ipc-{n}")).ok())
}

#[cfg(unix)]
async fn open() -> Option<Pipe> {
    let folders = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];
    let folder = folders.iter().find_map(std::env::var_os);
    let folder = std::path::PathBuf::from(folder.unwrap_or("/tmp".into()));
    for n in 0..10 {
        if let Ok(pipe) = Pipe::connect(folder.join(format!("discord-ipc-{n}"))).await {
            return Some(pipe);
        }
    }
    None
}

/// Shows the heart rate until it is dropped. Discord clears the status when the pipe closes.
pub async fn run(application: String, unit: &'static str, heart: watch::Receiver<HrState>) {
    loop {
        if let Some(pipe) = open().await {
            if let Err(error) = talk(pipe, &application, unit, heart.clone()).await {
                log::info!("Discord: {error}");
            }
        }
        sleep(RETRY).await;
    }
}

async fn send(pipe: &mut (impl AsyncWrite + Unpin), kind: u32, body: &Value) -> io::Result<()> {
    let body = body.to_string();
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend(kind.to_le_bytes());
    frame.extend((body.len() as u32).to_le_bytes());
    frame.extend(body.as_bytes());
    pipe.write_all(&frame).await
}

async fn receive(pipe: &mut (impl AsyncRead + Unpin)) -> io::Result<(u32, Value)> {
    let kind = pipe.read_u32_le().await?;
    let size = pipe.read_u32_le().await?;
    if size > LARGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; size as usize];
    pipe.read_exact(&mut body).await?;
    Ok((kind, serde_json::from_slice(&body).unwrap_or_default()))
}

fn activity(state: &HrState, unit: &str, nonce: u32) -> Value {
    let activity = state
        .bpm
        .map(|bpm| json!({ "type": 0, "details": format!("❤ {bpm} {unit}") }));
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce.to_string()
    })
}

async fn talk(
    pipe: impl AsyncRead + AsyncWrite,
    application: &str,
    unit: &str,
    mut heart: watch::Receiver<HrState>,
) -> io::Result<()> {
    let (mut input, mut output) = tokio::io::split(pipe);
    let hello = json!({ "v": 1, "client_id": application });
    send(&mut output, HANDSHAKE, &hello).await?;
    let (kind, answer) = timeout(Duration::from_secs(10), receive(&mut input)).await??;
    if kind != FRAME || answer["evt"] != "READY" {
        return Err(io::Error::other(format!("refused: {}", answer["message"])));
    }
    // Reading may not be stopped half way, so it has a task of its own.
    let (answers, mut incoming) = tokio::sync::mpsc::channel(8);
    let reader = async move {
        loop {
            let answer = receive(&mut input).await;
            let end = answer.is_err();
            if answers.send(answer).await.is_err() || end {
                return std::future::pending::<()>().await;
            }
        }
    };
    let writer = async {
        let mut shown = None;
        let mut nonce = 0;
        let mut next = Instant::now();
        loop {
            let bpm = heart.borrow_and_update().bpm;
            if shown != Some(bpm) && Instant::now() >= next {
                nonce += 1;
                let state = heart.borrow().clone();
                send(&mut output, FRAME, &activity(&state, unit, nonce)).await?;
                shown = Some(state.bpm);
                next = Instant::now() + EVERY;
            }
            tokio::select! {
                changed = heart.changed() => if changed.is_err() { return Ok(()) },
                _ = tokio::time::sleep_until(next), if shown != Some(bpm) => {}
                answer = incoming.recv() => match answer {
                    Some(Ok((PING, body))) => send(&mut output, PONG, &body).await?,
                    Some(Ok((CLOSE, _))) | None => return Ok(()),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(error),
                },
            }
        }
    };
    tokio::select! {
        _ = reader => Ok(()),
        result = writer => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(bpm: impl Into<Option<u16>>) -> HrState {
        HrState {
            bpm: bpm.into(),
            ..HrState::default()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_status_follows_the_heart_but_not_too_often() {
        let (ours, mut discord) = tokio::io::duplex(4096);
        let heart = watch::Sender::new(state(120));
        let receiver = heart.subscribe();
        let task = tokio::spawn(async move { talk(ours, "42", "bpm", receiver).await });

        let (kind, hello) = receive(&mut discord).await.unwrap();
        assert_eq!((kind, &hello["client_id"]), (HANDSHAKE, &"42".into()));
        let ready = json!({ "cmd": "DISPATCH", "evt": "READY" });
        send(&mut discord, FRAME, &ready).await.unwrap();
        let details = |message: &Value| message["args"]["activity"]["details"].clone();
        let (_, first) = receive(&mut discord).await.unwrap();
        assert_eq!(details(&first), "❤ 120 bpm");

        let start = Instant::now();
        for bpm in 121..130 {
            heart.send_replace(state(bpm));
            sleep(Duration::from_secs(1)).await;
        }
        let (_, second) = receive(&mut discord).await.unwrap();
        assert_eq!(details(&second), "❤ 129 bpm");
        assert!(start.elapsed() >= Duration::from_secs(14));

        send(&mut discord, PING, &json!({ "a": 1 })).await.unwrap();
        assert_eq!(
            receive(&mut discord).await.unwrap(),
            (PONG, json!({ "a": 1 }))
        );

        // Without a sensor nothing is shown instead of an old number.
        heart.send_replace(state(None));
        let (_, third) = receive(&mut discord).await.unwrap();
        assert!(third["args"]["activity"].is_null());
        drop(discord);
        assert!(task.await.unwrap().is_err());
    }

    #[tokio::test]
    async fn a_refusal_is_an_error() {
        let (ours, mut discord) = tokio::io::duplex(4096);
        let heart = watch::Sender::new(state(120)).subscribe();
        let task = tokio::spawn(talk(ours, "42", "bpm", heart));
        receive(&mut discord).await.unwrap();
        let refusal = json!({ "code": 4000, "message": "Invalid Client ID" });
        send(&mut discord, CLOSE, &refusal).await.unwrap();
        let error = task.await.unwrap().unwrap_err().to_string();
        assert!(error.contains("Invalid Client ID"), "{error}");
    }
}
