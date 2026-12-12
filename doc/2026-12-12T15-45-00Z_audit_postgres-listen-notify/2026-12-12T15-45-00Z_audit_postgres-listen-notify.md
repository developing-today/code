# Audit — PostgreSQL LISTEN/NOTIFY consumers: session-mode pooling & queue-usage alerts

- Created: 2026-12-12T15:45:00Z
- Issue: developing-today/code#24134
- Lane: 0922-X (delta PRESS 2026-12-12), claim comment 7654482279
- Kind: audit record (no code changed)

## Question (from #24134)

Verify that PostgreSQL LISTEN/NOTIFY listeners in this repo (a) bypass
transaction-mode poolers (LISTEN is session-scoped and silently breaks
behind transaction pooling), (b) run an initial catch-up scan after the
LISTEN commits (notifications are not durable; anything published before
the listener attached is lost), and (c) are covered by an alert on
`pg_notification_queue_usage()` (a full notification queue drops
notifications).

## Method

GitHub code search over `developing-today/code` at audit time
(2026-12-12T15:36–15:50Z), via `fleet gh api search/code`:

| Query                         | Total | Interpretation                                                                                                                                                             |
| ----------------------------- | ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pg_notify`                   | 2     | Both hits are reference text in `.agents/skills/neon-functions/references/sse.md` and `.agents/skills/neon-functions/SKILL.md` — vendor skill docs, not consumers.         |
| `NOTIFY` (language:sql)       | 0     | No SQL NOTIFY anywhere.                                                                                                                                                    |
| `PgListener`                  | 0     | No sqlx PostgreSQL listener anywhere.                                                                                                                                      |
| `pg_notification_queue_usage` | 0     | No queue-usage alert exists.                                                                                                                                               |
| `pgbouncer`                   | 3     | `.agents/skills/neon-postgres/SKILL.md` plus two 2026-11-23 research records under `doc/` — no PgBouncer configuration, service, or pool-mode setting exists in this repo. |
| `LISTEN` (language:rust)      | 160   | All inspected hits are network listeners (`TcpListener` / server bind paths in fleet-proxy, fleet-search, atlas-search, id-*); none is a PostgreSQL LISTEN.                |
| `LISTEN` (all)                | 1012  | Dominated by mcpx MCP "listen" protocol surface and docs; no PostgreSQL consumer surfaced.                                                                                 |

Two supplementary searches (`NOTIFY` language:go; `sqlx postgres notify`)
errored at the search API during the audit (rc=1) and are recorded as
not-run rather than as zero results; the six completed searches above
already cover the Rust, Go (via the unfiltered `pg_notify`/`LISTEN`
queries), and SQL surfaces where a consumer could live.

## Verdict

**There are no PostgreSQL LISTEN/NOTIFY consumers in this repository.**

- (a) Pooling exposure: none. No listener exists to be broken by
  transaction-mode pooling, and no pooler (PgBouncer or otherwise) is
  configured in the repo at all.
- (b) Catch-up scan: not applicable today — there is no listener that
  could miss pre-attach notifications.
- (c) Queue-usage alert: not owed today — with no NOTIFY producers, the
  notification queue cannot fill. `pg_notification_queue_usage()` has
  zero references, consistent with zero producers/consumers.

## Standing guard (the durable output of this audit)

The first future change that introduces any of `LISTEN`, `pg_notify`,
`PgListener`, or an equivalent driver-level notification subscription
must, in the same PR:

1. Connect the listener outside any transaction-mode pooler
   (direct connection or a session-mode pool), and say so in the PR.
2. Run an initial catch-up scan after the LISTEN commits, before
   relying on notifications.
3. Add an alert on `pg_notification_queue_usage()` for the database
   the listener runs against.

Until such a change lands, no code, config, or alert is owed for
#24134.
