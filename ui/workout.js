"use strict";

// Interval training on the "Big screen" page, and its results there and in the history.

const WARM_UPS = [0, 60, 180, 300, 600, 900];
const WORKS = [20, 30, 45, 60, 90, 120, 180, 240, 300, 480, 600, 900, 1200, 1800, 2700, 3600];
const RESTS = [15, 30, 45, 60, 90, 120, 180, 240, 300];
const ROUNDS = [1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 20, 30];
const PARTS = ["warm_up_s", "work_s", "zone", "rest_s", "rounds"];
/** 90 → "1 min 30 s", 120 → "2 min" */
const span = (s) => (s % 60 || !s ? duration(s * 1000) : minutes(s * 1000));

/** The lowest heart rate of a zone, see zones.rs. */
const zoneFrom = (zone, max) => Math.ceil((max * (50 + 10 * (zone - 1))) / 100);
function zoneRange(zone, max) {
  const [from, to] = [zoneFrom(zone, max), zoneFrom(zone + 1, max) - 1];
  return zone === 1 ? `< ${to + 1}` : zone === 5 ? `≥ ${from}` : `${from}–${to}`;
}
const listPlan = onceFor((plan, max) => {
  // A value from a settings file edited by hand stays in the list.
  const fill = (part, values, name) => {
    const all = [...new Set([...values, plan[part]])].sort((a, b) => a - b);
    $(`workout-${part}`).replaceChildren(...all.map((value) => new Option(name(value), value)));
    $(`workout-${part}`).value = plan[part];
  };
  fill("warm_up_s", WARM_UPS, (s) => (s ? span(s) : t("workout.no_warm_up")));
  fill("work_s", WORKS, span);
  fill("rest_s", RESTS, span);
  fill("rounds", ROUNDS, String);
  fill("zone", [1, 2, 3, 4, 5], (zone) => `${zone} · ${t(`zone.${zone}`)} (${zoneRange(zone, max)})`);
});
function onPlan({ plan, max_bpm }) {
  listPlan(plan, max_bpm);
  $("workout-sound").checked = plan.sound;
  $("workout-rest-row").hidden = plan.rounds === 1;
}
function setPlan(change) {
  // The answer of the program comes later, and the next change must not undo this one.
  app.plan = { ...app.plan, ...change };
  invoke("set_workout", { plan: app.plan });
}
for (const part of PARTS) $(`workout-${part}`).addEventListener("change", (e) => setPlan({ [part]: Number(e.target.value) }));
$("workout-sound").addEventListener("change", (e) => setPlan({ sound: e.target.checked }));
$("workout-start").addEventListener("click", () => invoke("start_workout"));
$("workout-pause").addEventListener("click", () => invoke("pause_workout"));
$("workout-finish").addEventListener("click", () => invoke("finish_workout"));

function onWorkout(workout) {
  $("workout-plan").hidden = Boolean(workout);
  $("workout-now").hidden = !workout;
  if (!workout) return;
  const { phase, paused, round, rounds, left_s } = workout;
  const done = phase === "done";
  const counted = ["work", "rest"].includes(phase) && rounds > 1;
  const name = t(`workout.phase.${phase}`);
  const part = counted ? `${name} ${t("workout.of").replace("{n}", round).replace("{m}", rounds)}` : name;
  $("workout-status").textContent = done ? part : `${part} · ${clock(left_s * 1000)}`;
  $("workout-note").textContent = done ? (workout.efforts.some((e) => e.fall) ? t("workout.fall_note") : "") : t("workout.space");
  $("workout-pause").hidden = done;
  $("workout-pause").textContent = t(paused ? "workout.resume" : "workout.pause");
  $("workout-pause").classList.toggle("primary", paused);
  $("workout-finish").textContent = t(done ? "workout.hide" : "workout.finish");
  listEfforts(workout.efforts);
}
const listEfforts = onceFor((efforts) => $("workout-efforts").replaceChildren(...efforts.map(effortRow)));

function effortRow({ zone, seconds, in_zone_s, average, fall }, i, all) {
  const about = t("workout.effort").replace("{t}", span(seconds)).replace("{z}", zone).replace("{i}", span(in_zone_s));
  const pulse = average === null ? "" : `, ${t("workout.average").replace("{n}", average)}`;
  const label = make(
    "span",
    { className: "label" },
    all.length > 1 ? `${t("workout.work")} ${i + 1}` : t("workout.work"),
    make("small", { textContent: about + pulse }),
  );
  const row = make("li", {}, label);
  if (fall) row.append(make("b", {}, signed(fall.to - fall.from), make("small", { textContent: `${fall.from} → ${fall.to}` })));
  return row;
}
const listKept = onceFor((efforts) => $("efforts-list").replaceChildren(...efforts.map(effortRow)));
/** The workouts of a session in the history. */
function showEfforts(efforts) {
  $("efforts").hidden = efforts.length === 0;
  listKept(efforts);
}
