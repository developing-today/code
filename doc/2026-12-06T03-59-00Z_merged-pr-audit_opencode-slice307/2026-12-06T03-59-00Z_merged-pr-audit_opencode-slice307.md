# AUDIT-7 OpenCode batch 3 — slice 307

- Recorded: 2026-12-06 UTC; lane `any-o`; Fleet task `27725`.
- Tracker: [code#13879](https://github.com/developing-today/code/issues/13879), umbrella [code#13871](https://github.com/developing-today/code/issues/13871). Both remain open.
- Receipt: [exact20 ledger](https://github.com/developing-today/code/issues/13879#issuecomment-7451118288).
- Closure-review pointer: [Lane 2 pointer](https://github.com/developing-today/code/issues/13871#issuecomment-7451097890).

## Brief, verbatim from the claimed packet

> The original OpenCode batch-3 snapshot continues after slice 306. Recover exactly the next 20 source-backed rows, avoiding duplicate audit work.

> Ledger contains exactly the 20 slice PRs once each, with spawning issue or no-issue, verdict, and source evidence; any real gap has a deduplicated owning-repo issue and live queue coverage.

> Record the next missing receipt range from task21608's original snapshot, or prove the snapshot is fully reconciled; retain completed batch receipts.

The complete claimed packet is preserved in `supplements/task27725.json`; the original frozen 250-PR source snapshot is `supplements/task21608.json`. No repeat census was conducted.

## Method and evidence

Read live tracker and umbrella bodies and their count-confirmed 216/114 comments before work, respecting holds and disjoint range claims. Retrieved each PR body, conversation and all `/files` pages through `fleet gh api`. Returned file counts equal each PR's `changed_files`, and every file includes its patch. Read complete patches and source-issue bodies/comments; issue comment counts match fetched counts. Two read-only workhorse helpers reviewed the latter ten and independently checked the ownership remainder; this worker owns the final judgments and all GitHub writes.

Search Atlas before re-deriving historical decisions. Public-surface search output is retained in `supplements/atlas-public.txt`; no private/internal Atlas material is used as GitHub evidence. GitHub public source is authoritative for the verdicts. Later merged-work searches and current-source checks preceded the only new gap filing.

No production probes or runtime tests were run by this historical-source audit. Prior test results quoted in the ledger are recorded source evidence, not new runs. Automated audit checks assert exact ledger membership/uniqueness, non-empty verdict/source cells, complete returned patches/file counts, source-issue comment counts and exactly one matching outcome label per PR. The oracle is the frozen source snapshot and each live GitHub response, not an inferred aggregate count.

## Outcome label set

- `audit:complete`: implements spawning issue/stated slice.
- `audit:partial`: remainder remains, now separately tracked.
- `audit:gap-filed`: unfiled next step filed.
- `audit:bug-filed`: merged defect filed.
- `audit:completed-later`: later merged work completed the source issue.
- `audit:no-issue`: no direct spawning issue; judged against stated intent.

Readback: **14 complete, 4 no-issue, 1 partial, 1 completed-later**. Corrected stale labels on OpenCode #1874 and #1911. Existing matching labels on the other 18 were retained. The historical source label snapshot is preserved in `pr-*.json`; final responses are `labels-readback-*.json`.

## Findings and routing

1. **#1874 / #1858: partial.** Package-aware settings folding landed, but self-declared provider scope bypasses the warning without proving package ownership. The original conflicting-plugin recording-listener acceptance is also absent. Current-main source and merged-work searches found no repair. Filed [OpenCode #3050](https://github.com/developing-today-forks/opencode/issues/3050), enqueued **27728** in the owning pilot queue, and sent the closure question to Lane 2. No issue was reopened. The remaining runtime fix is outside this audit packet's scope.
2. **#1911 / code#6492: completed later.** This PR supplies the fork parser pin. Later [code#6750](https://github.com/developing-today/code/pull/6750) completes the source issue's cascade pin; no gap filed.
3. **#1872: no direct spawning issue.** Its body references the broader #1825 audit discussion, whose body explicitly scopes Muse decommission elsewhere. The native Muse implementation is judged on its stated intent; public #1825 comments record its deployed acceptance. Separate binary-auth and effort work were later handled by #2164 and #2219.

## Per-PR ledger and raw material

The complete source-backed twenty-row comparison is [ledger.md](supplements/ledger.md), with machine-readable rows in [ledger.json](supplements/ledger.json) and posted-object readback in [ledger-readback.json](supplements/ledger-readback.json). Every scoped PR occurs exactly once. Each linked issue or PR is public; the record retains bodies, full returned patches, comments, searches, current-source evidence, label updates/readbacks, queue packets and dispositions, and the scripts that gathered and checked them.

## Next range, without duplicate work

The frozen snapshot's final eleven entries are **1921, 1922, 1925, 1929, 1930, 1935, 1936, 1937, 1938, 1940, 1944**. Routed as **task 27727 / slice 308**, which was promptly claimed by lane `any-n`. That worker owns the final eleven plus original-snapshot receipt reconciliation; any earlier missing receipts are not duplicated here. Its live coordination note identified additional old aggregate-only receipts, so this report does not claim the whole 250-entry batch is reconciled.

## Verification

- Posted ledger read back via comment `7451118288`; exact20 membership, uniqueness and source/verdict cells asserted.
- Each scoped PR's exact-one audit label read back; final outcomes match `expected-labels.json`.
- New gap #3050 read back; owning live queue coverage 27728 read back.
- Next task 27727 read back; disjoint lane ownership honored.
- Docs-only diff review and merge readback are recorded on the tracking issue and task disposition after landing.
