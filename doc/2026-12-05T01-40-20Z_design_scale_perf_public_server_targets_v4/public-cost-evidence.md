# Public world-month cost evidence — 2026-12-05

Issue: [#19977](https://github.com/developing-today/code/issues/19977). This record inventories available billing and usage sources for a public Cloudflare deployment. It does not publish account invoice amounts or infer a per-world price.

## Result

**Provisioned-world-month cost: unmeasured. Active-world-month cost: unmeasured.** The current account data contains billable Cloudflare usage, but it cannot isolate the public deployment or attribute charges to worlds. The source gap is per-Worker/DO or per-world billable usage joined to a named workload, deployment/region, host class, and world-hours denominator.

## Sources checked

| Source | Readback | What it establishes | Limitation for world-month cost |
| --- | --- | --- | --- |
| Cloudflare Account Billable Usage v1, `GET /accounts/{account_id}/billable-usage` | Read-only call succeeded. It returned 576 records spanning charge periods 2026-11-02 through 2026-12-05 and billing periods beginning 2026-11-02 and 2026-12-02. Service records include Workers requests/CPU, Durable Objects compute and storage, D1, KV, Queues, and R2. | Actual account-level billable usage/cost records exist. | Rows identify service and charge description but have no Worker/script, Durable Object/world, host-class, region, or world-hour dimension. The total cannot be allocated to a named deployment or world. Dollar fields were inspected in memory only and are not copied here. |
| Cloudflare quota export at `/home/user/atlas/cloudflare-export/latest.json` | `status=ok`, `measuredAt=2026-12-05T02:15:24Z`, cycle start `2026-12-01T00:00:00Z`, `billing.status=invoice-only`. It exports account-wide Workers, KV, D1, Queues, R2, and Workers AI usage. | A current-cycle account-level usage snapshot is available. | It is not yet billed usage, is aggregated across the account, and contains no world or per-deployment allocation. |
| Cloudflare quota-export billing probes | The documented day-to-day exporter receives HTTP 403 from `/accounts/{account}/billing/profile` and `/accounts/{account}/subscriptions`; its export records invoice-only status. | The current monthly invoice is the billed source for those probes; the live quota export is not itself an invoice. | No Worker/DO invoice line is joined to a named workload or world. |
| Aggregator Cloudflare records | `backfill-usage-snapshots.ts` records a manual R2 footprint and an estimated platform-excess range. `saas-extract.ts` can reconcile a Cloudflare AI Gateway invoice for DeepSeek V4 Pro (Oct 24–25). | A platform estimate and a settled AI Gateway charge are represented separately. | The estimate is not an invoice. The settled AI Gateway record is model-inference spend, not Workers/DO public-world hosting. |
| Connected Drive search | Searches for “Cloudflare invoice”, “Cloudflare Workers billing”, and “Cloudflare usage export” returned no matching invoice artifact. | No matching invoice file was found in the searched accessible Drive results. | Search results do not substitute for a billing export or world-level attribution. |

The v1 account billable-usage endpoint returns billed usage rows; Cloudflare's API reference describes `BilledCost` as the invoiced amount for a charge. The v2 cost query is marked restricted and returned HTTP 403 (error 1171) in this read-only check. See the [v1 billing usage API](https://developers.cloudflare.com/api/resources/billing/subresources/usage/methods/get_account_usage_v1/) and [v2 restricted cost query](https://developers.cloudflare.com/api/resources/billing/subresources/usage/methods/query_account_usage_v2/).

## Why no unit cost is reported

The available usage and billed-cost rows are account-wide. They do not identify which of the account's Workers or Durable Objects served the public world workload, do not identify a world, and do not provide the active/provisioned world-hours or named host class needed for either denominator. The account-wide metrics also do not supply a workload period or region specific to the public deployment. Dividing the account bill by total world counts would allocate unrelated Workers and services to worlds and would misstate both idle and active costs.

To calculate either denominator, the next evidence must include a dated billed record for the named public deployment and a matching usage export that attributes billable compute, storage, and egress to that deployment or its worlds. It must also provide the workload period, region/host class, world-hours, and the allocation rule for shared control-plane costs. Until those inputs exist, both cost values remain unmeasured; no list price, account total, or AI Gateway invoice is substituted.

## Reproduction notes

- The account usage read covered the current billing API response only; no mutation was sent.
- The quota exporter history is append-only, but the raw account snapshot remains local at the path above and is not committed.
- Relevant repository logic: `pm-stack/cloudflare-export/README.md` (exported metrics and invoice-only probe), `pm-stack/cloudflare-export/cloudflare-quota-export.mjs` (account-level analytics), `pm-stack/aggregator/scripts/backfill-usage-snapshots.ts` (manual/estimated Cloudflare history), and `pm-stack/aggregator/src/saas-extract.ts` (separate AI Gateway invoice reconciliation).
