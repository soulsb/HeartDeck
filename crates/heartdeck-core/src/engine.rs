//! Runs the heart rate source of the user and publishes its state. Sensors of other people run
//! next to it, each with a state of its own.

use std::{future::Future, sync::Arc};

use serde::Serialize;
use tokio::{runtime::Handle, sync::watch, task::JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::{
    ble::{self, Radio, Search},
    radios,
    settings::Source,
    sim,
    state::{HrState, Publisher, SourceKind, Status},
    treadmill::{self, Belt},
};

/// A sensor of somebody else.
#[derive(Debug, Clone, PartialEq)]
pub struct Extra {
    pub id: String,
    pub source: Source,
    /// Maximum heart rate of that person.
    pub max_hr: u16,
}

/// What such a sensor says now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    pub id: String,
    pub heart: HrState,
}

/// Bluetooth adapters hold about seven connections, and one is for the main sensor.
pub const MOST_EXTRAS: usize = 5;

/// One source at work.
struct Job {
    cancel: CancellationToken,
    /// Cancelled when the source has let go of the sensor.
    ended: CancellationToken,
}

struct Companion {
    extra: Extra,
    publisher: Publisher,
    job: Job,
}

pub struct Engine {
    runtime: Handle,
    radio: Arc<dyn Radio>,
    publisher: Publisher,
    search: watch::Sender<Search>,
    searching: Option<JoinHandle<()>>,
    source: Option<Source>,
    running: Option<Job>,
    companions: Vec<Companion>,
    members: watch::Sender<Vec<Member>>,
    belt: treadmill::Publisher,
    treadmill: Option<(Source, Job)>,
    /// Sources that were told to stop and may still hold a sensor.
    leaving: Vec<CancellationToken>,
}

impl Engine {
    pub fn new(runtime: Handle, radio: Arc<dyn Radio>) -> Self {
        Self {
            runtime,
            radio,
            publisher: Publisher::new(watch::Sender::new(HrState::default())),
            search: watch::Sender::new(Search::default()),
            searching: None,
            source: None,
            running: None,
            companions: Vec::new(),
            members: watch::Sender::new(Vec::new()),
            belt: treadmill::Publisher::default(),
            treadmill: None,
            leaving: Vec::new(),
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
        if let Some(job) = self.running.take() {
            self.stop(job);
        }
        self.source.clone_from(&source);
        let publisher = self.publisher.clone();
        self.running = Some(self.start(source, publisher));
    }

    /// Changes the main source and the others together, so that a sensor can go from one place to
    /// the other.
    pub fn switch(&mut self, source: Option<Source>, extras: Vec<Extra>) {
        let old = match &self.source {
            Some(Source::Bluetooth { id, .. }) => id.clone(),
            _ => String::new(),
        };
        let free = extras.iter().filter(|extra| extra.id != old);
        self.set_extras(free.cloned().collect());
        self.set_source(source);
        self.set_extras(extras);
    }

    /// The states of the other sensors, in the order they were given.
    pub fn subscribe_members(&self) -> watch::Receiver<Vec<Member>> {
        self.members.subscribe()
    }

    /// Runs these sensors next to the main one. Those that are running already are not disturbed.
    pub fn set_extras(&mut self, mut extras: Vec<Extra>) {
        extras.truncate(MOST_EXTRAS);
        let mut old = std::mem::take(&mut self.companions);
        let mut kept = Vec::new();
        for extra in &extras {
            let same = |c: &Companion| c.extra.id == extra.id && c.extra.source == extra.source;
            if let Some(place) = old.iter().position(same) {
                kept.push(old.swap_remove(place));
            }
        }
        for gone in old {
            self.stop(gone.job);
        }
        for extra in extras {
            let place = kept.iter().position(|c| c.extra.id == extra.id);
            let companion = match place {
                Some(place) => {
                    let mut companion = kept.swap_remove(place);
                    if companion.extra.max_hr != extra.max_hr {
                        companion.publisher.set_max_hr(extra.max_hr);
                    }
                    companion.extra = extra;
                    companion
                }
                None => {
                    let publisher = Publisher::new(watch::Sender::new(HrState::default()));
                    publisher.set_max_hr(extra.max_hr);
                    let job = self.start(Some(extra.source.clone()), publisher.clone());
                    self.follow(&extra.id, &publisher, job.cancel.clone());
                    Companion {
                        extra,
                        publisher,
                        job,
                    }
                }
            };
            self.companions.push(companion);
        }
        let now: Vec<_> = self
            .companions
            .iter()
            .map(|c| Member {
                id: c.extra.id.clone(),
                heart: c.publisher.subscribe().borrow().clone(),
            })
            .collect();
        self.members.send_if_modified(|members| {
            let changed = *members != now;
            *members = now;
            changed
        });
    }

    /// Copies every state of one sensor into the common list.
    fn follow(&self, id: &str, publisher: &Publisher, cancel: CancellationToken) {
        let (id, members) = (id.to_string(), self.members.clone());
        let mut heart = publisher.subscribe();
        self.runtime
            .spawn(cancel.run_until_cancelled_owned(async move {
                while heart.changed().await.is_ok() {
                    let now = heart.borrow_and_update().clone();
                    members.send_if_modified(|members| {
                        let mine = members.iter_mut().find(|m| m.id == id);
                        mine.is_some_and(|member| {
                            let changed = member.heart != now;
                            member.heart = now;
                            changed
                        })
                    });
                }
            }));
    }

    pub fn subscribe_belt(&self) -> watch::Receiver<Belt> {
        self.belt.subscribe()
    }

    /// Listens to this treadmill. One that is listened to already is not disturbed.
    pub fn set_treadmill(&mut self, source: Option<Source>) {
        if self.treadmill.as_ref().map(|(old, _)| old) == source.as_ref() {
            return;
        }
        if let Some((_, job)) = self.treadmill.take() {
            self.stop(job);
        }
        let (belt, radio, wanted) = (self.belt.clone(), self.radio.clone(), source.clone());
        let job = self.spawn(|cancel| async move {
            match wanted {
                None => belt.reset(Status::Idle),
                Some(Source::Simulator { .. }) => {
                    belt.reset(Status::Connecting);
                    treadmill::simulate(belt, cancel).await;
                }
                Some(Source::Bluetooth { id, .. }) => {
                    belt.reset(Status::Searching);
                    ble::run(&*radio, &id, belt, cancel).await;
                }
            }
        });
        self.treadmill = source.map(|source| (source, job));
    }

    fn stop(&mut self, job: Job) {
        job.cancel.cancel();
        self.leaving.push(job.ended);
    }

    fn start(&mut self, source: Option<Source>, publisher: Publisher) -> Job {
        let radio = self.radio.clone();
        self.spawn(|cancel| async move {
            match source {
                None => publisher.reset(None, None, Status::Idle),
                Some(Source::Simulator { scenario }) => {
                    publisher.reset(Some(SourceKind::Simulator), None, Status::Connecting);
                    sim::run(scenario, publisher, cancel).await;
                }
                Some(Source::Bluetooth { id, name }) => {
                    publisher.reset(Some(radios::kind(&id)), Some(name), Status::Searching);
                    ble::run(&*radio, &id, publisher, cancel).await;
                }
            }
        })
    }

    /// Waits until everything that was stopped before has let go: a sensor that changes its place
    /// between the main one and the others can have only one connection.
    fn spawn<W: Future<Output = ()> + Send + 'static>(
        &mut self,
        work: impl FnOnce(CancellationToken) -> W + Send + 'static,
    ) -> Job {
        self.leaving.retain(|ended| !ended.is_cancelled());
        let leaving = self.leaving.clone();
        let job = Job {
            cancel: CancellationToken::new(),
            ended: CancellationToken::new(),
        };
        let token = job.cancel.clone();
        let ended = job.ended.clone().drop_guard();
        self.runtime.spawn(async move {
            let _ended = ended;
            for other in leaving {
                other.cancelled().await;
            }
            if !token.is_cancelled() {
                work(token).await;
            }
        });
        job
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

    fn simulated(id: &str, scenario: Scenario, max_hr: u16) -> Extra {
        Extra {
            id: id.into(),
            source: Source::Simulator { scenario },
            max_hr,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn four_simulators_at_once() {
        let mut engine = Engine::new(Handle::current(), Arc::new(SystemRadio::default()));
        let mut main = engine.subscribe();
        let mut members = engine.subscribe_members();
        engine.set_source(Some(Source::Simulator {
            scenario: Scenario::Load,
        }));
        let (a, b, c) = (
            simulated("a", Scenario::Rest, 200),
            simulated("b", Scenario::Load, 200),
            simulated("c", Scenario::Load, 170),
        );
        engine.set_extras(vec![a.clone(), b.clone(), c]);
        main.wait_for(|s| s.bpm > Some(150)).await.unwrap();
        let busy = |m: &Vec<Member>| m.len() == 3 && m[1].heart.bpm.is_some_and(|b| b > 162);
        let now = members.wait_for(busy).await.unwrap().clone();
        let ids: Vec<_> = now.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert!(now[0].heart.bpm < Some(80));
        // The same heart rate is another zone for another person.
        assert_eq!((now[1].heart.zone, now[2].heart.zone), (Some(4), Some(5)));

        // Taking one away leaves the others as they are.
        engine.set_extras(vec![b, a]);
        let now = members.borrow_and_update().clone();
        assert_eq!((now.len(), now[0].id.as_str()), (2, "b"));
        assert!(now[0].heart.bpm > Some(150));
        engine.set_extras(Vec::new());
        tokio::time::sleep(Duration::from_secs(3)).await;
        assert_eq!(*members.borrow(), []);
        assert!(main.borrow().bpm.is_some());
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

    #[tokio::test(start_paused = true)]
    async fn a_pretend_treadmill_runs_and_stops() {
        let mut engine = Engine::new(Handle::current(), Arc::new(SystemRadio::default()));
        let mut belt = engine.subscribe_belt();
        let source = Some(Source::Simulator {
            scenario: Scenario::Run,
        });
        engine.set_treadmill(source.clone());
        belt.wait_for(|b| b.speed > Some(9.0)).await.unwrap();
        let total = belt.borrow().total;
        // The same one again is not started anew.
        engine.set_treadmill(source);
        belt.wait_for(|b| b.total > total).await.unwrap();
        engine.set_treadmill(None);
        belt.wait_for(|b| b.status == Status::Idle).await.unwrap();
    }
}
