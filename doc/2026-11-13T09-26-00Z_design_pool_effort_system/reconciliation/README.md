# #9399 map reconciliation

## Source snapshot

- Code main used for the earlier D1/D2/D4 source scans: `b269d9a48c81ce23bb9effe3899d5c67154ce9ea`. D3 current-source recheck: `37312a3dd35fac1751f7990b3e49102ed7670b2a`.
- Current OpenChamber fork main used for source-path inspection: `3722679a03adf97feaf38cb2c8cfb4f9923a3ec5`.
- Current OpenCode fork main used for the D2 switch research/guard paths: `187ca48cb11dd9869762143b4c8f9e9e99962e4b`.
- Preserved design and source statement inventory: PR #19507 head `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`. Its branch and PR head were not changed.
- D1 source/map landed in PR #19550 (merge `f7d3d7c97211257d760445d395f55ba97d081429`); D4 map reconciliation landed in PR #19980 (merge `b65d6800d95d0a17cccb659f01dac52dfaddf0fd`).
- D1-S1 canonical route-tier resolution is complete in OpenCode PR #3017 at `187ca48cb11dd9869762143b4c8f9e9e99962e4b`.

## Completed slice

[`inventory/statement-map-reconciliation.json`](../inventory/statement-map-reconciliation.json) maps the 60 source rows assigned to issue-backed D1-S1 through D1-S4 and D4-S1 through D4-S5 to their current native issues, queue task IDs/statuses and merged implementation PRs where present. The receipt carries the exact statement ID, source line and phrase from the preserved inventory. Its oracle checks the ID and phrase against the 366-row source; IDs are unique, while exact phrases are not (365 distinct phrases, with `add labels` shared by S8.6 and S8.9).

At filing, 62 source rows had any historical `existing_issues` reference and 304 had none. This receipt adds current implementation-issue links for the settled D1/D4 slices; historical `related` references are not treated as coverage. D1-S5 remains evidence-contingent and has no issue or queue task.

## D2 current-source map

[`slices/D2-slices-reconciled.json`](../slices/D2-slices-reconciled.json) maps all 18 preserved D2 slices to current source files, tests, dependencies and dispositions across code, OpenChamber and OpenCode. The `defaults.js`/`runtime.js`/`store.js` names in the preserved design are now `defaults.ts`/`runtime.ts`/`store.ts` in OpenChamber; the existing route docs and Vitest files are also identified.

The current OpenChamber source has five built-in categories. `docs` and `ops` are absent. The map records them as built-ins with no default model, variant or agent; a model-less category uses the configured fallback pair. The preserved prose criteria exceed the current 200-character limit, so the D2-S5 issue uses concise one-line versions. `runtime.test.js` already uses a custom category ID `docs`; the D2-S5 task therefore requires a field-preserving migration before reserving the ID as a built-in. Code main was rechecked at `b269d9a48c81ce23bb9effe3899d5c67154ce9ea`; intervening PM, backup, Fleet queue, and documentation changes did not touch the mapped D2 code paths.

Only D2-S5 is ready for implementation now. Native issue [developing-today-forks/openchamber#3189](https://github.com/developing-today-forks/openchamber/issues/3189) and live queue task `27619` were created together in `repo-health-openchamber-pilot`; the task was claimed by `agent-next-19-local` at the 2026-12-05T09:37:45Z readback. D2-S1/S10 live probes, D2-S12's machine trial, and slices blocked by the D6 record contract or D2 prerequisites remain deferred in the map; no issue was created for those items.

## D3 current-source map

[`slices/D3-slices-reconciled.json`](../slices/D3-slices-reconciled.json) reconciles all 14 D3 slice IDs from the preserved stats-store design against current read APIs, the aggregator, the D1/D3 bridge, existing Fleet/mcpx ledgers, and the D6 boundary. The D3 source head is code main `37312a3dd35fac1751f7990b3e49102ed7670b2a`; OpenCode fork main is `187ca48cb11dd9869762143b4c8f9e9e99962e4b`; preserved D3/D6 designs remain pinned to PR #19507 head `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`; the D1/D3 source bridge is PR #19787, merge `4ea0e9b4e79702bd8b2fd0ab2a41fae2b9c6b8fc`.

Only D3-S5 is issue-ready: [#20124](https://github.com/developing-today/code/issues/20124) and live task `27626` were created together in `repo-health-code-pilot`. The slice ports the stdlib mergeable-statistics oracle and its fixed-seed runner; it needs no live data or provider calls. The D3-S1/S4/S6/S9 source/export chain is blocked because current OpenCode APIs do not expose every row grain needed by the preserved design: route attempts are paged but redact credential/quota fields, route decisions are not paged, and session activity is aggregate-only. Current aggregator code consumes the server APIs and local Fleet/mcpx ledgers; it no longer reads `opencode.db` directly. DuckDB is not installed or declared on this host.

The producer issues #9373 and #9374 are closed and their versioned ledgers are already read by the aggregator; their D3 fact-store integration remains tied to the row-level source contract. D3-S3/S7 are deferred because AA price data is host-local and unversioned and D1 pool overlays are still in progress. D3-S11 names the shared boundary explicitly: D3 owns outcome/link storage shapes, D6 owns outcome meanings and capture, and D5/D6 own `decision_record`; the existing #2072 `outcome-attribution.ts` shape is separate. D3-S14 remains contingent until a concrete consumer path exists. No D3 issue was opened for live research, provider probes, or unversioned local data.

## D6 current-source map

[`slices/D6-slices-reconciled.json`](../slices/D6-slices-reconciled.json) maps the 20 D6 slice IDs that the preserved outcomes-and-review design names (S1-S17, S19, S23, S24) against code main `4244cd6d4f47495758279b1aafc1f2456599a1aa` and OpenCode fork main `c1f71845d2deca77f6c99d8d8c1f83fa97edd2c0`. The design says it wrote `slices/D6-slices.json`, but that file is not on the #19507 head, so the list is rebuilt from the design text; S18 and S20-S22 are never named and are not invented.

Only D6-S7, the outcome label registry, is issue-ready: [#20677](https://github.com/developing-today/code/issues/20677) and live task `27869` were created together in `repo-health-code-pilot`. Label meanings are D6-owned on both sides of the D3 boundary, so the registry needs no storage decision. The design prose says thirty-three labels; its table lists 34, and the issue follows the table.

What the current sources changed:

- **Decision record (S1-S5):** the fork has `route_decision` and `route_attempt` only. D5-S02's `pool-walk.ts` records a different leg-outcome vocabulary from D6's `decision_leg.outcome`, and no D5 executor slice that writes records exists. These wait on one D5/D6 leg vocabulary.
- **Feedback and outcome storage (S6, S8, S14, S15, S19, S24):** D3's map claims `fact_outcome`/`fact_link`/`fact_feedback` storage; the D6 design defines its own Turso tables. One storage contract must be chosen, and D3-S11 waits on the same choice.
- **Reprioritize (S17):** `repo-queue reprioritize`, its broker validation, `task_history` priority rows and GitHub sync already exist. Only a `/queue` control remains.
- **Trailers (S9):** main mostly squash-merges, so the design's merge-commit premise is out of date.
- **AGENTS.md pointer (S13):** the index is 7,981 of 8,000 bytes, so the pointer no longer fits, and the commands it would document do not exist.
- **`outcome_report` tool (S12):** no in-scope repo ships `trail_add`, so Q6 stays open.
- **Search filters (S16):** independent of D6 storage and the likely next ready slice once the terminal definition and roadmap annotation source are checked.

## Remaining work

This is one staged slice, not completion of #20096 or #9399. The other 306 source rows remain outside this receipt, including rows whose historical references need live-state review. D2-S5 is mapped and queue-covered; the other D2 probes, trial, and dependent slices remain deferred as recorded in the map. D6 is now mapped; its remaining slices wait on the D5/D6 leg vocabulary and the D3/D6 storage contract recorded in the D6 map. Next continue the remaining statement reconciliation. Keep #19507 open/draft and #9399 open under its epic guard until their remaining acceptance criteria are met.

## Verification

- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/inventory/statement-map-reconciliation.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D1-slices.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D4-slices.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D2-slices-reconciled.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D3-slices-reconciled.json`
- A source comparison verifies all 366 IDs are unique, the receipt's IDs and exact phrases match the source inventory, and all receipt mappings point to D1/D4 issue and queue records.
- D2 source paths were read at the three heads recorded above; D2-S5 issue #3189 is linked to live task 27619.
- D3 API and producer paths were read at the source heads in the map; D3-S5 issue #20124 is linked to live task 27626.
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D6-slices-reconciled.json`
- D6 source paths were read at the two heads in the D6 map; D6-S7 issue #20677 is linked to live task 27869.
- `git diff --check`

No runtime code, provider calls, settings, or historical design branch were changed.
