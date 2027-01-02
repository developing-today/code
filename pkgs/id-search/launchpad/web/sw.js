// Service worker: precache shell, background-refresh the catalog delta,
// serve search data stale-while-revalidate. Index build itself runs in a
// Web Worker (index-worker.js) so keypresses never block on parsing.
const SHELL="launchpad-shell-v1", DATA="launchpad-data-v1";
const SHELL_FILES=["./","./index.html","./app.js","./search-core.js","./styles.css","./manifest.webmanifest"];
self.addEventListener("install",e=>e.waitUntil(
  caches.open(SHELL).then(c=>c.addAll(SHELL_FILES)).then(()=>self.skipWaiting())));
self.addEventListener("activate",e=>e.waitUntil((async()=>{
  for(const k of await caches.keys()) if(![SHELL,DATA].includes(k)) await caches.delete(k);
  await self.clients.claim(); })()));
// Background Sync (Chromium) + periodicSync where granted; page also
// triggers refreshCatalog() on visibility/online as the portable fallback.
self.addEventListener("sync",e=>{ if(e.tag==="catalog-delta") e.waitUntil(refreshCatalog()); });
self.addEventListener("periodicsync",e=>{ if(e.tag==="catalog-delta") e.waitUntil(refreshCatalog()); });
async function refreshCatalog(){
  const cache=await caches.open(DATA);
  const prev=await cache.match("/api/catalog?since"); // holds {cursor} marker in prod
  const res=await fetch("/api/catalog/delta",{headers:prev?{"If-None-Match":prev.headers.get("etag")||""}:{}});
  if(res.ok){ await cache.put("/api/catalog/delta",res.clone());
    for(const c of await self.clients.matchAll()) c.postMessage({type:"catalog-delta-ready"}); }
}
self.addEventListener("fetch",e=>{
  const url=new URL(e.request.url);
  if(url.pathname.startsWith("/api/search")) return; // server query: network-only, never cached raw
  if(url.pathname.startsWith("/api/catalog")){ // stale-while-revalidate
    e.respondWith(caches.open(DATA).then(async c=>{
      const hit=await c.match(e.request);
      const net=fetch(e.request).then(r=>{ if(r.ok) c.put(e.request,r.clone()); return r; })
                             .catch(()=>hit);
      return hit||net; })); return; }
  e.respondWith(caches.match(e.request).then(hit=>hit||fetch(e.request))); // shell cache-first
});
