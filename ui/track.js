"use strict";

// A run: its numbers as text, and the running track of the big screen. One lap is 400 meters.

const LAP_M = 400;
const kilometers = new Intl.NumberFormat(LANG, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const oneDigit = new Intl.NumberFormat(LANG, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
/** 1234 → "1.23", always rounded down: nobody likes a kilometer that is taken back. */
const km = (meters) => kilometers.format(Math.floor(meters / 10) / 100);
/** 312 → "5:12" */
const paceText = (seconds) => (seconds ? `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}` : "–");
/** 4000 → "1:06:40" */
const runTime = (s) => (s < 3600 ? paceText(s || 0).replace("–", "0:00") : `${Math.floor(s / 3600)}:${String(Math.floor(s / 60) % 60).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`);

/** Draws the track into an empty SVG. `move` takes a new place of the runner, the steps between are made up. */
function createTrack(svg) {
  const node = (tag, name) => {
    const made = document.createElementNS("http://www.w3.org/2000/svg", tag);
    made.setAttribute("class", name);
    svg.append(made);
    return made;
  };
  const [lane, glow, trail] = ["lane", "glow", "trail"].map((name) => node("path", name));
  const start = node("path", "start");
  const [halo, runner] = ["halo", "runner"].map((name) => node("circle", name));
  const calm = matchMedia("(prefers-reduced-motion: reduce)");
  let length = 0;
  let said = { meters: 0, speed: 0, at: 0 };
  let shown = null;
  let frame = null;
  let drawn = 0;

  const resize = () => {
    const { clientWidth: w, clientHeight: h } = svg;
    if (!w || !h) return;
    const thick = Math.min(w, h) * 0.065;
    const edge = thick * 1.3;
    const r = Math.min(w, h) / 2 - edge;
    const [left, top, right, bottom] = [edge, edge, w - edge, h - edge];
    svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
    // From the middle of the lower or the right side and against the clock, as on a real track.
    const d =
      w >= h
        ? `M${w / 2} ${bottom}H${right - r}A${r} ${r} 0 0 0 ${right - r} ${top}H${left + r}A${r} ${r} 0 0 0 ${left + r} ${bottom}Z`
        : `M${w / 2} ${bottom}A${r} ${r} 0 0 0 ${right} ${bottom - r}V${top + r}A${r} ${r} 0 0 0 ${left} ${top + r}V${bottom - r}A${r} ${r} 0 0 0 ${w / 2} ${bottom}Z`;
    for (const path of [lane, glow, trail]) path.setAttribute("d", d);
    lane.style.strokeWidth = trail.style.strokeWidth = thick;
    glow.style.strokeWidth = thick * 2;
    start.setAttribute("d", `M${w / 2} ${bottom - thick / 2}v${thick}`);
    start.style.strokeWidth = thick * 0.14;
    runner.setAttribute("r", thick * 0.62);
    halo.setAttribute("r", thick * 1.15);
    length = lane.getTotalLength();
    if (shown !== null) draw();
  };
  const draw = () => {
    if (!length) return;
    const done = ((shown % LAP_M) / LAP_M) * length;
    const { x, y } = lane.getPointAtLength(done);
    for (const path of [glow, trail]) path.setAttribute("stroke-dasharray", `${done} ${length * 2}`);
    for (const dot of [halo, runner]) dot.setAttribute("transform", `translate(${x} ${y})`);
  };
  const tick = (now) => {
    frame = null;
    if (now - drawn > 30) {
      const passed = Math.min(1, (now - drawn) / 1000);
      drawn = now;
      // Messages come once a second. In between the runner goes on, but not for long.
      const target = said.meters + (said.speed / 3.6) * Math.min(2.5, (now - said.at) / 1000);
      const behind = target - shown;
      if (Math.abs(behind) > 40) shown = target;
      else if (behind > 0) shown += behind * Math.min(1, passed * 3);
      draw();
    }
    if (said.speed > 0) frame = requestAnimationFrame(tick);
  };
  new ResizeObserver(resize).observe(svg);
  return {
    move(meters, speed) {
      said = { meters, speed, at: performance.now() };
      if (shown === null || calm.matches || !speed || meters < shown - 40) {
        shown = meters;
        draw();
      }
      if (speed > 0 && !calm.matches) frame ??= requestAnimationFrame(tick);
    },
    stop() {
      if (frame !== null) cancelAnimationFrame(frame);
      frame = shown = null;
    },
  };
}
