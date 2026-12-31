// Strict nonce-CSP UI for /settings/pools (manage host pools, required/wanted/
// excluded capabilities, edit pool config, add/drain/undrain/remove members with
// live host status, and least-busy round-robin selection preview).
// ZERO innerHTML, ZERO inline style=/on*= attributes, ZERO web storage, transient
// outputs cleared on pagehide.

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
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--warn:#b45309;--bad:#b91c1c;--pill:#8882}
[hidden]{display:none!important}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:76rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
h1,h2,h3{margin-top:0;line-height:1.25}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{padding:.28rem .6rem;border:1px solid var(--line);border-radius:999px;color:var(--accent);text-decoration:none;font-weight:500;font-size:.9rem}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.subcard{background:var(--bg);border:1px solid var(--line);border-radius:.55rem;padding:.75rem;margin-top:.6rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
.between{justify-content:space-between}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(14.5rem,1fr));gap:.6rem}
.mt-xs{margin-top:.35rem}
.mt-sm{margin-top:.55rem}
.mt-md{margin-top:.8rem}
.mb-xs{margin-bottom:.35rem}
.my-xs{margin:.35rem 0}
input:not([type=checkbox]),select{padding:.42rem .58rem;border:1px solid var(--line);border-radius:.45rem;font:inherit;background:var(--bg);color:var(--fg);box-sizing:border-box;width:100%}
input[type=checkbox]{width:1.05rem;height:1.05rem;accent-color:var(--accent);cursor:pointer}
input:not([type=checkbox]).compact-input,select.compact-input{width:auto;min-width:6.5rem;max-width:14rem}
input:not([type=checkbox]).weight-input{width:5.5rem}
label.check-inline{display:inline-flex;gap:.4rem;align-items:center;cursor:pointer;font-size:.92rem}
.field-label{display:block;font-size:.82rem;opacity:.82;margin-bottom:.2rem}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.42rem .78rem;font:inherit;cursor:pointer;min-height:2.2rem}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
button.danger{background:var(--bad);color:#fff}
.pill{display:inline-block;padding:.15rem .55rem;border-radius:999px;font-size:.82rem;border:1px solid var(--line);background:var(--pill)}
.pill.online{color:var(--ok);border-color:var(--ok)}
.pill.offline{color:var(--bad);border-color:var(--bad)}
.pill.warn{color:var(--warn);border-color:var(--warn)}
.member-row{border:1px solid var(--line);border-radius:.5rem;padding:.45rem .65rem;margin-top:.4rem;background:var(--bg)}
details{border:1px solid var(--line);border-radius:.55rem;padding:.55rem .75rem;margin-top:.6rem;background:var(--bg)}
summary{cursor:pointer;font-weight:600}
pre{background:#8882;padding:.6rem;border-radius:.45rem;overflow:auto;font-size:.82rem;max-height:18rem;white-space:pre-wrap;overflow-wrap:anywhere}
.muted{opacity:.78;font-size:.9rem}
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
<header class="row between">
  <div>
    <h1>Host pools</h1>
    <p class="muted">Least-busy round-robin routing with required, wanted, and excluded capabilities plus per-host drain and weight controls.</p>
  </div>
  <button type="button" id="refresh-btn">Refresh</button>
</header>

<section class="card">
  <h2>Create pool</h2>
  <form id="create-pool-form">
    <div class="grid">
      <div>
        <label class="field-label" for="pool-name">Pool name</label>
        <input id="pool-name" placeholder="e.g. builders" required autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="pool-desc">Description</label>
        <input id="pool-desc" placeholder="Build &amp; coding workers" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="pool-req">Required capabilities (csv)</label>
        <input id="pool-req" placeholder="shell, builds" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="pool-want">Wanted capabilities (csv)</label>
        <input id="pool-want" placeholder="opencode" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="pool-excl">Excluded capabilities (csv)</label>
        <input id="pool-excl" placeholder="relay" autocomplete="off">
      </div>
      <div>
        <label class="field-label" for="pool-max-age">Max session age (seconds)</label>
        <input id="pool-max-age" type="number" min="60" value="3600">
      </div>
    </div>
    <div class="row mt-sm">
      <label class="check-inline"><input type="checkbox" id="pool-enabled" checked><span>Enabled</span></label>
      <label class="check-inline"><input type="checkbox" id="pool-auto" checked><span>Auto-enroll qualifying hosts</span></label>
      <button type="submit">Create pool</button>
    </div>
  </form>
  <div id="status" class="muted mt-sm" role="status" aria-live="polite"></div>
  <pre id="preview-output" hidden></pre>
</section>

<section id="pools-list"></section>

<script nonce="${nonce}">
(function(){
  "use strict";
  const statusEl = document.getElementById("status");
  const listEl = document.getElementById("pools-list");
  const previewEl = document.getElementById("preview-output");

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

  function fieldWrap(labelText, inputNode){
    return el("div", {}, [
      el("label", {class:"field-label", text:labelText}),
      inputNode,
    ]);
  }

  async function api(path, opts){
    const headers = Object.assign({"x-pm-mcpx-admin":"1"}, (opts && opts.headers) || {});
    if(opts && opts.body !== undefined) headers["content-type"] = "application/json";
    const res = await fetch(path, Object.assign({credentials:"same-origin", cache:"no-store", headers}, opts || {}));
    const data = await res.json().catch(()=>({}));
    if(!res.ok) throw new Error(data.message || data.error || ("HTTP " + res.status));
    return data;
  }

  function buildEditPoolForm(p){
    const nameInput = el("input", {value: p.name || "", required:"true"});
    const descInput = el("input", {value: p.description || ""});
    const reqInput = el("input", {value: (p.required_capabilities || []).join(", ")});
    const wantInput = el("input", {value: (p.wanted_capabilities || []).join(", ")});
    const exclInput = el("input", {value: (p.excluded_capabilities || []).join(", ")});
    const maxAgeInput = el("input", {type:"number", min:"60", value: String(p.max_session_age_sec || 3600)});
    const enabledCb = el("input", {type:"checkbox", checked: p.enabled !== false});
    const autoCb = el("input", {type:"checkbox", checked: Boolean(p.auto_enroll)});

    const form = el("form", {class:"mt-xs", events:{submit: async(ev)=>{
      ev.preventDefault();
      try{
        const maxAge = Number(maxAgeInput.value);
        await api("/api/pools/" + encodeURIComponent(p.pool_id), {
          method:"PATCH",
          body:JSON.stringify({
            name: nameInput.value.trim(),
            description: descInput.value.trim(),
            enabled: enabledCb.checked,
            required_capabilities: csv(reqInput.value),
            wanted_capabilities: csv(wantInput.value),
            excluded_capabilities: csv(exclInput.value),
            auto_enroll: autoCb.checked,
            max_session_age_sec: Number.isFinite(maxAge) && maxAge > 0 ? Math.trunc(maxAge) : 3600,
          }),
        });
        statusEl.textContent = "Updated pool " + p.pool_id + ".";
        await loadPools();
      }catch(e){
        statusEl.textContent = "Update pool failed: " + e.message;
      }
    }}}, [
      el("div", {class:"grid"}, [
        fieldWrap("Name", nameInput),
        fieldWrap("Description", descInput),
        fieldWrap("Required capabilities (csv)", reqInput),
        fieldWrap("Wanted capabilities (csv)", wantInput),
        fieldWrap("Excluded capabilities (csv)", exclInput),
        fieldWrap("Max session age (sec)", maxAgeInput),
      ]),
      el("div", {class:"row mt-sm"}, [
        el("label", {class:"check-inline"}, [enabledCb, el("span", {text:"Enabled"})]),
        el("label", {class:"check-inline"}, [autoCb, el("span", {text:"Auto-enroll qualifying hosts"})]),
        el("button", {type:"submit", text:"Save pool changes"}),
      ]),
    ]);

    return el("details", {}, [
      el("summary", {text:"Edit pool"}),
      form,
    ]);
  }

  function buildAddMemberRow(p, hosts){
    const select = el("select", {class:"compact-input"}, [
      el("option", {value:"", text:"Select host…"}),
      ...hosts.map(h => el("option", {
        value: h.host_id,
        text: h.host_id + " (" + (h.display_name || h.hostname) + " · " + h.status + ")",
      })),
    ]);
    const customInput = el("input", {class:"compact-input", placeholder:"Or custom host_id", autocomplete:"off"});
    const weightInput = el("input", {class:"weight-input", type:"number", min:"1", value:"1", title:"Weight"});

    return el("form", {class:"row mt-sm", events:{submit: async(ev)=>{
      ev.preventDefault();
      const hostId = (select.value || customInput.value).trim();
      if(!hostId){ statusEl.textContent = "Choose a host or enter a host_id to add."; return; }
      const weight = Math.max(1, Number(weightInput.value) || 1);
      try{
        await api("/api/pools/" + encodeURIComponent(p.pool_id) + "/members", {
          method:"POST",
          body:JSON.stringify({host_id: hostId, weight: Math.trunc(weight), drained: false}),
        });
        statusEl.textContent = "Added host " + hostId + " to pool " + p.pool_id + ".";
        await loadPools();
      }catch(e){
        statusEl.textContent = "Add host failed: " + e.message;
      }
    }}}, [
      select,
      customInput,
      el("span", {class:"muted", text:"Weight:"}),
      weightInput,
      el("button", {type:"submit", text:"Add Host"}),
    ]);
  }

  async function loadPools(){
    try{
      const [poolsData, hostsData] = await Promise.all([
        api("/api/pools"),
        api("/api/hosts").catch(()=>({hosts:[]})),
      ]);
      const hosts = Array.isArray(hostsData.hosts) ? hostsData.hosts : [];
      const hostById = new Map();
      for(const h of hosts) hostById.set(h.host_id, h);

      listEl.replaceChildren();
      const pools = poolsData.pools || [];
      if(!pools.length){
        listEl.appendChild(el("p", {class:"muted", text:"No pools configured yet."}));
        return;
      }
      for(const p of pools){
        const card = el("article", {class:"card"}, [
          el("div", {class:"row between"}, [
            el("div", {}, [
              el("div", {class:"row"}, [
                el("h2", {class:"mb-xs", text: p.name + " (" + p.pool_id + ")"}),
                el("span", {class:"pill " + (p.enabled !== false ? "online" : "offline"), text: p.enabled !== false ? "enabled" : "disabled"}),
              ]),
              p.description ? el("div", {class:"muted", text: p.description}) : null,
            ]),
            el("div", {class:"row"}, [
              el("button", {type:"button", class:"ghost", text:"Preview Next", events:{click: async()=>{
                try{
                  const r = await api("/api/pools/" + encodeURIComponent(p.pool_id) + "/select-preview");
                  statusEl.textContent = "Next pick for " + p.pool_id + ": " + r.selected_host_id + " (score " + r.score + ")";
                  previewEl.hidden = false;
                  previewEl.textContent = JSON.stringify(r, null, 2);
                }catch(e){
                  statusEl.textContent = e.message;
                  previewEl.hidden = true;
                  previewEl.textContent = "";
                }
              }}}),
              el("button", {type:"button", class:"danger", text:"Delete", events:{click: async()=>{
                try{
                  await api("/api/pools/" + encodeURIComponent(p.pool_id), {method:"DELETE"});
                  statusEl.textContent = "Deleted pool " + p.pool_id + ".";
                  await loadPools();
                }catch(e){ statusEl.textContent = "Delete failed: " + e.message; }
              }}}),
            ]),
          ]),
          el("div", {
            class:"muted mt-xs",
            text:
              "Required: " + ((p.required_capabilities || []).join(", ") || "none") +
              " · Wanted: " + ((p.wanted_capabilities || []).join(", ") || "none") +
              " · Excluded: " + ((p.excluded_capabilities || []).join(", ") || "none") +
              " · Auto-enroll: " + (p.auto_enroll ? "yes" : "no") +
              " · Max session age: " + (p.max_session_age_sec || 3600) + "s",
          }),
        ]);

        const membersWrap = el("div", {class:"mt-sm"}, [
          el("h3", {class:"mb-xs", text: "Members (" + (p.members || []).length + ")"}),
        ]);
        if(!(p.members || []).length){
          membersWrap.appendChild(el("p", {class:"muted", text:"No members in this pool yet."}));
        } else {
          for(const m of (p.members || [])){
            const host = hostById.get(m.host_id);
            const hostStatus = host ? host.status : "unknown";
            const statusCls = hostStatus === "online" ? "online" : hostStatus === "degraded" || hostStatus === "draining" ? "warn" : hostStatus === "offline" ? "offline" : "";
            membersWrap.appendChild(el("div", {class:"member-row row between"}, [
              el("div", {class:"row"}, [
                el("strong", {text: m.host_id}),
                host && host.display_name && host.display_name !== m.host_id ? el("span", {class:"muted", text: "(" + host.display_name + ")"}) : null,
                el("span", {class:"pill " + statusCls, text: hostStatus}),
                el("span", {class:"pill", text: "weight: " + (m.weight ?? 1)}),
                m.auto_enrolled ? el("span", {class:"pill", text:"auto-enrolled"}) : null,
                m.drained ? el("span", {class:"pill warn", text:"drained"}) : null,
              ]),
              el("div", {class:"row"}, [
                el("button", {type:"button", class:"ghost", text: m.drained ? "Undrain" : "Drain", events:{click: async()=>{
                  try{
                    await api("/api/pools/" + encodeURIComponent(p.pool_id) + "/members", {
                      method:"POST",
                      body:JSON.stringify({host_id: m.host_id, drained: !m.drained, weight: m.weight ?? 1}),
                    });
                    statusEl.textContent = (m.drained ? "Undrained " : "Drained ") + m.host_id + " in " + p.pool_id + ".";
                    await loadPools();
                  }catch(e){ statusEl.textContent = "Drain toggle failed: " + e.message; }
                }}}),
                el("button", {type:"button", class:"danger", text:"Remove", events:{click: async()=>{
                  try{
                    await api("/api/pools/" + encodeURIComponent(p.pool_id) + "/members/" + encodeURIComponent(m.host_id), {
                      method:"DELETE",
                    });
                    statusEl.textContent = "Removed " + m.host_id + " from " + p.pool_id + ".";
                    await loadPools();
                  }catch(e){ statusEl.textContent = "Remove failed: " + e.message; }
                }}}),
              ]),
            ]));
          }
        }
        membersWrap.appendChild(buildAddMemberRow(p, hosts));
        card.appendChild(membersWrap);
        card.appendChild(buildEditPoolForm(p));
        listEl.appendChild(card);
      }
    }catch(e){
      statusEl.textContent = "Failed to load pools: " + e.message;
    }
  }

  document.getElementById("create-pool-form").addEventListener("submit", async(ev)=>{
    ev.preventDefault();
    const maxAge = Number(document.getElementById("pool-max-age").value);
    try{
      await api("/api/pools", {method:"POST", body:JSON.stringify({
        name: document.getElementById("pool-name").value.trim(),
        description: document.getElementById("pool-desc").value.trim(),
        enabled: document.getElementById("pool-enabled").checked,
        required_capabilities: csv(document.getElementById("pool-req").value),
        wanted_capabilities: csv(document.getElementById("pool-want").value),
        excluded_capabilities: csv(document.getElementById("pool-excl").value),
        auto_enroll: document.getElementById("pool-auto").checked,
        max_session_age_sec: Number.isFinite(maxAge) && maxAge > 0 ? Math.trunc(maxAge) : 3600,
      })});
      statusEl.textContent = "Pool created.";
      ev.target.reset();
      document.getElementById("pool-enabled").checked = true;
      document.getElementById("pool-auto").checked = true;
      document.getElementById("pool-max-age").value = "3600";
      await loadPools();
    }catch(e){ statusEl.textContent = "Create failed: " + e.message; }
  });

  document.getElementById("refresh-btn").addEventListener("click", loadPools);
  window.addEventListener("pagehide", ()=>{
    previewEl.textContent = "";
    previewEl.hidden = true;
    statusEl.textContent = "";
  });
  loadPools();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
