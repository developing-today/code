# Porkbun half of the nameserver switcher pair.
#
# The cullenmcdermott/porkbun provider used by infra/dns (v0.3.0,
# latest) exposes only porkbun_dns_record — no nameserver resource
# exists — so the registrar side is a terraform_data pair driving the
# checked-in update_ns.py against the Porkbun API v3:
#   POST /domain/updateNs/<domain>   (replace nameservers)
#   POST /domain/getNs/<domain>      (read-back verification)
#   POST /dns/createDnssecRecord/<domain>, /dns/getDnssecRecords/<domain>,
#        /dns/deleteDnssecRecord/<domain>/<keytag>
#        (DS management — used by the DNSSEC steps of the runbook,
#         which are API calls in the runbook, not resources here,
#         because DS state must be sequenced against propagation)
#
# One variable flips both domains: var.target = "cloudflare" (the
# cutover) or "porkbun" (the rollback). State is local and gitignored;
# the Porkbun zone contents are NOT managed here and must be left in
# place at Porkbun in both directions — they are the safety net while
# resolver caches drain.
#
# PREREQUISITE: the Porkbun API key must be allow-listed for both
# domains (porkbun.com/account/api). The fleet's staged key is scoped
# to security.cab only as of the 2026-12-24 plan; see the plan's
# critical path. Credentials are read from the environment by
# update_ns.py and never appear in this root.

terraform {
  required_version = ">= 1.5"
  backend "local" {}
}

variable "target" {
  description = "Which nameserver set both domains should delegate to."
  type        = string
  default     = "cloudflare"

  validation {
    condition     = contains(["cloudflare", "porkbun"], var.target)
    error_message = "target must be \"cloudflare\" or \"porkbun\"."
  }
}

locals {
  ns_sets = {
    # Assigned by Cloudflare to both zones (verified via the zones API
    # on 2026-12-24; same pair as security.cab).
    cloudflare = ["eva.ns.cloudflare.com", "robert.ns.cloudflare.com"]
    # The delegation being replaced; also the rollback target.
    porkbun = [
      "curitiba.ns.porkbun.com",
      "fortaleza.ns.porkbun.com",
      "maceio.ns.porkbun.com",
      "salvador.ns.porkbun.com",
    ]
  }
  domains = ["developing.today", "developing-today.com"]
  ns      = local.ns_sets[var.target]
}

resource "terraform_data" "nameservers" {
  for_each = toset(local.domains)

  triggers_replace = {
    domain = each.key
    ns     = join(",", local.ns)
  }

  # No environment block: local-exec inherits the operator's shell
  # environment, which is where PORKBUN_API_KEY / PORKBUN_SECRET_KEY
  # must be set. terraform_data stores only the triggers above.
  provisioner "local-exec" {
    command = "python3 ${path.module}/update_ns.py --mode apply --domain ${each.key} ${join(" ", [for s in local.ns : "--ns ${s}"])}"
  }
}

output "target" {
  value = var.target
}

output "nameservers" {
  value = local.ns
}
