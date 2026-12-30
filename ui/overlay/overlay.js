"use strict";

const pulse = document.getElementById("pulse");
const heart = document.getElementById("heart");
const number = document.getElementById("bpm");
const caption = document.getElementById("caption");

let bpm = null;
let beatTimer = null;

function show(state) {
  bpm = state?.bpm ?? null;
  number.textContent = bpm ?? "––";
  pulse.classList.toggle("empty", bpm === null);
  if (bpm !== null && beatTimer === null) beat();
}

// One short animation per beat and nothing in between: the page is idle most of the time.
function beat() {
  if (bpm === null) {
    beatTimer = null;
    return;
  }
  const period = 60000 / bpm;
  heart.animate(
    [{ transform: "scale(1)" }, { transform: "scale(1.16)", offset: 0.25 }, { transform: "scale(1)" }],
    { duration: Math.min(280, period * 0.7), easing: "ease-out" },
  );
  beatTimer = setTimeout(beat, period);
}

if (window.__TAURI__) inWindow();
else inBrowser();

/** The page opened in OBS or in a browser. Viewers see the pulse and nothing about the setup. */
function inBrowser() {
  navigator.serviceWorker?.register("offline.js").catch(() => {});
  const connect = () => {
    const socket = new WebSocket(`ws://${location.host}/ws`);
    socket.onmessage = ({ data }) => {
      const update = JSON.parse(data);
      if (update.type !== "heart") return;
      document.body.classList.remove("offline");
      show(update);
    };
    // Also fires when the connection could not be made, so this never gives up.
    socket.onclose = () => {
      document.body.classList.add("offline");
      show(null);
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

  let editing = false;
  let status = "idle";
  const refresh = () => {
    document.body.classList.toggle("editing", editing);
    document.getElementById("grip").hidden = !editing;
    caption.textContent = editing ? t("drag") : status === "connected" ? "" : t(`status.${status}`);
  };
  const onHeart = (state) => {
    status = state.status;
    show(state);
    refresh();
  };
  const onApp = (app) => {
    editing = app.overlay_editing;
    refresh();
  };
  await event.listen("heart", ({ payload }) => onHeart(payload));
  await event.listen("app", ({ payload }) => onApp(payload));
  const now = await core.invoke("snapshot");
  onHeart(now.heart);
  onApp(now);

  document.body.addEventListener("pointerdown", (e) => {
    if (!editing || e.button !== 0 || e.target.id === "grip") return;
    const overlay = windows.getCurrentWindow();
    if (navigator.platform.startsWith("Mac")) dragByHand(e, overlay);
    else overlay.startDragging();
  });

  // macOS continues a system drag from the latest event of the program. By the time the request
  // gets there, that may be some other event, and the window jumps.
  async function dragByHand(down, overlay) {
    const page = document.body;
    page.setPointerCapture(down.pointerId);
    const ended = new AbortController();
    let start = null;
    const move = (e) => {
      if (!start) return;
      core.invoke("move_overlay", { x: start.x + e.screenX - down.screenX, y: start.y + e.screenY - down.screenY });
    };
    page.addEventListener("pointermove", move, { signal: ended.signal });
    for (const end of ["pointerup", "pointercancel"]) {
      page.addEventListener(end, () => ended.abort(), { signal: ended.signal });
    }
    start = (await overlay.outerPosition()).toLogical(await overlay.scaleFactor());
  }

  // The system does not resize frameless windows the same way on Windows and macOS,
  // so the corner is handled here.
  const grip = document.getElementById("grip");
  let from = null;
  grip.addEventListener("pointerdown", (e) => {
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
