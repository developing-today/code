# Research Supplement: Kubernetes Indexed Jobs Per-Index Backoff Limits (KEP-3850, v1.33 GA)

- **Track / Cells**: Track F (`F343`-`F345`)
- **Batch**: `21513-b260`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

KEP-3850 (SIG Apps; Alpha in Kubernetes v1.28, Beta and enabled by default in v1.29, **GA in v1.33**) extends Indexed Jobs (`completionMode: Indexed`) with independent per-index retry budgets via `.spec.backoffLimitPerIndex`, a job-wide failed-shard ceiling via `.spec.maxFailedIndexes`, per-index status reporting in `.status.failedIndexes`, and a `FailIndex` action in `podFailurePolicy`. This prevents a handful of transient or shard-specific errors across large sharded batch jobs from exhausting a single global `backoffLimit` and aborting healthy indexes.

## 2. API Fields and Execution Semantics

1. **`.spec.backoffLimitPerIndex`**:
   - Limits Pod failure retries independently for each index (with standard exponential backoff: 10s, 20s, 40s, capped at 10 minutes).
   - When `.spec.backoffLimitPerIndex` is set, `.spec.backoffLimit` defaults to `2147483647` (effectively removing the shared global retry cap).
   - Once an index exceeds its retry budget, it is marked failed and recorded in `.status.failedIndexes` (compact comma-separated range syntax matching `.status.completedIndexes`, e.g., `0-1,3-4`), while other indexes continue running.
2. **`.spec.maxFailedIndexes`**:
   - Optional cap on total failed indexes before terminating the entire Job early (preventing systemic faults such as a broken container image from burning every index's full retry budget).
   - **Scalability Hard Limit**: When `.spec.completions > 10^5`, `.spec.maxFailedIndexes` is required and must be `<= 10^4`, bounding `.status.failedIndexes` object size to roughly `0.105 MiB` (`(10 + 1) * 10^4` bytes).
3. **`podFailurePolicy` Action `FailIndex`**:
   - Short-circuits retries for a single index immediately upon matching a non-retriable exit code (for example, corrupt input data for shard 42) without failing the whole Job.
   - Combine with `Ignore` on the `DisruptionTarget` condition so infrastructure node drains do not consume an index's retry budget.
4. **Job Terminal Condition Semantics**:
   - The Job runs until all indexes reach either `completedIndexes` or `failedIndexes`, or until failed indexes exceed `maxFailedIndexes`.
   - Even when `maxFailedIndexes` is unset (null) and 99 of 100 indexes succeed, the Job receives the `Failed` condition if at least one index failed; downstream orchestrators must inspect `.status.completedIndexes` and `.status.failedIndexes` to selectively rerun only failed shards.

## 3. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216171202_research_supplement-k8s-indexed-jobs-backoff-limit-per-index-kep3850/README.md').read_text(); assert t.isascii()"`

## 4. Primary Sources

- Kubernetes Enhancements KEP-3850: Backoff Limits Per Index For Indexed Jobs (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3850-backoff-limits-per-index-for-indexed-jobs/README.md`)
- Kubernetes v1.33 release summary (KEP-3850 GA): `https://www.perfectscale.io/blog/kubernetes-v1-33-octarine`
- Sandeep Belgavi, "Kubernetes Indexed Jobs: Give Each Index Its Own Retry Budget": `https://aicassindra.com/blogs/distributed/kubernetes_job_backoff_limit_per_index.html`
