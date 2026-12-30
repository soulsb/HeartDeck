"use strict";

const { core, event } = window.__TAURI__;
const $ = (id) => document.getElementById(id);
const invoke = core.invoke;

const tabs = [...document.querySelectorAll("#tabs [role=tab]")];
function openTab(id) {
  for (const tab of tabs) {
    const chosen = tab.getAttribute("aria-controls") === id;
    tab.ariaSelected = String(chosen);
    tab.tabIndex = chosen ? 0 : -1;
    $(tab.getAttribute("aria-controls")).hidden = !chosen;
  }
  showStats(id === "stats");
}
for (const [i, tab] of tabs.entries()) {
  tab.addEventListener("click", () => openTab(tab.getAttribute("aria-controls")));
  tab.addEventListener("keydown", (e) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    const next = tabs[(i + step + tabs.length) % tabs.length];
    next.focus();
    next.click();
  });
}
const MAC = navigator.platform.startsWith("Mac");
$("hotkey").textContent = MAC ? "⌃ Control + ⌥ Option + H" : "Ctrl + Alt + H";

const scenarios = ["tour", "rest", "load", "spike", "dropout"].map((scenario) => {
  const button = document.createElement("button");
  button.textContent = t(`scenario.${scenario}`);
  button.addEventListener("click", () => invoke("set_source", { source: { kind: "simulator", scenario } }));
  $("scenarios").append(button);
  return { scenario, button };
});

function onHeart(state) {
  previewHeart(state);
  $("bpm").textContent = state.bpm ?? "––";
  $("status").textContent = [t(`status.${state.status}`), state.device].filter(Boolean).join(" · ");
  $("hint").textContent = t(`hint.${state.status}`);
  const blocked = ["bluetooth_off", "no_permission"].includes(state.status) ? state.status : null;
  $("system-settings").hidden = !blocked;
  $("system-settings").dataset.permission = String(blocked === "no_permission");
  $("battery").hidden = state.battery === null;
  $("battery").textContent = `${t("battery")}: ${state.battery}%`;
}

let search = { active: false, problem: null, devices: [] };
function onSearch(next) {
  search = next;
  $("search").textContent = t(search.active ? "sensor_stop" : "sensor_find");
  const note = search.problem
    ? `${t(`status.${search.problem}`)}. ${t(`hint.${search.problem}`)}`
    : search.active && t(search.devices.length ? "sensor_looking" : "sensor_none");
  $("search-note").hidden = !note;
  $("search-note").textContent = note || "";
  showSensors();
}

// Rebuilt only when the content changes, so a click never lands on a button that is being replaced.
let shownSensors = "";
function showSensors() {
  const chosen = app?.source?.kind === "bluetooth" ? app.source : null;
  const list = search.devices.map(({ id, name }) => ({ id, name: name ?? `${t("sensor_unnamed")} ${id.slice(-5)}` }));
  if (chosen && !list.some((d) => d.id === chosen.id)) list.unshift(chosen);
  const key = JSON.stringify([list, chosen?.id]);
  if (key === shownSensors) return;
  shownSensors = key;
  $("sensors").replaceChildren(
    ...list.map(({ id, name }) => {
      const row = document.createElement("li");
      const label = document.createElement("span");
      label.className = "name";
      label.textContent = name;
      row.append(label);
      if (id === chosen?.id) {
        const mark = document.createElement("span");
        mark.className = "quiet";
        mark.textContent = t("sensor_chosen");
        row.append(mark);
      } else {
        const button = document.createElement("button");
        button.textContent = t("sensor_connect");
        button.addEventListener("click", () => {
          invoke("set_source", { source: { kind: "bluetooth", id, name } });
          invoke("search_sensors", { on: false });
        });
        row.append(button);
      }
      return row;
    }),
  );
}

let app = null;
function onApp(next) {
  app = next;
  for (const { scenario, button } of scenarios) {
    button.ariaPressed = String(app.source?.kind === "simulator" && app.source.scenario === scenario);
  }
  showSensors();
  $("turn-off").hidden = app.source === null;
  $("overlay-show").checked = app.overlay_visible;
  $("overlay-edit").textContent = t(app.overlay_editing ? "overlay_done" : "overlay_edit");
  $("overlay-edit").ariaPressed = String(app.overlay_editing);
  $("hotkey-text").textContent = t(app.hotkey_failed ? "overlay_hotkey_failed" : "overlay_hotkey");
  $("version").textContent = app.version;
  onOptions(app);
}

/** A field that is being typed into is left alone. */
function setField(input, value) {
  if (input !== document.activeElement) input.value = value;
}
const maxBy = [...document.querySelectorAll("[name=max-by]")];
function onOptions({ max_hr, max_bpm, record }) {
  for (const radio of maxBy) radio.checked = radio.value === max_hr.by;
  $("age").disabled = max_hr.by !== "age";
  $("own-max").disabled = max_hr.by !== "own";
  setField($("age"), max_hr.age ?? ($("age").value || 30));
  setField($("own-max"), max_hr.bpm ?? ($("own-max").value || max_bpm));
  $("max-hr").textContent = `${t("options.max")} ${max_bpm} ${t("bpm")}`;
  $("record").checked = record;
}
function saveMaxHr() {
  const by = maxBy.find((radio) => radio.checked).value;
  const input = $(by === "age" ? "age" : "own-max");
  // A half-typed number is not a setting yet.
  if (!input.checkValidity() || !input.value) return;
  const value = Math.round(Number(input.value));
  invoke("set_max_hr", { maxHr: by === "age" ? { by, age: value } : { by, bpm: value } });
}
for (const input of [...maxBy, $("age"), $("own-max")]) input.addEventListener("input", saveMaxHr);
$("record").addEventListener("change", (e) => invoke("set_recording", { on: e.target.checked }));

function onServer(server) {
  $("obs-link").textContent = server.port ? `http://127.0.0.1:${server.port}/` : "…";
  $("obs-status").textContent = server.busy
    ? t("obs_busy")
    : [t("obs_ready"), server.clients && `${t("obs_clients")} ${server.clients}`].filter(Boolean).join(". ");
  $("obs-port").hidden = !server.busy;
}

const copyLabel = (key) => ($("obs-copy").textContent = t(key));
copyLabel("obs_copy");
$("obs-copy").addEventListener("click", async () => {
  await invoke("copy_obs_link");
  copyLabel("obs_copied");
  setTimeout(copyLabel, 1500, "obs_copy");
});
$("obs-port").addEventListener("click", () => invoke("change_port"));

$("search").addEventListener("click", () => invoke("search_sensors", { on: !search.active }));
$("system-settings").addEventListener("click", (e) =>
  invoke("open_bluetooth_settings", { permission: e.target.dataset.permission === "true" }),
);
$("turn-off").addEventListener("click", () => invoke("set_source", { source: null }));
$("overlay-show").addEventListener("change", (e) => invoke("show_overlay", { visible: e.target.checked }));
$("overlay-edit").addEventListener("click", () => invoke("edit_overlay", { editing: !app.overlay_editing }));
$("overlay-reset").addEventListener("click", () => invoke("reset_overlay"));

// Later than this file, because the statistics are in the next one.
addEventListener("DOMContentLoaded", async () => {
  openTab("sensor");
  await event.listen("heart", ({ payload }) => onHeart(payload));
  await event.listen("app", ({ payload }) => onApp(payload));
  await event.listen("search", ({ payload }) => onSearch(payload));
  await event.listen("server", ({ payload }) => onServer(payload));
  await event.listen("views", ({ payload }) => onViews(payload));
  const now = await invoke("snapshot");
  onApp(now);
  onViews(now.views);
  onHeart(now.heart);
  onSearch(now.search);
  onServer(now.server);
  await loadThemes();
});
