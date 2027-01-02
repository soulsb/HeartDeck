"use strict";

// The pulse on the whole screen: in a window of HeartDeck and on a phone in the same network.

const $ = (id) => document.getElementById(id);
/** Longer than the pause between two messages of the program, see `REPEAT` in phone.rs. */
const SILENCE_MS = 8000;

/** `null` means that there is no connection to the program. */
function show(state) {
  if (crowd) return;
  const bpm = state?.bpm ?? null;
  const live = bpm !== null;
  if (running) return showRunPulse(state, live);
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

// Several people at once

/** While there are several, they have the whole screen. */
let crowd = false;
let crowdKey = "";
function showPeople(people) {
  if (crowd !== people.length > 0) {
    crowd = !crowd;
    document.body.classList.toggle("crowd", crowd);
    $("people").hidden = !crowd;
    if (crowd) {
      $("live").hidden = $("quiet").hidden = true;
      delete document.body.dataset.zone;
    }
  }
  if (!crowd) return;
  const key = JSON.stringify(people.map(({ name, color }) => [name, color]));
  if (key !== crowdKey) {
    crowdKey = key;
    $("people").dataset.count = people.length;
    $("people").replaceChildren(...people.map(personTile));
  }
  for (const [i, tile] of [...$("people").children].entries()) {
    const { bpm, zone, percent } = people[i];
    const [, number, effort] = tile.children;
    const texts = [bpm ?? "–", bpm === null ? t("people.no_pulse") : `${zone} · ${t(`zone.${zone}`)} ${percent}%`];
    for (const [j, node] of [number, effort].entries()) if (node.textContent !== String(texts[j])) node.textContent = texts[j];
    if (bpm === null) delete tile.dataset.zone;
    else tile.dataset.zone = zone;
  }
}
function personTile(person, i) {
  const tile = document.createElement("li");
  const name = document.createElement("h2");
  name.textContent = personName(person, i);
  name.style.background = PEOPLE_COLORS[person.color];
  tile.append(name, document.createElement("strong"), document.createElement("p"));
  return tile;
}

// A run on a treadmill

let running = false;
let track = null;
/** The last kilometer that was celebrated. `null` right after connecting, as with the signals. */
let cheered = null;
function showRun(run) {
  const on = Boolean(run) && !crowd;
  if (running !== on) {
    running = on;
    document.body.classList.toggle("running", on);
    $("run").hidden = !on;
    if (on) {
      $("live").hidden = $("quiet").hidden = true;
      delete document.body.dataset.zone;
      track ??= createTrack($("oval"));
    } else track?.stop();
  }
  if (!run) {
    cheered = cheered === null ? null : 0;
    return;
  }
  const { number, seconds, change } = run.kilometer;
  if (cheered !== null && number > cheered) cheer(number, seconds, change, run.sound);
  cheered = number;
  if (!on) return;
  track.move(run.meters, run.moving ? run.speed : 0);
  setText("run-km", km(run.meters));
  setText("run-lap", t(run.speed === null ? "run.lost" : run.moving ? "run.lap" : "run.pause").replace("{n}", Math.floor(run.meters / LAP_M) + 1));
  // Standing, the pace of the whole run says more.
  setText("run-pace-name", t(run.moving ? "run.pace" : "run.average"));
  setText("run-pace", paceText(run.moving ? run.pace : run.average));
  setText("run-time", runTime(run.seconds));
  setText("run-speed", run.speed === null ? "–" : oneDigit.format(run.speed));
  setText("run-incline", run.incline === null ? "–" : `${oneDigit.format(run.incline)}%`);
  $("run-numbers").classList.toggle("hilly", Boolean(run.incline) || run.climb > 0);
}
function showRunPulse(state, live) {
  setText("run-bpm", live ? state.bpm : "–");
  setText("run-zone", live ? `${state.zone} · ${t(`zone.${state.zone}`)}` : t(state ? `status.${state.status}` : "big.offline"));
  const zone = live ? String(state.zone) : "";
  if ($("run").dataset.zone !== zone) $("run").dataset.zone = zone;
}
let cheerEnd = null;
function cheer(number, seconds, change, sound) {
  if (sound) playSignal("kilometer");
  const box = $("cheer");
  const [far, time, better] = box.querySelectorAll("strong, p");
  far.textContent = `${number} ${t("run.km")}`;
  time.textContent = paceText(seconds);
  better.textContent = change === null ? "" : change === 0 ? t("run.same") : t(change < 0 ? "run.faster" : "run.slower").replace("{n}", Math.abs(change));
  box.hidden = false;
  clearTimeout(cheerEnd);
  cheerEnd = setTimeout(() => (box.hidden = true), 4500);
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  for (const old of box.querySelectorAll("i")) old.remove();
  box.animate([{ clipPath: "circle(0% at 50% 50%)", easing: "ease-out" }, { clipPath: "circle(75% at 50% 50%)", offset: 0.1, easing: "linear" }, { clipPath: "circle(75% at 50% 50%)", offset: 0.92, easing: "ease-in" }, { clipPath: "circle(0% at 50% 50%)" }], { duration: 4500, easing: "linear" });
  far.animate([{ transform: "scale(0.3)" }, { transform: "scale(1.12)", offset: 0.6 }, { transform: "scale(1)" }], { duration: 700, easing: "ease-out" });
  for (let n = 0; n < 28; n++) {
    const spark = document.createElement("i");
    const [turn, far] = [(n / 28) * 2 * Math.PI, 30 + (n % 4) * 9];
    box.append(spark);
    const to = `translate(${Math.cos(turn) * far}vmax, ${Math.sin(turn) * far}vmax) scale(0.2)`;
    spark.animate([{ transform: "translate(0, 0) scale(1)", opacity: 1 }, { transform: to, opacity: 0 }], { duration: 1500, delay: 250, easing: "cubic-bezier(0.1, 0.7, 0.3, 1)", fill: "both" });
  }
}

// Interval training

/** The number of the latest signal. `null` right after connecting: what was missed is not played. */
let heard = null;
function showWorkout(workout) {
  $("workout").hidden = !workout;
  document.body.classList.toggle("working", Boolean(workout));
  const target = workout && workout.phase !== "done" ? workout.target - 1 : -1;
  for (const [i, node] of [...$("zones").children].entries()) node.classList.toggle("target", i === target);
  if (!workout) return;
  const { phase, paused, round, rounds, left_s, cue, fall, signal } = workout;
  const counted = ["work", "rest"].includes(phase) && rounds > 1;
  const name = t(paused ? "workout.pause" : `workout.phase.${phase}`);
  setText("part", counted ? `${name} ${t("workout.of").replace("{n}", round).replace("{m}", rounds)}` : name);
  const done = phase === "done";
  const change = fall && signed(fall.to - fall.from);
  setText("left", done ? (change ?? "") : `${Math.floor(left_s / 60)}:${String(left_s % 60).padStart(2, "0")}`);
  setText(
    "advice",
    cue ? t(`workout.cue.${cue}`) : done ? (change ? t("workout.fall_label") : "") : change && phase === "rest" ? t("workout.fall").replace("{n}", change) : "",
  );
  $("workout").dataset.cue = cue ?? "";
  if (heard !== null && signal.id !== heard) {
    if (workout.sound) playSignal(signal.kind);
    if (signal.kind !== "tick") flash();
  }
  heard = signal.id;
}
function flash() {
  $("workout").getAnimations().forEach((a) => a.cancel());
  $("workout").animate([{ background: "#fff" }, { background: "#fff", offset: 0.4 }, {}], 900);
}
function setText(id, text) {
  if ($(id).textContent !== String(text)) $(id).textContent = text;
}

/** On a phone, a tablet or a TV. */
function inBrowser() {
  let loud = false;
  const onPhone = (workout, run) => {
    loud = (Boolean(workout?.sound) && workout.phase !== "done") || Boolean(run?.sound);
    if (!workout) heard = 0;
    showWorkout(workout);
  };
  const offline = () => {
    showPeople([]);
    showRun(null);
    show(null);
    showWorkout(null);
    heard = cheered = null;
  };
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
      offline();
      timer = setTimeout(connect, 1000);
    };
    timer = setTimeout(lost, SILENCE_MS);
    mine.onmessage = ({ data }) => {
      if (socket !== mine) return;
      clearTimeout(timer);
      timer = setTimeout(lost, SILENCE_MS);
      const state = JSON.parse(data);
      useLanguage(state.language);
      showPeople(state.people);
      if (!state.run) cheered = 0;
      showRun(state.run);
      show(state);
      onPhone(state.workout, state.run);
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
    offline();
    connect();
    lockScreen().then(showTap);
  });

  const showTap = () => ($("tap").hidden = isAwake() && (!loud || canSignal()));
  addEventListener("click", async () => {
    // Not possible on an iPhone; there the page can be added to the home screen instead.
    if (!document.fullscreenElement) document.documentElement.requestFullscreen?.().catch(() => {});
    unlockSignals();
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
  let heart = null;
  let run = null;
  await listen("heart", (next) => show((heart = next)));
  const onPeople = (people) => {
    showPeople(people);
    showRun(run);
    if (heart) show(heart);
  };
  await listen("people", onPeople);
  const onWorkout = (workout) => {
    // The first signal of a workout that starts while the window is open has to be heard.
    if (!workout) heard = 0;
    showWorkout(workout);
  };
  await listen("workout", onWorkout);
  const onRun = (next) => {
    const changed = Boolean(run) !== Boolean(next);
    run = next;
    if (!run) cheered = 0;
    showRun(run);
    if (changed && heart) show(heart);
  };
  await listen("run", onRun);
  await listen("app", (app) => useLanguage(app.language));
  const now = await core.invoke("snapshot");
  useLanguage(now.language);
  heart = now.heart;
  onPeople(now.people);
  onRun(now.run);
  onWorkout(now.workout);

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
    if (e.key === " " && !e.repeat) core.invoke("pause_workout");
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
