# Staged amendments to the existing infra/cloudflare files

Two amendments ride in the same flip PR as `workers.tf`. Both were
derived from the live-behaviour probes in the 2026-12-24 cutover plan
record (Porkbun forwarder behaviour verified by curl on 2026-12-14 and
re-verified 2026-12-24).

## Amendment 1 — developing_today.tf: carve the worker hostnames out of the redirect

The single rule in `cloudflare_ruleset.today_redirects` currently
matches every host except `pki.developing.today`. Once Workers custom
domains exist on the zone, the 307 would fire before the request
reaches the worker. Replace the rule's `expression` with:

```hcl
expression = "not (http.host in {\"pki.developing.today\", \"agent-inbox.developing.today\", \"atlas-search.developing.today\", \"bedside-and-away-backend.developing.today\", \"cold-store-rehydrator.developing.today\", \"d1-gateway.developing.today\", \"decision-events.developing.today\", \"developing-today-backup.developing.today\", \"drive-door.developing.today\", \"fleet-conductor-hosted.developing.today\", \"fleet-hosted.developing.today\", \"github-ci.developing.today\", \"id-explorer.developing.today\", \"id-hosted-worker.developing.today\", \"id-launchpad.developing.today\", \"lab-ops-hub.developing.today\", \"muse-agent-handoff.developing.today\", \"nix-cache.developing.today\", \"pkarr.developing.today\", \"pm-dispatch-hosted.developing.today\", \"pm-notify.developing.today\", \"pm-service.developing.today\", \"voice-line.developing.today\", \"webhook-gateway.developing.today\"})"
```

Everything else about the rule (307, `http://developing-today.com` +
path, query string dropped) is unchanged. Any future worker domain
added to `workers.tf` MUST be added to this set in the same PR.

## Amendment 2 — developing_today_com.tf: wildcard forwarder parity

Live behaviour today: the Porkbun wildcard forwarder answers EVERY
`.com` host — `mail`, `autoconfig`, `autodiscover`, and arbitrary
names all return `307 https://news.developing-today.com/`. The CF zone
as configured has placeholders only for `@ www code git zk zulip` and
their `*.` children, so after the flip every other host would return
NXDOMAIN — a behaviour change, and a mail-client risk
(`autoconfig`/`autodiscover` are probed by mail clients even though
the MX itself points at MXroute).

Fix, in the flip PR:

1. Add `"*"` to the `com_redirect_placeholders` for_each set (one
   proxied AAAA `100::` wildcard placeholder).
2. Append this catch-all rule LAST in `cloudflare_ruleset.com_redirects`
   (after the apex rule):

```hcl
{
  description = "wildcard -> news (Porkbun forwarder parity for every other host)"
  expression  = "not (http.host in {\"developing-today.com\", \"www.developing-today.com\", \"news.developing-today.com\", \"static.developing-today.com\", \"zettel.developing-today.com\", \"archive.zulip.developing-today.com\", \"pki.developing-today.com\", \"code.developing-today.com\", \"git.developing-today.com\", \"zk.developing-today.com\", \"zulip.developing-today.com\"}) and not (http.host wildcard \"*.code.developing-today.com\" or http.host wildcard \"*.git.developing-today.com\" or http.host wildcard \"*.zk.developing-today.com\" or http.host wildcard \"*.zulip.developing-today.com\")"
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
```

The DNS wildcard is single-label, exactly like the Porkbun ALIAS it
replaces; deeper names (`a.b.developing-today.com`) do not resolve
today and still will not.
