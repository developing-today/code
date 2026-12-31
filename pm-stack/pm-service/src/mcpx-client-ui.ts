import type { ResolvedPrincipal } from "./front-door.ts";
import type { McpxClientRegistry } from "./mcpx-client-registry.ts";

export const MCPX_CLIENT_PAGE = "/settings/mcpx-clients";

const html = (nonce: string): string => `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>PM Stack · MCPX clients</title>
<style nonce="${nonce}">
:root{color-scheme:light dark;--bg:canvas;--fg:canvastext;--card:#8881;--line:#8884;--accent:#2563eb;--accent-fg:#fff;--ok:#15803d;--warn:#b45309;--bad:#b91c1c;--pill:#8882}
body{font:1rem system-ui,-apple-system,sans-serif;margin:1.5rem auto;max-width:72rem;padding:0 1rem;line-height:1.45;background:var(--bg);color:var(--fg)}
h1,h2,h3{line-height:1.2;margin-top:0}
nav{display:flex;gap:.6rem;flex-wrap:wrap;margin-bottom:1rem;padding-bottom:.75rem;border-bottom:1px solid var(--line)}
nav a{padding:.3rem .65rem;border:1px solid var(--line);border-radius:999px;text-decoration:none;color:inherit;font-size:.9rem}
nav a:hover{background:var(--pill)}
section.card{margin-block:1.25rem;padding:1.15rem 1.25rem;border:1px solid var(--line);border-radius:10px;background:var(--card)}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(16rem,1fr));gap:.85rem}
.row{display:flex;gap:.5rem;flex-wrap:wrap;align-items:center}
.stack{display:flex;flex-direction:column;gap:.45rem}
button,input,textarea,select{font:inherit}
button,input,select{min-height:2.5rem}
button{margin:.15rem .3rem .15rem 0;padding:.35rem .75rem;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--fg);cursor:pointer}
button:hover{background:var(--pill)}
button.primary{background:var(--accent);color:var(--accent-fg);border-color:var(--accent);font-weight:600}
button.danger{color:var(--bad);border-color:color-mix(in srgb,var(--bad) 45%,transparent)}
button.chip{min-height:2rem;padding:.2rem .6rem;border-radius:999px;font-size:.85rem}
textarea,input:not([type=checkbox]),select{width:100%;box-sizing:border-box;margin:.2rem 0 .6rem;padding:.45rem .55rem;border:1px solid var(--line);border-radius:6px;background:var(--bg);color:var(--fg)}
input[type=checkbox]{width:1.1rem;height:1.1rem;min-height:auto;margin:0;accent-color:var(--accent);cursor:pointer}
textarea,code,pre{font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
pre{white-space:pre-wrap;overflow-wrap:anywhere;background:var(--bg);border:1px solid var(--line);border-radius:6px;padding:.75rem;margin:.5rem 0}
table{border-collapse:collapse;width:100%;text-align:left;font-size:.93rem}
td,th{padding:.6rem .45rem;border-bottom:1px solid var(--line);vertical-align:top}
td:last-child{min-width:13rem}
summary{cursor:pointer;font-weight:600;padding:.3rem 0}
.quiet{opacity:.78;font-size:.92rem}
.scroll{overflow:auto}
.badges{display:flex;flex-wrap:wrap;gap:.3rem}
.badge{display:inline-flex;align-items:center;gap:.3rem;padding:.15rem .55rem;border-radius:999px;font-size:.8rem;background:var(--pill);border:1px solid var(--line);font-family:ui-monospace,monospace}
.badge button{min-height:auto;margin:0;padding:0 .2rem;border:0;background:transparent;font-size:.9rem;line-height:1}
.status-pill{display:inline-block;padding:.12rem .55rem;border-radius:999px;font-size:.8rem;font-weight:600}
.status-active{background:color-mix(in srgb,var(--ok) 18%,transparent);color:var(--ok)}
.status-expired{background:color-mix(in srgb,var(--warn) 18%,transparent);color:var(--warn)}
.status-revoked{background:color-mix(in srgb,var(--bad) 18%,transparent);color:var(--bad)}
.scope-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(14.5rem,1fr));gap:.5rem;margin:.4rem 0 .75rem}
label.check-card{display:flex;gap:.55rem;align-items:flex-start;padding:.55rem .65rem;border:1px solid var(--line);border-radius:8px;background:var(--bg);cursor:pointer;min-height:2.5rem}
label.check-card:hover{border-color:var(--accent)}
.check-title{font-family:ui-monospace,monospace;font-size:.88rem;font-weight:600;display:block}
.check-desc{font-size:.82rem;opacity:.78;display:block}
.tool-card{border:1px solid var(--line);border-radius:8px;padding:.7rem .8rem;background:var(--bg);margin-bottom:.55rem}
.tool-fields{margin-top:.55rem;padding-top:.55rem;border-top:1px dashed var(--line)}
.banner{padding:.65rem .85rem;border-radius:8px;border:1px solid var(--accent);background:color-mix(in srgb,var(--accent) 10%,transparent);margin-bottom:.85rem}
.warn-banner{padding:.5rem .7rem;border-radius:8px;border:1px solid var(--warn);background:color-mix(in srgb,var(--warn) 14%,transparent);color:var(--warn);margin:.35rem 0 0;font-size:.86rem}
.review-box{border:1px solid var(--line);border-radius:8px;padding:.8rem;background:var(--bg);margin:.75rem 0}
.custom-row{display:flex;gap:.45rem;align-items:center;max-width:28rem;margin:.4rem 0}
.custom-row input{margin:0}
#one-time{border:2px solid var(--ok);background:color-mix(in srgb,var(--ok) 8%,transparent)}
#client-review{border:2px solid var(--accent);background:color-mix(in srgb,var(--accent) 5%,transparent)}
#status{min-height:1.4em;font-weight:500}
details{border:1px solid var(--line);border-radius:8px;padding:.4rem .75rem;margin:.6rem 0;background:var(--bg)}
.between{justify-content:space-between}
.align-end{align-items:end}
.mt-1{margin-top:1rem}
.mt-085{margin-top:.85rem}
.mt-075{margin-top:.75rem}
.mt-065{margin-top:.65rem}
.mt-05{margin-top:.5rem}
.mb-035{margin-bottom:.35rem}
.m-0{margin:0}
.pb-06{padding-bottom:.6rem}
.my-boot{margin:.25rem 0 .4rem}
</style>
<main>
<nav aria-label="PM navigation">
  <a href="/console/#more">PM Console</a>
  <a href="/agent-credentials">Agent logins</a>
  <a href="#clients-section">Private clients</a>
  <a href="#client-editor">Create / edit client</a>
  <a href="#bootstrap-section">One-time connect code</a>
  <a href="#oidc-section">OIDC grants</a>
  <a href="#agent-section">Tenant logins</a>
</nav>
<h1>MCPX clients</h1>
<p class="quiet">Every kind of MCPX client in one place: private M2M clients with selectable scopes and tool rules, one-time bootstrap codes for connecting a new agent, and tenant-scoped agent logins. Creating a credential here does not enable an MCPX route by itself.</p>
<p id="status" role="status" aria-live="polite"></p>

<section id="one-time" class="card" hidden aria-labelledby="secret-title">
  <h2 id="secret-title">Copy this credential now</h2>
  <p class="quiet">PM Stack shows the secret once. Store it securely; rotate the client if you lose it.</p>
  <pre id="secret"></pre>
  <div class="row">
    <button id="copy" class="primary" type="button">Copy credential</button>
    <button id="hide" type="button">Hide</button>
  </div>
</section>

<section id="client-review" class="card" hidden aria-labelledby="review-title">
  <div class="row between">
    <h2 id="review-title">Client details</h2>
    <button id="review-close" type="button">Close</button>
  </div>
  <div id="review-body"></div>
</section>

<section id="clients-section" class="card" aria-labelledby="clients-title">
  <div class="row between">
    <div>
      <h2 id="clients-title">Private clients</h2>
      <p class="quiet">Review scopes, allowed tools, revisions, and expiry. Click <strong>Inspect</strong> for connection snippets or <strong>Edit</strong> to update a client's policy.</p>
    </div>
    <button id="reload" type="button">Refresh clients</button>
  </div>
  <div class="scroll">
    <table>
      <thead><tr><th>Client / ID</th><th>Status &amp; Rev</th><th>Scopes</th><th>Allowed tools</th><th>Expires</th><th>Actions</th></tr></thead>
      <tbody id="clients"></tbody>
    </table>
  </div>
  <button id="next" type="button" hidden>More clients</button>
</section>

<section id="client-editor" class="card" aria-labelledby="form-title">
  <h2 id="form-title">Create a client</h2>
  <p id="edit-banner" class="banner" hidden></p>
  <form id="policy-form">
    <div class="grid">
      <div>
        <label for="name"><strong>Client name</strong></label>
        <input id="name" maxlength="120" required autocomplete="off" placeholder="e.g. PR reviewer bot">
      </div>
      <div>
        <label for="preset"><strong>Quick template</strong></label>
        <select id="preset">
          <option value="">Choose a starter template...</option>
          <option value="admin_full">Full Admin (all namespaces)</option>
          <option value="catalog">Launchpad catalog search (read-only)</option>
          <option value="branches">List branches for one repository</option>
          <option value="pulls">List pull requests for one repository</option>
          <option value="repo_read">Full repo read (branches, PRs, issues, files)</option>
          <option value="pr_write">Issues &amp; PRs (create, comment, review, merge)</option>
          <option value="queue_test">Fleet queue &amp; tests (enqueue, status, dispatch)</option>
          <option value="cloudflare">Cloudflare API (read/write)</option>
          <option value="turso">Turso &amp; D1 Gateway (read/write)</option>
          <option value="atlas">Atlas Search &amp; Admin</option>
          <option value="git_replica">Git Replica (read-only mirror)</option>
          <option value="id_launchpad">ID &amp; Launchpad full API</option>
          <option value="id_nav">ID graph navigation (read-only)</option>
          <option value="bridge">Laptop Bridge &amp; Desktop Commander</option>
        </select>
      </div>
    </div>

    <h3>1. Select scopes</h3>
    <p class="quiet">Pick from the supported private-client scopes below, or add a custom scope name.</p>
    <div id="policy-scope-list" class="scope-grid"></div>
    <div class="custom-row">
      <input id="policy-custom-scope" placeholder="Add custom scope (e.g. fleet:read)" autocomplete="off">
      <button id="policy-add-scope" type="button">+ Add</button>
    </div>
    <div id="policy-custom-pills" class="badges"></div>

    <h3 class="mt-1">2. Review or customize allowed tools</h3>
    <p class="quiet">Checking a scope in Step 1 automatically enables its tools here — expand or uncheck any tool below to narrow access.</p>
    <div id="tool-builder"></div>

    <div class="review-box" aria-live="polite">
      <h3 class="mb-035">Live policy review</h3>
      <p id="policy-review" class="quiet m-0">Select at least one scope and tool above to preview this client's access.</p>
    </div>

    <details id="advanced-policy">
      <summary>Advanced: custom scopes &amp; raw JSON tool policy</summary>
      <label for="scopes">Scopes (comma separated)</label>
      <input id="scopes" required autocomplete="off" placeholder="fleet:read, launchpad:catalog:read">
      <label for="aliases">Tool aliases and argument policies (JSON)</label>
      <textarea id="aliases" rows="12" maxlength="131072" required spellcheck="false"></textarea>
      <p class="quiet"><code>fixed</code> locks a value, <code>default</code> fills a missing value, <code>one_of</code> limits choices, and <code>forward</code> allows the caller to supply it. Omitted arguments are denied.</p>
    </details>

    <div class="grid mt-075 align-end">
      <div>
        <label for="expiry" id="expiry-label"><strong>Expires in days (1–365)</strong></label>
        <input id="expiry" type="number" min="1" max="365" value="7" required>
        <p id="expiry-warn" class="warn-banner" role="alert" hidden>Warning: lifetimes over 30 days increase exposure if a secret leaks. You can keep a shorter lifetime and use Renew later without updating existing connections.</p>
      </div>
      <div class="row pb-06">
        <button type="submit" id="save" class="primary">Create client</button>
        <button id="reset" type="button">Clear editor</button>
      </div>
    </div>
  </form>
</section>

<section id="bootstrap-section" class="card" aria-labelledby="bootstrap-title">
  <h2 id="bootstrap-title">One-time code to connect a new agent</h2>
  <p class="quiet">Create a short-lived one-time code the new agent or client uses to connect. It expires in minutes and works once.</p>
  <form id="bootstrap-form">
    <div class="grid">
      <div>
        <label for="boot-seat"><strong>Seat name (required)</strong></label>
        <input id="boot-seat" maxlength="120" required autocomplete="off" placeholder="e.g. dev-agent">
      </div>
      <div>
        <label for="boot-ttl"><strong>Expires in seconds (1–900)</strong></label>
        <input id="boot-ttl" type="number" min="1" max="900" value="300" required>
      </div>
    </div>

    <div class="row my-boot" id="boot-presets">
      <span class="quiet"><strong>Role presets:</strong></span>
      <button type="button" class="chip" data-boot-preset="read">Fleet Read-Only</button>
      <button type="button" class="chip" data-boot-preset="standard">Standard Agent (read + queue + test)</button>
      <button type="button" class="chip" data-boot-preset="pr">PR Author</button>
      <button type="button" class="chip" data-boot-preset="bridge">Laptop Bridge</button>
      <button type="button" class="chip" data-boot-preset="all">All Namespaces</button>
    </div>

    <div id="boot-scope-list" class="scope-grid"></div>
    <div class="custom-row">
      <input id="boot-custom-scope" placeholder="Add custom scope" autocomplete="off">
      <button id="boot-add-scope" type="button">+ Add</button>
    </div>
    <div id="boot-custom-pills" class="badges"></div>

    <div class="grid mt-065">
      <div>
        <label for="boot-scope"><strong>Selected scopes (space separated)</strong></label>
        <input id="boot-scope" maxlength="1024" autocomplete="off" placeholder="fleet:read fleet:queue">
      </div>
      <div>
        <label for="boot-repos"><strong>Repositories (optional, comma separated)</strong></label>
        <input id="boot-repos" maxlength="500" autocomplete="off" placeholder="developing-today/code">
        <div class="row">
          <button type="button" class="chip" data-add-repo="developing-today/code">+ developing-today/code</button>
          <button type="button" class="chip" data-add-repo="developing-today/fleet">+ developing-today/fleet</button>
        </div>
      </div>
    </div>
    <button type="submit" id="boot-mint" class="primary">Create one-time code</button>
  </form>
</section>

<section class="card" aria-labelledby="audit-title">
  <h2 id="audit-title">Client activity</h2>
  <p id="audit-client" class="quiet">Choose Activity next to a client to review its history.</p>
  <div class="scroll">
    <table>
      <thead><tr><th>When</th><th>Event</th><th>Revision</th><th>Tool alias</th><th>Outcome</th></tr></thead>
      <tbody id="audit"></tbody>
    </table>
  </div>
  <button id="more-audit" type="button" hidden>Earlier activity</button>
</section>

<section id="oidc-section" class="card" aria-labelledby="oidc-title">
  <h2 id="oidc-title">GitHub OIDC Grants (Dynamic)</h2>
  <p class="quiet">Dynamically authorize GitHub Actions orgs (<code>owner/*</code>), repos (<code>owner/repo</code>), workflows, refs, events, secret names, and mapped MCP tool subsets without redeploying Workers.</p>
  <div class="row">
    <button id="oidc-reload" type="button">Refresh OIDC grants</button>
    <span id="oidc-status" class="quiet"></span>
  </div>
  <div class="scroll">
    <table>
      <thead><tr><th>ID</th><th>Org / Repo</th><th>Workflow</th><th>Ref</th><th>Events</th><th>Mode</th><th>Secrets</th><th>MCP Tools</th><th>Actions</th></tr></thead>
      <tbody id="oidc-dynamic-rows"></tbody>
    </table>
  </div>
  <form id="oidc-form" class="mt-085">
    <h3>Add or update dynamic OIDC grant</h3>
    <div class="grid">
      <div><label for="oidc-id"><strong>Grant ID</strong></label><input id="oidc-id" required autocomplete="off" placeholder="e.g. devtoday-ci-read"></div>
      <div><label for="oidc-repo"><strong>Org or Repo</strong></label><input id="oidc-repo" required autocomplete="off" placeholder="developing-today/* or owner/repo"></div>
      <div><label for="oidc-workflow"><strong>Workflow (.yml or *)</strong></label><input id="oidc-workflow" required autocomplete="off" placeholder="deploy.yml or *" value="*"></div>
      <div><label for="oidc-ref"><strong>Ref</strong></label><input id="oidc-ref" required autocomplete="off" value="refs/heads/main"></div>
      <div><label for="oidc-events"><strong>Events (comma separated)</strong></label><input id="oidc-events" required autocomplete="off" value="push, workflow_dispatch"></div>
      <div>
        <label for="oidc-mode"><strong>Mode</strong></label>
        <select id="oidc-mode"><option value="read">read (lookup)</option><option value="write">write (sync)</option></select>
      </div>
      <div><label for="oidc-names"><strong>Secret names (comma separated)</strong></label><input id="oidc-names" required autocomplete="off" placeholder="cloudflare.api-token-account-wide"></div>
      <div><label for="oidc-tools"><strong>Mapped MCP tools (optional, comma separated)</strong></label><input id="oidc-tools" autocomplete="off" placeholder="fleet.secrets.sync, fleet.workflow.dispatch"></div>
      <div><label for="oidc-desc"><strong>Description (optional)</strong></label><input id="oidc-desc" autocomplete="off" placeholder="Why this workflow needs access"></div>
    </div>
    <button type="submit" class="primary">Save dynamic OIDC grant</button>
  </form>
  <details class="mt-075">
    <summary>Built-in static OIDC grants (read-only)</summary>
    <div class="scroll"><table><thead><tr><th>Repo</th><th>Workflow</th><th>Mode</th><th>Events</th><th>Secrets</th></tr></thead><tbody id="oidc-static-rows"></tbody></table></div>
  </details>
</section>

<section id="agent-section" class="card" aria-labelledby="agent-title">
  <details>
    <summary id="agent-title">Agent logins (tenant-scoped credentials)</summary>
    <p class="quiet mt-05">A login lets an agent or bot work inside exactly one tenant — one customer or workspace. As the owner you can see and manage logins for every tenant here. A login's secret is shown exactly once when you create it and is never stored.</p>
    <button id="agent-reload" type="button">Refresh agent logins</button>
    <div class="scroll"><table><thead><tr><th>Tenant</th><th>Service</th><th>Status</th><th>Created</th><th>Expires</th><th>Owner account</th><th>Actions</th></tr></thead><tbody id="agent-logins"></tbody></table></div>
    <h3 class="mt-1">Create an agent login</h3>
    <form id="agent-form">
      <div class="grid">
        <div><label for="agent-tenant">Tenant id</label><input id="agent-tenant" required autocomplete="off"></div>
        <div><label for="agent-audience">Audience</label><input id="agent-audience" required autocomplete="off"></div>
        <div><label for="agent-days">Lifetime in days (1–30, optional)</label><input id="agent-days" type="number" min="1" max="30" step="1"></div>
      </div>
      <button type="submit" class="primary">Create agent login</button>
    </form>
    <h3 class="mt-1">Agent login activity</h3>
    <p class="quiet">Who created or revoked each login, most recent first.</p>
    <div class="scroll"><table><thead><tr><th>When</th><th>Event</th><th>Tenant</th><th>Credential id</th><th>Owner account</th></tr></thead><tbody id="agent-audit"></tbody></table></div>
  </details>
</section>
</main>
<script nonce="${nonce}">
"use strict";
const el = id => document.getElementById(id);
const api = "/api/mcpx/clients";
const bootApi = "/api/mcpx/bootstrap/mint";

const PRIVATE_SCOPES = [
  { id: "fleet:read", desc: "Read repositories, branches, pull requests, issues, commits, files, and checks" },
  { id: "fleet:queue", desc: "Enqueue, claim, check status, and read back Fleet queue tasks" },
  { id: "fleet:queue:admin", desc: "Cancel, release, requeue, complete, fail, note, repair, and inspect Fleet backlog/health" },
  { id: "fleet:test", desc: "Dispatch targeted tests and inspect run status, logs, and artifacts" },
  { id: "fleet:issue:write", desc: "Create, update, and comment on GitHub issues" },
  { id: "fleet:pr:write", desc: "Create, update, comment on, and review pull requests" },
  { id: "fleet:pr:merge", desc: "Merge authorized pull requests with expected_head_sha guard" },
  { id: "fleet:secrets:meta", desc: "Inspect secret names, existence, and sync status (never raw values)" },
  { id: "fleet:secrets:write", desc: "Write or rotate named secrets in Fleet Secrets Door (never echoes values)" },
  { id: "fleet:oidc:admin", desc: "Dynamically manage GitHub Actions OIDC grants (orgs, repos, workflows, secrets)" },
  { id: "fleet:bridge", desc: "Inspect and invoke Fleet-hosted bridge targets" },
  { id: "fleet:kv", desc: "Read, list, and write Fleet KV namespaces" },
  { id: "fleet:decisions", desc: "List, read, and record Fleet decisions" },
  { id: "fleet:feed", desc: "Read Fleet feed, sessions, and stamps" },
  { id: "fleet:github:admin", desc: "Labels, releases, compare, tree, search, workflows, and rate limit" },
  { id: "git:replica:read", desc: "Fast read-only access to the git.security.cab mirror" },
  { id: "atlas:read", desc: "Search Atlas index via upstream MCP proxy" },
  { id: "atlas:admin", desc: "Inspect/purge Atlas cache and retained items" },
  { id: "cf:read", desc: "Read Cloudflare account, zones, DNS, workers, KV, R2, queues, and routes" },
  { id: "cf:write", desc: "Update Cloudflare DNS, deploy workers, write KV, and query D1" },
  { id: "turso:read", desc: "List/inspect Turso orgs & DBs, run read queries, and query d1-gateway" },
  { id: "turso:write", desc: "Execute write SQL statements against Turso databases" },
  { id: "launchpad:catalog:read", desc: "Search the Launchpad app catalog" },
  { id: "launchpad:read", desc: "Read Launchpad profile, graph, store, semantic search, and realms" },
  { id: "launchpad:write", desc: "Write records to the Launchpad API" },
  { id: "id:nav:read", desc: "Read ID graph navigation endpoints" },
  { id: "id:read", desc: "Inspect ID identity (whoami), profiles, and graph edges" },
  { id: "id:write", desc: "Write ID graph edges" },
  { id: "mcpx", desc: "Access the laptop MCPX bridge & connected Desktop Commander targets" },
];
const ALL_MCPX_SCOPES = PRIVATE_SCOPES.map(({ id, desc }) => ({ id, desc }));
const BOOT_PRESETS = {
  read: ["fleet:read", "git:replica:read", "atlas:read", "launchpad:catalog:read", "id:nav:read"],
  standard: ["fleet:read", "fleet:queue", "fleet:test", "git:replica:read", "launchpad:catalog:read", "id:nav:read"],
  pr: ["fleet:read", "fleet:issue:write", "fleet:pr:write", "fleet:pr:merge"],
  bridge: ["mcpx"],
  all: PRIVATE_SCOPES.map((s) => s.id),
};
const CATALOG_TOOLS = [
  { tool: "fleet.enrollment.status", label: "Enrollment status", scope: "fleet:read", defaultAlias: "fleet_status", kind: "generic", params: ["repo"], hasRepo: false },
  { tool: "fleet.repo.branches.list", label: "List repository branches", scope: "fleet:read", defaultAlias: "code_branches", kind: "branches" },
  { tool: "fleet.repo.pulls.list", label: "List repository pull requests", scope: "fleet:read", defaultAlias: "code_pulls", kind: "pulls" },
  { tool: "fleet.repo.pulls.get", label: "Get pull request", scope: "fleet:read", defaultAlias: "pr_get", kind: "generic", params: ["repo", "number"], hasRepo: true },
  { tool: "fleet.repo.pulls.diff", label: "Get pull request diff", scope: "fleet:read", defaultAlias: "pr_diff", kind: "generic", params: ["repo", "number"], hasRepo: true },
  { tool: "fleet.repo.pulls.comments.list", label: "List PR comments", scope: "fleet:read", defaultAlias: "pr_comments", kind: "generic", params: ["repo", "number", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.pulls.reviews.list", label: "List PR reviews", scope: "fleet:read", defaultAlias: "pr_reviews", kind: "generic", params: ["repo", "number", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.checks.list", label: "List checks for ref", scope: "fleet:read", defaultAlias: "repo_checks", kind: "generic", params: ["repo", "ref", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.issues.list", label: "List repository issues", scope: "fleet:read", defaultAlias: "code_issues", kind: "generic", params: ["repo", "state", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.issues.get", label: "Get issue", scope: "fleet:read", defaultAlias: "issue_get", kind: "generic", params: ["repo", "number"], hasRepo: true },
  { tool: "fleet.repo.issues.comments.list", label: "List issue comments", scope: "fleet:read", defaultAlias: "issue_comments", kind: "generic", params: ["repo", "number", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.issues.graph", label: "Get issue graph", scope: "fleet:read", defaultAlias: "issue_graph", kind: "generic", params: ["repo", "number"], hasRepo: true },
  { tool: "fleet.repo.commits.list", label: "List commits", scope: "fleet:read", defaultAlias: "commits_list", kind: "generic", params: ["repo", "sha", "path", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.repo.commits.get", label: "Get commit", scope: "fleet:read", defaultAlias: "commit_get", kind: "generic", params: ["repo", "ref"], hasRepo: true },
  { tool: "fleet.repo.file.get", label: "Read repository file", scope: "fleet:read", defaultAlias: "file_get", kind: "generic", params: ["repo", "path", "ref", "max_bytes"], hasRepo: true },
  { tool: "fleet.repo.branch.create", label: "Create feature branch", scope: "fleet:pr:write", defaultAlias: "branch_create", kind: "generic", params: ["repo", "branch", "from_sha", "idempotency_key"], hasRepo: true },
  { tool: "fleet.repo.file.put", label: "Push file to feature branch", scope: "fleet:pr:write", defaultAlias: "file_put", kind: "generic", params: ["repo", "path", "branch", "message", "content", "sha", "idempotency_key"], hasRepo: true },
  { tool: "fleet.repo.commit.create", label: "Push multi-file commit to branch", scope: "fleet:pr:write", defaultAlias: "commit_create", kind: "generic", params: ["repo", "branch", "message", "files", "expected_head_sha", "idempotency_key"], hasRepo: true },
  { tool: "fleet.repo.branch.delete", label: "Delete feature branch", scope: "fleet:pr:write", defaultAlias: "branch_delete", kind: "generic", params: ["repo", "branch", "idempotency_key"], hasRepo: true },
  { tool: "fleet.workflow.dispatch", label: "Run GitHub workflow", scope: "fleet:test", defaultAlias: "workflow_dispatch", kind: "generic", params: ["repo", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms", "idempotency_key"], hasRepo: true },
  { tool: "mcpx.bridge", label: "Laptop Bridge & Desktop Commander targets", scope: "mcpx", defaultAlias: "mcpx_bridge", kind: "generic", params: ["ns"], hasRepo: false },
  { tool: "fleet.queue.enqueue", label: "Enqueue Fleet task", scope: "fleet:queue", defaultAlias: "queue_enqueue", kind: "generic", params: ["repo", "queue", "packet", "dry_run", "platform", "metadata"], hasRepo: true },
  { tool: "fleet.queue.claim", label: "Claim Fleet task", scope: "fleet:queue", defaultAlias: "queue_claim", kind: "generic", params: ["repo", "worker", "lane", "queue", "task_id", "filter", "lease_seconds", "count"], hasRepo: true },
  { tool: "fleet.queue.status", label: "Fleet queue status", scope: "fleet:queue", defaultAlias: "queue_status", kind: "generic", params: ["repo", "queue", "task_id"], hasRepo: false },
  { tool: "fleet.queue.readback", label: "Fleet queue readback", scope: "fleet:queue", defaultAlias: "queue_readback", kind: "generic", params: ["repo", "task_id", "queue", "state"], hasRepo: false },
  { tool: "fleet.test.dispatch", label: "Dispatch test workflow", scope: "fleet:test", defaultAlias: "test_dispatch", kind: "generic", params: ["repo", "profile", "workflow_id", "ref", "inputs", "poll_for_run_ms", "poll_interval_ms"], hasRepo: true },
  { tool: "fleet.test.status", label: "Test run status", scope: "fleet:test", defaultAlias: "test_status", kind: "generic", params: ["repo", "run_id"], hasRepo: true },
  { tool: "fleet.test.logs", label: "Test run logs", scope: "fleet:test", defaultAlias: "test_logs", kind: "generic", params: ["repo", "run_id"], hasRepo: true },
  { tool: "fleet.test.artifacts.list", label: "List test artifacts", scope: "fleet:test", defaultAlias: "test_artifacts", kind: "generic", params: ["repo", "run_id", "page", "per_page", "limit"], hasRepo: true },
  { tool: "fleet.issue.create", label: "Create issue", scope: "fleet:issue:write", defaultAlias: "issue_create", kind: "generic", params: ["repo", "title", "body", "labels", "idempotency_key"], hasRepo: true },
  { tool: "fleet.issue.update", label: "Update issue", scope: "fleet:issue:write", defaultAlias: "issue_update", kind: "generic", params: ["repo", "number", "title", "body", "state", "state_reason", "labels", "expected_state", "idempotency_key"], hasRepo: true },
  { tool: "fleet.issue.comment", label: "Comment on issue", scope: "fleet:issue:write", defaultAlias: "issue_comment", kind: "generic", params: ["repo", "number", "body", "idempotency_key"], hasRepo: true },
  { tool: "fleet.pr.create", label: "Create pull request", scope: "fleet:pr:write", defaultAlias: "pr_create", kind: "generic", params: ["repo", "title", "body", "head", "base", "draft", "idempotency_key"], hasRepo: true },
  { tool: "fleet.pr.update", label: "Update pull request", scope: "fleet:pr:write", defaultAlias: "pr_update", kind: "generic", params: ["repo", "number", "title", "body", "state", "idempotency_key"], hasRepo: true },
  { tool: "fleet.pr.comment", label: "Comment on PR", scope: "fleet:pr:write", defaultAlias: "pr_comment", kind: "generic", params: ["repo", "number", "body", "idempotency_key"], hasRepo: true },
  { tool: "fleet.pr.review", label: "Submit PR review", scope: "fleet:pr:write", defaultAlias: "pr_review", kind: "generic", params: ["repo", "number", "expected_head_sha", "event", "body", "idempotency_key"], hasRepo: true },
  { tool: "fleet.pr.merge", label: "Merge pull request", scope: "fleet:pr:merge", defaultAlias: "pr_merge", kind: "generic", params: ["repo", "number", "expected_head_sha", "merge_method", "commit_title", "idempotency_key"], hasRepo: true },
  { tool: "launchpad.catalog.search", label: "Search Launchpad catalog", scope: "launchpad:catalog:read", defaultAlias: "catalog_search", kind: "catalog" },
  { tool: "launchpad.profile.get", label: "Get Launchpad profile", scope: "launchpad:read", defaultAlias: "lp_profile_get", kind: "generic", params: ["user_id"], hasRepo: false },
  { tool: "launchpad.graph.get", label: "Get Launchpad graph", scope: "launchpad:read", defaultAlias: "lp_graph_get", kind: "generic", params: ["user_id", "depth", "limit"], hasRepo: false },
  { tool: "launchpad.store.list", label: "List Launchpad store items", scope: "launchpad:read", defaultAlias: "lp_store_list", kind: "generic", params: ["query", "category", "limit"], hasRepo: false },
  { tool: "launchpad.semantic.search", label: "Launchpad semantic search", scope: "launchpad:read", defaultAlias: "lp_semantic_search", kind: "generic", params: ["query", "limit"], hasRepo: false },
  { tool: "launchpad.realms.list", label: "List Launchpad realms", scope: "launchpad:read", defaultAlias: "lp_realms_list", kind: "generic", params: ["limit"], hasRepo: false },
  { tool: "launchpad.record.put", label: "Write Launchpad record", scope: "launchpad:write", defaultAlias: "lp_record_put", kind: "generic", params: ["collection", "key", "value"], hasRepo: false },
  { tool: "id.nav", label: "ID graph navigation", scope: "id:nav:read", defaultAlias: "id_nav", kind: "generic", params: ["op", "id", "target", "limit", "max_depth"], hasRepo: false },
  { tool: "id.whoami", label: "ID identity metadata (whoami)", scope: "id:read", defaultAlias: "id_whoami", kind: "generic", params: [], hasRepo: false },
  { tool: "id.profile.get", label: "Get ID profile", scope: "id:read", defaultAlias: "id_profile_get", kind: "generic", params: ["id"], hasRepo: false },
  { tool: "id.graph.read", label: "Read ID graph edges", scope: "id:read", defaultAlias: "id_graph_read", kind: "generic", params: ["id", "edge_type", "limit"], hasRepo: false },
  { tool: "id.graph.write", label: "Write ID graph edge", scope: "id:write", defaultAlias: "id_graph_write", kind: "generic", params: ["from", "to", "edge_type", "metadata"], hasRepo: false },
  { tool: "fleet.queue.cancel", label: "Cancel queue task", scope: "fleet:queue:admin", defaultAlias: "queue_cancel", kind: "generic", params: ["repo", "task_id", "reason"], hasRepo: true },
  { tool: "fleet.queue.release", label: "Release queue task", scope: "fleet:queue:admin", defaultAlias: "queue_release", kind: "generic", params: ["repo", "task_id", "worker", "reason"], hasRepo: true },
  { tool: "fleet.queue.requeue", label: "Requeue task", scope: "fleet:queue:admin", defaultAlias: "queue_requeue", kind: "generic", params: ["repo", "task_id", "reason"], hasRepo: true },
  { tool: "fleet.queue.complete", label: "Complete queue task", scope: "fleet:queue:admin", defaultAlias: "queue_complete", kind: "generic", params: ["repo", "task_id", "worker", "result"], hasRepo: true },
  { tool: "fleet.queue.fail", label: "Fail queue task", scope: "fleet:queue:admin", defaultAlias: "queue_fail", kind: "generic", params: ["repo", "task_id", "worker", "reason"], hasRepo: true },
  { tool: "fleet.queue.note", label: "Note on queue task", scope: "fleet:queue:admin", defaultAlias: "queue_note", kind: "generic", params: ["repo", "task_id", "note", "kind"], hasRepo: true },
  { tool: "fleet.queue.repair", label: "Repair queue", scope: "fleet:queue:admin", defaultAlias: "queue_repair", kind: "generic", params: ["repo", "dry_run"], hasRepo: true },
  { tool: "fleet.queue.health", label: "Queue health", scope: "fleet:queue:admin", defaultAlias: "queue_health", kind: "generic", params: ["repo", "queue"], hasRepo: false },
  { tool: "fleet.queue.backlog", label: "Queue backlog", scope: "fleet:queue:admin", defaultAlias: "queue_backlog", kind: "generic", params: ["repo", "queue", "limit", "state"], hasRepo: false },
  { tool: "fleet.secrets.list", label: "List secret names", scope: "fleet:secrets:meta", defaultAlias: "secrets_list", kind: "generic", params: ["prefix", "limit"], hasRepo: false },
  { tool: "fleet.secrets.exists", label: "Check secret existence", scope: "fleet:secrets:meta", defaultAlias: "secrets_exists", kind: "generic", params: ["name"], hasRepo: false },
  { tool: "fleet.secrets.sync", label: "Write/rotate secret", scope: "fleet:secrets:write", defaultAlias: "secrets_sync", kind: "generic", params: ["entries"], hasRepo: false },
  { tool: "fleet.oidc.grants.list", label: "List OIDC grants", scope: "fleet:oidc:admin", defaultAlias: "oidc_grants_list", kind: "generic", params: [], hasRepo: false },
  { tool: "fleet.oidc.grants.upsert", label: "Save dynamic OIDC grant", scope: "fleet:oidc:admin", defaultAlias: "oidc_grants_upsert", kind: "generic", params: ["id", "repo", "workflow", "ref", "events", "mode", "names", "tools", "description"], hasRepo: false },
  { tool: "fleet.oidc.grants.delete", label: "Delete dynamic OIDC grant", scope: "fleet:oidc:admin", defaultAlias: "oidc_grants_delete", kind: "generic", params: ["id"], hasRepo: false },
  { tool: "fleet.secrets.sync_status", label: "Secret sync status", scope: "fleet:secrets:meta", defaultAlias: "secrets_sync_status", kind: "generic", params: ["name"], hasRepo: false },
  { tool: "fleet.bridge.status", label: "Fleet bridge status", scope: "fleet:bridge", defaultAlias: "fleet_bridge_status", kind: "generic", params: ["target"], hasRepo: false },
  { tool: "fleet.bridge.call", label: "Fleet bridge call", scope: "fleet:bridge", defaultAlias: "fleet_bridge_call", kind: "generic", params: ["target", "tool", "args"], hasRepo: false },
  { tool: "fleet.kv.get", label: "Fleet KV get", scope: "fleet:kv", defaultAlias: "kv_get", kind: "generic", params: ["namespace", "key"], hasRepo: false },
  { tool: "fleet.kv.list", label: "Fleet KV list", scope: "fleet:kv", defaultAlias: "kv_list", kind: "generic", params: ["namespace", "prefix", "limit"], hasRepo: false },
  { tool: "fleet.kv.put", label: "Fleet KV put", scope: "fleet:kv", defaultAlias: "kv_put", kind: "generic", params: ["namespace", "key", "value", "ttl_seconds"], hasRepo: false },
  { tool: "fleet.decisions.list", label: "List Fleet decisions", scope: "fleet:decisions", defaultAlias: "decisions_list", kind: "generic", params: ["repo", "status", "limit"], hasRepo: false },
  { tool: "fleet.decisions.get", label: "Get Fleet decision", scope: "fleet:decisions", defaultAlias: "decisions_get", kind: "generic", params: ["id"], hasRepo: false },
  { tool: "fleet.decisions.record", label: "Record Fleet decision", scope: "fleet:decisions", defaultAlias: "decisions_record", kind: "generic", params: ["title", "decision", "rationale", "refs"], hasRepo: false },
  { tool: "fleet.feed.list", label: "List Fleet feed", scope: "fleet:feed", defaultAlias: "feed_list", kind: "generic", params: ["stream", "since", "limit"], hasRepo: false },
  { tool: "fleet.sessions.list", label: "List Fleet sessions", scope: "fleet:feed", defaultAlias: "sessions_list", kind: "generic", params: ["worker", "status", "limit"], hasRepo: false },
  { tool: "fleet.stamps.list", label: "List Fleet stamps", scope: "fleet:feed", defaultAlias: "stamps_list", kind: "generic", params: ["repo", "limit"], hasRepo: false },
  { tool: "fleet.github.labels.list", label: "List GitHub labels", scope: "fleet:github:admin", defaultAlias: "gh_labels_list", kind: "generic", params: ["repo", "page", "per_page"], hasRepo: true },
  { tool: "fleet.github.labels.set", label: "Set GitHub labels", scope: "fleet:github:admin", defaultAlias: "gh_labels_set", kind: "generic", params: ["repo", "number", "labels"], hasRepo: true },
  { tool: "fleet.github.releases.list", label: "List GitHub releases", scope: "fleet:github:admin", defaultAlias: "gh_releases_list", kind: "generic", params: ["repo", "page", "per_page"], hasRepo: true },
  { tool: "fleet.github.compare", label: "Compare commits", scope: "fleet:github:admin", defaultAlias: "gh_compare", kind: "generic", params: ["repo", "base", "head"], hasRepo: true },
  { tool: "fleet.github.tree", label: "List repo tree", scope: "fleet:github:admin", defaultAlias: "gh_tree", kind: "generic", params: ["repo", "ref", "path", "recursive"], hasRepo: true },
  { tool: "fleet.github.search", label: "Search GitHub", scope: "fleet:github:admin", defaultAlias: "gh_search", kind: "generic", params: ["repo", "kind", "query", "limit"], hasRepo: false },
  { tool: "fleet.github.workflow.runs", label: "List workflow runs", scope: "fleet:github:admin", defaultAlias: "gh_workflow_runs", kind: "generic", params: ["repo", "workflow_id", "branch", "status", "limit"], hasRepo: true },
  { tool: "fleet.github.workflow.rerun", label: "Rerun workflow", scope: "fleet:github:admin", defaultAlias: "gh_workflow_rerun", kind: "generic", params: ["repo", "run_id"], hasRepo: true },
  { tool: "fleet.github.workflow.cancel", label: "Cancel workflow", scope: "fleet:github:admin", defaultAlias: "gh_workflow_cancel", kind: "generic", params: ["repo", "run_id"], hasRepo: true },
  { tool: "fleet.github.rate_limit", label: "GitHub rate limit", scope: "fleet:github:admin", defaultAlias: "gh_rate_limit", kind: "generic", params: [], hasRepo: false },
  { tool: "git.replica.status", label: "Git replica status", scope: "git:replica:read", defaultAlias: "git_replica_status", kind: "generic", params: [], hasRepo: false },
  { tool: "git.replica.repos.list", label: "List mirrored repos", scope: "git:replica:read", defaultAlias: "git_replica_repos", kind: "generic", params: ["limit", "page"], hasRepo: false },
  { tool: "git.replica.refs.list", label: "List mirrored refs", scope: "git:replica:read", defaultAlias: "git_replica_refs", kind: "generic", params: ["repo", "prefix", "limit"], hasRepo: true },
  { tool: "git.replica.pulls.list", label: "List mirrored PRs", scope: "git:replica:read", defaultAlias: "git_replica_pulls", kind: "generic", params: ["repo", "state", "limit", "page"], hasRepo: true },
  { tool: "git.replica.pulls.get", label: "Get mirrored PR", scope: "git:replica:read", defaultAlias: "git_replica_pr_get", kind: "generic", params: ["repo", "number"], hasRepo: true },
  { tool: "git.replica.pulls.comments", label: "Mirrored PR comments", scope: "git:replica:read", defaultAlias: "git_replica_pr_comments", kind: "generic", params: ["repo", "number", "limit"], hasRepo: true },
  { tool: "git.replica.pulls.reviews", label: "Mirrored PR reviews", scope: "git:replica:read", defaultAlias: "git_replica_pr_reviews", kind: "generic", params: ["repo", "number", "limit"], hasRepo: true },
  { tool: "git.replica.pulls.checks", label: "Mirrored PR checks", scope: "git:replica:read", defaultAlias: "git_replica_pr_checks", kind: "generic", params: ["repo", "number", "limit"], hasRepo: true },
  { tool: "atlas.search", label: "Atlas Search", scope: "atlas:read", defaultAlias: "atlas_search", kind: "generic", params: ["query", "limit", "filters", "mode"], hasRepo: false },
  { tool: "atlas.cache.inspect", label: "Inspect Atlas cache", scope: "atlas:admin", defaultAlias: "atlas_cache_inspect", kind: "generic", params: ["key", "prefix", "limit"], hasRepo: false },
  { tool: "atlas.cache.purge", label: "Purge Atlas cache", scope: "atlas:admin", defaultAlias: "atlas_cache_purge", kind: "generic", params: ["key", "prefix"], hasRepo: false },
  { tool: "atlas.retained.list", label: "List retained Atlas items", scope: "atlas:admin", defaultAlias: "atlas_retained_list", kind: "generic", params: ["prefix", "limit"], hasRepo: false },
  { tool: "atlas.retained.get", label: "Get retained Atlas item", scope: "atlas:admin", defaultAlias: "atlas_retained_get", kind: "generic", params: ["id"], hasRepo: false },
  { tool: "cf.account.get", label: "CF account info", scope: "cf:read", defaultAlias: "cf_account_get", kind: "generic", params: ["account_id"], hasRepo: false },
  { tool: "cf.zones.list", label: "List CF zones", scope: "cf:read", defaultAlias: "cf_zones_list", kind: "generic", params: ["name", "status", "page", "per_page"], hasRepo: false },
  { tool: "cf.dns.list", label: "List CF DNS records", scope: "cf:read", defaultAlias: "cf_dns_list", kind: "generic", params: ["zone_id", "type", "name", "page", "per_page"], hasRepo: false },
  { tool: "cf.dns.upsert", label: "Upsert CF DNS record", scope: "cf:write", defaultAlias: "cf_dns_upsert", kind: "generic", params: ["zone_id", "record_id", "type", "name", "content", "ttl", "proxied"], hasRepo: false },
  { tool: "cf.workers.list", label: "List CF Workers", scope: "cf:read", defaultAlias: "cf_workers_list", kind: "generic", params: ["account_id"], hasRepo: false },
  { tool: "cf.workers.versions", label: "List Worker versions", scope: "cf:read", defaultAlias: "cf_workers_versions", kind: "generic", params: ["script_name", "limit"], hasRepo: false },
  { tool: "cf.workers.deployments", label: "List Worker deployments", scope: "cf:read", defaultAlias: "cf_workers_deployments", kind: "generic", params: ["script_name", "limit"], hasRepo: false },
  { tool: "cf.workers.deploy", label: "Deploy CF Worker", scope: "cf:write", defaultAlias: "cf_workers_deploy", kind: "generic", params: ["script_name", "version_id", "message"], hasRepo: false },
  { tool: "cf.kv.list", label: "List CF KV keys", scope: "cf:read", defaultAlias: "cf_kv_list", kind: "generic", params: ["namespace_id", "prefix", "limit"], hasRepo: false },
  { tool: "cf.kv.put", label: "Put CF KV value", scope: "cf:write", defaultAlias: "cf_kv_put", kind: "generic", params: ["namespace_id", "key", "value", "expiration_ttl"], hasRepo: false },
  { tool: "cf.d1.query", label: "Query CF D1", scope: "cf:write", defaultAlias: "cf_d1_query", kind: "generic", params: ["database_id", "sql", "params"], hasRepo: false },
  { tool: "cf.r2.list", label: "List CF R2 objects", scope: "cf:read", defaultAlias: "cf_r2_list", kind: "generic", params: ["bucket", "prefix", "limit"], hasRepo: false },
  { tool: "cf.queues.list", label: "List CF Queues", scope: "cf:read", defaultAlias: "cf_queues_list", kind: "generic", params: ["account_id"], hasRepo: false },
  { tool: "cf.routes.list", label: "List CF routes", scope: "cf:read", defaultAlias: "cf_routes_list", kind: "generic", params: ["zone_id"], hasRepo: false },
  { tool: "turso.orgs.list", label: "List Turso orgs", scope: "turso:read", defaultAlias: "turso_orgs_list", kind: "generic", params: [], hasRepo: false },
  { tool: "turso.dbs.list", label: "List Turso DBs", scope: "turso:read", defaultAlias: "turso_dbs_list", kind: "generic", params: ["org"], hasRepo: false },
  { tool: "turso.dbs.inspect", label: "Inspect Turso DB", scope: "turso:read", defaultAlias: "turso_dbs_inspect", kind: "generic", params: ["org", "database"], hasRepo: false },
  { tool: "turso.query", label: "Query Turso SQL", scope: "turso:read", defaultAlias: "turso_query", kind: "generic", params: ["database", "sql", "args"], hasRepo: false },
  { tool: "turso.exec", label: "Exec Turso write SQL", scope: "turso:write", defaultAlias: "turso_exec", kind: "generic", params: ["database", "sql", "args"], hasRepo: false },
  { tool: "turso.d1_gateway.query", label: "Query d1-gateway", scope: "turso:read", defaultAlias: "d1_gateway_query", kind: "generic", params: ["target", "sql", "params"], hasRepo: false },
];
const presets = {
  admin_full: {
    scopes: PRIVATE_SCOPES.map((s) => s.id),
    tools: Object.fromEntries(CATALOG_TOOLS.map((t) => [t.tool, { enabled: true, alias: t.defaultAlias }])),
  },
  catalog: { scopes: ["launchpad:catalog:read"], tools: { "launchpad.catalog.search": { enabled: true, alias: "catalog_search", limit: 5 } } },
  id_nav: { scopes: ["id:nav:read"], tools: { "id.nav": { enabled: true, alias: "id_nav" } } },
  id_launchpad: {
    scopes: ["launchpad:catalog:read", "launchpad:read", "launchpad:write", "id:nav:read", "id:read", "id:write"],
    tools: {
      "launchpad.catalog.search": { enabled: true, alias: "catalog_search", limit: 10 },
      "launchpad.profile.get": { enabled: true, alias: "lp_profile_get" },
      "launchpad.graph.get": { enabled: true, alias: "lp_graph_get" },
      "launchpad.store.list": { enabled: true, alias: "lp_store_list" },
      "launchpad.semantic.search": { enabled: true, alias: "lp_semantic_search" },
      "launchpad.realms.list": { enabled: true, alias: "lp_realms_list" },
      "launchpad.record.put": { enabled: true, alias: "lp_record_put" },
      "id.nav": { enabled: true, alias: "id_nav" },
      "id.whoami": { enabled: true, alias: "id_whoami" },
      "id.profile.get": { enabled: true, alias: "id_profile_get" },
      "id.graph.read": { enabled: true, alias: "id_graph_read" },
      "id.graph.write": { enabled: true, alias: "id_graph_write" },
    },
  },
  cloudflare: {
    scopes: ["cf:read", "cf:write"],
    tools: {
      "cf.account.get": { enabled: true, alias: "cf_account_get" },
      "cf.zones.list": { enabled: true, alias: "cf_zones_list" },
      "cf.dns.list": { enabled: true, alias: "cf_dns_list" },
      "cf.dns.upsert": { enabled: true, alias: "cf_dns_upsert" },
      "cf.workers.list": { enabled: true, alias: "cf_workers_list" },
      "cf.workers.versions": { enabled: true, alias: "cf_workers_versions" },
      "cf.workers.deployments": { enabled: true, alias: "cf_workers_deployments" },
      "cf.workers.deploy": { enabled: true, alias: "cf_workers_deploy" },
      "cf.kv.list": { enabled: true, alias: "cf_kv_list" },
      "cf.kv.put": { enabled: true, alias: "cf_kv_put" },
      "cf.d1.query": { enabled: true, alias: "cf_d1_query" },
      "cf.r2.list": { enabled: true, alias: "cf_r2_list" },
      "cf.queues.list": { enabled: true, alias: "cf_queues_list" },
      "cf.routes.list": { enabled: true, alias: "cf_routes_list" },
    },
  },
  turso: {
    scopes: ["turso:read", "turso:write"],
    tools: {
      "turso.orgs.list": { enabled: true, alias: "turso_orgs_list" },
      "turso.dbs.list": { enabled: true, alias: "turso_dbs_list" },
      "turso.dbs.inspect": { enabled: true, alias: "turso_dbs_inspect" },
      "turso.query": { enabled: true, alias: "turso_query" },
      "turso.exec": { enabled: true, alias: "turso_exec" },
      "turso.d1_gateway.query": { enabled: true, alias: "d1_gateway_query" },
    },
  },
  atlas: {
    scopes: ["atlas:read", "atlas:admin"],
    tools: {
      "atlas.search": { enabled: true, alias: "atlas_search" },
      "atlas.cache.inspect": { enabled: true, alias: "atlas_cache_inspect" },
      "atlas.cache.purge": { enabled: true, alias: "atlas_cache_purge" },
      "atlas.retained.list": { enabled: true, alias: "atlas_retained_list" },
      "atlas.retained.get": { enabled: true, alias: "atlas_retained_get" },
    },
  },
  git_replica: {
    scopes: ["git:replica:read"],
    tools: {
      "git.replica.status": { enabled: true, alias: "git_replica_status" },
      "git.replica.repos.list": { enabled: true, alias: "git_replica_repos" },
      "git.replica.refs.list": { enabled: true, alias: "git_replica_refs", repo: "developing-today/code" },
      "git.replica.pulls.list": { enabled: true, alias: "git_replica_pulls", repo: "developing-today/code" },
      "git.replica.pulls.get": { enabled: true, alias: "git_replica_pr_get", repo: "developing-today/code" },
      "git.replica.pulls.comments": { enabled: true, alias: "git_replica_pr_comments", repo: "developing-today/code" },
      "git.replica.pulls.reviews": { enabled: true, alias: "git_replica_pr_reviews", repo: "developing-today/code" },
      "git.replica.pulls.checks": { enabled: true, alias: "git_replica_pr_checks", repo: "developing-today/code" },
    },
  },
  bridge: { scopes: ["mcpx"], tools: { "mcpx.bridge": { enabled: true, alias: "mcpx_bridge" } } },
  branches: { scopes: ["fleet:read"], tools: { "fleet.repo.branches.list": { enabled: true, alias: "code_branches", repo: "developing-today/code", limit: 20 } } },
  pulls: { scopes: ["fleet:read"], tools: { "fleet.repo.pulls.list": { enabled: true, alias: "code_pulls", repo: "developing-today/code", states: ["open", "closed"], limit: 20 } } },
  repo_read: {
    scopes: ["fleet:read"],
    tools: {
      "fleet.repo.branches.list": { enabled: true, alias: "code_branches", repo: "developing-today/code", limit: 20 },
      "fleet.repo.pulls.list": { enabled: true, alias: "code_pulls", repo: "developing-today/code", states: ["open", "closed"], limit: 20 },
      "fleet.repo.issues.list": { enabled: true, alias: "code_issues", repo: "developing-today/code" },
      "fleet.repo.file.get": { enabled: true, alias: "file_get", repo: "developing-today/code" },
    },
  },
  pr_write: {
    scopes: ["fleet:read", "fleet:issue:write", "fleet:pr:write", "fleet:pr:merge"],
    tools: {
      "fleet.repo.pulls.get": { enabled: true, alias: "pr_get", repo: "developing-today/code" },
      "fleet.repo.branch.create": { enabled: true, alias: "branch_create", repo: "developing-today/code" },
      "fleet.repo.file.put": { enabled: true, alias: "file_put", repo: "developing-today/code" },
      "fleet.issue.create": { enabled: true, alias: "issue_create", repo: "developing-today/code" },
      "fleet.issue.comment": { enabled: true, alias: "issue_comment", repo: "developing-today/code" },
      "fleet.pr.create": { enabled: true, alias: "pr_create", repo: "developing-today/code" },
      "fleet.pr.update": { enabled: true, alias: "pr_update", repo: "developing-today/code" },
      "fleet.pr.comment": { enabled: true, alias: "pr_comment", repo: "developing-today/code" },
      "fleet.pr.review": { enabled: true, alias: "pr_review", repo: "developing-today/code" },
      "fleet.pr.merge": { enabled: true, alias: "pr_merge", repo: "developing-today/code" },
    },
  },
  queue_test: {
    scopes: ["fleet:queue", "fleet:test"],
    tools: {
      "fleet.queue.enqueue": { enabled: true, alias: "queue_enqueue", repo: "developing-today/code" },
      "fleet.queue.status": { enabled: true, alias: "queue_status" },
      "fleet.queue.readback": { enabled: true, alias: "queue_readback" },
      "fleet.test.dispatch": { enabled: true, alias: "test_dispatch", repo: "developing-today/code" },
      "fleet.test.status": { enabled: true, alias: "test_status", repo: "developing-today/code" },
      "fleet.test.logs": { enabled: true, alias: "test_logs", repo: "developing-today/code" },
    },
  },
};

let editing = null, auditId = null, auditBefore = null, cursor = null, busy = false;
let policyCustomScopes = [];
let bootCustomScopes = [];
let toolControls = {};
let rawDirty = false;

const date = seconds => new Date(seconds * 1000).toLocaleString();
const notice = text => { el("status").textContent = text; };
const make = (tag, text, cls) => {
  const n = document.createElement(tag);
  if (text !== undefined && text !== null) n.textContent = String(text);
  if (cls) n.className = cls;
  return n;
};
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
function cell(row, text) { const node = document.createElement("td"); if (text !== undefined) node.textContent = text; row.append(node); return node; }
function button(label, act, cls) {
  const node = document.createElement("button"); node.type = "button"; node.textContent = label;
  if (cls) node.className = cls;
  node.addEventListener("click", () => run(act)); return node;
}
async function run(action) {
  if (busy) return;
  busy = true;
  try { await action(); } catch (err) { notice(err instanceof Error ? err.message : "The operation did not finish."); }
  finally { busy = false; }
}

function buildScopeCards(containerId, items, prefix, onChange) {
  const box = el(containerId);
  box.replaceChildren();
  for (const s of items) {
    const label = make("label", null, "check-card");
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.value = s.id;
    cb.id = prefix + "-" + s.id.replace(/[^a-z0-9]/gi, "_");
    cb.addEventListener("change", onChange);
    const info = make("span");
    info.append(make("span", s.id, "check-title"), make("span", s.desc, "check-desc"));
    label.append(cb, info);
    box.append(label);
  }
}

function renderCustomPills(containerId, list, onRemove) {
  const box = el(containerId);
  box.replaceChildren();
  for (const scope of list) {
    const pill = make("span", null, "badge");
    pill.append(make("span", scope));
    const rm = document.createElement("button");
    rm.type = "button";
    rm.setAttribute("aria-label", "Remove " + scope);
    rm.textContent = "×";
    rm.addEventListener("click", () => onRemove(scope));
    pill.append(rm);
    box.append(pill);
  }
}

function getCheckedScopes(containerId) {
  return Array.from(el(containerId).querySelectorAll("input[type=checkbox]:checked")).map(cb => cb.value);
}
function setCheckedScopes(containerId, knownList, selected) {
  const known = new Set(knownList.map(x => x.id));
  const wanted = new Set(selected);
  for (const cb of el(containerId).querySelectorAll("input[type=checkbox]")) {
    cb.checked = wanted.has(cb.value);
  }
  return selected.filter(s => !known.has(s));
}

function buildToolCards() {
  const box = el("tool-builder");
  box.replaceChildren();
  toolControls = {};
  for (const def of CATALOG_TOOLS) {
    const card = make("div", null, "tool-card");
    const head = make("label", null, "row");
    head.style.cursor = "pointer";
    const cb = document.createElement("input");
    cb.type = "checkbox";
    cb.addEventListener("change", () => {
      fields.hidden = !cb.checked;
      if (cb.checked) {
        const scb = el("policy-scope-list").querySelector('input[value="' + def.scope + '"]');
        if (scb) scb.checked = true;
      }
      rawDirty = false;
      syncPolicyFromBuilder();
    });
    const titleWrap = make("span");
    titleWrap.append(make("strong", def.label + " "), make("code", def.tool, "quiet"), make("span", "  (" + def.scope + ")", "quiet"));
    head.append(cb, titleWrap);

    const fields = make("div", null, "tool-fields grid");
    fields.hidden = true;
    const aliasInput = document.createElement("input");
    aliasInput.value = def.defaultAlias;
    aliasInput.placeholder = def.defaultAlias;
    aliasInput.addEventListener("input", () => { rawDirty = false; syncPolicyFromBuilder(); });
    const aliasWrap = make("div");
    aliasWrap.append(make("label", "Tool alias name"), aliasInput);
    fields.append(aliasWrap);

    const ctrl = { cb, fields, aliasInput };

    if (def.kind === "branches" || def.kind === "pulls" || def.hasRepo) {
      const repoInput = document.createElement("input");
      repoInput.value = "developing-today/code";
      repoInput.placeholder = "owner/repo";
      repoInput.addEventListener("input", () => { rawDirty = false; syncPolicyFromBuilder(); });
      const repoWrap = make("div");
      repoWrap.append(make("label", def.kind === "generic" ? "Fixed repository (owner/repo, blank = caller)" : "Fixed repository (owner/repo)"), repoInput);
      fields.append(repoWrap);
      ctrl.repoInput = repoInput;
    }
    if (def.kind === "pulls") {
      const stateSelect = document.createElement("select");
      for (const [val, text] of [["open,closed", "Open or closed"], ["open", "Open only"], ["closed", "Closed only"]]) {
        const opt = make("option", text);
        opt.value = val;
        stateSelect.append(opt);
      }
      stateSelect.addEventListener("change", () => { rawDirty = false; syncPolicyFromBuilder(); });
      const stateWrap = make("div");
      stateWrap.append(make("label", "Allowed PR states"), stateSelect);
      fields.append(stateWrap);
      ctrl.stateSelect = stateSelect;
    }
    if (def.kind !== "generic" || (def.params && def.params.includes("limit"))) {
      const limitInput = document.createElement("input");
      limitInput.type = "number";
      limitInput.min = "1";
      limitInput.max = "100";
      limitInput.value = def.kind === "catalog" ? "5" : "20";
      limitInput.addEventListener("input", () => { rawDirty = false; syncPolicyFromBuilder(); });
      const limitWrap = make("div");
      limitWrap.append(make("label", "Default result limit"), limitInput);
      fields.append(limitWrap);
      ctrl.limitInput = limitInput;
    }

    toolControls[def.tool] = ctrl;
    card.append(head, fields);
    box.append(card);
  }
}

function buildAliasesFromControls() {
  const out = [];
  for (const def of CATALOG_TOOLS) {
    const ctrl = toolControls[def.tool];
    if (!ctrl || !ctrl.cb.checked) continue;
    const aliasName = ctrl.aliasInput.value.trim() || def.defaultAlias;
    const limit = ctrl.limitInput ? Math.max(1, Math.min(100, Number(ctrl.limitInput.value) || (def.kind === "catalog" ? 5 : 20))) : 20;
    if (def.kind === "catalog") {
      out.push({ name: aliasName, tool: def.tool, params: { query: { kind: "forward" }, limit: { kind: "default", value: limit } } });
    } else if (def.kind === "branches") {
      const repo = ctrl.repoInput.value.trim();
      out.push({ name: aliasName, tool: def.tool, params: { repo: { kind: "fixed", value: repo }, limit: { kind: "default", value: limit } } });
    } else if (def.kind === "pulls") {
      const repo = ctrl.repoInput.value.trim();
      const states = (ctrl.stateSelect.value || "open,closed").split(",").filter(Boolean);
      out.push({ name: aliasName, tool: def.tool, params: { repo: { kind: "fixed", value: repo }, state: { kind: "one_of", values: states }, limit: { kind: "default", value: limit } } });
    } else {
      const params = {};
      for (const p of def.params || []) {
        if (p === "repo" && ctrl.repoInput && ctrl.repoInput.value.trim()) {
          params[p] = { kind: "fixed", value: ctrl.repoInput.value.trim() };
        } else if (p === "limit" && ctrl.limitInput) {
          params[p] = { kind: "default", value: limit };
        } else {
          params[p] = { kind: "forward" };
        }
      }
      out.push({ name: aliasName, tool: def.tool, params });
    }
  }
  return out;
}

function syncPolicyFromBuilder() {
  const allScopes = Array.from(new Set([...getCheckedScopes("policy-scope-list"), ...policyCustomScopes]));
  el("scopes").value = allScopes.join(", ");
  if (!rawDirty) {
    el("aliases").value = JSON.stringify(buildAliasesFromControls(), null, 2);
  }
  renderCustomPills("policy-custom-pills", policyCustomScopes, scope => {
    policyCustomScopes = policyCustomScopes.filter(x => x !== scope);
    syncPolicyFromBuilder();
  });
  updatePolicyReview();
}

function summarizeAlias(alias) {
  const parts = [];
  const params = alias.params || {};
  for (const [k, rule] of Object.entries(params)) {
    if (!rule || typeof rule !== "object") continue;
    if (rule.kind === "fixed") parts.push(k + "=" + rule.value);
    else if (rule.kind === "default") parts.push(k + " default " + rule.value);
    else if (rule.kind === "one_of") parts.push(k + " in [" + (rule.values || []).join("|") + "]");
    else if (rule.kind === "forward") parts.push(k + " (caller)");
  }
  return alias.name + " -> " + alias.tool + (parts.length ? " (" + parts.join(", ") + ")" : "");
}

function updatePolicyReview() {
  const review = el("policy-review");
  const scopes = el("scopes").value.split(",").map(x => x.trim()).filter(Boolean);
  let aliases = [];
  let jsonErr = null;
  try {
    aliases = JSON.parse(el("aliases").value || "[]");
    if (!Array.isArray(aliases)) jsonErr = "Tool policy JSON must be an array.";
  } catch {
    jsonErr = "Tool policy JSON is invalid.";
  }
  if (jsonErr) {
    review.textContent = jsonErr;
    return;
  }
  if (!scopes.length && !aliases.length) {
    review.textContent = "Select at least one scope and tool above to preview this client's access.";
    return;
  }
  const bits = [];
  bits.push("Scopes: " + (scopes.length ? scopes.join(", ") : "none"));
  bits.push("Tools (" + aliases.length + "): " + (aliases.length ? aliases.map(summarizeAlias).join("; ") : "none"));
  review.textContent = bits.join(" · ");
}

function syncBootstrapFromBuilder() {
  const selected = Array.from(new Set([...getCheckedScopes("boot-scope-list"), ...bootCustomScopes]));
  el("boot-scope").value = selected.join(" ");
  renderCustomPills("boot-custom-pills", bootCustomScopes, scope => {
    bootCustomScopes = bootCustomScopes.filter(x => x !== scope);
    syncBootstrapFromBuilder();
  });
}

function applyBuilderFromAliases(aliases) {
  let hasCustom = false;
  for (const def of CATALOG_TOOLS) {
    const ctrl = toolControls[def.tool];
    ctrl.cb.checked = false;
    ctrl.fields.hidden = true;
  }
  for (const a of aliases) {
    const ctrl = toolControls[a.tool];
    if (!ctrl || ctrl.cb.checked) { hasCustom = true; continue; }
    ctrl.cb.checked = true;
    ctrl.fields.hidden = false;
    ctrl.aliasInput.value = a.name || "";
    const p = a.params || {};
    if (ctrl.repoInput && p.repo && p.repo.kind === "fixed") ctrl.repoInput.value = String(p.repo.value || "");
    if (ctrl.limitInput && p.limit && p.limit.kind === "default") ctrl.limitInput.value = String(p.limit.value || "");
    if (ctrl.stateSelect && p.state && p.state.kind === "one_of" && Array.isArray(p.state.values)) {
      const joined = p.state.values.slice().sort().join(",");
      ctrl.stateSelect.value = joined === "closed,open" ? "open,closed" : (p.state.values.join(",") || "open,closed");
    }
  }
  return hasCustom;
}

async function renewClient(client) {
  const raw = prompt("Extend expiry from now by how many days (1–365)? Existing credentials keep working without changes.", "30");
  if (raw === null) return;
  const days = Number(raw.trim());
  if (!Number.isInteger(days) || days < 1 || days > 365) {
    notice("Enter a whole number of days from 1 to 365.");
    return;
  }
  if (days > 30 && !confirm("Warning: renewing for " + days + " days (>30 days) increases exposure if a secret leaks. Continue without rotating the secret?")) return;
  const renewed = await request("/" + client.clientId + "/renew", "POST", { revision: client.revision, ttlSeconds: days * 86400 });
  el("client-review").hidden = true;
  await clients();
  notice("Client renewed until " + date(renewed.client.expiresAt) + ". Existing connections keep working.");
}

function showReview(client) {
  const box = el("review-body");
  box.replaceChildren();
  const now = Date.now() / 1000;
  const st = client.revokedAt !== null ? "Revoked" : client.expiresAt <= now ? "Expired" : "Active";
  const meta = make("p");
  meta.append(
    make("strong", client.policy.name + " "),
    make("code", client.clientId),
    make("span", " · " + st + " · rev " + client.revision + " · expires " + date(client.expiresAt), "quiet"),
  );
  box.append(meta);
  if (client.identity && client.identity.id_graph_id) {
    const idMeta = make("p", null, "quiet");
    idMeta.append(make("span", "ID Graph ID: "), make("code", client.identity.id_graph_id));
    box.append(idMeta);
  }
  const scopeWrap = make("div", null, "badges");
  for (const s of client.policy.scopes) scopeWrap.append(make("span", s, "badge"));
  box.append(make("p", "Scopes:", "quiet"), scopeWrap);
  box.append(make("p", "Allowed tools:", "quiet"));
  const ul = make("ul");
  for (const a of client.policy.aliases) ul.append(make("li", summarizeAlias(a)));
  box.append(ul);
  const curl = "curl -sS -X POST https://mcpx.security.cab/token \\\\\\n  -H \\"Content-Type: application/x-www-form-urlencoded\\" \\\\\\n  -d \\"grant_type=client_credentials&client_id=" + client.clientId + "&client_secret=<CLIENT_SECRET>&resource=https://mcpx.security.cab/mcp\\"";
  box.append(make("p", "Token exchange command:", "quiet"), make("pre", curl));
  const acts = make("div", null, "row");
  if (client.revokedAt === null) {
    acts.append(button("Renew (keep secret)", () => renewClient(client), "primary"));
  }
  if (client.revokedAt === null && client.expiresAt > now) {
    acts.append(button("Edit this client", async () => { edit(client); el("client-editor").scrollIntoView({ behavior: "smooth" }); el("name").focus(); }));
    acts.append(button("Rotate secret", async () => {
      if (!confirm("Rotate this client? Its existing secret and grants stop working.")) return;
      hideSecret();
      const changed = await request("/" + client.clientId + "/rotate", "POST", { revision: client.revision });
      showSecret(changed);
      el("client-review").hidden = true;
      await clients();
    }));
  }
  acts.append(button("View activity", async () => { auditId = client.clientId; await audit(); }));
  box.append(acts);
  el("client-review").hidden = false;
  el("client-review").scrollIntoView({ behavior: "smooth" });
}

function edit(client) {
  editing = client;
  rawDirty = false;
  el("form-title").textContent = client ? "Update client policy" : "Create a client";
  el("save").textContent = client ? "Save & invalidate old grants" : "Create client";
  const banner = el("edit-banner");
  if (client) {
    banner.textContent = "Editing " + client.policy.name + " (" + client.clientId + ", rev " + client.revision + ") — saving invalidates existing tokens for this client.";
    banner.hidden = false;
  } else {
    banner.hidden = true;
    banner.textContent = "";
  }
  el("name").value = client ? client.policy.name : "";
  const selectedScopes = client ? client.policy.scopes : [];
  policyCustomScopes = setCheckedScopes("policy-scope-list", PRIVATE_SCOPES, selectedScopes);
  const aliases = client ? client.policy.aliases : [];
  const hasCustom = applyBuilderFromAliases(aliases);
  el("scopes").value = selectedScopes.join(", ");
  el("aliases").value = JSON.stringify(aliases, null, 2);
  if (hasCustom) {
    rawDirty = true;
    el("advanced-policy").open = true;
  }
  renderCustomPills("policy-custom-pills", policyCustomScopes, scope => {
    policyCustomScopes = policyCustomScopes.filter(x => x !== scope);
    syncPolicyFromBuilder();
  });
  updatePolicyReview();
  el("expiry").hidden = el("expiry-label").hidden = !!client;
  el("expiry").disabled = !!client;
  el("expiry-warn").hidden = !!client || Number(el("expiry").value) <= 30;
  el("preset").value = "";
}

async function clients(next = false) {
  const data = await request(next && cursor ? "?after=" + encodeURIComponent(cursor) : "");
  if (!next) el("clients").replaceChildren();
  const now = Date.now() / 1000;
  if (!next && (!data.clients || !data.clients.length)) {
    const empty = document.createElement("tr");
    const td = cell(empty, "No private clients yet. Use the form below to create one.");
    td.colSpan = 6;
    el("clients").append(empty);
  }
  for (const c of data.clients) {
    const row = document.createElement("tr");
    const nameCell = cell(row, c.policy.name);
    const id = make("code", c.clientId, "quiet");
    nameCell.append(document.createElement("br"), id);
    if (c.identity && c.identity.id_graph_id) {
      nameCell.append(document.createElement("br"), make("span", "ID: " + c.identity.id_graph_id, "quiet"));
    }

    const statusTd = cell(row);
    const label = c.revokedAt !== null ? "Revoked" : c.expiresAt <= now ? "Expired" : "Active";
    const cls = c.revokedAt !== null ? "status-revoked" : c.expiresAt <= now ? "status-expired" : "status-active";
    statusTd.append(make("span", label, "status-pill " + cls), make("div", "rev " + c.revision, "quiet"));

    const scopeTd = cell(row);
    const scopeWrap = make("div", null, "badges");
    for (const s of c.policy.scopes) scopeWrap.append(make("span", s, "badge"));
    scopeTd.append(scopeWrap);

    const toolsTd = cell(row);
    const toolWrap = make("div", null, "stack");
    for (const a of c.policy.aliases) toolWrap.append(make("span", a.name + " -> " + a.tool, "quiet"));
    toolsTd.append(toolWrap);

    cell(row, date(c.expiresAt));
    const acts = cell(row);
    acts.append(button("Inspect", async () => { showReview(c); }));
    acts.append(button("Activity", async () => { auditId = c.clientId; await audit(); }));
    if (c.revokedAt === null) {
      acts.append(button("Renew", () => renewClient(c)));
    }
    if (c.revokedAt === null && c.expiresAt > now) {
      acts.append(button("Edit", async () => { edit(c); el("client-editor").scrollIntoView({ behavior: "smooth" }); el("name").focus(); }));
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
    }, "danger"));
    el("clients").append(row);
  }
  cursor = data.next; el("next").hidden = !cursor;
}
async function audit(next = false) {
  if (!auditId) return;
  const data = await request("/" + auditId + "/audit" + (next && auditBefore ? "?before=" + auditBefore : ""));
  if (!next) el("audit").replaceChildren();
  el("audit-client").textContent = "Showing activity for " + auditId;
  for (const entry of data.rows) {
    const row = document.createElement("tr");
    for (const value of [date(entry.at),entry.kind,entry.revision,entry.alias ?? "—",entry.outcome ?? "—"]) cell(row,value);
    el("audit").append(row);
  }
  auditBefore = data.next; el("more-audit").hidden = !auditBefore;
}

buildScopeCards("policy-scope-list", PRIVATE_SCOPES, "ps", (event) => {
  const cb = event && event.target;
  if (cb && typeof cb.value === "string") {
    const matching = CATALOG_TOOLS.filter(t => t.scope === cb.value);
    if (cb.checked) {
      const anyChecked = matching.some(t => toolControls[t.tool] && toolControls[t.tool].cb.checked);
      if (!anyChecked) {
        for (const t of matching) {
          const ctrl = toolControls[t.tool];
          if (ctrl) { ctrl.cb.checked = true; ctrl.fields.hidden = false; }
        }
      }
    } else {
      for (const t of matching) {
        const ctrl = toolControls[t.tool];
        if (ctrl) { ctrl.cb.checked = false; ctrl.fields.hidden = true; }
      }
    }
    rawDirty = false;
  }
  syncPolicyFromBuilder();
});
buildScopeCards("boot-scope-list", ALL_MCPX_SCOPES, "bs", () => syncBootstrapFromBuilder());
buildToolCards();

el("policy-add-scope").addEventListener("click", () => {
  const val = el("policy-custom-scope").value.trim();
  if (!val) return;
  const cb = el("policy-scope-list").querySelector('input[value="' + val.replace(/"/g, "") + '"]');
  if (cb) cb.checked = true;
  else if (!policyCustomScopes.includes(val)) policyCustomScopes.push(val);
  el("policy-custom-scope").value = "";
  syncPolicyFromBuilder();
});
el("boot-add-scope").addEventListener("click", () => {
  const val = el("boot-custom-scope").value.trim();
  if (!val) return;
  const cb = el("boot-scope-list").querySelector('input[value="' + val.replace(/"/g, "") + '"]');
  if (cb) cb.checked = true;
  else if (!bootCustomScopes.includes(val)) bootCustomScopes.push(val);
  el("boot-custom-scope").value = "";
  syncBootstrapFromBuilder();
});
el("scopes").addEventListener("input", () => {
  const parts = el("scopes").value.split(",").map(x => x.trim()).filter(Boolean);
  policyCustomScopes = setCheckedScopes("policy-scope-list", PRIVATE_SCOPES, parts);
  renderCustomPills("policy-custom-pills", policyCustomScopes, scope => {
    policyCustomScopes = policyCustomScopes.filter(x => x !== scope);
    syncPolicyFromBuilder();
  });
  updatePolicyReview();
});
el("aliases").addEventListener("input", () => { rawDirty = true; updatePolicyReview(); });
el("boot-scope").addEventListener("input", () => {
  const parts = el("boot-scope").value.split(/\\s+/).map(x => x.trim()).filter(Boolean);
  bootCustomScopes = setCheckedScopes("boot-scope-list", ALL_MCPX_SCOPES, parts);
  renderCustomPills("boot-custom-pills", bootCustomScopes, scope => {
    bootCustomScopes = bootCustomScopes.filter(x => x !== scope);
    syncBootstrapFromBuilder();
  });
});
for (const btn of document.querySelectorAll("[data-boot-preset]")) {
  btn.addEventListener("click", () => {
    const wanted = BOOT_PRESETS[btn.getAttribute("data-boot-preset")] || [];
    bootCustomScopes = setCheckedScopes("boot-scope-list", ALL_MCPX_SCOPES, wanted);
    syncBootstrapFromBuilder();
  });
}
for (const btn of document.querySelectorAll("[data-add-repo]")) {
  btn.addEventListener("click", () => {
    const repo = btn.getAttribute("data-add-repo");
    const cur = el("boot-repos").value.split(",").map(x => x.trim()).filter(Boolean);
    if (repo && !cur.includes(repo)) cur.push(repo);
    el("boot-repos").value = cur.join(", ");
  });
}

el("review-close").addEventListener("click", () => { el("client-review").hidden = true; });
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
  rawDirty = false;
  policyCustomScopes = setCheckedScopes("policy-scope-list", PRIVATE_SCOPES, preset.scopes);
  for (const def of CATALOG_TOOLS) {
    const ctrl = toolControls[def.tool];
    const cfg = preset.tools[def.tool];
    ctrl.cb.checked = !!cfg;
    ctrl.fields.hidden = !cfg;
    if (cfg) {
      if (cfg.alias) ctrl.aliasInput.value = cfg.alias;
      if (ctrl.repoInput && cfg.repo) ctrl.repoInput.value = cfg.repo;
      if (ctrl.limitInput && cfg.limit) ctrl.limitInput.value = String(cfg.limit);
      if (ctrl.stateSelect && cfg.states) ctrl.stateSelect.value = cfg.states.join(",");
    }
  }
  syncPolicyFromBuilder();
});
el("bootstrap-form").addEventListener("submit", event => {
  event.preventDefault();
  void run(async () => {
    hideSecret();
    const payload = { seat: el("boot-seat").value.trim(), ttl_seconds: Number(el("boot-ttl").value) };
    const scope = el("boot-scope").value.trim();
    if (scope) {
      payload.scope = scope;
      const scopeList = scope.split(/\\s+/).filter(Boolean);
      const caps = [];
      if (scopeList.some(s => s.startsWith("fleet:"))) caps.push("fleet.*");
      if (scopeList.includes("git:replica:read")) caps.push("git.replica.*");
      if (scopeList.some(s => s.startsWith("atlas:"))) caps.push("atlas.*");
      if (scopeList.some(s => s.startsWith("cf:"))) caps.push("cf.*");
      if (scopeList.some(s => s.startsWith("turso:"))) caps.push("turso.*");
      if (scopeList.some(s => s.startsWith("launchpad:"))) caps.push("launchpad.*");
      else if (scopeList.includes("launchpad:catalog:read")) caps.push("launchpad.catalog.search");
      if (scopeList.some(s => s.startsWith("id:"))) caps.push("id.*");
      else if (scopeList.includes("id:nav:read")) caps.push("id.nav");
      if (scopeList.includes("mcpx")) caps.push("mcpx:bridge:*");
      if (caps.length) payload.capabilities = caps;
    }
    const repos = el("boot-repos").value.split(",").map(x => x.trim()).filter(Boolean);
    if (repos.length) payload.repos = repos;
    const minted = await request("", "POST", payload, bootApi);
    showBootstrapSecret(minted);
    notice("Bootstrap code minted.");
  });
});
el("expiry").addEventListener("input", () => {
  el("expiry-warn").hidden = Number(el("expiry").value) <= 30;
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
      const days = Number(el("expiry").value);
      if (days > 30 && !confirm("Warning: creating a client with a " + days + "-day lifetime (>30 days) increases exposure if the secret leaks. Continue?")) return;
      const created = await request("","POST",{policy,ttlSeconds:days*86400});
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
    const row = document.createElement("tr");
    const td = cell(row, "No agent logins yet.");
    td.colSpan = 7;
    el("agent-logins").append(row);
  }
  for (const c of data.credentials) {
    const row = document.createElement("tr");
    const tenant = cell(row, c.tenantId);
    const id = make("code", c.jti, "quiet"); tenant.append(document.createElement("br"), id);
    cell(row, c.audience);
    cell(row, c.status === "active" ? "Active" : c.status === "expired" ? "Expired" : "Revoked");
    cell(row, date(c.issuedAt));
    cell(row, date(c.expiresAt));
    cell(row, c.accountId);
    const acts = cell(row);
    if (c.status === "active") acts.append(button("Revoke", async () => {
      if (!confirm("Revoke this agent login? The agent stops being able to sign in right away.")) return;
      hideSecret();
      await agentRequest("/" + encodeURIComponent(c.jti), "DELETE");
      notice("Agent login revoked.");
      await agentLogins(); await agentAudit();
    }, "danger"));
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
async function oidcGrants() {
  const statusEl = el("oidc-status");
  try {
    const res = await fetch("/api/mcpx/oidc/grants", { cache: "no-store", credentials: "same-origin" });
    if (res.status === 503) {
      statusEl.textContent = "OIDC grant admin is not configured yet (waiting for FLEET_SECRETS_DOOR_TOKEN).";
      el("oidc-dynamic-rows").replaceChildren();
      el("oidc-static-rows").replaceChildren();
      return;
    }
    if (!res.ok) {
      statusEl.textContent = "Could not load OIDC grants (" + res.status + ").";
      return;
    }
    const data = await res.json();
    const dynBody = el("oidc-dynamic-rows");
    dynBody.replaceChildren();
    const dynList = Array.isArray(data.dynamic) ? data.dynamic : [];
    if (!dynList.length) {
      const tr = document.createElement("tr");
      const td = cell(tr, "No dynamic OIDC grants yet. Use the form below to add one.");
      td.colSpan = 9;
      dynBody.append(tr);
    }
    for (const g of dynList) {
      const tr = document.createElement("tr");
      cell(tr, g.id);
      cell(tr, g.repo);
      cell(tr, g.workflow);
      cell(tr, g.ref);
      cell(tr, (g.events || []).join(", "));
      cell(tr, g.mode);
      cell(tr, (g.names || []).join(", "));
      cell(tr, (g.tools || []).join(", ") || "—");
      const act = cell(tr);
      act.append(
        button("Edit", async () => {
          el("oidc-id").value = g.id || "";
          el("oidc-repo").value = g.repo || "";
          el("oidc-workflow").value = g.workflow || "*";
          el("oidc-ref").value = g.ref || "refs/heads/main";
          el("oidc-events").value = (g.events || []).join(", ");
          el("oidc-mode").value = g.mode === "write" ? "write" : "read";
          el("oidc-names").value = (g.names || []).join(", ");
          el("oidc-tools").value = (g.tools || []).join(", ");
          el("oidc-desc").value = g.description || "";
          statusEl.textContent = "Loaded grant " + g.id + " into the form below.";
          el("oidc-id").focus();
        }),
      );
      act.append(button("Delete", async () => {
        if (!confirm("Delete dynamic OIDC grant " + g.id + "?")) return;
        const dr = await fetch("/api/mcpx/oidc/grants?id=" + encodeURIComponent(g.id), {
          method: "DELETE",
          cache: "no-store",
          credentials: "same-origin",
          headers: { "x-pm-mcpx-admin": "1" },
        });
        if (!dr.ok) throw new Error("Failed to delete OIDC grant (" + dr.status + ").");
        statusEl.textContent = "Deleted grant " + g.id + ".";
        await oidcGrants();
      }, "danger"));
      dynBody.append(tr);
    }
    const staticBody = el("oidc-static-rows");
    staticBody.replaceChildren();
    for (const g of (data.static_read || [])) {
      const tr = document.createElement("tr");
      cell(tr, g.repo); cell(tr, g.workflow); cell(tr, "read"); cell(tr, (g.events || []).join(", ")); cell(tr, (g.names || []).join(", "));
      staticBody.append(tr);
    }
    for (const g of (data.static_write || [])) {
      const tr = document.createElement("tr");
      cell(tr, g.repo); cell(tr, g.workflow); cell(tr, "write"); cell(tr, (g.events || []).join(", ")); cell(tr, (g.names || []).join(", "));
      staticBody.append(tr);
    }
    statusEl.textContent = dynList.length + " dynamic grant(s) loaded.";
  } catch {
    statusEl.textContent = "OIDC grant admin is temporarily unavailable.";
  }
}
el("oidc-reload").addEventListener("click", () => run(() => oidcGrants()));
el("oidc-form").addEventListener("submit", event => {
  event.preventDefault();
  void run(async () => {
    const split = v => v.split(",").map(x => x.trim()).filter(Boolean);
    const payload = {
      id: el("oidc-id").value.trim(),
      repo: el("oidc-repo").value.trim(),
      workflow: el("oidc-workflow").value.trim(),
      ref: el("oidc-ref").value.trim(),
      events: split(el("oidc-events").value),
      mode: el("oidc-mode").value,
      names: split(el("oidc-names").value),
    };
    const tools = split(el("oidc-tools").value);
    if (tools.length) payload.tools = tools;
    const desc = el("oidc-desc").value.trim();
    if (desc) payload.description = desc;
    const res = await fetch("/api/mcpx/oidc/grants", {
      method: "PUT",
      cache: "no-store",
      credentials: "same-origin",
      headers: { "content-type": "application/json", "x-pm-mcpx-admin": "1" },
      body: JSON.stringify(payload),
    });
    if (!res.ok) throw new Error("Failed to save OIDC grant (" + res.status + ").");
    el("oidc-status").textContent = "Saved dynamic OIDC grant " + payload.id + ".";
    await oidcGrants();
  });
});
void run(async () => { await clients(); await oidcGrants(); await agentLogins(); await agentAudit(); });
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
