"use strict";

// The "Settings" page and the guide of the first run.

for (const node of document.querySelectorAll("[data-system=windows]")) node.hidden = !WINDOWS;
$("close-to-tray-text").textContent = t(MAC ? "options.menu_bar" : "options.tray");

/** A field that is being typed into is left alone. */
function setField(input, value) {
  if (input !== document.activeElement) input.value = value;
}
const maxBy = [...document.querySelectorAll("[name=max-by]")];
const appearances = [...document.querySelectorAll("[name=appearance]")];
const accents = ["green", "red", "blue", "orange"].map((accent) => {
  const button = make("button", { ariaLabel: t(`options.accents.${accent}`) });
  button.dataset.accent = accent;
  button.setAttribute("role", "radio");
  button.addEventListener("click", () => invoke("set_accent", { accent }));
  return button;
});
$("accents").append(...accents);
function onOptions(app) {
  const { max_hr, max_bpm, record } = app;
  for (const radio of maxBy) radio.checked = radio.value === max_hr.by;
  $("age-row").hidden = max_hr.by !== "age";
  $("own-row").hidden = max_hr.by !== "own";
  setField($("age"), max_hr.age ?? ($("age").value || 30));
  setField($("own-max"), max_hr.bpm ?? ($("own-max").value || max_bpm));
  $("max-hr").textContent = `${max_bpm} ${t("bpm")}`;
  $("record").checked = record;
  $("language").value = app.language_chosen ?? "";
  for (const radio of appearances) radio.checked = radio.value === (app.appearance ?? "");
  for (const button of accents) button.ariaChecked = String(button.dataset.accent === app.accent);
  useAppearance(app);
  $("autostart").checked = app.autostart;
  $("close-to-tray").checked = app.close_to_tray;
  $("check-updates").checked = app.check_updates;
  checkUpdates();
  $("exclusive").hidden = !app.exclusive_game;
  $("hotkey").textContent = showKeys(app.hotkeys.edit);
  $("hotkey-hint").hidden = !app.hotkeys.edit || Boolean(app.hotkey_errors.edit);
  if (!capturing) listHotkeys();
  showGuide();
}
function saveMaxHr() {
  const by = maxBy.find((radio) => radio.checked).value;
  const input = $(by === "age" ? "age" : "own-max");
  // A half-typed number is not a setting yet.
  if (!input.checkValidity() || !input.value) return;
  const value = Math.round(Number(input.value));
  invoke("set_max_hr", { maxHr: by === "age" ? { by, age: value } : { by, bpm: value } });
}
for (const input of [...maxBy, $("age"), $("own-max")]) input.addEventListener("input", saveMaxHr);
$("record").addEventListener("change", (e) => invoke("set_recording", { on: e.target.checked }));

$("language").addEventListener("change", (e) => invoke("set_language", { language: e.target.value || null }));
for (const radio of appearances) {
  radio.addEventListener("change", () => invoke("set_appearance", { appearance: radio.value || null }));
}
$("autostart").addEventListener("change", (e) => invoke("set_autostart", { on: e.target.checked }));
$("close-to-tray").addEventListener("change", (e) => invoke("set_close_to_tray", { on: e.target.checked }));
$("check-updates").addEventListener("change", (e) => invoke("set_check_updates", { on: e.target.checked }));
for (const button of document.querySelectorAll("[data-link]")) {
  button.addEventListener("click", () => invoke("open_link", { link: button.dataset.link }));
}
$("save-log").addEventListener("click", async () => {
  try {
    if (await invoke("save_log")) $("log-note").textContent = t("options.log_saved");
  } catch (error) {
    $("log-note").textContent = `${t("stats.failed")} ${error}`;
  }
});

const DAY = 24 * 60 * 60 * 1000;
/** Is `a` a later version than `b`? Both look like "1.2.3". */
function newer(a, b) {
  const [x, y] = [a, b].map((version) => version.split(".").map(Number));
  const i = x.findIndex((n, i) => n !== (y[i] ?? 0));
  return i >= 0 && x[i] > (y[i] ?? 0);
}
/** Asks at most once a day; between the questions the last answer is used. */
async function checkUpdates() {
  const show = () => {
    const latest = localStorage.getItem("latest");
    $("update").hidden = !app.check_updates || !latest || !newer(latest, app.version);
    $("update-text").textContent = t("update.ready").replace("{v}", latest);
  };
  show();
  if (!app.check_updates || Date.now() - Number(localStorage.getItem("asked")) < DAY) return;
  localStorage.setItem("asked", Date.now());
  try {
    const answer = await fetch("https://api.github.com/repos/soulsb/HeartDeck/releases/latest");
    const version = answer.ok ? (await answer.json()).tag_name?.replace(/^v/, "") : null;
    if (/^\d+(\.\d+)*$/.test(version ?? "")) localStorage.setItem("latest", version);
  } catch {
    // No internet is not a problem: the question is repeated tomorrow.
  }
  show();
}
// The program may run for weeks.
setInterval(() => app && checkUpdates(), DAY / 24);

/** "Control+Alt+KeyH" → "Ctrl + Alt + H" */
function showKeys(keys) {
  const names = MAC
    ? { Control: "⌃ Control", Alt: "⌥ Option", Shift: "⇧ Shift", Super: "⌘ Command" }
    : { Control: "Ctrl", Super: "Win" };
  return keys
    .split("+")
    .map((key) => names[key] ?? key.replace(/^(Key|Digit)/, "").replace(/^Numpad/, "Num ").replace(/^Arrow/, ""))
    .join(" + ");
}

/** The action whose new combination is being pressed. */
let capturing = null;
let captureNote = null;

function capture(action) {
  if (Boolean(action) !== Boolean(capturing)) invoke("pause_hotkeys", { on: Boolean(action) });
  capturing = action;
  captureNote = null;
  listHotkeys();
}

function listHotkeys() {
  $("hotkeys").replaceChildren(
    ...["edit", "toggle", "challenge", "tilt"].map((action) => {
      const keys = app.hotkeys[action];
      const now = capturing === action;
      const note = now ? captureNote : app.hotkey_errors[action] && "taken";
      const change = make("button", { textContent: t(now ? "options.press" : "options.change"), ariaPressed: String(now) });
      change.addEventListener("click", () => capture(now ? null : action));
      const clear = make("button", { textContent: t("options.clear"), hidden: !keys || now });
      clear.addEventListener("click", () => invoke("set_hotkeys", { hotkeys: { ...app.hotkeys, [action]: "" } }));
      const row = make(
        "li",
        {},
        make(
          "span",
          { className: "label" },
          t(`options.${action}`),
          make("span", { className: "problem", role: "status", textContent: note ? t(`options.${note}`) : "" }),
        ),
        make("kbd", { textContent: keys ? showKeys(keys) : t("options.none") }),
        change,
        clear,
      );
      if (now) queueMicrotask(() => change.focus());
      return row;
    }),
  );
}

addEventListener("blur", () => capturing && capture(null));
addEventListener(
  "keydown",
  (e) => {
    if (!capturing) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.code === "Escape") return capture(null);
    if (/^(Control|Alt|Shift|Meta|OS)/.test(e.code) || !e.code) return;
    const modifiers = [e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
    const keys = [...modifiers, e.code].join("+");
    // A single letter would stop working in every other program.
    if (!e.ctrlKey && !e.altKey && !e.metaKey && !/^F\d+$/.test(e.code)) captureNote = "modifier";
    else if (Object.entries(app.hotkeys).some(([action, used]) => action !== capturing && used === keys)) captureNote = "same";
    else {
      const hotkeys = { ...app.hotkeys, [capturing]: keys };
      capturing = null;
      invoke("set_hotkeys", { hotkeys });
      return;
    }
    listHotkeys();
  },
  true,
);

// The guide leads through the real tabs instead of having a copy of every control.
const STEPS = ["pulse", "game", "stream"];
let step = Number(sessionStorage.getItem("step") ?? 0);

function showGuide() {
  const on = !app.onboarded;
  $("guide").hidden = $("guide-bar").hidden = !on;
  document.body.classList.toggle("guided", on);
  if (!on) return;
  $("guide-title").textContent = t(`guide.${step + 1}`);
  $("guide-text").textContent = t(`guide.text${step + 1}`);
  $("guide-dots").ariaLabel = t("guide.step").replace("{n}", step + 1);
  for (const [i, dot] of [...$("guide-dots").children].entries()) dot.classList.toggle("on", i === step);
  $("guide-back").hidden = step === 0;
  // Without a sensor the way on is open too, but the button to press first is the other one.
  const later = step === 0 && app.source === null;
  $("guide-next").textContent = t(step === 2 ? "guide.done" : later ? "guide.later" : "guide.next");
  $("guide-next").classList.toggle("primary", !later);
  if ($(STEPS[step]).hidden) openTab(STEPS[step]);
}
function goTo(next) {
  step = next;
  sessionStorage.setItem("step", step);
  showGuide();
}
async function endGuide() {
  await invoke("set_onboarded", { on: true });
  goTo(0);
  openTab("pulse");
}
$("guide-back").addEventListener("click", () => goTo(step - 1));
$("guide-next").addEventListener("click", () => (step === 2 ? endGuide() : goTo(step + 1)));
$("guide-again").addEventListener("click", () => invoke("set_onboarded", { on: false }));
