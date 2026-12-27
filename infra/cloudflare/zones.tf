# Both zones were created in the fleet Cloudflare account on 2026-12-14
# (Drew's ruling: move both domains' DNS to Cloudflare) and are imported
# here so this root is their source of truth going forward. The registrar
# stays Porkbun; the nameserver change itself is recorded in infra/dns
# (see that root's README note) and was applied at the registrar.
resource "cloudflare_zone" "developing_today" {
  account = { id = var.cloudflare_account_id }
  name    = "developing.today"
  type    = "full"
}

resource "cloudflare_zone" "developing_today_com" {
  account = { id = var.cloudflare_account_id }
  name    = "developing-today.com"
  type    = "full"
}

import {
  to = cloudflare_zone.developing_today
  id = "8c2b73848a55fdda0291aabb9fd5d4f5"
}

import {
  to = cloudflare_zone.developing_today_com
  id = "6b678e8383852b0c872e87539eea2f2c"
}
