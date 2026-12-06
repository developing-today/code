# #5690 successor crosswalk: event and quota streams

Date: 2026-12-05. Lane: `code-i`. This is a repository-evidence crosswalk
for `agent.events` and `agent.quota_records`, not a deployment or cutover
receipt. The source inventory is the #5690 runbook and its nine-point design;
the named consumer audit is external to this repository
(`hatch-personal/supabase/turso-migration/consumer-audit-5690.md`, commit
`a771206ca`, cited by `doc/fleet/agent-events-turso.md:22-25`). Its contents
were not independently inspected here.

**Evidence boundary:** a source file or design says what can run, not what is
deployed or currently reading/writing. Deployment state is not established by
this crosswalk. No production database or deployment was queried; no production
read/write, replay, timer change, schema change, source drop, or reader flip was
performed or authorized. `not established` means the checked-in evidence below
does not prove current runtime state; it does not mean the path is absent.

## Event stream: `agent.events`

The W/R identifiers match `doc/fleet/agent-events-turso.md:41-58`. The old
C1-C7 procedure is preserved there as historical guidance and is explicitly
superseded as an instruction to access the deleted PG source
(`doc/fleet/agent-events-turso.md:139-149,204-217`).

| ID | Source writer or reader | Successor and control in repository | Evidence and current runtime status |
| --- | --- | --- | --- |
| W1 | Queue RPCs append beside queue transitions. | The only supported queue backend appends in the broker dispatch; `QUEUE_BROKER_BACKEND` validates configuration (unset/empty/`turso` accepted, others rejected), not a choice of live backends. | `doc/fleet/agent-events-turso.md:45,62-75`; `pkgs/fleet/crates/fleet-queue/src/turso_queue.rs:22-31`; `pkgs/fleet/crates/fleet-queue/src/queue_broker.rs:1929-1941`. Running binary/configuration is **not established**. |
| W2 | Lease expiry is part of the queue RPC writer family. | Same queue-backend event path; no separate cross-store writer is proposed. | `doc/fleet/agent-events-turso.md:46`; `pkgs/fleet/crates/fleet-queue/src/turso_queue.rs:22-31`. Production execution/selection is **not established**. |
| W3 | `github-ci` webhook inserts event rows. | Replacement Worker uses `EVENTS_BROKER_URL` for `/events-append`; when unset it directly inserts using `TURSO_QUEUE_URL`/`TURSO_QUEUE_TOKEN`. Broker errors throw, not direct fallback. `AGENT_EVENTS_SINK` belongs to the retired external Edge Function, not this Worker. | `pkgs/github-ci/worker/src/sink.ts:41-68`; `pkgs/github-ci/worker/wrangler.toml:37-38` configures the broker and `d1gw://fleet-queue`. Actual deployed configuration and current webhook writes are **not established**. |
| W4 | `fleet-fetch.py` writes `snapshot_refresh`. | Direct libSQL-compatible HTTP pipeline to the D1 gateway `fleet-queue` destination inserts into `events`. The executable path always calls `turso_events_append`; `AGENT_EVENTS_SINK` is a compatibility/logging remnant, not an active PG/dual/Turso routing selector. | `pkgs/fleet/fleet-fetch.py:71,91-141,319-343`. Running revision and current timer writes are **not established**. |
| W5 | PG `prune_events(30)` self-logged its deletion. | Broker `/events-prune` and requested pruning through `/sweep` exist; a daily successor timer is described in the old C6 procedure (`pkgs/fleet/crates/fleet-queue/src/turso_queue/sweep.rs:249-270`). | `doc/fleet/agent-events-turso.md:49,110-111,193-199`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/stacks_outbox.rs:1050-1063`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs:2011`. The PG project is deleted; successor timer, cadence and recent prune execution are **not established**. |
| R1 | `revalidate_parked_tasks()` consumes `event_seen` readiness. | Broker has an `event_seen` primitive and requested revalidation through `/sweep`; revalidation defaults live, with explicit `observe_only=true` opt-in (`pkgs/fleet/crates/fleet-queue/src/turso_queue/sweep.rs:224-270`). Historical C3 describes an observe-only comparison, not the current code default. | `doc/fleet/agent-events-turso.md:55,81-88,107-108,167-180`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/sweep.rs:63-120,229-262`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs:1885`. Code is present; production timer, observe-only evidence and enabled behavior are **not established**. |
| R2 | Health view/broker consumers read terminal-event counts. | Turso broker health can join events to tasks locally. | `doc/fleet/agent-events-turso.md:56,89-91,112-113`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/admin.rs:2235,2378`. Source support is present; production `/health` response and consumer use are **not established**. |
| R3 | Ad-hoc event observability queried PG. | Broker `/events-count` is the documented successor query. | `doc/fleet/agent-events-turso.md:57,109`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/stacks_outbox.rs:1050-1063`; `pkgs/fleet/crates/fleet-queue/src/turso_queue/core.rs:1918`. Endpoint source is present; replacement operator/client use is **not established**. |
| R4 | PG schema dump was the prior backup path. | Turso backup-of-record must cover the successor stream; the old C6 text proposes re-pointing it. | `doc/fleet/agent-events-turso.md:58,115-125,193-199`; `doc/2026-12-05_supabase-turso-wave-reconciliation-6581.md:75`. Current backup configuration, successful coverage and restore evidence are **not established**. |

## Quota stream: `agent.quota_records`

The #5690 source scope includes both append streams (`doc/2026-11-24T05-52-00Z_design_agent-events-turso-9point.md:10`). The following rows distinguish a checked-in writer/consumer contract from live operation.

| ID | Source writer or reader | Successor and control in repository | Evidence and current runtime status |
| --- | --- | --- | --- |
| Q1 | PM quota gatherer appends `opencode-quota` readings and `quota-forecast` rows. | Logical `fleet-platform.agent_quota_records` defaults to the D1 gateway, with validated HTTPS `FLEET_PLATFORM_URL` override. `TURSO_QUOTA_SINK=0` disables reading-row and forecast-ledger writes; sink failures are fail-soft. | `pm-stack/aggregator/scripts/gather-quota.ts:919-920,941,1005-1015`; `pm-stack/aggregator/src/decision-events-sync.ts:86-95`. Turso naming in comments/functions is historical; deployed destination, tick and arrivals are **not established**. |
| Q2 | Muse subscription quota recorder appends its own readings; its JSONL file is primary. | Logical `fleet-platform.agent_quota_records` defaults to the D1 gateway with validated HTTPS `FLEET_PLATFORM_URL` override, file-derived unsent state and ack/retry receipts. | `pkgs/deploy/quota-recorder.py:13-43,62-72`. Historical Turso naming is not current destination proof; timer execution and ack coverage are **not established**. |
| Q3 | Quota analytics/forecast code describes forecast-to-outcome scoring against the ledger. | Intended scoring is against the quota ledger; the checked-in forecast module builds ledger rows but does not prove a deployed query consumer or its destination. | `pm-stack/aggregator/src/quota-forecast.ts:305-328`; producer behavior is in `pm-stack/aggregator/scripts/gather-quota.ts:79-87`. A complete reader inventory and current reads are **not established**; do not infer them from ledger writes. |

## What this crosswalk establishes

It maps the repo-described event writers/readers and quota paths to source
artifacts, identifies the successor/control described for each, and preserves
runtime unknowns. It does not establish current consumer coverage, successful
historical parity, backup retention, restore readiness, or completion of
#6581's remaining acceptance criteria. The external audit remains a lead for
follow-up, not evidence silently imported into this repo. A later slice can
replace a `not established` entry only with dated, sourceable runtime or
recovery evidence; production actions remain separately authorized work.
