//! Runs exactly one heart rate source at a time and publishes its state.

use std::sync::Arc;

use tokio::{runtime::Handle, sync::watch, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::{
    ble::{self, Radio, Search},
    settings::Source,
    sim,
    state::{HrState, Publisher, SourceKind, Status},
};

pub struct Engine {
    runtime: Handle,
    radio: Arc<dyn Radio>,
    publisher: Publisher,
    search: watch::Sender<Search>,
    searching: Option<JoinHandle<()>>,
    running: Option<(CancellationToken, JoinHandle<()>)>,
}

impl Engine {
    pub fn new(runtime: Handle, radio: Arc<dyn Radio>) -> Self {
        Self {
            runtime,
            radio,
            publisher: Publisher::new(watch::Sender::new(HrState::default())),
            search: watch::Sender::new(Search::default()),
            searching: None,
            running: None,
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<HrState> {
        self.publisher.subscribe()
    }

    pub fn set_max_hr(&self, bpm: u16) {
        self.publisher.set_max_hr(bpm);
    }

    pub fn subscribe_search(&self) -> watch::Receiver<Search> {
        self.search.subscribe()
    }

    /// Looks for sensors for a while. Does not disturb the current source.
    pub fn set_searching(&mut self, on: bool) {
        let previous = self.searching.take();
        if let Some(task) = &previous {
            task.abort();
        }
        let (radio, out) = (self.radio.clone(), self.search.clone());
        self.searching = Some(self.runtime.spawn(async move {
            if let Some(task) = previous {
                let _ = task.await;
            }
            if on {
                ble::search(&*radio, &out).await;
            } else {
                out.send_modify(|s| s.active = false);
            }
        }));
    }

    /// Replaces the current source. The old one is fully stopped before the new one starts,
    /// so its late packets cannot leak into the new state.
    pub fn set_source(&mut self, source: Option<Source>) {
        let previous = self.running.take();
        if let Some((cancel, _)) = &previous {
            cancel.cancel();
        }
        let publisher = self.publisher.clone();
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        let radio = self.radio.clone();
        let task = self.runtime.spawn(async move {
            if let Some((_, task)) = previous {
                let _ = task.await;
            }
            if token.is_cancelled() {
                return;
            }
            match source {
                None => publisher.reset(None, None, Status::Idle),
                Some(Source::Simulator { scenario }) => {
                    publisher.reset(Some(SourceKind::Simulator), None, Status::Connecting);
                    sim::run(scenario, publisher, token).await;
                }
                Some(Source::Bluetooth { id, name }) => {
                    publisher.reset(Some(SourceKind::Bluetooth), Some(name), Status::Searching);
                    ble::run(&*radio, &id, publisher, token).await;
                }
            }
        });
        self.running = Some((cancel, task));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{ble::radio::SystemRadio, sim::Scenario};

    #[tokio::test(start_paused = true)]
    async fn switching_sources_and_turning_off() {
        let mut engine = Engine::new(Handle::current(), Arc::new(SystemRadio::default()));
        let mut rx = engine.subscribe();
        assert_eq!(rx.borrow().status, Status::Idle);

        let simulator = |scenario| Some(Source::Simulator { scenario });
        engine.set_source(simulator(Scenario::Rest));
        let s = rx.wait_for(|s| s.bpm.is_some()).await.unwrap().clone();
        assert_eq!(s.source, Some(SourceKind::Simulator));
        assert_eq!(s.battery, Some(87));

        engine.set_source(simulator(Scenario::Load));
        rx.wait_for(|s| s.bpm > Some(150)).await.unwrap();

        engine.set_source(None);
        rx.wait_for(|s| s.status == Status::Idle).await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(rx.borrow().bpm, None);
    }

    #[tokio::test(start_paused = true)]
    async fn dropout_is_visible_and_recovers() {
        let mut engine = Engine::new(Handle::current(), Arc::new(SystemRadio::default()));
        let mut rx = engine.subscribe();
        engine.set_source(Some(Source::Simulator {
            scenario: Scenario::Dropout,
        }));
        rx.wait_for(|s| s.status == Status::Connected)
            .await
            .unwrap();
        rx.wait_for(|s| s.status == Status::NoContact)
            .await
            .unwrap();
        let s = rx
            .wait_for(|s| s.status == Status::Reconnecting)
            .await
            .unwrap()
            .clone();
        assert_eq!(s.bpm, None);
        rx.wait_for(|s| s.status == Status::Connected)
            .await
            .unwrap();
    }
}
