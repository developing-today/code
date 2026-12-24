# Cilium eBPF & Tetragon Runtime Security on Immutable Talos Linux

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

**Talos Linux** shrinks the Kubernetes node attack surface by removing SSH, interactive shells, package managers, and mutable root filesystems. However, a compromised workload can still abuse kernel syscalls, mount namespaces, credentials, or lateral network paths. **Cilium Tetragon** complements Talos's API-driven immutability by attaching **eBPF** programs directly to Linux kernel hooks for real-time process, file, network, and privilege telemetry—and synchronous in-kernel enforcement before a malicious syscall completes.

## Verified Architecture & TracingPolicy Mechanics

### 1. Kernel Hook & Enforcement Model

- **Observability + Synchronous Enforcement**: Tetragon runs as a privileged Kubernetes `DaemonSet` loading eBPF programs into the host kernel ([Tetragon Runtime Detection on Talos Linux](https://h2security.io/secure/tetragon-runtime-detection-talos/)).
- **`TracingPolicy` CRD Structure**: Policies declare four core building blocks ([Tetragon TracingPolicy Hands-On](https://medium.com/@elad492/tetragon-tracingpolicy-hands-on-7925d8b30483)):
  1. **Hook Points**: Kernel `kprobes`, `tracepoints`, or user-space `uprobes`.
  2. **Arguments**: Typed kernel function parameters extracted in-kernel.
  3. **Selectors**: Match criteria on binaries, paths, namespaces, capabilities, or argument values.
  4. **Match Actions (`matchActions`)**: Synchronous kernel responses including `Sigkill` (terminating the offending process immediately in kernel context) or return-value overrides, avoiding the race window of asynchronous userspace detection.

### 2. Talos Linux Production Hardening Pitfalls

Field deployments on **Talos 1.14.1** with **Tetragon 1.7.1** highlight five critical configuration traps that silently weaken default Helm installations ([Tetragon Runtime Detection on Talos Linux](https://h2security.io/secure/tetragon-runtime-detection-talos/)):

| Pitfall                             | Default / Misconfigured Behavior                                                                                 | Required Hardening on Talos                                                                                                         |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **`exportDenyList` Blind Spot**     | Default Helm values drop events from `kube-system` and the empty namespace `""` (host-level processes).          | Remove `""` and audit `kube-system` exclusions—container escapes execute in the host namespace `""`.                                |
| **Unauthenticated gRPC Surface**    | Exposing Tetragon's gRPC server over TCP without mTLS lets any local/pod caller read telemetry or load policies. | Bind Tetragon gRPC strictly to a local **Unix domain socket** (disable TCP listener unless mTLS-protected).                         |
| **Missing Kernel TraceFS Mount**    | eBPF kprobes/tracepoints fail or degrade if tracefs is inaccessible in the DaemonSet container.                  | Explicitly mount `/sys/kernel/tracing` into the Tetragon agent pod.                                                                 |
| **Secret Leakage in `execve` Logs** | Tetragon records full process command lines (`argv`), exposing tokens or passwords passed as CLI flags.          | Configure `redactionFilters` and enforce secret delivery via files/env-free mounts rather than CLI arguments.                       |
| **Local-Only Log Retention**        | `export-stdout` JSON events vanish on node reboot or if an attacker kills the agent.                             | Ship `export-stdout` JSON logs off-node (e.g., Grafana Alloy or Fluent Bit) and alert on DaemonSet pod drops or missing heartbeats. |

## Rollout Strategy for Fail-Closed Clusters

1. **Audit-First Baseline**: Deploy `TracingPolicy` rules without `Sigkill` first, shipping `export-stdout` JSON to off-node SIEM/Loki storage to baseline legitimate Talos/Kubernetes system activity.
2. **Scoped Enforcement**: Enable `Sigkill` selectively on high-confidence invariants (e.g., unexpected writes to `/etc` or service-account token exfiltration from non-API workloads, or binary execution from `/tmp` inside distroless containers).
3. **Defense-in-Depth Pairing**: Combine Cilium L3/L4/L7 network policies with Tetragon syscall enforcement and strict secret management ([OpenBao & Vault on Kubernetes/Talos (Starter Draft)](../software-tools/openbao-vault-kubernetes-talos-secrets.md), [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)).

## Related Catalog Entries

- [OpenBao / Vault Secrets Management on Kubernetes & Talos (Starter Draft)](../software-tools/openbao-vault-kubernetes-talos-secrets.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Sources

- [H2 Security — Tetragon Runtime Detection on Talos Linux (Sep 25, 2026)](https://h2security.io/secure/tetragon-runtime-detection-talos/)
- [Tetragon TracingPolicy Hands-On (Mar 26, 2025)](https://medium.com/@elad492/tetragon-tracingpolicy-hands-on-7925d8b30483)
