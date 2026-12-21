# #6581 first scheduled `ci_events` prune check — 2026-12-11

## Runtime invocation evidence

The first scheduled invocation was due at `2026-12-11 04:17 UTC` (`17 4 * * *`). Its execution result is **unverified**. No dated Worker runtime record was available from this seat:

- `wrangler tail` only starts a live log stream and cannot retrieve the 04:17 invocation.
- `wrangler whoami` at `2026-12-11T04:31:49Z` failed with Cloudflare API error `9109: Invalid access token`, so this seat could not query Cron Events or Workers Logs through Cloudflare.
- No Cloudflare dashboard Cron Events or historical Worker log export was present in the available project evidence.

This is an observability/access gap, not evidence that the invocation ran or failed. No prune was invoked manually.

## Post-schedule read-only snapshot

At `2026-12-11T04:31:20Z`, the existing per-database reader successfully ran this read-only query against `fleet-platform`:

```sh
python3 pm-stack/quota-check/turso-mirror-read.py --db fleet-platform --sql "SELECT count(*) AS total, min(received_at) AS oldest, max(received_at) AS newest, sum(CASE WHEN received_at < datetime('now','-90 days') THEN 1 ELSE 0 END) AS older_than_90_days FROM ci_events"
```

Result:

| Measure                               |                              Value |
| ------------------------------------- | ---------------------------------: |
| Total rows                            |                             82,583 |
| Oldest `received_at`                  | `2026-10-30T18:47:43.959762+00:00` |
| Newest `received_at`                  |             `2026-12-11T04:30:08Z` |
| Rows older than 90 days at query time |                                  0 |

The result does not establish whether the scheduled handler ran or how many rows it deleted. With the oldest row inside 90 days, this snapshot does not prove a complete 90-day hot window; that criterion remains open until data crosses the 90-day boundary and a later scheduled invocation plus read-only snapshot confirms enforcement. The next invocation is the next daily `04:17 UTC` cron, with runtime evidence obtained from Cloudflare Cron Events or historical Workers Logs.

No production write, manual prune, or schedule change was made.
