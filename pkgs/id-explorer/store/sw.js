// Offline shell and stale-while-revalidate asset cache for ID Launchpad Store/community UI.
// Never intercept APIs, authentication, downloads, WebSockets, or override targets.
// Note: /try/player/ is intentionally bypassed below (see fetch handler), and build-time
// modules (store/runtime.mjs, player/midway.mjs) are not precached here.
const SHELL_CACHE = "id-launchpad-shell-v11";
const ASSET_CACHE = "id-launchpad-assets-v5";

const PRECACHE_URLS = [
  "/try/store/",
  "/try/graph/",
  "/try/",
  "/try/community/activity.mjs",
  "/try/community/appearance.css",
  "/try/community/appearance.mjs",
  "/try/community/audio.css",
  "/try/community/audio.mjs",
  "/try/community/follow.css",
  "/try/community/id-links.mjs",
  "/try/community/id-open.css",
  "/try/community/id-open.mjs",
  "/try/community/palette.mjs",
  "/try/community/panel.css",
  "/try/community/people.mjs",
  "/try/community/presence.mjs",
  "/try/community/recents.mjs",
  "/try/community/refresh.mjs",
  "/try/community/target.mjs",
  "/try/store/store.css",
  "/try/store/store.mjs",
  "/try/store/search.mjs",
  "/try/services/atlas-notes/bm25.mjs",
  "/try/store/account.mjs",
  "/try/store/device-id.mjs",
  "/try/store/pairing-recovery.mjs",
  "/try/store/publish.css",
  "/try/store/publish.mjs",
  "/try/store/collections.mjs",
  "/try/store/showcase.mjs",
  "/try/store/wasm-preview.mjs",
  "/try/store/manifest.webmanifest",
  "/try/store/icon.svg",
  "/try/store/cabinet-icons/genres/default.svg",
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
const MAX_PATH_DECODE_ROUNDS = 4;

function isStaticAsset(pathname) {
  return pathname.toLowerCase() !== "/try/store/sw.js" && STATIC_ASSET_RE.test(pathname);
}

function decodePathSafely(pathname) {
  let decoded = pathname;
  for (let i = 0; i < MAX_PATH_DECODE_ROUNDS && decoded.includes("%"); i++) {
    try {
      const next = decodeURIComponent(decoded);
      if (next === decoded) break;
      decoded = next;
    } catch {
      return null;
    }
  }
  if (decoded.includes("%")) return null;
  if (decoded.includes("\\")) return null;
  const normalized = decoded.replace(/\/+/g, "/");
  if (normalized.split("/").some((seg) => seg === "." || seg === "..")) return null;
  return normalized;
}

function isPrivateOrNoStore(response) {
  const cc = (response.headers.get("cache-control") || "").toLowerCase();
  return /(?:^|[,\s])(?:no-store|private)(?:$|[=,\s])/.test(cc);
}

function hasSensitiveVary(response) {
  const vary = (response.headers.get("vary") || "").toLowerCase();
  return vary.split(",").some((part) => {
    const token = part.trim();
    return token === "cookie" || token === "authorization" || token === "*";
  });
}

function isScannableMarkup(response) {
  const ct = (response.headers.get("content-type") || "").toLowerCase();
  return ct.includes("html") || ct.includes("xml") || !ct;
}

const NAMED_ENTITIES = {
  amp: "&",
  quot: '"',
  apos: "'",
  equals: "=",
  tab: "\t",
  newline: "\n",
};

function decodeHtmlEntities(text) {
  let out = text;
  for (let round = 0; round < 4; round++) {
    const next = out
      .replace(/&(amp|quot|apos|equals|tab|newline);?/gi, (_m, name) => NAMED_ENTITIES[name.toLowerCase()] || _m)
      .replace(/&#x([0-9a-f]+);?/gi, (_m, hex) => {
        const cp = parseInt(hex, 16);
        return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff)
          ? String.fromCodePoint(cp)
          : "\ufffd";
      })
      .replace(/&#(\d+);?/g, (_m, dec) => {
        const cp = parseInt(dec, 10);
        return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff && !(cp >= 0xd800 && cp <= 0xdfff)
          ? String.fromCodePoint(cp)
          : "\ufffd";
      });
    if (next === out) break;
    out = next;
  }
  return out;
}

function hasPersonalizedSaves(text) {
  return /data-private-saves\s*=\s*["']?\s*u-/i.test(decodeHtmlEntities(text));
}

function isBypassed(request, url, decodedPath) {
  if (request.method !== "GET") return true;
  if (url.origin !== self.location.origin) return true;
  if (decodedPath === null) return true;
  const rawLower = url.pathname.toLowerCase();
  const decodedLower = decodedPath.toLowerCase();
  if (rawLower !== "/try" && !rawLower.startsWith("/try/")) return true;
  if (decodedLower !== "/try" && !decodedLower.startsWith("/try/")) return true;
  if (rawLower.endsWith(".download") || decodedLower.endsWith(".download")) return true;
  if (request.headers.get("upgrade")) return true;
  if (DYNAMIC_PREFIXES.some((prefix) => rawLower.startsWith(prefix) || decodedLower.startsWith(prefix))) return true;
  if (OVERRIDE_KEYS.some((key) => url.searchParams.has(key))) return true;
  return false;
}

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches
      .open(SHELL_CACHE)
      .then((cache) =>
        Promise.allSettled(
          PRECACHE_URLS.map(async (path) => {
            const req = new Request(new URL(path, self.location.origin).href, {
              cache: "reload",
              credentials: "omit",
              redirect: "error",
            });
            const res = await fetch(req);
            if (!res || !res.ok || res.redirected || res.type !== "basic" || hasSensitiveVary(res)) return;
            if (isScannableMarkup(res)) {
              const text = await res
                .clone()
                .text()
                .catch(() => null);
              if (text === null || hasPersonalizedSaves(text)) return;
            }
            await cache.put(req, res);
          }),
        ),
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
  const decodedPath = decodePathSafely(url.pathname);
  if (isBypassed(request, url, decodedPath)) return;
  const decodedLower = decodedPath.toLowerCase();
  // The hosted player injects account-specific save namespaces. Never serve
  // an earlier ID's shell. Offline games have their own opt-in worker.
  if (decodedLower === "/try/player" || decodedLower.startsWith("/try/player/")) return;
  // Super manages its own unpersonalized shell cache (id-super-shell-*).
  if (decodedLower === "/try/super" || decodedLower.startsWith("/try/super/")) return;

  if (request.mode === "navigate") {
    event.respondWith(
      fetch(request)
        .then((response) => {
          if (
            response.ok &&
            !response.redirected &&
            response.type === "basic" &&
            !isPrivateOrNoStore(response) &&
            !hasSensitiveVary(response)
          ) {
            const copy = response.clone();
            event.waitUntil(
              (async () => {
                if (isScannableMarkup(copy)) {
                  const text = await copy
                    .clone()
                    .text()
                    .catch(() => null);
                  if (text === null || hasPersonalizedSaves(text)) return;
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
          const fallbackPath = decodedPath.startsWith("/try/graph/") ? "/try/graph/" : "/try/store/";
          return (
            (await caches.match(fallbackPath, { cacheName: SHELL_CACHE })) ||
            (await caches.match("/try/", { cacheName: SHELL_CACHE })) ||
            Response.error()
          );
        }),
    );
    return;
  }

  if (isStaticAsset(decodedPath)) {
    event.respondWith(
      caches.open(ASSET_CACHE).then(async (cache) => {
        const cached = await cache.match(request);
        // Revalidate the UI and its shared registries together. Keep the
        // last good copy for network failures.
        const ui =
          /^\/try\/(?:store|community|system|platforms)\/.+\.(?:mjs|js|css)$/i.test(decodedPath) ||
          decodedPath === "/try/src/board-specs.mjs" ||
          decodedPath === "/try/src/vendored-cartridges.json";
        const update = fetch(request, ui ? { cache: "no-cache" } : undefined)
          .then((response) => {
            if (
              response.ok &&
              !response.redirected &&
              response.type === "basic" &&
              !isPrivateOrNoStore(response) &&
              !hasSensitiveVary(response)
            ) {
              cache.put(request, response.clone());
            }
            return response;
          })
          .catch(() => null);
        const shellFallback = () => caches.match(request, { cacheName: SHELL_CACHE });
        if (ui) return (await update) || cached || (await shellFallback()) || Response.error();
        if (cached) {
          event.waitUntil(update);
          return cached;
        }
        return (await update) || (await shellFallback()) || Response.error();
      }),
    );
  }
});
