//! Shared application state and the commands the interface can call.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
};

use heartdeck_core::{
    ble::{Device as Nearby, Search},
    bridge::Hub,
    discord,
    effects::{Director, Effects, Moment, Show},
    engine::{Engine, Member},
    fit::Sport,
    games::{self, Program},
    geometry_dash,
    gsi::{self, ValveGame},
    logfile,
    people::{self, Person},
    phone::{self, Phone, PhoneStatus},
    radios::Radios,
    roblox,
    run::{self, Runner},
    server::{Outputs, Server, ServerStatus},
    session::{self, History, Mark, Owner, Recorder, SessionDetails, SessionInfo, Step},
    settings::{
        Accent, Appearance, Corner, Device, DeviceKind, Hotkeys, Language, Settings, Source, Store,
        DEFAULT_SIZE, MAX_WIDTH, MIN_SIZE,
    },
    state::HrState,
    themes::{Look, ThemeInfo, Themes, View, Views},
    treadmill::{self, Belt, Treadmill},
    twitch::{self, Twitch, TwitchStatus},
    vrchat,
    workout::{self, Event, Plan, Workout},
    zones::MaxHr,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State, Theme};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::AbortHandle,
};

use crate::{big, hotkeys, overlay, tray};

pub const NO_HOTKEYS: Hotkeys = Hotkeys {
    edit: String::new(),
    toggle: String::new(),
    challenge: String::new(),
    tilt: String::new(),
};

pub struct App {
    store: Mutex<Store>,
    engine: Mutex<Engine>,
    server: Mutex<Server>,
    phone: Mutex<Phone>,
    /// Phones and watches that send a heart rate.
    hub: Arc<Hub>,
    language: watch::Sender<Language>,
    recorder: Mutex<Recorder>,
    /// Sessions of other people, by the number of the sensor. Locked after `recorder`.
    others: Mutex<BTreeMap<String, Recorder>>,
    people: watch::Sender<Vec<Person>>,
    themes: Themes,
    views: watch::Sender<Views>,
    obs_view: watch::Sender<View>,
    editing: AtomicBool,
    /// Whether the settings window is on the screen.
    main_open: AtomicBool,
    /// Whether there is a window with the big screen.
    big_open: AtomicBool,
    autostart: AtomicBool,
    hotkey_errors: Mutex<Hotkeys>,
    exclusive_game: AtomicBool,
    director: Mutex<Director>,
    workout: Mutex<Workout>,
    runner: Mutex<Runner>,
    /// The game that is running now.
    game: Mutex<Option<String>>,
    game_messages: mpsc::Sender<serde_json::Value>,
    /// The mod in Geometry Dash has sent something since the start.
    geometry_dash_seen: AtomicBool,
    links: Mutex<Running>,
    twitch: watch::Sender<TwitchStatus>,
    config_dir: PathBuf,
}

/// Work for other programs that goes on while the user wants it.
#[derive(Default)]
struct Running {
    vrchat: Option<Task>,
    discord: Option<Task>,
    twitch: Option<Task>,
    markers: Option<mpsc::Sender<u16>>,
}

/// Ends when dropped.
struct Task(AbortHandle);

impl Task {
    fn spawn(work: impl std::future::Future<Output = ()> + Send + 'static) -> Self {
        let runtime = tauri::async_runtime::handle();
        Self(runtime.inner().spawn(work).abort_handle())
    }
}

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub fn now_ms() -> u64 {
    let since = std::time::UNIX_EPOCH.elapsed();
    since.map_or(0, |d| d.as_millis() as u64)
}

/// Everything the interface shows except the heart rate itself.
#[derive(Serialize, Clone)]
pub struct Snapshot {
    version: &'static str,
    source: Option<Source>,
    devices: Vec<Device>,
    overlay_visible: bool,
    overlay_editing: bool,
    overlay_corner: Option<Corner>,
    overlay_width: f64,
    /// OBS looks like the overlay.
    look_shared: bool,
    hotkeys: Hotkeys,
    /// Why a combination does not work; empty when it does.
    hotkey_errors: Hotkeys,
    /// A game that no overlay can be drawn above was seen since the start.
    exclusive_game: bool,
    language: Language,
    language_chosen: Option<Language>,
    appearance: Option<Appearance>,
    accent: Accent,
    autostart: bool,
    close_to_tray: bool,
    onboarded: bool,
    check_updates: bool,
    heart: HrState,
    search: Search,
    server: ServerStatus,
    phone: PhoneStatus,
    views: Views,
    max_hr: MaxHr,
    /// The maximum that follows from `max_hr`.
    max_bpm: u16,
    record: bool,
    effects: Effects,
    show: Show,
    plan: Plan,
    workout: Option<workout::State>,
    treadmill: Option<Treadmill>,
    belt: Belt,
    run: Option<run::Board>,
    /// Everybody, the user first. Empty if there is nobody else.
    people: Vec<Person>,
    /// The sensors of other people.
    members: Vec<Member>,
    /// The game that is running now.
    game: Option<String>,
    games: Vec<games::Game>,
    events: Events,
    links: Links,
}

#[derive(Serialize, Clone)]
struct Events {
    cs2: bool,
    dota: bool,
    lol: bool,
    geometry_dash: bool,
    geometry_dash_seen: bool,
    roblox: bool,
}

#[derive(Serialize, Clone)]
struct Links {
    vrchat: bool,
    discord: bool,
    /// Whether this build knows how to introduce itself to the service.
    discord_possible: bool,
    twitch_possible: bool,
    twitch: TwitchStatus,
}

impl App {
    pub fn new(config_dir: &Path, game_messages: mpsc::Sender<serde_json::Value>) -> Self {
        let store = Store::open(config_dir);
        let themes = Themes::new(config_dir.join("themes"));
        let views = themes.views(&store.get().looks);
        let recorder = Recorder::new(config_dir.join("sessions"), store.get().record);
        let hub = Arc::new(Hub::default());
        let engine = Engine::new(
            tauri::async_runtime::handle().inner().clone(),
            Arc::new(Radios::new(hub.clone())),
        );
        engine.set_max_hr(store.get().max_hr.bpm());
        Self {
            store: Mutex::new(store),
            themes,
            obs_view: watch::Sender::new(views.obs.clone()),
            views: watch::Sender::new(views),
            engine: Mutex::new(engine),
            recorder: Mutex::new(recorder),
            others: Mutex::new(BTreeMap::new()),
            people: watch::Sender::new(Vec::new()),
            server: Mutex::new(Server::default()),
            phone: Mutex::new(Phone::default()),
            hub,
            language: watch::Sender::new(Language::En),
            editing: AtomicBool::new(false),
            main_open: AtomicBool::new(false),
            big_open: AtomicBool::new(false),
            autostart: AtomicBool::new(false),
            hotkey_errors: Mutex::new(NO_HOTKEYS),
            exclusive_game: AtomicBool::new(false),
            director: Mutex::new(Director::default()),
            workout: Mutex::new(Workout::default()),
            runner: Mutex::new(Runner::default()),
            game: Mutex::new(None),
            game_messages,
            geometry_dash_seen: AtomicBool::new(false),
            links: Mutex::new(Running::default()),
            twitch: watch::Sender::new(TwitchStatus::Off),
            config_dir: config_dir.into(),
        }
    }

    pub fn settings(&self) -> Settings {
        self.store.lock().unwrap().get().clone()
    }

    pub fn engine(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap()
    }

    pub fn recorder(&self) -> MutexGuard<'_, Recorder> {
        self.recorder.lock().unwrap()
    }

    pub fn record(&self, state: &HrState) {
        if let Err(error) = self.recorder().feed(state) {
            log::warn!("the session is not recorded: {error}");
        }
    }

    /// Connects the sensors that the settings name: the main one and those of other people. With
    /// `main` the main one is connected anew, otherwise it stays as it is.
    pub fn apply_sources(&self, main: bool) {
        let settings = self.settings();
        let extras = people::extras(&settings);
        if main {
            self.recorder().set_owner(Owner {
                sensor: match &settings.source {
                    Some(Source::Bluetooth { id, .. }) => Some(id.clone()),
                    _ => None,
                },
                max_hr: None,
            });
        }
        let mut others = self.others.lock().unwrap();
        others.retain(|id, recorder| {
            let stays = extras.iter().any(|extra| extra.id == *id);
            if !stays {
                recorder.finish();
            }
            stays
        });
        for extra in &extras {
            let dir = self.config_dir.join("sessions");
            let fresh = || Recorder::new(dir, settings.record);
            let recorder = others.entry(extra.id.clone()).or_insert_with(fresh);
            recorder.set_owner(Owner {
                sensor: Some(extra.id.clone()),
                max_hr: Some(extra.max_hr),
            });
        }
        drop(others);
        let mut used: Vec<_> = extras.iter().map(|extra| extra.id.clone()).collect();
        if let Some(Source::Bluetooth { id, .. }) = &settings.source {
            used.push(id.clone());
        }
        self.hub.set_used(used);
        let belt = treadmill::source(&settings);
        self.engine().set_treadmill(belt);
        if main {
            self.engine().switch(settings.source, extras);
        } else {
            self.engine().set_extras(extras);
        }
        self.show_people();
    }

    /// Puts together what the big screen shows.
    pub fn show_people(&self) {
        let (main, members) = {
            let engine = self.engine();
            (engine.subscribe(), engine.subscribe_members())
        };
        let people = people::all(
            &self.settings(),
            &main.borrow(),
            &members.borrow(),
            self.language(),
        );
        self.people.send_if_modified(|now| replace(now, &people));
    }

    pub fn subscribe_people(&self) -> watch::Receiver<Vec<Person>> {
        self.people.subscribe()
    }

    pub fn record_members(&self, members: &[Member]) {
        let mut others = self.others.lock().unwrap();
        for member in members {
            let Some(recorder) = others.get_mut(&member.id) else {
                continue;
            };
            if let Err(error) = recorder.feed(&member.heart) {
                log::warn!("a session of another person is not recorded: {error}");
            }
        }
    }

    fn history(&self) -> History {
        let history = self.recorder().history();
        let others = self.others.lock().unwrap();
        others.values().fold(history, History::with)
    }

    /// Ends the sessions of everybody.
    pub fn finish_sessions(&self) {
        self.recorder().finish();
        for recorder in self.others.lock().unwrap().values_mut() {
            recorder.finish();
        }
    }

    pub fn director(&self) -> MutexGuard<'_, Director> {
        self.director.lock().unwrap()
    }

    /// Moves alerts and the challenge forward. Called with every state and every second.
    pub fn step(&self) {
        let state = self.engine().subscribe().borrow().clone();
        let effects = self.settings().effects;
        let moments = self.director().step(now_ms(), &state, &effects);
        for moment in moments {
            if let Moment::High(bpm) = moment {
                if let Some(markers) = &self.links.lock().unwrap().markers {
                    let _ = markers.try_send(bpm);
                }
            }
        }
    }

    pub fn workout(&self) -> MutexGuard<'_, Workout> {
        self.workout.lock().unwrap()
    }

    /// Moves the clock of the workout forward. Tells whether it is going.
    pub fn step_workout(&self) -> bool {
        let (bpm, zone) = {
            let heart = self.engine().subscribe();
            let heart = heart.borrow();
            (heart.bpm, heart.zone)
        };
        let mut workout = self.workout();
        if !workout.running() {
            return false;
        }
        let events = workout.step(now_ms(), bpm, zone);
        drop(workout);
        self.keep_workout(&events);
        true
    }

    fn keep_workout(&self, events: &[Event]) {
        for event in events {
            if let Err(error) = self.recorder().workout(event, now_ms()) {
                log::warn!("a part of the workout is not saved: {error}");
            }
        }
    }

    pub fn runner(&self) -> MutexGuard<'_, Runner> {
        self.runner.lock().unwrap()
    }

    /// Takes every state of the treadmill. Without one it only notices that nothing comes.
    pub fn step_run(&self, belt: Option<&Belt>) {
        let sound = self.settings().workout.sound;
        let mut runner = self.runner();
        runner.set_sound(sound);
        match belt {
            Some(belt) => runner.feed(belt, now_ms()),
            None => runner.tick(now_ms()),
        }
        let board = runner.subscribe().borrow().clone();
        drop(runner);
        if let Some(board) = board {
            if let Err(error) = self.recorder().run(&board, now_ms()) {
                log::warn!("a part of the run is not saved: {error}");
            }
        }
    }

    pub fn toggle_challenge(&self) {
        let rules = self.settings().effects.challenge;
        let mut director = self.director();
        if director.running() {
            director.stop();
        } else {
            director.start(rules);
        }
    }

    pub fn mark(&self, marks: &[Mark]) {
        let mut recorder = self.recorder();
        for mark in marks {
            if let Err(error) = recorder.mark(*mark, now_ms()) {
                log::warn!("a mark is not saved: {error}");
            }
        }
    }

    /// What the mod in Geometry Dash says.
    pub fn follow_level(&self, handle: &AppHandle, steps: &[Step]) {
        if !self.settings().events.geometry_dash {
            return;
        }
        let mut recorder = self.recorder();
        for step in steps {
            if let Err(error) = recorder.step(step, now_ms()) {
                log::warn!("a step in a level is not saved: {error}");
            }
        }
        drop(recorder);
        if !self.geometry_dash_seen.swap(true, Ordering::Relaxed) {
            self.announce(handle);
        }
    }

    /// The name of an experience in Roblox. Asks Roblox only for those that were never played.
    /// Waits for the answer, so it must not be called from the window thread.
    pub fn roblox_name(&self, handle: &AppHandle, experience: u64) -> Option<String> {
        if let Some(name) = self.settings().roblox.get(&experience) {
            return Some(name.clone());
        }
        let name = tauri::async_runtime::block_on(roblox::name(experience))?;
        self.update(handle, |s| {
            s.roblox.insert(experience, name.clone());
        });
        Some(name)
    }

    pub fn game(&self) -> Option<String> {
        self.game.lock().unwrap().clone()
    }

    pub fn set_game(&self, handle: &AppHandle, game: Option<String>) {
        if !replace(&mut *self.game.lock().unwrap(), &game) {
            return;
        }
        if let Err(error) = self.recorder().set_game(game, now_ms()) {
            log::warn!("the game is not saved: {error}");
        }
        self.announce(handle);
    }

    pub fn subscribe_twitch(&self) -> watch::Receiver<TwitchStatus> {
        self.twitch.subscribe()
    }

    /// Starts and stops the work for other programs so that it matches the settings.
    pub fn apply_links(&self) {
        let wanted = self.settings().links;
        let heart = || self.engine().subscribe();
        let mut running = self.links.lock().unwrap();
        if wanted.vrchat != running.vrchat.is_some() {
            running.vrchat = wanted.vrchat.then(|| Task::spawn(vrchat::run(heart())));
        }
        if wanted.discord != running.discord.is_some() {
            let unit = match self.language() {
                Language::Ru => "уд/мин",
                Language::En => "bpm",
            };
            running.discord = discord::application()
                .filter(|_| wanted.discord)
                .map(|id| Task::spawn(discord::run(id, unit, heart())));
        }
        if wanted.twitch != running.twitch.is_some() {
            (running.twitch, running.markers) = (None, None);
            if let Some(id) = twitch::application().filter(|_| wanted.twitch) {
                let (sender, markers) = mpsc::channel(1);
                let twitch = Twitch::new(id, self.twitch_file(), self.twitch.clone());
                let work = twitch.run(heart(), markers, self.language());
                running.twitch = Some(Task::spawn(work));
                running.markers = Some(sender);
            }
        }
    }

    fn twitch_file(&self) -> PathBuf {
        self.config_dir.join("twitch.json")
    }

    /// Twitch does not accept the sign-in any more, so there is nothing to go on with.
    pub fn after_twitch(&self, handle: &AppHandle, status: &TwitchStatus) {
        if *status == TwitchStatus::Refused {
            self.update(handle, |s| s.links.twitch = false);
            self.apply_links();
        } else {
            self.announce(handle);
        }
    }

    /// The files of the games hold the port, so they are written again when it changes.
    fn connect_games(&self, handle: &AppHandle, port: u16) {
        let mut events = self.settings().events;
        if events.geometry_dash && events.key.is_empty() {
            events.key = gsi::new_token();
            self.update(handle, |s| s.events.key.clone_from(&events.key));
        }
        let link = events.geometry_dash.then_some((port, events.key.as_str()));
        if let Err(error) = geometry_dash::connect(&self.config_dir, link) {
            log::warn!("Geometry Dash is not connected: {error}");
        }
        for game in ValveGame::ALL {
            if *events.valve(game) {
                if let Err(error) = game.connect(true, port, &events.key) {
                    log::warn!("{game:?} is not connected: {error}");
                }
            }
        }
    }

    fn max_bpm(&self) -> u16 {
        self.settings().max_hr.bpm()
    }

    pub fn editing(&self) -> bool {
        self.editing.load(Ordering::Relaxed)
    }

    pub fn set_hotkey_errors(&self, handle: &AppHandle, errors: Hotkeys) {
        *self.hotkey_errors.lock().unwrap() = errors;
        self.announce(handle);
    }

    pub fn set_autostart(&self, on: bool) {
        self.autostart.store(on, Ordering::Relaxed);
    }

    #[cfg(windows)]
    pub fn saw_exclusive_game(&self, handle: &AppHandle) {
        if !self.exclusive_game.swap(true, Ordering::Relaxed) {
            log::info!("a game in exclusive full screen was seen");
            self.announce(handle);
        }
    }

    pub fn language(&self) -> Language {
        self.settings().language.unwrap_or_else(|| {
            let system = sys_locale::get_locale().unwrap_or_default().to_lowercase();
            // Where many people read Russian even if the system has another language.
            match system.get(..2) {
                Some("ru" | "be" | "kk" | "ky") => Language::Ru,
                _ => Language::En,
            }
        })
    }

    pub fn subscribe_server(&self) -> watch::Receiver<ServerStatus> {
        self.server.lock().unwrap().subscribe()
    }

    /// Serves the OBS page on the given port, or on a free one other than `avoid`.
    pub fn start_server(&self, port: Option<u16>, avoid: Option<u16>) {
        let outputs = Outputs {
            heart: self.engine().subscribe(),
            view: self.obs_view.subscribe(),
            show: self.director().subscribe(),
            games: self.game_messages.clone(),
        };
        let runtime = tauri::async_runtime::handle();
        let mut server = self.server.lock().unwrap();
        server.start(runtime.inner(), port, avoid, outputs);
    }

    pub fn phone_wishes(&self) -> broadcast::Receiver<Nearby> {
        self.hub.wishes()
    }

    /// Makes the phone that asked for it the main sensor.
    pub fn use_phone(&self, handle: &AppHandle, phone: Nearby) {
        let source = Some(Source::Bluetooth {
            id: phone.id,
            name: phone.name.unwrap_or_default(),
        });
        if self.settings().source != source {
            self.update(handle, |s| s.source = source);
            self.apply_sources(true);
            self.engine().set_searching(false);
        }
    }

    pub fn subscribe_phone(&self) -> watch::Receiver<PhoneStatus> {
        self.phone.lock().unwrap().subscribe()
    }

    /// Opens the big screen for phones or closes it, as the settings say.
    pub fn apply_phone(&self) {
        let wanted = self.settings().phone;
        self.language.send_replace(self.language());
        let outputs = phone::Outputs {
            heart: self.engine().subscribe(),
            language: self.language.subscribe(),
            workout: self.workout().subscribe(),
            run: self.runner().subscribe(),
            people: self.people.subscribe(),
            hub: self.hub.clone(),
        };
        let mut phone = self.phone.lock().unwrap();
        if wanted.on {
            let runtime = tauri::async_runtime::handle();
            phone.start(runtime.inner(), wanted.port, &wanted.key, outputs);
        } else {
            phone.stop();
        }
    }

    /// Links saved on phones have the port in them, so it stays the same from now on.
    pub fn keep_phone_port(&self, handle: &AppHandle, status: &PhoneStatus) {
        let kept = self.settings().phone.port;
        if !status.busy && status.port.is_some() && status.port != kept {
            self.update(handle, |s| s.phone.port = status.port);
        }
    }

    pub fn subscribe_views(&self) -> watch::Receiver<Views> {
        self.views.subscribe()
    }

    /// Reads the chosen themes again and shows them everywhere.
    fn refresh_views(&self) {
        let views = self.themes.views(&self.settings().looks);
        self.obs_view.send_if_modified(|v| replace(v, &views.obs));
        self.views.send_if_modified(|v| replace(v, &views));
    }

    /// The link is saved in OBS, so the port must stay the same from now on.
    pub fn keep_port(&self, handle: &AppHandle, status: &ServerStatus) {
        if let (false, Some(port)) = (status.busy, status.port) {
            self.connect_games(handle, port);
        }
        if !status.busy && status.port.is_some() && status.port != self.settings().port {
            self.update(handle, |s| s.port = status.port);
        }
    }

    pub fn update(&self, handle: &AppHandle, change: impl FnOnce(&mut Settings)) {
        let shown = self.settings().overlay.visible;
        let saved = self.store.lock().unwrap().update(change);
        let show = self.settings().overlay.visible;
        if show != shown {
            wake(handle, "overlay", show);
        }
        if let Err(error) = saved {
            log::warn!("settings were not saved: {error}");
        }
        self.announce(handle);
    }

    /// Sends a value to the windows that are on the screen. A hidden page has no use for it, and
    /// WebKit on macOS keeps some memory for every message to a page that it does not draw.
    pub fn send<T: Serialize + Clone>(&self, handle: &AppHandle, event: &str, value: T) {
        if self.main_open.load(Ordering::Relaxed) {
            let _ = handle.emit_to("main", event, value.clone());
        }
        if !matches!(event, "workout" | "people" | "members" | "belt" | "run")
            && self.settings().overlay.visible
        {
            let _ = handle.emit_to("overlay", event, value.clone());
        }
        if self.big_open.load(Ordering::Relaxed)
            && matches!(event, "heart" | "app" | "workout" | "people" | "run")
        {
            let _ = handle.emit_to(big::LABEL, event, value);
        }
    }

    pub fn set_main_open(&self, handle: &AppHandle, open: bool) {
        if self.main_open.swap(open, Ordering::Relaxed) != open {
            wake(handle, "main", open);
        }
    }

    pub fn set_big_open(&self, open: bool) {
        self.big_open.store(open, Ordering::Relaxed);
    }

    fn announce(&self, handle: &AppHandle) {
        self.send(handle, "app", self.snapshot());
        tray::refresh(handle, self);
    }

    fn snapshot(&self) -> Snapshot {
        let settings = self.settings();
        let engine = self.engine();
        Snapshot {
            version: env!("CARGO_PKG_VERSION"),
            source: settings.source,
            devices: settings.devices,
            overlay_visible: settings.overlay.visible,
            overlay_editing: self.editing(),
            // A window that was never moved stands in the first corner.
            overlay_corner: match settings.overlay.position {
                None => settings.overlay.corner.or(Some(Corner::TopLeft)),
                Some(_) => settings.overlay.corner,
            },
            overlay_width: settings.overlay.size.0,
            look_shared: settings.looks.shared(),
            hotkeys: settings.hotkeys,
            hotkey_errors: self.hotkey_errors.lock().unwrap().clone(),
            exclusive_game: self.exclusive_game.load(Ordering::Relaxed),
            language: self.language(),
            language_chosen: settings.language,
            appearance: settings.appearance,
            accent: settings.accent,
            autostart: self.autostart.load(Ordering::Relaxed),
            close_to_tray: settings.close_to_tray,
            onboarded: settings.onboarded,
            check_updates: settings.check_updates,
            heart: engine.subscribe().borrow().clone(),
            search: engine.subscribe_search().borrow().clone(),
            server: self.subscribe_server().borrow().clone(),
            phone: self.subscribe_phone().borrow().clone(),
            views: self.views.borrow().clone(),
            max_hr: settings.max_hr,
            max_bpm: settings.max_hr.bpm(),
            record: settings.record,
            effects: settings.effects,
            show: self.director().subscribe().borrow().clone(),
            plan: settings.workout,
            workout: self.workout().subscribe().borrow().clone(),
            treadmill: settings.treadmill,
            belt: engine.subscribe_belt().borrow().clone(),
            run: self.runner().subscribe().borrow().clone(),
            people: self.people.borrow().clone(),
            members: engine.subscribe_members().borrow().clone(),
            game: self.game(),
            games: settings.games,
            events: Events {
                cs2: settings.events.cs2,
                dota: settings.events.dota,
                lol: settings.events.lol,
                geometry_dash: settings.events.geometry_dash,
                geometry_dash_seen: self.geometry_dash_seen.load(Ordering::Relaxed),
                roblox: settings.events.roblox,
            },
            links: Links {
                vrchat: settings.links.vrchat,
                discord: settings.links.discord,
                discord_possible: discord::application().is_some(),
                twitch_possible: twitch::application().is_some(),
                twitch: self.twitch.borrow().clone(),
            },
        }
    }

    pub fn set_editing(&self, handle: &AppHandle, editing: bool) {
        if !editing {
            self.save_geometry(handle);
        }
        self.editing.store(editing, Ordering::Relaxed);
        // A hidden window cannot be arranged.
        if editing {
            overlay::set_visible(handle, true);
        }
        overlay::set_editing(handle, editing);
        self.update(handle, |s| s.overlay.visible |= editing);
    }

    pub fn show_overlay(&self, handle: &AppHandle, visible: bool) {
        if !visible && self.editing() {
            self.set_editing(handle, false);
        }
        overlay::set_visible(handle, visible);
        self.update(handle, |s| s.overlay.visible = visible);
    }

    /// Remembers where the user left the overlay. Outside the edit mode it cannot have moved.
    pub fn save_geometry(&self, handle: &AppHandle) {
        if !self.editing() {
            return;
        }
        if let Some((position, size)) = overlay::geometry(handle) {
            self.update(handle, |s| {
                // Sizes come back from physical pixels, so they may be off by a fraction.
                let same_size = (s.overlay.size.0 - size.0).abs() < 1.5
                    && (s.overlay.size.1 - size.1).abs() < 1.5;
                if s.overlay.position != Some(position) || !same_size {
                    s.overlay.corner = None;
                }
                s.overlay.position = Some(position);
                s.overlay.size = size;
            });
        }
    }

    /// Puts the overlay where `change` says: into a corner or at another size.
    fn arrange(
        &self,
        handle: &AppHandle,
        change: impl FnOnce(&AppHandle, &mut heartdeck_core::settings::Overlay),
    ) {
        self.save_geometry(handle);
        let mut next = self.settings().overlay;
        change(handle, &mut next);
        overlay::place(handle, &next);
        self.update(handle, |s| s.overlay = next);
    }
}

/// Tells a page that its window was shown or hidden. A shown one asks for everything it has missed.
fn wake(handle: &AppHandle, window: &str, shown: bool) {
    let _ = handle.emit_to(window, "awake", shown);
}

/// Changes the value and tells whether it was different.
fn replace<T: PartialEq + Clone>(old: &mut T, new: &T) -> bool {
    let changed = old != new;
    if changed {
        old.clone_from(new);
    }
    changed
}

/// Shows a file, folder or system page with the program the system has for it.
fn open_with_system(target: impl AsRef<OsStr>) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    if let Err(error) = Command::new(program).arg(target).spawn() {
        log::warn!("the system did not open it: {error}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Overlay,
    Obs,
}

#[tauri::command]
pub fn snapshot(app: State<'_, App>) -> Snapshot {
    app.snapshot()
}

#[tauri::command]
pub fn set_source(handle: AppHandle, app: State<'_, App>, source: Option<Source>) {
    app.update(&handle, |s| s.source = source);
    app.apply_sources(true);
}

#[tauri::command]
pub fn describe_device(
    handle: AppHandle,
    app: State<'_, App>,
    id: String,
    alias: String,
    kind: Option<DeviceKind>,
) {
    app.update(&handle, |s| s.describe_device(&id, &alias, kind));
    app.show_people();
}

/// Connects a sensor that was just found next to the main one.
#[tauri::command]
pub fn add_friend(handle: AppHandle, app: State<'_, App>, id: String, name: String) {
    app.update(&handle, |s| s.add_friend(&id, &name));
    app.apply_sources(false);
}

/// Shows the sensor of another person next to the main one, or stops that.
#[tauri::command]
pub fn share_device(
    handle: AppHandle,
    app: State<'_, App>,
    id: String,
    together: bool,
    color: Option<u8>,
    age: Option<u8>,
) {
    app.update(&handle, |s| s.share_device(&id, together, color, age));
    app.apply_sources(false);
}

#[tauri::command]
pub fn forget_device(handle: AppHandle, app: State<'_, App>, id: String) {
    let before = app.settings().source;
    app.update(&handle, |s| s.forget_device(&id));
    app.apply_sources(app.settings().source != before);
}

/// Listens to a treadmill, or forgets it.
#[tauri::command]
pub fn set_treadmill(handle: AppHandle, app: State<'_, App>, treadmill: Option<Treadmill>) {
    app.update(&handle, |s| s.treadmill = treadmill);
    app.apply_sources(false);
}

#[tauri::command]
pub fn search_sensors(app: State<'_, App>, on: bool) {
    app.engine().set_searching(on);
}

/// Opens the system page where Bluetooth is switched on or allowed.
#[tauri::command]
pub fn open_bluetooth_settings(permission: bool) {
    open_with_system(match (cfg!(target_os = "macos"), permission) {
        (true, true) => "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth",
        (true, false) => "x-apple.systempreferences:com.apple.BluetoothSettings",
        _ => "ms-settings:bluetooth",
    });
}

#[tauri::command]
pub fn set_look(handle: AppHandle, app: State<'_, App>, place: Place, look: Look) {
    let look = look.checked();
    app.update(&handle, |s| match place {
        Place::Overlay => {
            // Otherwise two looks that happen to be equal would part here.
            s.looks.shared = Some(s.looks.shared());
            s.looks.overlay = look;
        }
        Place::Obs => s.looks.obs = look,
    });
    app.refresh_views();
}

/// Also picks up changes in the files of a theme that is being edited.
#[tauri::command]
pub fn list_themes(app: State<'_, App>) -> Vec<ThemeInfo> {
    app.refresh_views();
    app.themes.list()
}

#[tauri::command]
pub fn create_theme(app: State<'_, App>) -> Result<String, String> {
    let id = app.themes.create().map_err(|e| e.to_string())?;
    open_with_system(app.themes.dir().join(&id));
    Ok(id)
}

#[tauri::command]
pub fn open_themes(app: State<'_, App>) -> Result<(), String> {
    std::fs::create_dir_all(app.themes.dir()).map_err(|e| e.to_string())?;
    open_with_system(app.themes.dir());
    Ok(())
}

#[tauri::command]
pub fn copy_obs_link(handle: AppHandle, app: State<'_, App>) -> Result<(), String> {
    let port = app.subscribe_server().borrow().port;
    let port = port.ok_or("the page is not running")?;
    handle
        .clipboard()
        .write_text(format!("http://127.0.0.1:{port}/"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn change_port(app: State<'_, App>) {
    let current = app.subscribe_server().borrow().port;
    app.start_server(None, current);
}

/// Lets phones in the local network open the big screen.
#[tauri::command]
pub fn set_phone(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| {
        s.phone.on = on;
        if s.phone.key.is_empty() {
            s.phone.key = phone::new_key();
        }
    });
    app.apply_phone();
}

/// Makes a new link. The old one stops working everywhere.
#[tauri::command]
pub fn renew_phone_link(handle: AppHandle, app: State<'_, App>) {
    let busy = app.subscribe_phone().borrow().busy;
    app.update(&handle, |s| {
        s.phone.key = phone::new_key();
        if busy {
            s.phone.port = None;
        }
    });
    app.apply_phone();
}

#[tauri::command]
pub fn copy_phone_link(handle: AppHandle, app: State<'_, App>, index: usize) -> Result<(), String> {
    let status = app.subscribe_phone().borrow().clone();
    let link = status.links.get(index).ok_or("there is no link")?;
    handle
        .clipboard()
        .write_text(&link.url)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn show_overlay(handle: AppHandle, app: State<'_, App>, visible: bool) {
    app.show_overlay(&handle, visible);
}

#[tauri::command]
pub fn edit_overlay(handle: AppHandle, app: State<'_, App>, editing: bool) {
    app.set_editing(&handle, editing);
}

/// Follows the pointer until the button is released: moves the overlay or pulls its corner.
#[cfg(target_os = "macos")]
#[tauri::command]
pub fn grab_overlay(handle: AppHandle, app: State<'_, App>, corner: bool) {
    if app.editing() {
        overlay::follow_pointer(handle, corner);
    }
}

#[tauri::command]
pub fn resize_overlay(handle: AppHandle, app: State<'_, App>, width: f64, height: f64) {
    if app.editing() {
        overlay::resize(&handle, (width, height));
    }
}

/// Sends the overlay to a corner of the screen it is on. Also brings it back when it is lost.
#[tauri::command]
pub fn send_overlay(handle: AppHandle, app: State<'_, App>, corner: Corner) {
    app.arrange(&handle, |handle, next| {
        next.corner = Some(corner);
        next.position = overlay::corner_position(handle, corner, next.size);
    });
    app.show_overlay(&handle, true);
}

/// Changes the size and keeps the side of the screen the overlay stands at.
#[tauri::command]
pub fn scale_overlay(handle: AppHandle, app: State<'_, App>, width: f64) {
    let width = if width.is_finite() {
        width.clamp(MIN_SIZE.0, MAX_WIDTH)
    } else {
        DEFAULT_SIZE.0
    };
    app.arrange(&handle, |handle, next| {
        let size = (width, width * DEFAULT_SIZE.1 / DEFAULT_SIZE.0);
        next.position = overlay::scaled_position(handle, next, size);
        next.size = size;
    });
}

/// Makes OBS look like the overlay, or lets it have its own look.
#[tauri::command]
pub fn share_look(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.looks.share(on));
    app.refresh_views();
}

#[tauri::command]
pub fn set_max_hr(handle: AppHandle, app: State<'_, App>, max_hr: MaxHr) {
    app.engine().set_max_hr(max_hr.bpm());
    app.update(&handle, |s| s.max_hr = max_hr);
    app.apply_sources(false);
}

#[tauri::command]
pub fn set_recording(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.recorder().set_enabled(on);
    for recorder in app.others.lock().unwrap().values_mut() {
        recorder.set_enabled(on);
    }
    app.update(&handle, |s| s.record = on);
}

#[tauri::command]
pub fn set_effects(handle: AppHandle, app: State<'_, App>, effects: Effects) {
    app.update(&handle, |s| s.effects = effects.checked());
    app.step();
}

#[tauri::command]
pub fn start_challenge(app: State<'_, App>) {
    let rules = app.settings().effects.challenge;
    app.director().start(rules);
}

/// Ends the challenge, or takes the result of a finished one off the screen.
#[tauri::command]
pub fn stop_challenge(app: State<'_, App>) {
    app.director().stop();
}

#[tauri::command]
pub fn forget_score(app: State<'_, App>) {
    app.director().forget_score();
}

#[tauri::command]
pub fn set_workout(handle: AppHandle, app: State<'_, App>, plan: Plan) {
    app.update(&handle, |s| s.workout = plan.checked());
}

/// Also opens the big screen, unless a phone is already the screen.
#[tauri::command]
pub fn start_workout(handle: AppHandle, app: State<'_, App>) {
    app.workout().start(app.settings().workout, now_ms());
    if app.subscribe_phone().borrow().clients == 0 {
        big::open_soon(&handle);
    }
}

/// Pauses or goes on.
#[tauri::command]
pub fn pause_workout(app: State<'_, App>) {
    app.workout().pause(now_ms());
}

/// Ends the effort early, then the measuring after it, then takes the results away.
#[tauri::command]
pub fn finish_workout(app: State<'_, App>) {
    let events = app.workout().finish();
    app.keep_workout(&events);
}

#[tauri::command]
pub fn set_vrchat(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.links.vrchat = on);
    app.apply_links();
}

#[tauri::command]
pub fn set_discord(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.links.discord = on);
    app.apply_links();
}

/// Switching Twitch off also forgets the sign-in.
#[tauri::command]
pub fn set_twitch(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.links.twitch = on);
    app.apply_links();
    if !on {
        twitch::sign_out(&app.twitch_file());
        app.twitch.send_replace(TwitchStatus::Off);
    }
}

/// Opens the page where the user confirms the code.
#[tauri::command]
pub fn open_twitch(app: State<'_, App>) {
    if let TwitchStatus::Code { page, .. } = &*app.twitch.borrow() {
        if page.starts_with("https://www.twitch.tv/") {
            open_with_system(page);
        }
    }
}

#[tauri::command]
pub fn add_game(handle: AppHandle, app: State<'_, App>, program: String, name: String) {
    app.update(&handle, |s| s.add_game(&program, &name));
}

#[tauri::command]
pub fn remove_game(handle: AppHandle, app: State<'_, App>, program: String) {
    app.update(&handle, |s| s.remove_game(&program));
}

#[tauri::command]
pub fn set_lol_events(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.events.lol = on);
}

#[tauri::command]
pub fn set_roblox(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.events.roblox = on);
}

// The commands below read or write files, so they run outside the window thread.

#[tauri::command(async)]
pub fn set_geometry_dash(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.events.geometry_dash = on);
    let port = app.subscribe_server().borrow().port;
    if let Some(port) = port {
        app.connect_games(&handle, port);
    }
}

#[tauri::command(async)]
pub fn list_sessions(app: State<'_, App>) -> Vec<SessionInfo> {
    let history = app.history();
    history.list(app.max_bpm())
}

#[tauri::command(async)]
pub fn get_session(app: State<'_, App>, id: u64) -> Result<SessionDetails, String> {
    let history = app.history();
    history
        .details(id, app.max_bpm(), 600)
        .map_err(|e| e.to_string())
}

/// The session that is being recorded now.
#[tauri::command(async)]
pub fn live_session(app: State<'_, App>) -> Option<SessionDetails> {
    let history = app.history();
    history.live(app.max_bpm(), 600)
}

/// Closes the current session. The next heart rate starts a new one.
#[tauri::command(async)]
pub fn finish_session(app: State<'_, App>) {
    app.finish_sessions();
    app.runner().finish();
}

/// Keeps how far the user ran on a treadmill that does not tell it.
#[tauri::command(async)]
pub fn add_distance(app: State<'_, App>, id: u64, meters: f64) -> Result<(), String> {
    let added = app.recorder().add_distance(id, meters);
    added.map_err(|e| e.to_string())
}

/// Running programs the user can add as games.
#[tauri::command(async)]
pub fn list_programs(app: State<'_, App>) -> Vec<Program> {
    games::Watcher::default().programs(&app.settings().games)
}

/// Puts the file into the folder of the game, or removes it. Gives `false` if there is no game.
#[tauri::command(async)]
pub fn set_game_events(
    handle: AppHandle,
    app: State<'_, App>,
    game: ValveGame,
    on: bool,
) -> Result<bool, String> {
    if on && !game.installed() {
        return Ok(false);
    }
    let mut key = app.settings().events.key;
    if key.is_empty() {
        key = gsi::new_token();
    }
    let port = app.subscribe_server().borrow().port.unwrap_or_default();
    let result = game.connect(on, port, &key);
    // A game that was removed took the file with it.
    if on || game.installed() {
        result.map_err(|e| e.to_string())?;
    }
    app.update(&handle, |s| {
        s.events.key = key;
        *s.events.valve(game) = on;
    });
    Ok(true)
}

/// Saves the picture that the page has drawn. The body is the PNG file itself.
#[tauri::command(async)]
pub fn save_picture(handle: AppHandle, request: tauri::ipc::Request<'_>) -> Result<bool, String> {
    let tauri::ipc::InvokeBody::Raw(picture) = request.body() else {
        return Err("no picture".into());
    };
    let id = request.headers().get("session");
    let id = id.and_then(|id| id.to_str().ok()?.parse().ok());
    let name = format!(
        "HeartDeck {}.png",
        session::file_time(id.unwrap_or_default())
    );
    save_as(&handle, &name, "png", picture)
}

#[tauri::command(async)]
pub fn delete_session(app: State<'_, App>, id: u64) -> Result<(), String> {
    for recorder in app.others.lock().unwrap().values_mut() {
        recorder.forget(id);
    }
    app.recorder().delete(id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
pub fn delete_sessions(app: State<'_, App>) -> Result<(), String> {
    for recorder in app.others.lock().unwrap().values_mut() {
        recorder.forget_all();
    }
    app.recorder().delete_all().map_err(|e| e.to_string())
}

/// Asks where to save the table. Gives `false` if the user changed their mind.
#[tauri::command(async)]
pub fn export_session(
    handle: AppHandle,
    app: State<'_, App>,
    id: u64,
    russian: bool,
) -> Result<bool, String> {
    let history = app.history();
    let csv = history
        .csv(id, app.max_bpm(), russian)
        .map_err(|e| e.to_string())?;
    save_as(
        &handle,
        &format!("HeartDeck {}.csv", session::file_time(id)),
        "csv",
        csv.as_bytes(),
    )
}

/// Saves a file for Strava, Garmin Connect and others. Gives `false` if the user changed their mind.
#[tauri::command(async)]
pub fn export_fit(
    handle: AppHandle,
    app: State<'_, App>,
    id: u64,
    sport: Sport,
) -> Result<bool, String> {
    let history = app.history();
    let file = history
        .fit(id, app.max_bpm(), sport)
        .map_err(|e| e.to_string())?;
    let name = format!("HeartDeck {}.fit", session::file_time(id));
    save_as(&handle, &name, "fit", &file)
}

/// Stops the hotkeys while the user presses a new combination, so that it reaches the page.
#[tauri::command]
pub fn pause_hotkeys(handle: AppHandle, on: bool) {
    if on {
        hotkeys::pause(&handle);
    } else {
        hotkeys::apply(&handle);
    }
}

#[tauri::command]
pub fn set_hotkeys(handle: AppHandle, app: State<'_, App>, hotkeys: Hotkeys) {
    app.update(&handle, |s| s.hotkeys = hotkeys);
    crate::hotkeys::apply(&handle);
}

#[tauri::command]
pub fn set_language(handle: AppHandle, app: State<'_, App>, language: Option<Language>) {
    app.update(&handle, |s| s.language = language);
    app.language.send_replace(app.language());
}

/// The frame of the window is drawn by the system, so the system has to know too.
pub fn apply_appearance(handle: &AppHandle, appearance: Option<Appearance>) {
    handle.set_theme(appearance.map(|a| match a {
        Appearance::Light => Theme::Light,
        Appearance::Dark => Theme::Dark,
    }));
}

#[tauri::command]
pub fn set_appearance(handle: AppHandle, app: State<'_, App>, appearance: Option<Appearance>) {
    apply_appearance(&handle, appearance);
    app.update(&handle, |s| s.appearance = appearance);
}

#[tauri::command]
pub fn set_accent(handle: AppHandle, app: State<'_, App>, accent: Accent) {
    app.update(&handle, |s| s.accent = accent);
}

#[tauri::command]
pub fn set_close_to_tray(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.close_to_tray = on);
}

#[tauri::command]
pub fn set_onboarded(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.onboarded = on);
}

#[tauri::command(async)]
pub fn set_autostart(handle: AppHandle, app: State<'_, App>, on: bool) -> Result<(), String> {
    let launcher = handle.autolaunch();
    let result = if on {
        launcher.enable()
    } else {
        launcher.disable()
    };
    app.set_autostart(launcher.is_enabled().unwrap_or(false));
    app.announce(&handle);
    result.map_err(|e| {
        log::warn!("autostart was not changed: {e}");
        e.to_string()
    })
}

/// Pages the interface can open. A page cannot ask for an address of its own.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Link {
    Release,
    Problem,
    Themes,
    GeometryDash,
    Strava,
    Garmin,
    PhoneApp,
    Ant,
}

#[tauri::command]
pub fn open_link(app: State<'_, App>, link: Link) {
    let russian = app.language() == Language::Ru;
    let page = match link {
        Link::Strava => return open_with_system("https://www.strava.com/upload/select"),
        Link::Garmin => return open_with_system("https://connect.garmin.com/modern/import-data"),
        Link::Release => "releases/latest",
        Link::Problem => "issues/new/choose",
        Link::Themes => "blob/main/docs/themes.md",
        Link::PhoneApp if russian => "blob/main/docs/phone.ru.md",
        Link::PhoneApp => "blob/main/docs/phone.md",
        Link::Ant if russian => "blob/main/docs/ant.ru.md",
        Link::Ant => "blob/main/docs/ant.md",
        Link::GeometryDash => "tree/main/mods/geometry-dash#readme",
    };
    open_with_system(format!("{}/{page}", env!("CARGO_PKG_REPOSITORY")));
}

#[tauri::command]
pub fn set_check_updates(handle: AppHandle, app: State<'_, App>, on: bool) {
    app.update(&handle, |s| s.check_updates = on);
}

/// Errors of the pages end up in the same log as errors of the program.
#[tauri::command]
pub fn log_error(message: String) {
    log::error!("page: {}", message.chars().take(2000).collect::<String>());
}

#[tauri::command(async)]
pub fn save_log(handle: AppHandle, app: State<'_, App>) -> Result<bool, String> {
    save_as(
        &handle,
        "HeartDeck log.txt",
        "txt",
        logfile::collect(&app.config_dir).as_bytes(),
    )
}

fn save_as(
    handle: &AppHandle,
    name: &str,
    extension: &str,
    content: &[u8],
) -> Result<bool, String> {
    let dialog = handle.dialog().file().set_file_name(name);
    let Some(path) = dialog
        .add_filter(extension.to_uppercase(), &[extension])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = path.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, content).map_err(|e| e.to_string())?;
    Ok(true)
}
