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
<title>Agent credentials — PM service</title>
</head>
<body>
<nav aria-label="PM navigation">
  <a href="/console/#more">PM Console</a> · <a href="/settings/mcpx-clients">MCPX clients</a>
</nav>
<h1>Agent credentials</h1>
<p>
  Mint an agent credential for exactly one tenant (H4, #14262).
  Only owner / orchestrator sessions can mint. The secret is shown
  <strong>exactly once</strong> — copy it now; it is never stored
  and cannot be shown again. Rotation is re-issuance; revocation
  by credential id (<code>jti</code>) is effective within one
  request.
</p>

<h2>Mint a credential</h2>
<form id="mint-form">
  <label>Tenant id <input name="tenantId" required></label>
  <label>Audience <input name="audience" required></label>
  <label>TTL seconds (optional, max 2592000 = 30 days)
    <input name="ttlSec" type="number" min="1" max="2592000">
  </label>
  <button type="submit">Mint credential</button>
</form>
<pre id="mint-result" aria-live="polite"></pre>

<h2>Revoke a credential</h2>
<form id="revoke-form">
  <label>Credential id (jti) <input name="jti" required></label>
  <button type="submit">Revoke</button>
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
  const ttl = form.get("ttlSec");
  if (ttl) body.ttlSec = Number(ttl);
  const res = await fetch("/api/agent-credentials", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    show("mint-result", "Mint failed (" + res.status + "): " + (data.error || "unknown error"));
    return;
  }
  show(
    "mint-result",
    "Credential minted. Copy the secret now — it is shown exactly once and never stored.\n" +
      "jti: " + data.credential.jti + "\n" +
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
    show("revoke-result", "Revoke failed (" + res.status + "): " + (data.error || "unknown error"));
    return;
  }
  show("revoke-result", "Revoked: " + data.jti);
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
