# Kubernetes KEP-4817: ResourceClaim Device Status (`DRAResourceClaimDeviceStatus`)

## Scope and Context

- **Batch / Track**: `21513-b573` / Track F (`F760-F762`)
- **Primary KEP**: [KEP-4817: Resource Claim Status With Possible Standardized Network Interface Data](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4817-resource-claim-device-status/README.md) (SIG Node; feature gate `DRAResourceClaimDeviceStatus`, graduated to GA)
- **Downstream Reference**: [KEP-6313: Network-Isolated Pod Sandboxes](https://github.com/kubernetes/enhancements/blob/master/keps/sig-network/6313-network-isolated-pods/README.md)

## Motivation and API Surface

KEP-4817 extends Dynamic Resource Allocation (DRA) by adding `ResourceClaim.Status.Devices` (`AllocatedDeviceStatus`, including standardized `NetworkData.Addresses`). DRA drivers report network interface details, IP assignments, and configuration failure messages directly on the allocated `ResourceClaim`, enabling:

- Fast troubleshooting of failed network interface setup or misconfigured IP assignments.
- Standardized consumption by controllers such as an EndpointSlice controller reading `ResourceClaim.Status.Devices[].NetworkData.Addresses` and reference drivers like `kubernetes-sigs/cni-dra-driver`.

## Validation and Registry Strategy

- **Uniqueness and Allocation**: Each device may be reported at most once in a `ResourceClaim`, and every reported device must be present in the `ResourceClaim`'s allocation.
- **Format and Gate Gating**: Properties in `AllocatedDeviceStatus` are validated for format compliance; when `DRAResourceClaimDeviceStatus` is disabled, the registry strategy drops the field.

## Write Authorization and Operational Caveats

- **Synthetic Driver-Resource Check**: `ResourceClaim.Status.Devices` can only be populated during updates after the `ResourceClaim` is created and allocated to a node.
- **Node vs. Cluster-Wide Writers**: Node components are restricted to updating `ResourceClaim`s allocated to their own node. Non-node entities are treated as cluster-wide controllers and may update any allocated `ResourceClaim` (and may use wildcard `*` as a resource name to update across drivers).
- **Sharing Caution**: Because network interface characteristics are attached to `ResourceClaim.Status`, operators must account for whether a `ResourceClaim` is bound to a single Pod or shared across Pods with distinct share identifiers.
