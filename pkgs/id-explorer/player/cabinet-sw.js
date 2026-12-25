// portable.mjs appends a trusted manifest for the same release of ID-Midway.html.
const name = "id-player-midway-v1";
const source = "/try/midway.download";

self.addEventListener("install", event => event.waitUntil(self.skipWaiting()));
self.addEventListener("activate", event => event.waitUntil((async () => {
  const current = Number(name.split("-v").at(-1));
  for (const key of await caches.keys()) {
    const owned = /^id-player-midway-v([0-9]+)$/.exec(key);
    if (owned && key !== name && Number(owned[1]) < current) await caches.delete(key);
  }
  await self.clients.claim();
})()));

async function saveCollection() {
  const response = await fetch(source, {
    credentials:"omit", referrerPolicy:"no-referrer", redirect:"error", cache:"no-store",
  });
  if (response.status !== 200 || response.type !== "basic") throw Error("No release");
  const data = await response.arrayBuffer();
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256",data));
  if (Array.from(digest).join() !== release.digest.join()) throw Error("Mismatched release");
  // Store one complete release atomically. Do not persist cookies, HTTP headers
  // or a personalized Launchpad document. Removal only affects this one key.
  const cache = await caches.open(name);
  await cache.put(source,new Response(data,{headers:{"X-Games":release.games.join(","),"X-Script":release.script}}));
}

self.addEventListener("message", event => {
  const port = event.ports[0];
  if (!port || event.data !== "keep-midway" || event.origin !== self.location.origin) return;
  event.waitUntil(saveCollection().then(()=>port.postMessage(true),()=>port.postMessage(false)));
});

async function offline(id) {
  const pack = await caches.match(source,{cacheName:name});
  if (!pack || !pack.headers.get("X-Games")?.split(",").includes(id)) return Response.error();
  const hash = pack.headers.get("X-Script");
  if (!/^[a-zA-Z0-9+/]{43}=$/.test(hash)) return Response.error();
  // The opaque origin denies access to host storage, cookies, service workers,
  // parent DOM and account-scoped saves even when credentials change offline.
  return new Response(pack.body,{headers:{
    "Content-Type":"text/html; charset=utf-8",
    "Cache-Control":"no-store",
    "Referrer-Policy":"no-referrer",
    "Content-Security-Policy":"sandbox allow-scripts; default-src 'none'; script-src 'sha256-"+hash+
      "' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'; frame-ancestors "+self.location.origin,
  }});
}

self.addEventListener("fetch", event => {
  const { request } = event;
  if (request.method !== "GET" || request.mode !== "navigate") return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin || url.pathname !== "/try/player/") return;
  const id = /^\?app=([a-z0-9-]+)(?:&cabinet=1)?$/.exec(url.search)?.[1];
  if (!id || !release.games.includes(id)) return;
  // HTTP errors, including access revocations, always win over the cache.
  event.respondWith(fetch(request).catch(()=>offline(id)));
});
