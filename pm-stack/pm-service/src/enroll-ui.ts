// Strict nonce-CSP UI for /settings/enroll:
//   - Device code lookup & approve/deny with editable scope, ttl_seconds,
//     expected_capabilities, disallow_extra_capabilities, and auto_pools overrides
//   - Same-origin validated camera QR scanner (getUserMedia + BarcodeDetector)
//   - Custom temporary shortlinks (scopes, ttlSeconds, disallowExtraCapabilities,
//     systemReqs) with real ISO 18004 QR SVGs built via createElementNS (ZERO innerHTML)
// ZERO innerHTML, ZERO inline style=/on*= attributes, ZERO web storage, sensitive
// outputs/QR SVGs and camera tracks cleared on pagehide.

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
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--warn:#b45309;--bad:#b91c1c;--pill:#8882}
[hidden]{display:none!important}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:74rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
h1,h2,h3{margin-top:0;line-height:1.25}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{padding:.28rem .6rem;border:1px solid var(--line);border-radius:999px;color:var(--accent);text-decoration:none;font-weight:500;font-size:.9rem}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.subcard{background:var(--bg);border:1px solid var(--line);border-radius:.55rem;padding:.75rem;margin-top:.65rem}
.created-banner{border:2px solid var(--ok);background:color-mix(in srgb,var(--ok) 8%,transparent)}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
.between{justify-content:space-between}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(14.5rem,1fr));gap:.6rem}
.mt-xs{margin-top:.35rem}
.mt-sm{margin-top:.6rem}
.mt-md{margin-top:.85rem}
.mb-xs{margin-bottom:.35rem}
.my-xs{margin:.35rem 0}
input:not([type=checkbox]),select{padding:.42rem .58rem;border:1px solid var(--line);border-radius:.45rem;font:inherit;background:var(--bg);color:var(--fg);box-sizing:border-box;width:100%}
input[type=checkbox]{width:1.05rem;height:1.05rem;accent-color:var(--accent);cursor:pointer}
input:not([type=checkbox]).compact-input{width:auto;min-width:12rem}
label.check-inline{display:inline-flex;gap:.45rem;align-items:center;cursor:pointer;font-size:.92rem}
.field-label{display:block;font-size:.82rem;opacity:.82;margin-bottom:.2rem}
fieldset{border:1px solid var(--line);border-radius:.55rem;padding:.65rem .75rem;margin-top:.65rem}
legend{font-weight:600;font-size:.9rem;padding:0 .35rem}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.45rem .8rem;font:inherit;cursor:pointer;min-height:2.2rem}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
button.danger{background:var(--bad);color:#fff}
video{max-width:28rem;width:100%;border-radius:.5rem;border:1px solid var(--line);margin-top:.5rem;display:block}
code,pre{background:#8882;padding:.25rem .45rem;border-radius:.35rem;font-size:.86rem;font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
pre{overflow:auto;white-space:pre-wrap;overflow-wrap:anywhere;padding:.6rem}
.muted{opacity:.78;font-size:.9rem}
.pill{display:inline-block;padding:.12rem .5rem;border-radius:999px;font-size:.8rem;border:1px solid var(--line);background:var(--pill)}
.link-layout{display:flex;gap:1rem;flex-wrap:wrap;align-items:flex-start;margin-top:.5rem}
.link-details{flex:1 1 20rem;min-width:0}
.qr-wrap{flex:0 0 auto;background:#fff;padding:.35rem;border-radius:.45rem;border:1px solid var(--line)}
.qr-svg{display:block;width:180px;height:180px}
</style>
<body>
<nav aria-label="PM navigation">
  <a href="/console/#more">PM Console</a>
  <a href="/settings/hosts">Hosts</a>
  <a href="/settings/pools">Pools</a>
  <a href="/settings/enroll">Enroll</a>
  <a href="/settings/mcpx-clients">MCPX clients</a>
  <a href="/agent-credentials">Agent credentials</a>
</nav>
<h1>Enroll host or MCP client</h1>
<div id="status" class="muted my-xs" role="status" aria-live="polite"></div>

<section class="card">
  <div class="row between">
    <h2>1. Device code / QR approval (<code>fleet enroll</code>)</h2>
    <div class="row">
      <button type="button" id="scan-qr-btn">Scan QR with camera</button>
      <button type="button" id="stop-qr-btn" class="ghost" hidden>Stop camera</button>
    </div>
  </div>
  <video id="qr-video" autoplay playsinline muted hidden></video>
  <form id="lookup-form" class="row mt-sm">
    <input id="user-code" class="compact-input" placeholder="XXXX-XXXX" required autocomplete="off">
    <button type="submit">Look up code</button>
  </form>
  <div id="device-card" class="subcard mt-sm" hidden>
    <pre id="device-info"></pre>
    <h3 class="mt-sm mb-xs">Customize approval before approving</h3>
    <div class="grid">
      <div>
        <label class="field-label" for="approve-scope">Scope (space-separated canonical scopes)</label>
        <input id="approve-scope" placeholder="mcpx hosts:read hosts:write" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="approve-ttl">TTL seconds (1–86400)</label>
        <input id="approve-ttl" type="number" min="1" max="86400" step="1" placeholder="86400">
      </div>
      <div>
        <label class="field-label" for="approve-caps">Expected capabilities (csv)</label>
        <input id="approve-caps" placeholder="shell, opencode" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="approve-pools">Auto-enroll pools (csv)</label>
        <input id="approve-pools" placeholder="builders" autocomplete="off">
      </div>
    </div>
    <div class="mt-xs">
      <label class="check-inline">
        <input type="checkbox" id="approve-disallow-extra">
        <span>Disallow extra capabilities</span>
      </label>
    </div>
    <div class="row mt-sm">
      <button type="button" id="approve-btn">Approve enrollment</button>
      <button type="button" id="deny-btn" class="danger">Deny</button>
    </div>
  </div>
</section>

<section class="card">
  <h2>2. Preconfigured temporary shortlink (<code>curl … | sh</code>)</h2>
  <form id="link-form">
    <div class="grid">
      <div>
        <label class="field-label" for="link-kind">Kind</label>
        <select id="link-kind"><option value="host">Host</option><option value="client">MCP Client</option></select>
      </div>
      <div>
        <label class="field-label" for="link-slug">Custom slug (optional)</label>
        <input id="link-slug" placeholder="e.g. amd-workstation" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="link-label">Label</label>
        <input id="link-label" placeholder="Lab workstation" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="link-scopes">Scopes (csv or space-separated)</label>
        <input id="link-scopes" value="mcpx, hosts:read, hosts:write" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="link-ttl">TTL seconds (60–604800)</label>
        <input id="link-ttl" type="number" min="60" max="604800" step="1" value="3600">
      </div>
      <div>
        <label class="field-label" for="link-caps">Expected capabilities (csv)</label>
        <input id="link-caps" placeholder="shell, opencode" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="link-pools">Auto-enroll pools (csv)</label>
        <input id="link-pools" placeholder="builders" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="link-max-uses">Max uses (blank = unlimited)</label>
        <input id="link-max-uses" type="number" min="1" step="1" placeholder="1">
      </div>
    </div>
    <div class="mt-xs">
      <label class="check-inline">
        <input type="checkbox" id="link-disallow-extra">
        <span>Disallow extra capabilities</span>
      </label>
    </div>
    <fieldset>
      <legend>Optional system requirements (enforced by bootstrap script)</legend>
      <div class="grid">
        <div>
          <label class="field-label" for="link-req-arches">Allowed arches (csv)</label>
          <input id="link-req-arches" placeholder="x86_64, aarch64" autocomplete="off">
        </div>
        <div>
          <label class="field-label" for="link-req-bins">Required binaries (csv)</label>
          <input id="link-req-bins" placeholder="git, docker" autocomplete="off">
        </div>
        <div>
          <label class="field-label" for="link-req-ram">Min RAM (MB)</label>
          <input id="link-req-ram" type="number" min="1" step="1" placeholder="4096">
        </div>
        <div>
          <label class="field-label" for="link-req-disk">Min free disk (GB)</label>
          <input id="link-req-disk" type="number" min="1" step="1" placeholder="20">
        </div>
      </div>
    </fieldset>
    <div class="row mt-sm">
      <button type="submit">Create shortlink</button>
    </div>
  </form>
  <div id="created-link" class="subcard created-banner" hidden></div>
  <div id="links-list" class="mt-md"></div>
</section>

<section class="card">
  <h2>3. Manual client ID &amp; secret / 4. Browser OAuth</h2>
  <p class="muted">Create a reusable client ID &amp; secret (with "Allow as host", expected capabilities, and auto-pools) on <a href="/settings/mcpx-clients">MCPX clients</a>, or run <code>fleet enroll --browser</code> for localhost OAuth redirect login.</p>
</section>

<script nonce="${nonce}">
(function(){
  "use strict";
  const SVG_NS = "http://www.w3.org/2000/svg";
  const statusEl = document.getElementById("status");
  const codeInput = document.getElementById("user-code");
  const deviceCard = document.getElementById("device-card");
  const deviceInfo = document.getElementById("device-info");
  const approveScopeEl = document.getElementById("approve-scope");
  const approveTtlEl = document.getElementById("approve-ttl");
  const approveCapsEl = document.getElementById("approve-caps");
  const approveDisallowEl = document.getElementById("approve-disallow-extra");
  const approvePoolsEl = document.getElementById("approve-pools");
  const createdLinkEl = document.getElementById("created-link");
  const linksEl = document.getElementById("links-list");
  const videoEl = document.getElementById("qr-video");
  const scanBtn = document.getElementById("scan-qr-btn");
  const stopBtn = document.getElementById("stop-qr-btn");
  let stream = null;
  let scanTimer = null;
  let lastDeviceRecord = null;

  function el(tag, props, children){
    const n = document.createElement(tag);
    if(props){
      for(const [k,v] of Object.entries(props)){
        if(k === "class") n.className = v;
        else if(k === "text") n.textContent = String(v);
        else if(k === "hidden") n.hidden = Boolean(v);
        else if(k === "value" || k === "checked" || k === "events" || k === "style") continue;
        else if(v !== undefined && v !== null) n.setAttribute(k, String(v));
      }
      if(props.value !== undefined) n.value = String(props.value);
      if(props.checked !== undefined) n.checked = Boolean(props.checked);
      if(props.events && typeof props.events === "object"){
        for(const [evName, fn] of Object.entries(props.events)){
          if(typeof fn === "function") n.addEventListener(evName, fn);
        }
      }
    }
    if(children) for(const c of children){
      if(c !== undefined && c !== null && c !== false){
        n.appendChild(typeof c === "string" ? document.createTextNode(c) : c);
      }
    }
    return n;
  }

  function csv(raw){
    return String(raw || "").split(",").map(s=>s.trim()).filter(Boolean);
  }

  function splitScopes(raw){
    return Array.from(new Set(String(raw || "").split(/[\\s,]+/).map(s=>s.trim()).filter(Boolean)));
  }

  function renderQrSvgNode(qrMatrix, labelText){
    if(!qrMatrix || typeof qrMatrix.size !== "number" || !Array.isArray(qrMatrix.modules) || qrMatrix.size <= 0){
      return null;
    }
    const size = qrMatrix.size;
    const quiet = 4;
    const total = size + quiet * 2;
    const svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 " + total + " " + total);
    svg.setAttribute("width", "180");
    svg.setAttribute("height", "180");
    svg.setAttribute("shape-rendering", "crispEdges");
    svg.setAttribute("role", "img");
    svg.setAttribute("aria-label", labelText ? ("Enrollment QR code for " + labelText) : "Enrollment QR code");
    svg.setAttribute("class", "qr-svg");

    const bg = document.createElementNS(SVG_NS, "rect");
    bg.setAttribute("width", String(total));
    bg.setAttribute("height", String(total));
    bg.setAttribute("fill", "#fff");
    svg.appendChild(bg);

    const commands = [];
    for(let r = 0; r < size; r++){
      const row = qrMatrix.modules[r];
      if(!Array.isArray(row)) continue;
      for(let c = 0; c < size; c++){
        if(row[c]){
          commands.push("M" + (c + quiet) + " " + (r + quiet) + "h1v1h-1z");
        }
      }
    }
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", commands.join(""));
    path.setAttribute("fill", "#111");
    svg.appendChild(path);
    return svg;
  }

  function resolveScannedQrAction(raw){
    const rawStr = String(raw || "");
    if(/[\\u0000-\\u001f\\u007f]/.test(rawStr)){
      return { kind: "reject", error: "Blocked malformed QR payload." };
    }
    const text = rawStr.trim();
    if(!text) return { kind: "reject", error: "Scanned QR code was empty." };
    if(/^[A-Za-z0-9]{4}-[A-Za-z0-9]{4}$/.test(text)){
      return { kind: "code", code: text.toUpperCase() };
    }
    let parsed;
    try{
      parsed = new URL(text, location.origin);
    }catch{
      return { kind: "reject", error: "Blocked malformed QR payload." };
    }
    if(
      parsed.origin === location.origin &&
      (parsed.pathname === "/settings/enroll" ||
        (parsed.pathname.startsWith("/e/") && /^\\/e\\/[A-Za-z0-9][A-Za-z0-9-]{1,47}$/.test(parsed.pathname)))
    ){
      if(parsed.pathname === "/settings/enroll"){
        const uc = (parsed.searchParams.get("user_code") || "").trim();
        if(uc){
          if(/[\\u0000-\\u001f\\u007f]/.test(uc)) return { kind: "reject", error: "Blocked malformed QR payload." };
          return { kind: "code", code: uc.toUpperCase() };
        }
      }
      return { kind: "navigate", url: parsed.pathname + parsed.search };
    }
    return {
      kind: "reject",
      error: "Blocked untrusted QR target: only same-origin /settings/enroll, /e/... URLs, or XXXX-XXXX device codes are allowed.",
    };
  }

  async function api(path, opts){
    const headers = Object.assign({"x-pm-mcpx-admin":"1"}, (opts && opts.headers) || {});
    if(opts && opts.body !== undefined) headers["content-type"] = "application/json";
    const res = await fetch(path, Object.assign({credentials:"same-origin", cache:"no-store", headers}, opts || {}));
    const data = await res.json().catch(()=>({}));
    if(!res.ok) throw new Error(data.message || data.error || ("HTTP " + res.status));
    return data;
  }

  function clearDeviceForm(){
    lastDeviceRecord = null;
    deviceInfo.textContent = "";
    deviceCard.hidden = true;
    approveScopeEl.value = "";
    approveTtlEl.value = "";
    approveCapsEl.value = "";
    approveDisallowEl.checked = false;
    approvePoolsEl.value = "";
  }

  async function lookupCode(code){
    if(!code) return;
    statusEl.textContent = "Looking up " + code + "…";
    try{
      const data = await api("/api/mcpx/enroll/device?user_code=" + encodeURIComponent(code));
      const rec = data.record || data;
      lastDeviceRecord = rec;
      deviceCard.hidden = false;
      deviceInfo.textContent = JSON.stringify(rec, null, 2);
      approveScopeEl.value = typeof rec.scope === "string" ? rec.scope : "";
      const recTtl = typeof rec.token_ttl_s === "number" ? rec.token_ttl_s : (typeof rec.ttl_seconds === "number" ? rec.ttl_seconds : null);
      approveTtlEl.value = recTtl !== null ? String(recTtl) : "";
      approveCapsEl.value = Array.isArray(rec.expected_capabilities) ? rec.expected_capabilities.join(", ") : "";
      approveDisallowEl.checked = Boolean(rec.disallow_extra_capabilities);
      approvePoolsEl.value = Array.isArray(rec.auto_pools) ? rec.auto_pools.join(", ") : "";
      statusEl.textContent = "Found pending device request.";
    }catch(e){
      clearDeviceForm();
      statusEl.textContent = "Lookup failed: " + e.message;
    }
  }

  async function decide(decision){
    const code = codeInput.value.trim();
    if(!code) return;
    try{
      const body = { user_code: code, decision };
      if(decision === "approve"){
        const scopeVal = approveScopeEl.value.trim();
        if(scopeVal) body.scope = scopeVal;
        const ttlRaw = approveTtlEl.value.trim();
        if(ttlRaw){
          const ttlNum = Number(ttlRaw);
          if(!Number.isSafeInteger(ttlNum) || ttlNum < 1 || ttlNum > 86400){
            statusEl.textContent = "TTL seconds must be a whole number between 1 and 86400.";
            return;
          }
          body.ttl_seconds = ttlNum;
        }
        const expectedCaps = csv(approveCapsEl.value);
        const hadCaps = Boolean(lastDeviceRecord && Array.isArray(lastDeviceRecord.expected_capabilities) && lastDeviceRecord.expected_capabilities.length);
        if(expectedCaps.length || hadCaps) body.expected_capabilities = expectedCaps;
        if(approveDisallowEl.checked || (lastDeviceRecord && typeof lastDeviceRecord.disallow_extra_capabilities === "boolean")){
          body.disallow_extra_capabilities = approveDisallowEl.checked;
        }
        const autoPools = csv(approvePoolsEl.value);
        const hadPools = Boolean(lastDeviceRecord && Array.isArray(lastDeviceRecord.auto_pools) && lastDeviceRecord.auto_pools.length);
        if(autoPools.length || hadPools) body.auto_pools = autoPools;
      }
      const data = await api("/api/mcpx/enroll/device", {method:"POST", body:JSON.stringify(body)});
      statusEl.textContent = "Decision saved: " + (data.status || decision);
      clearDeviceForm();
    }catch(e){ statusEl.textContent = "Decision failed: " + e.message; }
  }

  function stopCamera(){
    if(scanTimer){ clearInterval(scanTimer); scanTimer = null; }
    if(stream){ for(const t of stream.getTracks()) t.stop(); stream = null; }
    videoEl.srcObject = null;
    videoEl.hidden = true;
    stopBtn.hidden = true;
  }

  scanBtn.addEventListener("click", async()=>{
    if(!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia){
      statusEl.textContent = "Camera unavailable in this browser; enter the code manually.";
      return;
    }
    try{
      stopCamera();
      stream = await navigator.mediaDevices.getUserMedia({video:{facingMode:"environment"}});
      videoEl.srcObject = stream;
      videoEl.hidden = false;
      stopBtn.hidden = false;
      if("BarcodeDetector" in window){
        statusEl.textContent = "Scanning for enrollment QR code…";
        const detector = new window.BarcodeDetector({formats:["qr_code"]});
        scanTimer = setInterval(async()=>{
          try{
            const codes = await detector.detect(videoEl);
            if(codes && codes.length){
              const raw = String(codes[0].rawValue || "");
              stopCamera();
              const action = resolveScannedQrAction(raw);
              if(action.kind === "code"){
                codeInput.value = action.code;
                lookupCode(action.code);
              } else if(action.kind === "navigate"){
                location.assign(action.url);
              } else {
                statusEl.textContent = action.error;
              }
            }
          }catch{}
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

  function renderShortlinkCard(l, includeRevoke){
    const qrSvg = renderQrSvgNode(l.qrMatrix, l.slug);
    const reqParts = [];
    if(l.systemReqs){
      if(Array.isArray(l.systemReqs.allowed_arches) && l.systemReqs.allowed_arches.length) reqParts.push("arches: " + l.systemReqs.allowed_arches.join(","));
      if(Array.isArray(l.systemReqs.required_bins) && l.systemReqs.required_bins.length) reqParts.push("bins: " + l.systemReqs.required_bins.join(","));
      if(l.systemReqs.min_ram_mb) reqParts.push("min RAM: " + l.systemReqs.min_ram_mb + "MB");
      if(l.systemReqs.min_disk_gb) reqParts.push("min disk: " + l.systemReqs.min_disk_gb + "GB");
    }

    const headButtons = [
      el("button", {type:"button", class:"ghost", text:"Copy curl", events:{click: async()=>{
        try{
          await navigator.clipboard.writeText(l.curlCommand || "");
          statusEl.textContent = "Copied curl command for " + l.slug + ".";
        }catch{
          statusEl.textContent = "Copy unavailable; select the command manually.";
        }
      }}}),
    ];
    if(includeRevoke && !l.revokedAt){
      headButtons.push(el("button", {type:"button", class:"danger", text:"Revoke", events:{click: async()=>{
        try{
          await api("/api/enroll-links/" + encodeURIComponent(l.slug), {method:"DELETE"});
          statusEl.textContent = "Revoked shortlink " + l.slug + ".";
          await loadLinks();
        }catch(e){ statusEl.textContent = "Revoke failed: " + e.message; }
      }}}));
    }

    const detailNodes = [
      el("div", {class:"mt-xs"}, [el("code", {text: l.curlCommand})]),
      el("div", {class:"muted mt-xs", text: "Browser URL: " + (l.browserUrl || "")}),
      el("div", {class:"muted mt-xs", text: "Scopes: " + ((l.scopes || []).join(", ") || "default")}),
      el("div", {class:"muted mt-xs", text: "Expected caps: " + ((l.expectedCapabilities || []).join(", ") || "none") + (l.disallowExtraCapabilities ? " · disallow extra" : "") + " · Auto pools: " + ((l.autoPools || []).join(", ") || "none")}),
      reqParts.length ? el("div", {class:"muted mt-xs", text: "System reqs: " + reqParts.join(" · ")}) : null,
      el("div", {class:"muted mt-xs", text: "Uses: " + l.usesCount + (l.maxUses ? ("/" + l.maxUses) : "/∞") + (l.revokedAt ? " · REVOKED" : "")}),
    ];

    return el("div", {class:"card"}, [
      el("div", {class:"row between"}, [
        el("div", {class:"row"}, [
          el("strong", {text: l.slug + " (" + l.kind + ") — " + l.label}),
          l.revokedAt ? el("span", {class:"pill", text:"REVOKED"}) : null,
        ]),
        el("div", {class:"row"}, headButtons),
      ]),
      el("div", {class:"link-layout"}, [
        qrSvg ? el("div", {class:"qr-wrap"}, [qrSvg]) : null,
        el("div", {class:"link-details"}, detailNodes),
      ]),
    ]);
  }

  async function loadLinks(){
    try{
      const data = await api("/api/enroll-links");
      linksEl.replaceChildren();
      const list = data.links || [];
      if(!list.length){
        linksEl.appendChild(el("p", {class:"muted", text:"No shortlinks created yet."}));
        return;
      }
      for(const l of list){
        linksEl.appendChild(renderShortlinkCard(l, true));
      }
    }catch(e){ linksEl.textContent = "Links unavailable: " + e.message; }
  }

  document.getElementById("link-form").addEventListener("submit", async(ev)=>{
    ev.preventDefault();
    const maxRaw = document.getElementById("link-max-uses").value.trim();
    const ttlRaw = document.getElementById("link-ttl").value.trim();
    const ttlNum = ttlRaw ? Number(ttlRaw) : 3600;
    if(!Number.isSafeInteger(ttlNum) || ttlNum < 60 || ttlNum > 604800){
      statusEl.textContent = "TTL seconds must be a whole number between 60 and 604800.";
      return;
    }
    const scopes = splitScopes(document.getElementById("link-scopes").value);
    const allowedArches = csv(document.getElementById("link-req-arches").value);
    const requiredBins = csv(document.getElementById("link-req-bins").value);
    const minRamRaw = document.getElementById("link-req-ram").value.trim();
    const minDiskRaw = document.getElementById("link-req-disk").value.trim();
    const systemReqs = {};
    if(allowedArches.length) systemReqs.allowed_arches = allowedArches;
    if(requiredBins.length) systemReqs.required_bins = requiredBins;
    if(minRamRaw && Number(minRamRaw) > 0) systemReqs.min_ram_mb = Math.trunc(Number(minRamRaw));
    if(minDiskRaw && Number(minDiskRaw) > 0) systemReqs.min_disk_gb = Math.trunc(Number(minDiskRaw));

    const payload = {
      kind: document.getElementById("link-kind").value,
      slug: document.getElementById("link-slug").value.trim() || undefined,
      label: document.getElementById("link-label").value.trim() || undefined,
      scopes: scopes.length ? scopes : undefined,
      ttlSeconds: ttlNum,
      expectedCapabilities: csv(document.getElementById("link-caps").value),
      disallowExtraCapabilities: document.getElementById("link-disallow-extra").checked,
      autoPools: csv(document.getElementById("link-pools").value),
      maxUses: maxRaw ? Number(maxRaw) : null,
      ...(Object.keys(systemReqs).length ? { systemReqs } : {}),
    };
    try{
      const created = await api("/api/enroll-links", {method:"POST", body:JSON.stringify(payload)});
      statusEl.textContent = "Shortlink created.";
      if(created && created.link){
        createdLinkEl.replaceChildren(
          el("h3", {class:"mb-xs", text:"New enrollment shortlink ready"}),
          renderShortlinkCard(created.link, false)
        );
        createdLinkEl.hidden = false;
      }
      await loadLinks();
    }catch(e){ statusEl.textContent = "Create shortlink failed: " + e.message; }
  });

  window.addEventListener("pagehide", ()=>{
    stopCamera();
    clearDeviceForm();
    codeInput.value = "";
    createdLinkEl.replaceChildren();
    createdLinkEl.hidden = true;
    linksEl.replaceChildren();
    statusEl.textContent = "";
  });
  const initial = ${safeInitialCodeJson};
  if(initial){ codeInput.value = initial; lookupCode(initial); }
  loadLinks();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
