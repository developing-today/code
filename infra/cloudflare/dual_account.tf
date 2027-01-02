# Dual-account setup (Drew, 2027-01-02 05:39 CST): everything set
# up on both Cloudflare accounts, switchover by DNS, not by where
# a Worker happens to be installed. Issue #37268; runbook and the
# full constraint list live in DUAL-ACCOUNT.md beside this file.
#
# Hard facts that shape this design:
# - Workers custom domains attach only to a zone in the SAME
#   account as the Worker. A proxied CNAME from a zone in account
#   A to a hostname in account B is refused (error 1014, CNAME
#   cross-user banned). So "switchover by DNS" cannot be a CNAME
#   flip between accounts; it is an NS delegation flip: the
#   service's subzone is delegated to whichever account is active,
#   and that account's zone holds the records + custom domains.
# - D1, KV, Durable Objects, Queues, R2 buckets and service
#   bindings are account-local. Nothing replicates automatically
#   across accounts; each service below declares how its state is
#   partitioned or synced (see DUAL-ACCOUNT.md).
#
# Everything here is a no-op until the personal account exists in
# the vault (cloudflare.personal-api-token +
# cloudflare.personal-account-id, #37263) and a subzone is listed
# in var.dual_account_delegated_subzones. Merging this file
# changes no live DNS.

variable "personal_cloudflare_api_token" {
  description = "Drew personal Cloudflare account API token, supplied by the workflow from the secrets door (cloudflare.personal-api-token, #37263). Empty = personal account not wired yet; every personal resource below stays off. Never put a token in this root."
  type        = string
  default     = ""
  sensitive   = true
}

provider "cloudflare" {
  alias = "personal"
  # Placeholder keeps provider configuration valid while the real
  # token is pending; no personal resource exists until both the
  # account id and a delegation are set, so it is never sent.
  api_token = var.personal_cloudflare_api_token != "" ? var.personal_cloudflare_api_token : "pending-personal-token-37263"
}

variable "dual_account_delegated_subzones" {
  description = "Subzones delegated to the personal account (e.g. \"ai.developing.today\"). Adding one creates the zone in the personal account; the parent NS flip is the switchover step in DUAL-ACCOUNT.md. Empty until the personal token lands (#37263)."
  type        = set(string)
  default     = []

  validation {
    condition     = alltrue([for z in var.dual_account_delegated_subzones : can(regex("^[a-z0-9-]+\\.(developing\\.today|developing-today\\.com|security\\.cab)$", z))])
    error_message = "Delegated subzones must be one label under developing.today, developing-today.com, or security.cab."
  }
}

locals {
  # Service catalog: the clean partition. "home" is the account
  # that serves it after the split; "standby" means the Worker is
  # also deployed (dark) on the other account so a delegation
  # flip is the only switchover step; "state" names how its data
  # survives the account boundary. Quota rationale: second-plan
  # model in #37268 (2 accounts ~$14/mo vs 1 ~$23, 3 ~$16);
  # >=10.7M D1 writes/mo must move to erase the write overage.
  dual_account_services = {
    # LLC home: tightly coupled PM/MCP/ID production data.
    "pm-service"     = { home = "llc", standby = true, state = "d1+do account-local; standby read-only until cutover export/import" }
    "mcpx"           = { home = "llc", standby = true, state = "d1 account-local; grants re-issued on standby, never copied live" }
    "id-hosted"      = { home = "llc", standby = false, state = "d1+do account-local; partition, do not replicate" }
    "d1-gateway"     = { home = "llc", standby = false, state = "fronts LLC d1 only; polling fix is the cost lever, not moving" }
    # Personal home: separable, write-heavy, quota-relieving.
    "nix-cache"      = { home = "personal", standby = true, state = "r2 account-local; cross-account r2 sync via s3 api, cache is rebuildable" }
    "ai-router"      = { home = "personal", standby = true, state = "kv account-local; cache/metering rebuildable, query log exported" }
    "atlas-search"   = { home = "personal", standby = true, state = "turso-backed (account-neutral); enrichment writes move with it" }
    "personal-sites" = { home = "personal", standby = false, state = "8 personal zones, #37263" }
  }

  personal_wired = var.personal_cloudflare_account_id != "" && var.personal_cloudflare_api_token != ""
}

# The personal-account side of each delegated subzone. Creating
# the zone does not move traffic: the parent zone's NS records
# still point at the LLC account until the switchover step flips
# them (DUAL-ACCOUNT.md), which is exactly the DNS switchover
# Drew asked for.
resource "cloudflare_zone" "personal_delegated_subzone" {
  provider = cloudflare.personal
  for_each = local.personal_wired ? var.dual_account_delegated_subzones : toset([])

  account = { id = var.personal_cloudflare_account_id }
  name    = each.key
  type    = "full"
}

output "dual_account_status" {
  description = "Dual-account wiring state: personal account pending #37263 until wired; service partition catalog; delegated subzone nameservers for the NS flip."
  value = {
    personal_wired      = local.personal_wired
    delegated_subzones  = sort(tolist(var.dual_account_delegated_subzones))
    subzone_nameservers = { for name, zone in cloudflare_zone.personal_delegated_subzone : name => zone.name_servers }
    services            = local.dual_account_services
  }
}
