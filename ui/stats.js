"use strict";

// The "Statistics" tab: history of sessions, one of them in detail.

const stats = { list: [], chosen: null, timer: null };
const SVG = "http://www.w3.org/2000/svg";

function make(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  Object.assign(node, attributes);
  node.append(...children);
  return node;
}
function draw(tag, attributes = {}) {
  const node = document.createElementNS(SVG, tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, value);
  return node;
}

const number = new Intl.NumberFormat(LANG);
const startTime = new Intl.DateTimeFormat(LANG, { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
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

/** Called when the tab is opened or left, and after every change of the settings. */
function showStats(visible) {
  clearInterval(stats.timer);
  if (!visible) return;
  refreshStats();
  stats.timer = setInterval(() => stats.list.some((s) => s.live) && refreshStats(), 5000);
}

async function refreshStats() {
  stats.list = await invoke("list_sessions");
  if (!stats.list.some((s) => s.id === stats.chosen)) stats.chosen = stats.list[0]?.id ?? null;
  $("no-sessions").hidden = stats.list.length > 0;
  $("history").hidden = stats.list.length === 0;
  listSessions();
  const session = stats.chosen === null ? null : await invoke("get_session", { id: stats.chosen }).catch(() => null);
  $("session").hidden = !session;
  if (session) showSession(session);
}

let shownSessions = "";
function listSessions() {
  const key = JSON.stringify([stats.list, stats.chosen]);
  if (key === shownSessions) return;
  shownSessions = key;
  $("sessions").replaceChildren(
    ...stats.list.map((session) => {
      const { min, average, max, duration_ms } = session.stats;
      const button = make(
        "button",
        { ariaPressed: String(session.id === stats.chosen) },
        make("strong", { textContent: startTime.format(session.id) }),
        make("span", {
          textContent: [
            session.live ? t("stats.live") : duration(duration_ms),
            `${min} / ${average} / ${max}`,
            session.device,
          ].filter(Boolean).join(" · "),
        }),
      );
      button.addEventListener("click", () => {
        stats.chosen = session.id;
        refreshStats();
        $("stats").scrollIntoView({ block: "start" });
      });
      return make("li", {}, button);
    }),
  );
}

let shown = null;
function showSession(session) {
  shown = session;
  const { min, average, max, measured_ms, zones_ms } = session.stats;
  $("session-title").textContent = startTime.format(session.id) + (session.live ? ` · ${t("stats.live")}` : "");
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
        make("span", { textContent: `${i + 1}. ${t(`zone.${i + 1}`)}` }),
        make("span", { className: "quiet", textContent: range }),
        make("span", { className: "track" }, bar),
        make("span", { className: "value", textContent: ms ? duration(ms) : "–" }),
      );
    }),
  );
  drawChart(session);
}

/** Step that gives a handful of round labels. */
const roundStep = (span, count, steps) => steps.find((step) => span / step <= count) ?? steps.at(-1);
const TIME_STEPS = [10, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400, 28800].map((s) => s * 1000);

function drawChart({ segments, borders, stats: { min, average, max, duration_ms } }) {
  const box = $("chart");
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
    tip.replaceChildren(
      make("strong", { textContent: bpm === null ? t("stats.gap") : `${number.format(Math.round(bpm))} ${t("bpm")}` }),
      ` ${clock(ms)}`,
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

new ResizeObserver(() => shown && !$("session").hidden && drawChart(shown)).observe($("chart"));

/** The first press asks, the second one within a few seconds does it. */
function twice(button, key, action) {
  let timer = null;
  const reset = () => {
    timer = clearTimeout(timer) ?? null;
    button.textContent = t(key);
    button.classList.remove("sure");
  };
  button.addEventListener("click", async () => {
    if (timer === null) {
      button.textContent = t(`${key}_sure`);
      button.classList.add("sure");
      timer = setTimeout(reset, 4000);
      return;
    }
    reset();
    await action();
    refreshStats();
  });
  reset();
}
const note = (text) => ($("stats-note").textContent = text);
const failed = (error) => note(`${t("stats.failed")} ${error}`);
twice($("session-delete"), "stats.delete", () => invoke("delete_session", { id: stats.chosen }).catch(failed));
twice($("sessions-delete"), "stats.delete_all", () => invoke("delete_sessions").catch(failed));
$("session-export").addEventListener("click", async () => {
  note("");
  try {
    if (await invoke("export_session", { id: stats.chosen, russian: LANG === "ru" })) note(t("stats.exported"));
  } catch (error) {
    failed(error);
  }
});
