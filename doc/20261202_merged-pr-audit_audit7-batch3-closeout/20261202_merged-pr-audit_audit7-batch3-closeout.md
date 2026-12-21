# AUDIT-7 Lane 4 merged-PR audit — batch 3/14 closeout (`developing-today/code`)

Closeout record for batch 3 of the Lane 4 merged-PR audit (tracking #13879, umbrella #13871), done as queue task 26836 on 2026-12-02.

## Result

All 250 entries in the authoritative batch 3 snapshot (`doc/2026-11-24T00-47-16Z_audit_merged-pr-audit-lane4/supplements/packets/developing-today-code-b3.json`, `payload.slice.pr_numbers`) are merged PRs, and each now has exactly one recorded PR-vs-issue verdict and exactly one `audit:*` outcome label, read back on 2026-12-02.

| Outcome label           |     PRs |
| ----------------------- | ------: |
| `audit:complete`        |     177 |
| `audit:completed-later` |      30 |
| `audit:partial`         |      26 |
| `audit:no-issue`        |      15 |
| `audit:gap-filed`       |       1 |
| `audit:bug-filed`       |       1 |
| **Total**               | **250** |

## What this closeout did

- Read every `audit:*` label on the 250 snapshot PRs. 244 already carried one label each; six carried none.
- Matched each of those 244 to a verdict row in an earlier batch 3 record under `doc/20261125_merged-pr-audit_audit7-batch3-*/` or in a ledger comment on #13879 (the later chunks, #8055–#8104, were recorded there by task 21589). No PR had two conflicting rows.
- Audited the six missing PRs in full (body, complete file list, spawning issue and its comments, later merged work) and labelled them. They are in the table below.
- Earlier slice records counted #7667, #7668, #7693 and #7694 as invalid payload identifiers. None of the four is in the authoritative 250-entry snapshot, so they do not affect this count.

## The six PRs audited here

| PR    | Spawning issue                      | Verdict                 | Basis                                                                                                                                                                                      |
| ----- | ----------------------------------- | ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| #7888 | #5973                               | `audit:complete`        | Follow-on clarification to the #7708 world-governance record: `threshold_auto` is an explicit, expiring opt-in and library ownership is attributed to #5969. #5973 is closed as completed. |
| #7934 | #6840                               | `audit:complete`        | Adds the hard page bound and the node-shape guard that were the remainder of #6840 after #6574, with tests. #6840 is closed as completed.                                                  |
| #7936 | #5771 (via batch #7297, task 14078) | `audit:completed-later` | Salvaged the Nix container-images workstream. Its docs said the Containerfile prototype was removed while the files and their CI consumers were still on main; #7999 completed that.       |
| #7999 | #5771                               | `audit:completed-later` | Retired the superseded Dockerfiles and moved release and tier-2 CI to the Nix images (workstreams A–C). The rest landed in #8369 and #10421, and #5771 is closed as completed.             |
| #8009 | #5821                               | `audit:complete`        | Delivers the result-shaping and cursor-pagination decision record that #5821 asked for. #5821 was closed as completed against it.                                                          |
| #8035 | #4951                               | `audit:completed-later` | Makes the coverage join treat open fix PRs as in-flight, with tests. The merge-watch recheck named in its title landed later in #12743, and #4951 is closed as completed.                  |

No new gaps or bugs were found, so nothing was filed.

## Supplements

- `supplements/ledger-b3.json`: one row per snapshot entry (PR, spawning issue, label, where the verdict is recorded), with the counts. It is the machine-readable comparison: 250 rows, 250 distinct PRs, no missing or duplicate entries.
- `supplements/labels-readback-2026-12-02.tsv`: the label read-back for all 250 PRs (number, is-PR, `audit:*` labels, state).
- Earlier per-slice records and raw API captures stay in `doc/20261125_merged-pr-audit_audit7-batch3-*/`.

## What stays open

Batch 3 is complete. #13879 tracks all Lane 4 batches, so it stays open for the other batches.
