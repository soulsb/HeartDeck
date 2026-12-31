"use strict";

// The pulse on the whole screen: in a window of HeartDeck and on a phone in the same network.

const $ = (id) => document.getElementById(id);
/** Longer than the pause between two messages of the program, see `REPEAT` in phone.rs. */
const SILENCE_MS = 8000;

/** `null` means that there is no connection to the program. */
function show(state) {
  const bpm = state?.bpm ?? null;
  const live = bpm !== null;
  $("live").hidden = !live;
  $("quiet").hidden = live;
  if (live) {
    setText("bpm", bpm);
    setText("zone", t(`zone.${state.zone}`));
    setText("percent", `${state.percent}%`);
    // Not through a CSS variable: WebKit on macOS keeps some memory for every change of one.
    const speed = `${60 / bpm}s`;
    if ($("heart").style.animationDuration !== speed) $("heart").style.animationDuration = speed;
  } else {
    setText("status", t(state ? `status.${state.status}` : "big.offline"));
    // The other hints tell to press buttons that are not here.
    const helpful = ["no_contact", "reconnecting", "not_found", "bluetooth_off"].includes(state?.status);
    setText("hint", state ? (helpful ? t(`hint.${state.status}`) : "") : `${t("big.offline_hint")} ${t("big.new_link")}`);
  }
  const zone = live ? String(state.zone) : undefined;
  if (document.body.dataset.zone === zone) return;
  if (live) document.body.dataset.zone = zone;
  else delete document.body.dataset.zone;
  for (const [i, node] of [...$("zones").children].entries()) node.classList.toggle("now", String(i + 1) === zone);
}
function setText(id, text) {
  if ($(id).textContent !== String(text)) $(id).textContent = text;
}

/** On a phone, a tablet or a TV. */
function inBrowser() {
  const url = `ws://${location.host}${location.pathname}ws`;
  let socket = null;
  let timer = null;
  const connect = () => {
    clearTimeout(timer);
    const mine = (socket = new WebSocket(url));
    // A phone that has left the network is not told so. An old pulse must not stay on the screen.
    const lost = () => {
      if (socket !== mine) return;
      socket = null;
      mine.close();
      show(null);
      timer = setTimeout(connect, 1000);
    };
    timer = setTimeout(lost, SILENCE_MS);
    mine.onmessage = ({ data }) => {
      if (socket !== mine) return;
      clearTimeout(timer);
      timer = setTimeout(lost, SILENCE_MS);
      const state = JSON.parse(data);
      useLanguage(state.language);
      show(state);
    };
    mine.onclose = lost;
  };
  connect();
  // In the background the phone stops timers and often the connection, so start afresh.
  addEventListener("visibilitychange", () => {
    if (document.hidden) return;
    const old = socket;
    socket = null;
    old?.close();
    show(null);
    connect();
    lockScreen().then(showTap);
  });

  const showTap = () => ($("tap").hidden = isAwake());
  addEventListener("click", async () => {
    // Not possible on an iPhone; there the page can be added to the home screen instead.
    if (!document.fullscreenElement) document.documentElement.requestFullscreen?.().catch(() => {});
    await stayAwake();
    showTap();
  });
  // Another app with sound may stop the video.
  setInterval(showTap, 2000);
  lockScreen().then(showTap);
}

/** In a window of HeartDeck. */
async function inWindow() {
  const { core, event } = window.__TAURI__;
  addEventListener("error", (e) => core.invoke("log_error", { message: `${e.message} ${e.filename}:${e.lineno}` }));
  const listen = (name, action) => event.listen(name, ({ payload }) => action(payload), { target: "big" });
  await listen("heart", show);
  await listen("app", (app) => useLanguage(app.language));
  const now = await core.invoke("snapshot");
  useLanguage(now.language);
  show(now.heart);

  // On macOS the program does this itself, see big.rs.
  if (navigator.platform.startsWith("Win")) {
    const stay = async () => {
      if (!document.hidden && !(await lockScreen())) core.invoke("log_error", { message: "the screen may go dark" });
    };
    addEventListener("visibilitychange", stay);
    stay();
  }
  addEventListener("keydown", (e) => {
    if (e.key === "Escape") core.invoke("close_big");
    if (e.key === "f" || e.key === "F11") core.invoke("resize_big");
  });
  addEventListener("dblclick", () => core.invoke("resize_big"));
}

let still = null;
addEventListener("pointermove", () => {
  document.body.classList.remove("still");
  clearTimeout(still);
  still = setTimeout(() => document.body.classList.add("still"), 2000);
});

show(null);
if (window.__TAURI__) inWindow();
else inBrowser();
