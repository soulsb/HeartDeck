"use strict";

const stage = new Stage(document.getElementById("stage"));
const caption = document.getElementById("caption");

if (window.__TAURI__) inWindow();
else inBrowser();

/** The page opened in OBS or in a browser. Viewers see the pulse and nothing about the setup. */
function inBrowser() {
  navigator.serviceWorker?.register("offline.js").catch(() => {});
  const connect = () => {
    const socket = new WebSocket(`ws://${location.host}/ws?look=1`);
    socket.onmessage = ({ data }) => {
      const update = JSON.parse(data);
      if (update.type === "look") stage.setView(update);
      if (update.type !== "heart") return;
      document.body.classList.remove("offline");
      stage.show(update);
    };
    // Also fires when the connection could not be made, so this never gives up.
    socket.onclose = () => {
      document.body.classList.add("offline");
      stage.show(null);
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
    document.getElementById("done").hidden = !editing;
    caption.textContent = editing ? t("drag") : status === "connected" ? "" : t(`status.${status}`);
  };
  const onHeart = (state) => {
    status = state.status;
    stage.show(state);
    refresh();
  };
  const onApp = (app) => {
    useLanguage(app.language);
    editing = app.overlay_editing;
    refresh();
  };
  await event.listen("heart", ({ payload }) => onHeart(payload));
  await event.listen("app", ({ payload }) => onApp(payload));
  await event.listen("views", ({ payload }) => stage.setView(payload.overlay));
  const now = await core.invoke("snapshot");
  stage.setView(now.views.overlay);
  onHeart(now.heart);
  onApp(now);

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
