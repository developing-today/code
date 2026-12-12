# AUDIT-7 Lane 4 — slice 45, sub-slice 4527

- Parent tracker: [#13879](https://github.com/developing-today/code/issues/13879)
- Programme umbrella: [#13871](https://github.com/developing-today/code/issues/13871)
- Queue task: 28384, part 27/46
- Existing parent-slice receipt: [comment 7641179083](https://github.com/developing-today/code/issues/13879#issuecomment-7641179083), 23 PR IDs
- Audited PRs: #22333, #22335, #22343, #22356, #22359
- Main snapshots for the inventory check: initial `22ef14b4bc9ce1289afb0cfaf14869acdb410d4f`, fresh recheck `44a92407089912f0e4347498612b361f8cdd7e94`, and latest merged base `301a4e8664b8d6b13596305e2fd340e4ed5b6d99`

## Brief

> Read the full body and file patch, source issue and all comments, and later merged fixes for exactly these PRs: #22333, #22335, #22343, #22356, #22359. Apply exactly one Lane 4 outcome label per PR and post their ledger to code#13879. This is part 27/46 of parent slice 45; the existing 23 audited IDs remain in comment 7641179083.

## Method and census

Read each PR body, complete file patch, full issue-comment discussion and review-comment thread through `fleet gh api`. There were no review comments on the five audited PRs; their issue-comment counts were #22333 (4), #22335 (4), #22343 (3), #22356 (3), and #22359 (4).

Read each source issue and every comment: #18344 (37), #14969 (51), #22077 (5), #22252 (2), and #14970 (48). #22333 is a corrective test-only follow-up to #22300, whose source issue is #14970; that PR and its discussion were read as the change being repaired. For #22356's preserved same-revision behavior, also read #20379 (5 comments) and prior merged PR #20434. Later merged work was searched for each source issue and the linked PRs.

Read both #13879 and #13871 through the paginated GitHub comment APIs before acting. The tracker was receiving parallel sub-slice receipts during the audit, so its metadata count and paginated count changed between reads; the final captured tracker stream was re-scanned before the ledger post. It contained no active claim on this sub-slice. Sibling receipts mentioned #22333 as the correction to #22300 and #22335 as context for the already-audited #22365, but did not claim these PRs. Tracker comment 7641179083 contains exactly 23 prior PR ledger rows; none overlaps `{22333, 22335, 22343, 22356, 22359}`.

All five PRs had no `audit:*` label at the initial read. Existing Lane 4 labels were checked before applying one matching outcome label to each.

## Ledger

| PR | Source issue(s) | Verdict / label | Evidence and disposition |
|---:|---|---|---|
| [#22333](https://github.com/developing-today/code/pull/22333) | #14970, via [#22300](https://github.com/developing-today/code/pull/22300) | **complete** — `audit:complete` | Corrects the tenant-store test expectations for migration 0004, the test-only regression left by #22300. The diff changes only `tenant-store.test.ts`; the tests now expect migration 4 and its `pm_events_snapshots` table. PR comment 7614706758 confirms the merged deployment check and all seven docs builds succeeded. #14970 remains open for broader M5 work, but this specific repair is complete. |
| [#22335](https://github.com/developing-today/code/pull/22335) | [#18344](https://github.com/developing-today/code/issues/18344) | **partial** — `audit:partial` | Makes Muse bootstrap read reviewed non-Fleet pins from `pinned-binaries.tsv`, validates them before downloads, and adds fixture tests/CI registration. Fleet run 48746103107 passed 20 Python tests. Its combined regression run exposed a pre-existing non-executable reader mode; later #22365 fixed the mode and added the shell oracle to CI, with pristine-checkout run 48746597006 passing 10 shell plus 20 Python tests. U5 remains open for safe live convergence, refresh/admission coordination, remaining binaries, and U3 pin integration; those remainders remain tracked by #18344. |
| [#22343](https://github.com/developing-today/code/pull/22343) | [#14969](https://github.com/developing-today/code/issues/14969) | **partial** — `audit:partial` | Adds an awaited collector-store seam so D1 snapshot batches commit before cursors or BoardDO notifications publish; tests cover pending/rejected commits, diagnostics, and sync/async parity. Fleet run 48744404805 passed 24 tests and typecheck. Later #22412/#22423 add the scheduled edge and selected-jurisdiction D1 composition, and #22642 verifies fixture readback. #14969 remains open for authoritative tenant data, production bindings, authenticated four-route reads, and rollback evidence; no duplicate was filed. |
| [#22356](https://github.com/developing-today/code/pull/22356) | [#22077](https://github.com/developing-today/code/issues/22077); related prior behavior [#20379](https://github.com/developing-today/code/issues/20379) | **partial** — `audit:partial` | Persists per-DID revision/cursor progress after successful event mutations and restores it on restart. The new tests cover delete/create/restart/stale replay and firehose sequence resume; post-merge run 48831708663 passed 66 unit and 7 integration tests. However, #22077 explicitly asks for a Jetstream same-revision operation across an invocation boundary. #20434 covers multiple same-revision Jetstream operations within one follow invocation; #22356's new restart tests use distinct revisions and do not test that boundary. No later merged PR for #22077 was found. The closed-issue acceptance gap is recorded for Lane 2 at [umbrella comment 7644577110](https://github.com/developing-today/code/issues/13871#issuecomment-7644577110); no issue was reopened. |
| [#22359](https://github.com/developing-today/code/pull/22359) | [#22252](https://github.com/developing-today/code/issues/22252), IDEA-0186 | **partial** — `audit:partial` | Wires conflict-report expiration through `Replica` and persists tombstones so expired reports stay absent after restart; adds the restart oracle test. But #22252's acceptance also requires updating the inventory entry in the same pass. The PR changes only three `id-sync` source files, and the initial/fresh inventory captures and latest merged base show the IDEA-0186 row in `pkgs/id/book/research/idea-inventory.toml` still has `status = "recorded"` and no issue link. The merge search found no later PR mentioning IDEA-0186. This closed-issue acceptance gap is on the Lane 2 pointer at [umbrella comment 7644577110](https://github.com/developing-today/code/issues/13871#issuecomment-7644577110); no duplicate issue was filed. |

## Label readback and follow-ups

Readback confirms exactly one matching `audit:*` label per target: `audit:complete` on #22333; `audit:partial` on #22335, #22343, #22356, and #22359. No new issue was filed. #18344 and #14969 already own their open remainders; the two closed-source discrepancies were routed to Lane 2 through the umbrella pointer.

## Raw material

`supplements/` contains the full PR JSON, patches, and discussions for the five targets; all five source issue bodies and comment pages; #20379 and #20434 for the same-revision behavior; #22300/#22365 for related repair context; later-PR searches; the prior 23-row parent receipt; the pre-ledger tracker and umbrella captures; the Lane 2 pointer body; and the IDEA-0186 inventory snapshots at initial, fresh, and latest-main reads. The target set is exactly `{22333, 22335, 22343, 22356, 22359}`: five unique IDs, no missing, extra, or duplicate entries.
