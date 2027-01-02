"use strict";

// The "History" page: history of sessions, one of them in detail.

// The session that is still going on is on the "Now" page.
const stats = { list: [], going: false, chosen: null, game: null, timer: null };
const SVG = "http://www.w3.org/2000/svg";

function draw(tag, attributes = {}) {
  const node = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  return node;
}

const number = new Intl.NumberFormat(LANG);
const startTime = new Intl.DateTimeFormat(LANG, { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
const timeOfDay = new Intl.DateTimeFormat(LANG, { hour: "2-digit", minute: "2-digit" });
const pad = (n) => String(n).padStart(2, "0");

/** 65 000 → "1:05", 3 900 000 → "1:05:00" */
function clock(ms) {
  const s = Math.floor(ms / 1000);
  const [h, m] = [Math.floor(s / 3600), Math.floor(s / 60) % 60];
  return h ? `${h}:${pad(m)}:${pad(s % 60)}` : `${m}:${pad(s % 60)}`;
}
/** 65 000 → "1 min 5 s" */
function duration(ms) {
  const s = Math.round(ms / 1000);
  const [h, m] = [Math.floor(s / 3600), Math.floor(s / 60) % 60];
  if (h) return `${h} ${t("stats.h")} ${m} ${t("stats.m")}`;
  return m ? `${m} ${t("stats.m")} ${s % 60} ${t("stats.s")}` : `${s} ${t("stats.s")}`;
}

/** 3 900 000 → "1 h 5 min" */
function minutes(ms) {
  const m = Math.floor(ms / 60_000);
  return m < 60 ? `${m} ${t("stats.m")}` : `${Math.floor(m / 60)} ${t("stats.h")} ${m % 60} ${t("stats.m")}`;
}

/** Called when the tab is opened or left, and after every change of the settings. */
function showStats(visible) {
  clearInterval(stats.timer);
  if (!visible) return;
  refreshStats();
  stats.timer = setInterval(() => stats.going && refreshStats(), 5000);
}

async function refreshStats() {
  const all = await invoke("list_sessions");
  stats.list = all.filter((s) => !s.live);
  stats.going = all.length > stats.list.length;
  $("no-sessions-note").textContent = t(stats.going ? "stats.empty_going" : "stats.empty_note");
  if (!stats.list.some((s) => s.id === stats.chosen)) stats.chosen = stats.list[0]?.id ?? null;
  $("no-sessions").hidden = stats.list.length > 0;
  $("history").hidden = stats.list.length === 0;
  listSessions();
  const session = stats.chosen === null ? null : await invoke("get_session", { id: stats.chosen }).catch(() => null);
  $("session").hidden = !session;
  if (session) showSession(session);
}

/** Whose session it is: the name the user gave to the sensor. */
function sensorOf({ sensor, device }) {
  const known = app?.devices.find((d) => d.id === sensor);
  return known ? nameOf(known) : device && ownName(device);
}

let shownSessions = "";
function listSessions() {
  const games = [...new Set(stats.list.flatMap((s) => s.games.map((g) => g.name)))];
  if (!games.includes(stats.game)) stats.game = null;
  const key = JSON.stringify([stats.list, stats.chosen, stats.game, app?.devices]);
  if (key === shownSessions) return;
  shownSessions = key;
  showRecords(stats.list);
  listGameChips(games);
  // With a game chosen, a session shows only the part spent in it.
  const partOf = (session) => (stats.game ? session.games.find((g) => g.name === stats.game)?.stats : session.stats);
  const list = stats.list.filter(partOf);
  showGameTiles(list.map(partOf));
  $("sessions").replaceChildren(
    ...list.map((session) => {
      const { average, duration_ms, measured_ms } = partOf(session);
      const names = stats.game ? "" : session.games.map((g) => g.name).join(", ");
      const button = make(
        "button",
        { ariaPressed: String(session.id === stats.chosen) },
        make(
          "span",
          { className: "label" },
          startTime.format(session.id),
          make("small", {
            textContent: [duration(stats.game ? measured_ms : duration_ms), session.run && !stats.game && far(session.run.meters), names || sensorOf(session)]
              .filter(Boolean)
              .join(" · "),
          }),
        ),
        make("b", {}, `${average} `, make("small", { textContent: t("bpm") })),
      );
      button.addEventListener("click", () => {
        stats.chosen = session.id;
        refreshStats();
        $("content").scrollTop = 0;
      });
      return make("li", {}, button);
    }),
  );
}

function listGameChips(games) {
  $("by-game").hidden = games.length === 0;
  $("by-game").replaceChildren(
    ...[null, ...games].map((game) => {
      const button = make("button", { textContent: game ?? t("games.all"), ariaPressed: String(game === stats.game) });
      button.addEventListener("click", () => {
        stats.game = game;
        listSessions();
      });
      return button;
    }),
  );
}
/** One game over all sessions. The average counts every minute the same. */
function showGameTiles(parts) {
  $("game-tiles").hidden = !stats.game;
  if (!stats.game) return;
  const time = parts.reduce((sum, p) => sum + p.measured_ms, 0);
  const average = parts.reduce((sum, p) => sum + p.average * p.measured_ms, 0) / Math.max(1, time);
  $("game-average").textContent = Math.round(average);
  $("game-max").textContent = Math.max(...parts.map((p) => p.max));
  $("game-min").textContent = Math.min(...parts.map((p) => p.min));
  $("game-time").textContent = duration(time);
}

const MARKS = ["kill", "death", "round", "tilt", "complete"];
/** Different shapes, so that they can be told apart without colors. */
function drawMark(kind, x, y) {
  const d = {
    kill: `M${x - 3.5} ${y}a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0Z`,
    death: `M${x - 3.5} ${y - 3.5}l7 7m0-7l-7 7`,
    round: `M${x} ${y - 5}v10`,
    tilt: `M${x} ${y - 4.5}l4.5 8h-9Z`,
    complete: `M${x - 4.5} ${y}l3.5 3.5 6-7`,
  }[kind];
  return draw("path", { d, class: `mark ${kind}` });
}
function showLegend(box, marks) {
  box.replaceChildren(
    ...MARKS.map((kind) => [kind, marks.filter(([, k]) => k === kind).length])
      .filter(([, count]) => count)
      .map(([kind, count]) => {
        const sign = draw("svg", { width: 14, height: 14, viewBox: "0 0 14 14" });
        sign.append(drawMark(kind, 7, 7));
        return make("span", {}, sign, `${t(`mark.${kind}`)}: ${count}`);
      }),
  );
}

let shown = null;
function showSession(session) {
  if (session.id !== shown?.id) $("picture").hidden = $("fit").hidden = $("distance").hidden = true;
  shown = session;
  $("session-games").textContent = session.games.map((g) => `${g.name} · ${duration(g.stats.measured_ms)}`).join(", ");
  showLegend($("legend"), session.marks);
  const { min, average, max, measured_ms, zones_ms } = session.stats;
  $("session-title").textContent = startTime.format(session.id);
  for (const [id, value] of Object.entries({ min, average, max })) $(`stat-${id}`).textContent = value;
  $("stat-time").textContent = duration(measured_ms);

  const total = Math.max(1, measured_ms);
  $("zones").replaceChildren(
    ...zones_ms.map((ms, i) => {
      const from = session.borders[i];
      const to = session.borders[i + 1] - 1;
      const range = i === 0 ? `< ${to + 1}` : i === 4 ? `≥ ${from}` : `${from}–${to}`;
      const bar = make("i", { className: "bar" });
      bar.style.width = `${(ms / total) * 100}%`;
      bar.style.background = `var(--zone-${i + 1})`;
      return make(
        "li",
        {},
        make("span", { textContent: t(`zone.${i + 1}`) }),
        make("span", { className: "range", textContent: range }),
        make("span", { className: "track" }, bar),
        make("span", { className: "value", textContent: ms ? duration(ms) : "–" }),
      );
    }),
  );
  drawChart($("chart"), session);
  showRunOf(session);
  showLevels(session.levels ?? []);
  showEfforts(session.efforts ?? []);
}

// Levels of Geometry Dash

const PART = 5;
const peakOf = (parts) => parts.reduce((a, b) => (b.bpm > a.bpm ? b : a));
const levelName = (level) => level.name || t("level.unnamed");
/** "Attempts: 18 · completed" */
const levelAbout = ({ attempts, best, completed }) =>
  [t("level.attempts").replace("{n}", number.format(attempts)), completed ? t("level.done") : best !== null && t("level.best").replace("{n}", best)]
    .filter(Boolean)
    .join(" · ");
/** A row that opens the page of the level. */
function levelRow(level, open) {
  const button = make(
    "button",
    { className: "item more" },
    make("span", { className: "label", textContent: levelName(level) }),
    make("span", { className: "quiet", textContent: levelAbout(level) }),
  );
  button.addEventListener("click", open);
  return make("li", {}, button);
}
const showLevels = onceFor((levels) => {
  $("levels").hidden = levels.length === 0;
  $("levels-list").replaceChildren(...levels.map((level) => levelRow(level, () => openLevel(shown, level.key, false))));
});

/** One column for every five percent. They do not start at zero, so the numbers are written out. */
function levelChart(parts, peak) {
  const values = parts.map((p) => p.bpm);
  const low = Math.min(...values);
  const room = Math.max(10, peak.bpm - low);
  const columns = [];
  for (let from = 0; from < 100; from += PART) {
    const part = parts.find((p) => p.from === from);
    const column = make("span", { className: "column" });
    if (part) {
      const bar = make("i", { className: part === peak ? "peak" : "" });
      bar.style.height = `${20 + ((part.bpm - low) / room) * 80}%`;
      const deaths = part.deaths ? `, ${t("level.deaths").replace("{n}", part.deaths)}` : "";
      column.append(bar);
      column.title = `${from}–${from + PART}%: ${part.bpm} ${t("bpm")}${deaths}`;
    }
    columns.push(column);
  }
  const chart = make("div", { className: "columns", role: "img" }, ...columns);
  chart.ariaLabel = `${t("level.chart")}: ${columns.map((c) => c.title).filter(Boolean).join("; ")}`;
  const marks = [0, 25, 50, 75, 100].map((percent) => make("span", { textContent: `${percent}%` }));
  return make("div", { className: "level-chart" }, chart, make("div", { className: "percents", ariaHidden: "true" }, ...marks));
}

/** Step that gives a handful of round labels. */
const roundStep = (span, count, steps) => steps.find((step) => span / step <= count) ?? steps.at(-1);
const TIME_STEPS = [10, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400, 28800].map((s) => s * 1000);

function drawChart(box, { segments, borders, marks, stats: { min, average, max, duration_ms } }) {
  const width = box.clientWidth;
  if (!width) return;
  const [height, left, right, top, bottom] = [220, 34, 52, 8, 22];
  const step = roundStep(max - min + 10, 5, [10, 20, 40]);
  const low = Math.floor((min - 4) / step) * step;
  const high = Math.ceil((max + 4) / step) * step;
  const span = Math.max(duration_ms, 1000);
  const x = (ms) => left + (ms / span) * (width - left - right);
  const y = (bpm) => top + ((high - bpm) / (high - low)) * (height - top - bottom);

  const svg = draw("svg", { width, height, viewBox: `0 0 ${width} ${height}`, role: "img" });
  svg.setAttribute("aria-label", `${t("stats.chart")}: ${min} / ${average} / ${max}`);
  const text = (at, down, content, anchor) => {
    const node = draw("text", { x: at, y: down, "text-anchor": anchor });
    node.textContent = content;
    svg.append(node);
  };

  for (const [i, border] of borders.entries()) {
    const [from, to] = [Math.max(low, border), Math.min(high, borders[i + 1] ?? high)];
    if (to <= from) continue;
    const band = draw("rect", { x: left, y: y(to), width: width - left - right, height: y(from) - y(to) });
    band.style.fill = `var(--zone-${i + 1})`;
    band.setAttribute("class", "band");
    svg.append(band);
  }
  for (let bpm = low; bpm <= high; bpm += step) {
    svg.append(draw("line", { x1: left, x2: width - right, y1: y(bpm), y2: y(bpm), class: "grid" }));
    text(left - 6, y(bpm) + 4, bpm, "end");
  }
  const timeStep = roundStep(span, Math.max(2, width / 90), TIME_STEPS);
  for (let ms = 0; ms <= span; ms += timeStep) {
    text(x(ms), height - 6, clock(ms), ms === 0 ? "start" : "middle");
  }
  for (let i = 1; i < segments.length; i++) {
    const [from, to] = [x(segments[i - 1].at(-1)[0]), x(segments[i][0][0])];
    svg.append(draw("rect", { x: from, y: top, width: Math.max(0, to - from), height: height - top - bottom, class: "gap" }));
  }
  for (const [i, border] of borders.entries()) {
    const [from, to] = [Math.max(low, border), Math.min(high, borders[i + 1] ?? high)];
    if (y(from) - y(to) > 16) text(width - right + 6, y(to) + 13, `${t("stats.zone")} ${i + 1}`, "start");
  }
  for (const segment of segments) {
    const d = segment.map(([ms, bpm], i) => `${i ? "L" : "M"}${x(ms).toFixed(1)} ${y(bpm).toFixed(1)}`).join("");
    // A single value has no length; a round cap makes it a dot.
    svg.append(draw("path", { d: segment.length > 1 ? d : `${d}h.01`, class: "pulse" }));
  }

  let death = -Infinity;
  for (const [ms, kind] of marks) {
    if (ms > span) continue;
    // Hundreds of deaths in an hour are normal in some games. The legend has their number.
    if (kind === "death") {
      if (x(ms) - death < 9) continue;
      death = x(ms);
    }
    if (kind === "round") svg.append(draw("line", { x1: x(ms), x2: x(ms), y1: top, y2: height - bottom, class: "round" }));
    svg.append(drawMark(kind, x(ms), height - bottom - 8));
  }

  const cursor = draw("g", { class: "cursor", visibility: "hidden" });
  const line = draw("line", { y1: top, y2: height - bottom });
  const dot = draw("circle", { r: 5 });
  cursor.append(line, dot);
  svg.append(cursor);
  const tip = make("div", { className: "tip", hidden: true });
  box.replaceChildren(svg, tip);

  const points = segments.flat();
  let index = points.length - 1;
  const point = (ms) => {
    const inside = segments.some((s) => s[0][0] <= ms && ms <= s.at(-1)[0]);
    let best = 0;
    for (let i = 1; i < points.length; i++) if (Math.abs(points[i][0] - ms) < Math.abs(points[best][0] - ms)) best = i;
    index = best;
    const near = inside || Math.abs(x(points[best][0]) - x(ms)) < 6;
    mark(near ? points[best][0] : ms, near ? points[best][1] : null);
  };
  const mark = (ms, bpm) => {
    cursor.setAttribute("visibility", "visible");
    line.setAttribute("x1", x(ms));
    line.setAttribute("x2", x(ms));
    dot.setAttribute("visibility", bpm === null ? "hidden" : "inherit");
    if (bpm !== null) {
      dot.setAttribute("cx", x(ms));
      dot.setAttribute("cy", y(bpm));
    }
    tip.hidden = false;
    const near = marks.filter(([at]) => Math.abs(x(at) - x(ms)) < 5).map(([, kind]) => t(`mark.${kind}`));
    tip.replaceChildren(
      make("strong", { textContent: bpm === null ? t("stats.gap") : `${number.format(Math.round(bpm))} ${t("bpm")}` }),
      ` ${[clock(ms), ...new Set(near)].join(" · ")}`,
    );
    tip.style.left = `${Math.min(Math.max(0, x(ms) - tip.offsetWidth / 2), width - tip.offsetWidth)}px`;
  };
  const hide = () => {
    cursor.setAttribute("visibility", "hidden");
    tip.hidden = true;
  };
  svg.addEventListener("pointermove", (e) => {
    const ms = ((e.clientX - svg.getBoundingClientRect().left - left) / (width - left - right)) * span;
    point(Math.min(span, Math.max(0, ms)));
  });
  svg.addEventListener("pointerleave", hide);
  box.onblur = hide;
  box.onkeydown = (e) => {
    const move = { ArrowLeft: -1, ArrowRight: 1, Home: -Infinity, End: Infinity }[e.key];
    if (move === undefined || !points.length) return;
    e.preventDefault();
    index = Math.min(points.length - 1, Math.max(0, index + move));
    mark(...points[index]);
  };
}

new ResizeObserver(() => shown && !$("session").hidden && drawChart($("chart"), shown)).observe($("chart"));

const note = (text) => ($("stats-note").textContent = text);
const failed = (error) => note(`${t("stats.failed")} ${error}`);
const deleting = (command) => () => invoke(command, { id: stats.chosen }).catch(failed).then(refreshStats);
twice($("session-delete"), "stats.delete", deleting("delete_session"));
twice($("sessions-delete"), "stats.delete_all", deleting("delete_sessions"));
$("session-export").addEventListener("click", async () => {
  note("");
  try {
    if (await invoke("export_session", { id: stats.chosen, russian: LANG === "ru" })) note(t("stats.exported"));
  } catch (error) {
    failed(error);
  }
});

// The file for Strava and Garmin Connect

$("fit-sport").append(...["cardio", "treadmill", "indoor_bike", "strength", "game", "other"].map((s) => new Option(t(`fit.sports.${s}`), s)));
function fitSaved(saved) {
  $("fit-note").textContent = t(saved ? "fit.saved" : "fit.note");
  $("fit-sites").hidden = !saved;
}
$("fit-open").addEventListener("click", () => {
  $("fit").hidden = !$("fit").hidden;
  $("picture").hidden = $("distance").hidden = true;
  $("fit-sport").value = shown.run ? "treadmill" : shown.efforts?.length ? "cardio" : shown.games.length ? "game" : "other";
  fitSaved(false);
  if (!$("fit").hidden) $("fit").scrollIntoView({ block: "nearest" });
});
$("fit-close").addEventListener("click", () => ($("fit").hidden = true));
$("fit-save").addEventListener("click", async () => {
  try {
    if (await invoke("export_fit", { id: stats.chosen, sport: $("fit-sport").value })) fitSaved(true);
  } catch (error) {
    $("fit-note").textContent = `${t("stats.failed")} ${error}`;
  }
});
