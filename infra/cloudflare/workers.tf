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

locals {
  worker_custom_domains = {
    agent-inbox              = "agent-inbox"
    atlas-search             = "atlas-search"
    bedside-and-away-backend = "bedside-and-away-backend"
    cold-store-rehydrator    = "cold-store-rehydrator"
    d1-gateway               = "d1-gateway"
    decision-events          = "decision-events"
    developing-today-backup  = "developing-today-backup"
    drive-door               = "drive-door"
    fleet-conductor-hosted   = "fleet-conductor-hosted"
    fleet-hosted             = "fleet-hosted"
    github-ci                = "github-ci"
    id-explorer              = "id-explorer"
    id-hosted-worker         = "id-hosted-worker"
    id-launchpad             = "id-launchpad"
    lab-ops-hub              = "lab-ops-hub"
    muse-agent-handoff       = "muse-agent-handoff"
    nix-cache                = "nix-cache"
    pkarr                    = "pkarr"
    pm-dispatch-hosted       = "pm-dispatch-hosted"
    pm-notify                = "pm-notify"
    pm-service               = "pm-service"
    voice-line               = "voice-line"
    webhook-gateway          = "webhook-gateway"
  }
}

resource "cloudflare_workers_custom_domain" "developing_today" {
  for_each = local.worker_custom_domains

  account_id = var.cloudflare_account_id
  zone_id    = cloudflare_zone.developing_today.id
  hostname   = "${each.key}.developing.today"
  service    = each.value
  enabled    = true
}
