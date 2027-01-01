// Build a static release for an isolated, private host. This module does
// not add routes or register a worker on any existing deployment.
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { build } from "esbuild";
import { withCartridges } from "./offline-machines.mjs";

const sha256 = data=>createHash("sha256").update(data).digest("hex");
const directory = fileURLToPath(new URL(".",import.meta.url));
const html = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Offline apps</title>
<style>
body{font:1rem/1.5 system-ui,sans-serif;color:#18243a;background:#f5f6f9;margin:0}
main{max-width:42rem;margin:auto;padding:1rem}
button,input{font:inherit;min-height:44px;max-width:100%;box-sizing:border-box}
button{color:white;background:#194981;border:0;border-radius:6px;padding:.5rem .8rem;margin:.25rem 0}
button:disabled{opacity:.6}
section{border-top:1px solid #bec8d8;margin-top:1rem}
small{display:block;margin-top:1.5rem;color:#45566c}
</style>
<main>
<h1>Offline apps</h1>
<p id="status" role="status">Starting offline library…</p>
<button id="unlock">Unlock offline apps</button>
<button id="lock" hidden>Lock library</button>
<div id="library"></div>
<small id="shell">Checking the offline shell…</small>
</main>
<script type="module" src="./home.mjs"></script>
</html>`;
const assets = {
  "./":"text/html", "home.mjs":"text/javascript", "worker.mjs":"text/javascript", "decoder.wasm":"application/wasm",
};
const headers = type=>({
  "content-type":type+(type==="text/html"?"; charset=utf-8":""),
  "cache-control":"public, no-cache",
  "x-content-type-options":"nosniff",
  "referrer-policy":"no-referrer",
  "content-security-policy":"default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; "+
    "connect-src 'self'; worker-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
});
async function bundle(contents,external=[]) {
  const result = await build({ write:false,bundle:true,platform:"browser",format:"esm",external:["node:zlib",...external],
    stdin:{ resolveDir:directory,contents } });
  return result.outputFiles[0].contents;
}

// Only operator-provisioned public keys and device limits enter the
// static shell. Do not inline a session or a per-user catalog response.
export function publicOfflineRoots({ home,permit,admission,issuer,deviceBytes,checkMs }) {
  const bytes = value=>{
    if (!Array.isArray(value) || value.length!==32 ||
        ![...value].every(n=>Number.isInteger(n) && n>=0 && n<=255)) throw Error("Expected public key");
    return [...value];
  };
  if (typeof home!=="string" || !/^[a-f0-9]{64}$/.test(home) ||
      !Number.isSafeInteger(deviceBytes) || deviceBytes<1 ||
      !Number.isSafeInteger(checkMs) || checkMs<1000 || checkMs>2147483647)
    throw Error("Invalid private host configuration");
  return { home,permit:bytes(permit),admission:bytes(admission),issuer:bytes(issuer),deviceBytes,checkMs };
}

export async function buildOfflineShell({ adapter,decoder,decoderPin,privateHost }) {
  if (!(decoder instanceof Uint8Array) || !decoder.length || decoder.length>40<<20 || sha256(decoder)!==decoderPin)
    throw Error("Offline shell requires a pinned decoder");
  const roots = privateHost ? publicOfflineRoots(privateHost) : null;
  if (roots) adapter = resolve(directory,"player/isolation/offline-private.mjs");
  const application = await withCartridges(
    `startOfflineHome(options=>unlock({ ...options,roots:${JSON.stringify(roots)} }),${JSON.stringify(decoderPin)});`,
    { privateShell: true });
  const home = await bundle(`import { startOfflineHome } from "./player/isolation/offline-home.mjs";
    import { unlock } from ${JSON.stringify(resolve(adapter))};
    ${application}`,roots ? ["/try/*"]:[]);
  const worker = await bundle('import "./player/isolation/worker.mjs";');
  const staticFiles = { "./":new TextEncoder().encode(html),"home.mjs":home,"worker.mjs":worker,"decoder.wasm":decoder };
  const manifest = {}, files = new Map();
  for (const [path,type] of Object.entries(assets)) {
    const bytes = staticFiles[path];
    manifest[path] = { type,headers:headers(type),length:bytes.length,sha256:sha256(bytes) };
    files.set(path,{ bytes,headers:headers(type) });
  }
  const code = await bundle('export { startOfflineShell } from "./player/isolation/offline-shell-worker.mjs";');
  const payload = JSON.stringify(manifest);
  const generation = sha256(sha256(code)+payload);
  const script = new TextDecoder().decode(code)+
    "\nstartOfflineShell(self,"+payload+","+JSON.stringify(generation)+");\n";
  files.set("sw.mjs",{ bytes:new TextEncoder().encode(script),headers:headers("text/javascript") });
  if (!roots) return { files,generation };
  // Online-only bootstrap for the two explicitly marked private hosts.
  // Serve separately, outside the offline service worker scope.
  const client = await bundle(`import { mountPrivateOffline } from "./player/isolation/offline-private.mjs";
    mountPrivateOffline(${JSON.stringify({ roots,decoderPin })});`,["/try/*"]);
  return { files,generation,client };
}
