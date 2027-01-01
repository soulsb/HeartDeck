"use strict";

// The page of one level: how far every attempt came and where the heart beats the fastest. It lies
// over the page "Now" or "History" it was opened from.

/** Which level of which session is open, and where the page under it was scrolled to. */
let levelOpen = null;

function openLevel(session, key, live) {
  const from = tabs.map(pageOf).find((id) => !$(id).hidden);
  levelOpen = { key, live, from, scroll: $("content").scrollTop };
  $(from).hidden = true;
  $("level").hidden = false;
  $("content").scrollTop = 0;
  updateLevel(session);
  $("level-back").focus({ preventScroll: true });
}
function closeLevel() {
  if (!levelOpen) return;
  const { from, scroll } = levelOpen;
  levelOpen = null;
  $("level").hidden = true;
  $(from).hidden = false;
  $("content").scrollTop = scroll;
}
/** The session goes on while the page is open. */
function updateLevel(session) {
  const level = session?.levels.find(({ key }) => key === levelOpen.key);
  if (!level) return closeLevel();
  // Hundreds of rows are not worth drawing again for every percent, only for every attempt.
  if (levelOpen.tries === level.tries.length && Date.now() - levelOpen.drawn < 2500) return;
  Object.assign(levelOpen, { tries: level.tries.length, drawn: Date.now() });
  drawLevel(level, session.id, levelOpen.live && session.playing?.level === session.levels.indexOf(level) && !session.playing.practice);
}
$("level-back").addEventListener("click", closeLevel);

const drawLevel = onceFor((level, start, playing) => {
  $("level-title").textContent = levelName(level);
  $("level-about").textContent = levelAbout(level);
  const numbers = levelNumbers(level);
  $("level-numbers").replaceChildren(...numbers.map(cell));

  const measured = level.tries.some(({ percent }) => percent !== null);
  $("level-far").hidden = !measured;
  if (measured) $("level-far-chart").replaceChildren(triesChart(level));
  $("level-pulse").hidden = level.parts.length < 3;
  if (level.parts.length > 2) $("level-pulse-chart").replaceChildren(levelChart(level.parts, peakOf(level.parts)));

  const rows = level.tries.map((attempt, i) => {
    const now = playing && i === level.tries.length - 1 && !attempt.end;
    const percent = attempt.percent !== null && `${attempt.percent}%`;
    const result = attempt.end === "complete" ? t("level.done") : percent || t(attempt.end ? "level.lost" : "level.left");
    return make(
      "li",
      { className: "item" },
      make("span", { className: "label" }, t("level.attempt").replace("{n}", number.format(i + 1)), make("small", { textContent: now ? t("level.now") : timeOfDay.format(start + attempt.at) })),
      make("span", { className: "quiet", textContent: attempt.bpm === null ? "" : `${attempt.bpm} ${t("bpm")}` }),
      make("b", { textContent: result }),
    );
  });
  $("level-tries").replaceChildren(...rows.reverse());
});

/** One column for every attempt, from the first to the last. */
function triesChart({ tries, best }) {
  const columns = tries.map(({ percent, bpm }, i) => {
    const column = make("span", { className: "column" });
    const bar = make("i", { className: percent !== null && percent === best ? "peak" : "" });
    bar.style.height = `${percent ?? 0}%`;
    column.append(bar);
    column.title = [`${t("level.attempt").replace("{n}", i + 1)}: ${percent ?? 0}%`, bpm !== null && `${bpm} ${t("bpm")}`].filter(Boolean).join(", ");
    return column;
  });
  const chart = make("div", { className: `columns${tries.length > 90 ? " dense" : ""}`, role: "img" }, ...columns);
  chart.ariaLabel = `${t("level.far")}: ${t("level.best").replace("{n}", best)}`;
  const scale = make("div", { className: "scale", ariaHidden: "true" }, ...[100, 50, 0].map((n) => make("span", { textContent: `${n}%` })));
  const ends = make("div", { className: "percents", ariaHidden: "true" }, ...[1, tries.length].filter((n, i) => !i || n > 1).map((n) => make("span", { textContent: n })));
  return make("div", { className: "tries-chart" }, scale, chart, ends);
}
