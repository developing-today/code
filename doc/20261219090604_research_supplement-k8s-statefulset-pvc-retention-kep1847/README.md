# Research Supplement: Kubernetes KEP-1847 StatefulSet `persistentVolumeClaimRetentionPolicy`

- **Batch**: `21513-b388` (Track F, cells `F514-F516`)
- **Primary Sources**:
  - Kubernetes Documentation, _StatefulSets_ (`persistentVolumeClaimRetentionPolicy`): <https://kubernetes.io/docs/concepts/workloads/controllers/statefulset/>
  - Kubernetes API Reference, _StatefulSet v1 apps_: <https://kubernetes.io/docs/reference/kubernetes-api/apps/stateful-set-v1/>

## 1. Problem Addressed

Historically, Kubernetes StatefulSets never deleted PersistentVolumeClaims (PVCs) created from `volumeClaimTemplates` -- neither when scaling down replicas nor when deleting the StatefulSet itself. While safe for stateful data preservation, this left orphaned PVCs behind for ephemeral or self-rebalancing workloads (such as replicated caches or distributed stores that drain data before scale-down).

## 2. API Specification

`spec.persistentVolumeClaimRetentionPolicy` configures two independent lifecycle triggers for PVCs created from `volumeClaimTemplates`:

- **`whenDeleted`** (`Retain` | `Delete`, default `Retain`): Controls whether PVCs are retained or deleted when the StatefulSet object is deleted.
- **`whenScaled`** (`Retain` | `Delete`, default `Retain`): Controls whether PVCs associated with excess ordinals are retained or deleted when `spec.replicas` is scaled down.

## 3. Controller Mechanism (OwnerReferences)

Rather than issuing direct imperative delete calls during teardown, the StatefulSet controller enforces the policy via Kubernetes garbage collection using `metadata.ownerReferences` on each managed PVC:

- Under `whenDeleted: Delete`, the controller attaches an `ownerReference` pointing to the StatefulSet so deleting the StatefulSet garbage-collects its PVCs.
- Under `whenScaled: Delete`, the controller attaches an `ownerReference` pointing to the corresponding Pod so scaling down (deleting the Pod) triggers garbage collection of that Pod's PVC.
- Under `Retain`, those owner references are omitted or removed so PVCs survive Pod/StatefulSet deletion and can be reattached upon scale-up.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Kubernetes documentation URLs resolve.
  - Kubernetes Documentation, *StatefulSets* (`persistentVolumeClaimRetentionPolicy`): <https://kubernetes.io/docs/concepts/workloads/controllers/statefulset/>
  - Kubernetes API Reference, *StatefulSet v1 apps*: <https://kubernetes.io/docs/reference/kubernetes-api/apps/stateful-set-v1/>
