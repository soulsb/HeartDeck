"use strict";

// The "Big screen" page: the window for a workout and the link for a phoneNow.

$("big-open").addEventListener("click", () => invoke("open_big"));
$("phone-on").addEventListener("change", (e) => invoke("set_phone", { on: e.target.checked }));
$("phone-allow").textContent = t(MAC ? "big.allow_mac" : "big.allow_windows");
$("phone-firewall").textContent = t(MAC ? "big.help_mac" : "big.help_windows");
$("phone-qr").ariaLabel = t("big.scan");

let phoneNow = { on: false, links: [] };
/** The address whose code is on the page. The first one is the most likely to work. */
let phoneShown = null;
const phoneLink = () => phoneNow.links.find(({ url }) => url === phoneShown) ?? phoneNow.links[0];

function onPhone(next) {
  phoneNow = next;
  const { on, busy, port, clients, links } = phoneNow;
  $("phone-on").checked = on;
  $("phone-code").hidden = !links.length;
  $("phone-more").hidden = !on;
  $("phone-status").textContent = t(
    clients ? "big.connected" : busy ? "big.busy" : links.length ? "big.waiting" : port ? "big.no_network" : "big.starting",
  );
  $("phone-status").dataset.on = String(clients > 0);
  $("phone-other").hidden = links.length < 2;
  showCode();
}
function showCode() {
  if (!phoneNow.links.length) return;
  const { url, path, size } = phoneLink();
  // Four empty squares around the code are a part of it.
  $("phone-qr").setAttribute("viewBox", `-4 -4 ${size + 8} ${size + 8}`);
  $("phone-qr").firstElementChild.setAttribute("d", path);
  $("phone-link").textContent = url;
}
$("phone-other").addEventListener("click", () => {
  const { links } = phoneNow;
  phoneShown = links[(links.indexOf(phoneLink()) + 1) % links.length].url;
  showCode();
});
const phoneCopyLabel = (key) => ($("phone-copy").textContent = t(key));
phoneCopyLabel("big.copy");
$("phone-copy").addEventListener("click", async () => {
  await invoke("copy_phone_link", { index: phoneNow.links.indexOf(phoneLink()) });
  phoneCopyLabel("obs.copied");
  setTimeout(phoneCopyLabel, 1500, "big.copy");
});
twice($("phone-renew"), "big.renew", () => invoke("renew_phone_link"));
