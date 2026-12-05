# Public world-month cost evidence — 2026-12-05

Issue: [#19977](https://github.com/developing-today/code/issues/19977). This record inventories existing Cloudflare billing and usage sources for public service hosting. It does not publish account invoice amounts or infer a per-world price.

## Result

**Provisioned-world-month cost: unmeasured. Active-world-month cost: unmeasured.** An account-level billed-usage source exists, but the returned records do not identify a public world deployment or attribute billable usage to worlds. A per-world allocation from these totals would assign unrelated account services and idle capacity to each world.

## Read-only source inventory

| Source | Readback | Cost/evidence boundary |
| --- | --- | --- |
| Cloudflare Account Billable Usage v1, `GET /accounts/{account_id}/billable-usage` | Read-only query succeeded. It returned 576 account records covering charge periods 2026-11-02 through 2026-12-05, with billing periods beginning 2026-11-02 and 2026-12-02. Rows include Workers Standard Requests and CPU ms, Durable Objects compute/storage, D1, KV, Queues, R2, and Workers AI. | The response includes billed-cost fields and service-level descriptions, but has no Worker/script, Durable Object/world, region, or host-class key. It cannot isolate the public world deployment or supply provisioned/active world-hours. Dollar amounts are not reproduced here. See the [Cloudflare V1 account usage API](https://developers.cloudflare.com/api/resources/billing/subresources/usage/methods/get_account_usage_v1/). |
| Cloudflare quota export at `/home/user/atlas/cloudflare-export/latest.json` | `status=ok`, `measuredAt=2026-12-05T02:15:24Z`, cycle start `2026-12-01T00:00:00Z`, `billing.status=invoice-only`. It exports account-wide Workers, KV, D1, Queues, R2, and Workers AI metrics. | Current-cycle usage is account-wide and not yet billed; no deployment/world allocation is present. |
| Cloudflare quota-export billing probes | The exporter records HTTP 403 from `/accounts/{account}/billing/profile` and `/accounts/{account}/subscriptions` for its day-to-day token. Its README says billed state for this source is invoice-only. | This confirms that the quota exporter is a usage feed, not an invoice source. A separate V1 billable-usage read succeeds, but still lacks resource/world identity. |
| Aggregator Cloudflare snapshots | `backfill-usage-snapshots.ts` stores a manual R2 footprint and a `platform-excess-est` estimate. `saas-extract.ts` can reconcile the Cloudflare AI Gateway accrual for DeepSeek V4 Pro (Oct 24–25) against a settled invoice record. | The footprint and platform-excess value are not billed world-hosting cost. The settled AI Gateway invoice is inference spend, not Workers/DO public-world hosting. |
| Cloudflare V2 rated-cost query | `POST /accounts/{account_id}/billable/usage` with `Metric: cost` returned HTTP 403 (error 1171) in this read-only check. The V2 endpoint is documented as restricted; cost records are available only for supported underlying data sources. | No V2 rated-cost breakdown was available in this read. See the [Cloudflare V2 account usage query](https://developers.cloudflare.com/api/resources/billing/subresources/usage/methods/query_account_usage_v2/). |

## Why no unit cost is reported

The available V1 billed-usage rows are account-wide and contain service descriptions but no `ResourceId`, Worker/script name, Durable Object/world key, region, or host class. The current quota export is likewise account-wide. Neither source separates the public world-hosting workload from other Workers, AI Gateway, D1, KV, Queues, and R2 usage. The records also contain no provisioned or active world-hours for a named workload.

To calculate either denominator, a future report needs billed Worker/DO cost and usage attributable to the public deployment or its world workloads, plus the matching workload period, region/host class, provisioned world-hours, active world-hours, and a declared allocation rule for shared control-plane cost. Until those inputs exist, both cost values remain unmeasured. No list price, account total, AI Gateway invoice, or hypothetical load mix is substituted.

## Reproduction notes

- Both billable-usage queries were read-only; no account configuration or deployment was changed.
- The V1 response was summarized in memory without copying billed dollar amounts into this public repository.
- The quota export snapshot is local at the path above; its raw account data is not committed.
- Relevant repository logic: [quota exporter README](../../pm-stack/cloudflare-export/README.md), [quota exporter implementation](../../pm-stack/cloudflare-export/cloudflare-quota-export.mjs), [Cloudflare snapshot backfill](../../pm-stack/aggregator/scripts/backfill-usage-snapshots.ts), and [AI Gateway invoice reconciliation](../../pm-stack/aggregator/src/saas-extract.ts).
