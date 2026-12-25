# Research Supplement: Kubernetes KEP-5080 -- Ordered Namespace Deletion

- **Batch / Cell**: `21513-b420` / Track F (`F556-F558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [KEP-5080: Ordered Namespace Deletion (kubernetes/enhancements)](https://github.com/kubernetes/enhancements/blob/master/keps/sig-api-machinery/5080-ordered-namespace-deletion/README.md)
  - [Tracking Issue kubernetes/enhancements#5080](https://github.com/kubernetes/enhancements/issues/5080)
  - [Kubernetes v1.34 Release Announcement](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)

## 1. Security Motivation

Historically, Kubernetes namespace termination deleted all namespaced resources in a non-deterministic order. As a result, security-enforcing resources such as `NetworkPolicy` objects (or admission policy parameter resources) could be deleted while Pods were still running and draining, briefly exposing workloads without their intended network isolation (mitigating the class of issue described in `CVE-2024-7598`).

## 2. Opinionated Deletion Sequence (`OrderedNamespaceDeletion`)

Led by SIG API Machinery, KEP-5080 introduces a lightweight, opinionated two-phase deletion priority inside the namespace controller (gated by `OrderedNamespaceDeletion`, introduced as Beta in Kubernetes v1.33 and graduated to Stable/GA in v1.34 via `kubernetes#131514`):

1. Delete all `Pod` resources in the terminating namespace (in an undefined order).
2. Wait until all `Pod` resources in the namespace have stopped or been deleted.
3. Delete all remaining resources in the namespace (in an undefined order), ensuring `NetworkPolicy` and other supporting objects remain active until every Pod is gone.

## 3. Non-Goals and Edge-Case Handling

- **No Arbitrary Dependency Graph**: KEP-5080 deliberately avoids modeling a full custom per-resource dependency graph or cross-namespace ordering; it works alongside existing finalizers and garbage collection (`ownerReferences`).
- **Finalizer / Cyclic Dependency Mitigation**: If a Pod carries a finalizer that depends on another resource inside the same namespace being deleted first, namespace deletion can stall until the blocking finalizer is removed (matching existing stuck-namespace remediation).
- **Safe Rollback**: Disabling and re-enabling the feature gate cleanly reverts to or resumes ordered deletion behavior.

## 4. Relevance to `developing-today/code`

KEP-5080 demonstrates how a simple two-stage teardown invariant (terminate active compute before deleting policy/guardrail resources) eliminates a whole class of teardown security races without introducing fragile arbitrary dependency graphs.

## 5. Verification Checklist for Integrator

- Verify all source URLs resolve and match KEP-5080 and Kubernetes v1.34 release notes.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
