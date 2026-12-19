// Offline shell and stale-while-revalidate asset cache for ID Launchpad.
// Never intercept APIs, authentication, downloads, WebSockets, or override targets.
const SHELL_CACHE = "id-launchpad-shell-v3";
const ASSET_CACHE = "id-launchpad-assets-v1";

const PRECACHE_URLS = [
  "/try/store/",
  "/try/graph/",
  "/try/",
  "/try/community/appearance.css",
  "/try/community/appearance.mjs",
  "/try/community/audio.css",
  "/try/community/audio.mjs",
  "/try/community/follow.css",
  "/try/community/palette.mjs",
  "/try/community/panel.css",
  "/try/community/target.mjs",
  "/try/store/manifest.webmanifest",
  "/try/store/icon.svg",
];

const OVERRIDE_KEYS = ["iroh_id", "iroh", "dns", "peer", "server", "graph"];
const DYNAMIC_PREFIXES = [
  "/try/graph/api",
  "/try/graph/live",
  "/try/store/api",
  "/try/store/auth",
  "/try/store/save-session",
  "/try/store/saves",
  "/try/community/profiles",
  "/try/community/circles",
  "/try/community/stream",
  "/try/pages/api",
  "/try/pair/",
  "/try/runs",
  "/try/replay-objects/",
  "/try/player/profile",
  "/try/player/progress",
  "/try/live/",
  "/try/reach/",
  "/try/haven/api",
  "/try/realms/api",
  "/try/garden/api",
  "/try/league/api",
];
const STATIC_ASSET_RE = /\.(?:mjs|js|css|wasm|json|svg|png|webmanifest)$/i;

function isStaticAsset(pathname) {
  return pathname !== "/try/store/sw.js" && STATIC_ASSET_RE.test(pathname);
}

function isPrivateOrNoStore(response) {
  const cc = (response.headers.get("cache-control") || "").toLowerCase();
  return /(?:^|[,\s])(?:no-store|private)(?:$|[=,\s])/.test(cc);
}

function isBypassed(request, url) {
  if (request.method !== "GET") return true;
  if (url.origin !== self.location.origin) return true;
  if (url.pathname !== "/try" && !url.pathname.startsWith("/try/")) return true;
  if (url.pathname.endsWith(".download")) return true;
  if (request.headers.get("upgrade")) return true;
  if (DYNAMIC_PREFIXES.some((prefix) => url.pathname.startsWith(prefix))) return true;
  if (OVERRIDE_KEYS.some((key) => url.searchParams.has(key))) return true;
  return false;
}

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(SHELL_CACHE)
      .then((cache) =>
        Promise.allSettled(PRECACHE_URLS.map((path) => cache.add(new Request(path, { cache: "reload" })))),
      )
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  const keep = new Set([SHELL_CACHE, ASSET_CACHE]);
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(
          keys
            .filter((key) => {
              // CacheStorage spans all scopes, including Super and other applications.
              const owned = /^id-launchpad-(shell|assets)-v([0-9]+)$/.exec(key);
              return (
                owned &&
                !keep.has(key) &&
                Number(owned[2]) < Number((owned[1] === "shell" ? SHELL_CACHE : ASSET_CACHE).split("-v").at(-1))
              );
            })
            .map((key) => caches.delete(key)),
        ),
      )
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (isBypassed(request, url)) return;
  // The hosted player injects account-specific save namespaces. Never serve
  // an earlier ID's shell. Offline games have their own opt-in worker.
  if (url.pathname === "/try/player" || url.pathname.startsWith("/try/player/")) return;
  // Super manages its own unpersonalized shell cache (id-super-shell-*).
  if (url.pathname === "/try/super" || url.pathname.startsWith("/try/super/")) return;

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (response.ok && response.type === "basic" && !isPrivateOrNoStore(response)) {
            const copy = response.clone();
            event.waitUntil(
              (async () => {
                const ct = (copy.headers.get("content-type") || "").toLowerCase();
                if (ct.includes("text/html") || !ct) {
                  const text = await copy.clone().text().catch(() => null);
                  if (text === null || /data-private-saves\s*=\s*["']?u-/i.test(text)) return;
                }
                const cache = await caches.open(SHELL_CACHE);
                await cache.put(request, copy);
              })(),
            );
          }
          return response;
        })
        .catch(async () => {
          const cached = await caches.match(request, { cacheName: SHELL_CACHE });
          if (cached) return cached;
          const fallbackPath = url.pathname.startsWith("/try/graph/") ? "/try/graph/" : "/try/store/";
          return (
            (await caches.match(fallbackPath, { cacheName: SHELL_CACHE })) ||
            (await caches.match("/try/", { cacheName: SHELL_CACHE })) ||
            Response.error()
          );
        }),
    );
    return;
  }

  if (isStaticAsset(url.pathname)) {
    event.respondWith(
      caches.open(ASSET_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        const update = fetch(request)
          .then((response) => {
            if (response.ok && response.type === "basic" && !isPrivateOrNoStore(response)) {
              cache.put(request, response.clone());
            }
            return response;
          })
          .catch(() => null);
        if (cached) {
          event.waitUntil(update);
          return cached;
        }
        return (await update) || Response.error();
      }),
    );
  }
});
