# developing.today — parity with the Porkbun zone (infra/dns dns_config.yaml:
# MX pair + SPF only; everything else was Porkbun URL forwarding) plus the
# PKI primary host.
#
# Verified live forwarding behaviour at Porkbun (2026-12-14, curl):
#   ANY host under developing.today (apex, www, arbitrary subdomains)
#     -> 307 http://developing-today.com/<path>   (subdomain dropped,
#        path preserved)
# The one carve-out, per the PKI decision record §5: pki.developing.today
# must never redirect — cert/CRL retrieval paths are fetched over plain
# HTTP by design and a redirect breaks path pinning.

resource "cloudflare_dns_record" "today_mx10" {
  zone_id  = cloudflare_zone.developing_today.id
  name     = "@"
  type     = "MX"
  content  = "monday.mxrouting.net"
  priority = 10
  ttl      = 600
}

resource "cloudflare_dns_record" "today_mx20" {
  zone_id  = cloudflare_zone.developing_today.id
  name     = "@"
  type     = "MX"
  content  = "monday-relay.mxrouting.net"
  priority = 20
  ttl      = 600
}

resource "cloudflare_dns_record" "today_spf" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "TXT"
  content = "v=spf1 include:mxlogin.com -all"
  ttl     = 600
}

# Redirect-only placeholder records (proxied AAAA 100:: is the Cloudflare
# convention for a name that exists only so a redirect rule can answer).
resource "cloudflare_dns_record" "today_apex_redirect" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "@"
  type    = "AAAA"
  content = "100::"
  proxied = true
  ttl     = 1
}

resource "cloudflare_dns_record" "today_www_redirect" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "www"
  type    = "AAAA"
  content = "100::"
  proxied = true
  ttl     = 1
}

resource "cloudflare_dns_record" "today_wildcard_redirect" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "*"
  type    = "AAAA"
  content = "100::"
  proxied = true
  ttl     = 1
}

resource "cloudflare_ruleset" "today_redirects" {
  zone_id = cloudflare_zone.developing_today.id
  name    = "developing.today forwarding (Porkbun parity, pki carved out)"
  kind    = "zone"
  phase   = "http_request_dynamic_redirect"

  rules = [
    {
      description = "everything except pki.developing.today -> developing-today.com, path preserved, 307"
      expression  = "not (http.host in {\"pki.developing.today\" \"agent-inbox.developing.today\" \"atlas-search.developing.today\" \"bedside-and-away-backend.developing.today\" \"cold-store-rehydrator.developing.today\" \"d1-gateway.developing.today\" \"decision-events.developing.today\" \"developing-today-backup.developing.today\" \"drive-door.developing.today\" \"fleet-conductor-hosted.developing.today\" \"fleet-hosted.developing.today\" \"github-ci.developing.today\" \"id-explorer.developing.today\" \"id-hosted-worker.developing.today\" \"id-launchpad.developing.today\" \"lab-ops-hub.developing.today\" \"mcp.developing.today\" \"muse-agent-handoff.developing.today\" \"nix-cache.developing.today\" \"pkarr.developing.today\" \"pm-dispatch-hosted.developing.today\" \"pm-notify.developing.today\" \"pm-service.developing.today\" \"voice-line.developing.today\" \"webhook-gateway.developing.today\"})"
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            expression = "concat(\"https://developing-today.com\", http.request.uri.path)"
          }
          preserve_query_string = false
        }
      }
    },
    {
      # HTTPS upgrade for every host except the PKI host: replaces the
      # zone-wide Always Use HTTPS setting (off below), which has no
      # per-host exception and would 301 plain-HTTP cert/CRL/OCSP
      # retrieval on pki.developing.today (plain HTTP by design, §5).
      description = "http -> https for every host except pki.developing.today, 301"
      expression  = "(http.request.uri.scheme eq \"http\" and http.host ne \"pki.developing.today\")"
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 301
          target_url = {
            expression = "concat(\"https://\", http.host, http.request.uri.path)"
          }
          preserve_query_string = true
        }
      }
    },
  ]
}

# Off, deliberately: the redirect ruleset above upgrades every host
# except pki.developing.today, which must stay reachable over plain
# HTTP for cert/CRL/OCSP retrieval. Always Use HTTPS has no per-host
# carve-out, so the ruleset is the scoped replacement.
resource "cloudflare_zone_setting" "today_always_use_https" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "always_use_https"
  value      = "off"
}

resource "cloudflare_zone_setting" "today_automatic_https_rewrites" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "automatic_https_rewrites"
  value      = "on"
}

resource "cloudflare_zone_setting" "today_ssl" {
  zone_id    = cloudflare_zone.developing_today.id
  setting_id = "ssl"
  value      = "full"
}
