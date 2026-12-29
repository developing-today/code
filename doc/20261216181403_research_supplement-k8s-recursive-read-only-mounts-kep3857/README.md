# Research Supplement: Kubernetes Recursive Read-Only Mounts (`recursiveReadOnly`, KEP-3857)

- **Track / Cells**: Track F (`F346`-`F348`)
- **Batch**: `21513-b262`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

Historically in Kubernetes, setting `readOnly: true` on a container `volumeMount` made only the top-level mount point read-only on Linux; any nested sub-mounts beneath it (such as a writable NFS mount at `/mnt/my-nfs-server` under a `readOnly: true` mount at `/mnt`) remained **writable** inside the container. KEP-3857 (SIG Node; Alpha in Kubernetes v1.30, graduated through v1.33) introduces `volumeMounts[].recursiveReadOnly` using Linux's `mount_setattr(2)` syscall with `MOUNT_ATTR_RDONLY` and `AT_RECURSIVE` (`rro` OCI mount option) to enforce true recursive immutability across an entire mount subtree.

## 2. API Modes and Validation Rules

`volumeMounts[].recursiveReadOnly` accepts three values and is **only valid when `readOnly: true`** (if `readOnly: false`, `recursiveReadOnly` must be unspecified):

| Mode                 | Behavior                                                                                                                                        | `mountPropagation` Constraint |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------- |
| `Disabled` (default) | Traditional non-recursive read-only mount (preserved for backward compatibility).                                                               | Any allowed mode              |
| `IfPossible`         | Applies recursive read-only (`rro`) when supported by kernel + CRI + OCI runtime; falls back cleanly to non-recursive read-only if unsupported. | Must be `None` or unspecified |
| `Enabled`            | Strictly requires recursive read-only (`rro`); kubelet refuses/terminates the Pod with an error if the node runtime lacks support.              | Must be `None` or unspecified |

- **Status Reporting**: When recognized by kubelet and kube-apiserver, `status.containerStatuses[].volumeMounts[].recursiveReadOnly` reports the effective resolved state (`Enabled` or `Disabled`).

## 3. Infrastructure Prerequisites and Diagnostics

- **Minimum Stack Requirements**:
  - Linux kernel `>= 5.12` (providing `mount_setattr(2)` with `MOUNT_ATTR_RDONLY | AT_RECURSIVE`).
  - CRI runtime: `containerd >= 2.0` (or equivalent CRI supporting `RecursiveReadOnlyMounts`).
  - OCI runtime: `runc >= 1.1` or `crun >= 1.4` (`1.8.6+` recommended per Kubernetes blog).
- **Verification & Troubleshooting Commands**:
  - Check OCI support: `runc features | jq .mountOptions` (must contain `"rro"`).
  - Check CRI and node advertisement: `crictl info` and `kubectl get nodes -o json | jq '[.items[].status.runtimeClasses[].features]'` for `RecursiveReadOnlyMounts`.
  - If an OCI runtime advertises support but fails at mount time, the Pod enters `CrashLoopBackOff` and the underlying error appears in `status.containerStatuses[0].lastState.terminated.message`.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216181403_research_supplement-k8s-recursive-read-only-mounts-kep3857/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- Kubernetes KEP-3857: Recursive read-only mounts (`https://www.kubernetes.dev/resources/keps/3857/`)
- Kubernetes Blog (Akihiro Suda, April 23, 2024): "Kubernetes 1.30: Read-only volume mounts can be finally literally read-only" (`https://kubernetes.io/blog/2024/04/23/recursive-read-only-mounts/`)
- Cloudsmith Kubernetes 1.33 overview: `https://cloudsmith.com/blog/kubernetes-1-33-what-you-need-to-know`
