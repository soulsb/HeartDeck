"use strict";

// The "Big screen" page: the window for a workout and the link for a phoneNow.

$("big-open").addEventListener("click", () => invoke("open_big"));
$("phone-on").addEventListener("change", (e) => invoke("set_phone", { on: e.target.checked }));
$("phone-allow").textContent = t(MAC ? "big.allow_mac" : "big.allow_windows");
$("phone-firewall").textContent = t(MAC ? "big.help_mac" : "big.help_windows");
$("phone-qr").ariaLabel = t("big.scan");
$("via-qr").ariaLabel = t("via.scan");
$("via-allow").textContent = $("phone-allow").textContent;

let phoneNow = { on: false, links: [], bridges: [] };
/** The address whose code is on the page. The first one is the most likely to work. */
let phoneShown = null;
const phoneLink = () => phoneNow.links.find(({ url }) => url === phoneShown) ?? phoneNow.links[0];

function onPhone(next) {
  phoneNow = next;
  const { on, busy, port, clients, links, bridges } = phoneNow;
  $("phone-on").checked = on;
  $("phone-code").hidden = !links.length;
  $("phone-more").hidden = !on;
  $("phone-status").textContent = t(
    clients ? "big.connected" : busy ? "big.busy" : links.length ? "big.waiting" : port ? "big.no_network" : "big.starting",
  );
  $("phone-status").dataset.on = String(clients > 0);
  $("phone-other").hidden = $("via-other").hidden = links.length < 2;
  const via = bridges.length ? t("via.connected").replace("{name}", bridges.join(", ")) : t(busy ? "big.busy" : links.length ? "big.waiting" : port ? "big.no_network" : "big.starting");
  if ($("via-status").textContent !== via) $("via-status").textContent = via;
  $("via-status").dataset.on = String(bridges.length > 0);
  $("via-qr").style.display = links.length ? "" : "none";
  showCode();
}
function showCode() {
  if (!phoneNow.links.length) return;
  const { url, path, size } = phoneLink();
  // Four empty squares around the code are a part of it.
  for (const code of document.querySelectorAll(".qr")) {
    code.setAttribute("viewBox", `-4 -4 ${size + 8} ${size + 8}`);
    code.firstElementChild.setAttribute("d", path);
  }
  $("phone-link").textContent = url;
}
const otherLink = () => {
  const { links } = phoneNow;
  phoneShown = links[(links.indexOf(phoneLink()) + 1) % links.length].url;
  showCode();
};
$("phone-other").addEventListener("click", otherLink);
$("via-other").addEventListener("click", otherLink);

// A sensor through the HeartDeck app on a phone. The same link and the same code.

let viaOpen = false;
function openVia(open) {
  viaOpen = open;
  $("via-code").hidden = !open;
  $("via-open").ariaExpanded = String(open);
  if (open && !phoneNow.on) invoke("set_phone", { on: true });
}
$("via-open").addEventListener("click", () => {
  openVia(!viaOpen);
  showPulse();
});
const phoneCopyLabel = (key) => ($("phone-copy").textContent = t(key));
phoneCopyLabel("big.copy");
$("phone-copy").addEventListener("click", async () => {
  await invoke("copy_phone_link", { index: phoneNow.links.indexOf(phoneLink()) });
  phoneCopyLabel("obs.copied");
  setTimeout(phoneCopyLabel, 1500, "big.copy");
});
twice($("phone-renew"), "big.renew", () => invoke("renew_phone_link"));
