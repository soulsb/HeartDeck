//! The heart rate for avatars in VRChat, sent the way VRChat accepts it: OSC messages to a port
//! on this computer. The names are those that avatars made for HRtoVRChat_OSC and similar
//! programs already use.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use tokio::sync::watch;

use crate::state::HrState;

const PORT: u16 = 9000;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Value {
    Int(i32),
    Float(f32),
    Bool(bool),
}

/// One OSC message: name, types and value, each padded with zeros to a multiple of four.
fn message(name: &str, value: Value) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut text = |text: &str| {
        bytes.extend(text.as_bytes());
        bytes.resize(bytes.len() / 4 * 4 + 4, 0);
    };
    text(&format!("/avatar/parameters/{name}"));
    match value {
        Value::Int(value) => {
            text(",i");
            bytes.extend(value.to_be_bytes());
        }
        Value::Float(value) => {
            text(",f");
            bytes.extend(value.to_be_bytes());
        }
        Value::Bool(value) => text(if value { ",T" } else { ",F" }),
    }
    bytes
}

fn parameters(state: &HrState) -> Vec<(&'static str, Value)> {
    let live = state.bpm.is_some();
    let bpm = i32::from(state.bpm.unwrap_or_default()).min(255);
    let share = f32::from(state.percent.unwrap_or_default().min(100)) / 100.0;
    vec![
        ("HR", Value::Int(bpm)),
        ("onesHR", Value::Int(bpm % 10)),
        ("tensHR", Value::Int(bpm / 10 % 10)),
        ("hundredsHR", Value::Int(bpm / 100)),
        ("HRPercent", Value::Float(share)),
        ("FullHRPercent", Value::Float(share * 2.0 - 1.0)),
        ("isHRConnected", Value::Bool(live)),
        ("isHRActive", Value::Bool(live)),
    ]
}

/// Sends every change until it is dropped. Whether VRChat runs does not matter.
pub async fn run(heart: watch::Receiver<HrState>) {
    send_to(SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)), heart).await;
}

async fn send_to(target: SocketAddr, mut heart: watch::Receiver<HrState>) {
    let socket = match UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)) {
        Ok(socket) => socket,
        Err(error) => return log::warn!("VRChat gets no heart rate: {error}"),
    };
    let mut beat = false;
    heart.mark_changed();
    while heart.changed().await.is_ok() {
        let mut values = parameters(&heart.borrow_and_update());
        // Avatars blink with it, once per packet of the sensor.
        beat = !beat;
        values.push((
            "isHRBeat",
            Value::Bool(beat && values[0].1 != Value::Int(0)),
        ));
        for (name, value) in values {
            // An error only says that nobody listens yet.
            let _ = socket.send_to(&message(name, value), target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_look_like_osc() {
        let bytes = message("HR", Value::Int(120));
        assert_eq!(bytes, *b"/avatar/parameters/HR\0\0\0,i\0\0\0\0\0\x78");
        assert_eq!(message("a", Value::Bool(true)).len() % 4, 0);
        // Exactly four times something still needs a zero at the end.
        assert_eq!(message("onesHR12345", Value::Bool(false)).len(), 32 + 4);
        assert!(message("x", Value::Float(1.0)).ends_with(&[0x3f, 0x80, 0, 0]));
    }

    #[tokio::test]
    async fn the_avatar_gets_the_heart_rate_and_its_loss() {
        let vrchat = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let heart = watch::Sender::new(HrState {
            bpm: Some(137),
            percent: Some(70),
            ..HrState::default()
        });
        let task = tokio::spawn(send_to(vrchat.local_addr().unwrap(), heart.subscribe()));
        let receive = || async {
            let mut packets = Vec::new();
            for _ in 0..9 {
                let mut buffer = [0; 128];
                let wait = std::time::Duration::from_secs(5);
                let size = tokio::time::timeout(wait, vrchat.recv(&mut buffer)).await;
                packets.push(buffer[..size.unwrap().unwrap()].to_vec());
            }
            packets
        };
        let live = receive().await;
        for (name, value) in [
            ("HR", Value::Int(137)),
            ("hundredsHR", Value::Int(1)),
            ("tensHR", Value::Int(3)),
            ("onesHR", Value::Int(7)),
            ("HRPercent", Value::Float(0.7)),
            ("isHRConnected", Value::Bool(true)),
        ] {
            assert!(live.contains(&message(name, value)), "{name}");
        }
        heart.send_replace(HrState::default());
        let lost = receive().await;
        assert!(lost.contains(&message("HR", Value::Int(0))));
        assert!(lost.contains(&message("isHRConnected", Value::Bool(false))));
        task.abort();
    }
}
