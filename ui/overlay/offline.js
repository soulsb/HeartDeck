"use strict";

// Service worker of the OBS page. OBS often starts before HeartDeck; without this it would
// load an error page and never try again. A saved copy of the page loads instead and
// connects as soon as HeartDeck is running.
const CACHE = "heartdeck";
const FILES = ["./", "overlay.css", "font.woff2", "stage.js", "sound.js", "overlay.js"];

self.addEventListener("install", (event) => {
  self.skipWaiting();
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)));
});
self.addEventListener("activate", (event) => event.waitUntil(self.clients.claim()));

self.addEventListener("fetch", (event) => {
  if (new URL(event.request.url).pathname.startsWith("/api/")) return;
  event.respondWith(
    fetch(event.request).then(
      (response) => {
        const copy = response.clone();
        if (response.ok) event.waitUntil(caches.open(CACHE).then((cache) => cache.put(event.request, copy)));
        return response;
      },
      () => caches.match(event.request, { ignoreSearch: true }),
    ),
  );
});
