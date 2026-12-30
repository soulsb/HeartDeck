"use strict";

const { core, event } = window.__TAURI__;
const $ = (id) => document.getElementById(id);
const invoke = core.invoke;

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
  $("bpm").textContent = state.bpm ?? "––";
  $("status").textContent = [t(`status.${state.status}`), state.device].filter(Boolean).join(" · ");
  $("hint").textContent = t(`hint.${state.status}`);
  $("battery").hidden = state.battery === null;
  $("battery").textContent = `${t("battery")}: ${state.battery}%`;
}

let app = null;
function onApp(next) {
  app = next;
  for (const { scenario, button } of scenarios) {
    button.ariaPressed = String(app.source?.kind === "simulator" && app.source.scenario === scenario);
  }
  $("turn-off").hidden = app.source === null;
  $("overlay-show").checked = app.overlay_visible;
  $("overlay-edit").textContent = t(app.overlay_editing ? "overlay_done" : "overlay_edit");
  $("overlay-edit").ariaPressed = String(app.overlay_editing);
  $("hotkey-text").textContent = t(app.hotkey_failed ? "overlay_hotkey_failed" : "overlay_hotkey");
  $("version").textContent = app.version;
}

$("turn-off").addEventListener("click", () => invoke("set_source", { source: null }));
$("overlay-show").addEventListener("change", (e) => invoke("show_overlay", { visible: e.target.checked }));
$("overlay-edit").addEventListener("click", () => invoke("edit_overlay", { editing: !app.overlay_editing }));
$("overlay-reset").addEventListener("click", () => invoke("reset_overlay"));

(async () => {
  await event.listen("heart", ({ payload }) => onHeart(payload));
  await event.listen("app", ({ payload }) => onApp(payload));
  const now = await invoke("snapshot");
  onApp(now);
  onHeart(now.heart);
})();
