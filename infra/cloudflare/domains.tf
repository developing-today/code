# Porkbun -> Cloudflare DNS migration registry (Drew, 2027-01-02).
#
# Every domain registered at Porkbun is listed here so the migration
# state is code, not tribal knowledge. A domain moves to Cloudflare
# DNS by: (1) adding its zone + records to this root (import blocks
# for anything already live), (2) flipping nameservers at Porkbun,
# (3) adding it to var.cloudflare_managed_domains in the same PR.
# Registrar transfer to Cloudflare: Drew go 2027-01-02 (issue #37260).
# 44 API-eligible, est $615.23 at-cost (+1yr each); blocked on
# dashboard-only Porkbun unlock/auth codes (no API endpoint).
# Source list: infra/dns/domains.txt (keep the two in sync).

locals {
  porkbun_domains = [
    "01b.us",
    "0x111.dev",
    "0x1110.com",
    "0x1110.dev",
    "1110x.com",
    "1110x.de",
    "1110x.dev",
    "15b.org",
    "15b.us",
    "32b.us",
    "3dtropic.com",
    "3dtropics.com",
    "64b.org",
    "64b.us",
    "69b.us",
    "79b.org",
    "79b.us",
    "carbonfreezeme.com",
    "default.computer",
    "default.properties",
    "developing-today.com",
    "developing.today",
    "developingto.day",
    "eau3d.com",
    "eau3d.dev",
    "eau3d.org",
    "grandnag.us",
    "hax.live",
    "l0x.dev",
    "lair.cloud",
    "o3d.dev",
    "printmy.pictures",
    "printmy3dmodel.com",
    "rom.how",
    "rom.rest",
    "rom.run",
    "s0s.pw",
    "security.cab",
    "yak.pub",
    "dezren39.com",
    "dezren39.dev",
    "drewpope.com",
    "drewpope.dev",
    "drewry.dev",
    "drewrypope.com",
    "drewrypope.dev",
    "drewrypope.net",
  ]
}

variable "cloudflare_managed_domains" {
  description = "Porkbun-registered domains whose DNS is managed in this root. Grow this list domain-by-domain as each migration lands; never ahead of the records + nameserver flip."
  type        = list(string)
  # security.cab is live on Cloudflare but its zone/records are not
  # yet imported into this root — it joins this list in the PR that
  # imports them, not before.
  default = [
    "developing-today.com",
    "developing.today",
  ]

  validation {
    condition     = alltrue([for d in var.cloudflare_managed_domains : contains(local.porkbun_domains, d)])
    error_message = "Every managed domain must be a registered Porkbun domain in locals.porkbun_domains."
  }
}

output "dns_migration_status" {
  description = "Migration progress: managed vs still on Porkbun DNS."
  value = {
    managed   = sort(var.cloudflare_managed_domains)
    remaining = sort(setsubtract(local.porkbun_domains, var.cloudflare_managed_domains))
  }
}

locals {
  # Cloudflare Registrar transfer state (2027-01-02, issue #37260).
  # transfer-check: 44 eligible pending auth code; these stay Porkbun.
  registrar_stays_porkbun = [
    "1110x.de", # extension_not_supported
    "s0s.pw",   # extension_not_supported
    "hax.live", # premium: API transfer unsupported, dashboard-only
  ]
  registrar_transfer_eligible = sort(setsubtract(
    local.porkbun_domains, local.registrar_stays_porkbun))
}

output "registrar_transfer_status" {
  description = "Cloudflare Registrar transfer eligibility (Drew go 2027-01-02)."
  value = {
    eligible      = local.registrar_transfer_eligible
    stays_porkbun = local.registrar_stays_porkbun
    est_total_usd = 615.23
  }
}
