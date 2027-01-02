//! Only the part of HeartDeck that phones talk to, for the automatic tests of the phone apps:
//! takes the first phone that asks and prints what it says.
//!
//! `cargo run -p heartdeck-core --example computer -- 47820 abcdefghjkmn`

use std::sync::Arc;

use heartdeck_core::{
    bridge::Hub,
    engine::Engine,
    phone::{Outputs, Phone},
    settings::{Language, Source},
};
use tokio::{runtime::Handle, sync::watch};

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let port = args.next().and_then(|port| port.parse().ok());
    let key = args.next().expect("a port and a key");
    let hub = Arc::new(Hub::default());
    let mut engine = Engine::new(Handle::current(), hub.clone());
    let mut heart = engine.subscribe();
    let outputs = Outputs {
        heart: engine.subscribe(),
        language: watch::Sender::new(Language::En).subscribe(),
        workout: watch::Sender::default().subscribe(),
        run: watch::Sender::default().subscribe(),
        people: watch::Sender::default().subscribe(),
        hub: hub.clone(),
    };
    let mut phone = Phone::default();
    phone.start(&Handle::current(), port, &key, outputs);
    let mut wishes = hub.wishes();
    loop {
        tokio::select! {
            Ok(device) = wishes.recv() => {
                let name = device.name.unwrap_or_default();
                println!("phone {name}");
                hub.set_used(vec![device.id.clone()]);
                engine.set_source(Some(Source::Bluetooth { id: device.id, name }));
            }
            Ok(()) = heart.changed() => {
                let now = heart.borrow_and_update().clone();
                println!("{:?} bpm={:?} battery={:?}", now.status, now.bpm, now.battery);
            }
        }
    }
}
