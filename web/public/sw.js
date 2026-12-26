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
  const fresh = async () => {
    const answer = await fetch(e.request);
    if (answer.ok) {
      const cache = await caches.open(CACHE);
      await cache.put(e.request, answer.clone());
      if (e.request.mode === "navigate") await tidy(cache, answer.clone());
    }
    return answer;
  };
  e.respondWith(
    (async () => {
      const kept = await caches.match(e.request, { ignoreSearch: true });
      if (named && kept) return kept;
      // A server error or a sign-in page from a bad network must not replace
      // a working kept copy, so only a good answer wins over it.
      return fresh().then(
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
