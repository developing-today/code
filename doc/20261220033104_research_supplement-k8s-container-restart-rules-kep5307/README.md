# Research Supplement: Kubernetes KEP-5307 -- Container Restart Rules

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b424` / Track F / `F562-F564`
- Primary Source: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/5307-container-restart-policy/README.md
- Tracking Issue: https://github.com/kubernetes/enhancements/issues/5307

## Overview

KEP-5307 (SIG Node / WG Batch; Alpha in Kubernetes v1.34, Beta in v1.35 under
feature gate `ContainerRestartRules`) introduces container-level
`restartPolicyRules` so individual containers can restart in-place based on
exit codes without overriding the Pod-level `restartPolicy` or forcing full
Pod rescheduling. This is particularly useful for batch/ML Jobs combining
`podFailurePolicy` (for node/hardware faults) with fast in-place container
retries for recoverable training errors.

## Rule Semantics and Validation Constraints

- **Fallback to Pod policy**: When a container exits and no rule in
  `restartPolicyRules` matches, the Pod-level `restartPolicy` governs whether
  the container is restarted.
- **Supported initial rule shape**:
  - `action`: `Restart` only.
  - Condition: `exitCodes` (`onExitCodes`) only, with operator `In` or `NotIn`
    and an explicit integer array of exit codes (no wildcards).
- **Limits**: At most **20** rules are permitted per container; multiple rules
  may share the same action and identical rules are not forbidden by
  validation.
- **Job / PodFailurePolicy interaction**: A container restarted in-place by a
  matching `restartPolicyRules` entry does not fail the Pod and does not
  trigger `PodFailurePolicy`; even on a Pod with `restartPolicy=Never`,
  `ContainerStatus.RestartCount` can exceed 0.

## Observability and Rollback Behavior

- Operators observe in-place restarts via `ContainerStatus.RestartCount` and
  `kube_pod_container_status_restarts_total`, subject to standard kubelet
  exponential backoff.
- Disabling the feature gate prevents creating new Pods with container-level
  restart rules (except sidecar init containers with `restartPolicy=Always`),
  while re-enabling restores kubelet rule enforcement on existing Pods carrying
  the field.

## Spec-Gen Takeaways

- Test rule evaluation precedence and boundary conditions: matching `In` /
  `NotIn` exit-code rule -> in-place restart without Pod failure; non-matching
  exit code -> fallback to Pod `restartPolicy`; `len(rules) > 20` -> admission
  validation rejection.
- Assert `PodFailurePolicy` non-triggering when a container-level restart rule
  handles a transient exit code.
