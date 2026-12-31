import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

export const MCPX_CLIENT_PAGE = "/settings/mcpx-clients";

const html = (nonce: string): string => `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PM Stack · MCPX clients</title>
<style nonce="${nonce}">
:root{color-scheme:light dark}body{font:1rem system-ui;margin:2rem auto;max-width:65rem;padding:0 1rem;line-height:1.45}h1,h2{line-height:1.1}nav{display:flex;gap:.75rem;flex-wrap:wrap;margin-bottom:1.25rem}section{margin-block:2rem}button,input,textarea,select{font:inherit}button,input,select{min-height:2.5rem}button{margin:.25rem .4rem .25rem 0;padding:.4rem .65rem}textarea,input,select{width:100%;box-sizing:border-box;margin:.25rem 0 .75rem;padding:.45rem}textarea,code{font-family:ui-monospace,monospace}pre{white-space:pre-wrap;overflow-wrap:anywhere}table{border-collapse:collapse;width:100%;text-align:left}td,th{padding:.55rem .3rem;border-bottom:1px solid #8886}td:last-child{min-width:12rem}summary{cursor:pointer}.quiet{opacity:.8}.scroll{overflow:auto}#one-time{border:1px solid #888;padding:.9rem}#status{min-height:1.4em}
</style>
<main>
<nav aria-label="PM navigation"><a href="/console/#more">PM Console</a><a href="/agent-credentials">Agent logins</a></nav>
<h1>MCPX clients</h1>
<p class="quiet">Every kind of MCPX client in one place: agent logins for a tenant, one-time bootstrap codes for connecting a new agent, and private clients with their own tool rules. Creating a credential here does not enable an MCPX route by itself.</p>
<p id="status" role="status" aria-live="polite"></p>
<section id="one-time" hidden aria-labelledby="secret-title">
<h2 id="secret-title">Copy this credential now</h2>
<p>PM Stack shows the secret once. Store it securely; rotate the client if you lose it.</p>
<pre id="secret"></pre><button id="copy" type="button">Copy credential</button><button id="hide" type="button">Hide</button>
</section>
<section aria-labelledby="agent-title">
<h2 id="agent-title">Agent logins</h2>
<p class="quiet">A login lets an agent or bot work inside exactly one tenant — one customer or workspace. As the owner you can see and manage logins for every tenant here. A login's secret is shown exactly once when you create it and is never stored.</p>
<button id="agent-reload" type="button">Refresh agent logins</button>
<div class="scroll"><table><thead><tr><th>Tenant</th><th>Service</th><th>Status</th><th>Created</th><th>Expires</th><th>Owner account</th><th>Actions</th></tr></thead><tbody id="agent-logins"></tbody></table></div>
<h3>Create an agent login</h3>
<form id="agent-form">
<label for="agent-tenant">Tenant id — the tenant (customer or workspace) this agent will act for</label><input id="agent-tenant" required autocomplete="off">
<label for="agent-audience">Audience — the service this login is valid for; it must match the name that service expects</label><input id="agent-audience" required autocomplete="off">
<label for="agent-days">Lifetime in days (optional, up to 30; leave blank for the default)</label><input id="agent-days" type="number" min="1" max="30" step="1">
<button type="submit">Create agent login</button>
</form>
<h3>Agent login activity</h3>
<p class="quiet">Who created or revoked each login, most recent first.</p>
<div class="scroll"><table><thead><tr><th>When</th><th>Event</th><th>Tenant</th><th>Credential id</th><th>Owner account</th></tr></thead><tbody id="agent-audit"></tbody></table></div>
</section>
<section aria-labelledby="bootstrap-title">
<h2 id="bootstrap-title">One-time code to connect a new agent</h2>
<p class="quiet">Create a short-lived one-time code the new agent or client uses to connect. It expires in minutes and works once.</p>
<form id="bootstrap-form">
<label for="boot-seat">Seat (required)</label><input id="boot-seat" maxlength="120" required autocomplete="off" placeholder="e.g. dev-agent">
<label for="boot-scope">Scope (optional)</label><input id="boot-scope" maxlength="200" autocomplete="off">
<label for="boot-repos">Repos (optional, comma separated)</label><input id="boot-repos" maxlength="500" autocomplete="off" placeholder="owner/repo">
<label for="boot-ttl">Expires in seconds (1–900)</label><input id="boot-ttl" type="number" min="1" max="900" value="300" required>
<button type="submit" id="boot-mint">Create one-time code</button>
</form>
</section>
<section aria-labelledby="clients-title">
<h2 id="clients-title">Private clients</h2>
<button id="reload" type="button">Refresh clients</button>
<div class="scroll"><table><thead><tr><th>Name / ID</th><th>Status</th><th>Expires</th><th>Actions</th></tr></thead><tbody id="clients"></tbody></table></div>
<button id="next" type="button" hidden>More clients</button>
</section>
<section aria-labelledby="form-title">
<h2 id="form-title">Create a client</h2>
<form id="policy-form">
<label for="name">Client name</label><input id="name" maxlength="120" required autocomplete="off">
<label for="preset">Read-only policy example</label>
<select id="preset"><option value="">Choose a policy template</option><option value="catalog">Launchpad catalog search</option><option value="branches">List branches for one repository</option><option value="pulls">List pull requests for one repository</option></select>
<label for="scopes">Scopes (comma separated)</label><input id="scopes" required autocomplete="off">
<label for="aliases">Tool aliases and argument policies (JSON)</label>
<textarea id="aliases" rows="15" maxlength="32000" required spellcheck="false"></textarea>
<p class="quiet"><code>fixed</code> locks a value, <code>default</code> fills a missing value, <code>one_of</code> limits choices, and <code>forward</code> allows the caller to supply it. Omitted arguments are denied.</p>
<label for="expiry" id="expiry-label">Expires in days (1–30)</label><input id="expiry" type="number" min="1" max="30" value="1" required>
<button type="submit" id="save">Create client</button><button id="reset" type="button">Clear editor</button>
</form>
</section>
<section aria-labelledby="audit-title">
<h2 id="audit-title">Client activity</h2>
<p id="audit-client">Choose Activity next to a client.</p>
<div class="scroll"><table><thead><tr><th>When</th><th>Event</th><th>Revision</th><th>Tool alias</th><th>Outcome</th></tr></thead><tbody id="audit"></tbody></table></div>
<button id="more-audit" type="button" hidden>Earlier activity</button>
</section>
</main>
<script nonce="${nonce}">
"use strict";
const el = id => document.getElementById(id);
const api = "/api/mcpx/clients";
const bootApi = "/api/mcpx/bootstrap/mint";
const presets = {
  catalog: ["launchpad:catalog:read", { name: "catalog_search", tool: "launchpad.catalog.search", params: { query: {kind:"forward"}, limit:{kind:"default",value:5} } }],
  branches: ["fleet:read", { name: "code_branches", tool: "fleet.repo.branches.list", params: { repo:{kind:"fixed",value:"developing-today/code"}, limit:{kind:"default",value:20} } }],
  pulls: ["fleet:read", { name: "code_pulls", tool: "fleet.repo.pulls.list", params: { repo:{kind:"fixed",value:"developing-today/code"}, state:{kind:"one_of",values:["open","closed"]}, limit:{kind:"default",value:20} } }],
};
let editing = null, auditId = null, auditBefore = null, cursor = null, busy = false;
const date = seconds => new Date(seconds * 1000).toLocaleString();
const notice = text => { el("status").textContent = text; };
function hideSecret() { el("secret").textContent = ""; el("one-time").hidden = true; }
function showSecret(record) {
  el("secret").textContent = "Client ID: " + record.client.clientId + "\\nClient secret: " + record.secret;
  el("one-time").hidden = false;
  el("copy").focus();
}
function showBootstrapSecret(record) {
  const expiresAt = typeof record.expires_at === "number" ? date(record.expires_at) : String(record.expires_at);
  el("secret").textContent = "Bootstrap token: " + record.bootstrap_token + "\\nAgent ID: " + record.agent_id + "\\nExpires at: " + expiresAt;
  el("one-time").hidden = false;
  el("copy").focus();
}
async function request(path, method = "GET", data, base = api) {
  const res = await fetch(base + path, { method, cache: "no-store", credentials: "same-origin",
    ...(data === undefined ? {} : { headers: {"content-type":"application/json","x-pm-mcpx-admin":"1"}, body: JSON.stringify(data) }),
  });
  if (res.status === 401) {
    location.assign("/login?next=/settings/mcpx-clients");
    throw new Error("Session expired. Redirecting to sign in...");
  }
  if (!res.ok) throw new Error(res.status === 409 ? "This client changed. Refresh and try again." : res.status === 403 ? "Owner access is required." : "Request failed (" + res.status + ").");
  return res.json();
}
function cell(row, text) { const node = document.createElement("td"); node.textContent = text; row.append(node); return node; }
function button(label, act) {
  const node = document.createElement("button"); node.type = "button"; node.textContent = label;
  node.addEventListener("click", () => run(act)); return node;
}
async function run(action) {
  if (busy) return;
  busy = true;
  try { await action(); } catch (err) { notice(err instanceof Error ? err.message : "The operation did not finish."); }
  finally { busy = false; }
}
function edit(client) {
  editing = client;
  el("form-title").textContent = client ? "Edit client policy" : "Create a client";
  el("save").textContent = client ? "Save and invalidate old grants" : "Create client";
  el("name").value = client ? client.policy.name : "";
  el("scopes").value = client ? client.policy.scopes.join(", ") : "";
  el("aliases").value = client ? JSON.stringify(client.policy.aliases,null,2) : "";
  el("expiry").hidden = el("expiry-label").hidden = !!client;
  el("expiry").disabled = !!client;
  el("preset").value = "";
}
async function clients(next = false) {
  const data = await request(next && cursor ? "?after=" + encodeURIComponent(cursor) : "");
  if (!next) el("clients").replaceChildren();
  const now = Date.now() / 1000;
  for (const c of data.clients) {
    const row = document.createElement("tr"), name = cell(row, c.policy.name);
    const id = document.createElement("code"); id.textContent = c.clientId; name.append(document.createElement("br"),id);
    cell(row,c.revokedAt !== null ? "Revoked" : c.expiresAt <= now ? "Expired" : "Active");
    cell(row,date(c.expiresAt));
    const acts = cell(row, "");
    acts.append(button("Activity", async () => { auditId = c.clientId; await audit(); }));
    if (c.revokedAt === null && c.expiresAt > now) {
      acts.append(button("Edit", async () => { edit(c); el("name").focus(); }));
      acts.append(button("Rotate", async () => {
        if (!confirm("Rotate this client? Its existing secret and grants stop working.")) return;
        hideSecret();
        const changed = await request("/" + c.clientId + "/rotate","POST",{revision:c.revision});
        showSecret(changed);
        if (editing?.clientId === c.clientId) edit(null);
        await clients();
      }));
    }
    if (c.revokedAt === null) acts.append(button("Revoke", async () => {
      if (!confirm("Revoke this client permanently? You can issue a new one later.")) return;
      hideSecret();
      await request("/" + c.clientId,"DELETE",{revision:c.revision});
      if (editing?.clientId === c.clientId) edit(null);
      await clients(); notice("Client revoked.");
    }));
    el("clients").append(row);
  }
  cursor = data.next; el("next").hidden = !cursor;
}
async function audit(next = false) {
  if (!auditId) return;
  const data = await request("/" + auditId + "/audit" + (next && auditBefore ? "?before=" + auditBefore : ""));
  if (!next) el("audit").replaceChildren();
  el("audit-client").textContent = auditId;
  for (const entry of data.rows) {
    const row = document.createElement("tr");
    for (const value of [date(entry.at),entry.kind,entry.revision,entry.alias ?? "—",entry.outcome ?? "—"]) cell(row,value);
    el("audit").append(row);
  }
  auditBefore = data.next; el("more-audit").hidden = !auditBefore;
}
el("reload").addEventListener("click", () => run(() => clients()));
el("next").addEventListener("click", () => run(() => clients(true)));
el("more-audit").addEventListener("click", () => run(() => audit(true)));
el("hide").addEventListener("click", hideSecret);
el("copy").addEventListener("click", () => run(async () => {
  await navigator.clipboard.writeText(el("secret").textContent); notice("Credential copied.");
}));
el("reset").addEventListener("click", () => edit(null));
el("preset").addEventListener("change", () => {
  const preset = presets[el("preset").value];
  if (!preset) return;
  el("scopes").value = preset[0]; el("aliases").value = JSON.stringify([preset[1]],null,2);
});
el("bootstrap-form").addEventListener("submit", event => {
  event.preventDefault();
  void run(async () => {
    hideSecret();
    const payload = { seat: el("boot-seat").value.trim(), ttl_seconds: Number(el("boot-ttl").value) };
    const scope = el("boot-scope").value.trim();
    if (scope) payload.scope = scope;
    const repos = el("boot-repos").value.split(",").map(x => x.trim()).filter(Boolean);
    if (repos.length) payload.repos = repos;
    const minted = await request("", "POST", payload, bootApi);
    showBootstrapSecret(minted);
    notice("Bootstrap code minted.");
  });
});
el("policy-form").addEventListener("submit", event => {
  event.preventDefault();
  void run(async () => {
    hideSecret();
    const policy = { name: el("name").value, scopes: el("scopes").value.split(",").map(x=>x.trim()).filter(Boolean),
      aliases: JSON.parse(el("aliases").value) };
    if (editing) {
      await request("/" + editing.clientId,"PATCH",{revision:editing.revision,policy});
      notice("Policy updated. Previous grants no longer match.");
    } else {
      const created = await request("","POST",{policy,ttlSeconds:Number(el("expiry").value)*86400});
      showSecret(created);
    }
    edit(null); await clients();
  });
});
window.addEventListener("pagehide", hideSecret);
const agentApi = "/api/agent-credentials";
async function agentRequest(path, method = "GET", data) {
  const res = await fetch(agentApi + path, { method, cache: "no-store", credentials: "same-origin",
    ...(data === undefined ? {} : { headers: {"content-type":"application/json"}, body: JSON.stringify(data) }),
  });
  const body = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error("Agent login request failed (" + res.status + "): " + (body.error || "unknown error"));
  return body;
}
async function agentLogins() {
  const data = await agentRequest("");
  el("agent-logins").replaceChildren();
  if (!data.credentials.length) {
    const row = document.createElement("tr"); cell(row, "No agent logins yet."); el("agent-logins").append(row);
  }
  for (const c of data.credentials) {
    const row = document.createElement("tr");
    const tenant = cell(row, c.tenantId);
    const id = document.createElement("code"); id.textContent = c.jti; tenant.append(document.createElement("br"), id);
    cell(row, c.audience);
    cell(row, c.status === "active" ? "Active" : c.status === "expired" ? "Expired" : "Revoked");
    cell(row, date(c.issuedAt));
    cell(row, date(c.expiresAt));
    cell(row, c.accountId);
    const acts = cell(row, "");
    if (c.status === "active") acts.append(button("Revoke", async () => {
      if (!confirm("Revoke this agent login? The agent stops being able to sign in right away.")) return;
      hideSecret();
      await agentRequest("/" + encodeURIComponent(c.jti), "DELETE");
      notice("Agent login revoked.");
      await agentLogins(); await agentAudit();
    }));
    el("agent-logins").append(row);
  }
}
async function agentAudit() {
  const data = await agentRequest("/audit").catch(() => ({ events: [] }));
  el("agent-audit").replaceChildren();
  for (const e of data.events) {
    const row = document.createElement("tr");
    for (const value of [date(e.at), e.kind === "issued" ? "Created" : "Revoked", e.tenantId, e.jti, e.accountId]) cell(row, value);
    el("agent-audit").append(row);
  }
}
el("agent-reload").addEventListener("click", () => run(async () => { await agentLogins(); await agentAudit(); }));
el("agent-form").addEventListener("submit", event => {
  event.preventDefault();
  void run(async () => {
    hideSecret();
    const payload = { tenantId: el("agent-tenant").value.trim(), audience: el("agent-audience").value.trim() };
    if (el("agent-days").value) payload.ttlSec = Number(el("agent-days").value) * 86400;
    const created = await agentRequest("", "POST", payload);
    el("secret").textContent = "Credential id: " + created.credential.jti + "\\nTenant: " + created.credential.tenantId + "\\nSecret: " + created.secret;
    el("one-time").hidden = false;
    el("copy").focus();
    notice("Agent login created. Copy the secret now — it is shown exactly once.");
    event.target.reset();
    await agentLogins(); await agentAudit();
  });
});
void run(async () => { await clients(); await agentLogins(); await agentAudit(); });
</script>
</html>`;

export function renderMcpxClientPage(
  request: Request,
  principal: ResolvedPrincipal,
  registry: Pick<McpxClientRegistry, "canManage">,
  expectedOrigin: string,
): Response {
  const url = new URL(request.url);
  const headers = new Headers({
    "content-type": "text/html; charset=utf-8",
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
    "referrer-policy": "no-referrer",
  });
  if (
    request.method !== "GET" ||
    url.origin !== expectedOrigin ||
    url.pathname !== MCPX_CLIENT_PAGE ||
    !registry.canManage(principal)
  )
    return new Response("Not found", { status: 404, headers });
  const nonce = crypto.randomUUID().replace(/-/g, "");
  headers.set(
    "content-security-policy",
    "default-src 'none'; script-src 'nonce-" +
      nonce +
      "'; style-src 'nonce-" +
      nonce +
      "'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  );
  return new Response(html(nonce), { headers });
}
