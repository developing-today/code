# Kubernetes KEP-5055: DRA Device Taints and Tolerations

- **Track / Cells**: Track F (`F823-F825`)
- **Batch**: `21513-b623`
- **Primary Sources**:
  - [KEP-5055: DRA: device taints and tolerations](https://www.kubernetes.dev/resources/keps/5055/)
  - [Kubernetes 1.37 DRA Device Taints GA Overview](https://www.qovery.com/blog/kubernetes-1-37-eks-dra-device-taints-metrics-api-ga-upgrade-order)

## Overview

KEP-5055 introduces device-level taints and tolerations for Kubernetes Dynamic Resource Allocation (DRA), graduating to Stable (GA) in Kubernetes 1.37 (controlled during graduation by feature gates `DRADeviceTaints` and `DRADeviceTaintRules`). It enables drivers and cluster administrators to fence an individual unhealthy or under-maintenance device (such as a single faulty GPU on an 8-GPU node) without cordoning or draining the entire node.

## API Model and Effects

1. **`DeviceTaint` on `ResourceSlice` devices**:
   - Each device entry in a `ResourceSlice` can carry up to **16** driver-defined taints. When taints are set on any device in a `ResourceSlice`, the maximum allowed devices per `ResourceSlice` drops from 128 to **64**.
   - Valid `DeviceTaintEffect` values are:
     - `None`: Informational only; ignored during scheduling and causes no eviction.
     - `NoSchedule`: Prevents new `ResourceClaim` allocations to the tainted device unless tolerated.
     - `NoExecute`: Prevents new allocations and evicts already-running Pods using the device unless tolerated.
     - `PreferNoSchedule` (used for node taints) is **not** valid for device taints.
   - Multiple taints may share the same `Key` with different effects (e.g., `NoSchedule` and `NoExecute`).

2. **`DeviceToleration` on `DeviceRequest`**:
   - Added to `DeviceRequest` with `Key`, `Operator` (`Equal` default or `Exists`), `Value` (must be empty when `Operator` is `Exists`), and `Effect` (empty matches all effects). An empty `Key` with `Operator: Exists` matches all taint keys and values.

3. **`DeviceTaintRule` and Eviction Controller**:
   - Administrators can apply taints dynamically via `DeviceTaintRule` using a `DeviceTaintSelector` (`DeviceSelector`) without mutating driver-owned `ResourceSlice` objects.
   - A dedicated device-taint eviction controller watches tainted devices and deletes Pods using them unless tolerated (setting `DeletionTimestamp` for running Pods or Pods with finalizers, analogous to the node taint-eviction controller).

## Relevance to `developing-today/code`

Documents fine-grained hardware fault isolation, scheduling constraints, and eviction semantics for DRA-managed accelerators and devices in Kubernetes clusters.
