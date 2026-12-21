# D4 — Trials, dominated-model replacement, variant splits, and provider coverage

- **Program:** developing-today/code#9399
- **Themes:** T7 (low-tier extrapolation), T8 (trials and dominated models)
- **Status:** settled D4 design contract for implementation planning; D1 and D3 remain source contracts, and no runtime routing, provider configuration, production trial, or implementation child issue is created by this record.
- **Inputs:** brief §§4–8; D1/D3 implementation source contract now on main at `designs/D1-D3-source-contracts.md` (merge `4ea0e9b4e79702bd8b2fd0ab2a41fae2b9c6b8fc`); program architecture decisions AD1–AD9 in `main.md` at preserved branch `design/pool-effort-system` commit `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`; detailed D1 effort-tier draft PR #19550 head `6d5d3f2b247824040be5bcb2f64f1719dc297ea3`; detailed D3 stats-store draft PR #19507 head `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`; R1 trial methodology §§4.4–4.5; the preserved D4 observation prototype `research/prototypes/d4-measured-14d.json`.

## 0. Decisions

1. **A trial is evidence for a possible configuration change, not a router.** Every trial is registered before assignment, runs only inside a safe set, records its control and treatment arms, and ends in `adopt`, `reject`, `inconclusive`, or `stopped`. A completed trial never edits a pool automatically. A later configuration PR cites the trial and retains a revert path.
2. **Use D1's canonical tier and exact provider/door/model mapping.** `low`, `medium`, and `high` are the comparison vocabulary; native effort strings are separate data. An unsupported tier, undeclared remap, or unknown model/variant is not a comparable arm. A missing low/high overlay inherits the medium baseline; D4 cannot invent an equivalence.
3. **Never send trial traffic to a 100%-walled leaf.** Quota walls, provider errors, and successful attempts are recorded separately. A walled skip is not a failed model response and is never used to inflate the candidate's sample count.
4. **Use fixed, pre-registered allocation and a planned decision test.** Bandits may propose allocation only inside an already approved safe set in a later version; they do not make the swap/keep decision. The default trial uses blocked random assignment at the task/session root, with all descendants inheriting the same arm.
5. **Quality is a required guard.** If D6's outcome record is unavailable for a population, D4 may publish operational availability, latency, and cost observations but cannot claim quality equivalence, dominance, or authorize a replacement.
6. **Insufficient evidence means no change.** If the sample target is not reached by the registered review date, the result is `inconclusive`; keep the control and report the coverage gap. Never convert a low-volume result or AA extrapolation into a measured mapping.

## 1. Scope and boundaries

D4 turns brief §7's model/effort examples and §8's testing plan into a repeatable, auditable way to answer: _is this candidate safe and cheaper-or-better for this pool and workload?_ It owns trial arms, eligibility, assignment, comparison, provider/model/variant coverage, dominance proposals, stopping, and the evidence that D1's low/high rows may cite.

D4 does not change D1's tier resolver, pick provider values, change category routing, create a bandit, write provider credentials, or launch a production model trial. D4's first release is a proposal/report path with an explicit allowlist. Traffic assignment and rollout are separate implementation slices, and all adoption is through a reviewed configuration change. Existing consumer pools and their medium behavior remain unchanged while trials run.

**Version boundary.** V2 may collect pre-registered, fixed-arm trial evidence and produce a human-readable result. V3 consumes at least 14 days of D3 data and D6 outcome labels to recommend measured low/high mappings. V4 may allocate with a bandit only inside a reviewed safe set. D4 has no authority to skip those gates.

## 2. Inputs and what the evidence can prove

### 2.1 D1: canonical comparison identity

D1 PR #19550 defines consumer pools separately from measurement routes. A trial route is not advertised as a selectable low/medium/high pool. Every arm identifies `(pool, canonical_tier, provider, door, model, native_variant)`; it records the resolved member list and the exact requested and native variants. The current medium mapping is the control unless the trial explicitly tests another baseline. Unsupported tiers and silent remaps are excluded before assignment.

Cross-pool equivalence is a quality band with provenance, not a string alias. `measured`, `extrapolated-from-AA`, `aliased`, `observed-current`, and `proposed` are distinct statuses. Only a passed D4 trial can label a row `measured` for its stated population, time window, and variant.

### 2.2 D3: measurement and cost contract

D3's planned stats store extends `route_attempt`, `route_decision`, `session_v2`, and `session_message`; it carries a Type-2 model dimension, `change_marker`, and append-only outcome/link facts. D4 requires the attempt's pool, provider/door, model, native variant, requested tier, event time, wall/error status, and a `trial_id`/arm attribution. D6 owns the meaning and capture of correctness/outcome labels; D4 must not infer correctness from a successful HTTP response or a completed tool call.

Cost reports preserve D3's `cost_basis`: recorded, subscription-zero, derived-AA, or unknown. Unknown cost stays unknown. A list-equivalent price and a paid amount are not interchangeable; a trial comparing subscription and PAYG arms states which one is primary and reports the other separately. A candidate with no usable cost basis cannot claim a cost win.

Quantiles always carry `n`, `quantile_method`, and `alpha`. D3 says to mark p90 unresolved below `n=100`, and p99.9 unresolved below `n=1000`; do not turn a small-sample p99.9 into a latency promise. Wall rate and conditional success rate are both shown: `cond_rate` alone hides quota-wall exposure.

### 2.3 Preserved observation prototype

The preserved `d4-measured-14d.json` has 156 provider/model/variant groups, 27 provider names, 20 model names, and 7 variant labels. The group `n` values sum to 610,520 attempts and the `walled` counts sum to 50,074. Some groups have `n=1`; `cond_rate` and timing medians vary widely. This is a retrospective aggregate, not a randomized comparison, task-quality score, or trial assignment record. Use it to seed the candidate inventory and identify instrumentation gaps only. It cannot certify a replacement or a provider equivalence.

The same snapshot uses raw provider names and old model variants. For example, it contains `deepseek-v4-1-flash-1017` and `deepseek-v4.1-flash`; no `1107` key appears. Keep these as distinct versioned identities until the current catalog and provider mapping prove otherwise. Luna 6 and Luna 6.1 are likewise separate variants when present.

## 3. Trial record and lifecycle

A pre-registration is immutable after the first assignment. Amendments create a new revision and explain why the original stopped or changed. Minimum record:

| Field      | Required content                                                                                                                                                   |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Identity   | stable `trial_id`, revision, owner, creation time, and pre-registration reference                                                                                  |
| Population | pool, canonical tier, task class, sensitivity/permission class, context-size bucket, time window/peak state, and cache state                                       |
| Arms       | one control and one or more treatments; exact provider/door/model/native variant; D1 rung/provenance IDs; per-arm limits                                           |
| Hypothesis | primary quality metric, non-inferiority/equivalence margin, minimum useful cost-per-success change, secondary metrics, and expected direction                      |
| Safety     | same authorization/data class, provider health and quota eligibility, maximum exposure, per-trial spend cap, rate cap, and stop/revert criteria                    |
| Assignment | assignment unit, stratum keys, allocation plan, randomization method/seed or assignment-event reference, and treatment exposure cap                                |
| Analysis   | baseline estimate, sample-size calculation and assumptions, planned looks, window, review date, minimum outcome coverage, and unresolved-data handling             |
| Provenance | D1 config hash, D3 schema/export version, AA batch/version/test date when used, model/variant identity, and relevant `change_marker` IDs                           |
| Outcome    | final result, arm-level `n`, exclusions/walls, confidence bounds, cost basis, reviewer note, and an explicit `adopt`/`reject`/`inconclusive`/`stopped` disposition |

Lifecycle is `draft → preregistered → eligible → canary/shadow (if required) → randomized → complete | inconclusive | stopped → reviewed`. A change to population, arm identity, tier, prompt, outcome definition, or safety limit after assignment starts a new trial revision. The trial cannot be silently reused for a different model variant or provider.

## 4. Eligibility and safe-set gate

Before a candidate can receive a live assignment, the trial evaluator verifies:

1. **Policy parity:** control and candidate are both authorized for the same sensitivity and data class. A candidate cannot broaden a route's permissions, add a provider fallback, or receive data the control may not send.
2. **D1 resolution:** both arms have a current model/door record and exact native variant for the canonical tier. Unknown, unsupported, or silently remapped arms are ineligible.
3. **Provider health:** no 100%-walled arm is attempted. Quota-walled, authentication, transport, invalid-request, and model failures remain separate outcomes. A previously unseen candidate needs an explicit health/auth preflight; lack of history is `unknown`, not `healthy`.
4. **Quota and cost budget:** no arm may exceed its pre-registered request/token/spend cap. Quota use is a stratifier and safety observation, never a reason to route to a wall.
5. **No sensitive shadow bypass:** shadow execution is allowed only when the candidate is authorized for the same input. Shadow outputs are never shown to the user and do not count as a quality win.
6. **Coverage:** the trial's population and stratum are narrow enough to interpret. No unbounded “all models” experiment; all active candidates and exclusions are enumerated in the registration.

Eligibility is rechecked at assignment time. If it fails later, stop new treatment assignments, preserve existing outcomes, mark the trial `stopped`, and retain the control mapping.

## 5. Assignment and exposure

The default unit is a root task/session, not an individual turn. A task is randomized once within its stratum; all child sessions inherit the same arm. This prevents a session from carrying a warm prefix/cache or partial work across models and corrupting the comparison. Do not interleave turns of a single session unless a separately registered test proves the arms exchangeable.

For arms already inside the safe set, use permuted blocks within `(pool, canonical_tier, task_class, context bucket, peak/off-peak, cache state)`. The default analysis allocation is balanced 1:1 to reach the pre-registered sample size efficiently. A trial that needs extra safety uses a staged canary first; the canary has its own exposure cap and must pass the recorded safety criteria before the balanced stage begins. Ratios, caps, stage transitions, and any shadow cohort are fixed in the pre-registration.

Assignment is stored before the request dispatches and is append-only. The attempt record or its D3 tag assignment carries `trial_id`, revision, arm, stratum, assignment time, and decision source. A failed or walled request remains in the assigned arm; it is not reassigned or dropped. Retries and fallback legs link to the original assignment and are reported separately from first-attempt outcomes.

## 6. Measures and source discipline

### 6.1 Primary quality and safety

The primary quality metric is the pre-registered task outcome, sourced from D6's append-only outcome records (correctness and usefulness gauges, with the task/session link). Missing labels are reported as missing; they are not scored as success, failure, or omitted from the denominator without an explicit rule. Until D6 outcome capture is available for the trial population, the result is `technical-only` and cannot support a quality-equivalence or replacement claim.

Operational safety measures include attempt success, provider errors by tag/status, wall rate, retries/fallbacks, user-visible completion, and policy incidents. `cond_rate` is always paired with the wall count and assigned population `n`.

### 6.2 Cost and resource measures

Report paid cost per successful outcome where D3 has a reliable basis, plus list-equivalent cost separately. Include tokens in/out/cache, retries, per-arm request count, quota deltas, and the total experiment cap. Unknown cost is not zero. A derived-AA estimate is labelled and cannot be presented as measured billing.

### 6.3 Latency and workload class

Report time-to-first-token and response time at p50/p90/p99 (and p99.9 only when the D3 sample floor is met), every quantile with its `n`. Pre-register latency limits only for latency-sensitive pools (`small`, `speed`, `scout`); background and specialist pools do not reject a candidate merely for being slower unless that trial declares a user-visible limit. Workload class and context length must match the claim being made.

## 7. Analysis, margins, and dominance

Every registered trial chooses one primary quality test and a cost/speed objective before any assignment. The D4 default is a one-sided non-inferiority decision on task success, plus cost-per-success comparison; the default broad-workload quality margin is 5 percentage points. Critical or sensitive classes use at most a 2-point margin. A trial may choose a stricter margin; it may not widen its margin after data is seen.

R1 §4.4.2 gives the planning approximation for two success proportions at two-sided α=0.05 and 80% power. At a 90% baseline it requires about 431 observations per arm to resolve a 5-point difference and about 3,207 per arm for a 2-point difference. Recompute `n` from the trial's baseline and margin; these examples are not universal constants. The 14-day window is the minimum normal observation window, not a substitute for `n`. A pool that cannot reach `n` is reported `inconclusive` and retains its control.

Default decision schedule is one final efficacy analysis at the pre-registered sample target. If early analysis is necessary, pre-register 2–3 group-sequential looks with an alpha-spending rule; continuous fixed-horizon p-value peeking is invalid. Safety stops (policy breach, severe regression, quota wall, budget cap) are allowed at any time and are recorded as `stopped`.

A model is **dominated** only within the same eligible pool/population when a candidate:

- passes the non-inferiority test for task quality (or is superior on the primary quality metric);
- improves cost per successful outcome by the pre-registered useful margin; and
- satisfies any pre-registered latency, reliability, and quota constraints.

A point estimate alone, an AA-only score, a single successful run, or a small/underpowered group does not establish dominance. The 5-point default (or at most 2 points for critical/sensitive classes) is a within-population quality margin, not a universal cross-model equivalence constant. Cross-pool equivalence is an explicit D1 quality band supported by D4 evidence from the stated population and window, not a result of comparing provider names or raw benchmark scores. A D4 result can support a proposed band only for the exact tested model/variant, tier, workload, provider/door, and measurement window; D1 review must record its provenance and limits.

## 8. Provider, model, and variant coverage

Coverage is tracked for each current `(consumer pool, canonical tier, provider, door, model, native variant)` cell. Each cell has one status: `not-tried`, `scheduled`, `active`, `measured`, `inconclusive`, `ineligible` (with reason), or `retired`. The coverage report lists the denominator of eligible cells, the cells tested in the review window, last evidence date, sample size, and missing cost/outcome fields. Provider-coverage claims use only eligible cells; a provider with a 100% wall or a policy-ineligible endpoint is not “under-used” and is not forced into the trial.

The trial planner prioritizes (a) safe models never tried, (b) current low/high rows lacking measured support, (c) suspected dominated candidates, and (d) variants whose identity changed. It uses deterministic round-robin order within priority and records the selection reason. A coverage report may recommend the next trial; it never writes route configuration or silently routes traffic.

Variant identity includes the provider/door and the exact model/variant string. DeepSeek `deepseek-v4-1-flash-1017` and `deepseek-v4.1-flash` are distinct observed IDs; `1107` has no key in the preserved 14-day prototype. Luna 6 and 6.1 remain separate if the current catalog serves them separately. New variant splits create D3 Type-2 model rows and a `change_marker`; results are not pooled across variants without a registered equivalence test.

Related existing work is evidence, not full D4 coverage: #9018 and #9381 are closed effort trials; #6972 is an open Beam/AA flag. D4 maps the broader trial and coverage statements below and does not duplicate those issue scopes.

## 9. Drift checks

Before registration and before every assignment batch, compare the pinned D1 config hash, consumer-pool/tier/member catalog, provider/door/model/native-variant identity, D3 schema/export version, AA batch/test date, D6 outcome definition, and provider health/quota state with the values in the registration. Store the observed versions and check time with the trial. Recheck quota walls, provider identity, exposure/spend caps, and policy eligibility at assignment time; recheck the full version set at each planned analysis look and before final review.

A changed D1 mapping, D3 schema, D6 label definition, provider/model/variant identity, or population-affecting routing window invalidates comparability for new assignments. Stop treatment assignment, preserve prior observations, and close the registration as `stopped` or `inconclusive`; create a new revision and recalculate its target before continuing. AA price/score refreshes are recorded as drift and may update the descriptive AA comparison, but cannot silently change the live arm identity or retroactively alter the primary outcome. A drift report includes fields changed, first-seen time, affected strata, and whether the original estimate remains interpretable.

## 10. Rollback and promotion

A trial has a recorded maximum exposure, spend budget, and end time. Stop new treatment assignments immediately on a policy/authorization mismatch, a 100% wall, a budget cap, a provider identity/variant mismatch, or a pre-registered harm boundary. Preserve all assigned attempts and label the result `stopped` or `inconclusive`; never erase adverse evidence.

A successful trial produces an append-only result and `change_marker` with expected and actual deltas, sample size, margin, AA/D3 versions, cost basis, and review. A separate reviewed configuration PR proposes the exact D1 overlay or equivalence row and links the trial ID. The PR keeps the old mapping as the rollback target and identifies the next review date. No unattended promotion occurs in D4; V4 bandit allocation is outside this design.

## 11. Assumptions and open implementation inputs

- The preserved 14-day prototype is a dated baseline, not current live truth. Each implementation slice must refresh the route catalog, provider/door health, AA version, and cost basis before a trial.
- The prototype has no randomized control arm or D6 correctness labels. Its `n`, wall counts, `cond_rate`, and timing medians seed coverage and instrumentation only.
- The per-arm `n` calculation is based on R1's two-proportion approximation. Continuous cost-per-success and paired task designs need their own preregistered variance/power calculation; no fixed margin is fabricated here.
- D3's cost/dimension/rollup contract and D6's outcome record must be stable before a quality-based replacement evaluator runs. Until then, reports are descriptive only.
- Exposure ratios and cost caps are chosen per trial from its risk and budget. The default 1:1 analysis allocation applies only after any canary, when both arms are in the safe set.

## 12. Source-statement coverage (T7/T8)

The preserved `statement-map.json` has 18 T7 and 21 T8 statements (39 total). Each row below retains its exact source phrase and ID. Thirty-five rows have no existing-issue mapping; the four related mappings remain labelled as related evidence and do not replace D4 coverage.

| ID    | Exact source phrase                                                                                           | D4 destination / related issue |
| ----- | ------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| B7.1  | In low, use or prefer:                                                                                        | §§4, 8                         |
| B7.2  | DeepSeek off-peak                                                                                             | §§4.2, 8                       |
| B7.3  | Luna 100k                                                                                                     | §§4.2, 8                       |
| B7.4  | the OpenAI equivalent at 388k                                                                                 | §§4.2, 7, 8                    |
| B7.5  | free models/providers                                                                                         | §§4, 8                         |
| B7.6  | lower effort                                                                                                  | §§4.2, 5                       |
| B7.7  | where appropriate: cost-efficient, and the level of up/down in score, cost, and real data where we have it    | §§6, 7                         |
| B7.8  | Extrapolate where our scores differ from AA in cost, success, or speed                                        | §§2.3, 6, 7; related #6972     |
| B7.9  | OpenAI is much cheaper on small models                                                                        | §§2.3, 6                       |
| B7.10 | punishes effort above high significantly (relevant per model)                                                 | §§6, 7                         |
| B7.11 | off-peak or low context can be heavily valuable                                                               | §§4.2, 5, 6                    |
| B7.12 | no AA score other than inferring from a mirror pair                                                           | §§2.3, 6, 8                    |
| B7.13 | all Claude may cost way more per %-dollar than AA scores would expect                                         | §§2.3, 6, 7                    |
| B7.14 | a provider may in real life be much slower or faster than benchmarks imply                                    | §§2.3, 6                       |
| B7.15 | that doesn't matter in background or specialist                                                               | §§6.3, 7                       |
| B7.16 | but might for speed or scout                                                                                  | §§6.3, 7                       |
| B7.17 | cost efficiency is king in workhorse                                                                          | §§6.2, 7                       |
| B7.18 | if a model is much slower or only a little dumber with real cost savings, switch                              | §§7, 9                         |
| B8.1  | Schedule tests for models we never tried                                                                      | §§3, 8; related #9018, #9381   |
| B8.2  | like the Luna test                                                                                            | §§5, 8; related #9018          |
| B8.3  | round-robin cheaper-or-better trials depending on appropriateness                                             | §§3, 5, 8                      |
| B8.4  | Usually aiming for cheaper                                                                                    | §§6.2, 7                       |
| B8.5  | sometimes parallel or sensitive                                                                               | §§4, 5, 9                      |
| B8.6  | small summit deviations                                                                                       | §§4, 5, 9                      |
| B8.7  | too much expense in small could have outsized impact                                                          | §§4, 6.2, 9                    |
| B8.8  | Try replacing clear successors or dominated models                                                            | §7                             |
| B8.9  | slower, dumber, and more expensive than an alternative                                                        | §7                             |
| B8.10 | across same or all providers                                                                                  | §8                             |
| B8.11 | ensure all providers are adequately used                                                                      | §8                             |
| B8.12 | Maybe almost all places with DS Flash should only use that                                                    | §§4.2, 8                       |
| B8.13 | only places with the best Luna quota or worst DeepSeek-Flash quota get DS Flash as last resort in other pools | §§4, 5, 8                      |
| B8.14 | to increase provider options per pool                                                                         | §8                             |
| B8.15 | Aim for best dollar efficiency where all tasks are possible and as cheap as can be                            | §§6.1, 6.2, 7                  |
| B8.16 | not caring about speed except in small, speed, and scout                                                      | §§6.3, 7                       |
| B8.17 | Add Beam on fast roads                                                                                        | §§4, 8; related #6972          |
| B8.18 | where it isn't stealing useful DS Flash (etc.) quotas                                                         | §§4, 8, 9                      |
| B8.19 | Make a testing plan                                                                                           | §§3, 5, 8; related #9018       |
| B8.20 | trial many/most major models at 2+ effort levels                                                              | §§3, 8                         |
| B8.21 | where the efforts' price efficiency, cheapness, and scores align                                              | §§6, 7                         |

## 13. Change log

- 2026-12-04: first D4 trial/coverage design from the source brief, D1/D3 contracts, R1 methodology, and preserved 14-day prototype. No provider values or runtime changes adopted.
- 2026-12-04: review pass found no actionable PR feedback; the automated PR reviewer skipped the bot-authored PR. Rechecked D1 draft PR #19550 at `6d5d3f2b247824040be5bcb2f64f1719dc297ea3`, D3 at preserved commit `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`, and all 39 source-statement mappings. D4's evidence and safety boundaries are settled; future changes can revise them through a reviewable design PR.
- 2026-12-04: linked the on-main D1/D3 source contract bridge (merge `4ea0e9b4e79702bd8b2fd0ab2a41fae2b9c6b8fc`) while retaining the draft PRs as detailed design history.
