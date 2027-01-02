"use strict";

// The treadmill and the run on the "Now" page, and the runs of the history.

const treadmillText = ({ status, speed }, run) =>
  status !== "connected"
    ? t(`run.state.${status}`) || t(`status.${status}`)
    : !run
      ? t("run.ready")
      : run.moving ? t("run.going") : speed === null ? "" : t("run.pause");

let belt = { status: "idle", speed: null };
let run = null;
function onBelt(next) {
  // The numbers of the belt itself are not shown here, and they change every second.
  const changed = belt.status !== next.status;
  belt = next;
  if (changed) showTreadmill();
}
function onRun(next) {
  const begins = (run === null) !== (next === null);
  run = next;
  if (begins) showPulse();
  else showTreadmill();
}
/** The switch between a note and the numbers must not make the page jump every second. */
const showRunNumbers = onceFor((numbers) => $("run-numbers").replaceChildren(...numbers.map(cell)));
function showTreadmill() {
  const used = app && (app.treadmill || belt.status !== "idle");
  $("treadmill").hidden = !used || openDevice !== null || sensorsOpen || !app.onboarded;
  if ($("treadmill").hidden) return;
  const text = [treadmillText(belt, run), run && heart.bpm === null && app.record ? t("run.no_heart") : ""].filter(Boolean).join(". ");
  if ($("treadmill-status").textContent !== text) $("treadmill-status").textContent = text;
  $("treadmill-off").hidden = !app.treadmill || Boolean(run?.moving);
  $("treadmill-screen").hidden = belt.status !== "connected";
  $("run-inside").hidden = !run;
  if (!run) return;
  const numbers = [
    [t("run.distance"), `${km(run.meters)} ${t("run.km")}`],
    run.moving ? [t("run.pace"), paceText(run.pace)] : [t("run.average"), paceText(run.average)],
    [t("stats.time"), runTime(run.seconds)],
  ];
  if (run.incline || run.climb) numbers.push([t("run.incline"), `${oneDigit.format(run.incline ?? 0)}%`]);
  showRunNumbers(numbers);
}
$("treadmill-screen").addEventListener("click", () => invoke("open_big"));
$("treadmill-off").addEventListener("click", () => invoke("set_treadmill", { treadmill: null }));
function connectTreadmill({ id, name }) {
  invoke("set_treadmill", { treadmill: { id, name } });
  openSensors(false);
}

// History

/** "1.23 km" */
const far = (meters) => `${km(meters)} ${t("run.km")}`;
const runsOf = (list) => list.filter((s) => s.run).map((s) => ({ id: s.id, ...s.run }));
const best = (runs, key, better) => runs.filter((r) => r[key]).reduce((a, b) => (a && !better(b[key], a[key]) ? a : b), null);
const longestOf = (runs) => best(runs, "meters", (a, b) => a > b);
const fastestOf = (runs) => best(runs, "best", (a, b) => a < b);

const showRecords = onceFor((list) => {
  const runs = runsOf(list);
  $("runs").hidden = runs.length === 0;
  if (!runs.length) return;
  const numbers = [
    [t("run.total"), far(runs.reduce((sum, r) => sum + r.meters, 0))],
    [t("run.longest"), far(longestOf(runs).meters)],
    [t("run.best"), paceText(fastestOf(runs)?.best)],
    [t("run.count"), number.format(runs.length)],
  ];
  $("runs-numbers").replaceChildren(...numbers.map(cell));
});

function splitRow({ meters, seconds, pace, bpm }, i, all) {
  const whole = meters >= 1000;
  const slowest = Math.max(...all.map((s) => s.pace ?? 0));
  const quickest = Math.min(...all.map((s) => s.pace ?? Infinity));
  const bar = make("i", { className: pace === quickest ? "peak" : "" });
  // The faster, the longer. The shortest bar still has to be seen.
  bar.style.width = `${35 + 65 * (slowest === quickest ? 1 : (slowest - (pace ?? slowest)) / (slowest - quickest))}%`;
  const name = whole ? t("run.split").replace("{n}", i + 1) : t("run.last").replace("{n}", Math.round(meters));
  const pulse = bpm === null ? "" : `${bpm} ${t("bpm")}`;
  return make("li", {}, make("span", { textContent: name }), make("span", { className: "track" }, bar), make("b", { textContent: paceText(whole ? Math.round(seconds) : pace) }), make("span", { className: "quiet", textContent: pulse }));
}
function showRunOf(session) {
  const { run: kept, splits } = session;
  $("session-run").hidden = !kept;
  $("distance-open").hidden = Boolean(kept) && !kept.by_hand;
  if (!kept) return;
  const numbers = [[t("run.distance"), far(kept.meters)], [t("run.average"), paceText(kept.pace)]];
  if (kept.best) numbers.push([t("run.best"), paceText(kept.best)]);
  if (kept.climb >= 1) numbers.push([t("run.climb"), t("run.meters").replace("{n}", number.format(kept.climb))]);
  $("session-run-numbers").replaceChildren(...numbers.map(cell));
  // The very first run is not much of a record.
  const runs = runsOf(stats.list);
  const records = runs.length < 2 ? [] : [longestOf(runs)?.id === session.id && t("run.record_far"), fastestOf(runs)?.id === session.id && t("run.record_fast")].filter(Boolean);
  $("session-run-record").hidden = records.length === 0;
  $("session-run-record").textContent = records.join(" ");
  $("splits").hidden = splits.length === 0;
  $("splits-list").replaceChildren(...splits.map(splitRow));
}
$("distance-open").addEventListener("click", () => {
  $("distance").hidden = !$("distance").hidden;
  $("fit").hidden = $("picture").hidden = true;
  if ($("distance").hidden) return;
  $("distance-km").value = shown.run ? shown.run.meters / 1000 : "";
  $("distance-km").focus();
});
async function saveDistance() {
  if (!$("distance-km").checkValidity()) return $("distance-km").reportValidity();
  $("distance").hidden = true;
  await invoke("add_distance", { id: stats.chosen, meters: Number($("distance-km").value) * 1000 }).catch(failed);
  refreshStats();
}
$("distance-save").addEventListener("click", saveDistance);
$("distance-km").addEventListener("keydown", (e) => e.key === "Enter" && saveDistance());
