# AUDIT-7 OpenCode batch 3: final 11 receipt recovery

- Date: 2026-12-06 UTC
- Lane: any-n; task 27727; slice 308
- Tracker: [code#13879](https://github.com/developing-today/code/issues/13879); umbrella: [code#13871](https://github.com/developing-today/code/issues/13871). Both remain open.
- Receipt: [comment 7451141931](https://github.com/developing-today/code/issues/13879#issuecomment-7451141931), fetched back and exact-set checked.

## Brief, verbatim

> Recover the final 11 missing source-backed OpenCode batch-3 receipts from task21608 original 250-PR snapshot, after slice307. Preserve previous receipts; do not repeat census.

The complete originating packet, including scope, acceptance, exact PR list and completion commands' task context, is archived in [supplements/task27727.json](supplements/task27727.json). This is a receipt slice, not permission to close either programme tracker.

## Result and method

All 11 scoped PRs are `audit:complete` against their final recorded scope. No new product gap or bug was identified. All already had exactly the matching Lane 4 outcome label; parent readbacks confirmed this without unnecessary label mutation. No closed issue was reopened or corrected.

Three disjoint read-only workhorse auditors fetched PR bodies, complete file patches and spawning issues with all comments through `fleet gh api`. All **41 file patches** matched changed-file and addition/deletion counts. All **121 spawning-issue comments** were read, plus 15 comments on separately allocated issue #1887. PR comments/reviews were empty. Parent reviewed the combined ledgers, checked scope qualifications, and asserted the published receipt's exact 11-number set and label readbacks.

This is static source review, not freshly executed regression tests. Historical test counts and deployment notes remain attributed evidence. No candidate omission required a later-completion search or gap filing; linked companion work is not independently audited outside this exact set.

The six allowed labels are `audit:complete`, `audit:partial`, `audit:gap-filed`, `audit:bug-filed`, `audit:completed-later`, and `audit:no-issue`. Existing labels never substitute for a source-backed receipt.

## Per-PR ledger

All links below target `developing-today-forks/opencode`.

| PR                                                                         | Spawning issue                                                         | Verdict        | Source-backed basis                                                                                                                                                                                                                                                   |
| -------------------------------------------------------------------------- | ---------------------------------------------------------------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [1921](https://github.com/developing-today-forks/opencode/pull/1921/files) | [1897](https://github.com/developing-today-forks/opencode/issues/1897) | audit:complete | Both Groq windows clamp remaining before computing percentage/labels; over-limit tests and retained in-range control. Conditional inventory change checked against merged source.                                                                                     |
| [1922](https://github.com/developing-today-forks/opencode/pull/1922/files) | [1889](https://github.com/developing-today-forks/opencode/issues/1889) | audit:complete | Final description-topic acceptance and dynamic depth context implemented. Earlier desire for concrete returned child directory/model values is not claimed as delivered; inheritance rules are documented.                                                            |
| [1925](https://github.com/developing-today-forks/opencode/pull/1925/files) | [1892](https://github.com/developing-today-forks/opencode/issues/1892) | audit:complete | Tool-surface comms discoverability and local namespace handling; plain registration considered. Separate prompt allocation is explicitly #1887.                                                                                                                       |
| [1929](https://github.com/developing-today-forks/opencode/pull/1929/files) | [1891](https://github.com/developing-today-forks/opencode/issues/1891) | audit:complete | Recorded serving-leaf/failover data reaches route_usage with session/turn isolation, distinct from declared model; routing unchanged.                                                                                                                                 |
| [1930](https://github.com/developing-today-forks/opencode/pull/1930/files) | [1900](https://github.com/developing-today-forks/opencode/issues/1900) | audit:complete | Vibe-only 401 invalidation/re-prepare and one retry; rotated credential, second-401, cache and explicit-source tests.                                                                                                                                                 |
| [1935](https://github.com/developing-today-forks/opencode/pull/1935/files) | [1901](https://github.com/developing-today-forks/opencode/issues/1901) | audit:complete | enum/items/prefixItems roots bypass the OBJECT default while plain roots retain it; both-target tests.                                                                                                                                                                |
| [1936](https://github.com/developing-today-forks/opencode/pull/1936/files) | [1909](https://github.com/developing-today-forks/opencode/issues/1909) | audit:complete | Comment-only inventory and rule-7 test-description correction matches the recorded triage option.                                                                                                                                                                     |
| [1937](https://github.com/developing-today-forks/opencode/pull/1937/files) | [1912](https://github.com/developing-today-forks/opencode/issues/1912) | audit:complete | Figureless fallback models omitted before labels; missing/empty/reset-only, figured and mixed controls; summary path unchanged.                                                                                                                                       |
| [1938](https://github.com/developing-today-forks/opencode/pull/1938/files) | [1913](https://github.com/developing-today-forks/opencode/issues/1913) | audit:complete | Negative unlimited spend becomes no-data; zero, positive and limited behavior preserved.                                                                                                                                                                              |
| [1940](https://github.com/developing-today-forks/opencode/pull/1940/files) | [1917](https://github.com/developing-today-forks/opencode/issues/1917) | audit:complete | Figureless summary buckets return null before constructing inherited windows; parsing/group/inheritance/control tests; fallback unchanged.                                                                                                                            |
| [1944](https://github.com/developing-today-forks/opencode/pull/1944/files) | [1823](https://github.com/developing-today-forks/opencode/issues/1823) | audit:complete | Complete fork-side underscore rename, quota aliases, metadata and human display handling against the final recorded map. Companion code#6889 corroborated by comments, not independently audited; later checking was verification, not a later implementation repair. |

Detailed acceptance mappings, immutable merge SHAs, source links and limitations are in the three auditor `ledger.json` files under supplements. The exact public receipt is [supplements/receipt.md](supplements/receipt.md).

## Snapshot reconciliation: 192 rows, not 250

Oracle: task21608's original **250-element frozen PR list**, individual source-backed tracker table rows, and slice307's [20-row receipt](https://github.com/developing-today/code/issues/13879#issuecomment-7451118288). This run performed no new PR census. PR numbers from other repositories' receipts were excluded.

- Prior individual tracker rows: 161.
- Concurrent slice307 receipt, independently fetched and exact-set checked: 20.
- This slice308 receipt: 11.
- Total individually source-backed tracker rows: **192/250**.
- Remaining: **58** earlier entries. Aggregate label/backfill and spot-check notes do not provide the missing individual rows. This is a receipt-evidence gap, not proof the code was unimplemented or never audited.

All missing entries were routed as independent, validated `feature_slice` packets in `repo-health-code-pilot`:

| Slice | Live task | Exact frozen-snapshot range                                                                                            | Count |
| ----- | --------- | ---------------------------------------------------------------------------------------------------------------------- | ----- |
| 309   | 27729     | 1444, 1445, 1446, 1447, 1448, 1450, 1451, 1452, 1453, 1454, 1455, 1456, 1457, 1458, 1459, 1460, 1463, 1465, 1466, 1467 | 20    |
| 310   | 27730     | 1468, 1470, 1472, 1473, 1474, 1479, 1480, 1482, 1483, 1490, 1491, 1492, 1495, 1499, 1501, 1505, 1507, 1509, 1510, 1512 | 20    |
| 311   | 27731     | 1599, 1601, 1602, 1603, 1604, 1605, 1608, 1609, 1612, 1613, 1614, 1616, 1617, 1618, 1619, 1621, 1623, 1626             | 18    |

Queue readbacks confirmed live coverage and exact range equality. Task27729 has producer-correction note87: its inherited scope line says “11-row,” while the authoritative exact set, acceptance, title and done check correctly say 20; the note explicitly requires all 20. Subsequent packets corrected the producer text before submission. Sibling ranges must not be re-enqueued.

The reproducible assertions' inputs and output are in [supplements/reconciliation-final.json](supplements/reconciliation-final.json), the comment readbacks, label readbacks, packet files and task readbacks. Missing-set equality to the disjoint union of the three successor ranges was asserted. The published 11-row receipt contains no duplicates and equals the packet set exactly.

## Supplements and verification limits

[supplements/](supplements/) preserves the original packet/snapshot; complete tracker responses; raw per-PR JSON and diffs; spawning issues/comments; individual and combined auditor ledgers; label before/after readbacks; posted receipt and fetched-back comments; successor packets, enqueue responses and live task readbacks; and reconciliation output. [SHA256SUMS](SHA256SUMS) records archived file digests.

No application source changed, no tests were rerun, and no new product issue was filed. No 250/250 completion is claimed. Trackers #13879 and #13871 remain open, with explicit remaining work rather than a generic repeated triage.
