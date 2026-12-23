# Research Supplement: Kubernetes KEP-3221 -- Structured Authorization Configuration

- **Batch**: `21513-b442` (`code-producer-seat`)
- **Cells**: `F586-F588` (Track F -- Kubernetes Control-Plane & SIG Auth Enhancements)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Kubernetes Enhancements #3221: Structured Authorization Configuration](https://github.com/kubernetes/enhancements/issues/3221) (SIG Auth)
  - [Kubernetes Blog (v1.30): Multi-Webhook and Modular Authorization Made Much Easier](https://kubernetes.io/blog/2024/04/26/multi-webhook-and-modular-authorization-made-much-easier/)

## 1. Motivation and Lifecycle

Prior to KEP-3221, `kube-apiserver` authorization was configured via flat CLI flags (`--authorization-mode`, `--authorization-webhook-config-file`), which permitted at most one authorization webhook and offered no per-webhook request filtering or dynamic reload. KEP-3221 introduces a structured `AuthorizationConfiguration` file passed via `--authorization-config` (mutually exclusive with legacy `--authorization-mode` / webhook flags).

| Milestone   | Kubernetes Version      | Status                                                                                         |
| ----------- | ----------------------- | ---------------------------------------------------------------------------------------------- |
| Alpha       | v1.29                   | Initial `AuthorizationConfiguration` types, `--authorization-config` flag, and CEL integration |
| Beta        | v1.30 (continued v1.31) | Enabled by default; production readiness review and metrics added                              |
| Stable (GA) | v1.32                   | Promoted to `v1` configuration API; feature gate graduated                                     |

## 2. Core Architectural Capabilities

- **Ordered Multi-Webhook Authorization Chains**: Operators can compose multiple authorization webhooks alongside built-in authorizers (`Node`, `RBAC`, etc.) in an explicit evaluation order within a single structured YAML/JSON configuration file.
- **CEL `matchConditions` Pre-Filtering**: Each webhook entry can declare Common Expression Language (CEL) match conditions so `kube-apiserver` dispatches only matching `SubjectAccessReview` requests to that webhook, reducing tail latency and avoiding unnecessary external calls.
- **Explicit Failure Policy and Controls**: Per-webhook configuration allows fine-grained control over fail-open vs fail-closed behavior and timeout/caching semantics rather than relying on global flag defaults.
- **Automatic Configuration Reloading**: Changes to the referenced `AuthorizationConfiguration` file are reloaded dynamically without restarting `kube-apiserver`, enabling zero-downtime policy rollouts.

## 3. Verification & Design Takeaways for Spec-Gen

- Control-plane config validators should enforce mutual exclusion between `--authorization-config` and legacy `--authorization-mode` / `--authorization-webhook-*` flags.
- Policy-as-code tests for multi-webhook chains should verify CEL match-condition short-circuiting, explicit failure policy handling, and safe reload behavior when an updated config file contains a syntax or CEL compilation error (retaining the last known good configuration).
