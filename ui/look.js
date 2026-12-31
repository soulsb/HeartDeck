"use strict";

// "How it looks" block. There is one for the window above the game and one for OBS.

let themes = [];
const COLORS = ["#ff3b52", "#ff5fa2", "#ff9330", "#b6ff2e", "#35d07f", "#37a7ff", "#b26bff"];
const EXAMPLE = { status: "connected", bpm: 78, zone: 1, percent: 42, battery: 80, device: "" };

/** The part of the slider before the knob is colored, which browsers do not do by themselves. */
function fillSlider(input) {
  input.style.setProperty("--fill", `${((input.value - input.min) / (input.max - input.min)) * 100}%`);
}

function LookEditor(box) {
  const { place } = box.dataset;
  const { invoke } = window.__TAURI__.core;
  box.append(document.getElementById("look").content.cloneNode(true));
  translate(box);
  const field = (name) => box.querySelector(`[name="${name}"]`);
  const preview = box.querySelector(".preview");
  const stage = new Stage(box.querySelector(".preview .stage"));
  let look = null;
  let tiles = [];

  const save = (change) => {
    look = { ...look, ...change };
    invoke("set_look", { place, look });
  };
  for (const name of ["text", "font", "opacity"]) {
    const input = field(name);
    // "input" rather than "change": the overlay follows the slider while it moves.
    input.addEventListener("input", () => save({ [name]: input.type === "range" ? Number(input.value) : input.value }));
  }
  field("font").placeholder = t("look.font_empty");
  for (const slider of box.querySelectorAll("[type=range]")) slider.addEventListener("input", () => fillSlider(slider));

  // In OBS the size is set by dragging the source.
  const size = field("size");
  box.querySelector(".size").hidden = place === "obs";
  size.addEventListener("input", () => {
    // Older versions kept a second size inside the window.
    if (look.scale !== 1) save({ scale: 1 });
    invoke("scale_overlay", { width: Number(size.value) });
  });
  this.setWidth = (width) => {
    if (size !== document.activeElement) size.value = width;
    fillSlider(size);
  };

  const swatches = COLORS.map((color, i) => {
    const button = make("button", { ariaLabel: t("look.colors")[i], title: t("look.colors")[i] });
    button.style.setProperty("--swatch", color);
    button.addEventListener("click", () => save({ color }));
    return button;
  });
  const own = make("input", { type: "color", ariaLabel: t("look.own_color") });
  own.addEventListener("input", () => save({ color: own.value }));
  const ownLabel = make("label", { title: t("look.own_color") }, own);
  box.querySelector(".swatches").append(...swatches, ownLabel);

  const grounds = [...box.querySelectorAll("button[data-ground]")];
  const setGround = (ground) => {
    preview.dataset.ground = ground;
    for (const button of grounds) button.ariaPressed = String(button.dataset.ground === ground);
  };
  for (const button of grounds) {
    button.ariaLabel = button.title = t(`look.ground.${button.dataset.ground}`);
    button.addEventListener("click", () => setGround(button.dataset.ground));
  }
  setGround("dark");

  box.querySelector(".defaults").addEventListener("click", () => {
    save({ color: COLORS[0], text: "#ffffff", font: "", scale: 1, opacity: 1 });
  });
  box.querySelector(".create").addEventListener("click", async () => {
    const theme = await invoke("create_theme");
    await loadThemes();
    save({ theme });
  });
  box.querySelector(".folder").addEventListener("click", () => invoke("open_themes"));
  box.querySelector(".reload").addEventListener("click", loadThemes);

  this.setView = (view) => {
    look = view.look;
    for (const name of ["text", "font", "opacity"]) {
      const input = field(name);
      // The field being used is ahead of the program; writing to it would move the cursor.
      if (input !== document.activeElement && input.value !== String(look[name])) input.value = look[name];
    }
    fillSlider(field("opacity"));
    for (const [i, button] of swatches.entries()) button.ariaPressed = String(COLORS[i] === look.color);
    ownLabel.ariaPressed = String(!COLORS.includes(look.color));
    if (own !== document.activeElement) own.value = look.color;
    stage.setView(view);
    for (const { info, button, stage } of tiles) {
      button.ariaPressed = String(info.id === look.theme);
      stage.setView({ look: { ...look, scale: 1, opacity: 1 }, theme: info.theme });
    }
    const info = themes.find((theme) => theme.id === look.theme);
    box.querySelector(".theme-note").textContent = !info
      ? t("look.missing")
      : info.error
        ? `${t("look.broken")} ${info.error}`
        : info.author && info.author !== "HeartDeck"
          ? `${t("look.author")} ${info.author}`
          : "";
  };
  // Nobody sees the other tabs, so nothing moves there.
  this.show = (state) => stage.show(box.offsetParent && !document.hidden ? state : null);
  this.listThemes = () => {
    tiles = themes.map((info) => {
      const host = make("div", { className: "stage" });
      const name = `${localized(info.name)}${info.error ? " ⚠" : ""}`;
      const button = make("button", { title: localized(info.description) || name }, host, make("span", { textContent: name }));
      button.addEventListener("click", () => save({ theme: info.id }));
      const stage = new Stage(host, { still: true });
      stage.show(EXAMPLE);
      return { info, button, stage };
    });
    box.querySelector(".themes").replaceChildren(...tiles.map(({ button }) => button));
  };
}

const lookEditors = [...document.querySelectorAll(".look")].map((box) => new LookEditor(box));

/** A string, or an object with a string per language. */
function localized(value) {
  if (value === null || typeof value !== "object") return String(value ?? "");
  return String(value[LANG] ?? value.en ?? Object.values(value)[0] ?? "");
}

let views = null;
function onViews(next) {
  views = next;
  for (const [i, place] of ["overlay", "obs"].entries()) lookEditors[i].setView(views[place]);
}

async function loadThemes() {
  themes = await window.__TAURI__.core.invoke("list_themes");
  for (const editor of lookEditors) editor.listThemes();
  if (views) onViews(views);
}

let lastHeart = { bpm: null };
/** Without a sensor the preview shows a calm example instead of dashes. */
function previewHeart(state = lastHeart) {
  lastHeart = state;
  for (const editor of lookEditors) editor.show(state.bpm === null ? EXAMPLE : state);
}
document.addEventListener("visibilitychange", () => previewHeart());
