"use strict";

// The picture with the result of a session, for posting. Drawn here, saved by the program.

const PICTURE = { wide: [1920, 1080], tall: [1080, 1920] };
const INK = "#111216";
const FONT = `"HeartDeck", -apple-system, "Segoe UI Variable Display", "Segoe UI", system-ui, sans-serif`;

/** The logo is taken from the page, so there is only one drawing of it. */
function drawLogo(context, x, y, size, brand, detail) {
  const symbol = $("i-logo");
  const [left, top, width] = symbol.getAttribute("viewBox").split(" ").map(Number);
  context.save();
  context.translate(x, y);
  context.scale(size / width, size / width);
  context.translate(-left, -top);
  for (const shape of symbol.querySelectorAll("path")) {
    context.fillStyle = shape.getAttribute("fill") === "currentColor" ? brand : detail;
    context.fill(new Path2D(shape.getAttribute("d")));
  }
  context.restore();
}

function drawPicture(canvas, session, shape) {
  const [width, height] = PICTURE[shape];
  Object.assign(canvas, { width, height });
  const tall = shape === "tall";
  const edge = 96;
  const context = canvas.getContext("2d");
  const colors = getComputedStyle(document.documentElement);
  const [brand, detail] = ["--brand", "--on-brand"].map((name) => colors.getPropertyValue(name).trim());
  // The colors are written as #rrggbb, so the opacity can be added as two more digits.
  const tint = (percent) => brand + Math.round(percent * 2.55).toString(16).padStart(2, "0");
  const text = (content, x, y, size, { color = "#fff", weight = 600, align = "left", room = Infinity } = {}) => {
    context.fillStyle = color;
    context.textAlign = align;
    // Long names of games get smaller instead of being cut.
    for (; ; size -= 4) {
      context.font = `${weight} ${size}px ${FONT}`;
      if (size <= 24 || context.measureText(content).width <= room) break;
    }
    context.fillText(content, x, y);
    return context.measureText(content).width;
  };
  const QUIET = "#a9a4b3";

  context.fillStyle = INK;
  context.fillRect(0, 0, width, height);
  const glow = context.createRadialGradient(width * 0.85, 0, 0, width * 0.85, 0, width * 0.9);
  glow.addColorStop(0, tint(34));
  glow.addColorStop(1, tint(0));
  context.fillStyle = glow;
  context.fillRect(0, 0, width, height);

  drawLogo(context, edge, 84, 92, brand, detail);
  text("HeartDeck", edge + 116, 148, 54, { weight: 800 });
  const { stats, games, run } = session;
  const date = startTime.format(session.id);
  const title = games.map((game) => game.name).join(", ") || (run ? t("run.title") : "");
  if (tall) {
    text(title || date, edge, 330, 72, { weight: 750, room: width - 2 * edge });
    if (title) text(date, edge, 400, 40, { color: QUIET });
  } else {
    text(title || date, width - edge, 130, 54, { weight: 750, align: "right", room: 1100 });
    if (title) text(date, width - edge, 186, 36, { color: QUIET, align: "right" });
  }

  const big = tall ? 380 : 280;
  const base = tall ? 800 : 480;
  // Of a run the distance is what people tell each other.
  const used = text(run ? km(run.meters) : stats.max, edge - 10, base, big, { weight: 800, room: tall ? 800 : 660 });
  if (!run) text(t("picture.peak"), edge + used + 16, base - big * 0.36, 60, { color: brand, weight: 750 });
  text(t(run ? "run.km" : "bpm"), edge + used + 16, base - 6, run ? 72 : 48, run ? { color: brand, weight: 750 } : { color: QUIET });
  const facts = run ? [
    [paceText(run.pace), t("run.average")],
    [clock(run.moving_ms), t("stats.time")],
    [stats.average, t("picture.pulse")],
  ] : [
    [stats.average, t("stats.average")],
    [stats.min, t("stats.min")],
    [clock(stats.measured_ms), t("stats.time")],
  ];
  const from = tall ? edge : 1000;
  const step = (width - edge - from) / 3;
  const row = tall ? 990 : base - 60;
  for (const [i, [value, name]] of facts.entries()) {
    text(value, from + i * step, row, 84, { weight: 750, room: step - 20 });
    text(name, from + i * step, row + 58, 38, { color: QUIET, room: step - 20 });
  }

  // Chart
  const area = { left: edge, right: width - edge, top: tall ? 1150 : 610, bottom: tall ? 1690 : 920 };
  const low = stats.min - 6;
  const span = Math.max(1000, stats.duration_ms);
  const x = (ms) => area.left + (ms / span) * (area.right - area.left);
  const y = (bpm) => area.bottom - ((bpm - low) / (stats.max + 6 - low)) * (area.bottom - area.top);
  const fill = context.createLinearGradient(0, area.top, 0, area.bottom);
  fill.addColorStop(0, tint(55));
  fill.addColorStop(1, tint(2));
  context.lineCap = context.lineJoin = "round";
  let peak = [0, 0];
  for (const segment of session.segments) {
    const line = new Path2D();
    for (const [ms, bpm] of segment) {
      line.lineTo(x(ms), y(bpm));
      if (bpm > peak[1]) peak = [ms, bpm];
    }
    const shade = new Path2D(line);
    shade.lineTo(x(segment.at(-1)[0]), area.bottom);
    shade.lineTo(x(segment[0][0]), area.bottom);
    context.fillStyle = fill;
    context.fill(shade);
    context.strokeStyle = brand;
    context.lineWidth = 7;
    context.stroke(line);
  }
  const dot = new Path2D();
  dot.arc(x(peak[0]), y(peak[1]), 16, 0, 7);
  context.fillStyle = "#fff";
  context.fill(dot);
  context.strokeStyle = brand;
  context.stroke(dot);
  text("0:00", area.left, area.bottom + 54, 34, { color: QUIET, weight: 500 });
  text(clock(stats.duration_ms), area.right, area.bottom + 54, 34, { color: QUIET, weight: 500, align: "right" });
  text("github.com/soulsb/HeartDeck", width / 2, height - 60, 34, { color: QUIET, weight: 500, align: "center" });
}

const pictureShape = () => document.querySelector("[name=picture]:checked").value;
function showPicture(on) {
  $("picture").hidden = !on;
  if (!on || !shown) return;
  const canvas = $("picture-canvas");
  canvas.className = pictureShape();
  canvas.ariaLabel = t("picture.alt");
  drawPicture(canvas, shown, pictureShape());
}
$("picture-open").addEventListener("click", () => {
  $("fit").hidden = $("distance").hidden = true;
  showPicture($("picture").hidden);
  $("picture").scrollIntoView({ block: "nearest" });
});
$("picture-close").addEventListener("click", () => showPicture(false));
for (const radio of document.querySelectorAll("[name=picture]")) radio.addEventListener("change", () => showPicture(true));
$("picture-save").addEventListener("click", async () => {
  note("");
  try {
    const blob = await new Promise((done) => $("picture-canvas").toBlob(done, "image/png"));
    const headers = { session: String(shown.id) };
    if (await invoke("save_picture", new Uint8Array(await blob.arrayBuffer()), { headers })) note(t("picture.saved"));
  } catch (error) {
    failed(error);
  }
});
