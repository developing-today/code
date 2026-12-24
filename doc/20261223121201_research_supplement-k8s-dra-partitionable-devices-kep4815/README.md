# Kubernetes KEP-4815: DRA: Add Support for Partitionable Devices

- **Track**: Track F (`F772-F774`)
- **Batch**: `21513-b583` (`code-producer-seat`)
- **Primary Sources**:
  - KEP-4815 Design Spec: _DRA: Add support for partitionable devices_ (`https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/4815-dra-partitionable-devices/README.md`, SIG Scheduling)
  - Tracking Issue: `https://github.com/kubernetes/enhancements/issues/4815` (Feature gate `DRAPartitionableDevices`, Alpha v1.32 -> Beta -> GA/Stable v1.38 per `https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/`)

## 1. Goals and Non-Goals

KEP-4815 extends Kubernetes Dynamic Resource Allocation (DRA) with structured parameters so vendors can advertise both full physical devices and **overlapping fixed-size partitions** (for example, NVIDIA MIG profiles) in a `ResourceSlice`, while guaranteeing the scheduler never allocates mutually conflicting partitions simultaneously.

- **User-Facing Continuity**: Workloads continue requesting full devices or partitions through the exact same `ResourceClaim` selection mechanism.
- **Explicit Non-Goal**: Arbitrary user-defined slicing is out of scope; only partitions explicitly advertised in a `ResourceSlice` are allocatable.

## 2. API Additions: Shared Counters and Per-Device Node Selection

1. **`SharedCounters` (on `ResourceSliceSpec`)**:
   - A list of named `CounterSet` objects, each defining named resource counters available to devices in the pool.
   - Grouping counters inside `CounterSet`s aligns counters with underlying physical devices and supports mixin references (KEP-5234).
2. **`ConsumesCounters` (on `Device`)**:
   - Declares how much each device or partition draws from named counters in a referenced `CounterSet` within the same `ResourceSlice`.
   - If insufficient counter capacity remains in the referenced `CounterSet`, the scheduler cannot allocate that device/partition.
3. **Multi-Host / Per-Device Node Selection (`PerDeviceNodeSelection`)**:
   - Adds a boolean `PerDeviceNodeSelection` field to `ResourceSliceSpec`, mutually exclusive with slice-level `NodeName`, `NodeSelector`, and `AllNodes`.
   - When `PerDeviceNodeSelection: true`, each `Device` carries its own mutually exclusive `NodeName`, `NodeSelector`, or `AllNodes` field. Such `ResourceSlice` objects must be published by a control-plane component rather than a node-local driver (since node drivers filter by slice-level `NodeName`).

## 3. Allocator Validation Invariants

KEP-4815 defines four allocator-level validation checks per resource pool:

1. Device names are unique within each resource pool.
2. `CounterSet` names are unique within each resource pool.
3. Every consumed `CounterSet` referenced by a device exists within the resource pool.
4. Every consumed counter referenced inside a consumed `CounterSet` exists in that `CounterSet`.

Note (GA clarification, PR #6460): Counters of already-allocated devices are not rechecked after allocation.
