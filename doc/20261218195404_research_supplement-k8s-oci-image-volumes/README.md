# Research Supplement: Kubernetes OCI Image Volumes

- **Batch**: `21513-b361` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F478`-`F480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Use an Image Volume With a Pod_ -- https://kubernetes.io/docs/tasks/configure-pod-container/image-volumes/

## 1. OCI Artifact Mounting via `spec.volumes[*].image` (F478)

Kubernetes **Image Volumes** (KEP-4639, feature gate `ImageVolume`, alpha in v1.31 / beta in v1.33) allow a Pod to mount an OCI container image or OCI artifact directly as a **read-only** filesystem volume inside one or more containers -- decoupling large read-only datasets, ML model weights, policy bundles, or binary toolchains from the base application container image:

- **Volume Specification (`spec.volumes[*]`)**:
  - `image.reference` (`string`, required): OCI image/artifact reference (tag or immutable `@sha256:...` digest).
  - `image.pullPolicy` (`Always`, `IfNotPresent`, `Never`): Follows the same default rule as container images (`Always` if tag is `:latest` or omitted without digest; `IfNotPresent` otherwise).
- **CRI Runtime Support**: The `kubelet` pulls the OCI image using the Pod's `imagePullSecrets` (shared with regular containers) and delegates mounting the unpacked read-only image layers via CRI (`Mount.Image`) to the container runtime (containerd / CRI-O).

## 2. Security Boundaries and Unsupported Mount Options (F479)

- **Strictly Read-Only & No-Exec Hardening**:
  - Image volumes are ALWAYS mounted **read-only** (`readOnly: true`); attempting to write to an image volume fails with `EROFS` (`Read-only file system`).
  - Image volume mounts are non-executable (`noexec`) or subject to runtime mount hardening and do NOT honor `fsGroup` / `chown` recursive ownership rewriting (immutable shared layers).
- **Unsupported `volumeMounts` Fields**: `subPath` and `subPathExpr` are initially disallowed on image volumes to avoid symlink-escape / path-traversal attacks across OCI layers (or rejected by API validation depending on release).
- **Shared Layer Efficiency**: Because the OCI layers live in the node's CRI image store and are mounted read-only, multiple Pods on the same node referencing the same `@sha256:...` artifact share the underlying on-disk layers without duplicating storage or re-downloading.

## 3. Spec-Gen Invariants and Test Targets (F480)

- **Pull-Failure Lifecycle**: If `image.reference` fails to pull (e.g., invalid digest, auth failure without `imagePullSecrets`), the Pod remains in `Pending` / `ContainerCreating` with an `ImageInspectError` / `ErrImagePull` event rather than starting with an empty directory.
- **Volume & Runtime Test Targets**:
  1. Verify a Pod declaring `volumes[*].image` mounts the OCI artifact files at `volumeMounts[*].mountPath` readable by the container process.
  2. Verify attempting to create or modify a file inside the mounted image volume fails with `EROFS`.
  3. Verify `pullPolicy: Never` fails to start the Pod when the OCI image is not pre-cached on the node, while `pullPolicy: IfNotPresent` pulls and caches it once.
  4. Verify private registry image volumes authenticate cleanly using `spec.imagePullSecrets`.
