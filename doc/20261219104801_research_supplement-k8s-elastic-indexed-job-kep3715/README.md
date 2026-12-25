# Research Supplement: Kubernetes KEP-3715 Elastic Indexed Jobs

- **Batch**: `21513-b391` (Track F, cells `F517-F519`)
- **Primary Sources**:
  - Kubernetes Enhancements Issue #3715, _Elastic Indexed Jobs_: <https://github.com/kubernetes/enhancements/issues/3715>
  - KEP-3715 Design Document (`sig-apps`): <https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3715-elastic-indexed-job/README.md>

## 1. Motivation and Lifecycle

Indexed Jobs (introduced in Kubernetes 1.21) assign each Pod a deterministic completion index (`0 .. spec.completions - 1`), making them well suited for parallel batch processing and distributed ML training. Historically, `spec.completions` was immutable after Job creation, preventing elastic horizontal scaling of Indexed Jobs without recreating the Job or falling back to a `StatefulSet`.

KEP-3715 (owned by SIG Apps / WG Batch, feature gate `ElasticIndexedJob`) entered Beta in Kubernetes 1.27 (enabled by default) and graduated to Stable (GA) in Kubernetes 1.31.

## 2. Mutability Invariant and Scaling Semantics

- **Core Constraint**: `spec.completions` is mutable for Indexed Jobs (`completionMode: Indexed`) if and only if `spec.completions == spec.parallelism` both before and after the update.
- **Scale-Up**: Increasing `spec.completions` and `spec.parallelism` together allocates new completion indices up to the new target and schedules Pods for the added indices.
- **Scale-Down**: Decreasing `spec.completions` and `spec.parallelism` together terminates active Pods whose index is greater than or equal to the new `spec.completions`, while preserving the Job API's completion tracking and failure-handling semantics for remaining indices.
- **Why Job over StatefulSet**: Retains run-to-completion index semantics, Pod failure policies, and backoff limits rather than perpetual replica maintenance.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the KEP-3715 URLs resolve.
  - Kubernetes Enhancements Issue #3715, *Elastic Indexed Jobs*: <https://github.com/kubernetes/enhancements/issues/3715>
