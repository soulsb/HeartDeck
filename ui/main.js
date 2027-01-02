"use strict";

// The window itself, the "Now" page with the heart rate and the sensors, and the "Stream" page.

const { core, event } = window.__TAURI__;
const invoke = core.invoke;

addEventListener("error", (e) => invoke("log_error", { message: `${e.message} ${e.filename}:${e.lineno}` }));
addEventListener("unhandledrejection", (e) => invoke("log_error", { message: String(e.reason) }));

/** For the many small things that are only rebuilt when they change. */
function onceFor(draw) {
  let last = null;
  return (...values) => {
    const key = JSON.stringify(values);
    if (key === last) return;
    last = key;
    draw(...values);
  };
}

const tabs = [...document.querySelectorAll("#tabs [role=tab]")];
const pageOf = (tab) => tab.getAttribute("aria-controls");
function openTab(id) {
  closeLevel();
  // Survives the redraw after a change of the language.
  sessionStorage.setItem("tab", id);
  for (const tab of tabs) {
    const chosen = pageOf(tab) === id;
    tab.ariaSelected = String(chosen);
    tab.tabIndex = chosen ? 0 : -1;
    $(pageOf(tab)).hidden = !chosen;
  }
  $("content").scrollTop = 0;
  showDevice(null);
  showStats(id === "stats");
  sensorsOpen = false;
  followNow();
  showPulse();
  previewHeart();
  showMini();
}
for (const [i, tab] of tabs.entries()) {
  // Read out also when a narrow window hides the words.
  tab.title = tab.textContent;
  tab.addEventListener("click", () => openTab(pageOf(tab)));
  tab.addEventListener("keydown", (e) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = tabs[(i + step + tabs.length) % tabs.length];
    next.focus();
    next.click();
  });
}
$("mini").addEventListener("click", () => openTab("pulse"));

let app = null;
let heart = { status: "idle", bpm: null, battery: null, device: null };
let search = { active: false, problem: null, devices: [] };

// Sensors

function guessKind(name) {
  if (/watch|forerunner|fenix|venu|vivo|epix|amazfit|band \d|galaxy|suunto|часы/i.test(name)) return "watch";
  if (/oh1|verity|rhythm|scosche|armband|hw\d|tickr fit/i.test(name)) return "armband";
  if (/polar h\d|hrm|tickr|strap|h\d{2,}|h6|garmin|magene|coospo|heart ?rate|ant\+/i.test(name)) return "strap";
  return "other";
}
/** Comes through the HeartDeck app on a phone, see `PHONE` in radios.rs. */
const viaPhone = (id) => Boolean(id?.startsWith("phone:"));
const kindOf = ({ id, name, kind }) => kind ?? (viaPhone(id) && guessKind(name) !== "watch" ? "phone" : guessKind(name));
const iconOf = (kind) => ({ other: "heart", phone: "mobile" })[kind] ?? kind;
const nameOf = (device) => device.alias || device.name;
/** The name the user gave to a sensor that calls itself `name`. */
const ownName = (name) => nameOf(app?.devices.find((d) => d.name === name) ?? { name });
const usedId = () => (app?.source?.kind === "bluetooth" ? app.source.id : null);

function icon(kind) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS("http://www.w3.org/2000/svg", "use");
  use.setAttribute("href", `#i-${iconOf(kind)}`);
  svg.append(use);
  return svg;
}
function connect({ id, name }) {
  invoke("set_source", { source: { kind: "bluetooth", id, name } });
  invoke("search_sensors", { on: false });
}
/** The state of a sensor that is shown next to the main one. */
const friendState = (id) => friends.find((friend) => friend.id === id)?.heart;
const stateOf = (device) =>
  device.id !== usedId()
    ? t(friendState(device.id) ? `status.${friendState(device.id).status}` : "sensor_off")
    : [t(`status.${heart.status}`), heart.battery !== null && `${heart.battery}%`].filter(Boolean).join(" · ");

const listKnown = onceFor((devices, used) => {
  $("known").replaceChildren(
    ...devices.map((device) => {
      const note = make("small");
      note.dataset.device = device.id;
      const use = make("button", { className: "use" }, icon(kindOf(device)), make("span", { className: "label" }, nameOf(device), note));
      use.addEventListener("click", () => (device.id === used ? showDevice(device.id) : connect(device)));
      const label = `${t("sensor_about")}: ${nameOf(device)}`;
      const about = make("button", { className: "about", ariaLabel: label, title: t("sensor_about") }, make("i", { textContent: "i" }));
      about.addEventListener("click", () => showDevice(device.id));
      return make("li", { className: device.id === used || device.together ? "on" : "" }, use, about);
    }),
  );
});
// Rebuilt only when the content changes, so a click never lands on a button that is being replaced.
const listFound = onceFor((found, used) => {
  $("sensors").replaceChildren(
    ...found.map(({ id, name, kind }) => {
      const title = name ?? `${t(kind === "treadmill" ? "run.treadmill" : "sensor_unnamed")} ${id.slice(-5)}`;
      const button = make("button", { textContent: t("sensor_connect") });
      const treadmill = kind === "treadmill";
      button.addEventListener("click", () => (treadmill ? connectTreadmill : connect)({ id, name: title }));
      const row = make("li", {}, icon(treadmill ? "treadmill" : kindOf({ id, name: title })), make("span", { className: "label", textContent: title }), button);
      if (used && !treadmill) {
        // The first choice stays with the user, the next sensors are often of somebody else.
        const add = make("button", { textContent: t("people.add") });
        add.addEventListener("click", () => {
          invoke("add_friend", { id, name: title });
          invoke("search_sensors", { on: false });
        });
        button.before(add);
      }
      return row;
    }),
  );
});

/** Everything about the heart rate on the "Now" page follows from the program, the sensor and the search. */
function showPulse() {
  if (!app) return;
  const { source, devices } = app;
  const live = heart.bpm !== null;
  const fresh = source === null && devices.length === 0;
  const demo = source?.kind === "simulator";
  // Without a chosen sensor the search is all there is to report about.
  // A receiver is a second way next to Bluetooth, so its trouble is told only in the list.
  const problem = search.problem === "receiver_blocked" ? null : search.problem;
  const status = (source === null && problem) || heart.status;

  $("pulse").classList.toggle("live", live);
  $("reading").hidden = !live;
  showRate();
  // While there is a heart rate, the only other thing worth saying is where it comes from.
  $("status").textContent = live
    ? demo ? t("demo") : ownName(source?.name ?? "")
    : search.active && source === null ? t("status.searching") : t(`status.${status}`);
  $("hint").textContent = live
    ? ""
    : status === "idle"
      ? search.active ? t("hint.searching") : t(fresh ? "hint.idle" : "hint.known")
      : viaPhone(usedId()) && ["searching", "not_found", "reconnecting"].includes(status)
        ? t("hint.phone")
        : t(source === null && status === "bluetooth_off" ? "hint.bluetooth_search" : `hint.${status}`);
  const blocked = ["bluetooth_off", "no_permission"].includes(status) ? status : null;
  $("system-settings").hidden = !blocked;
  $("system-settings").dataset.permission = String(blocked === "no_permission");

  $("receiver-help").hidden = status !== "receiver_blocked";

  $("start").hidden = !fresh || search.active;
  $("search").classList.toggle("primary", !blocked);
  if (live && viaOpen && viaPhone(usedId())) openVia(false);
  $("found").hidden = !search.active && !viaOpen && (!search.problem || source === null);
  $("devices-title").hidden = devices.length === 0;
  $("devices").hidden = fresh;
  $("home-overlay").hidden = fresh;
  $("add").hidden = search.active;
  $("demo").hidden = !demo;
  if (demo) $("scenario").value = source.scenario;

  listKnown(devices, usedId());
  for (const note of $("known").querySelectorAll("small")) note.textContent = stateOf({ id: note.dataset.device });

  const found = search.devices.filter(({ id }) => !devices.some((d) => d.id === id) && id !== app.treadmill?.id);
  listFound(found, usedId());
  const note = search.problem
    ? `${t(`status.${search.problem}`)}. ${t(`hint.${search.problem}`)}`
    : found.length ? "" : t("sensor_none");
  $("search-note").hidden = !note;
  $("search-help").hidden = search.problem !== "receiver_blocked";
  if ($("search-note").textContent !== note) $("search-note").textContent = note;
  $("found").querySelector(".spinner").hidden = !search.active;
  $("search-stop").hidden = !search.active && !viaOpen;
  layoutNow();
  showPeople();
  showTreadmill();
  updateDevice();
}
function showRate() {
  $("bpm").textContent = heart.bpm ?? "";
  $("bpm-zone").textContent = heart.zone ? `${t("stats.zone")} ${heart.zone}` : "";
  // Not through a CSS variable: WebKit on macOS keeps some memory for every change of one.
  $("hero-heart").style.animationDuration = heart.bpm === null ? "" : `${60 / heart.bpm}s`;
  showMini();
}
function showMini() {
  $("mini").hidden = heart.bpm === null || !$("pulse").hidden;
  $("mini-bpm").textContent = heart.bpm ?? "";
}

// The page of one sensor

let openDevice = null;
const device = () => app?.devices.find((d) => d.id === openDevice);
function showDevice(id) {
  openDevice = id;
  $("device").hidden = id === null;
  if (id === null) return showPulse();
  layoutNow();
  showPeople();
  showTreadmill();
  $("device-alias").value = device().alias;
  $("device-alias").placeholder = device().name;
  $("content").scrollTop = 0;
  updateDevice();
}
function updateDevice() {
  if (openDevice === null) return;
  const now = device();
  if (!now) return showDevice(null);
  const used = now.id === usedId();
  const kind = kindOf(now);
  $("device-icon").firstElementChild.setAttribute("href", `#i-${iconOf(kind)}`);
  $("device-title").textContent = nameOf(now);
  $("device-status").textContent = used ? t(`status.${heart.status}`) : stateOf(now);
  $("device-kind").value = kind;
  $("device-battery-row").hidden = !used || heart.battery === null;
  $("device-battery").textContent = `${heart.battery}%`;
  showShare(now, used);
  $("device-tip").textContent = t(`tip.${kind}`);
  $("device-connect").textContent = t(used ? "device.disconnect" : "device.connect");
  $("device-connect").classList.toggle("primary", !used);
}
function describe(change) {
  const { id, alias, kind } = { ...device(), ...change };
  invoke("describe_device", { id, alias, kind });
}
const share = (change) => {
  const { id, together, color, age } = Object.assign(device(), change);
  invoke("share_device", { id, together, color, age });
};
const showShare = (now, used) => {
  const others = friends.length > 0;
  $("device-people").hidden = used && !others;
  $("device-together-row").hidden = used;
  $("device-together").checked = now.together;
  const waits = now.together && !used && others && !friendState(now.id) && app.source?.kind !== "simulator";
  $("device-together-note").textContent = t(waits ? "people.limit" : "people.on_note");
  $("device-color-row").hidden = !used && !now.together;
  for (const [i, button] of [...$("device-colors").children].entries()) button.ariaChecked = String(i === now.color);
  $("device-age-row").hidden = used || !now.together;
  setField($("device-age"), now.age ?? "");
};
$("device-colors").append(
  ...PEOPLE_COLORS.map((color, i) => {
    const button = make("button", { role: "radio", ariaLabel: t("people.colors")[i], title: t("people.colors")[i] });
    button.style.background = color;
    button.addEventListener("click", () => share({ color: i }));
    return button;
  }),
);
$("device-together").addEventListener("change", (e) => share({ together: e.target.checked }));
$("device-age").addEventListener("change", ({ target }) => {
  if (target.checkValidity()) share({ age: target.value ? Math.round(Number(target.value)) : null });
});
$("device-back").addEventListener("click", () => showDevice(null));
$("device-alias").addEventListener("input", (e) => describe({ alias: e.target.value }));
$("device-alias").addEventListener("keydown", (e) => e.key === "Enter" && e.target.blur());
$("device-kind").addEventListener("change", (e) => describe({ kind: e.target.value }));
$("device-connect").addEventListener("click", () => {
  if (openDevice === usedId()) invoke("set_source", { source: null });
  else connect(device());
});
twice($("device-forget"), "device.forget", () => invoke("forget_device", { id: openDevice }));

// Buttons of the page

const find = () => invoke("search_sensors", { on: true });
$("search").addEventListener("click", find);
$("add").addEventListener("click", find);
$("search-stop").addEventListener("click", () => {
  openVia(false);
  invoke("search_sensors", { on: false });
  showPulse();
});
$("system-settings").addEventListener("click", (e) =>
  invoke("open_bluetooth_settings", { permission: e.target.dataset.permission === "true" }),
);
const simulate = (scenario) => invoke("set_source", { source: { kind: "simulator", scenario } });
$("scenario").append(...["tour", "rest", "load", "spike", "dropout", "friends", "run"].map((s) => new Option(t(`scenario.${s}`), s)));
$("scenario").ariaLabel = t("demo_scenario");
$("scenario").addEventListener("change", (e) => simulate(e.target.value));
$("demo-on").addEventListener("click", () => simulate("tour"));
$("demo-off").addEventListener("click", () => invoke("set_source", { source: null }));

// The window above the game

const overlaySwitches = [...document.querySelectorAll(".overlay-show")];
for (const input of overlaySwitches) {
  input.addEventListener("change", () => invoke("show_overlay", { visible: input.checked }));
}
$("overlay-edit").addEventListener("click", () => invoke("edit_overlay", { editing: !app.overlay_editing }));
const corners = [...document.querySelectorAll("[data-corner]")];
for (const button of corners) {
  const { corner } = button.dataset;
  button.ariaLabel = button.title = t(`corner.${corner}`);
  button.addEventListener("click", () => invoke("send_overlay", { corner }));
}

function onHeart(state) {
  const before = heart;
  heart = state;
  previewHeart(state);
  // Comes every second. Usually only the number is new, and often not even that.
  const same = ["status", "device", "battery"].every((key) => before[key] === state[key]);
  if (!same || (before.bpm === null) !== (state.bpm === null)) showPulse();
  else if (before.bpm !== state.bpm) showRate();
}
let friends = [];
let people = [];
function onFriends(next) {
  const before = friends;
  friends = next;
  const state = (list) => JSON.stringify(list.map(({ id, heart }) => [id, heart.status]));
  if (state(before) !== state(friends)) showPulse();
}
/** Everybody at once, under the heart rate of the user. */
function onPeople(next) {
  people = next;
  showPeople();
}
function showPeople() {
  $("people").hidden = people.length === 0 || openDevice !== null || sensorsOpen || !app?.onboarded;
  if ($("people").hidden) return;
  listPeople(people.map(({ name, color }) => ({ name, color })));
  for (const [i, row] of [...$("people-list").children].entries()) {
    const { bpm, zone, status } = people[i];
    const [note, value] = [row.querySelector("small"), row.querySelector("b")];
    const text = bpm === null ? t(`status.${status}`) : `${t(`zone.${zone}`)}, ${t("stats.zone").toLowerCase()} ${zone}`;
    if (note.textContent !== text) note.textContent = text;
    if (value.textContent !== String(bpm ?? "–")) value.textContent = bpm ?? "–";
  }
}
const listPeople = onceFor((list) =>
  $("people-list").replaceChildren(
    ...list.map((person, i) => {
      const dot = make("i", { className: "dot" });
      dot.style.background = PEOPLE_COLORS[person.color];
      return make("li", { className: "item" }, dot, make("span", { className: "label" }, personName(person, i), make("small")), make("b"));
    }),
  ),
);
function onSearch(next) {
  search = next;
  showPulse();
}
function onApp(next) {
  app = next;
  useLanguage(app.language);
  for (const input of overlaySwitches) input.checked = app.overlay_visible;
  $("overlay-edit").textContent = t(app.overlay_editing ? "overlay_done" : "overlay_edit");
  $("overlay-edit").classList.toggle("primary", app.overlay_editing);
  for (const button of corners) button.ariaPressed = String(button.dataset.corner === app.overlay_corner);
  lookEditors[0].setWidth(app.overlay_width);
  $("look-shared").checked = app.look_shared;
  $("obs-look").hidden = app.look_shared;
  $("version").textContent = app.version;
  followNow();
  showPulse();
  if (session) showNow();
  onOptions(app);
  onExtras(app);
  onPlan(app);
  $("phone-on").checked = app.phone.on;
}

// Stream

function onServer(server) {
  $("obs-link").textContent = server.port ? `http://127.0.0.1:${server.port}/` : "…";
  $("obs-status").textContent = t(server.busy ? "obs.busy" : server.clients ? "obs.connected" : "obs.waiting");
  $("obs-status").dataset.on = String(!server.busy && server.clients > 0);
  $("obs-port-row").hidden = !server.busy;
}
const copyLabel = (key) => ($("obs-copy").textContent = t(key));
copyLabel("obs.copy_button");
$("obs-copy").addEventListener("click", async () => {
  await invoke("copy_obs_link");
  copyLabel("obs.copied");
  setTimeout(copyLabel, 1500, "obs.copy_button");
});
$("obs-port").addEventListener("click", () => invoke("change_port"));
$("look-shared").addEventListener("change", async (e) => {
  await invoke("share_look", { on: e.target.checked });
  previewHeart();
});

// Later than this file, because the statistics are in the next one.
addEventListener("DOMContentLoaded", async () => {
  const saved = sessionStorage.getItem("tab");
  openTab(tabs.some((tab) => pageOf(tab) === saved) ? saved : "pulse");
  const listen = (name, action) => event.listen(name, ({ payload }) => action(payload), { target: "main" });
  await listen("heart", onHeart);
  await listen("app", onApp);
  await listen("search", onSearch);
  await listen("show", (show) => onChallenge(show.challenge));
  await listen("workout", onWorkout);
  await listen("people", onPeople);
  await listen("belt", onBelt);
  await listen("run", onRun);
  await listen("members", onFriends);
  await listen("server", onServer);
  await listen("phone", onPhone);
  await listen("views", onViews);
  const catchUp = async () => {
    const now = await invoke("snapshot");
    onApp(now);
    onViews(now.views);
    onHeart(now.heart);
    onSearch(now.search);
    onServer(now.server);
    onWorkout(now.workout);
    onFriends(now.members);
    onPeople(now.people);
    onBelt(now.belt);
    onRun(now.run);
    onPhone(now.phone);
  };
  // The program sends nothing while the window is closed.
  await listen("awake", (shown) => {
    windowShown = shown;
    followNow();
    if (shown) catchUp();
  });
  await catchUp();
  await loadThemes();
});
