# Research Supplement: Kubernetes KEP-4191 -- Split Image Filesystem (F550-F552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track F (`F550-F552`)
- **Primary Sources**:
  - [KEP-4191: Split Image Filesystem](https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4191-split-image-filesystem/README.md) (SIG Node)
  - [Kubernetes Blog: Image Filesystem (2024-01-23)](https://kubernetes.io/blog/2024/01/23/kubernetes-separate-image-filesystem/)

## Overview

KEP-4191 enhances `kubelet` and the Container Runtime Interface (CRI) so nodes can separate read-only container image storage (`ImageFs`) onto a dedicated disk while keeping `NodeFs` and container writable layers (`ContainerFs`) on the node filesystem -- with accurate disk-usage accounting, image garbage collection, and pressure-based eviction.

## Storage Accounting and Eviction Semantics

1. **Filesystem Topology and CRI Discovery**:
   - Historically, `kubelet` assumed `NodeFs` and `ImageFs` were either shared on one disk or that images and container writable layers moved together.
   - With KEP-4191, `ContainerFs` can match either `NodeFs` or `ImageFs` (placing node ephemeral storage + writable layers on one disk while isolating read-only images on a separate disk).
   - Operators verify split detection via `crictl imagefsinfo`, which reports separate JSON filesystem statistics for the image filesystem and container filesystem (identical stats indicate an unsplit layout).
2. **Pressure-Specific Eviction Ranking**:
   - When `NodeFs` hits eviction thresholds, the eviction manager ranks pods by local volumes + container logs + container writable layers, freeing dead pods/containers first.
   - When a dedicated `ImageFs` experiences disk pressure, `kubelet` ranks and deletes unused images and marks the node unhealthy (blocking new pod admission) until image disk pressure clears.
3. **Explicit Non-Goals and Validation**:
   - Non-goals include sharing one filesystem across multiple nodes or splitting kubelet's own data across multiple filesystems; unsupported split topologies are validated and rejected with explicit errors guarded behind a feature gate.

## Relevance to `developing-today/code`

- **Read-Only vs. Writable Storage Isolation**: Separating immutable content-addressed blobs/images from mutable runtime state allows independent capacity budgets, eviction policies, and health signals without conflating read-only cache pressure with writable log exhaustion.
- **Explicit Topology Validation**: Returning hard validation errors on unsupported storage splits rather than silently misreporting disk stats prevents catastrophic eviction bugs.

## References

- Kubernetes Enhancements, "KEP-4191: Split Image Filesystem": https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/4191-split-image-filesystem/README.md
- Kubernetes Blog, "Image Filesystem": https://kubernetes.io/blog/2024/01/23/kubernetes-separate-image-filesystem/
