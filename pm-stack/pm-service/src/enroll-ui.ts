// Strict nonce-CSP UI for /settings/enroll:
//   - Device code lookup & approve/deny (auto-reads ?user_code=... from QR App Link)
//   - Camera QR scanner button (getUserMedia + BarcodeDetector with manual fallback)
//   - Custom temporary shortlinks (curl -fsSL https://mcpx.security.cab/e/<slug> | sh)
//   - Manual client+host creation & browser OAuth instructions
// ZERO innerHTML, ZERO localStorage/sessionStorage/indexedDB.

import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";
import { cspHeaders, generatePageNonce } from "./qr-svg.ts";

export const ENROLL_PAGE = "/settings/enroll";

export function renderEnrollPage(
  req: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
): Response {
  const url = new URL(req.url);
  if (
    url.origin !== expectedOrigin ||
    !authorizePmRoute(principal, "pm:mcpx:admin", principal.bindingId).allowed ||
    !registry.canManage(principal)
  ) {
    return new Response('{"error":"forbidden"}', {
      status: 403,
      headers: { "content-type": "application/json", "cache-control": "no-store" },
    });
  }
  const initialCode = (url.searchParams.get("user_code") ?? "").trim().toUpperCase().slice(0, 16);
  const nonce = generatePageNonce();
  const safeInitialCodeJson = JSON.stringify(initialCode).replace(/</g, "\\u003c");
  const html = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PM Stack · Enroll host or client</title>
<style nonce="${nonce}">
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--bad:#b91c1c}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:72rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{color:var(--accent);text-decoration:none;font-weight:500}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
input,select{padding:.45rem .6rem;border:1px solid var(--line);border-radius:.45rem;font:inherit;background:var(--bg);color:var(--fg)}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.45rem .8rem;font:inherit;cursor:pointer}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
button.danger{background:var(--bad);color:#fff}
video{max-width:100%;border-radius:.5rem;border:1px solid var(--line);margin-top:.5rem}
code,pre{background:#8882;padding:.2rem .4rem;border-radius:.35rem;font-size:.88rem}
.muted{opacity:.75;font-size:.9rem}
</style>
<body>
<nav>
  <a href="/">Overview</a>
  <a href="/settings/hosts">Hosts</a>
  <a href="/settings/pools">Pools</a>
  <a href="/settings/enroll">Enroll</a>
  <a href="/settings/mcpx-clients">MCPX clients</a>
  <a href="/agent-credentials">Agent credentials</a>
</nav>
<h1>Enroll host or MCP client</h1>
<div id="status" class="muted" role="status"></div>

<section class="card">
  <div class="row" style="justify-content:space-between">
    <h2>1. Device code / QR approval (<code>fleet enroll</code>)</h2>
    <div class="row">
      <button type="button" id="scan-qr-btn">Scan QR with camera</button>
      <button type="button" id="stop-qr-btn" class="ghost" hidden>Stop camera</button>
    </div>
  </div>
  <video id="qr-video" autoplay playsinline muted hidden></video>
  <form id="lookup-form" class="row" style="margin-top:.6rem">
    <input id="user-code" placeholder="XXXX-XXXX" required>
    <button type="submit">Look up code</button>
  </form>
  <div id="device-card" style="margin-top:.75rem" hidden>
    <pre id="device-info"></pre>
    <div class="row" style="margin-top:.5rem">
      <button type="button" id="approve-btn">Approve enrollment</button>
      <button type="button" id="deny-btn" class="danger">Deny</button>
    </div>
  </div>
</section>

<section class="card">
  <h2>2. Preconfigured temporary shortlink (<code>curl … | sh</code>)</h2>
  <form id="link-form" class="row">
    <select id="link-kind"><option value="host">Host</option><option value="client">MCP Client</option></select>
    <input id="link-slug" placeholder="Custom slug (optional)">
    <input id="link-label" placeholder="Label">
    <input id="link-caps" placeholder="Expected caps (csv)">
    <input id="link-pools" placeholder="Auto pools (csv)">
    <input id="link-max-uses" type="number" min="1" placeholder="Max uses (blank=∞)">
    <button type="submit">Create shortlink</button>
  </form>
  <div id="links-list" style="margin-top:.75rem"></div>
</section>

<section class="card">
  <h2>3. Manual client ID &amp; secret / 4. Browser OAuth</h2>
  <p class="muted">Create a reusable client ID &amp; secret (with "Allow as host", expected capabilities, and auto-pools) on <a href="/settings/mcpx-clients">MCPX clients</a>, or run <code>fleet enroll --browser</code> for localhost OAuth redirect login.</p>
</section>

<script nonce="${nonce}">
(function(){
  const statusEl = document.getElementById("status");
  const codeInput = document.getElementById("user-code");
  const deviceCard = document.getElementById("device-card");
  const deviceInfo = document.getElementById("device-info");
  const linksEl = document.getElementById("links-list");
  const videoEl = document.getElementById("qr-video");
  const scanBtn = document.getElementById("scan-qr-btn");
  const stopBtn = document.getElementById("stop-qr-btn");
  let stream = null;
  let scanTimer = null;

  function el(tag, props, children){
    const n = document.createElement(tag);
    if(props) for(const [k,v] of Object.entries(props)){
      if(k==="class") n.className = v;
      else if(k==="text") n.textContent = v;
      else if(k.startsWith("on") && typeof v==="function") n.addEventListener(k.slice(2), v);
      else if(v !== undefined && v !== null) n.setAttribute(k, String(v));
    }
    if(children) for(const c of children) if(c) n.appendChild(typeof c==="string"?document.createTextNode(c):c);
    return n;
  }

  async function api(path, opts){
    const headers = Object.assign({"x-pm-mcpx-admin":"1"}, (opts&&opts.headers)||{});
    if(opts && opts.body) headers["content-type"] = "application/json";
    const res = await fetch(path, Object.assign({credentials:"same-origin", headers}, opts||{}));
    const data = await res.json().catch(()=>({}));
    if(!res.ok) throw new Error(data.error || ("HTTP " + res.status));
    return data;
  }

  async function lookupCode(code){
    if(!code) return;
    statusEl.textContent = "Looking up " + code + "…";
    try{
      const data = await api("/api/mcpx/enroll/device?user_code=" + encodeURIComponent(code));
      deviceCard.hidden = false;
      deviceInfo.textContent = JSON.stringify(data.record || data, null, 2);
      statusEl.textContent = "Found pending device request.";
    }catch(e){
      deviceCard.hidden = true;
      statusEl.textContent = "Lookup failed: " + e.message;
    }
  }

  async function decide(decision){
    const code = codeInput.value.trim();
    if(!code) return;
    try{
      const data = await api("/api/mcpx/enroll/device", {method:"POST", body:JSON.stringify({user_code:code, decision})});
      statusEl.textContent = "Decision saved: " + (data.status || decision);
      deviceCard.hidden = true;
    }catch(e){ statusEl.textContent = "Decision failed: " + e.message; }
  }

  function stopCamera(){
    if(scanTimer){ clearInterval(scanTimer); scanTimer = null; }
    if(stream){ for(const t of stream.getTracks()) t.stop(); stream = null; }
    videoEl.hidden = true;
    stopBtn.hidden = true;
  }

  scanBtn.addEventListener("click", async()=>{
    if(!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia){
      statusEl.textContent = "Camera unavailable in this browser; enter the code manually.";
      return;
    }
    try{
      stream = await navigator.mediaDevices.getUserMedia({video:{facingMode:"environment"}});
      videoEl.srcObject = stream;
      videoEl.hidden = false;
      stopBtn.hidden = false;
      if("BarcodeDetector" in window){
        const detector = new window.BarcodeDetector({formats:["qr_code"]});
        scanTimer = setInterval(async()=>{
          try{
            const codes = await detector.detect(videoEl);
            if(codes && codes.length){
              const raw = String(codes[0].rawValue || "");
              stopCamera();
              try{
                const parsed = new URL(raw);
                const uc = parsed.searchParams.get("user_code");
                if(uc){ codeInput.value = uc; lookupCode(uc); return; }
                if(parsed.pathname.startsWith("/e/")){ location.href = parsed.pathname; return; }
              }catch(_){}
              codeInput.value = raw;
              lookupCode(raw);
            }
          }catch(_){}
        }, 400);
      } else {
        statusEl.textContent = "Camera open. Live QR decoding requires BarcodeDetector; enter code manually if needed.";
      }
    }catch(e){
      statusEl.textContent = "Could not open camera: " + e.message;
    }
  });
  stopBtn.addEventListener("click", stopCamera);
  document.getElementById("lookup-form").addEventListener("submit", (e)=>{ e.preventDefault(); lookupCode(codeInput.value.trim()); });
  document.getElementById("approve-btn").addEventListener("click", ()=>decide("approve"));
  document.getElementById("deny-btn").addEventListener("click", ()=>decide("deny"));

  async function loadLinks(){
    try{
      const data = await api("/api/enroll-links");
      linksEl.replaceChildren();
      for(const l of (data.links || [])){
        linksEl.appendChild(el("div", {class:"card"}, [
          el("div", {class:"row", style:"justify-content:space-between"}, [
            el("strong", {text: l.slug + " (" + l.kind + ") — " + l.label}),
            el("button", {type:"button", class:"ghost", text:"Revoke", onclick: async()=>{
              await api("/api/enroll-links/" + encodeURIComponent(l.slug), {method:"DELETE"});
              loadLinks();
            }})
          ]),
          el("div", {style:"margin-top:.35rem"}, [el("code", {text: l.curlCommand})]),
          el("div", {class:"muted", text: "Uses: " + l.usesCount + (l.maxUses ? ("/" + l.maxUses) : "/∞") + (l.revokedAt ? " · REVOKED" : "")})
        ]));
      }
    }catch(e){ linksEl.textContent = "Links unavailable: " + e.message; }
  }

  document.getElementById("link-form").addEventListener("submit", async(ev)=>{
    ev.preventDefault();
    const csv = (id)=>document.getElementById(id).value.split(",").map(s=>s.trim()).filter(Boolean);
    const maxRaw = document.getElementById("link-max-uses").value.trim();
    try{
      await api("/api/enroll-links", {method:"POST", body:JSON.stringify({
        kind: document.getElementById("link-kind").value,
        slug: document.getElementById("link-slug").value.trim() || undefined,
        label: document.getElementById("link-label").value.trim() || undefined,
        expectedCapabilities: csv("link-caps"),
        autoPools: csv("link-pools"),
        maxUses: maxRaw ? Number(maxRaw) : null
      })});
      statusEl.textContent = "Shortlink created.";
      loadLinks();
    }catch(e){ statusEl.textContent = "Create shortlink failed: " + e.message; }
  });

  window.addEventListener("pagehide", ()=>{ stopCamera(); deviceInfo.textContent = ""; });
  const initial = ${safeInitialCodeJson};
  if(initial){ codeInput.value = initial; lookupCode(initial); }
  loadLinks();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
