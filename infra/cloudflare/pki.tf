# PKI distribution hosts (decision record 2026-12-14, §§4-5 as amended):
#   primary   pki.developing.today       -> Cloudflare R2 (this file)
#   secondary pki.developing-today.com   -> GitHub Pages, repo
#              developing-today/pki (DNS-only CNAME below; the Pages
#              custom domain itself is set on the repo, and its
#              https_enforced is false)
# Certs name the primary host's /ocsp regardless of which mirror serves
# them. That path is served by the pki-ocsp Worker (pkgs/pki-ocsp),
# which holds no signing key: it serves pre-signed responses published
# to the pki-artifacts bucket and fails closed (503 plain text) when
# none is published — the gated state until production CA custody
# (#9155/#9163) lifts. The rest of the host stays on the R2 custom
# domain below; the Worker route wins only for /ocsp paths.

resource "cloudflare_r2_bucket" "pki_artifacts" {
  account_id = var.cloudflare_account_id
  name       = "pki-artifacts"
}

resource "cloudflare_r2_custom_domain" "pki_primary" {
  account_id  = var.cloudflare_account_id
  bucket_name = cloudflare_r2_bucket.pki_artifacts.name
  domain      = "pki.developing.today"
  enabled     = true
  zone_id     = cloudflare_zone.developing_today.id
}

resource "cloudflare_dns_record" "com_pki" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "pki"
  type    = "CNAME"
  content = "developing-today.github.io"
  proxied = false
  ttl     = 600
}

resource "cloudflare_workers_route" "pki_ocsp" {
  zone_id = cloudflare_zone.developing_today.id
  pattern = "pki.developing.today/ocsp"
  script  = "pki-ocsp"
}

resource "cloudflare_workers_route" "pki_ocsp_subpaths" {
  zone_id = cloudflare_zone.developing_today.id
  pattern = "pki.developing.today/ocsp/*"
  script  = "pki-ocsp"
}

# The routes were first applied live by `cf workers triggers deploy`
# (pkgs/pki-ocsp) and are adopted here, not recreated.
import {
  to = cloudflare_workers_route.pki_ocsp
  id = "8c2b73848a55fdda0291aabb9fd5d4f5/11a37b981ad948a0bbb9c190ad49b5e1"
}

import {
  to = cloudflare_workers_route.pki_ocsp_subpaths
  id = "8c2b73848a55fdda0291aabb9fd5d4f5/74985fa03a03434b9113f377e8d03538"
}

# Distribution routes (final PKI design 2027-01-02): AIA caIssuers,
# CDP, trust bundles and CPS are served by the same no-key Worker
# from R2 with PKIX MIME types; absence 404s, never a listing.
# Issuance is not a Worker — no signing key is ever online.
locals {
  pki_distribution_patterns = [
    "pki.developing.today/ca/*",
    "pki.developing.today/crl/*",
    "pki.developing.today/roots/*",
    "pki.developing.today/cross/*",
    "pki.developing.today/bundles/*",
    "pki.developing.today/cps",
    "pki.developing.today/cps.txt",
    "pki.developing.today/cps/*",
    "pki.developing.today/manifest.json.sig",
    "pki.developing.today/manifest.json",
    "pki.developing.today/index.json",
  ]
}

resource "cloudflare_workers_route" "pki_distribution" {
  for_each = toset(local.pki_distribution_patterns)
  zone_id  = cloudflare_zone.developing_today.id
  pattern  = each.value
  script   = "pki-ocsp"
}
