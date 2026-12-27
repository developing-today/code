# PKI distribution hosts (decision record 2026-12-14, §§4-5 as amended):
#   primary   pki.developing.today       -> Cloudflare R2 (this file)
#   secondary pki.developing-today.com   -> GitHub Pages, repo
#              developing-today/pki (DNS-only CNAME below; the Pages
#              custom domain itself is set on the repo, and its
#              https_enforced is false)
# Certs name the primary host's /ocsp regardless of which mirror serves
# them; the OCSP responder is a Worker concern, not a DNS one, and is
# out of scope for this root.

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
