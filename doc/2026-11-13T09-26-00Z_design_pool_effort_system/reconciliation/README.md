# #9399 map reconciliation

## Source snapshot

- Current code main used for this pass: `088c917a91c4ff0a973f8644a5a2ff0a3b9178da`.
- Current OpenChamber fork main used for source-path inspection: `3722679a03adf97feaf38cb2c8cfb4f9923a3ec5`.
- Preserved design and source statement inventory: PR #19507 head `c258fd7bb5ab82c85fea50f14bce9492a984c0cd`. Its branch and PR head were not changed.
- D1 source/map landed in PR #19550 (merge `f7d3d7c97211257d760445d395f55ba97d081429`); D4 map reconciliation landed in PR #19980 (merge `b65d6800d95d0a17cccb659f01dac52dfaddf0fd`).

## Completed slice

[`inventory/statement-map-reconciliation.json`](../inventory/statement-map-reconciliation.json) maps the 60 source rows assigned to issue-backed D1-S1 through D1-S4 and D4-S1 through D4-S5 to their current native issues, queue task IDs/statuses and merged implementation PRs where present. The receipt carries the exact statement ID, source line and phrase from the preserved inventory. Its oracle checks the ID and phrase against the 366-row source; IDs are unique, while exact phrases are not (365 distinct phrases, with `add labels` shared by S8.6 and S8.9).

At filing, 62 source rows had any historical `existing_issues` reference and 304 had none. This receipt adds current implementation-issue links for the settled D1/D4 slices; historical `related` references are not treated as coverage. D1-S5 remains evidence-contingent and has no issue or queue task.

## Remaining work

This is one staged slice, not completion of #20096 or #9399. The other 306 source rows remain outside this receipt, including rows whose historical references need live-state review. Next reconcile the D2 paths and built-in `docs`/`ops` representation against the current OpenChamber tree; then publish issue-ready D3 and D6 maps against the landed D1/D3 and D5 contracts, including their shared outcome schema boundary. Keep research, live probes and evidence-dependent decisions explicitly deferred until their trigger or hands action is real. For every newly settled implementation slice, create its native child issue and live queue task in the same pass. Keep #19507 open/draft and #9399 open under its epic guard until their remaining acceptance criteria are met.

## Verification

- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/inventory/statement-map-reconciliation.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D1-slices.json`
- `python3 -m json.tool doc/2026-11-13T09-26-00Z_design_pool_effort_system/slices/D4-slices.json`
- A source comparison verifies all 366 IDs are unique, the receipt's IDs and exact phrases match the source inventory, and all receipt mappings point to D1/D4 issue and queue records.
- `git diff --check`

No runtime code, provider calls, settings, or historical design branch were changed.
