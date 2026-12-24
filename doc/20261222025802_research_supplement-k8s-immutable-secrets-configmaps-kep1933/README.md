# Research Supplement: Kubernetes KEP-1933 - Immutable Secrets and ConfigMaps

- **Batch / Track**: `21513-b519` / Track F (`F688-F690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: Kubernetes Enhancements SIG-Storage KEP-1933, "Immutable Secrets and ConfigMaps", https://github.com/kubernetes/enhancements/tree/master/keps/sig-storage/1933-immutable-secrets-and-configmaps

## 1. Motivation and Graduation Timeline

By default, every kubelet running a Pod that mounts a `Secret` or `ConfigMap` opens and maintains an API watch on that object so volume contents refresh on updates. In large clusters with thousands of nodes and Pods, this creates significant `kube-apiserver` watch load and exposes workloads to accidental out-of-band config mutations. KEP-1933 introduced an opt-in `immutable: true` field on `v1.Secret` and `v1.ConfigMap` (Alpha v1.18, Beta v1.19, GA v1.21).

## 2. API Semantics

- **One-Way Immutability**: Setting `immutable: true` on a `Secret` or `ConfigMap` (either at creation time or on an existing object) permanently locks its payload.
- **Rejected Mutations**: Once `immutable: true` is persisted, `kube-apiserver` rejects any modification to `data`, `stringData`, or `binaryData`, and rejects setting `immutable` back to `false`.
- **Update Pattern**: To rotate or change immutable configuration, controllers (such as Kustomize `configMapGenerator` or Helm) create a new content-hashed `Secret`/`ConfigMap` name and roll out Pods referencing the new object, then garbage-collect the superseded object.

## 3. Operational Benefits

- **Reduced Control-Plane Load**: Kubelets do not need to watch immutable `Secret` or `ConfigMap` objects after initial retrieval, reducing `kube-apiserver` memory and watch fan-out CPU.
- **Safer Rollouts**: Eliminates silent in-place configuration drift across running Pods, aligning config changes with standard Deployment/StatefulSet rollout health checks and rollback history.
