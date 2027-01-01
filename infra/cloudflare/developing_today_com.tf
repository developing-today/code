# developing-today.com — parity with the Porkbun zone plus the PKI
# secondary host.
#
# Porkbun-side records (infra/dns dns_config.yaml): MX pair + SPF, two
# GitHub Pages challenge TXTs, news/static/zettel/archive.zulip CNAMEs.
# The code/git/zk/zulip names pointed at Porkbun's forwarder
# (uixie.porkbun.com); their verified live behaviour (2026-12-14, curl):
#   code, git -> 307 https://github.com/developing-today/code/
#   zk        -> 307 https://zettel.developing-today.com/
#   zulip     -> 307 https://developing-today.zulipchat.com/
#   www       -> 307 https://news.developing-today.com/
#   apex, any path -> 307 https://news.developing-today.com/<path>
# Only the root of each forwarder name was verified; the redirect targets
# below are the verified roots (no path concatenation) except the apex,
# whose path preservation was verified.
# pki.developing-today.com is carved out of every rule (decision record
# §5): it is a DNS-only CNAME to GitHub Pages, set in pki.tf.

resource "cloudflare_dns_record" "com_mx10" {
  zone_id  = cloudflare_zone.developing_today_com.id
  name     = "@"
  type     = "MX"
  content  = "monday.mxrouting.net"
  priority = 10
  ttl      = 600
}

resource "cloudflare_dns_record" "com_mx20" {
  zone_id  = cloudflare_zone.developing_today_com.id
  name     = "@"
  type     = "MX"
  content  = "monday-relay.mxrouting.net"
  priority = 20
  ttl      = 600
}

resource "cloudflare_dns_record" "com_spf" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "@"
  type    = "TXT"
  content = "v=spf1 include:mxlogin.com -all"
  ttl     = 600
}

resource "cloudflare_dns_record" "com_pages_challenge_zettel" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "_github-pages-challenge-developing-today.zettel"
  type    = "TXT"
  content = "cc887eecc305202ad8c44465de9d1a"
  ttl     = 600
}

resource "cloudflare_dns_record" "com_pages_challenge_archive_zulip" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "_github-pages-challenge-developing-today.archive.zulip"
  type    = "TXT"
  content = "cc748fb6c3246405abb50cbdc1fa9b"
  ttl     = 600
}

resource "cloudflare_dns_record" "com_news" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "news"
  type    = "CNAME"
  content = "dt.smol.pub"
  proxied = false
  ttl     = 600
}

resource "cloudflare_dns_record" "com_static" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "static"
  type    = "CNAME"
  content = "developing-today.github.io"
  proxied = false
  ttl     = 600
}

resource "cloudflare_dns_record" "com_zettel" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "zettel"
  type    = "CNAME"
  content = "developing-today.github.io"
  proxied = false
  ttl     = 600
}

resource "cloudflare_dns_record" "com_archive_zulip" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "archive.zulip"
  type    = "CNAME"
  content = "developing-today.github.io"
  proxied = false
  ttl     = 600
}

# Redirect-only placeholders for the forwarder names + apex + www.
resource "cloudflare_dns_record" "com_redirect_placeholders" {
  for_each = toset(["@", "www", "code", "git", "zk", "zulip", "*", "*.code", "*.git", "*.zk", "*.zulip"])
  zone_id  = cloudflare_zone.developing_today_com.id
  name     = each.value
  type     = "AAAA"
  content  = "100::"
  proxied  = true
  ttl      = 1
}

resource "cloudflare_ruleset" "com_redirects" {
  zone_id = cloudflare_zone.developing_today_com.id
  name    = "developing-today.com forwarding (Porkbun parity, pki carved out)"
  kind    = "zone"
  phase   = "http_request_dynamic_redirect"

  rules = [
    {
      description = "code/git -> github repo"
      expression  = "http.host eq \"code.developing-today.com\" or http.host eq \"git.developing-today.com\" or http.host wildcard \"*.code.developing-today.com\" or http.host wildcard \"*.git.developing-today.com\""
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            value = "https://github.com/developing-today/code/"
          }
          preserve_query_string = false
        }
      }
    },
    {
      description = "zk -> zettel"
      expression  = "http.host eq \"zk.developing-today.com\" or http.host wildcard \"*.zk.developing-today.com\""
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            value = "https://zettel.developing-today.com/"
          }
          preserve_query_string = false
        }
      }
    },
    {
      description = "zulip -> zulipchat"
      expression  = "http.host eq \"zulip.developing-today.com\" or http.host wildcard \"*.zulip.developing-today.com\""
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            value = "https://developing-today.zulipchat.com/"
          }
          preserve_query_string = false
        }
      }
    },
    {
      description = "www -> news"
      expression  = "http.host eq \"www.developing-today.com\""
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            value = "https://news.developing-today.com/"
          }
          preserve_query_string = false
        }
      }
    },
    {
      description = "apex -> news, path preserved"
      expression  = "http.host eq \"developing-today.com\""
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            expression = "concat(\"https://news.developing-today.com\", http.request.uri.path)"
          }
          preserve_query_string = false
        }
      }
    },
    {
      description = "wildcard -> news (Porkbun forwarder parity for every other host)"
      expression  = "not (http.host in {\"developing-today.com\" \"www.developing-today.com\" \"news.developing-today.com\" \"static.developing-today.com\" \"zettel.developing-today.com\" \"archive.zulip.developing-today.com\" \"pki.developing-today.com\" \"code.developing-today.com\" \"git.developing-today.com\" \"zk.developing-today.com\" \"zulip.developing-today.com\" \"mcp.developing-today.com\"}) and not (http.host wildcard \"*.code.developing-today.com\" or http.host wildcard \"*.git.developing-today.com\" or http.host wildcard \"*.zk.developing-today.com\" or http.host wildcard \"*.zulip.developing-today.com\")"
      enabled     = true
      action      = "redirect"
      action_parameters = {
        from_value = {
          status_code = 307
          target_url = {
            value = "https://news.developing-today.com/"
          }
          preserve_query_string = false
        }
      }
    }
  ]
}

resource "cloudflare_zone_setting" "com_always_use_https" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "always_use_https"
  value      = "off"
}

resource "cloudflare_zone_setting" "com_automatic_https_rewrites" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "automatic_https_rewrites"
  value      = "off"
}

resource "cloudflare_zone_setting" "com_ssl" {
  zone_id    = cloudflare_zone.developing_today_com.id
  setting_id = "ssl"
  value      = "full"
}
