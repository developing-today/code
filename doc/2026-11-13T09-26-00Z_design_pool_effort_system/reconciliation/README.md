# #9399 map reconciliation

## Source snapshot

- Current code main used for this pass: `b269d9a48c81ce23bb9effe3899d5c67154ce9ea`.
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

## Remaining work

This is one staged slice, not completion of #20096 or #9399. The other 306 source rows remain outside this receipt, including rows whose historical references need live-state review. D2-S5 is mapped and queue-covered; the other D2 probes, trial, and dependent slices remain deferred as recorded in the map. Next publish issue-ready D3 and D6 maps against the landed D1/D3 and D5 contracts, including their shared outcome schema boundary, then continue statement reconciliation. Keep #19507 open/draft and #9399 open under its epic guard until their remaining acceptance criteria are met.

## Verification

- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/inventory/statement-map-reconciliation.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D1-slices.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D4-slices.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D2-slices-reconciled.json`
- A source comparison verifies all 366 IDs are unique, the receipt's IDs and exact phrases match the source inventory, and all receipt mappings point to D1/D4 issue and queue records.
- D2 source paths were read at the three heads recorded above; D2-S5 issue #3189 is linked to live task 27619.
- `git diff --check`

No runtime code, provider calls, settings, or historical design branch were changed.
