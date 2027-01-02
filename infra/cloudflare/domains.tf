# Porkbun -> Cloudflare DNS migration registry (Drew, 2027-01-02).
#
# Every domain registered at Porkbun is listed here so the migration
# state is code, not tribal knowledge. A domain moves to Cloudflare
# DNS by: (1) adding its zone + records to this root (import blocks
# for anything already live), (2) flipping nameservers at Porkbun,
# (3) adding it to var.cloudflare_managed_domains in the same PR.
# Registrar stays Porkbun: Drew ruled 2027-01-02 "just move dns
# not reg", superseding the registrar-transfer go in #37260.
# Source list: infra/dns/domains.txt (keep the two in sync).
#
# Personal set: Drew ruled 2027-01-02 "do personal too" (DNS only,
# registrar Porkbun). The 8 personal domains are live as zones in
# the LLC Cloudflare account today; splitting them into Drew's
# personal Cloudflare account is pending a personal-account token
# (no cloudflare.personal-* credential exists in Bitwarden or
# 1Password yet) — issue #37263. Do not delete the LLC zones before
# the personal zones, records, DNSSEC DS, and Porkbun nameserver
# flip are verified per domain.

locals {
  llc_porkbun_domains = [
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
  ]

  # Porkbun account dezren-full. Live in the LLC Cloudflare account
  # today; target is Drew's personal Cloudflare account (#37263).
  personal_porkbun_domains = [
    "dezren39.com",
    "dezren39.dev",
    "drewpope.com",
    "drewpope.dev",
    "drewry.dev",
    "drewrypope.com",
    "drewrypope.dev",
    "drewrypope.net",
  ]

  porkbun_domains = concat(local.llc_porkbun_domains, local.personal_porkbun_domains)
}

variable "personal_cloudflare_account_id" {
  description = "Drew personal Cloudflare account id for the personal-domain split (#37263). Empty until cloudflare.personal-account-id is filed in the vault; the matching token is cloudflare.personal-api-token. Never put a token in this root."
  type        = string
  default     = ""

  validation {
    condition     = var.personal_cloudflare_account_id == "" || can(regex("^[0-9a-f]{32}$", var.personal_cloudflare_account_id))
    error_message = "personal_cloudflare_account_id must be empty (pending, #37263) or a 32-char lowercase hex Cloudflare account id."
  }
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
  description = "Migration progress: managed in this root vs not yet imported; personal split pending #37263."
  value = {
    managed                = sort(var.cloudflare_managed_domains)
    remaining              = sort(setsubtract(local.porkbun_domains, var.cloudflare_managed_domains))
    personal_pending_split = sort(local.personal_porkbun_domains)
    personal_account_set   = var.personal_cloudflare_account_id != ""
  }
}

output "registrar_status" {
  description = "Registrar stays Porkbun for every domain (Drew 2027-01-02: DNS only, not registrar; supersedes #37260)."
  value = {
    stays_porkbun = sort(local.porkbun_domains)
  }
}
