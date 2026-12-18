# Research Supplement: Kubernetes Image Volumes (KEP-4639) -- Native OCI Artifact Mounts

- **Batch**: `21513-b181` (`code-producer-seat`)
- **Track / Cells**: Track F (`F238`-`F240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Use an Image Volume With a Pod](https://kubernetes.io/docs/tasks/configure-pod-container/image-volumes/) and [Kubernetes 1.31 Blog: Read Only Volumes Based On OCI Artifacts (KEP-4639)](https://kubernetes.io/blog/2024/08/16/kubernetes-1-31-image-volume-source/), covering OCI image/artifact volume mounts, pull policy semantics, security mount flags, and feature graduation to GA in Kubernetes v1.36.

## 2. Pod Specification & `pullPolicy` Semantics (`F238`)

- **Native OCI volume source**: Introduced as alpha in Kubernetes v1.31 (KEP-4639) and **stable (enabled by default) since Kubernetes v1.36**, `spec.volumes[].image` lets Pods reference an OCI image or artifact directly (`image.reference`) and mount it into one or more containers via `volumeMounts` without init-container copy steps or baking large data/ML weights into application images.
- **`pullPolicy` behavior** (mirrors container image pulls):
  - `Always`: kubelet always pulls the OCI reference; container creation fails if the pull fails.
  - `IfNotPresent`: pulls only if the reference is not already cached locally on the node.
  - `Never`: uses only a locally present image/artifact and fails if absent.

## 3. Layer Merging, Mount Security & `subPath` Evolution (`F239`)

- **Read-only, non-executable mount**: The container runtime merges the OCI manifest layers into a single directory (just like container rootfs layers) and mounts the volume **read-only (`ro`)** with **non-executable (`noexec`)** semantics to limit execution-surface exposure from mounted data artifacts.
- **Runtime prerequisites & `subPath`**: Requires container runtime support for image volumes. While initial v1.31 alpha lacked `subPath` mounts, current GA Kubernetes documentation supports mounting specific files or directories from an image volume via `subPath` and `subPathExpr`.

## 4. Operational Trade-Offs vs Baked Images & Persistent Volumes (`F240`)

- **Decoupled lifecycle**: Separating static assets (ML models, static web bundles, policy bundles, GeoIP databases) into dedicated OCI artifacts lets teams update data independently of application binaries while reusing existing OCI registries, digest pinning, and image-pull caching across Pods on the same node.
- **Immutable-only**: Because image volumes are strictly read-only and `noexec`, workloads needing writable scratch space or executable plugin binaries still require `emptyDir`, PVCs, or standard container layers.

## 5. Actionable Engineering Takeaways

1. **Pin `image.reference` by immutable OCI digest (`@sha256:...`)**: Guarantees deterministic artifact versions across node restarts and horizontal replicas.
2. **Use Image Volumes to decouple large static assets (models, configs, rulesets) from app images**: Shrinks app rebuild times and leverages node-local CRI layer deduplication.
3. **Verify CRI runtime support before enabling in heterogeneous node pools**: Nodes running older containerd/CRI-O versions without image-volume support will fail to start Pods referencing `volumes[].image`.

## 6. References

- [Kubernetes Documentation: Use an Image Volume With a Pod](https://kubernetes.io/docs/tasks/configure-pod-container/image-volumes/)
- [Kubernetes Blog: Read Only Volumes Based On OCI Artifacts (KEP-4639)](https://kubernetes.io/blog/2024/08/16/kubernetes-1-31-image-volume-source/)
