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
  Only the account owner can create these logins. When you create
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
  <label>Lifetime in days (optional, up to 30; leave blank for the
    default)
    <input name="ttlDays" type="number" min="1" max="30" step="1">
  </label>
  <button type="submit">Create login</button>
</form>
<pre id="mint-result" aria-live="polite"></pre>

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
  document.getElementById(id).textContent = text;
}
document.getElementById("mint-form").addEventListener("submit", async (event) => {
  event.preventDefault();
  const form = new FormData(event.target);
  const body = {
    tenantId: String(form.get("tenantId") || ""),
    audience: String(form.get("audience") || ""),
  };
  const ttlDays = form.get("ttlDays");
  if (ttlDays) body.ttlSec = Number(ttlDays) * 86400;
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
    "Login created. Copy the secret now — it is shown exactly once and never stored.\n" +
      "credential id: " + data.credential.jti + "\n" +
      "tenant: " + data.credential.tenantId + "\n" +
      "secret: " + data.secret,
  );
  event.target.reset();
});
document.getElementById("revoke-form").addEventListener("submit", async (event) => {
  event.preventDefault();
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
});
</script>
</body>
</html>
`;

/** Render the issuance page. Pure: no store, no token, no clock. */
export function renderAgentCredentialsPage(): string {
  return PAGE;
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
    return new Response(PAGE, {
      status: 200,
      headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
    });
  };
}
