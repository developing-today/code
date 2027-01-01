// Strict nonce-CSP UI for /settings/hosts (manage N hosts, purposes, capabilities,
// 4 remote transports, per-capability self-tests, telemetry, and sticky sessions).
// ZERO innerHTML, ZERO localStorage/sessionStorage/indexedDB, secrets cleared on pagehide.

import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";
import { cspHeaders, generatePageNonce } from "./qr-svg.ts";

export const HOSTS_PAGE = "/settings/hosts";

export function renderHostsPage(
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
  const nonce = generatePageNonce();
  const html = `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PM Stack · Hosts &amp; capabilities</title>
<style nonce="${nonce}">
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--warn:#b45309;--bad:#b91c1c}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:72rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{color:var(--accent);text-decoration:none;font-weight:500}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
.pill{display:inline-block;padding:.15rem .5rem;border-radius:999px;font-size:.82rem;border:1px solid var(--line)}
.pill.online{color:var(--ok);border-color:var(--ok)}
.pill.offline{color:var(--bad);border-color:var(--bad)}
.pill.warn{color:var(--warn);border-color:var(--warn)}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.45rem .8rem;font:inherit;cursor:pointer}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
pre{background:#8882;padding:.6rem;border-radius:.45rem;overflow:auto;font-size:.82rem;max-height:18rem}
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
<header class="row" style="justify-content:space-between">
  <div>
    <h1>Hosts &amp; capabilities</h1>
    <p class="muted" id="backend-badge">Loading telemetry backend…</p>
  </div>
  <div class="row">
    <a href="/settings/enroll"><button type="button" class="ghost">Enroll host / Scan QR</button></a>
    <button type="button" id="refresh-btn">Refresh</button>
  </div>
</header>
<div id="status" class="muted" role="status"></div>
<section id="hosts-list"></section>
<section class="card">
  <h2>Active sticky sessions</h2>
  <div id="sessions-list" class="muted">Loading…</div>
  <pre id="session-history" hidden></pre>
</section>
<script nonce="${nonce}">
(function(){
  const statusEl = document.getElementById("status");
  const listEl = document.getElementById("hosts-list");
  const badgeEl = document.getElementById("backend-badge");
  const sessionsEl = document.getElementById("sessions-list");
  const historyEl = document.getElementById("session-history");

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
    if(!res.ok) throw new Error(data.message || data.error || ("HTTP " + res.status));
    return data;
  }

  async function loadHosts(){
    statusEl.textContent = "Refreshing hosts…";
    try{
      const data = await api("/api/hosts");
      badgeEl.textContent = "Telemetry store: " + (data.telemetry_backend || "unknown") + " (zero D1/R2 writes)";
      listEl.replaceChildren();
      for(const h of (data.hosts || [])){
        const card = el("article", {class:"card"});
        const head = el("div", {class:"row", style:"justify-content:space-between"}, [
          el("div", {}, [
            el("h2", {text: h.display_name || h.host_id}),
            el("div", {class:"muted", text: h.host_id + " · " + h.hostname + (h.last_seen_at ? (" · last seen " + h.last_seen_at) : " · never seen")})
          ]),
          el("div", {class:"row"}, [
            el("span", {class:"pill " + (h.status==="online"?"online":"offline"), text: h.status}),
            el("button", {type:"button", class:"ghost", text: h.enabled ? "Disable host" : "Enable host", onclick: async()=>{
              await api("/api/hosts/" + encodeURIComponent(h.host_id), {method:"PATCH", body:JSON.stringify({enabled:!h.enabled})});
              loadHosts();
            }}),
            el("button", {type:"button", text:"Self-Test All", onclick: async()=>{
              statusEl.textContent = "Running self-tests on " + h.host_id + "…";
              const r = await api("/api/hosts/" + encodeURIComponent(h.host_id) + "/selftest", {method:"POST", body:"{}"});
              statusEl.textContent = "Self-test done: " + (r.results||[]).filter(x=>x.ok).length + "/" + (r.results||[]).length + " passed.";
              loadHosts();
            }})
          ])
        ]);
        card.appendChild(head);

        if(h.warnings && h.warnings.length){
          const wRow = el("div", {class:"row", style:"margin-top:.5rem"});
          for(const w of h.warnings) wRow.appendChild(el("span", {class:"pill warn", text: w.message}));
          card.appendChild(wRow);
        }

        const capWrap = el("div", {class:"row", style:"margin-top:.6rem"});
        for(const [cap, st] of Object.entries(h.capabilities || {})){
          capWrap.appendChild(el("button", {
            type:"button",
            class:"ghost",
            text: cap + (st.enabled ? " ✓" : " ✕") + (st.poolable ? "" : " (direct)"),
            onclick: async()=>{
              const patch = {}; patch[cap] = {enabled: !st.enabled};
              await api("/api/hosts/" + encodeURIComponent(h.host_id), {method:"PATCH", body:JSON.stringify({capabilities:patch})});
              loadHosts();
            }
          }));
        }
        card.appendChild(capWrap);

        const tRow = el("div", {class:"row", style:"margin-top:.5rem"});
        for(const t of (h.transports || [])){
          tRow.appendChild(el("span", {class:"pill", text: t.kind + (t.enabled ? " (on)" : " (off)")}));
        }
        card.appendChild(tRow);
        listEl.appendChild(card);
      }
      statusEl.textContent = "";
    }catch(e){
      statusEl.textContent = "Failed to load hosts: " + e.message;
    }
  }

  async function loadSessions(){
    try{
      const data = await api("/api/hosts/sessions");
      sessionsEl.replaceChildren();
      const rows = data.sessions || [];
      if(!rows.length){ sessionsEl.textContent = "No active sticky sessions."; return; }
      for(const s of rows){
        sessionsEl.appendChild(el("div", {class:"row", style:"margin:.35rem 0"}, [
          el("span", {class:"pill", text: s.session_id + " -> " + s.pinned_host_id + (s.pool_id ? (" (pool " + s.pool_id + ")") : "") + " · " + s.status}),
          el("button", {type:"button", class:"ghost", text:"History", onclick: async()=>{
            const h = await api("/api/hosts/sessions/" + encodeURIComponent(s.session_id) + "/history");
            historyEl.hidden = false;
            historyEl.textContent = JSON.stringify(h, null, 2);
          }})
        ]));
      }
    }catch(e){
      sessionsEl.textContent = "Sessions unavailable: " + e.message;
    }
  }

  document.getElementById("refresh-btn").addEventListener("click", ()=>{ loadHosts(); loadSessions(); });
  window.addEventListener("pagehide", ()=>{ historyEl.textContent = ""; });
  loadHosts();
  loadSessions();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
