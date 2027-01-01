/**
 * Browser issuance UI for surface C agent credentials (H4 slice,
 * #18169, of #14262 — child of #9086, design §4.5).
 *
 * `GET /agent-credentials` renders the mint/revoke page behind the
 * worker's H3 browser-session gate (worker.ts authenticates the
 * request before this handler runs when BROWSER_OAUTH is
 * configured). The page itself holds no state and reads no store:
 * its forms call the existing surface C API same-origin
 * (`POST /api/agent-credentials`, `DELETE
 * /api/agent-credentials/<jti>`), so the H3 session cookie rides
 * the fetch and the API re-resolves the owner session live on
 * every call, exactly as for any other caller.
 *
 * The minted secret is shown exactly once: it exists only in the
 * API's 201 response and in this page's DOM until the operator
 * navigates away. The page never stores it (no localStorage, no
 * cookie, no form resubmission copy) and the page itself is served
 * `cache-control: no-store`.
 *
 * This page is not a tenant-DB surface: it renders even while the
 * tenant store is unconfigured. Until SURFACE_C is configured its
 * API calls fail honestly (503 "surface C is not configured" /
 * 401), and the page surfaces that error verbatim — it never
 * pretends to mint.
 */

export const AGENT_CREDENTIALS_UI_PATH = "/agent-credentials";

const PAGE = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Agent logins — PM Console</title>
</head>
<body>
<nav aria-label="PM navigation">
  <a href="/console/#more">PM Console</a> · <a href="/settings/mcpx-clients">MCPX clients</a>
</nav>
<h1>Give an agent a login</h1>
<p>
  This page creates a login for an agent or bot (not a person) so it
  can work inside exactly one tenant — one customer or workspace —
  through mcpx. If you are not setting up an agent right now, there
  is nothing you need to do here.
</p>
<p>
  Only the account owner can create these logins, for any tenant.
  When you create
  one, its secret is shown <strong>exactly once</strong> and is
  never stored, so copy it straight into the agent's config or your
  vault — it cannot be shown again. To replace a login, create a
  new one and revoke the old one below.
</p>

<h2>Create a login</h2>
<form id="mint-form">
  <label>Tenant id — the tenant (customer or workspace) this agent
    will act for
    <input name="tenantId" required>
  </label>
  <label>Audience — the service this login is valid for; it must
    match the name that service expects
    <input name="audience" required>
  </label>
  <label>Lifetime in days (optional, up to 365; over 30 days increases
    exposure — leave blank for the default)
    <input name="ttlDays" type="number" min="1" max="365" step="1">
  </label>
  <p id="ttl-warn" role="alert" hidden>Warning: lifetimes over 30 days increase exposure if this credential leaks.</p>
  <button type="submit">Create login</button>
</form>
<pre id="mint-result" aria-live="polite"></pre>

<h2>Existing logins</h2>
<p>
  Every agent login, across all tenants. Revoking one stops that
  agent signing in right away.
</p>
<button id="refresh" type="button">Refresh list</button>
<div id="login-list" aria-live="polite"></div>
<h3>Recent activity</h3>
<div id="audit-list"></div>

<h2>Revoke a login</h2>
<p>
  Paste a credential id below to kill that login immediately — the
  agent stops being able to sign in right away.
</p>
<form id="revoke-form">
  <label>Credential id <input name="jti" required></label>
  <button type="submit">Revoke login</button>
</form>
<pre id="revoke-result" aria-live="polite"></pre>

<script>
"use strict";
function show(id, text) {
  const node = document.getElementById(id);
  node.textContent = text;
  node.scrollIntoView({ block: "nearest" });
}
async function withPending(form, resultId, workingText, action) {
  const btn = form.querySelector('button[type="submit"]');
  if (btn && btn.disabled) { show(resultId, "Still working — wait for it to finish, then try again."); return; }
  if (btn) btn.disabled = true;
  show(resultId, workingText);
  try { await action(); }
  catch (err) { show(resultId, "That did not work: " + (err instanceof Error ? err.message : "network error") + ". Nothing was changed."); }
  finally { if (btn) btn.disabled = false; }
}
const when = (sec) => new Date(sec * 1000).toLocaleString();
async function loadList() {
  const box = document.getElementById("login-list");
  let res;
  try { res = await fetch("/api/agent-credentials"); }
  catch { box.textContent = "Could not load logins: network error. Check your connection and tap Refresh."; return; }
  const data = await res.json().catch(() => ({}));
  box.replaceChildren();
  if (!res.ok) {
    box.textContent = "Could not load logins (" + res.status + "): " + (data.error || "unknown error");
    return;
  }
  if (!data.credentials.length) box.textContent = "No agent logins yet.";
  for (const c of data.credentials) {
    const row = document.createElement("p");
    row.textContent =
      c.tenantId + " · " + c.audience + " · " + c.status +
      " · created " + when(c.issuedAt) + " · expires " + when(c.expiresAt) +
      " · owner account " + c.accountId + " · credential id " + c.jti + " ";
    if (c.status === "active") {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "Revoke";
      btn.addEventListener("click", async () => {
        if (!confirm("Revoke this agent login? The agent stops being able to sign in right away.")) return;
        btn.disabled = true;
        try {
          const res = await fetch("/api/agent-credentials/" + encodeURIComponent(c.jti), { method: "DELETE" });
          if (!res.ok) { const d = await res.json().catch(() => ({})); alert("Could not revoke the login (" + res.status + "): " + (d.error || "unknown error")); }
        } catch { alert("Could not revoke the login: network error. It is still active."); }
        finally { btn.disabled = false; }
        loadList(); loadAudit();
      });
      row.append(btn);
    }
    box.append(row);
  }
}
async function loadAudit() {
  const box = document.getElementById("audit-list");
  let res;
  try { res = await fetch("/api/agent-credentials/audit"); }
  catch { box.textContent = "Could not load activity: network error."; return; }
  const data = await res.json().catch(() => ({}));
  box.replaceChildren();
  if (!res.ok || !data.events) return;
  for (const e of data.events) {
    const row = document.createElement("p");
    row.textContent =
      when(e.at) + " · " + (e.kind === "issued" ? "created" : "revoked") +
      " · tenant " + e.tenantId + " · credential id " + e.jti +
      " · owner account " + e.accountId;
    box.append(row);
  }
}
document.getElementById("refresh").addEventListener("click", () => { loadList(); loadAudit(); });
loadList(); loadAudit();
const ttlInput = document.querySelector('input[name="ttlDays"]');
const ttlWarn = document.getElementById("ttl-warn");
function updateTtlWarn() {
  if (!ttlInput || !ttlWarn) return;
  ttlWarn.hidden = !(Number(ttlInput.value) > 30);
}
if (ttlInput) ttlInput.addEventListener("input", updateTtlWarn);
document.getElementById("mint-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  await withPending(event.target, "mint-result", "Creating the login…", async () => {
  const form = new FormData(event.target);
  const body = {
    tenantId: String(form.get("tenantId") || ""),
    audience: String(form.get("audience") || ""),
  };
  const ttlDays = form.get("ttlDays");
  if (ttlDays) {
    const days = Number(ttlDays);
    if (days > 30 && !confirm("This login will stay valid for " + days + " days (over 30 days). Create this long-lived login?")) {
      return;
    }
    body.ttlSec = days * 86400;
  }
  const res = await fetch("/api/agent-credentials", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    show("mint-result", "Could not create the login (" + res.status + "): " + (data.error || "unknown error"));
    return;
  }
  show(
    "mint-result",
    "Login created. Copy the secret now — it is shown exactly once and never stored.\\n" +
      "credential id: " + data.credential.jti + "\\n" +
      "tenant: " + data.credential.tenantId + "\\n" +
      "secret: " + data.secret,
  );
  event.target.reset();
  updateTtlWarn();
  loadList(); loadAudit();
  });
});
document.getElementById("revoke-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  await withPending(event.target, "revoke-result", "Revoking the login…", async () => {
  const form = new FormData(event.target);
  const jti = String(form.get("jti") || "");
  const res = await fetch("/api/agent-credentials/" + encodeURIComponent(jti), { method: "DELETE" });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    show("revoke-result", "Could not revoke the login (" + res.status + "): " + (data.error || "unknown error"));
    return;
  }
  show("revoke-result", "Login revoked: " + data.jti);
  event.target.reset();
  loadList(); loadAudit();
  });
});
</script>
</body>
</html>
`;

function buildPage(nonce?: string): string {
  const scriptTag = nonce ? `<script nonce="${nonce}">` : "<script>";
  return PAGE.replace("<script>", scriptTag).replace(
    "</script>",
    `function hideSecrets() {
  const mint = document.getElementById("mint-result");
  const revoke = document.getElementById("revoke-result");
  if (mint) mint.textContent = "";
  if (revoke) revoke.textContent = "";
}
window.addEventListener("pagehide", hideSecrets);
</script>`,
  );
}

/** Render the issuance page. Pure: no store, no token, no clock. */
export function renderAgentCredentialsPage(nonce?: string): string {
  return buildPage(nonce);
}

/**
 * The UI handler: answers `GET /agent-credentials` with the page
 * and returns null for every other request, so the worker can
 * mount it in its fall-through chain like the dashboard handler.
 */
export function createAgentCredentialsUiHandler(): (req: Request) => Response | null {
  return (req: Request): Response | null => {
    const path = new URL(req.url).pathname;
    if (req.method !== "GET" || path !== AGENT_CREDENTIALS_UI_PATH) return null;
    const nonce = crypto.randomUUID().replace(/-/g, "");
    return new Response(buildPage(nonce), {
      status: 200,
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
        "x-content-type-options": "nosniff",
        "referrer-policy": "no-referrer",
        "content-security-policy":
          "default-src 'none'; script-src 'nonce-" +
          nonce +
          "'; style-src 'nonce-" +
          nonce +
          "'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
      },
    });
  };
}
