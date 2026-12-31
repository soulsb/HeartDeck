"use strict";

const stage = new Stage(document.getElementById("stage"));
const caption = document.getElementById("caption");

// What happens around the pulse: alerts, the sound and the challenge. Sent by the program as `show`.

const sound = new HeartSound();
let effects = null;
/** "overlay" or "obs": the sound is chosen for each on its own. */
let place = "obs";
let audible = true;

const soundOn = (bpm) => effects !== null && audible && effects.sound[place] && bpm >= effects.sound_from;
stage.onBeat = (bpm) => (soundOn(bpm) ? sound.beat(effects.sound.volume) : sound.stop());

/** True once for every new event. An old one, seen for the first time after a restart, is not new. */
function isNew(flash, seen) {
  return Boolean(flash) && flash.id !== seen?.id && Date.now() - flash.at < 5000;
}

let alertTimer = null;
function onShow(next) {
  if (isNew(next.alert, effects?.alert)) {
    clearTimeout(alertTimer);
    document.body.classList.remove("alert");
    void document.body.offsetWidth;
    document.body.classList.add("alert");
    alertTimer = setTimeout(() => document.body.classList.remove("alert"), 4000);
  }
  effects = next;
  if (!effects.sound[place]) sound.stop();
  showChallenge(next.challenge);
}

/** Signs instead of words, because viewers may speak any language. */
function showChallenge(challenge) {
  const line = document.getElementById("challenge");
  line.hidden = !challenge;
  if (!challenge) return;
  const { phase, limit, left_s, penalty, won, lost } = challenge;
  const clock = `${Math.floor(left_s / 60)}:${String(left_s % 60).padStart(2, "0")}`;
  const now = {
    running: `${clock}  ♥ < ${limit}`,
    paused: `❚❚ ${clock}  ♥ < ${limit}`,
    won: `✓ ♥ < ${limit}`,
    lost: `✕ ${penalty || `♥ ≥ ${limit}`}`,
  }[phase];
  line.dataset.phase = phase;
  line.textContent = `${now}  ${won}:${lost}`;
}

/** The page opened in OBS or in a browser. Viewers see the pulse and nothing about the setup. */
function inBrowser() {
  navigator.serviceWorker?.register("offline.js").catch(() => {});
  const connect = () => {
    const socket = new WebSocket(`ws://${location.host}/ws?look=1`);
    socket.onmessage = ({ data }) => {
      const update = JSON.parse(data);
      if (update.type === "look") stage.setView(update);
      if (update.type === "show") onShow(update);
      if (update.type !== "heart") return;
      document.body.classList.remove("offline");
      stage.show(update);
    };
    // Also fires when the connection could not be made, so this never gives up.
    socket.onclose = () => {
      document.body.classList.add("offline");
      stage.show(null);
      sound.stop();
      setTimeout(connect, 1000);
    };
  };
  document.body.classList.add("offline");
  connect();
}

/** Inside the HeartDeck window above the game. */
async function inWindow() {
  const { core, event, window: windows } = window.__TAURI__;
  await loadScript("../i18n.js");

  place = "overlay";
  let editing = false;
  let status = "idle";
  let rest = null;
  let restTimer = null;
  let drawn = "";
  const refresh = () => {
    const words = editing ? t("drag") : status !== "connected" ? t(`status.${status}`) : restTimer ? t("rest") : "";
    if (drawn === `${editing} ${words}`) return;
    drawn = `${editing} ${words}`;
    document.body.classList.toggle("editing", editing);
    document.getElementById("grip").hidden = !editing;
    document.getElementById("done").hidden = !editing;
    caption.textContent = words;
  };
  const onHeart = (state) => {
    status = state.status;
    stage.show(state);
    if (state.bpm === null) sound.stop();
    refresh();
  };
  const onEffects = (show) => {
    if (isNew(show.rest, rest)) {
      clearTimeout(restTimer);
      restTimer = setTimeout(() => {
        restTimer = null;
        refresh();
      }, 20000);
    }
    rest = show.rest;
    onShow(show);
    refresh();
  };
  sound.onBlocked = () => core.invoke("log_error", { message: "the sound is blocked" });
  const onApp = (app) => {
    useLanguage(app.language);
    editing = app.overlay_editing;
    audible = app.overlay_visible;
    refresh();
  };
  const listen = (name, action) => event.listen(name, ({ payload }) => action(payload), { target: "overlay" });
  await listen("heart", onHeart);
  await listen("app", onApp);
  await listen("views", (views) => stage.setView(views.overlay));
  await listen("show", onEffects);
  const catchUp = async () => {
    const now = await core.invoke("snapshot");
    stage.setView(now.views.overlay);
    // The program sends nothing to a hidden window, so the last pulse would beat there forever.
    onHeart(now.overlay_visible ? now.heart : { ...now.heart, bpm: null });
    onApp(now);
    onEffects(now.show);
  };
  await listen("awake", catchUp);
  await catchUp();

  // Not "click" and not "pointerdown": after a system drag the page has missed the release, and the
  // next press would only repair that.
  document.getElementById("done").addEventListener("mousedown", () => core.invoke("edit_overlay", { editing: false }));

  const mac = navigator.platform.startsWith("Mac");
  document.body.addEventListener("pointerdown", (e) => {
    if (!editing || e.button !== 0) return;
    if (e.target.id === "done") return;
    const corner = e.target.id === "grip";
    // On macOS the program follows the pointer itself, see `follow_pointer`.
    if (mac) core.invoke("grab_overlay", { corner });
    else if (!corner) windows.getCurrentWindow().startDragging();
  });

  // Frameless windows have no system resize that works the same everywhere.
  const grip = document.getElementById("grip");
  let from = null;
  grip.addEventListener("pointerdown", (e) => {
    if (mac) return;
    grip.setPointerCapture(e.pointerId);
    from = { x: e.screenX, y: e.screenY, width: innerWidth, height: innerHeight };
  });
  grip.addEventListener("pointermove", (e) => {
    if (!from) return;
    core.invoke("resize_overlay", {
      width: from.width + e.screenX - from.x,
      height: from.height + e.screenY - from.y,
    });
  });
  const release = () => (from = null);
  grip.addEventListener("pointerup", release);
  grip.addEventListener("pointercancel", release);
}

function loadScript(src) {
  return new Promise((resolve, reject) => {
    const script = document.createElement("script");
    script.src = src;
    script.onload = resolve;
    script.onerror = reject;
    document.head.append(script);
  });
}

if (window.__TAURI__) inWindow();
else inBrowser();
