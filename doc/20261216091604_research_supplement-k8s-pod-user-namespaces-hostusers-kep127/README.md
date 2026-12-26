# Kubernetes User Namespaces for Pods (`pod.spec.hostUsers: false`, KEP-127)

- **Batch**: `21513-b244` (`code-producer-seat`)
- **Track / Cells**: Track F (`F322`-`F324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Isolation Model and Pod Spec API

KEP-127 introduces `pod.spec.hostUsers` (`*bool`) to run Pods inside a dedicated Linux user namespace. When `hostUsers` is omitted or `true`, containers share the host user namespace; when set to `false`, the kubelet and CRI runtime allocate an isolated, non-overlapping host UID/GID range for the Pod so UID `0` inside the container maps to an unprivileged host UID outside the namespace.

```yaml
apiVersion: v1
kind: Pod
metadata:
  name: isolated-workload
spec:
  hostUsers: false
  containers:
    - name: app
      image: example.com/app:v1
```

Operators verify activation from inside a container via `cat /proc/self/uid_map`: a pod running in a dedicated user namespace shows a shifted non-root host mapping rather than the host identity mapping `0 0 4294967295`.

## 2. ID-Mapped Mounts and Kernel / Runtime Prerequisites

- **ID-mapped mounts (Linux 5.12+ / 6.3+ for full tmpfs/overlayfs support)**: Historically, mapping container UIDs to shifted host UIDs required recursively `chown`ing every file in mounted volumes at pod startup. KEP-127 uses Linux idmapped mounts to translate UIDs/GIDs on the fly in the VFS layer with zero recursive `chown` startup penalty.
- **CRI runtime advertisement**: Both the node kernel and the CRI runtime handler (e.g., `containerd` advertising `RuntimeHandlerFeatures.UserNamespaces`) must support user namespaces; otherwise the kubelet rejects pod creation (`ContainerCreating` with an event error).
- **Version skew milestones**: Starting in Kubernetes 1.30, kubelets reject `hostUsers: false` if the feature is disabled rather than silently ignoring it; Kubernetes 1.33 enabled user namespaces by default, and Kubernetes 1.36 graduated the feature to GA.

## 3. Operational Constraints and Threat-Model Boundaries

| Constraint / Boundary           | Behavior under `hostUsers: false`                                                                                                                                              |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Immutability**                | `pod.spec.hostUsers` is immutable on a running Pod; rollout changes require recreating Pods via a controller (`Deployment`, `StatefulSet`).                                    |
| **Unsupported volume types**    | Volume types lacking idmapped mount support (such as raw block devices, and variable NFS server/kernel combinations) fail pod creation or require testing.                     |
| **Host capabilities & `/proc`** | `CAP_SYS_MODULE` (loading kernel modules) and host `/proc` or `/sys` inspection do not work; node-exporter or kernel-module DaemonSets must stay outside `hostUsers: false`.   |
| **Shared host kernel**          | User namespaces drastically shrink container-escape and `CAP_NET_ADMIN` blast radius, but pods still share the host kernel (unlike micro-VM runtimes such as Kata Containers). |

## 4. Sources

- Kubernetes Enhancements -- KEP-127 (Support User Namespaces): https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/127-user-namespaces/README.md
- Kubernetes 1.36 User Namespaces GA Analysis: https://www.vcluster.com/blog/kubernetes-1-36-user-namespaces-are-finally-ga-and-why-it-ma
  | Constraint / Boundary | Behavior under `hostUsers: false` |
  | --- | --- |
  | **Immutability** | `pod.spec.hostUsers` is immutable on a running Pod; rollout changes require recreating Pods via a controller (`Deployment`, `StatefulSet`). |
  | **Unsupported volume types** | Volume types lacking idmapped mount support (such as raw block devices, and variable NFS server/kernel combinations) fail pod creation or require testing. |
  | **Host capabilities & `/proc`** | `CAP_SYS_MODULE` (loading kernel modules) and host `/proc` or `/sys` inspection do not work; node-exporter or kernel-module DaemonSets must stay outside `hostUsers: false`. |
  | **Shared host kernel** | User namespaces drastically shrink container-escape and `CAP_NET_ADMIN` blast radius, but pods still share the host kernel (unlike micro-VM runtimes such as Kata Containers). |
