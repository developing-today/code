# Research Supplement: Kubernetes KEP-2862 -- Fine-Grained Kubelet API Authorization

- **Batch**: `21513-b429` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F568-F570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Kubernetes v1.36 Blog Post (_Fine-Grained Kubelet API Authorization Graduates to GA_, April 24, 2026): https://kubernetes.io/blog/2026/04/24/kubernetes-v1-36-fine-grained-kubelet-authorization-ga/

## 1. Motivation and Graduation Timeline

Historically, scraping or inspecting kubelet HTTPS endpoints (port `10250`) required granting the overly broad `nodes/proxy` RBAC subresource, which also grants high-privilege access across kubelet endpoints. KEP-2862 (`KubeletFineGrainedAuthz` feature gate) introduces least-privilege authorization mapped to dedicated subresources:

- **v1.32 (Alpha)**: `KubeletFineGrainedAuthz` introduced, disabled by default.
- **v1.33 (Beta)**: Enabled by default; fine-grained checks active for `/pods`, `/runningPods/`, `/healthz`, and `/configz`.
- **v1.36 (GA)**: Feature gate locked to enabled; fine-grained kubelet authorization is always active.

## 2. Dual-Check Authorization and Backward Compatibility

When a client calls a mapped kubelet API path, the kubelet executes a **two-step (dual) authorization check**:

1. First, the kubelet performs a SubjectAccessReview against the specific fine-grained subresource mapped to that endpoint.
2. If that fine-grained check is denied, the kubelet retries authorization against the legacy coarse-grained `nodes/proxy` subresource.

Operational consequences for cluster upgrades and mixed-version fleets:

- Existing monitoring agents and workloads holding `nodes/proxy` continue working without interruption during migration.
- New observability and health-check ServiceAccounts can be scoped strictly to least-privilege subresources instead of `nodes/proxy`.
- The built-in `system:kubelet-api-admin` ClusterRole (used by `kube-apiserver`'s kubelet client and cluster admins) includes `nodes/proxy` and `nodes/stats` so API-server-to-kubelet traffic remains unaffected.
- Mixed-version clusters (where either API server or kubelet precedes v1.36) degrade gracefully via the `nodes/proxy` fallback.

## 3. Runtime Verification

Cluster operators can confirm GA activation on a node's kubelet metrics endpoint (port `10250`) by checking for:

```text
kubernetes_feature_enabled{name="KubeletFineGrainedAuthz",stage="GA"} 1
```

## 4. Verification Checklist (Integrator)

- Confirm the Kubernetes blog URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
