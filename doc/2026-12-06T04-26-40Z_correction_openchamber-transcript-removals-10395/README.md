# Correction: OpenChamber transcript activity-removal comparison (#10395)

**Snapshot:** 2026-12-06 04:26:40 UTC
**Lane:** `oc-code-01`
**Applies to:** [the slice-5 report merged in PR #20396](../2026-12-06T04-18-59Z_report_openchamber-transcript-activity-removals-10395/README.md), merge `403c743a04df8cbd861935b93c64d044637d374f`.

## Corrections

An independent read-only review found two factual issues and a framing ambiguity in the earlier record. This addendum preserves that dated record and narrows what its conclusions mean.

1. **The cited activity removal is already present on both refs.** At the earlier snapshot, upstream `main` was `39cf77d17420b616cf9fee059589be1653231b8f` and fork `main` was `109e00478023cbed1d756bca39c5bf063c2817f8`. Commit `74c8c3d1653340e805317b87a444515fe1ae2cf0` is an ancestor of both refs; both contain the replacement transcript implementation, and both lack the retired mode/fold/scroll modules. Therefore these per-feature **skip restoring** verdicts record acceptance of the already-shared upstream removal; they do **not** identify an outstanding fork-vs-upstream gap, and they authorize no implementation work. The original report's wording should not be read as evidence of code drift.
2. **Commit `0890dadde7ee5a8624d9605a3366d92c70043d54` is not an upstream cleanup commit.** It is in the fork history, not upstream history. Its deletion of three legacy React timeline files is not evidence that upstream removed those files. Remove this commit from the upstream-removal evidence for this slice; the verdicts do not depend on it.
3. **Do not rely on the fork-only commit count in the earlier report.** That count is immaterial to these feature decisions and was challenged by the independent check. This correction makes no commit-count claim.

The topic is still distinct from the merged #10395 mobile, desktop-window, lead/navigation, and sidebar reports. The cited upstream commit itself describes the three activity-mode removal, streaming-follow removal, and fold-owned preview/page removal; the upstream and fork trees confirm that the resulting state has converged. For every row in the prior report, “skip restore” means **accept the current removal**, not “there is a fork-only feature to delete.”

## Remaining acceptance

#10395 remains open. This review does not complete its broader per-feature inventory, current upstream sync/build acceptance, or code-repository flake-pin verification. Any later slice should select another uncovered feature group and distinguish historical upstream deletion from current fork-vs-upstream state before deciding whether restoration is needed.
