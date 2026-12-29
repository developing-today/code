# Research Supplement: Kubernetes KEP-2413 -- Seccomp by Default (`SeccompDefault`) (F622-F624)

- **Batch / Track**: `21513-b469` / Track F (`F622-F624`)
- **Primary Sources**:
  - Kubernetes Enhancements Issue #2413: Kubelet option to enable seccomp by default (`https://github.com/kubernetes/enhancements/issues/2413`)
  - KEP-2413 Specification (`https://www.kubernetes.dev/resources/keps/2413/`)
  - Kubernetes v1.22 Blog: Enable seccomp for all workloads (`https://v1-37.docs.kubernetes.io/blog/2021/08/25/seccomp-default/`)
  - Kubernetes v1.27 Release Blog (`https://kubernetes.io/blog/2023/04/11/kubernetes-v1-27-release/`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Motivation and Graduation History

Led by **SIG Node** and **SIG Security**, KEP-2413 introduces a kubelet-level opt-in that changes the default seccomp profile for workloads without an explicit `securityContext.seccompProfile` from **`Unconfined`** (seccomp disabled) to **`RuntimeDefault`** (the container runtime's default syscall filter), reducing kernel attack surface against container escapes and 0-day exploits.

| Stage       | Kubernetes Release | `SeccompDefault` Feature Gate Default  | Tracking PRs |
| ----------- | ------------------ | -------------------------------------- | ------------ |
| Alpha       | `v1.22`            | `false`                                | `k/k#101943` |
| Beta        | `v1.25`            | `true`                                 | `k/k#110805` |
| Stable (GA) | `v1.27`            | `true` (locked / subsequently removed) | `k/k#115719` |

## 2. Dual Opt-In Activation Model

Even when the `SeccompDefault` feature gate is enabled (or after GA in v1.27), kubelet **does not silently switch existing nodes** to `RuntimeDefault`. Cluster administrators explicitly opt in per node via either:

- Kubelet configuration file: `seccompDefault: true`
- Kubelet CLI flag: `--seccomp-default`

Workloads that explicitly configure `seccompProfile.type: Unconfined` or a `Localhost` custom profile continue to honor their explicit pod/container specification.

## 3. Safe Rollout and Failure-Detection SLIs

KEP-2413 documents a staged, per-node rollout strategy to catch workloads that invoke syscalls blocked by `RuntimeDefault`:

1. **Staging Validation**: Test workloads with `RuntimeDefault` before flipping node defaults; assign explicit `Unconfined` or custom profiles to legitimate exceptions.
2. **Audit-Mode Diagnostics**: Temporarily swapping `SCMP_ACT_ERRNO` to `SCMP_ACT_LOG` in a test profile surfaces blocked syscalls in `auditd` / `syslog` without terminating containers.
3. **Production SLIs**: Monitor `kube_pod_container_status_restarts_total` and reproducible `permission denied` (`EPERM`) container exits or log errors when enabling `seccompDefault` node-by-node.

## 4. Specification and Design Implications for `developing-today/code`

1. **Staged Security-Default Rollouts**: Tightening default sandboxing policies in existing fleets requires a node/instance opt-in switch (`seccompDefault`), explicit workload escape hatches (`Unconfined` / custom), and audit-log (`SCMP_ACT_LOG`) dry-run observability.
2. **Concrete Rollback SLIs**: Security-hardening specs should pair every tightening toggle with exact failure indicators (restart-rate deltas, `EPERM` diagnostics) rather than relying on manual incident discovery.
