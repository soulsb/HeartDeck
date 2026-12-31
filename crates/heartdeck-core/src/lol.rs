//! Events of League of Legends from the Live Client Data API: a page the game itself opens on
//! this computer during a match. <https://developer.riotgames.com/docs/lol>

use std::time::Duration;

use serde_json::Value;

use crate::session::Mark;

const ADDRESS: &str = "https://127.0.0.1:2999";

pub struct Events {
    client: Option<reqwest::Client>,
    address: String,
    seen: Seen,
}

#[derive(Default)]
struct Seen {
    /// Own name, asked for once per match.
    me: Option<String>,
    /// Number of the last known event. `None` until the match has been seen for the first time.
    last: Option<i64>,
}

impl Default for Events {
    fn default() -> Self {
        Self::at(ADDRESS.into())
    }
}

impl Events {
    fn at(address: String) -> Self {
        // The game signs its page itself. The address never leaves this computer, so there is
        // nobody in between to be afraid of.
        let client = reqwest::Client::builder()
            .no_proxy()
            .danger_accept_invalid_certs(true)
            .danger_accept_invalid_hostnames(true)
            .timeout(Duration::from_secs(2))
            .build();
        Self {
            client: client.ok(),
            address,
            seen: Seen::default(),
        }
    }

    async fn get(&self, page: &str) -> Option<Value> {
        let url = format!("{}/liveclientdata/{page}", self.address);
        let answer = self.client.as_ref()?.get(url).send().await.ok()?;
        answer.error_for_status().ok()?.json().await.ok()
    }

    /// What has happened since the last call. Empty when there is no match.
    pub async fn poll(&mut self) -> Vec<Mark> {
        let Some(events) = self.get("eventdata").await else {
            // The next match counts its events from zero.
            self.seen = Seen::default();
            return Vec::new();
        };
        if self.seen.me.is_none() {
            let name = self.get("activeplayername").await;
            self.seen.me = name.as_ref().and_then(Value::as_str).map(without_tag);
        }
        self.seen.news(&events)
    }
}

/// `Name#TAG` → `Name`: events have no tag.
fn without_tag(name: &str) -> String {
    name.split('#').next().unwrap_or(name).to_string()
}

impl Seen {
    fn news(&mut self, events: &Value) -> Vec<Mark> {
        let events = events["Events"].as_array().map_or(&[][..], Vec::as_slice);
        let id = |event: &Value| event["EventID"].as_i64().unwrap_or(-1);
        let newest = events.iter().map(id).max().unwrap_or(-1);
        // Joined in the middle of a match: what was before is not news.
        let last = self.last.replace(newest).unwrap_or(newest);
        let Some(me) = &self.me else {
            return Vec::new();
        };
        let mine = |name: &Value| name.as_str().is_some_and(|n| without_tag(n) == *me);
        let events = events.iter().filter(|event| id(event) > last);
        events
            .filter_map(|event| match event["EventName"].as_str()? {
                "ChampionKill" if mine(&event["KillerName"]) => Some(Mark::Kill),
                "ChampionKill" if mine(&event["VictimName"]) => Some(Mark::Death),
                "GameEnd" => Some(Mark::Round),
                _ => None,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::{extract::State, routing::get, Json, Router};
    use serde_json::json;

    use super::*;

    fn kill(id: i64, killer: &str, victim: &str) -> Value {
        json!({ "EventID": id, "EventName": "ChampionKill", "EventTime": 100.5,
                "KillerName": killer, "VictimName": victim, "Assisters": ["Me"] })
    }

    #[tokio::test]
    async fn a_match_from_beginning_to_end() {
        type Match = Arc<Mutex<Vec<Value>>>;
        let events: Match = Arc::default();
        let page = |State(events): State<Match>| async move {
            Json(json!({ "Events": *events.lock().unwrap() }))
        };
        let router = Router::new()
            .route("/liveclientdata/eventdata", get(page))
            .route(
                "/liveclientdata/activeplayername",
                get(|| async { Json("Me#EUW") }),
            )
            .with_state(events.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await });
        let happens = |event| events.lock().unwrap().push(event);

        let mut game = Events::at(address);
        happens(json!({ "EventID": 0, "EventName": "GameStart", "EventTime": 0.03 }));
        happens(kill(1, "Me", "Enemy"));
        assert_eq!(game.poll().await, [], "it was before HeartDeck");
        happens(kill(2, "Me", "Enemy"));
        happens(kill(3, "Friend", "Enemy"));
        happens(kill(4, "Turret_T2_C_05_A", "Me"));
        assert_eq!(game.poll().await, [Mark::Kill, Mark::Death]);
        assert_eq!(game.poll().await, []);
        happens(json!({ "EventID": 5, "EventName": "GameEnd", "Result": "Win" }));
        assert_eq!(game.poll().await, [Mark::Round]);
        server.abort();
    }

    #[tokio::test]
    async fn no_match_is_not_an_error() {
        assert_eq!(Events::at("http://127.0.0.1:1".into()).poll().await, []);
    }
}
