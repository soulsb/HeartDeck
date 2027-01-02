"use strict";

// The session that is going on now, on the "Now" page under the heart rate. Without one the page is
// only about the heart rate and the sensors.

let session = null;
let sensorsOpen = false;
let nowTimer = null;
let windowShown = true;
/** Which session is on the chart, and when it was drawn. */
let chartOf = null;
let chartAt = 0;

/** Called when the tab is opened or left, the window is shown or closed, and after changes in the program. */
function followNow() {
  const open = !$("pulse").hidden || levelOpen?.live;
  const on = windowShown && open && app?.record && app.source?.kind === "bluetooth";
  if (!on) {
    nowTimer = clearInterval(nowTimer) ?? null;
    if (app && open) setSession(null);
  } else if (nowTimer === null) {
    nowTimer = setInterval(askNow, 1000);
    askNow();
  }
}
async function askNow() {
  const next = await invoke("live_session");
  // The answer may come after the page was left.
  if (nowTimer !== null) setSession(next);
}
function setSession(next) {
  const changed = (session === null) !== (next === null);
  session = next;
  if (changed) showPulse();
  if (session) showNow();
  if (levelOpen?.live) updateLevel(session);
}

/** With a session the sensors take one row, and their list is a page of its own. */
function layoutNow() {
  // The first steps are about the sensor.
  const going = session !== null && app.onboarded;
  if (!going) sensorsOpen = false;
  const device = openDevice !== null;
  $("pulse").classList.toggle("going", going);
  $("hero").hidden = device || sensorsOpen;
  $("lists").hidden = device;
  $("now").hidden = !going || device || sensorsOpen;
  $("now-game").hidden = !going || !app.game;
  $("sensors-back").hidden = !sensorsOpen;
  $("sensors-open").hidden = !going;
  $("now-end").hidden = $("now").hidden;
  if (!going) return;
  if (!sensorsOpen) $("devices-title").hidden = $("devices").hidden = $("found").hidden = true;
  else $("home-overlay").hidden = true;
  const used = app.devices.find((d) => d.id === usedId());
  $("sensors-icon").firstElementChild.setAttribute("href", `#i-${used ? iconOf(kindOf(used)) : "heart"}`);
  $("sensors-name").textContent = used ? nameOf(used) : "";
  $("sensors-state").textContent = used ? stateOf(used) : "";
}
function openSensors(open) {
  sensorsOpen = open;
  if (!open) {
    openVia(false);
    invoke("search_sensors", { on: false });
  }
  showPulse();
  $("content").scrollTop = 0;
}
$("sensors-open").addEventListener("click", () => openSensors(true));
$("sensors-back").addEventListener("click", () => openSensors(false));

const cell = ([name, value]) => make("div", {}, make("dt", { textContent: name }), make("dd", { textContent: value }));
const showNumbers = onceFor((numbers) => $("now-numbers").replaceChildren(...numbers.map(cell)));

function showNow() {
  const { stats, games, marks, plays, levels, playing } = session;
  const parts = plays.filter(([, , name]) => name === app.game);
  const played = parts.reduce((sum, [from, to]) => sum + to - from, 0);
  $("now-name").textContent = app.game ?? "";
  $("now-played").textContent = played < 60_000 ? t("now.just") : t("now.played").replace("{t}", minutes(played));

  const level = playing && levels[playing.level];
  showLevel(playing, level);
  showOthers(levels.filter((other) => other !== level), Boolean(playing));

  const count = (kind) => marks.filter(([at, k]) => k === kind && parts.some(([from, to]) => from <= at && at <= to)).length;
  const [kills, deaths] = [count("kill"), count("death")];
  const game = games.find(({ name }) => name === app.game)?.stats ?? stats;
  const fight = !playing && kills + deaths > 0;
  $("now-summary").classList.toggle("first", fight);
  showNumbers(
    fight
      ? [[t("now.kills"), kills], [t("now.deaths"), deaths], [t("stats.average"), game.average], [t("stats.max"), game.max]]
      : [[t("stats.average"), stats.average], [t("stats.max"), stats.max], [t("stats.min"), stats.min], [t("stats.time"), minutes(stats.measured_ms)]],
  );
  $("finish").hidden = stats.duration_ms < 30_000;
  showLegend($("now-legend"), marks);
  // Somebody who reads the chart must not lose the place.
  if ($("now-chart").querySelector(".tip:not([hidden])")) return;
  // One second is not visible on the chart, and WebKit does not give all memory of a redraw back.
  if (chartOf === session.id && Date.now() - chartAt < 5000) return;
  chartOf = session.id;
  chartAt = Date.now();
  drawChart($("now-chart"), session);
}

const showLevel = onceFor((playing, level) => {
  const box = $("now-level");
  box.hidden = !playing;
  if (!playing) return;
  const note = playing.practice ? t("now.practice") : t("now.attempt").replace("{n}", number.format(level.attempts));
  const rows = [make("div", { className: "level-name" }, make("h2", { textContent: levelName(playing) }), make("span", { textContent: note }))];
  const best = level?.best ?? null;
  if (best !== null) rows.push(levelWay(playing.percent ?? 0, best, level.completed));
  if (level) {
    rows.push(make("dl", { className: "numbers" }, ...levelNumbers(level).map(cell)));
    const more = make("button", { className: "item more", textContent: t("now.all_tries") });
    more.addEventListener("click", () => openLevel(session, level.key, true));
    box.replaceChildren(make("div", { className: "inside" }, ...rows), more);
  } else box.replaceChildren(make("div", { className: "inside" }, ...rows));
});
function levelNumbers({ deaths, parts }) {
  const numbers = [[t("now.lost"), number.format(deaths)]];
  if (parts.length > 2) {
    const peak = peakOf(parts);
    numbers.push([t("now.hottest"), `${peak.from}–${peak.from + PART}%`], [t("now.hottest_bpm"), peak.bpm]);
  }
  return numbers;
}
/** How far this attempt has come, and the best one of the session. */
function levelWay(percent, best, completed) {
  const label = (text, at) => {
    const node = make("span", { textContent: text });
    // Near the edges the words would leave the card.
    node.style.left = `${Math.min(92, Math.max(8, at))}%`;
    return node;
  };
  const now = t("now.percent").replace("{n}", percent);
  const top = completed ? t("level.done") : t("level.best").replace("{n}", best);
  const bar = make("i");
  bar.style.width = `${percent}%`;
  const mark = make("b");
  mark.style.left = `${best}%`;
  const way = make("div", { className: "way", role: "img" }, make("div", { className: "track" }, bar, mark), label(now, percent));
  way.ariaLabel = `${now}, ${top}`;
  const upper = label(top, best);
  upper.className = "best";
  way.prepend(upper);
  return way;
}

const showOthers = onceFor((levels, playing) => {
  $("now-others").hidden = levels.length === 0;
  $("now-others-title").textContent = t(playing ? "now.others" : "now.levels");
  $("now-others-list").replaceChildren(
    ...levels.map((level) => levelRow(level, () => openLevel(session, level.key, true))),
  );
});

new ResizeObserver(() => session && !$("now").hidden && drawChart($("now-chart"), session)).observe($("now-chart"));

twice($("finish"), "now.finish", async () => {
  await invoke("finish_session");
  session = null;
  stats.chosen = null;
  openTab("stats");
});
