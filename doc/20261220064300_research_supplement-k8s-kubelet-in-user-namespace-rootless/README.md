# Research Supplement: Kubernetes `KubeletInUserNamespace` (Rootless Mode)

- **Batch**: `21513-b431` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F571-F573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Kubernetes v1.37 Blog Post (_KubeletInUserNamespace (aka Rootless mode) Graduates to Beta_, Akihiro Suda, September 4, 2026): https://kubernetes.io/blog/2026/09/04/kubernetes-v1-37-rootless-beta/

## 1. Architecture and Beta Graduation (v1.37)

Kubernetes v1.37 promotes the `KubeletInUserNamespace` feature gate to **Beta (enabled by default)**. With rootless mode active, all node-level components -- `kubelet`, CRI and OCI runtimes, CNI plugins, and `kube-proxy` -- run as an unprivileged non-root user on the host inside a Linux user namespace.

- **Safe Default for Rootful Clusters**: Enabling the feature gate does _not_ automatically move an existing rootful kubelet into a user namespace; existing rootful clusters see zero behavioral change.
- **Orthogonal to Pod User Namespaces**: `KubeletInUserNamespace` is distinct from `UserNamespacesSupport` (`hostUsers: false` pods, enabled by default in v1.33) and composes with it without conflict, enabling **Kubernetes-in-Kubernetes** where a nested cluster runs inside a parent cluster's user-namespaced pod without `privileged: true`.

## 2. Node Observability and Scheduling Controls

- **`runningInUserNamespace` Node Property**: `kubectl get nodes -o yaml` reports whether each node's kubelet is running in a user namespace via the `runningInUserNamespace` property.
- **Taints and Labels for Root-Requiring Workloads**: Administrators can use `runningInUserNamespace` to apply node labels or taints so DaemonSets or installers requiring real host root privileges (such as certain CNI plugin installers) are not scheduled onto rootless nodes.
- **CI Conformance**: Kubernetes runs node conformance E2E tests on rootless clusters via `ci-kubernetes-e2e-kind-rootless`.

## 3. Ecosystem Prerequisites and Related KEPs

Key upstream dependencies and follow-on enhancements supporting rootless and nested Kubernetes deployments:

- Linux kernel v6.3 (2023): idmapped `tmpfs` support.
- `containerd` v2.1 (2025): writable cgroups support.
- Active follow-up KEPs: **KEP-5474** (writable cgroups for unprivileged containers) and **KEP-5714** (configurable cgroup namespace unsharing).

## 4. Verification Checklist (Integrator)

- Confirm the Kubernetes blog URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero forbidden closing keywords.
