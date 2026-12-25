# Kubernetes Pod User Namespaces (`spec.hostUsers: false`)

- **Track / Cells**: Track F (`F442`, `F443`, `F444`)
- **Batch**: `21513-b334` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://kubernetes.io/docs/concepts/workloads/pods/user-namespaces/

## 1. Opt-In Isolation Model

Linux user namespaces isolate container UIDs/GIDs from host UIDs/GIDs and scope Linux capabilities strictly to the pod's user namespace.

- **Pod configuration**: Set `pod.spec.hostUsers: false` to opt into a dedicated user namespace for all containers (`containers`, `initContainers`, and `ephemeralContainers`).
- **Disjoint host ID allocation**: The kubelet assigns each user-namespaced pod a non-overlapping host UID/GID range so no two pods on the same node share a host mapping.
- **Scoped capabilities**: Capabilities such as `CAP_SYS_ADMIN` apply only within the pod's user namespace and are void on the host; `CAP_SYS_MODULE` cannot load host kernel modules even if granted inside the pod.
- **Volume semantics**: `runAsUser`, `runAsGroup`, and `fsGroup` continue to refer to container-side IDs, and idmap mounts ensure volume inode ownership behaves consistently without leaking host IDs.

## 2. Node, Runtime, and Subordinate ID Requirements

- **CRI runtime support**: Requires `containerd >= 2.0` or `CRI-O >= 1.25`.
- **Filesystem support**: Underlying filesystems used for pod volumes must support Linux idmap mounts.
- **Subordinate UID/GID constraints for the kubelet user**:
  1. Starting subordinate ID must be `>= 65536` and a multiple of `65536` (host range `0-65535` is excluded).
  2. Total subordinate ID count must be a multiple of `65536` and at least `65536 * maxPods`.
  3. Identical single-line non-overlapping ranges must be configured for both subordinate UIDs and GIDs.

## 3. Pod Spec Limitations and Kubelet Metrics

- **Disallowed host namespaces**: Setting `hostUsers: false` cannot be combined with `hostNetwork: true`, `hostIPC: true`, or `hostPID: true`.
- **Observability metrics**: The kubelet exports `started_user_namespaced_pods_total` (attempted creations) and `started_user_namespaced_pods_errors_total` (creation failures) for Prometheus monitoring.
