# Costs and monthly usage

This chapter separates usage included in a plan from pay-as-you-go charges. All readings below are dated snapshots. For the current period, follow [Tutorial: read the quota and usage views](../tutorials/read-the-quota-view.md).

## The shape of the money

The estate's spend comes in two shapes, and the fleet's rules treat them as different kinds of money:

- **Plan and included usage.** Fixed-fee plans carry an included allowance metered in windows — a weekly window, a 5-hour window, a monthly bucket. Work burns the allowance, not cash. When a window reaches 100% the pool is closed until its reset; nothing bills past the wall. The monthly usage table below is this bucket.
- **Pay-as-you-go.** Metered spend against a balance, charged per use. The standing rule for supervised sessions is never funds: a quota or funds error is a wall, never a fallback to a balance (POOL MAP, registry, read 2026-11-23). The dated exceptions to that rule, and the one standing reserve, are in the pay-as-you-go section below — kept separate, as the rule requires.

## Monthly usage review

Open `/quota` or its JSON equivalent, `/api/quota.json`. Check the measurement time and the start and end of the billing period. A refresh requests a new reading and may return before the collector finishes. Use `/quota/service/` followed by the service ID to check its history.

| Service            | Measures to record for each period                                       | How to interpret them                                                                                                                       |
| ------------------ | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Turso              | Rows read, rows written, storage and bytes synced                        | Use the organisation’s billing totals. Storage is a point-in-time value. Record the plan fee separately from overages.                      |
| Cloudflare Workers | Requests and CPU milliseconds                                            | Compare each meter with its own included allowance for the same period. Keep any excess charge separate from the plan fee.                  |
| LLM subscriptions  | Usage and limit for each pool, window length, reset and measurement time | Keep weekly and rolling windows distinct. Do not add percentages across resets or count the same allowance twice through different clients. |
| Pay-as-you-go      | Actual charges by provider, currency and billing period                  | Reconcile against the billing record. A balance or a top-up does not measure usage.                                                         |

For a monthly summary, use a provider’s period total or the difference between cumulative readings within a single uninterrupted cycle. Mark missing readings as unavailable. If the provider only reports a rolling percentage, label its window and leave the monthly total unknown. Keep individual student-plan terms and usage private.

## Turso

The [December 21, 2026 usage audit](https://github.com/developing-today/code/blob/c3c4418a856c801c77f64d586466cfcd57f8702c/doc/living/turso-cloudflare-integration.md) recorded the monthly Scaler plan with overages disabled. At 07:19 UTC, the organisation reported 1,587,508,925 rows read, 4,183,368 rows written, 12.334 GB stored and 61.03 MB synced. These are interim values for the cycle from December 11, 2026 at 20:13 UTC to January 1, 2027 at 05:00 UTC. The audit did not establish an invoice amount.

The audit counted 48 databases. The separate December 24 inventory in [Data stores: the Turso estate](../reference/data-stores.md) counts 46 after the voice and notes stores moved to D1. A change in database count alone does not show the amount saved.

The [migration record](https://github.com/developing-today/code/blob/c3c4418a856c801c77f64d586466cfcd57f8702c/doc/2026-12-23_cloudflare-14866/migration.md) identifies which paths use D1. Check those assignments before attributing a change in Turso usage to a particular application.

## Cloudflare Workers

[The workers](../reference/workers.md) lists the services that can generate traffic. Use account-level usage to measure cost. A registry entry alone says nothing about the number of invocations.

The October 29, 2026 collector snapshot recorded 75,312 requests and 126,527 CPU-ms against Workers Paid allowances of 10 million requests and 30 million CPU-ms per month. These were partial-cycle readings. For a later cycle, check the latest `cloudflare-quota-export` measurement and the plan allowances in the quota view before estimating excess charges.

## LLM monthly usage across the core quotas

The following readings come from the November 23, 2026 registry snapshot (cycle 471). Each row names its measurement window. See [Walls, resets and quota doctrine](walls-and-resets.md) for how limits affect routing.

| Pool / plan                         | Included quota shape                                                                                              | Latest dated usage read (date and age)                                                                                                                                                                                                                                                                                                                                                                                              |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| OpenAI main subscription            | Weekly window, 168 hours                                                                                          | 59% recorded on 2026-11-23 at 12:15 UTC (registry cycle 471).                                                                                                                                                                                                                                                                                                                                                                       |
| Claude Max                          | Plan windows 5h and 7d, plus a dedicated Fable 7d window metered separately (plan-facts, read 2026-11-23)         | Unmeasured at the governing read: gatherer state error at cycle 471, measured 2026-11-23T12:15Z (the Claude plan's state differs across sources — the gatherer error against the last measurement below — which is disagreement D42). Last actual measurement 2026-11-23T03:00Z carried 5h 100% (past its 04:50Z reset on 2026-11-23) / 7d 32% / Fable 28%, resets 2026-11-25T19:00Z — carried figures, not state (read 2026-11-23) |
| Meta Muse API High Usage (one pool) | Token quota, weekly reset (plan-facts, read 2026-11-23)                                                           | Stale: freshest measurement 2026-11-21T04:45Z read weekly 100% resetting 2026-11-23T00:00Z, a reset time past at pack time (2026-11-23); the new window's first clean read had not landed at cycle 471 (read 2026-11-23)                                                                                                                                                                                                            |
| OpenCode Go (four workspaces)       | One shared bucket per workspace; windows 20%/5h and 50%/week of the bucket (verified 2026-10-27, read 2026-11-23) | drewrypope monthly 100%, resets 2026-12-03; popesdrew monthly 100%, resets 2026-12-03; developing-today-0 monthly 100%, resets 2026-12-08; 0x111dev 5h 64% / weekly 66% / monthly 83%, monthly resets 2026-12-18 (registry cycle 471, measured 2026-11-23T12:15Z; 12.4 hours old at pack assembly)                                                                                                                                  |
| ClinePass                           | Windows 5h rolling / weekly / monthly (read 2026-11-23)                                                           | Monthly 100% closed, resets 2026-12-06T14:40Z; weekly and 5h at 0% (registry cycle 471, measured 2026-11-23T12:15Z; 12.4 hours old at pack assembly)                                                                                                                                                                                                                                                                                |
| Open Design Go                      | $10 per 5h and $30 per 7d rolling windows (efficiency plan, dated 2026-10-25)                                     | 7d 100% closed, resets 2026-11-24T11:44Z (registry cycle 471, measured 2026-11-23T12:15Z; 12.4 hours old at pack assembly)                                                                                                                                                                                                                                                                                                          |
| Command Code Go                     | $10 credits/mo included on the Go tier (plan-facts, read 2026-11-23)                                              | Monthly 99.51% (registry cycle 471, measured 2026-11-23T12:15Z; 12.4 hours old at pack assembly)                                                                                                                                                                                                                                                                                                                                    |
| Antigravity                         | Per-family weekly fractions; the Gemini family and the Claude+GPT family wall independently (read 2026-11-23)     | Gemini weekly 1.64% and Claude/GPT weekly 1.64%, resets 2026-11-30T01:41Z (registry cycle 471, measured 2026-11-23T12:15Z; 12.4 hours old at pack assembly)                                                                                                                                                                                                                                                                         |

The free tiers and free catalogues in [The plans we use](the-plans.md) (rows 15–23 and 28, verified 2026-11-23) carry no dated usage percentages in the sources; their shapes are recorded there and no usage figure is stated for them here.

## Pay-as-you-go, separately

Pay-as-you-go is the second bucket, and it stays fenced. The standing rule is never funds (POOL MAP, read 2026-11-23), and the measured reason for the fence is dated: on 2026-10-25 a Meta plan burn spilled $20.00 plus $3.91, $23.91 in total, onto pay-as-you-go charges, with a third $20.00 charge on 2026-10-26 (registry, read 2026-11-23). Against that standing rule, the sources record one standing reserve and three TEMPORARY tails.

The standing reserve is DeepSeek direct (api.deepseek.com, balance-funded). Its role: the pay-as-you-go reserve for when every plan is used up — never a routine route and never an agent default (registry provider facts, read 2026-11-23). Routine DeepSeek comes from plan routes (ClinePass, Open Design, OpenCode Go). Its one dated balance read in the sources is ¥43.82 (registry cycle 404, dated 2026-11-10) — 13 days stale at this chapter's date (2026-11-23), recorded as visibility only.

The three TEMPORARY tails are Drew's dated exception, ordered 2026-11-23 13:20 CST and TEMPORARY until he lifts the order (standing-rules record, read 2026-11-23). Each tail sits last in its pool, behind every plan and free leg, and exists to catch fall-through traffic only after the included allowances are spent:

- **DeepSeek direct pay-as-you-go** — added last in the DeepSeek pool (order, 2026-11-23). This is the standing reserve door above, seated as a tail for the duration of the order.
- **Claude pay-as-you-go Haiku, low** — added last in the Claude pool (order, 2026-11-23).
- **OpenAI pay-as-you-go Luna, low** — added last in the OpenAI pool (order, 2026-11-23).

No other pay-as-you-go balance is stated in this chapter: the sources date-stamp no balance for the Claude or OpenAI tails, and none is given here.

## Student plans

ChatGPT and Mistral student plans are included in [The plans we use](the-plans.md).

Sources. LLM evidence pack, `~/workspace/pm-book/survey/llm-evidence.md` §1 and §4 (assembled 2026-11-23), and the sources the pack names: REG (provider-quota-registry.md, cycle 471 gatherer measured 2026-11-23T12:15Z, read 2026-11-23), FREE (free-census-2026-11-23.md, dated 2026-11-23); the #13844 Turso audit (live Turso API read 2026-11-23 at 23:05Z, merged through PR #13845) as recorded in `~/workspace/pm-book/coverage-ledger.md` Table B and the gap summary (census date 2026-11-23) and `~/workspace/pm-book/turso-estate-list.md` (settled 2026-11-23); PM-SURVEY survey file `apps.md` §27 (census date 2026-11-23); the stewardship quota view (`quota-view.md`, built 2026-10-25; Cloudflare collector update dated 2026-10-29; its older OpenAI main fee record, $100/mo from records dated 2026-10-20, is superseded by the registry's $200/mo record dated 2026-11-10 and is not used in this chapter).
