// Opens Bloop without waiting for the network. Named builds never change, so
// they come from the cache; the page itself is checked for a newer version.
// A new version waits until every Bloop window is closed, so an update never
// takes over a page while files are moving. It applies on the next launch.
// Only the app's own files are kept here, never anything sent or received.
const CACHE = "bloop-1";
self.addEventListener("fetch", (e) => {
  const url = new URL(e.request.url);
  if (e.request.method !== "GET" || !url.href.startsWith(registration.scope))
    return;
  const named = url.pathname.includes("/assets/");
  const page = e.request.mode === "navigate";
  const fresh = async (cache) => {
    // The host may let a page be reused for minutes; ask it again each time,
    // so a new version shows on the next launch.
    const answer = await (page
      ? fetch(url.href, { cache: "no-cache", redirect: "manual" })
      : fetch(e.request));
    if (answer.ok) {
      // One copy of a page, whatever query its link carried.
      const key = page ? new Request(url.origin + url.pathname) : e.request;
      await cache.put(key, answer.clone());
      if (page) await tidy(cache, answer.clone());
    }
    return answer;
  };
  e.respondWith(
    (async () => {
      // Only this cache: the host may hold other projects' caches too.
      const cache = await caches.open(CACHE);
      const kept = await cache.match(e.request, { ignoreSearch: true });
      if (named && kept) return kept;
      // A server error or a sign-in page from a bad network must not replace
      // a working kept copy, so only a good answer wins over it.
      return fresh(cache).then(
        (answer) => (kept && !answer.ok ? kept : answer),
        (error) => {
          if (kept) return kept;
          throw error;
        },
      );
    })(),
  );
});
/** Forget builds older than the one before this. */
async function tidy(cache, page) {
  const entry = (await page.text()).match(/assets\/index-[\w-]+\.js/)?.[0];
  const builds = (await cache.keys()).filter((r) => r.url.includes("/assets/"));
  if (!entry || builds.length < 20) return;
  if (!builds.some((r) => r.url.endsWith(entry)))
    await Promise.all(builds.map((r) => cache.delete(r)));
}
// A computer asked the phone's notification service to show that something
// waits. The request carries nothing, and anything in one is ignored, so these
// words are always the same. Only for someone who turned this on.
self.addEventListener("push", (e) =>
  e.waitUntil(
    registration.showNotification("Bloop", {
      body: "Something is waiting for you. Open Bloop to get it.",
      tag: "bloop",
      icon: "icon-192.png",
    }),
  ),
);
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  e.waitUntil(
    (async () => {
      const open = await clients.matchAll({
        type: "window",
        includeUncontrolled: true,
      });
      // Other projects may be open at the same host.
      const ours = open.find((c) => c.url.startsWith(registration.scope));
      return ours ? ours.focus() : clients.openWindow(registration.scope);
    })(),
  );
});
