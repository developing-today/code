# D1/D3 source contracts required by D4

- **Program:** developing-today/code#9399.
- **Status:** design-only source-integration proposal for D4 implementation planning; no runtime behavior, provider values, or trial results are adopted here.
- **Purpose:** make the D1 and D3 contracts consumed by D4 available on main, without importing the preserved research corpus or changing its draft source PRs.
- **Sources:** D1 draft PR #19550 at `6d5d3f2b247824040be5bcb2f64f1719dc297ea3`; D3 draft PR #19507 and preserved design commit `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`; binding architecture decisions AD1–AD9 in that commit's `main.md`.

## D1 — effort tiers and model identity

1. Callers use canonical tiers `low`, `medium`, and `high`. Until a separate rung is implemented, `xhigh`, `max`, `ultra`, and `fast` normalize to `high`; unknown names fail validation.
2. `medium` preserves each selectable pool member's current effective behavior. Its label does not claim that the provider's native variant is named `medium`.
3. `low` and `high` are keyed overlays on the medium member set. An absent mapping inherits medium and records `inherited-medium`; a complete alternate member list is explicit when scaling differs.
4. Resolution identity is `(provider, door, model, canonical tier) → exact native variant`. Unsupported tiers are skipped or rejected as `unsupported-tier`; silent remapping is prohibited. Historical remaps must be declared with reason and provenance.
5. Cross-pool equivalence is explicit data with a quality band and provenance, never a provider-name alias. Effective context limits use the strictest known applicable cap for input, output, cache, and total; unknown limits remain `null`, never zero or unlimited.
6. A consumer pool is selectable by callers and resolves all three tiers. A measurement-only route is experimental and not selectable; its fixed arms and assignment belong to D4.

D4-S1 and D4-S4 consume these identity and eligibility rules. D1 defines the mechanism; it does not supply empirical low/high provider values.

## D3 — measurement and provenance

1. The stats store extends the route/session ledger with append-only facts: `fact_attempt`, `fact_session`, `fact_turn`, `fact_tool_call`, `fact_decision`, `fact_outcome`, and `change_marker`. A trial attempt carries its stable trial/revision/arm attribution and exact pool, requested tier, provider/door, model, and native variant.
2. Wall, error, retry, and fallback outcomes stay separate. A quota wall is not a model failure and does not count as a conditional model response.
3. Cost basis is `recorded`, `subscription-zero`, `derived-aa`, or `unknown`. Unknown is not zero. Paid cost and list-equivalent estimates are separate values and separate claims.
4. Model identity is Type-2/versioned. Provider-served variants (including DeepSeek naming variants and Luna 6 versus 6.1) remain distinct until an explicit equivalence is supported. A variant change gets a `change_marker` with expected and measured deltas.
5. Quantiles carry `n`, method, and sketch error (`nearest_rank_v1`, `alpha`). A p90 below `n=100` and p99.9 below `n=1000` are unresolved; neither supports a latency guarantee.
6. D3 owns outcome fact storage; D6 owns outcome-label meaning and capture. Without usable D6 labels, D4 may report technical measures but cannot claim quality equivalence or dominance.

D4-S2 through D4-S5 consume these measurement, identity, and source-discipline rules. The preserved 14-day D4 aggregate remains retrospective inventory only, not randomized trial evidence.

## Version boundary

- **V2:** record and export full-granularity facts and fixed-arm trials; no automatic configuration promotion.
- **V3:** measured recommendations require at least 14 days of D3 events and D6 outcome coverage for the stated population. Insufficient sample or missing outcomes remains `inconclusive` or `technical-only`.
- **V4:** bandit allocation stays out of scope until a reviewed safe set exists; a bandit never makes the adopt/reject decision.

D4 runtime children may consume these interfaces only after this source contract and D4's settled trial contract are available on main. The original D1 and D3 draft PRs remain the detailed design history and are unchanged by this proposal.

## Change log

- 2026-12-04: integrated the D1/D3 interface contracts required by D4 as one source-only design record so issue handoff can name on-main contracts and dependencies. No runtime implementation, tier values, trial results, or provider configuration are included.
