"use strict";

// Draws a theme. Used by the window above the game, by the OBS page and by the preview.
//
// A theme is somebody else's HTML and CSS, so it gets no scripts at all: only known elements and
// attributes are copied, everything lives in a shadow root, and the page's Content-Security-Policy
// stops the CSS from loading anything. docs/themes.md is the other side of this contract.

const THEME_TAGS = new Set(
  (
    "div span p b i strong em small sub sup br hr section main header footer ul ol li canvas img " +
    "svg g path circle ellipse rect line polyline polygon text tspan defs use symbol mask pattern " +
    "clippath lineargradient radialgradient stop filter fegaussianblur feoffset feblend feflood " +
    "fecomposite femerge femergenode fecolormatrix"
  ).split(" "),
);
const OUTLINE = Array.from({ length: 12 }, (_, i) => {
  const [x, y] = [Math.cos((i * Math.PI) / 6), Math.sin((i * Math.PI) / 6)].map((v) => (v * 0.05).toFixed(3));
  return `${x}em ${y}em 0 #10131a`;
}).join(", ");

function copySafely(from, to) {
  for (const node of from.childNodes) {
    if (node.nodeType === Node.TEXT_NODE) to.append(node.data);
    if (node.nodeType !== Node.ELEMENT_NODE || !THEME_TAGS.has(node.localName.toLowerCase())) continue;
    const copy = document.createElementNS(node.namespaceURI, node.localName);
    for (const { name, value } of node.attributes) {
      const key = name.toLowerCase();
      const link = key === "src" || key === "href" || key === "xlink:href";
      if (key.startsWith("on") || key === "style" || key === "srcset") continue;
      if (link && !/^(#|data:image\/)/i.test(value.trim())) continue;
      if (key === "xlink:href") copy.setAttribute("href", value);
      else copy.setAttribute(name, value);
    }
    copySafely(node, copy);
    to.append(copy);
  }
}

/** One heartbeat of a cardiogram: `phase` from 0 to 1, result about -0.25 to 1. */
function heartbeat(phase) {
  const wave = (at, width, height) => height * Math.exp(-(((phase - at) / width) ** 2));
  return wave(0.18, 0.035, 0.12) - wave(0.255, 0.012, 0.15) + wave(0.3, 0.02, 1) - wave(0.345, 0.014, 0.25) + wave(0.55, 0.06, 0.22);
}

class Stage {
  /** `still` is for small pictures of a theme: they do not move. */
  constructor(host, { still = false } = {}) {
    this.host = host;
    this.still = still;
    /** Called with the heart rate at every beat. */
    this.onBeat = null;
    this.root = host.attachShadow({ mode: "open" });
    this.state = null;
    this.size = [3, 1.2];
    this.look = null;
    this.beatTimer = null;
    this.traces = [];
    this.traceTimer = null;
    /** Animations of the theme's `data-beat` elements, played again on every beat. */
    this.animations = new Map();
    new ResizeObserver(() => this.fit()).observe(host);
  }

  /** `view` is `{ look, theme }` as sent by the program. */
  setView({ look, theme }) {
    const loaded = `${theme.id}\n${theme.html}\n${theme.css}`;
    this.look = look;
    this.size = theme.box;
    if (loaded !== this.loaded) {
      this.loaded = loaded;
      this.load(theme);
    }
    const { style } = this.host;
    style.setProperty("--color", look.color);
    style.setProperty("--text", look.text);
    style.setProperty("--outline", OUTLINE);
    style.setProperty("--font", look.font ? `"${look.font.replace(/["\\]/g, "")}"` : `"HeartDeck"`);
    style.opacity = look.opacity;
    this.fit();
    this.show(this.state);
  }

  load(theme) {
    // Imported rules are dropped by the browser in sheets created this way.
    const base = new CSSStyleSheet();
    base.replaceSync(`
      :host { display: flex; align-items: center; justify-content: center; overflow: hidden; }
      .stage {
        flex: none; line-height: 1; white-space: nowrap; font-variant-numeric: tabular-nums;
        font-family: var(--font), "HeartDeck", "Segoe UI", -apple-system, system-ui, sans-serif;
      }
      * { box-sizing: border-box; }
    `);
    const own = new CSSStyleSheet();
    own.replaceSync(theme.css);
    // The numbers of the heart rate as variables. Set on the element itself, WebKit on macOS
    // would keep some memory for every change.
    const numbers = new CSSStyleSheet();
    numbers.replaceSync(":host {}");
    this.root.adoptedStyleSheets = [base, own, numbers];
    this.variables = numbers.cssRules[0].style;
    this.numbers = {};
    const stage = document.createElement("div");
    stage.className = "stage";
    copySafely(new DOMParser().parseFromString(theme.html, "text/html").body, stage);
    this.stage = stage;
    this.root.replaceChildren(stage);
    this.beating = [...stage.querySelectorAll("[data-beat]")];
    this.animations.clear();
    this.traces = [...stage.querySelectorAll('canvas[data-bind="ecg"]')].map((canvas) => ({ canvas, points: [] }));
  }

  fit() {
    if (!this.stage) return;
    const [width, height] = this.size;
    const { clientWidth, clientHeight } = this.host;
    this.stage.style.fontSize = `${Math.min(clientWidth / width, clientHeight / height) * this.look.scale}px`;
    if (this.still) this.trace();
  }

  show(state) {
    this.state = state;
    if (!this.stage) return;
    const bpm = state?.bpm ?? null;
    const values = { bpm: bpm ?? "––", battery: state?.battery ?? "", device: state?.device ?? "", zone: state?.zone ?? "" };
    for (const node of this.stage.querySelectorAll("[data-bind]")) {
      const value = values[node.dataset.bind];
      if (value !== undefined && node.textContent !== String(value)) node.textContent = value;
    }
    // Comes every second and is mostly the same. Even an equal value makes the browser work.
    const { host } = this;
    const live = bpm !== null;
    if (host.hasAttribute("data-live") !== live) host.toggleAttribute("data-live", live);
    const data = { status: state?.status ?? "idle", zone: String(state?.zone ?? "") };
    for (const [name, value] of Object.entries(data)) if (host.dataset[name] !== value) host.dataset[name] = value;
    const numbers = {
      "--bpm": String(bpm ?? 0),
      "--percent": String(live ? (state.percent ?? 0) / 100 : 0),
      "--beat": live ? `${60 / bpm}s` : "0s",
    };
    for (const [name, value] of Object.entries(numbers)) {
      if (this.numbers[name] !== value) this.variables.setProperty(name, (this.numbers[name] = value));
    }
    if (this.still) return;
    if (bpm !== null && this.beatTimer === null) this.beat();
    if (this.traces.length && this.traceTimer === null) this.trace();
  }

  // One short animation per beat and nothing in between: the page is idle most of the time.
  beat() {
    const bpm = this.state?.bpm;
    if (!bpm) {
      this.beatTimer = null;
      return;
    }
    this.lastBeat = performance.now();
    this.onBeat?.(bpm);
    for (const node of this.beating) this.replay(node);
    this.beatTimer = setTimeout(() => this.beat(), 60000 / bpm);
  }

  /** Restarts the CSS animations of an element, if possible without making new ones. */
  replay(node) {
    const known = this.animations.get(node);
    if (known?.length && known.every((animation) => animation.playState !== "idle")) {
      for (const animation of known) {
        animation.currentTime = 0;
        animation.play();
      }
      return;
    }
    // The first beat, or the theme has switched to another animation, for example in another zone.
    node.style.animation = "none";
    void node.getBoundingClientRect();
    node.style.animation = "";
    this.animations.set(node, node.getAnimations());
  }

  // 30 pictures a second are enough for a line and cheap next to a game.
  trace() {
    const SECONDS = 4;
    const RATE = 30;
    // Pictures come at uneven times. Samples do not, otherwise the sharp peak would be cut.
    const STEP = 5;
    const COUNT = (SECONDS * 1000) / STEP;
    const live = Boolean(this.state?.bpm);
    const now = performance.now();
    const samples = [];
    // A still picture is drawn whole every time.
    this.sampled = this.still ? now - SECONDS * 1000 : Math.max(this.sampled ?? 0, now - SECONDS * 1000);
    for (; this.sampled < now; this.sampled += STEP) {
      const phase = ((this.sampled - (this.lastBeat ?? (this.still ? now - 1e4 : 0))) * (this.state?.bpm ?? 0)) / 60000;
      samples.push(live && phase >= 0 ? heartbeat(this.still ? phase % 1 : Math.min(1, phase)) : 0);
    }
    let moving = live;
    for (const { canvas, points } of this.traces) {
      points.push(...samples);
      points.splice(0, points.length - COUNT);
      moving ||= points.some((p) => Math.abs(p) > 0.01);
      const width = (canvas.width = Math.round(canvas.clientWidth * devicePixelRatio));
      const height = (canvas.height = Math.round(canvas.clientHeight * devicePixelRatio));
      if (!width || !height) continue;
      const context = canvas.getContext("2d");
      const line = height * 0.055;
      context.strokeStyle = getComputedStyle(canvas).color;
      context.lineWidth = line;
      context.lineJoin = context.lineCap = "round";
      context.beginPath();
      points.forEach((value, i) => {
        const x = width - line - ((points.length - 1 - i) / COUNT) * (width - 2 * line);
        context.lineTo(x, height * 0.78 - value * (height * 0.68));
      });
      context.stroke();
    }
    // A flat line does not have to be drawn again.
    this.traceTimer = moving && !this.still && this.traces.length ? setTimeout(() => this.trace(), 1000 / RATE) : null;
  }
}
