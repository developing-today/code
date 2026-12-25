# Research Supplement: Kubernetes KEP-3063 -- Dynamic Resource Allocation with Control Plane Controller ("Classic DRA")

- **Batch**: `21513-b643` (`code-producer-seat`)
- **Track / Cells**: Track F (`F850-F852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - KEP-3063 specification: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/3063-dynamic-resource-allocation/README.md
  - KEP-3063 tracking issue (`#3063`): https://github.com/kubernetes/enhancements/issues/3063
  - Successor base architecture (KEP-4381 Structured Parameters): https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4381-dra-structured-parameters/README.md

## Overview

KEP-3063 originally introduced Dynamic Resource Allocation (DRA) in Kubernetes 1.26 using a control-plane resource driver controller and opaque driver-specific parameters ("Classic DRA") to request, share, and configure specialized hardware (such as GPUs, FPGAs, and network-attached accelerators) via Container Device Interface (CDI).

## Classic DRA Lifecycle & Objects

1. **Claim creation**: A user creates a `Pod` referencing a `ResourceClaim` or `ResourceClaimTemplate` (linked to a `ResourceClass`, optionally pre-filtering nodes via `ResourceClass.SuitableNodes`).
2. **Immediate vs. Delayed allocation**:
   - _Immediate_: The resource driver controller adds a finalizer to `ResourceClaim`, allocates the hardware, and populates `claim.status.allocation`.
   - _Delayed_: The scheduler creates a `PodSchedulingContext` with `spec.potentialNodes` and `spec.selectedNode`; the driver either allocates and sets `claim.status.allocation` + `claim.status.reservedFor` or reports `unsuitableNodes` in `PodSchedulingContext.status`.
3. **Node preparation & CDI**: Once bound, the kubelet verifies the claim is reserved for the pod (refusing startup if not), invokes the node DRA driver to prepare the resource, and passes CDI device references into the container runtime.
4. **Teardown**: On pod termination/deletion, the kubelet unprepares the resource; when `claim.deletionTimestamp` is set and `claim.status.reservedFor` is empty, the driver deallocates and clears its finalizer.

## Architectural Evolution (Role Reversal & Withdrawal in 1.32)

As Kubernetes evolved DRA toward scheduler-native evaluation with CEL expressions in **KEP-4381 (DRA with Structured Parameters)**, the roles reversed: KEP-4381 became the core DRA foundation, and in **Kubernetes 1.32**, KEP-3063 ("Classic DRA" control-plane controller with opaque parameters) was withdrawn and its code removed so DRA could stabilize cleanly around structured parameters.

## Applicability to `developing-today/code`

When auditing Kubernetes device-scheduling integrations or DRA API versions in `developing-today/code`, distinguish legacy KEP-3063 (`PodSchedulingContext` / opaque parameters, removed in 1.32) from active KEP-4381 structured-parameter DRA APIs.
