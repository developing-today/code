# Research Supplement: Kubernetes KEP-3141 -- Prevent Unauthorized Volume Mode Conversion

- **Batch / Track**: `21513-b449` / Track F (`F595-F597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _KEP-3141: Prevent unauthorised volume mode conversion_, `https://www.kubernetes.dev/resources/keps/3141/`

## 1. Security Problem Statement

Kubernetes `VolumeSnapshot` (GA in v1.20) allows users to restore a `PersistentVolumeClaim` (PVC) from an existing `VolumeSnapshot` via `spec.dataSource`. Before KEP-3141, nothing validated that the restored PVC's `spec.volumeMode` matched the original source PVC's volume mode (`Filesystem` vs. `Block`). An attacker with snapshot-restore permissions could convert a `Filesystem` snapshot into a raw `Block` volume (or vice versa), enabling direct manipulation of on-disk filesystem structures and potential kernel filesystem-driver exploitation on host nodes.

## 2. API and Controller Design

- **Immutable `VolumeSnapshotContent` Field**: Adds an optional, immutable `spec.sourceVolumeMode` field to `VolumeSnapshotContent`, populated by `snapshot-controller` from the source PVC when taking a snapshot.
- **Explicit Admin Opt-In Annotation**: Authorized cross-mode conversions (such as backup/restore tooling that intentionally converts modes) are gated behind the `VolumeSnapshotContent` annotation `snapshot.storage.kubernetes.io/allow-volume-mode-change: "true"`.
- **Provisioner Enforcement (`external-provisioner`)**: When dynamically provisioning a PVC whose `spec.dataSource` references a `VolumeSnapshot`:
  1. Read `spec.sourceVolumeMode` from the bound `VolumeSnapshotContent`.
  2. If `sourceVolumeMode` is unset/`nil` (pre-upgrade snapshots), allow provisioning to preserve backward compatibility.
  3. Compare `sourceVolumeMode` against the new PVC's `spec.volumeMode`.
  4. If they differ, check for `snapshot.storage.kubernetes.io/allow-volume-mode-change: "true"` on the `VolumeSnapshotContent`; if absent, block provisioning and emit a failure event.

## 3. Operational and Security Relevance

- **Defense in Depth**: Keeping `VolumeSnapshotContent` cluster-scoped and admin-controlled ensures namespace-scoped users cannot self-authorize `Filesystem` <-> `Block` conversions by editing their own `VolumeSnapshot` or `PVC` objects.
- **Zero Extra API Round Trips**: Validation in `external-provisioner` inspects the already-loaded volume/snapshot specs in memory, adding negligible provisioning latency while closing a host-kernel attack vector.
