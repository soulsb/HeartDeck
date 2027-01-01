"use strict";

// Effects, the challenge, games and other programs: their rows on the pages "In game", "Stream"
// and "Settings".

for (const minutes of [15, 30, 60]) $("fx-rest-every").append(new Option(`${minutes} ${t("stats.m")}`, minutes));
$("game-penalty").placeholder = t("game.penalty_example");
$("events-cs2-row").hidden = MAC;

function onExtras(app) {
  const { alert, sound, challenge, rest } = app.effects;
  setField($("fx-limit"), alert.limit);
  $("fx-alert").checked = alert.on;
  $("fx-sound").checked = sound.overlay;
  $("fx-sound-obs").checked = sound.obs;
  $("fx-only-high").checked = sound.only_high;
  for (const row of document.querySelectorAll(".fx-sound")) row.hidden = !sound.overlay && !sound.obs;
  setField($("fx-volume"), sound.volume);
  fillSlider($("fx-volume"));
  $("fx-rest").checked = rest.on;
  $("fx-rest-row").hidden = !rest.on;
  $("fx-rest-every").value = rest.every_min;
  setField($("game-limit"), challenge.limit);
  setField($("game-minutes"), challenge.minutes);
  setField($("game-penalty"), challenge.penalty);
  onChallenge(app.show.challenge);

  $("link-vrchat").checked = app.links.vrchat;
  $("link-discord").checked = app.links.discord;
  $("link-discord-row").hidden = !app.links.discord_possible;
  onTwitch(app.links);
  for (const game of ["cs2", "dota", "lol", "geometry_dash", "roblox"]) $(`events-${game}`).checked = app.events[game];
  for (const game of ["cs2", "dota"]) if (app.events[game]) $(`events-${game}-note`).textContent = t("events.on");
  $("events-geometry_dash-note").textContent = t(app.events.geometry_dash_seen ? "events.mod_on" : "events.mod");
  $("events-steam").hidden = !app.events.dota;
  listGames(app.games, app.game);
}

// Effects

/** Changes one group of the effects and leaves the others as they are. */
function setEffects(group, change) {
  const effects = structuredClone(app.effects);
  Object.assign(effects[group], change);
  // The answer of the program comes later, and the next change must not undo this one.
  app.effects = effects;
  invoke("set_effects", { effects });
}
const onSwitch = (id, group, name) => $(id).addEventListener("change", (e) => setEffects(group, { [name]: e.target.checked }));
onSwitch("fx-alert", "alert", "on");
onSwitch("fx-sound", "sound", "overlay");
onSwitch("fx-sound-obs", "sound", "obs");
onSwitch("fx-only-high", "sound", "only_high");
onSwitch("fx-rest", "rest", "on");
const onNumber = (id, group, name) =>
  $(id).addEventListener("input", ({ target }) => {
    // A half-typed number is not a setting yet.
    if (target.value && target.checkValidity()) setEffects(group, { [name]: Math.round(Number(target.value)) });
  });
onNumber("fx-limit", "alert", "limit");
onNumber("game-limit", "challenge", "limit");
onNumber("game-minutes", "challenge", "minutes");
// Left half-typed, the field shows the number that is in use.
for (const id of ["fx-limit", "game-limit", "game-minutes"]) $(id).addEventListener("blur", () => onExtras(app));
$("fx-rest-every").addEventListener("change", (e) => setEffects("rest", { every_min: Number(e.target.value) }));
$("fx-volume").addEventListener("input", (e) => {
  fillSlider(e.target);
  setEffects("sound", { volume: Number(e.target.value) });
});
$("game-penalty").addEventListener("change", (e) => setEffects("challenge", { penalty: e.target.value }));

// Challenge

let challengeNow = null;
function onChallenge(challenge) {
  challengeNow = challenge;
  const phase = challenge?.phase;
  const going = phase === "running" || phase === "paused";
  $("game-status").textContent = t(`game.${phase ?? "ready"}`).replace("{t}", clock((challenge?.left_s ?? 0) * 1000));
  $("game-start").textContent = t(going ? "game.stop" : challenge ? "game.hide" : "game.start");
  $("game-start").classList.toggle("primary", !challenge);
  const played = challenge ? challenge.won + challenge.lost : 0;
  $("game-score").textContent = played ? t("game.score").replace("{w}", challenge.won).replace("{l}", challenge.lost) : "";
  $("game-forget").hidden = !played;
}
$("game-start").addEventListener("click", async () => {
  // The penalty is saved when its field is left, and that may be this very click.
  await invoke("set_effects", { effects: app.effects });
  invoke(challengeNow ? "stop_challenge" : "start_challenge");
});
$("game-forget").addEventListener("click", () => invoke("forget_score"));

// Twitch

function onTwitch({ twitch_possible, twitch }) {
  $("twitch").hidden = !twitch_possible;
  $("twitch-on").checked = !["off", "refused"].includes(twitch.state);
  $("twitch-code-row").hidden = twitch.state !== "code";
  $("twitch-code").textContent = twitch.code ?? "";
  $("twitch-status").textContent =
    twitch.state === "connected"
      ? `${t("twitch.connected")} ${twitch.login}`
      : t({ connecting: "twitch.connecting", refused: "twitch.refused" }[twitch.state] ?? "twitch.note");
}
$("twitch-on").addEventListener("change", (e) => invoke("set_twitch", { on: e.target.checked }));
$("twitch-open").addEventListener("click", () => invoke("open_twitch"));

// Other programs

$("link-vrchat").addEventListener("change", (e) => invoke("set_vrchat", { on: e.target.checked }));
$("link-discord").addEventListener("change", (e) => invoke("set_discord", { on: e.target.checked }));

// Games

const listGames = onceFor((games, now) => {
  const rows = games.map(({ program, name }) => {
    const input = make("input", { type: "text", value: name, maxLength: 60, ariaLabel: t("games.name") });
    input.addEventListener("change", () => invoke("add_game", { program, name: input.value }));
    const remove = make("button", { textContent: t("games.remove") });
    remove.addEventListener("click", () => invoke("remove_game", { program }));
    return make("li", { className: "item" }, make("span", { className: "label" }, input, make("small", { textContent: program })), remove);
  });
  if (now || !rows.length) {
    rows.unshift(make("li", { className: "item quiet", textContent: now ? `${t("games.now")}: ${now}` : t("games.none") }));
  }
  $("games").replaceChildren(...rows);
});
$("games-add").addEventListener("click", async () => {
  const list = $("programs");
  list.hidden = !list.hidden;
  if (list.hidden) return;
  list.replaceChildren(make("li", { className: "item quiet", textContent: t("games.pick") }));
  for (const { program, name } of await invoke("list_programs")) {
    const button = make("button", { textContent: t("games.choose") });
    button.addEventListener("click", () => {
      list.hidden = true;
      invoke("add_game", { program, name });
    });
    list.append(make("li", { className: "item" }, make("span", { className: "label", textContent: name }), button));
  }
});

$("events-lol").addEventListener("change", (e) => invoke("set_lol_events", { on: e.target.checked }));
$("events-geometry_dash").addEventListener("change", (e) => invoke("set_geometry_dash", { on: e.target.checked }));
$("events-roblox").addEventListener("change", (e) => invoke("set_roblox", { on: e.target.checked }));
for (const game of ["cs2", "dota"]) {
  $(`events-${game}`).addEventListener("change", async ({ target }) => {
    const note = $(`events-${game}-note`);
    try {
      const found = await invoke("set_game_events", { game, on: target.checked });
      note.textContent = t(!found ? "events.missing" : target.checked ? "events.on" : "events.file");
      if (!found) target.checked = false;
    } catch (error) {
      note.textContent = `${t("stats.failed")} ${error}`;
      target.checked = app.events[game];
    }
  });
}
