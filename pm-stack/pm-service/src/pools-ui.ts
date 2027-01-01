// Strict nonce-CSP UI for /settings/pools (manage host pools, required/wanted/
// excluded capabilities, members, drain state, and least-busy selection preview).
// ZERO innerHTML, ZERO localStorage/sessionStorage/indexedDB.

import { authorizePmRoute } from "./authz-gate.ts";
import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";
import { cspHeaders, generatePageNonce } from "./qr-svg.ts";

export const POOLS_PAGE = "/settings/pools";

export function renderPoolsPage(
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
<title>PM Stack · Host pools</title>
<style nonce="${nonce}">
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:72rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{color:var(--accent);text-decoration:none;font-weight:500}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
input{padding:.45rem .6rem;border:1px solid var(--line);border-radius:.45rem;font:inherit;background:var(--bg);color:var(--fg)}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.45rem .8rem;font:inherit;cursor:pointer}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
.pill{display:inline-block;padding:.15rem .5rem;border-radius:999px;font-size:.82rem;border:1px solid var(--line)}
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
<h1>Host pools</h1>
<p class="muted">Least-busy round-robin routing with required, wanted, and excluded capabilities.</p>
<section class="card">
  <h2>Create pool</h2>
  <form id="create-pool-form" class="row">
    <input id="pool-name" placeholder="Pool name (e.g. builders)" required>
    <input id="pool-req" placeholder="Required caps (csv, e.g. shell,builds)">
    <input id="pool-want" placeholder="Wanted caps (csv, e.g. opencode)">
    <label><input type="checkbox" id="pool-auto" checked> Auto-enroll qualifying hosts</label>
    <button type="submit">Create pool</button>
  </form>
  <div id="status" class="muted" role="status"></div>
</section>
<section id="pools-list"></section>
<script nonce="${nonce}">
(function(){
  const statusEl = document.getElementById("status");
  const listEl = document.getElementById("pools-list");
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
  async function loadPools(){
    try{
      const data = await api("/api/pools");
      listEl.replaceChildren();
      const pools = data.pools || [];
      if(!pools.length){ listEl.appendChild(el("p", {class:"muted", text:"No pools configured yet."})); return; }
      for(const p of pools){
        const card = el("article", {class:"card"}, [
          el("div", {class:"row", style:"justify-content:space-between"}, [
            el("h2", {text: p.name + " (" + p.pool_id + ")"}),
            el("div", {class:"row"}, [
              el("button", {type:"button", class:"ghost", text:"Preview Next", onclick: async()=>{
                try{
                  const r = await api("/api/pools/" + encodeURIComponent(p.pool_id) + "/select-preview");
                  statusEl.textContent = "Next pick for " + p.pool_id + ": " + r.selected_host_id + " (score " + r.score + ")";
                }catch(e){ statusEl.textContent = e.message; }
              }}),
              el("button", {type:"button", class:"ghost", text:"Delete", onclick: async()=>{
                await api("/api/pools/" + encodeURIComponent(p.pool_id), {method:"DELETE"});
                loadPools();
              }})
            ])
          ]),
          el("div", {class:"muted", text: "Required: " + ((p.required_capabilities||[]).join(", ")||"none") + " · Wanted: " + ((p.wanted_capabilities||[]).join(", ")||"none") + " · Auto-enroll: " + (p.auto_enroll?"yes":"no")})
        ]);
        const members = el("div", {class:"row", style:"margin-top:.5rem"});
        for(const m of (p.members || [])){
          members.appendChild(el("span", {class:"pill", text: m.host_id + (m.drained?" (drained)":"")}));
        }
        if(!(p.members||[]).length) members.appendChild(el("span", {class:"muted", text:"No members"}));
        card.appendChild(members);
        listEl.appendChild(card);
      }
    }catch(e){
      statusEl.textContent = "Failed to load pools: " + e.message;
    }
  }
  document.getElementById("create-pool-form").addEventListener("submit", async(ev)=>{
    ev.preventDefault();
    const csv = (id)=>document.getElementById(id).value.split(",").map(s=>s.trim()).filter(Boolean);
    try{
      await api("/api/pools", {method:"POST", body:JSON.stringify({
        name: document.getElementById("pool-name").value.trim(),
        required_capabilities: csv("pool-req"),
        wanted_capabilities: csv("pool-want"),
        auto_enroll: document.getElementById("pool-auto").checked
      })});
      statusEl.textContent = "Pool created.";
      loadPools();
    }catch(e){ statusEl.textContent = "Create failed: " + e.message; }
  });
  loadPools();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
