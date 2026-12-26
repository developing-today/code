# Kubernetes Fine-Grained Supplemental Groups Control (`supplementalGroupsPolicy`: `Strict` vs. `Merge`, KEP-3619)

- **Track / Matrix Cells**: Track F (`F349`-`F351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b265` (`offset-producer-seat`)
- **Primary Sources**:
  - Kubernetes Blog, "Kubernetes v1.35: Fine-grained Supplemental Groups Control Graduates to GA" (Dec 23, 2025): https://kubernetes.io/blog/2025/12/23/kubernetes-v1-35-fine-grained-supplementalgroups-control-ga/
  - Kubernetes KEP-3619, "Fine grained SupplementalGroups control": https://www.kubernetes.dev/resources/keps/3619/
  - Kubernetes Blog, "Kubernetes 1.31: Fine-grained SupplementalGroups control" (Aug 22, 2024): https://kubernetes.io/blog/2024/08/22/fine-grained-supplementalgroups-control/

## 1. The Implicit `/etc/group` Security Gap

Before KEP-3619, Kubernetes container runtimes implicitly merged supplementary group memberships defined in the container image's `/etc/group` for the container's primary UID into the process's supplementary groups -- even when admission policies strictly constrained `runAsUser`, `runAsGroup`, `fsGroup`, and `supplementalGroups` in the Pod manifest.

In multi-tenant clusters sharing NFS or `hostPath` volumes whose directory permissions rely on GID boundaries (e.g., `drwxrwx--- nobody 60000`), a tenant could build a custom container image whose `/etc/group` assigns their allowed UID (`1000`) to an unauthorized GID (`50000`), bypassing Pod-manifest admission checks completely because the extra GID never appeared in the Pod spec.

## 2. `supplementalGroupsPolicy` Modes (`Merge` vs. `Strict`)

Introduced as Alpha in Kubernetes v1.31 and graduated to **General Availability (GA) in v1.35**, `.spec.securityContext.supplementalGroupsPolicy` explicitly controls how supplementary GIDs are attached to the first container process:

| Policy Value      | Behavior                                                                                                                                                                           | Backward Compatibility                                                                                                                         |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `Merge` (default) | Merges group memberships defined in `/etc/group` for the container's primary user with `fsGroup`, `supplementalGroups`, and `runAsGroup`.                                          | Fully backward compatible with older CRI runtimes and legacy images relying on `/etc/group`.                                                   |
| `Strict`          | Attaches **only** the explicit GIDs declared in `fsGroup`, `supplementalGroups`, and `runAsGroup`. Group memberships in the container image's `/etc/group` are completely ignored. | Requires CRI runtime support and may break images that rely on implicit `/etc/group` entries (such as `wheel`, `audio`, or custom app groups). |

```yaml
apiVersion: v1
kind: Pod
metadata:
  name: strict-gid-pod
spec:
  securityContext:
    runAsUser: 1000
    runAsGroup: 3000
    supplementalGroups: [4000]
    supplementalGroupsPolicy: Strict
```

## 3. Runtime, Node, and Observability Prerequisites

1. **CRI Runtime Versions**: Enforcing `Strict` requires **containerd v2.0+** or **CRI-O v1.31+**. Nodes advertise capability via `Node.status.features.supplementalGroupsPolicy` (populated from CRI `StatusResponse.features.supplemental_groups_policy`).
2. **Runtime Identity Inspection (`ContainerStatus.user`)**: KEP-3619 also added `.status.containerStatuses[].user.linux` (`uid`, `gid`, `supplementalGroups`) so cluster operators can audit the exact Linux UID/GIDs actually attached to running containers and detect workloads that silently depend on implicit `/etc/group` entries before enforcing `Strict` via admission policy.
3. **Admission Policy Enforcement**: In multi-tenant namespaces mounting shared POSIX/NFS filesystems, enforce `supplementalGroupsPolicy: Strict` alongside explicit `runAsUser`/`runAsGroup`/`fsGroup`/`supplementalGroups` allowlists via ValidatingAdmissionPolicy or Kyverno/OPA.
   | Policy Value | Behavior | Backward Compatibility |
   | --- | --- | --- |
   | `Merge` (default) | Merges group memberships defined in `/etc/group` for the container's primary user with `fsGroup`, `supplementalGroups`, and `runAsGroup`. | Fully backward compatible with older CRI runtimes and legacy images relying on `/etc/group`. |
   | `Strict` | Attaches **only** the explicit GIDs declared in `fsGroup`, `supplementalGroups`, and `runAsGroup`. Group memberships in the container image's `/etc/group` are completely ignored. | Requires CRI runtime support and may break images that rely on implicit `/etc/group` entries (such as `wheel`, `audio`, or custom app groups). |
