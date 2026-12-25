var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// src/index.js
import { DurableObject } from "cloudflare:workers";

// src/logic.js
var INCIDENT_TITLE_PREFIX = "Queue transport incident:";
var INCIDENT_LABELS = ["kind/bug", "priority/high", "area/infra", "source/fleet-monitor"];
function emptyState() {
  return {
    consecutive_failures: 0,
    window_start: null,
    last_failure_detail: null,
    alerted: false,
    incident: null,
    incident_filed_by_probe: false,
    alert_notified: false,
    recovery_notified: false,
    last_ok: null,
    last_probe: null,
    // Carried across windows:
    last_outage: null,
    // {start, end, incident} of the last alerted window
    pending: []
    // side effects still to deliver (see run.js)
  };
}
__name(emptyState, "emptyState");
function freshWindow(prev, nowMs, lastOutage) {
  return {
    ...emptyState(),
    last_ok: iso(nowMs),
    last_probe: iso(nowMs),
    last_outage: lastOutage === void 0 ? prev.last_outage ?? null : lastOutage,
    pending: Array.isArray(prev.pending) ? prev.pending : []
  };
}
__name(freshWindow, "freshWindow");
function iso(ms) {
  return new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
}
__name(iso, "iso");
function span(startMs, endMs) {
  const minutes = Math.max(0, Math.floor((endMs - startMs) / 6e4));
  const h = Math.floor(minutes / 60);
  const m = minutes % 60;
  return h ? `${h}h${String(m).padStart(2, "0")}m` : `${m}m`;
}
__name(span, "span");
function step(prev, ok, detail, nowMs, threshold) {
  const state = { ...emptyState(), ...prev, last_probe: iso(nowMs) };
  if (ok) {
    if (state.alerted) {
      return {
        state: { ...state, consecutive_failures: 0, last_ok: iso(nowMs) },
        event: "recovered"
      };
    }
    return { state: freshWindow(state, nowMs), event: "ok" };
  }
  state.consecutive_failures = Number(state.consecutive_failures || 0) + 1;
  state.last_failure_detail = detail;
  if (!state.window_start) state.window_start = iso(nowMs);
  if (state.alerted) return { state, event: "down" };
  if (state.consecutive_failures >= threshold) {
    state.alerted = true;
    return { state, event: "alert" };
  }
  return { state, event: "failing" };
}
__name(step, "step");
function finishRecovery(state, nowMs) {
  return freshWindow(state, nowMs, {
    start: state.window_start,
    end: iso(nowMs),
    incident: state.incident ?? null
  });
}
__name(finishRecovery, "finishRecovery");
function incidentTitle(state) {
  return `${INCIDENT_TITLE_PREFIX} repo-queue broker unreachable since ${state.window_start}`;
}
__name(incidentTitle, "incidentTitle");
function alertMessage(state, nowMs) {
  const start = Date.parse(state.window_start);
  return `The repo-queue broker has been unreachable for ${span(start, nowMs)} (${state.consecutive_failures} failed probes since ${state.window_start}), so worker lanes are starving at their health gate.`;
}
__name(alertMessage, "alertMessage");
function recoveryMessage(state, nowMs) {
  const start = Date.parse(state.window_start);
  return `The repo-queue broker is reachable again after about ${span(start, nowMs)} down (${state.window_start} to ${iso(nowMs)}).`;
}
__name(recoveryMessage, "recoveryMessage");
function incidentBody(state, nowMs, probeDesc) {
  return [
    "Filed automatically by the queue transport alert Worker (`pkgs/queue-transport-alert/worker`, code#6369), which probes the broker every 10 minutes from Cloudflare, off the broker host.",
    "",
    `- **Probe:** ${probeDesc}`,
    `- **Failing since:** ${state.window_start}`,
    `- **Consecutive failed probes:** ${state.consecutive_failures}`,
    `- **Last failure:** ${state.last_failure_detail || "n/a"}`,
    "",
    alertMessage(state, nowMs),
    "",
    "No queue task is filed now, because the queue is the thing that is down. When the broker answers again the Worker enqueues one triage task anchored to this issue to find the cause.",
    "",
    "The Worker comments here once when the transport recovers. Close this issue by hand once the outage is understood; automation never closes issues (#10136)."
  ].join("\n");
}
__name(incidentBody, "incidentBody");
function classifyHealthz(status, bodyText) {
  if (status === 200) {
    try {
      const body = JSON.parse(bodyText);
      if (body && body.ok === true) return { ok: true, detail: "" };
      return { ok: false, detail: `HTTP 200 but body was not ok:true: ${clip(bodyText)}` };
    } catch {
      return { ok: false, detail: `HTTP 200 with a non-JSON body: ${clip(bodyText)}` };
    }
  }
  let hint = "";
  if ([301, 302, 303, 307, 401, 403].includes(status)) {
    hint = " (Cloudflare Access refused the probe's service token, or it is unset)";
  } else if ([502, 503, 504, 530].includes(status)) {
    hint = " (the tunnel could not reach the broker)";
  }
  return { ok: false, detail: `HTTP ${status}${hint}: ${clip(bodyText)}` };
}
__name(classifyHealthz, "classifyHealthz");
function clip(text) {
  const t = String(text || "").replace(/\s+/g, " ").trim();
  return t.length <= 200 ? t : `${t.slice(0, 197)}...`;
}
__name(clip, "clip");

// src/github.js
var API = "https://api.github.com";
function makeGitHub(token, repo, fetchImpl = fetch) {
  async function call(method, path, body) {
    const res = await fetchImpl(`${API}${path}`, {
      method,
      headers: {
        Authorization: `Bearer ${token}`,
        Accept: "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "queue-transport-alert-worker",
        ...body ? { "Content-Type": "application/json" } : {}
      },
      body: body ? JSON.stringify(body) : void 0
    });
    const text = await res.text();
    if (!res.ok) {
      throw new Error(`GitHub ${method} ${path} -> HTTP ${res.status}: ${text.slice(0, 200)}`);
    }
    return text ? JSON.parse(text) : null;
  }
  __name(call, "call");
  return {
    /** Number of an open incident issue, or null. */
    async find() {
      const q = `repo:${repo} is:issue is:open in:title "${INCIDENT_TITLE_PREFIX}"`;
      const data = await call("GET", `/search/issues?q=${encodeURIComponent(q)}&per_page=20`);
      const hit = (data.items || []).find((i) => String(i.title || "").startsWith(INCIDENT_TITLE_PREFIX));
      return hit ? hit.number : null;
    },
    async file(title, body) {
      const issue2 = await call("POST", `/repos/${repo}/issues`, { title, body, labels: INCIDENT_LABELS });
      return issue2.number;
    },
    async comment(number, body) {
      await call("POST", `/repos/${repo}/issues/${number}/comments`, { body });
    }
    // Deliberately no close(): automation must never close an issue (#10136).
  };
}
__name(makeGitHub, "makeGitHub");

// src/notify.js
function makeTelegramNotifier(botToken, chatId, fetchImpl = fetch) {
  return /* @__PURE__ */ __name(async function notify(text) {
    const res = await fetchImpl(`https://api.telegram.org/bot${botToken}/sendMessage`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ chat_id: chatId, text, disable_web_page_preview: true })
    });
    const body = await res.text();
    let ok = false;
    try {
      ok = JSON.parse(body).ok === true;
    } catch {
      ok = false;
    }
    if (!res.ok || !ok) throw new Error(`Telegram sendMessage -> HTTP ${res.status}: ${body.slice(0, 200)}`);
  }, "notify");
}
__name(makeTelegramNotifier, "makeTelegramNotifier");

// src/queue.js
function buildOutagePacket(item, repo, nowMs) {
  const now = new Date(nowMs).toISOString();
  const url = `https://github.com/${repo}/issues/${item.incident}`;
  const window = `${item.start} to ${item.end}`;
  const prompt = [
    `The repo-queue broker was unreachable from ${window} (queue transport alert, code#6369).`,
    `Incident: ${url}.`,
    "Find out why: broker host off, tailscaled stopped, broker process down, or the Cloudflare tunnel.",
    "Record the cause on the incident. If a fix or guard is needed, open it or file a follow-up issue.",
    "Do not close the incident; a human closes it (#10136)."
  ].join("\n");
  return {
    title: `Queue broker outage ${window}: find the cause (#${item.incident})`,
    body: prompt,
    priority: 20,
    dedupe_key: `repo-health:v1:triage:${repo}:issue:${item.incident}`,
    payload: {
      schema: "repo-task/v1",
      kind: "triage",
      repo,
      problem: `The repo-queue broker was unreachable from ${window}; lanes starved at their health gate.`,
      evidence: [
        `Queue transport alert Worker: consecutive failed probes of the broker's public /healthz from ${window}`,
        `Incident issue: ${url}`
      ],
      acceptance: [
        "The outage's cause is identified and recorded on the incident issue",
        "A fix PR or follow-up issue exists if the cause needs one"
      ],
      scope: {
        include: [`${repo}: the broker host, tailscale, the broker service and the pm-stack tunnel`],
        exclude: ["Closing the incident (a human closes it, #10136)", "Unrelated refactors"]
      },
      tests: ["None unless a fix lands; then the touched area's standard checks"],
      risk: { level: "low", flags: [] },
      priority_reason: "A queue outage starves every lane; knowing why prevents the next one.",
      timebox_minutes: 20,
      max_attempts: 1e3,
      context_refs: [url],
      dedupe: { checked_at: now, basis: `Anchored to incident issue #${item.incident}; canonical triage key.` },
      issue: { number: item.incident, url, state_checked_at: now },
      origin: "queue-transport-alert",
      prompt
    }
  };
}
__name(buildOutagePacket, "buildOutagePacket");
function makeBrokerEnqueuer({ brokerUrl, agentToken, accessId, accessSecret, queue, repo }, fetchImpl = fetch, clock = Date.now) {
  return /* @__PURE__ */ __name(async function enqueue(item) {
    const packet = buildOutagePacket(item, repo, clock());
    const res = await fetchImpl(`${brokerUrl.replace(/\/+$/, "")}/enqueue`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-Agent-Token": agentToken,
        "CF-Access-Client-Id": accessId,
        "CF-Access-Client-Secret": accessSecret,
        "User-Agent": "queue-transport-alert-worker"
      },
      body: JSON.stringify({ packet, queue }),
      redirect: "manual",
      signal: AbortSignal.timeout(15e3)
    });
    const text = await res.text();
    let env = null;
    try {
      env = JSON.parse(text);
    } catch {
      env = null;
    }
    if (res.ok && env && env.ok !== false) return;
    if (env && env.ok === false && /dedupe|duplicate|already/i.test(String(env.error || ""))) return;
    throw new Error(`broker /enqueue -> HTTP ${res.status}: ${text.slice(0, 200)}`);
  }, "enqueue");
}
__name(makeBrokerEnqueuer, "makeBrokerEnqueuer");

// src/run.js
var MAX_PENDING = 20;
function errText(err) {
  return String(err && err.message ? err.message : err);
}
__name(errText, "errText");
async function runPass(prev, probe, github, nowMs, threshold, probeDesc, extra = {}) {
  const { notify = null, enqueue = null, push = null, repo = "developing-today/code", statusUrl = "" } = extra;
  let { state, event } = step(prev || emptyState(), probe.ok, probe.detail, nowMs, threshold);
  const errors = [];
  let message = "";
  const queue = /* @__PURE__ */ __name((item) => {
    state.pending = [...state.pending || [], item].slice(-MAX_PENDING);
  }, "queue");
  const issueUrl = /* @__PURE__ */ __name((n) => `https://github.com/${repo}/issues/${n}`, "issueUrl");
  const statusLine = statusUrl ? `
Status: ${statusUrl}` : "";
  if (event === "alert") {
    message = alertMessage(state, nowMs);
    if (github) {
      try {
        const existing = await github.find();
        if (existing) {
          await github.comment(existing, `${message}

Last failure: ${state.last_failure_detail || "n/a"}`);
          state.incident = existing;
          state.incident_filed_by_probe = false;
        } else {
          state.incident = await github.file(incidentTitle(state), incidentBody(state, nowMs, probeDesc));
          state.incident_filed_by_probe = true;
        }
        message += ` Incident #${state.incident}.`;
      } catch (err) {
        errors.push(errText(err));
        state.alerted = false;
        state.incident = null;
        state.incident_filed_by_probe = false;
      }
    }
    if (!state.alert_notified) {
      const link = state.incident ? `
${issueUrl(state.incident)}` : "";
      queue({ type: "notify", text: `Queue broker DOWN. ${alertMessage(state, nowMs)}${link}${statusLine}` });
      queue({ type: "push", title: "Queue broker DOWN", body: alertMessage(state, nowMs) });
      state.alert_notified = true;
    }
  } else if (event === "recovered") {
    message = recoveryMessage(state, nowMs);
    if (!state.recovery_notified) {
      const link = state.incident ? `
${issueUrl(state.incident)}` : "";
      queue({ type: "notify", text: `Queue broker back UP. ${message}${link}` });
      queue({ type: "push", title: "Queue broker back UP", body: message });
      state.recovery_notified = true;
    }
    let commented = true;
    if (github && state.incident) {
      try {
        await github.comment(state.incident, message);
      } catch (err) {
        errors.push(errText(err));
        commented = false;
      }
    }
    if (commented) {
      if (state.incident) {
        queue({ type: "enqueue", incident: state.incident, start: state.window_start, end: iso(nowMs) });
      }
      state = finishRecovery(state, nowMs);
    }
  }
  const left = [];
  for (const item of state.pending || []) {
    try {
      if (item.type === "notify") {
        if (notify) await notify(item.text);
      } else if (item.type === "push") {
        if (push) await push({ title: item.title, body: item.body });
      } else if (item.type === "enqueue") {
        if (enqueue && !probe.ok) {
          left.push(item);
          continue;
        }
        if (enqueue) await enqueue(item);
      }
    } catch (err) {
      errors.push(`${item.type}: ${errText(err)}`);
      left.push(item);
    }
  }
  state.pending = left;
  return { state, event, message, incident: state.incident ?? state.last_outage?.incident ?? null, errors };
}
__name(runPass, "runPass");

// src/pwa.js
var ICON_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" rx="96" fill="#0d1117"/><circle cx="256" cy="256" r="150" fill="none" stroke="#3fb950" stroke-width="48"/><circle cx="256" cy="256" r="56" fill="#3fb950"/></svg>`;
var MANIFEST = JSON.stringify({
  name: "Queue broker status",
  short_name: "Queue broker",
  start_url: "/",
  scope: "/",
  display: "standalone",
  background_color: "#0d1117",
  theme_color: "#0d1117",
  icons: [{ src: "/icon.svg", sizes: "any", type: "image/svg+xml", purpose: "any" }]
});
var SERVICE_WORKER = `
self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("push", (event) => {
  event.waitUntil((async () => {
    let title = "Queue broker";
    let body = "Status changed. Tap to see it.";
    try {
      const res = await fetch("/status.json", { cache: "no-store" });
      const s = await res.json();
      if (s.last_push && s.last_push.title) {
        title = s.last_push.title;
        body = s.last_push.body || body;
      } else if (s.status) {
        title = "Queue broker " + s.status;
      }
    } catch (e) {}
    await self.registration.showNotification(title, {
      body,
      icon: "/icon.svg",
      badge: "/icon.svg",
      tag: "queue-broker",
      renotify: true,
      data: { url: "/" },
    });
  })());
});
self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil((async () => {
    const all = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
    for (const c of all) if ("focus" in c) return c.focus();
    return self.clients.openWindow("/");
  })());
});
`;
var PAGE_SCRIPT = `
(() => {
  const box = document.getElementById("push");
  const btn = document.getElementById("push-on");
  const test = document.getElementById("push-test");
  const note = document.getElementById("push-note");
  const say = (t) => { note.textContent = t; };
  if (!("serviceWorker" in navigator) || !("PushManager" in window)) {
    say("This browser can't receive push alerts.");
    btn.hidden = true;
    return;
  }
  const b64 = (s) => {
    const p = "=".repeat((4 - (s.length % 4)) % 4);
    const raw = atob((s + p).replace(/-/g, "+").replace(/_/g, "/"));
    return Uint8Array.from(raw, (c) => c.charCodeAt(0));
  };
  const post = (path, sub) => fetch(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ endpoint: sub.endpoint }),
  });
  let reg;
  const show = async () => {
    reg = await navigator.serviceWorker.register("/sw.js");
    const sub = await reg.pushManager.getSubscription();
    btn.hidden = !!sub;
    test.hidden = !sub;
    say(sub ? "Phone alerts are on for this device." : "");
    if (sub) await post("/subscribe", sub);
  };
  btn.onclick = async () => {
    try {
      const perm = await Notification.requestPermission();
      if (perm !== "granted") return say("Notifications are blocked for this site in your browser settings.");
      const key = (await (await fetch("/vapid.json", { cache: "no-store" })).json()).publicKey;
      const sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: b64(key) });
      const res = await post("/subscribe", sub);
      if (!res.ok) throw new Error(await res.text());
      await show();
    } catch (e) { say("Couldn't turn on alerts: " + e.message); }
  };
  test.onclick = async () => {
    const sub = await reg.pushManager.getSubscription();
    if (!sub) return show();
    const res = await post("/test-push", sub);
    say(res.ok ? "Test sent. It should arrive in a few seconds." : "Test failed: " + (await res.text()));
  };
  box.hidden = false;
  show().catch((e) => say(e.message));
})();
`;

// src/status.js
var STALE_AFTER_MS = 25 * 60 * 1e3;
function issue(repo, n) {
  return n ? { number: n, url: `https://github.com/${repo}/issues/${n}` } : null;
}
__name(issue, "issue");
function publicStatus(state, env, nowMs) {
  const repo = env.REPO || "developing-today/code";
  const s = state || {};
  const lastProbeMs = s.last_probe ? Date.parse(s.last_probe) : null;
  let status;
  if (!lastProbeMs) status = "unknown";
  else if (nowMs - lastProbeMs > STALE_AFTER_MS) status = "stale";
  else if (s.alerted) status = "down";
  else if ((s.consecutive_failures || 0) > 0) status = "degraded";
  else status = "up";
  const outage = s.last_outage ? {
    start: s.last_outage.start,
    end: s.last_outage.end,
    duration: span(Date.parse(s.last_outage.start), Date.parse(s.last_outage.end)),
    incident: issue(repo, s.last_outage.incident)
  } : null;
  return {
    service: "queue-broker",
    status,
    // up | degraded (failing, below the alert threshold) | down (alerted) | stale | unknown
    up: status === "up" ? true : status === "down" || status === "degraded" ? false : null,
    last_check: s.last_probe || null,
    last_ok: s.last_ok || null,
    failing_since: s.window_start || null,
    consecutive_failures: s.consecutive_failures || 0,
    last_failure: s.consecutive_failures ? s.last_failure_detail || null : null,
    incident: s.alerted ? issue(repo, s.incident) : null,
    last_outage: outage,
    // The latest phone alert; the service worker shows it for each push.
    last_push: s.last_push || null,
    pending_deliveries: Array.isArray(s.pending) ? s.pending.map((p) => p.type) : [],
    last_errors: Array.isArray(s.last_errors) ? s.last_errors : [],
    probe: `${env.BROKER_URL || ""}/healthz via Cloudflare Access`,
    cadence_minutes: 10,
    alert_after_failures: Number(env.THRESHOLD || 2),
    issue_title_prefix: "Queue transport incident:",
    source: "pkgs/queue-transport-alert/worker (code#6369)"
  };
}
__name(publicStatus, "publicStatus");
var esc = /* @__PURE__ */ __name((v) => String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]), "esc");
function renderStatusPage(view) {
  const colour = { up: "#1a7f37", degraded: "#9a6700", down: "#cf222e" }[view.status] || "#57606a";
  const row = /* @__PURE__ */ __name((k, v) => v ? `<tr><th>${esc(k)}</th><td>${v}</td></tr>` : "", "row");
  const link = /* @__PURE__ */ __name((i) => i ? `<a href="${esc(i.url)}">#${esc(i.number)}</a>` : "", "link");
  const outage = view.last_outage ? `${esc(view.last_outage.start)} to ${esc(view.last_outage.end)} (${esc(view.last_outage.duration)}) ${link(view.last_outage.incident)}` : "none recorded";
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Queue broker status</title>
<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg"><meta name="theme-color" content="#0d1117">
<style>body{font:16px system-ui,sans-serif;margin:16px;max-width:640px;color:#1f2328;background:#fff}
@media (prefers-color-scheme:dark){body{color:#e6edf3;background:#0d1117}a{color:#58a6ff}}
.badge{display:inline-block;padding:4px 12px;border-radius:999px;color:#fff;background:${colour};font-weight:600}
table{border-collapse:collapse;margin-top:12px;width:100%}th,td{text-align:left;padding:6px 8px;vertical-align:top;border-bottom:1px solid #8884}
th{white-space:nowrap;font-weight:500;color:#8b949e}
button{font:inherit;padding:10px 16px;border-radius:8px;border:1px solid #8886;background:#1f6feb;color:#fff;margin:4px 8px 4px 0}
#push-test{background:transparent;color:inherit}</style></head>
<body><h1>Queue broker <span class="badge">${esc(view.status)}</span></h1>
<table>
${row("Last check", esc(view.last_check || "not yet"))}
${row("Last healthy", esc(view.last_ok))}
${row("Failing since", esc(view.failing_since))}
${row("Failed checks", view.consecutive_failures ? esc(view.consecutive_failures) : "")}
${row("Last failure", esc(view.last_failure))}
${row("Incident", link(view.incident))}
${row("Last outage", outage)}
${row("Checks", `every ${esc(view.cadence_minutes)} min; alerts after ${esc(view.alert_after_failures)} failures in a row`)}
</table>
<div id="push" hidden><p><button id="push-on" hidden>Turn on phone alerts</button><button id="push-test" hidden>Send a test</button></p>
<p id="push-note"></p></div>
<p><a href="/status">JSON</a></p>
<script>${PAGE_SCRIPT}
let busy=false;document.addEventListener("click",()=>{busy=true});
setTimeout(()=>{if(!busy)location.reload()},60000);<\/script></body></html>`;
}
__name(renderStatusPage, "renderStatusPage");

// src/webpush.js
var enc = new TextEncoder();
function b64url(bytes) {
  let s = "";
  for (const b of new Uint8Array(bytes)) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}
__name(b64url, "b64url");
var PUSH_HOSTS = [
  /^fcm\.googleapis\.com$/,
  /^android\.googleapis\.com$/,
  /^updates\.push\.services\.mozilla\.com$/,
  /^([a-z0-9-]+\.)*push\.apple\.com$/,
  /^([a-z0-9-]+\.)*notify\.windows\.com$/
];
function validEndpoint(value) {
  if (typeof value !== "string" || value.length > 1024) return null;
  let url;
  try {
    url = new URL(value);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.username || url.password || url.port) return null;
  return PUSH_HOSTS.some((re) => re.test(url.hostname)) ? url.toString() : null;
}
__name(validEndpoint, "validEndpoint");
async function vapidKeys(storage) {
  const have = await storage.get("vapid");
  if (have) return have;
  const pair = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, [
    "sign",
    "verify"
  ]);
  const keys = {
    publicKey: b64url(await crypto.subtle.exportKey("raw", pair.publicKey)),
    privateJwk: await crypto.subtle.exportKey("jwk", pair.privateKey)
  };
  await storage.put("vapid", keys);
  return keys;
}
__name(vapidKeys, "vapidKeys");
async function vapidAuth(endpoint, keys, subject, nowSec) {
  const header = b64url(enc.encode(JSON.stringify({ typ: "JWT", alg: "ES256" })));
  const claims = b64url(
    enc.encode(JSON.stringify({ aud: new URL(endpoint).origin, exp: nowSec + 12 * 3600, sub: subject }))
  );
  const key = await crypto.subtle.importKey("jwk", keys.privateJwk, { name: "ECDSA", namedCurve: "P-256" }, false, [
    "sign"
  ]);
  const sig = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, enc.encode(`${header}.${claims}`));
  return `vapid t=${header}.${claims}.${b64url(sig)}, k=${keys.publicKey}`;
}
__name(vapidAuth, "vapidAuth");
async function pushAll(subs, keys, subject, nowMs, fetchImpl = fetch) {
  const out = { sent: 0, gone: [], failed: [] };
  for (const sub of subs) {
    try {
      const res = await fetchImpl(sub.endpoint, {
        method: "POST",
        headers: {
          Authorization: await vapidAuth(sub.endpoint, keys, subject, Math.floor(nowMs / 1e3)),
          TTL: "86400",
          Urgency: "high",
          "Content-Length": "0"
        },
        signal: AbortSignal.timeout(15e3)
      });
      if (res.status === 404 || res.status === 410) out.gone.push(sub.endpoint);
      else if (res.ok) out.sent += 1;
      else out.failed.push(`HTTP ${res.status} from ${new URL(sub.endpoint).hostname}`);
    } catch (err) {
      out.failed.push(String(err && err.message ? err.message : err));
    }
  }
  return out;
}
__name(pushAll, "pushAll");

// src/index.js
var MAX_SUBS = 20;
var TEST_EVERY_MS = 30 * 1e3;
var UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 queue-transport-alert";
async function probeBroker(env, fetchImpl = fetch) {
  if (!env.ACCESS_CLIENT_ID || !env.ACCESS_CLIENT_SECRET) {
    return { ok: true, detail: "", skipped: "Access service token not configured" };
  }
  const url = `${String(env.BROKER_URL).replace(/\/+$/, "")}/healthz`;
  try {
    const res = await fetchImpl(url, {
      headers: {
        "CF-Access-Client-Id": env.ACCESS_CLIENT_ID,
        "CF-Access-Client-Secret": env.ACCESS_CLIENT_SECRET,
        "User-Agent": UA
      },
      redirect: "manual",
      signal: AbortSignal.timeout(Number(env.PROBE_TIMEOUT_MS || 1e4))
    });
    return classifyHealthz(res.status, await res.text());
  } catch (err) {
    const name = err && err.name;
    if (name === "TimeoutError" || name === "AbortError") {
      return { ok: false, detail: `no response from ${url} within the probe timeout` };
    }
    return { ok: false, detail: `request to ${url} failed: ${String(err && err.message ? err.message : err)}` };
  }
}
__name(probeBroker, "probeBroker");
var TransportState = class extends DurableObject {
  static {
    __name(this, "TransportState");
  }
  async fetch(request) {
    const { pathname } = new URL(request.url);
    const storage = this.ctx.storage;
    if (pathname === "/state") {
      const state = await storage.get("state") || emptyState();
      return Response.json({ ...state, last_push: await storage.get("last_push") || null });
    }
    if (pathname === "/run") {
      return Response.json(await this.run());
    }
    if (pathname === "/vapid") {
      return Response.json({ publicKey: (await vapidKeys(storage)).publicKey });
    }
    const body = request.method === "POST" ? await request.json().catch(() => ({})) : {};
    const endpoint = validEndpoint(body.endpoint);
    const subs = await storage.get("push_subs") || [];
    if (pathname === "/subscribe") {
      if (!endpoint) return new Response("not a browser push endpoint\n", { status: 400 });
      if (subs.some((s) => s.endpoint === endpoint)) return Response.json({ ok: true, subscribed: subs.length });
      if (subs.length >= MAX_SUBS) return new Response("too many devices subscribed\n", { status: 409 });
      subs.push({ endpoint, added: (/* @__PURE__ */ new Date()).toISOString() });
      await storage.put("push_subs", subs);
      return Response.json({ ok: true, subscribed: subs.length });
    }
    if (pathname === "/unsubscribe") {
      const left = subs.filter((s) => s.endpoint !== endpoint);
      await storage.put("push_subs", left);
      return Response.json({ ok: true, subscribed: left.length });
    }
    if (pathname === "/test-push") {
      const sub = subs.find((s) => s.endpoint === endpoint);
      if (!sub) return new Response("this device is not subscribed\n", { status: 404 });
      const now = Date.now();
      if (sub.last_test && now - Date.parse(sub.last_test) < TEST_EVERY_MS) {
        return new Response("wait a few seconds between tests\n", { status: 429 });
      }
      sub.last_test = new Date(now).toISOString();
      await storage.put("push_subs", subs);
      const res = await this.push(this.testMessage(), [sub]);
      return Response.json(res, { status: res.sent ? 200 : 502 });
    }
    if (pathname === "/test-all") {
      return Response.json(await this.push(this.testMessage(), subs));
    }
    return new Response("not found", { status: 404 });
  }
  testMessage() {
    return { title: "Queue broker test", body: "Phone alerts work. You'll get one when the broker goes down and one when it's back." };
  }
  /** Sends one Web Push to `subs` (default: every subscribed device),
   * after recording the message the service worker will show. */
  async push(msg, subs = null) {
    const storage = this.ctx.storage;
    const all = await storage.get("push_subs") || [];
    const targets = subs || all;
    await storage.put("last_push", { ...msg, at: (/* @__PURE__ */ new Date()).toISOString() });
    if (!targets.length) return { sent: 0, gone: [], failed: [], devices: 0 };
    const subject = this.env.PUBLIC_URL || "https://queue-transport-alert.developing-today.workers.dev";
    const res = await pushAll(targets, await vapidKeys(storage), subject, Date.now());
    if (res.gone.length) {
      await storage.put("push_subs", all.filter((s) => !res.gone.includes(s.endpoint)));
    }
    return { ...res, devices: targets.length };
  }
  async run() {
    const env = this.env;
    const probe = await probeBroker(env);
    if (probe.skipped) {
      console.log(JSON.stringify({ event: "skipped", reason: probe.skipped }));
      return { event: "skipped", reason: probe.skipped };
    }
    const apply = String(env.APPLY || "").toLowerCase() === "true";
    const github = apply && env.GITHUB_TOKEN ? makeGitHub(env.GITHUB_TOKEN, env.REPO) : null;
    const notify = apply && env.TELEGRAM_BOT_TOKEN && env.TELEGRAM_CHAT_ID ? makeTelegramNotifier(env.TELEGRAM_BOT_TOKEN, env.TELEGRAM_CHAT_ID) : null;
    const enqueue = apply && env.BROKER_AGENT_TOKEN && env.QUEUE ? makeBrokerEnqueuer({
      brokerUrl: env.BROKER_URL,
      agentToken: env.BROKER_AGENT_TOKEN,
      accessId: env.ACCESS_CLIENT_ID,
      accessSecret: env.ACCESS_CLIENT_SECRET,
      queue: env.QUEUE,
      repo: env.REPO
    }) : null;
    const push = apply ? async (msg) => {
      const res = await this.push(msg);
      if (res.failed.length && !res.sent) throw new Error(`web push: ${res.failed.join("; ")}`);
    } : null;
    const prev = await this.ctx.storage.get("state");
    const result = await runPass(
      prev,
      probe,
      github,
      Date.now(),
      Number(env.THRESHOLD || 2),
      `GET ${env.BROKER_URL}/healthz through Cloudflare Access, from a Cloudflare Worker cron`,
      { notify, enqueue, push, repo: env.REPO, statusUrl: env.PUBLIC_URL ? `${env.PUBLIC_URL}/` : "" }
    );
    result.state.last_errors = result.errors;
    await this.ctx.storage.put("state", result.state);
    const log = {
      event: result.event,
      mode: apply ? "apply" : "observe",
      ok: probe.ok,
      detail: probe.detail,
      failures: result.state.consecutive_failures,
      incident: result.incident,
      message: result.message,
      errors: result.errors
    };
    console.log(JSON.stringify(log));
    return log;
  }
};
function stub(env) {
  return env.TRANSPORT_STATE.get(env.TRANSPORT_STATE.idFromName("broker"));
}
__name(stub, "stub");
var index_default = {
  async scheduled(_controller, env, ctx) {
    ctx.waitUntil(stub(env).fetch("https://transport-state/run"));
  },
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    const text = /* @__PURE__ */ __name((body, type) => new Response(body, { headers: { "Content-Type": type, "Cache-Control": "no-cache" } }), "text");
    if (request.method === "POST") {
      if (["/subscribe", "/unsubscribe", "/test-push"].includes(pathname)) {
        const body = await request.text();
        if (body.length > 2048) return new Response("too large\n", { status: 413 });
        return stub(env).fetch(`https://transport-state${pathname}`, { method: "POST", body });
      }
      if (pathname === "/admin/test-push") {
        const given = request.headers.get("X-Admin-Token") || "";
        if (!env.ACCESS_CLIENT_SECRET || !await sameSecret(given, env.ACCESS_CLIENT_SECRET)) {
          return new Response("forbidden\n", { status: 403 });
        }
        return stub(env).fetch("https://transport-state/test-all", { method: "POST", body: "{}" });
      }
      return new Response("method not allowed\n", { status: 405 });
    }
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("method not allowed\n", { status: 405 });
    }
    if (pathname === "/sw.js") return text(SERVICE_WORKER, "text/javascript; charset=utf-8");
    if (pathname === "/manifest.webmanifest") return text(MANIFEST, "application/manifest+json");
    if (pathname === "/icon.svg") return text(ICON_SVG, "image/svg+xml");
    if (pathname === "/vapid.json") return stub(env).fetch("https://transport-state/vapid");
    if (pathname === "/status" || pathname === "/status.json" || pathname === "/") {
      const res = await stub(env).fetch("https://transport-state/state");
      const view = publicStatus(await res.json(), env, Date.now());
      if (pathname === "/") {
        return new Response(renderStatusPage(view), {
          headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" }
        });
      }
      return Response.json(view, {
        headers: { "Access-Control-Allow-Origin": "*", "Cache-Control": "no-store" }
      });
    }
    return new Response("queue-transport-alert: GET / or /status\n", { status: 404 });
  }
};
async function sameSecret(a, b) {
  const key = await crypto.subtle.importKey("raw", crypto.getRandomValues(new Uint8Array(32)), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const e = new TextEncoder();
  const [x, y] = await Promise.all([crypto.subtle.sign("HMAC", key, e.encode(a)), crypto.subtle.sign("HMAC", key, e.encode(b))]);
  const u = new Uint8Array(x);
  const v = new Uint8Array(y);
  let diff = 0;
  for (let i = 0; i < u.length; i += 1) diff |= u[i] ^ v[i];
  return diff === 0;
}
__name(sameSecret, "sameSecret");
export {
  TransportState,
  index_default as default,
  probeBroker
};
//# sourceMappingURL=index.js.map
