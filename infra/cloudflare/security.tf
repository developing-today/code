# Baseline zone security settings for every Cloudflare-managed zone
# (Drew, 2027-01-02: set up all security features on migration).
# Explicit resources (not for_each) so import_inventory.py can match
# every instance against live state. New zones get the same baseline
# in their migration PR. DNSSEC is enabled per zone at the registrar
# DS step; forcing it here before the DS record exists at Porkbun
# would break resolution.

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

