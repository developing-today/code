# Kubernetes OCI Image Volumes (`spec.volumes[].image`)

- **Batch**: `21513-b242` (`code-producer-seat`)
- **Track / Cells**: Track F (`F319`-`F321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Feature Lifecycle and Purpose

Introduced as alpha in Kubernetes v1.31, enabled by default in beta (v1.35), and stable (GA) in Kubernetes v1.36, the `image` volume source (`spec.volumes[].image`) lets a Pod mount an OCI object -- either a standard container image or an OCI artifact (such as ML model weights, static datasets, or policy bundles) -- directly into one or more containers as a **read-only** filesystem directory without baking the data into the application container image or managing a PersistentVolumeClaim.

## 2. Pod Specification and `pullPolicy` Semantics

```yaml
spec:
  containers:
    - name: worker
      image: registry.internal/app:v2
      volumeMounts:
        - name: model-weights
          mountPath: /models
  volumes:
    - name: model-weights
      image:
        reference: registry.internal/models/llama-weights:v1
        pullPolicy: IfNotPresent
```

### Resolution at Pod Startup

The kubelet resolves the OCI object at Pod startup according to `pullPolicy`:

| `pullPolicy`   | Kubelet Behavior                                                    | Failure Mode                                                   |
| -------------- | ------------------------------------------------------------------- | -------------------------------------------------------------- |
| `Always`       | Always attempts to pull the OCI reference from the registry.        | Pull failure transitions the Pod to `Failed`.                  |
| `Never`        | Never pulls; uses only locally cached layers/manifests on the node. | Missing layers or manifest transitions the Pod to `Failed`.    |
| `IfNotPresent` | Pulls only when the reference is absent from the node's local disk. | Missing locally + failed pull transitions the Pod to `Failed`. |

- **Defaulting rule**: `pullPolicy` defaults to `Always` when the `:latest` tag is specified, and `IfNotPresent` otherwise.
- **Mount properties**: The container runtime mounts the OCI object at `spec.containers[*].volumeMounts[*].mountPath` strictly **read-only**. Supported OCI artifact types depend on the node's container runtime (at minimum, every valid container image type supported by `spec.containers[*].image`).

## 3. Security Hardening and Admission Control

Because `spec.volumes[].image.reference` triggers kubelet registry pulls independently of container images, multi-tenant clusters should enforce an explicit registry allowlist using `ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1` CEL):

```cel
!object.spec.volumes.exists(
  v,
  v.?image.orValue(null) != null && !v.image.reference.startsWith("registry.internal/")
)
```

Operators should also pin immutable digests (`@sha256:...`) for ML weights or compliance bundles and audit node kubelet configuration to confirm whether `ImageVolume` is enabled on clusters running pre-GA versions.

## 4. Sources

- Kubernetes Reference -- Volume Types (`image`): https://kubernetes.io/docs/reference/storage/volume-types/
- Kubernetes v1.35 Documentation -- Volumes: https://v1-35.docs.kubernetes.io/docs/concepts/storage/volumes/
  | `pullPolicy` | Kubelet Behavior | Failure Mode |
  | --- | --- | --- |
  | `Always` | Always attempts to pull the OCI reference from the registry. | Pull failure transitions the Pod to `Failed`. |
  | `Never` | Never pulls; uses only locally cached layers/manifests on the node. | Missing layers or manifest transitions the Pod to `Failed`. |
