# Baseline zone security settings for every Cloudflare-managed zone
# (Drew, 2027-01-02: set up all security features on migration).
# Explicit resources (not for_each) so import_inventory.py can match
# every instance against live state. New zones get the same baseline
# in their migration PR.

resource "cloudflare_zone_setting" "today_min_tls_version" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "min_tls_version"
  value      = "1.2"
}

resource "cloudflare_zone_setting" "today_tls_1_3" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "tls_1_3"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_security_level" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "security_level"
  value      = "medium"
}

resource "cloudflare_zone_setting" "today_browser_check" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "browser_check"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_opportunistic_encryption" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "opportunistic_encryption"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_http3" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "http3"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_always_online" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "always_online"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_email_obfuscation" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "email_obfuscation"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_min_tls_version" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "min_tls_version"
  value      = "1.2"
}

resource "cloudflare_zone_setting" "com_tls_1_3" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "tls_1_3"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_security_level" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "security_level"
  value      = "medium"
}

resource "cloudflare_zone_setting" "com_browser_check" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "browser_check"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_opportunistic_encryption" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "opportunistic_encryption"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_http3" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "http3"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_always_online" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "always_online"
  value      = "on"
}

resource "cloudflare_zone_setting" "com_email_obfuscation" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "email_obfuscation"
  value      = "on"
}


# --- developing.today: HSTS, DNSSEC, DMARC, CAA (Drew, 2027-01-02) ---
# HSTS without includeSubDomains: pki.developing.today is plain
# HTTP by design (cert/CRL retrieval); a subdomain-wide policy
# would break it. Preload stays off until verified live.
resource "cloudflare_zone_setting" "today_security_header" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "security_header"
  value = {
    strict_transport_security = {
      enabled            = true
      max_age            = 31536000
      include_subdomains = false
      preload            = false
      nosniff            = true
    }
  }
}

# DNSSEC signing on. Resolution stays insecure-but-working until the
# DS record lands at Porkbun (registrar step, infra/dns-cutover);
# publishing DS is what turns validation on. Supersedes the
# 2026-12-24 lapse order per Drew 2027-01-02.
resource "cloudflare_zone_dnssec" "today_dnssec" {
  zone_id = cloudflare_zone.developing_today.id
  status  = "active"
}

# DMARC monitoring first: p=none + aggregate reports, strict
# alignment. Ramp to quarantine/reject only after reports show
# every legitimate sender aligned (DKIM publication is the open
# item — no verified per-domain key in repo yet). SPF is the
# existing MXroute record, untouched.
resource "cloudflare_dns_record" "today_dmarc" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "_dmarc"
  type    = "TXT"
  content = "v=DMARC1; p=none; adkim=s; aspf=s; rua=mailto:dmarc@developing.today"
  ttl     = 600
}

resource "cloudflare_dns_record" "today_caa_issue_letsencrypt_org" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "letsencrypt.org"
  }
}

resource "cloudflare_dns_record" "today_caa_issuewild_letsencrypt_org" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "letsencrypt.org"
  }
}

resource "cloudflare_dns_record" "today_caa_issue_pki_goog" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "pki.goog"
  }
}

resource "cloudflare_dns_record" "today_caa_issuewild_pki_goog" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "pki.goog"
  }
}

resource "cloudflare_dns_record" "today_caa_issue_digicert_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "digicert.com"
  }
}

resource "cloudflare_dns_record" "today_caa_issuewild_digicert_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "digicert.com"
  }
}

resource "cloudflare_dns_record" "today_caa_issue_ssl_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "ssl.com"
  }
}

resource "cloudflare_dns_record" "today_caa_issuewild_ssl_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "ssl.com"
  }
}

resource "cloudflare_dns_record" "today_caa_issue_comodoca_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "comodoca.com"
  }
}

resource "cloudflare_dns_record" "today_caa_issuewild_comodoca_com" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "comodoca.com"
  }
}

resource "cloudflare_dns_record" "today_caa_iodef" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "iodef"
    value = "mailto:dmarc@developing.today"
  }
}

# --- developing-today.com: HSTS, DNSSEC, DMARC, CAA (Drew, 2027-01-02) ---
# HSTS with includeSubDomains: every subdomain is HTTPS or an
# HTTPS redirect (pki.* is DNS-only GitHub Pages, HTTPS-capable).
# Preload stays off until verified live — it is near-irreversible.
resource "cloudflare_zone_setting" "com_security_header" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "security_header"
  value = {
    strict_transport_security = {
      enabled            = true
      max_age            = 31536000
      include_subdomains = true
      preload            = false
      nosniff            = true
    }
  }
}

# DNSSEC signing on. Resolution stays insecure-but-working until the
# DS record lands at Porkbun (registrar step, infra/dns-cutover);
# publishing DS is what turns validation on. Supersedes the
# 2026-12-24 lapse order per Drew 2027-01-02.
resource "cloudflare_zone_dnssec" "com_dnssec" {
  zone_id = cloudflare_zone.developing_today_com.id
  status  = "active"
}

# DMARC monitoring first: p=none + aggregate reports, strict
# alignment. Ramp to quarantine/reject only after reports show
# every legitimate sender aligned (DKIM publication is the open
# item — no verified per-domain key in repo yet). SPF is the
# existing MXroute record, untouched.
resource "cloudflare_dns_record" "com_dmarc" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "_dmarc"
  type    = "TXT"
  content = "v=DMARC1; p=none; adkim=s; aspf=s; rua=mailto:dmarc@developing.today"
  ttl     = 600
}

resource "cloudflare_dns_record" "com_caa_issue_letsencrypt_org" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "letsencrypt.org"
  }
}

resource "cloudflare_dns_record" "com_caa_issuewild_letsencrypt_org" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "letsencrypt.org"
  }
}

resource "cloudflare_dns_record" "com_caa_issue_pki_goog" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "pki.goog"
  }
}

resource "cloudflare_dns_record" "com_caa_issuewild_pki_goog" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "pki.goog"
  }
}

resource "cloudflare_dns_record" "com_caa_issue_digicert_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "digicert.com"
  }
}

resource "cloudflare_dns_record" "com_caa_issuewild_digicert_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "digicert.com"
  }
}

resource "cloudflare_dns_record" "com_caa_issue_ssl_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "ssl.com"
  }
}

resource "cloudflare_dns_record" "com_caa_issuewild_ssl_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "ssl.com"
  }
}

resource "cloudflare_dns_record" "com_caa_issue_comodoca_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issue"
    value = "comodoca.com"
  }
}

resource "cloudflare_dns_record" "com_caa_issuewild_comodoca_com" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "issuewild"
    value = "comodoca.com"
  }
}

resource "cloudflare_dns_record" "com_caa_iodef" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "CAA"
  ttl     = 600
  data = {
    flags = 0
    tag   = "iodef"
    value = "mailto:dmarc@developing.today"
  }
}

output "dnssec_ds_records" {
  description = "DS records to publish at Porkbun per zone once DNSSEC signing is active."
  value = {
    "developing.today"     = cloudflare_zone_dnssec.today_dnssec.ds
    "developing-today.com" = cloudflare_zone_dnssec.com_dnssec.ds
  }
}
