# Per-worker custom domains on developing.today.
#
# Staged by the 2026-12-24 cutover plan (doc/2026-12-24T13-11-36Z_
# plan_cloudflare-cutover-developing-today/) and landed in the flip
# PR. DO NOT APPLY before both zones are ACTIVE on Cloudflare:
# Workers custom domains can only attach to an active zone, so this
# file is applied in the post-flip step of the runbook, after the
# activation gate (infra/dns-cutover/cloudflare-gate) passes.
#
# Every domain here is additive: the worker keeps answering on its
# developing-today.workers.dev address and on any security.cab custom
# domain it already has. Nothing is renamed or moved.
#
# DEPENDENCY: the developing.today redirect ruleset must stop matching
# these hostnames or the 307 catch-all fires before the request reaches
# the worker. The same flip PR replaces the expression of the single
# rule in cloudflare_ruleset.today_redirects (developing_today.tf) with
# the carve-out expression in amendments.md in the plan record.
#
# Workers intentionally NOT given a developing.today name (see the plan
# for the full 37-worker disposition table): the security.cab incumbents
# (pm-console-edge, message-bridge, mcpx, desktop-commander,
# fleet-git-rehost, mail, fleet-gh-cache), ledger-svc (service bindings
# only, no HTTP address), cold-store-reaper and queue-transport-alert
# (no public HTTP role), webhook-gateway-sink (interim sink),
# cf-container-hello (test), message-bridge-cf11-drill-20261125-a1
# (drill leftover), private-laptop-bridge-smoke (smoke test).

# The hostname label and the Worker service name are the same string
# for every entry, so the set carries both. The list is a literal
# toset() — the same shape as the placeholder records in
# developing_today_com.tf — because infra/cloudflare's
# import_inventory.py (run by the tofu-cloudflare workflow's contract
# tests) does not resolve a for_each that references a local.
resource "cloudflare_workers_custom_domain" "developing_today" {
  for_each = toset([
    "agent-inbox",
    "atlas-search",
    "bedside-and-away-backend",
    "cold-store-rehydrator",
    "d1-gateway",
    "decision-events",
    "developing-today-backup",
    "drive-door",
    "fleet-conductor-hosted",
    "fleet-hosted",
    "github-ci",
    "id-explorer",
    "id-hosted-worker",
    "id-launchpad",
    "lab-ops-hub",
    "muse-agent-handoff",
    "nix-cache",
    "pkarr",
    "pm-dispatch-hosted",
    "pm-notify",
    "pm-service",
    "voice-line",
    "webhook-gateway",
  ])

  account_id = var.cloudflare_account_id
  zone_id    = cloudflare_zone.developing_today.id
  hostname   = "${each.key}.developing.today"
  service    = each.key
  enabled    = true
}

# mcp.* aliases for the mcpx Worker (Drew, 2026-12-31): the same MCP
# door as mcpx.security.cab, at the conventional mcp hostname on each
# zone. Hostname label (mcp) differs from the service name (mcpx), so
# these are explicit resources, not part of the toset above. The
# redirect carve-outs in developing_today.tf / developing_today_com.tf
# must keep naming these hosts or the 307 catch-alls fire first.
# mcp.security.cab is the third alias; security.cab is not in this
# root, so it is a zone route + proxied AAAA 100:: record matching
# mcpx.security.cab, applied via the Cloudflare API.
resource "cloudflare_workers_custom_domain" "mcp_developing_today" {
  account_id = var.cloudflare_account_id
  zone_id    = cloudflare_zone.developing_today.id
  hostname   = "mcp.developing.today"
  service    = "mcpx"
  enabled    = true
}

resource "cloudflare_workers_custom_domain" "mcp_developing_today_com" {
  account_id = var.cloudflare_account_id
  zone_id    = cloudflare_zone.developing_today_com.id
  hostname   = "mcp.developing-today.com"
  service    = "mcpx"
  enabled    = true
}
