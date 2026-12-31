"use strict";

// "How it looks" block. There is one for the window above the game and one for OBS.

const lookEditors = [...document.querySelectorAll(".look")].map((box) => new LookEditor(box));
let themes = [];

function LookEditor(box) {
  const { place } = box.dataset;
  box.append(document.getElementById("look").content.cloneNode(true));
  translate(box);
  const field = (name) => box.querySelector(`[name="${name}"]`);
  const names = ["theme", "color", "text", "font", "scale", "opacity"];
  const preview = box.querySelector(".preview");
  const stage = new Stage(box.querySelector(".stage"));
  let look = null;

  const save = (change) => {
    look = { ...look, ...change };
    window.__TAURI__.core.invoke("set_look", { place, look });
  };
  for (const name of names) {
    const input = field(name);
    // "input" rather than "change": the overlay follows the slider while it moves.
    input.addEventListener("input", () => save({ [name]: input.type === "range" ? Number(input.value) : input.value }));
  }

  const setGround = (ground) => {
    preview.dataset.ground = ground;
    for (const b of box.querySelectorAll("[data-ground]:not(.preview)")) b.ariaPressed = String(b.dataset.ground === ground);
  };
  for (const button of box.querySelectorAll("button[data-ground]")) {
    button.addEventListener("click", () => setGround(button.dataset.ground));
  }
  setGround("dark");

  box.querySelector(".defaults").addEventListener("click", () => {
    save({ color: "#ff3b52", text: "#ffffff", font: "", scale: 1, opacity: 1 });
  });
  box.querySelector(".create").addEventListener("click", async () => {
    const theme = await window.__TAURI__.core.invoke("create_theme");
    await loadThemes();
    save({ theme });
  });
  box.querySelector(".folder").addEventListener("click", () => window.__TAURI__.core.invoke("open_themes"));
  box.querySelector(".reload").addEventListener("click", loadThemes);

  this.setView = (view) => {
    look = view.look;
    for (const name of names) {
      const input = field(name);
      // The field being used is ahead of the program; writing to it would move the cursor.
      if (input !== document.activeElement && input.value !== String(look[name])) input.value = look[name];
    }
    stage.setView(view);
    const info = themes.find((theme) => theme.id === look.theme);
    box.querySelector(".theme-note").textContent = !info
      ? t("look.missing")
      : info.error
        ? `${t("look.broken")} ${info.error}`
        : [localized(info.description), info.author && info.author !== "HeartDeck" && `${t("look.author")} ${info.author}`]
            .filter(Boolean)
            .join(". ");
  };
  // Nobody sees the other tabs, so nothing moves there.
  this.show = (state) => stage.show(box.offsetParent && !document.hidden ? state : null);
  this.listThemes = () => {
    field("theme").replaceChildren(
      ...themes.map((theme) => new Option(`${localized(theme.name)}${theme.error ? " ⚠" : ""}`, theme.id)),
    );
    if (look) field("theme").value = look.theme;
  };
}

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
  const example = { status: "connected", bpm: 78, zone: 1, percent: 42, battery: 80, device: "" };
  for (const editor of lookEditors) editor.show(state.bpm === null ? example : state);
}
document.addEventListener("visibilitychange", () => previewHeart());
