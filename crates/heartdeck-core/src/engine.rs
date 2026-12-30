//! Runs exactly one heart rate source at a time and publishes its state.

use tokio::{runtime::Handle, sync::watch, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::{
    settings::Source,
    sim,
    state::{HrState, Publisher, SourceKind, Status},
};

pub struct Engine {
    runtime: Handle,
    state: watch::Sender<HrState>,
    running: Option<(CancellationToken, JoinHandle<()>)>,
}

impl Engine {
    pub fn new(runtime: Handle) -> Self {
        Self {
            runtime,
            state: watch::Sender::new(HrState::default()),
            running: None,
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<HrState> {
        self.state.subscribe()
    }

    /// Replaces the current source. The old one is fully stopped before the new one starts,
    /// so its late packets cannot leak into the new state.
    pub fn set_source(&mut self, source: Option<Source>) {
        let previous = self.running.take();
        if let Some((cancel, _)) = &previous {
            cancel.cancel();
        }
        let publisher = Publisher::new(self.state.clone());
        let cancel = CancellationToken::new();
        let token = cancel.clone();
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
            }
        });
        self.running = Some((cancel, task));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::sim::Scenario;

    #[tokio::test(start_paused = true)]
    async fn switching_sources_and_turning_off() {
        let mut engine = Engine::new(Handle::current());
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
        let mut engine = Engine::new(Handle::current());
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
