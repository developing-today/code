// Strict nonce-CSP UI for /settings/hosts (manage N hosts, purposes, capabilities,
// 4 remote transports, per-capability self-tests, telemetry, remote configure/repair,
// sticky sessions, and same-origin QR camera scanning).
// ZERO innerHTML, ZERO inline style=/on*= attributes, ZERO web storage, secrets/outputs
// and camera tracks cleared on pagehide.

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
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--warn:#b45309;--bad:#b91c1c;--pill:#8882}
[hidden]{display:none!important}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.25rem auto;max-width:78rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
h1,h2,h3,h4{margin-top:0;line-height:1.25}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{padding:.28rem .6rem;border:1px solid var(--line);border-radius:999px;color:var(--accent);text-decoration:none;font-weight:500;font-size:.9rem}
.card{background:var(--card);border:1px solid var(--line);border-radius:.75rem;padding:1rem;margin-bottom:1rem}
.subcard{background:var(--bg);border:1px solid var(--line);border-radius:.55rem;padding:.75rem;margin-top:.6rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
.between{justify-content:space-between}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(15rem,1fr));gap:.65rem}
.mt-xs{margin-top:.35rem}
.mt-sm{margin-top:.55rem}
.mt-md{margin-top:.8rem}
.my-xs{margin:.35rem 0}
.mb-xs{margin-bottom:.35rem}
.pill{display:inline-block;padding:.15rem .55rem;border-radius:999px;font-size:.82rem;border:1px solid var(--line);background:var(--pill)}
.pill.online{color:var(--ok);border-color:var(--ok)}
.pill.offline{color:var(--bad);border-color:var(--bad)}
.pill.warn{color:var(--warn);border-color:var(--warn)}
.warn-banner{padding:.45rem .7rem;border-radius:.45rem;border:1px solid var(--warn);background:color-mix(in srgb,var(--warn) 14%,transparent);color:var(--warn);font-size:.88rem;margin-top:.4rem}
button{background:var(--accent);color:var(--accent-fg);border:0;border-radius:.45rem;padding:.4rem .75rem;font:inherit;cursor:pointer;min-height:2.2rem}
button.ghost{background:transparent;color:var(--fg);border:1px solid var(--line)}
button.danger{background:var(--bad);color:#fff}
button.active-toggle{background:color-mix(in srgb,var(--ok) 18%,transparent);color:var(--ok);border:1px solid var(--ok)}
button.inactive-toggle{background:transparent;color:var(--fg);border:1px solid var(--line);opacity:.82}
a.btn-link{display:inline-flex;align-items:center;padding:.4rem .75rem;border-radius:.45rem;border:1px solid var(--line);color:var(--fg);text-decoration:none;min-height:2.2rem;box-sizing:border-box}
input:not([type=checkbox]),select,textarea{padding:.4rem .55rem;border:1px solid var(--line);border-radius:.45rem;font:inherit;background:var(--bg);color:var(--fg);box-sizing:border-box;width:100%}
input[type=checkbox]{width:1.05rem;height:1.05rem;accent-color:var(--accent);cursor:pointer}
label.check-inline{display:inline-flex;gap:.4rem;align-items:center;cursor:pointer;font-size:.92rem}
textarea,code,pre{font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
pre{background:#8882;padding:.6rem;border-radius:.45rem;overflow:auto;font-size:.82rem;max-height:20rem;white-space:pre-wrap;overflow-wrap:anywhere}
details{border:1px solid var(--line);border-radius:.55rem;padding:.55rem .75rem;margin-top:.6rem;background:var(--bg)}
summary{cursor:pointer;font-weight:600}
table{border-collapse:collapse;width:100%;font-size:.86rem;margin-top:.4rem}
th,td{text-align:left;padding:.4rem .45rem;border-bottom:1px solid var(--line);vertical-align:top}
.scroll{overflow-x:auto}
.muted{opacity:.78;font-size:.88rem}
.qr-modal{border:2px solid var(--accent)}
.qr-video{width:100%;max-width:28rem;border-radius:.5rem;border:1px solid var(--line);margin-top:.5rem;display:block}
.kv-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(13rem,1fr));gap:.5rem;margin-top:.4rem}
.kv-box{border:1px solid var(--line);border-radius:.45rem;padding:.5rem .65rem;background:var(--card)}
.kv-label{font-size:.78rem;opacity:.75;display:block}
.kv-value{font-weight:600;font-size:.92rem;word-break:break-word}
.cap-row{border:1px solid var(--line);border-radius:.5rem;padding:.55rem .7rem;margin-top:.45rem;background:var(--bg)}
.transport-row{border:1px solid var(--line);border-radius:.5rem;padding:.5rem .65rem;margin-top:.4rem;background:var(--card)}
.field-label{display:block;font-size:.82rem;opacity:.82;margin-bottom:.2rem}
.hidden-panel[hidden]{display:none}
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
    <h1>Hosts &amp; capabilities</h1>
    <p class="muted" id="backend-badge">Loading telemetry backend…</p>
  </div>
  <div class="row">
    <button type="button" id="scan-qr-btn">Scan QR with camera</button>
    <a class="btn-link" href="/settings/enroll">Enroll host</a>
    <button type="button" id="refresh-btn">Refresh</button>
  </div>
</header>
<div id="status" class="muted my-xs" role="status" aria-live="polite"></div>

<section id="qr-modal" class="card qr-modal" hidden aria-labelledby="qr-modal-title">
  <div class="row between">
    <h2 id="qr-modal-title">Scan enrollment QR code</h2>
    <button type="button" id="stop-qr-btn" class="ghost">Stop camera</button>
  </div>
  <p id="qr-status" class="muted" role="status" aria-live="polite">Point the camera at a same-origin enrollment QR code.</p>
  <video id="qr-video" class="qr-video" autoplay playsinline muted></video>
</section>

<section id="hosts-list"></section>

<section class="card">
  <div class="row between">
    <h2>Sticky sessions</h2>
    <button type="button" id="refresh-sessions-btn" class="ghost">Refresh sessions</button>
  </div>
  <div id="sessions-list" class="muted">Loading…</div>
  <pre id="session-history" hidden></pre>
</section>

<script nonce="${nonce}">
(function(){
  "use strict";
  const HOST_PURPOSES = [
    "desktop_commander",
    "opencode",
    "openchamber",
    "mcpx_bridge",
    "builds",
    "queue_worker",
    "shell",
    "relay",
  ];
  const TRANSPORT_KINDS = [
    "cloudflare_tunnel",
    "tailscale_relay",
    "ssh_relay",
    "desktop_commander",
  ];

  const statusEl = document.getElementById("status");
  const listEl = document.getElementById("hosts-list");
  const badgeEl = document.getElementById("backend-badge");
  const sessionsEl = document.getElementById("sessions-list");
  const historyEl = document.getElementById("session-history");
  const qrModalEl = document.getElementById("qr-modal");
  const qrStatusEl = document.getElementById("qr-status");
  const qrVideoEl = document.getElementById("qr-video");
  const scanQrBtn = document.getElementById("scan-qr-btn");
  const stopQrBtn = document.getElementById("stop-qr-btn");

  let qrStream = null;
  let qrScanTimer = null;
  const ephemeralOutputs = new Set();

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

  function resolveSafeQrNavigation(raw){
    const rawStr = String(raw || "");
    if(/[\\u0000-\\u001f\\u007f]/.test(rawStr)) return null;
    const text = rawStr.trim();
    if(!text) return null;
    let parsed;
    try{
      parsed = new URL(text, location.origin);
    }catch{
      return null;
    }
    if(
      parsed.origin === location.origin &&
      (parsed.pathname === "/settings/enroll" ||
        (parsed.pathname.startsWith("/e/") && /^\\/e\\/[A-Za-z0-9][A-Za-z0-9-]{1,47}$/.test(parsed.pathname)))
    ){
      return parsed.pathname + parsed.search;
    }
    return null;
  }

  function stopCamera(){
    if(qrScanTimer){ clearInterval(qrScanTimer); qrScanTimer = null; }
    if(qrStream){ for(const t of qrStream.getTracks()) t.stop(); qrStream = null; }
    qrVideoEl.srcObject = null;
    qrModalEl.hidden = true;
    qrStatusEl.textContent = "";
  }

  async function api(path, opts){
    const headers = Object.assign({"x-pm-mcpx-admin":"1"}, (opts && opts.headers) || {});
    if(opts && opts.body !== undefined) headers["content-type"] = "application/json";
    const res = await fetch(path, Object.assign({credentials:"same-origin", cache:"no-store", headers}, opts || {}));
    const data = await res.json().catch(()=>({}));
    if(!res.ok) throw new Error(data.message || data.error || ("HTTP " + res.status));
    return data;
  }

  function csvList(raw){
    return String(raw || "").split(",").map(s=>s.trim()).filter(Boolean);
  }

  function fmtBytes(n){
    if(typeof n !== "number" || !Number.isFinite(n)) return "—";
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let val = n, idx = 0;
    while(val >= 1024 && idx < units.length - 1){ val /= 1024; idx++; }
    return (idx === 0 ? String(Math.round(val)) : val.toFixed(1)) + " " + units[idx];
  }

  function fmtRate(bps){
    if(typeof bps !== "number" || !Number.isFinite(bps)) return "—";
    return fmtBytes(bps) + "/s";
  }

  function fmtPct(p){
    if(typeof p !== "number" || !Number.isFinite(p)) return "—";
    return p.toFixed(1) + "%";
  }

  function fmtNum(n, suffix){
    if(typeof n !== "number" || !Number.isFinite(n)) return "—";
    return String(Number.isInteger(n) ? n : n.toFixed(2)) + (suffix || "");
  }

  function fmtUptime(sec){
    if(typeof sec !== "number" || !Number.isFinite(sec)) return "—";
    const d = Math.floor(sec / 86400);
    const h = Math.floor((sec % 86400) / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const parts = [];
    if(d) parts.push(d + "d");
    if(h || d) parts.push(h + "h");
    parts.push(m + "m");
    return parts.join(" ");
  }

  function kvBox(label, value){
    return el("div", {class:"kv-box"}, [
      el("span", {class:"kv-label", text:label}),
      el("span", {class:"kv-value", text:value}),
    ]);
  }

  function makeTable(headers, rows){
    const tbl = el("table");
    const thead = el("thead");
    const hr = el("tr");
    for(const h of headers) hr.appendChild(el("th", {text:h}));
    thead.appendChild(hr);
    tbl.appendChild(thead);
    const tbody = el("tbody");
    for(const r of rows){
      const tr = el("tr");
      for(const c of r) tr.appendChild(el("td", {text: c === undefined || c === null || c === "" ? "—" : String(c)}));
      tbody.appendChild(tr);
    }
    tbl.appendChild(tbody);
    return el("div", {class:"scroll"}, [tbl]);
  }

  function renderTelemetryContent(container, resp){
    container.replaceChildren();
    const backend = resp && resp.telemetry_backend ? resp.telemetry_backend : "unknown";
    const t = resp && resp.telemetry ? resp.telemetry : null;
    container.appendChild(el("div", {class:"muted", text: "Telemetry backend: " + backend}));
    if(!t){
      container.appendChild(el("p", {class:"muted mt-xs", text:"No telemetry snapshot reported for this host yet."}));
      return;
    }

    // Host metadata
    const metaGrid = el("div", {class:"kv-grid"}, [
      kvBox("Hostname", t.hostname || "—"),
      kvBox("OS / Arch", (t.os || "—") + " / " + (t.arch || "—")),
      kvBox("Uptime", fmtUptime(t.uptime_sec)),
      kvBox("Captured at", t.captured_at || "—"),
    ]);
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Host metadata"}), metaGrid);

    // Disk
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Disk"}));
    if(t.disk){
      container.appendChild(el("div", {class:"kv-grid"}, [
        kvBox("Aggregate used / total", fmtBytes(t.disk.used_bytes) + " / " + fmtBytes(t.disk.total_bytes)),
        kvBox("Aggregate free", fmtBytes(t.disk.free_bytes)),
        kvBox("Used %", fmtPct(t.disk.used_pct)),
      ]));
      if(Array.isArray(t.disk.volumes) && t.disk.volumes.length){
        container.appendChild(makeTable(
          ["Mount", "FS", "Used", "Free", "Total", "Used %"],
          t.disk.volumes.map(v => [v.mount, v.fs || "—", fmtBytes(v.used_bytes), fmtBytes(v.free_bytes), fmtBytes(v.total_bytes), fmtPct(v.used_pct)])
        ));
      }
    } else {
      container.appendChild(el("p", {class:"muted", text:"No disk telemetry."}));
    }

    // RAM
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"RAM & swap"}));
    if(t.ram){
      container.appendChild(el("div", {class:"kv-grid"}, [
        kvBox("Used / Total", fmtBytes(t.ram.used_bytes) + " / " + fmtBytes(t.ram.total_bytes)),
        kvBox("Free / Available", fmtBytes(t.ram.free_bytes) + " / " + fmtBytes(t.ram.available_bytes)),
        kvBox("RAM used %", fmtPct(t.ram.used_pct)),
        kvBox("Swap used / total", fmtBytes(t.ram.swap_used_bytes) + " / " + fmtBytes(t.ram.swap_total_bytes)),
      ]));
    } else {
      container.appendChild(el("p", {class:"muted", text:"No RAM telemetry."}));
    }

    // CPU
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"CPU (big / small cores, utilization & frequencies)"}));
    if(t.cpu){
      container.appendChild(el("div", {class:"kv-grid"}, [
        kvBox("Model", t.cpu.model || "—"),
        kvBox("Cores / Threads", fmtNum(t.cpu.total_cores) + " / " + fmtNum(t.cpu.logical_threads)),
        kvBox("Big / Small cores", fmtNum(t.cpu.big_cores) + " big / " + fmtNum(t.cpu.small_cores) + " small"),
        kvBox("Total utilization", fmtPct(t.cpu.total_util_pct)),
        kvBox("Big / Small util", fmtPct(t.cpu.big_util_pct) + " / " + fmtPct(t.cpu.small_util_pct)),
        kvBox("Load (1m / 5m / 15m)", fmtNum(t.cpu.load_1m) + " / " + fmtNum(t.cpu.load_5m) + " / " + fmtNum(t.cpu.load_15m)),
        kvBox("Current freq", fmtNum(t.cpu.freq_mhz, " MHz")),
        kvBox("Big / Small max MHz", fmtNum(t.cpu.big_max_mhz, " MHz") + " / " + fmtNum(t.cpu.small_max_mhz, " MHz")),
      ]));
    } else {
      container.appendChild(el("p", {class:"muted", text:"No CPU telemetry."}));
    }

    // Network & bandwidth
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Network & bandwidth"}));
    if(t.network){
      container.appendChild(el("div", {class:"kv-grid"}, [
        kvBox("Estimated download", fmtNum(t.network.estimated_download_mbps, " Mbps")),
        kvBox("Estimated upload", fmtNum(t.network.estimated_upload_mbps, " Mbps")),
        kvBox("Last bandwidth probe", t.network.last_bandwidth_probe_at || "—"),
      ]));
      if(Array.isArray(t.network.nics) && t.network.nics.length){
        container.appendChild(makeTable(
          ["NIC", "State", "MAC", "IPv4", "IPv6", "CIDRs / Networks", "Speed", "RX", "TX"],
          t.network.nics.map(n => [
            n.name,
            n.state || "—",
            n.mac || "—",
            (n.ipv4 || []).join(", ") || "—",
            (n.ipv6 || []).join(", ") || "—",
            (n.cidrs || []).join(", ") || "—",
            fmtNum(n.speed_mbps, " Mbps"),
            fmtRate(n.rx_bps),
            fmtRate(n.tx_bps),
          ])
        ));
      }
    } else {
      container.appendChild(el("p", {class:"muted", text:"No network telemetry."}));
    }

    // Open ports
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Open ports"}));
    if(Array.isArray(t.ports) && t.ports.length){
      container.appendChild(makeTable(
        ["Proto", "Address", "Port", "PID", "Process", "State"],
        t.ports.map(p => [p.proto, p.address, p.port, p.pid ?? "—", p.pname || "—", p.state || "—"])
      ));
    } else {
      container.appendChild(el("p", {class:"muted", text:"No open ports reported."}));
    }

    // Running services
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Running services & usage"}));
    if(Array.isArray(t.services) && t.services.length){
      container.appendChild(makeTable(
        ["Service", "Status", "Sub-state", "PID", "CPU %", "Memory", "Disk Read", "Disk Write"],
        t.services.map(s => [
          s.name,
          s.status,
          s.sub_state || "—",
          s.pid ?? "—",
          fmtPct(s.cpu_pct),
          fmtBytes(s.mem_bytes),
          fmtRate(s.disk_read_bps),
          fmtRate(s.disk_write_bps),
        ])
      ));
    } else {
      container.appendChild(el("p", {class:"muted", text:"No running services reported."}));
    }

    // Top-N processes (CPU, Memory, Disk)
    const procSections = [
      ["Top CPU processes", t.top_cpu],
      ["Top memory processes", t.top_memory],
      ["Top disk processes", t.top_disk],
    ];
    for(const [title, list] of procSections){
      container.appendChild(el("h4", {class:"mt-sm mb-xs", text:title}));
      if(Array.isArray(list) && list.length){
        container.appendChild(makeTable(
          ["PID", "Process", "User", "CPU %", "Memory", "Disk", "Command"],
          list.map(p => [p.pid, p.pname, p.user || "—", fmtPct(p.cpu_pct), fmtBytes(p.mem_bytes), fmtRate(p.disk_bps), p.cmdline || "—"])
        ));
      } else {
        container.appendChild(el("p", {class:"muted", text:"None reported."}));
      }
    }

    // Watched processes
    container.appendChild(el("h4", {class:"mt-sm mb-xs", text:"Watched processes"}));
    if(Array.isArray(t.watched_processes) && t.watched_processes.length){
      container.appendChild(makeTable(
        ["PID", "Expected process", "Alive", "Actual process"],
        t.watched_processes.map(w => [w.pid ?? "—", w.pname || "—", w.alive ? "alive" : "dead", w.actual_pname || "—"])
      ));
    } else {
      container.appendChild(el("p", {class:"muted", text:"No watched processes reported."}));
    }
  }

  function parseJsonObject(raw, label){
    const trimmed = String(raw || "").trim();
    if(!trimmed) return {};
    let parsed;
    try{
      parsed = JSON.parse(trimmed);
    }catch(err){
      throw new Error(label + " must be valid JSON: " + (err instanceof Error ? err.message : "parse error"));
    }
    if(!parsed || typeof parsed !== "object" || Array.isArray(parsed)){
      throw new Error(label + " must be a JSON object.");
    }
    return parsed;
  }

  function fieldWrap(labelText, inputNode){
    return el("div", {}, [
      el("label", {class:"field-label", text:labelText}),
      inputNode,
    ]);
  }

  function buildTransportsEditor(h){
    const details = el("details", {}, [
      el("summary", {text: "Transports (" + (h.transports || []).length + ")"})
    ]);
    const listBox = el("div", {class:"mt-xs"});
    const transports = Array.isArray(h.transports) ? h.transports.slice() : [];

    const idInput = el("input", {placeholder:"e.g. cf-primary", autocomplete:"off"});
    const kindSelect = el("select", {}, TRANSPORT_KINDS.map(k => el("option", {value:k, text:k})));
    const prioInput = el("input", {type:"number", min:"1", max:"1000", value:"10"});
    const enabledCb = el("input", {type:"checkbox", checked:true});

    // cloudflare_tunnel fields
    const cfUrl = el("input", {placeholder:"https://host.example.com", autocomplete:"off"});
    const cfTunnelId = el("input", {placeholder:"tunnel UUID or name", autocomplete:"off"});
    const cfPort = el("input", {type:"number", min:"1", max:"65535", placeholder:"443"});
    const cfAccessIdSec = el("input", {placeholder:"secret name (e.g. cf.access.client-id)", autocomplete:"off"});
    const cfAccessSecretSec = el("input", {placeholder:"secret name (e.g. cf.access.client-secret)", autocomplete:"off"});
    const cfBearerSec = el("input", {placeholder:"secret name (e.g. host.bearer)", autocomplete:"off"});
    const cfPanel = el("div", {class:"grid mt-xs hidden-panel"}, [
      fieldWrap("URL", cfUrl),
      fieldWrap("Tunnel ID", cfTunnelId),
      fieldWrap("Port", cfPort),
      fieldWrap("Access Client ID secret name", cfAccessIdSec),
      fieldWrap("Access Client Secret secret name", cfAccessSecretSec),
      fieldWrap("Bearer secret name", cfBearerSec),
    ]);

    // tailscale_relay fields
    const tsRelayHost = el("input", {placeholder:"relay host_id", autocomplete:"off"});
    const tsTargetAddr = el("input", {placeholder:"100.x.y.z or MagicDNS name", autocomplete:"off"});
    const tsPort = el("input", {type:"number", min:"1", max:"65535", placeholder:"8080"});
    const tsAuthSec = el("input", {placeholder:"secret name (e.g. tailscale.relay-auth)", autocomplete:"off"});
    const tsPanel = el("div", {class:"grid mt-xs hidden-panel", hidden:true}, [
      fieldWrap("Relay host ID", tsRelayHost),
      fieldWrap("Target address", tsTargetAddr),
      fieldWrap("Port", tsPort),
      fieldWrap("Auth secret name", tsAuthSec),
    ]);

    // ssh_relay fields
    const sshRelayHost = el("input", {placeholder:"relay host_id", autocomplete:"off"});
    const sshUser = el("input", {placeholder:"ubuntu", autocomplete:"off"});
    const sshHost = el("input", {placeholder:"10.0.0.5", autocomplete:"off"});
    const sshPort = el("input", {type:"number", min:"1", max:"65535", placeholder:"22"});
    const sshKeySec = el("input", {placeholder:"secret name (e.g. ssh.key.amd6)", autocomplete:"off"});
    const sshPinnedKey = el("input", {placeholder:"ssh-ed25519 AAAA...", autocomplete:"off"});
    const sshPanel = el("div", {class:"grid mt-xs hidden-panel", hidden:true}, [
      fieldWrap("Relay host ID", sshRelayHost),
      fieldWrap("SSH user", sshUser),
      fieldWrap("SSH host", sshHost),
      fieldWrap("SSH port", sshPort),
      fieldWrap("SSH key secret name", sshKeySec),
      fieldWrap("Pinned host key", sshPinnedKey),
    ]);

    // desktop_commander fields
    const dcUrl = el("input", {placeholder:"https://dc.example.com", autocomplete:"off"});
    const dcBearerSec = el("input", {placeholder:"secret name (e.g. dc.bearer)", autocomplete:"off"});
    const dcPanel = el("div", {class:"grid mt-xs hidden-panel", hidden:true}, [
      fieldWrap("Desktop Commander URL", dcUrl),
      fieldWrap("Bearer secret name", dcBearerSec),
    ]);

    function syncKindPanels(){
      const k = kindSelect.value;
      cfPanel.hidden = k !== "cloudflare_tunnel";
      tsPanel.hidden = k !== "tailscale_relay";
      sshPanel.hidden = k !== "ssh_relay";
      dcPanel.hidden = k !== "desktop_commander";
    }
    kindSelect.addEventListener("change", syncKindPanels);

    function loadIntoForm(t){
      idInput.value = t.id || "";
      kindSelect.value = TRANSPORT_KINDS.includes(t.kind) ? t.kind : "cloudflare_tunnel";
      prioInput.value = String(t.priority ?? 10);
      enabledCb.checked = t.enabled !== false;
      cfUrl.value = t.kind === "cloudflare_tunnel" ? (t.url || "") : "";
      cfTunnelId.value = t.tunnel_id || "";
      cfPort.value = t.kind === "cloudflare_tunnel" && t.port ? String(t.port) : "";
      cfAccessIdSec.value = t.access_client_id_secret || "";
      cfAccessSecretSec.value = t.access_client_secret_secret || "";
      cfBearerSec.value = t.kind === "cloudflare_tunnel" ? (t.bearer_secret || "") : "";
      tsRelayHost.value = t.kind === "tailscale_relay" ? (t.relay_host_id || "") : "";
      tsTargetAddr.value = t.target_address || "";
      tsPort.value = t.kind === "tailscale_relay" && t.port ? String(t.port) : "";
      tsAuthSec.value = t.auth_secret || "";
      sshRelayHost.value = t.kind === "ssh_relay" ? (t.relay_host_id || "") : "";
      sshUser.value = t.ssh_user || "";
      sshHost.value = t.ssh_host || "";
      sshPort.value = t.ssh_port ? String(t.ssh_port) : "";
      sshKeySec.value = t.ssh_key_secret || "";
      sshPinnedKey.value = t.pinned_host_key || "";
      dcUrl.value = t.kind === "desktop_commander" ? (t.url || "") : "";
      dcBearerSec.value = t.kind === "desktop_commander" ? (t.bearer_secret || "") : "";
      syncKindPanels();
    }

    async function saveTransports(nextList, msg){
      try{
        await api("/api/hosts/" + encodeURIComponent(h.host_id), {
          method:"PATCH",
          body:JSON.stringify({transports: nextList}),
        });
        statusEl.textContent = msg;
        await loadHosts(true);
      }catch(e){
        statusEl.textContent = "Transport update failed: " + e.message;
      }
    }

    if(!transports.length){
      listBox.appendChild(el("p", {class:"muted", text:"No transports configured yet."}));
    } else {
      for(const t of transports){
        const summaryBits = [t.kind, "id=" + t.id, "priority=" + t.priority];
        if(t.url) summaryBits.push("url=" + t.url);
        if(t.relay_host_id) summaryBits.push("relay=" + t.relay_host_id);
        if(t.ssh_host) summaryBits.push("ssh=" + (t.ssh_user ? t.ssh_user + "@" : "") + t.ssh_host);
        if(t.target_address) summaryBits.push("target=" + t.target_address);
        listBox.appendChild(el("div", {class:"transport-row row between"}, [
          el("div", {}, [
            el("span", {class:"pill " + (t.enabled ? "online" : "offline"), text: t.enabled ? "enabled" : "disabled"}),
            el("span", {class:"muted", text: " " + summaryBits.join(" · ")}),
          ]),
          el("div", {class:"row"}, [
            el("button", {type:"button", class:"ghost", text: t.enabled ? "Disable" : "Enable", events:{click: ()=>{
              const next = transports.map(x => x.id === t.id ? Object.assign({}, x, {enabled: !x.enabled}) : x);
              saveTransports(next, "Updated transport " + t.id + ".");
            }}}),
            el("button", {type:"button", class:"ghost", text:"Edit", events:{click: ()=>{ loadIntoForm(t); }}}),
            el("button", {type:"button", class:"danger", text:"Remove", events:{click: ()=>{
              const next = transports.filter(x => x.id !== t.id);
              saveTransports(next, "Removed transport " + t.id + ".");
            }}}),
          ]),
        ]));
      }
    }

    const form = el("form", {class:"subcard", events:{submit: (ev)=>{
      ev.preventDefault();
      const id = idInput.value.trim();
      if(!id){ statusEl.textContent = "Transport ID is required."; return; }
      const kind = kindSelect.value;
      const priority = Math.max(1, Number(prioInput.value) || 10);
      const nextT = { id, kind, enabled: enabledCb.checked, priority };
      const optStr = (v) => { const s = v.trim(); return s ? s : undefined; };
      const optNum = (v) => { const n = Number(v.trim()); return v.trim() && Number.isFinite(n) && n > 0 ? Math.trunc(n) : undefined; };
      if(kind === "cloudflare_tunnel"){
        if(optStr(cfUrl.value)) nextT.url = optStr(cfUrl.value);
        if(optStr(cfTunnelId.value)) nextT.tunnel_id = optStr(cfTunnelId.value);
        if(optNum(cfPort.value)) nextT.port = optNum(cfPort.value);
        if(optStr(cfAccessIdSec.value)) nextT.access_client_id_secret = optStr(cfAccessIdSec.value);
        if(optStr(cfAccessSecretSec.value)) nextT.access_client_secret_secret = optStr(cfAccessSecretSec.value);
        if(optStr(cfBearerSec.value)) nextT.bearer_secret = optStr(cfBearerSec.value);
      } else if(kind === "tailscale_relay"){
        if(optStr(tsRelayHost.value)) nextT.relay_host_id = optStr(tsRelayHost.value);
        if(optStr(tsTargetAddr.value)) nextT.target_address = optStr(tsTargetAddr.value);
        if(optNum(tsPort.value)) nextT.port = optNum(tsPort.value);
        if(optStr(tsAuthSec.value)) nextT.auth_secret = optStr(tsAuthSec.value);
      } else if(kind === "ssh_relay"){
        if(optStr(sshRelayHost.value)) nextT.relay_host_id = optStr(sshRelayHost.value);
        if(optStr(sshUser.value)) nextT.ssh_user = optStr(sshUser.value);
        if(optStr(sshHost.value)) nextT.ssh_host = optStr(sshHost.value);
        if(optNum(sshPort.value)) nextT.ssh_port = optNum(sshPort.value);
        if(optStr(sshKeySec.value)) nextT.ssh_key_secret = optStr(sshKeySec.value);
        if(optStr(sshPinnedKey.value)) nextT.pinned_host_key = optStr(sshPinnedKey.value);
      } else if(kind === "desktop_commander"){
        if(optStr(dcUrl.value)) nextT.url = optStr(dcUrl.value);
        if(optStr(dcBearerSec.value)) nextT.bearer_secret = optStr(dcBearerSec.value);
      }
      const exists = transports.some(x => x.id === id);
      const nextList = exists ? transports.map(x => x.id === id ? nextT : x) : transports.concat([nextT]);
      saveTransports(nextList, (exists ? "Updated" : "Added") + " transport " + id + ".");
    }}}, [
      el("h4", {class:"mb-xs", text:"Add / Save Transport (secret names only — never raw secrets)"}),
      el("div", {class:"grid"}, [
        fieldWrap("Transport ID", idInput),
        fieldWrap("Kind", kindSelect),
        fieldWrap("Priority", prioInput),
        el("div", {class:"row mt-md"}, [
          el("label", {class:"check-inline"}, [enabledCb, el("span", {text:"Enabled"})]),
        ]),
      ]),
      cfPanel,
      tsPanel,
      sshPanel,
      dcPanel,
      el("div", {class:"row mt-sm"}, [
        el("button", {type:"submit", text:"Save transport"}),
      ]),
    ]);

    details.appendChild(listBox);
    details.appendChild(form);
    return details;
  }

  function buildConfigureDrawer(h){
    const kindSelect = el("select", {}, [
      el("option", {value:"", text:"Auto (highest priority enabled transport)"}),
      ...TRANSPORT_KINDS.map(k => el("option", {value:k, text:k})),
    ]);
    const repairCb = el("input", {type:"checkbox", checked:false});
    const patchArea = el("textarea", {rows:"4", spellcheck:"false", value:"{}"});
    const outPre = el("pre", {hidden:true});
    ephemeralOutputs.add(outPre);

    const form = el("form", {class:"mt-xs", events:{submit: async(ev)=>{
      ev.preventDefault();
      try{
        const configPatch = parseJsonObject(patchArea.value, "config_patch");
        const payload = { repair: repairCb.checked, config_patch: configPatch };
        if(kindSelect.value) payload.transport_kind = kindSelect.value;
        statusEl.textContent = "Running remote configure on " + h.host_id + "…";
        const res = await api("/api/hosts/" + encodeURIComponent(h.host_id) + "/configure", {
          method:"POST",
          body:JSON.stringify(payload),
        });
        outPre.hidden = false;
        outPre.textContent = JSON.stringify(res, null, 2);
        statusEl.textContent = "Remote configure completed on " + h.host_id + (res.transport_used ? (" via " + res.transport_used) : "") + ".";
      }catch(e){
        outPre.hidden = false;
        outPre.textContent = "Error: " + e.message;
        statusEl.textContent = "Remote configure failed: " + e.message;
      }
    }}}, [
      el("div", {class:"grid"}, [
        fieldWrap("Transport kind", kindSelect),
        el("div", {class:"row mt-md"}, [
          el("label", {class:"check-inline"}, [repairCb, el("span", {text:"Repair host configuration"})]),
        ]),
      ]),
      el("div", {class:"mt-xs"}, [fieldWrap("config_patch (JSON object)", patchArea)]),
      el("div", {class:"row mt-sm"}, [
        el("button", {type:"submit", text:"Remote Configure / Repair"}),
      ]),
      outPre,
    ]);

    return el("details", {}, [
      el("summary", {text:"Remote Configure / Repair"}),
      form,
    ]);
  }

  function buildHostConfigDrawer(h){
    const nameInput = el("input", {value: h.display_name || "", placeholder:"Display name"});
    const tagsInput = el("input", {value: (h.tags || []).join(", "), placeholder:"laptop, amd"});
    const expInput = el("input", {value: (h.expected_capabilities || []).join(", "), placeholder:"shell, opencode"});
    const disallowCb = el("input", {type:"checkbox", checked: Boolean(h.disallow_extra_capabilities)});

    const form = el("form", {class:"mt-xs", events:{submit: async(ev)=>{
      ev.preventDefault();
      try{
        await api("/api/hosts/" + encodeURIComponent(h.host_id), {
          method:"PATCH",
          body:JSON.stringify({
            display_name: nameInput.value.trim(),
            tags: csvList(tagsInput.value),
            expected_capabilities: csvList(expInput.value),
            disallow_extra_capabilities: disallowCb.checked,
          }),
        });
        statusEl.textContent = "Saved host configuration for " + h.host_id + ".";
        await loadHosts(true);
      }catch(e){
        statusEl.textContent = "Save host config failed: " + e.message;
      }
    }}}, [
      el("div", {class:"grid"}, [
        fieldWrap("Display name", nameInput),
        fieldWrap("Tags (csv)", tagsInput),
        fieldWrap("Expected capabilities (csv)", expInput),
      ]),
      el("div", {class:"mt-xs"}, [
        el("label", {class:"check-inline"}, [disallowCb, el("span", {text:"Disallow extra capabilities"})]),
      ]),
      el("div", {class:"row mt-sm"}, [
        el("button", {type:"submit", text:"Save host config"}),
      ]),
    ]);

    return el("details", {}, [
      el("summary", {text:"Host configuration (name, tags, expected caps)"}),
      form,
    ]);
  }

  function buildCapabilitiesSection(h){
    const wrap = el("div", {class:"mt-sm"});
    wrap.appendChild(el("h3", {class:"mb-xs", text:"Capabilities"}));

    for(const [capName, st] of Object.entries(h.capabilities || {})){
      const enabledCb = el("input", {type:"checkbox", checked: Boolean(st.enabled)});
      const poolableCb = el("input", {type:"checkbox", checked: Boolean(st.poolable)});
      const expectedCb = el("input", {type:"checkbox", checked: Boolean(st.expected)});
      const cfgArea = el("textarea", {rows:"3", spellcheck:"false", value: JSON.stringify(st.config || {}, null, 2)});
      const testBadge = el("span", {
        class: "pill " + (st.last_selftest_ok === true ? "online" : st.last_selftest_ok === false ? "offline" : ""),
        text: st.last_selftest_ok === true
          ? ("pass" + (typeof st.last_selftest_latency_ms === "number" ? (" · " + st.last_selftest_latency_ms + "ms") : ""))
          : st.last_selftest_ok === false
            ? ("fail" + (typeof st.last_selftest_latency_ms === "number" ? (" · " + st.last_selftest_latency_ms + "ms") : ""))
            : "untested",
      });
      const detailLine = el("div", {
        class:"muted mt-xs",
        text: st.last_selftest_detail ? ("Last self-test: " + st.last_selftest_detail) : "",
        hidden: !st.last_selftest_detail,
      });

      const capCard = el("div", {class:"cap-row"}, [
        el("div", {class:"row between"}, [
          el("div", {class:"row"}, [
            el("strong", {text: capName}),
            el("span", {class:"pill " + (st.present ? "online" : "warn"), text: st.present ? "present" : "missing"}),
            testBadge,
          ]),
          el("div", {class:"row"}, [
            el("label", {class:"check-inline"}, [enabledCb, el("span", {text:"enabled"})]),
            el("label", {class:"check-inline"}, [poolableCb, el("span", {text:"poolable"})]),
            el("label", {class:"check-inline"}, [expectedCb, el("span", {text:"expected"})]),
            el("button", {type:"button", class:"ghost", text:"Self-Test", events:{click: async()=>{
              statusEl.textContent = "Self-testing " + capName + " on " + h.host_id + "…";
              try{
                const r = await api("/api/hosts/" + encodeURIComponent(h.host_id) + "/selftest", {
                  method:"POST",
                  body:JSON.stringify({capability: capName}),
                });
                const first = Array.isArray(r.results) ? r.results[0] : null;
                if(first){
                  testBadge.className = "pill " + (first.ok ? "online" : "offline");
                  testBadge.textContent = (first.ok ? "pass" : "fail") + " · " + first.latency_ms + "ms";
                  detailLine.hidden = false;
                  detailLine.textContent = "Self-test (" + (first.transport_used || "none") + "): " + (first.detail || "");
                  statusEl.textContent = capName + " self-test " + (first.ok ? "passed" : "failed") + " (" + first.latency_ms + "ms).";
                } else {
                  statusEl.textContent = capName + " self-test returned no results.";
                }
              }catch(e){
                statusEl.textContent = "Self-test failed: " + e.message;
              }
            }}}),
          ]),
        ]),
        detailLine,
        el("details", {}, [
          el("summary", {text:"Edit " + capName + " config JSON"}),
          el("div", {class:"mt-xs"}, [
            cfgArea,
            el("div", {class:"row mt-xs"}, [
              el("button", {type:"button", text:"Save capability", events:{click: async()=>{
                try{
                  const parsedCfg = parseJsonObject(cfgArea.value, capName + " config");
                  const capPatch = {};
                  capPatch[capName] = {
                    enabled: enabledCb.checked,
                    poolable: poolableCb.checked,
                    expected: expectedCb.checked,
                    config: parsedCfg,
                  };
                  await api("/api/hosts/" + encodeURIComponent(h.host_id), {
                    method:"PATCH",
                    body:JSON.stringify({capabilities: capPatch}),
                  });
                  statusEl.textContent = "Updated capability " + capName + " on " + h.host_id + ".";
                  await loadHosts(true);
                }catch(e){
                  statusEl.textContent = "Capability update failed: " + e.message;
                }
              }}}),
            ]),
          ]),
        ]),
      ]);

      // Quick checkbox save when toggling enabled/poolable/expected directly
      const quickSave = async()=>{
        try{
          const capPatch = {};
          capPatch[capName] = {
            enabled: enabledCb.checked,
            poolable: poolableCb.checked,
            expected: expectedCb.checked,
          };
          await api("/api/hosts/" + encodeURIComponent(h.host_id), {
            method:"PATCH",
            body:JSON.stringify({capabilities: capPatch}),
          });
          statusEl.textContent = "Saved " + capName + " flags on " + h.host_id + ".";
        }catch(e){
          statusEl.textContent = "Flag save failed: " + e.message;
        }
      };
      enabledCb.addEventListener("change", quickSave);
      poolableCb.addEventListener("change", quickSave);
      expectedCb.addEventListener("change", quickSave);

      wrap.appendChild(capCard);
    }

    // Add / configure new capability form
    const newCapName = el("input", {placeholder:"Capability name (e.g. gpu)"});
    const newCapEn = el("input", {type:"checkbox", checked:true});
    const newCapPool = el("input", {type:"checkbox", checked:true});
    const newCapExp = el("input", {type:"checkbox", checked:false});
    const newCapCfg = el("textarea", {rows:"2", spellcheck:"false", value:"{}"});
    wrap.appendChild(el("details", {}, [
      el("summary", {text:"Add / configure capability"}),
      el("form", {class:"mt-xs", events:{submit: async(ev)=>{
        ev.preventDefault();
        const cname = newCapName.value.trim();
        if(!cname){ statusEl.textContent = "Capability name is required."; return; }
        try{
          const parsedCfg = parseJsonObject(newCapCfg.value, cname + " config");
          const capPatch = {};
          capPatch[cname] = {
            enabled: newCapEn.checked,
            poolable: newCapPool.checked,
            expected: newCapExp.checked,
            config: parsedCfg,
          };
          await api("/api/hosts/" + encodeURIComponent(h.host_id), {
            method:"PATCH",
            body:JSON.stringify({capabilities: capPatch}),
          });
          statusEl.textContent = "Saved capability " + cname + " on " + h.host_id + ".";
          await loadHosts(true);
        }catch(e){
          statusEl.textContent = "Add capability failed: " + e.message;
        }
      }}}, [
        el("div", {class:"grid"}, [
          fieldWrap("Capability name", newCapName),
          el("div", {class:"row mt-md"}, [
            el("label", {class:"check-inline"}, [newCapEn, el("span", {text:"enabled"})]),
            el("label", {class:"check-inline"}, [newCapPool, el("span", {text:"poolable"})]),
            el("label", {class:"check-inline"}, [newCapExp, el("span", {text:"expected"})]),
          ]),
        ]),
        el("div", {class:"mt-xs"}, [fieldWrap("Config JSON", newCapCfg)]),
        el("div", {class:"row mt-xs"}, [el("button", {type:"submit", text:"Add / save capability"})]),
      ]),
    ]));

    return wrap;
  }

  async function loadHosts(preserveStatus){
    if(!preserveStatus) statusEl.textContent = "Refreshing hosts…";
    try{
      const data = await api("/api/hosts");
      badgeEl.textContent = "Telemetry store: " + (data.telemetry_backend || "unknown") + " (zero D1/R2 writes)";
      listEl.replaceChildren();
      ephemeralOutputs.clear();
      const hosts = data.hosts || [];
      if(!hosts.length){
        listEl.appendChild(el("p", {class:"muted", text:"No hosts registered yet. Use Enroll host to register a machine."}));
        if(!preserveStatus) statusEl.textContent = "";
        return;
      }
      for(const h of hosts){
        const card = el("article", {class:"card"});

        const telemetryBody = el("div", {class:"mt-xs"});
        const telemetryPanel = el("div", {class:"subcard", hidden:true}, [
          el("div", {class:"row between"}, [
            el("h3", {class:"mb-xs", text:"Live telemetry"}),
            el("button", {type:"button", class:"ghost", text:"Refresh telemetry", events:{click: ()=>fetchTelemetry()}}),
          ]),
          telemetryBody,
        ]);
        ephemeralOutputs.add(telemetryBody);

        async function fetchTelemetry(){
          telemetryBody.replaceChildren(el("p", {class:"muted", text:"Loading telemetry…"}));
          try{
            const tResp = await api("/api/hosts/" + encodeURIComponent(h.host_id) + "/telemetry");
            renderTelemetryContent(telemetryBody, tResp);
          }catch(e){
            telemetryBody.replaceChildren(el("p", {class:"warn-banner", text:"Telemetry unavailable: " + e.message}));
          }
        }

        const head = el("div", {class:"row between"}, [
          el("div", {}, [
            el("h2", {class:"mb-xs", text: h.display_name || h.host_id}),
            el("div", {class:"muted", text: h.host_id + " · " + h.hostname + (h.last_seen_at ? (" · last seen " + h.last_seen_at) : " · never seen") + ((h.tags && h.tags.length) ? (" · tags: " + h.tags.join(", ")) : "")}),
          ]),
          el("div", {class:"row"}, [
            el("span", {class:"pill " + (h.status === "online" ? "online" : h.status === "degraded" || h.status === "draining" ? "warn" : "offline"), text: h.status}),
            el("button", {type:"button", class:"ghost", text:"Telemetry", events:{click: async()=>{
              telemetryPanel.hidden = !telemetryPanel.hidden;
              if(!telemetryPanel.hidden) await fetchTelemetry();
            }}}),
            el("button", {type:"button", class:"ghost", text: h.enabled ? "Disable host" : "Enable host", events:{click: async()=>{
              try{
                await api("/api/hosts/" + encodeURIComponent(h.host_id), {method:"PATCH", body:JSON.stringify({enabled: !h.enabled})});
                statusEl.textContent = (h.enabled ? "Disabled" : "Enabled") + " host " + h.host_id + ".";
                await loadHosts(true);
              }catch(e){ statusEl.textContent = "Update failed: " + e.message; }
            }}}),
            el("button", {type:"button", text:"Self-Test All", events:{click: async()=>{
              statusEl.textContent = "Running self-tests on " + h.host_id + "…";
              try{
                const r = await api("/api/hosts/" + encodeURIComponent(h.host_id) + "/selftest", {method:"POST", body:"{}"});
                statusEl.textContent = "Self-test done: " + (r.results || []).filter(x=>x.ok).length + "/" + (r.results || []).length + " passed.";
                await loadHosts(true);
              }catch(e){ statusEl.textContent = "Self-test failed: " + e.message; }
            }}}),
          ]),
        ]);
        card.appendChild(head);

        if(h.warnings && h.warnings.length){
          const wBox = el("div", {class:"mt-xs"});
          for(const w of h.warnings){
            wBox.appendChild(el("div", {
              class:"warn-banner",
              role:"alert",
              text: (w.capability ? ("[" + w.capability + "] ") : "") + (w.message || w.code),
            }));
          }
          card.appendChild(wBox);
        }

        // Per-purpose toggle buttons (8 canonical HOST_PURPOSES unioned with any extra keys on h.purposes)
        const purposeKeys = Array.from(new Set(HOST_PURPOSES.concat(Object.keys(h.purposes || {}))));
        const purposeRow = el("div", {class:"row mt-sm"});
        purposeRow.appendChild(el("span", {class:"muted", text:"Purposes:"}));
        for(const pKey of purposeKeys){
          const on = Boolean(h.purposes && h.purposes[pKey]);
          purposeRow.appendChild(el("button", {
            type:"button",
            class: on ? "active-toggle" : "inactive-toggle",
            text: pKey + (on ? " ✓" : " ✕"),
            events:{click: async()=>{
              try{
                const patch = {};
                patch[pKey] = !on;
                await api("/api/hosts/" + encodeURIComponent(h.host_id), {
                  method:"PATCH",
                  body:JSON.stringify({purposes: patch}),
                });
                statusEl.textContent = "Purpose " + pKey + " set to " + (!on ? "enabled" : "disabled") + " on " + h.host_id + ".";
                await loadHosts(true);
              }catch(e){ statusEl.textContent = "Purpose toggle failed: " + e.message; }
            }},
          }));
        }
        card.appendChild(purposeRow);

        card.appendChild(telemetryPanel);
        card.appendChild(buildCapabilitiesSection(h));
        card.appendChild(buildHostConfigDrawer(h));
        card.appendChild(buildTransportsEditor(h));
        card.appendChild(buildConfigureDrawer(h));

        listEl.appendChild(card);
      }
      if(!preserveStatus) statusEl.textContent = "";
    }catch(e){
      statusEl.textContent = "Failed to load hosts: " + e.message;
    }
  }

  async function loadSessions(){
    try{
      const data = await api("/api/hosts/sessions");
      sessionsEl.replaceChildren();
      const rows = data.sessions || [];
      if(!rows.length){ sessionsEl.textContent = "No sticky sessions."; return; }
      for(const s of rows){
        const meta = [
          s.session_id + " -> " + s.pinned_host_id,
          s.pool_id ? ("pool " + s.pool_id) : "direct",
          "requests: " + (s.request_count ?? 0),
          s.watch_pid || s.watch_pname ? ("watch: " + (s.watch_pname || "") + (s.watch_pid ? ("#" + s.watch_pid) : "") + " [" + (s.watch_status || "unverified") + "]") : null,
          s.status,
        ].filter(Boolean).join(" · ");

        const rowChildren = [
          el("span", {class:"pill " + (s.status === "active" ? "online" : ""), text: meta}),
          el("button", {type:"button", class:"ghost", text:"History", events:{click: async()=>{
            try{
              const h = await api("/api/hosts/sessions/" + encodeURIComponent(s.session_id) + "/history");
              historyEl.hidden = false;
              historyEl.textContent = JSON.stringify(h, null, 2);
            }catch(e){ statusEl.textContent = "History failed: " + e.message; }
          }}}),
        ];
        if(s.status === "active"){
          rowChildren.push(el("button", {type:"button", class:"danger", text:"Close", events:{click: async()=>{
            try{
              await api("/api/hosts/sessions/" + encodeURIComponent(s.session_id) + "/close", {
                method:"POST",
                body:"{}",
              });
              statusEl.textContent = "Closed session " + s.session_id + ".";
              await loadSessions();
            }catch(e){ statusEl.textContent = "Close session failed: " + e.message; }
          }}}));
        }
        sessionsEl.appendChild(el("div", {class:"row my-xs"}, rowChildren));
      }
    }catch(e){
      sessionsEl.textContent = "Sessions unavailable: " + e.message;
    }
  }

  scanQrBtn.addEventListener("click", async()=>{
    qrModalEl.hidden = false;
    if(!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia){
      qrStatusEl.textContent = "Camera unavailable in this browser; open Enroll host to enter a code manually.";
      return;
    }
    try{
      stopCamera();
      qrModalEl.hidden = false;
      qrStream = await navigator.mediaDevices.getUserMedia({video:{facingMode:"environment"}});
      qrVideoEl.srcObject = qrStream;
      if("BarcodeDetector" in window){
        qrStatusEl.textContent = "Scanning for enrollment QR code…";
        const detector = new window.BarcodeDetector({formats:["qr_code"]});
        qrScanTimer = setInterval(async()=>{
          try{
            const codes = await detector.detect(qrVideoEl);
            if(codes && codes.length){
              const raw = String(codes[0].rawValue || "");
              const target = resolveSafeQrNavigation(raw);
              stopCamera();
              if(target){
                location.assign(target);
              } else {
                statusEl.textContent = "Blocked untrusted QR target: only same-origin /settings/enroll or /e/... URLs are allowed.";
              }
            }
          }catch{}
        }, 400);
      } else {
        qrStatusEl.textContent = "Camera open. Live QR decoding requires BarcodeDetector; open Enroll host to enter codes manually.";
      }
    }catch(e){
      qrStatusEl.textContent = "Could not open camera: " + e.message;
    }
  });
  stopQrBtn.addEventListener("click", stopCamera);

  document.getElementById("refresh-btn").addEventListener("click", ()=>{ loadHosts(false); loadSessions(); });
  document.getElementById("refresh-sessions-btn").addEventListener("click", ()=>{ loadSessions(); });
  window.addEventListener("pagehide", ()=>{
    stopCamera();
    historyEl.textContent = "";
    historyEl.hidden = true;
    statusEl.textContent = "";
    for(const node of ephemeralOutputs){
      if(node.tagName === "PRE"){ node.textContent = ""; node.hidden = true; }
      else node.replaceChildren();
    }
  });
  loadHosts(false);
  loadSessions();
})();
</script>
</body></html>`;
  return new Response(html, { status: 200, headers: cspHeaders(nonce) });
}
