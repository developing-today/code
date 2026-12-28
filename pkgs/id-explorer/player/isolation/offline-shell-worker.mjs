// Installed by a separately provisioned private origin. The manifest is
// bundled into the service worker. No postMessage or runtime route can
// add an asset or inject a personalized page into this cache.
const files = ["./","home.mjs","worker.mjs","decoder.wasm"];
const digest = async bytes=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),
  byte=>byte.toString(16).padStart(2,"0")).join("");
const check = ok=>{ if (!ok) throw Error("Offline shell unavailable"); };

export function startOfflineShell(worker,manifest,generation) {
  const base = new URL(worker.registration.scope);
  check(base.origin===worker.location.origin && base.pathname.endsWith("/private-offline/") &&
    !base.search && !base.hash && /^[a-f0-9]{64}$/.test(generation));
  const urls = new Map(files.map(file=>[new URL(file,base).href,manifest[file]]));
  const prefix = "id.offline-shell/v1:"+base.pathname+":";
  const name = prefix+generation;
  const request = url=>new Request(url,{ credentials:"omit",redirect:"manual",
    referrerPolicy:"no-referrer",cache:"no-store",mode:"same-origin" });

  async function verify(url,response,network) {
    const entry = urls.get(url);
    check(entry && response?.status===200 && !response.redirected &&
      (!network || (response.type==="basic" && response.url===url)));
    const headers = response.headers;
    const type = headers.get("content-type")?.split(";")[0].trim().toLowerCase();
    const vary = headers.get("vary")??"";
    check(type===entry.type && !vary.split(",").some(k=>/^(cookie|authorization|\*)$/i.test(k.trim())));
    if (network) check(!/\b(private|no-store)\b/i.test(headers.get("cache-control")??""));
    const size = Number(headers.get("content-length"));
    check(!size || size<=entry.length);
    const data = new Uint8Array(entry.length), reader = response.body.getReader();
    let n = 0;
    try {
      for (;;) {
        const { done,value } = await reader.read();
        if (done) break;
        check(n+value.length<=data.length);
        data.set(value,n);
        n+=value.length;
      }
    } finally { await reader.cancel().catch(()=>{}); }
    check(n===entry.length && await digest(data)===entry.sha256);
    // Never copy network headers, cookies, redirects or response metadata.
    return new Response(data,{ headers:entry.headers });
  }

  async function install() {
    if (worker.registration.active && (await worker.caches.keys()).includes(name))
      throw Error("Offline shell requires a new generation");
    const cache = await worker.caches.open(name);
    try {
      for (const url of urls.keys()) {
        const req = request(url);
        const verified = await verify(url,await worker.fetch(req),true);
        await cache.put(req,verified);
      }
    } catch (error) {
      await worker.caches.delete(name);
      throw error;
    }
  }

  async function load(url) {
    let response;
    try { response = await worker.fetch(request(url)); }
    catch {
      const saved = await worker.caches.match(url,{ cacheName:name });
      return verify(url,saved,false);
    }
    // Only transport loss permits fallback. Respect online refusals,
    // including missing or withdrawn assets, even with a full local copy.
    if (response.status>=400) return new Response(null,{ status:response.status });
    return verify(url,response,true);
  }

  worker.addEventListener("install",event=>event.waitUntil(install()));
  worker.addEventListener("activate",event=>event.waitUntil((async ()=>{
    for (const old of await worker.caches.keys())
      if (old.startsWith(prefix) && old!==name) await worker.caches.delete(old);
    await worker.clients.claim();
  })()));
  worker.addEventListener("fetch",event=>{
    const { request:req } = event;
    if (req.method!=="GET" || !urls.has(req.url) || ["authorization","range","upgrade"].some(key=>req.headers.has(key)))
      return;
    event.respondWith(load(req.url).catch(()=>Response.error()));
  });
}
