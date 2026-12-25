# Porkbun half of the nameserver switcher pair.
#
# The cullenmcdermott/porkbun provider used by infra/dns (v0.3.0,
# latest) exposes only porkbun_dns_record — no nameserver resource
# exists — so the registrar side is a terraform_data pair driving the
# checked-in update_ns.py against the Porkbun API v3:
#   POST /domain/updateNs/<domain>   (replace nameservers)
#   POST /domain/getNs/<domain>      (read-back verification)
#   POST /dns/createDnssecRecord/<domain>, /dns/getDnssecRecords/<domain>,
#        /dns/deleteDnssecRecord/<domain>/<id>
#        (DS management for developing.today, driven by update_ds.py
#         under terraform_data.today_ds_absent below — added when the
#         root landed, so no DS step of the cutover is a raw API call.
#         var.today_ds = "absent" deletes the pre-flip DS in the same
#         apply as the nameserver flip; returning it to "present"
#         destroys that resource and its destroy provisioner
#         re-creates the DS, which is the rollback ordering the
#         runbook requires: DS restored before the NS flip back.)
#
# One variable flips both domains: var.target = "cloudflare" (the
# cutover) or "porkbun" (the rollback). State is local and gitignored;
# the Porkbun zone contents are NOT managed here and must be left in
# place at Porkbun in both directions — they are the safety net while
# resolver caches drain.
#
# PREREQUISITE: the Porkbun API key must be allow-listed for both
# domains (porkbun.com/account/api). The fleet's staged key was scoped
# to security.cab only in the 2026-12-24 plan; Drew extended its scope
# to both domains on 2026-12-24 and read access was verified live the
# same day. Credentials are read from the environment by the scripts
# and never appear in this root.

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

variable "today_ds" {
  description = "Whether developing.today's pre-flip DS record (key tag 2371) should be present at the registry. \"absent\" deletes it — Drew's 2026-12-24 order lets DNSSEC lapse at the flip, with Cloudflare DNSSEC left disabled; the deletion rides the same apply as the nameserver flip. \"present\" (the default) restores it via the resource's destroy provisioner, for rollback."
  type        = string
  default     = "present"

  validation {
    condition     = contains(["present", "absent"], var.today_ds)
    error_message = "today_ds must be \"present\" or \"absent\"."
  }
}

locals {
  # developing.today's pre-flip DS, as recorded in section 4 of the
  # cutover plan (registry read 2026-12-24; byte-identical to the DS
  # Cloudflare issued for the zone the same day).
  today_ds = {
    domain      = "developing.today"
    keytag      = 2371
    algorithm   = 13
    digest_type = 2
    digest      = "5FD3CAC1D991FD6C4B783B8389B396EF252BD3C63F3B174142A41DBAA7C14374"
  }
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

# Exists exactly while var.today_ds = "absent": creation deletes the
# DS, destruction re-creates it. The destroy provisioner may only
# reference self, so every DS parameter rides in triggers_replace.
resource "terraform_data" "today_ds_absent" {
  count = var.today_ds == "absent" ? 1 : 0

  triggers_replace = {
    domain      = local.today_ds.domain
    keytag      = local.today_ds.keytag
    algorithm   = local.today_ds.algorithm
    digest_type = local.today_ds.digest_type
    digest      = local.today_ds.digest
  }

  provisioner "local-exec" {
    command = "python3 ${path.module}/update_ds.py --mode delete --domain ${self.triggers_replace.domain} --keytag ${self.triggers_replace.keytag}"
  }

  provisioner "local-exec" {
    when    = destroy
    command = "python3 ${path.module}/update_ds.py --mode create --domain ${self.triggers_replace.domain} --keytag ${self.triggers_replace.keytag} --algorithm ${self.triggers_replace.algorithm} --digest-type ${self.triggers_replace.digest_type} --digest ${self.triggers_replace.digest}"
  }
}

output "target" {
  value = var.target
}

output "nameservers" {
  value = local.ns
}

output "today_ds" {
  value = var.today_ds
}
