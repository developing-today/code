# Research Supplement: Kubernetes KEP-1880 -- Multiple Service CIDRs

- **Track / Slice**: Track F (F643-F645)
- **Batch**: `21513-b485` (`offset-producer-seat`)
- **Base Commit**: `0b76babe884f7f9362155acf8bda78329afb481a`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes SIG Network, _KEP-1880: Multiple Service CIDRs_ ([github.com/kubernetes/enhancements/blob/master/keps/sig-network/1880-multiple-service-cidrs/README.md](https://github.com/kubernetes/enhancements/blob/master/keps/sig-network/1880-multiple-service-cidrs/README.md)); Kubernetes Blog, _Kubernetes v1.33: Octarine_ ([kubernetes.io/blog/2025/04/23/kubernetes-v1-33-release/](https://kubernetes.io/blog/2025/04/23/kubernetes-v1-33-release/))

## 1. Motivation and Graduation Timeline

Historically, Kubernetes allocated `Service` ClusterIPs from a single static IP range passed to `kube-apiserver` via `--service-cluster-ip-range` and stored in a fixed bitmap allocator. Expanding or replacing an exhausted ClusterIP range required disruptive control-plane reconfiguration or cluster rebuilds, and IPv6 ranges were constrained by bitmap size limits.

**KEP-1880 (Multiple Service CIDRs)** graduated to **Beta in Kubernetes v1.31** and **GA / Stable in Kubernetes v1.33**, replacing the static bitmap model with declarative, dynamically extensible Kubernetes API objects.

## 2. Core API Objects and Lifecycle Semantics

| Component                             | Design and Operational Behavior                                                                                                                                                                                                                                          |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`ServiceCIDR` object**              | Declares one or more IPv4/IPv6 CIDR blocks available for Service ClusterIP allocation. Administrators can create additional `ServiceCIDR` objects at runtime to expand available Service IP space without restarting control-plane components or rebuilding the cluster. |
| **`IPAddress` object**                | Represents an individual allocated ClusterIP with a **1-to-1 relationship** to the owning `Service`, reconciled by the control-plane controller.                                                                                                                         |
| **Deletion protection (finalizer)**   | Deleting a `ServiceCIDR` is guarded by a **finalizer** while any `IPAddress` object still references an address within that CIDR, preventing dangling allocations or accidental IP reuse during range migrations.                                                        |
| **Overlapping `ServiceCIDR`s**        | Overlapping `ServiceCIDR` definitions are **permitted**; combined with `IPAddress` uniqueness and finalizer protection, this allows operators to grow, shrink, or smoothly rotate CIDR ranges in place.                                                                  |
| **Bootstrap `default` `ServiceCIDR`** | `kube-apiserver` ensures a **`default` `ServiceCIDR`** exists matching `--service-cluster-ip-range` so core bootstrap services such as `kubernetes.default` remain continuously allocatable and backward-compatible.                                                     |
| **IPv6 range sizing**                 | Replacing the legacy bitmap allocator removes the previous IPv6 CIDR size limitation for Service IP ranges.                                                                                                                                                              |

## 3. Operational Takeaways for Cluster Networking

1. **Zero-downtime ClusterIP expansion**: Clusters approaching Service IP exhaustion can add a new `ServiceCIDR` dynamically rather than scheduling a full cluster migration.
2. **Safe CIDR rotation**: To retire an old `ServiceCIDR`, create the replacement `ServiceCIDR`, mark the old one for deletion (the finalizer blocks removal while active `IPAddress` objects remain), and recreate Services onto the new range until the finalizer clears automatically.
3. **Network policy and firewall alignment**: Because ClusterIPs can now span multiple `ServiceCIDR` blocks, external routing, CNI masquerade rules, and audit tooling should watch `ServiceCIDR` objects rather than assuming a single static `--service-cluster-ip-range` flag.
