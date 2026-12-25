# Research Supplement: Kubernetes KEP-5981 -- DRA: Sharing Affinity for Consumable Capacity

- **Track / Cells**: Track F (`F802-F804`)
- **Batch**: `21513-b606` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-5981 (_DRA Sharing Affinity_, SIG Scheduling / WG Device Management): https://www.kubernetes.dev/resources/keps/5981/
  - Enhancements Tracking Issue: https://github.com/kubernetes/enhancements/issues/5981

## 1. Problem Statement: Non-Fungible Device Sharing

KEP-5075 (_DRA Consumable Capacity_) enabled multiple `ResourceClaim` allocations to share a single device via `allowMultipleAllocations` and capacity counters. However, KEP-5075 assumes all claims sharing a device are **fungible** -- any claim can share the device with any other claim as long as capacity remains.

In practice, many shared hardware resources enforce **sharing affinity constraints** where a device can only be shared among claims that agree on a specific configuration dimension:

- **Networking / SR-IOV / NICs**: Share a device only across pods configured for the same subnet.
- **GPUs**: Share a device only across pods belonging to the same tenant or namespace.
- **FPGAs**: Share a device only across pods using the same loaded bitstream.
- **RDMA**: Share a device only across pods using the same partition key.

## 2. Limitations of the Driver-Side Placeholder Workaround

Without native scheduler support for sharing affinity, DRA drivers must resort to a fragile dynamic-publishing workaround:

1. Publish the device initially with `capacity=1` as a placeholder.
2. Wait for the first claim to bind and determine the active affinity value (e.g., `subnet-X`).
3. Dynamically update the `ResourceSlice` device attributes and expand capacity to allow subsequent matching claims.
4. Contract capacity back to the placeholder state once all claims release.

This round-trip through the driver stalls burst scheduling throughput because subsequent matching pods cannot be scheduled until the driver observes the first allocation and mutates the `ResourceSlice`.

## 3. Scheduler Visibility and Structured Affinity Values

A central architectural design point raised during KEP-5981 review (SIG Scheduling / WG Device Management) is that driver-specific `opaque` claim parameters (`opaque.parameters`) are opaque JSON to the Kubernetes scheduler -- the scheduler does not know their schema, versioning, or decoding rules.

To let the scheduler enforce sharing affinity natively at allocation time without decoding arbitrary driver-private payloads, the KEP design direction introduces explicit scheduler-readable structured affinity fields (such as `affinityValues` alongside opaque configuration, or a broader `StructuredDeviceConfiguration` mechanism) so the scheduler can verify matching affinity values across concurrent allocations directly in memory.

## 4. Verification Focus for Integrators

1. Confirm that the first allocation to an idle consumable-capacity device establishes the active sharing-affinity key, and subsequent allocations with mismatched keys are rejected while capacity remains available to matching claims.
2. Verify that releasing all active allocations clears the established affinity binding so a different tenant/subnet/bitstream can subsequently claim the device without driver-side `ResourceSlice` churn.
