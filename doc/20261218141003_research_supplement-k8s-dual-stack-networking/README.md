# Research Supplement: Kubernetes IPv4/IPv6 Dual-Stack Networking

- **Batch**: `21513-b350` (`code-producer-seat`)
- **Track / Cells**: Track F (`F463`-`F465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _IPv4/IPv6 dual-stack_ -- https://kubernetes.io/docs/concepts/services-networking/dual-stack/

## 1. Cluster Prerequisites and Dual-Stack Pod Allocation (F463)

Kubernetes IPv4/IPv6 dual-stack networking allows concurrent allocation of both IPv4 and IPv6 addresses to Pods and Services within the same cluster:

- **Control-Plane Cluster CIDR Flags**:
  - `kube-apiserver`: `--service-cluster-ip-range=<IPv4 CIDR>,<IPv6 CIDR>` (the first CIDR sets the cluster's **primary** IP family).
  - `kube-controller-manager`: `--cluster-cidr=<IPv4 CIDR>,<IPv6 CIDR>` and `--service-cluster-ip-range=<IPv4 CIDR>,<IPv6 CIDR>` with `--node-cidr-mask-size-ipv4` and `--node-cidr-mask-size-ipv6`.
  - `kube-proxy` and CNI plugin: Must support dual-stack routing/NAT rules (`--cluster-cidr=<IPv4 CIDR>,<IPv6 CIDR>`).
- **Pod Status Fields**:
  - `status.podIPs`: Ordered list containing up to two entries (one IPv4, one IPv6); the first entry matches the cluster's primary IP family and is mirrored in the legacy singular `status.podIP` field.
  - `status.hostIPs`: Similarly lists both node IPs alongside legacy `status.hostIP`.

## 2. Service `ipFamilyPolicy` and `ipFamilies` Semantics (F464)

Every Kubernetes `Service` controls IP family allocation via two interacting fields in `spec`:

1. **`ipFamilyPolicy`**:
   - **`SingleStack`** (default if omitted): Allocates a single `ClusterIP` from the first configured family in `ipFamilies` (or the cluster's primary IP family if `ipFamilies` is omitted).
   - **`PreferDualStack`**: Allocates both IPv4 and IPv6 `ClusterIP`s on a dual-stack cluster, or falls back cleanly to a single `ClusterIP` on a single-stack cluster.
   - **`RequireDualStack`**: Requires both IPv4 and IPv6 `ClusterIP` allocation; creation fails validation on single-stack clusters or if two distinct families cannot be satisfied.
2. **`ipFamilies`**:
   - Explicitly selects family preference order: `["IPv4"]`, `["IPv6"]`, `["IPv4", "IPv6"]`, or `["IPv6", "IPv4"]`.
   - The first entry in `ipFamilies` determines the primary family placed at `spec.clusterIPs[0]` (and mirrored into legacy `spec.clusterIP`).
   - Mutability rule: `spec.clusterIPs[0]` (primary family) is immutable after creation; a `SingleStack` Service can be upgraded in-place to `PreferDualStack`/`RequireDualStack` (appending a secondary IP) or downgraded back to `SingleStack` (releasing the secondary IP), provided the primary family does not change.

## 3. `EndpointSlice`, Egress, and Spec-Gen Invariants (F465)

- **Separate `EndpointSlice` Per Address Family**: Unlike legacy `Endpoints` (which only tracks a single address family), the EndpointSlice controller maintains **separate `EndpointSlice` objects** for `addressType: IPv4` and `addressType: IPv6` for each dual-stack Service.
- **Headless Services (`clusterIP: None`)**: Still respect `ipFamilyPolicy` and `ipFamilies` to determine which `EndpointSlice` address families (and therefore which `A` / `AAAA` DNS records) are published by CoreDNS.
- **Manifest & Admission Test Targets**:
  1. Verify `ipFamilyPolicy: SingleStack` with `ipFamilies: ["IPv4", "IPv6"]` (2 entries) is rejected by Service admission validation.
  2. Verify `ipFamilyPolicy: RequireDualStack` with only 1 entry in `ipFamilies` (or on a single-stack cluster) fails validation.
  3. Verify `spec.clusterIP` always equals `spec.clusterIPs[0]` and matches `spec.ipFamilies[0]`.
  4. Verify dual-stack Service produces distinct `EndpointSlice` objects with `addressType: IPv4` and `addressType: IPv6`.
- **Primary Source**: Kubernetes Documentation, *IPv4/IPv6 dual-stack* -- https://kubernetes.io/docs/concepts/services-networking/dual-stack/
