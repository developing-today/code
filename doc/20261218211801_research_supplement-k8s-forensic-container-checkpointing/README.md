# Research Supplement: Kubernetes Forensic Container Checkpointing

- **Batch**: `21513-b364` (`code-producer-seat`)
- **Track / Cells**: Track F (`F481`-`F483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Kubelet Checkpoint API_ (KEP-2008; `ContainerCheckpoint` feature gate) -- https://kubernetes.io/docs/reference/node/kubelet-checkpoint-api/

## 1. Kubelet Checkpoint Endpoint, RBAC, and Non-Disruptive Capture (F481)

Forensic container checkpointing (KEP-2008; alpha in v1.25, beta in v1.30) enables operators and incident responders to snapshot a running container's full process tree, memory pages, open file descriptors/sockets, and rootfs diff to disk **without terminating or alerting the container**:

- **API Endpoint**: `POST https://<node>:10250/checkpoint/<namespace>/<pod>/<container>[?timeout=<seconds>]` directly on the node's kubelet serving port.
- **Least-Privilege RBAC**: Requires `create` permission on the dedicated `nodes/checkpoint` subresource (`apiGroups: [""]`, `resources: ["nodes/checkpoint"]`, `verbs: ["create"]`), distinct from `nodes/proxy`.
- **Runtime Chain**: Kubelet invokes the CRI container engine (CRI-O or containerd), which calls the OCI runtime (`runc` or `crun`) backed by **CRIU** (Checkpoint/Restore In Userspace) to freeze the PID namespace via `ptrace`, dump state, and resume execution.

## 2. Checkpoint Archive Layout and Security Boundaries (F482)

Kubelet writes the resulting tar archive on the node at `/var/lib/kubelet/checkpoints/checkpoint-<pod>_<namespace>-<container>-<timestamp>.tar`, containing:

- `checkpoint/`: CRIU image files (`pstree.img`, memory pages, namespace and socket state, inspectable offline with `crit` / `checkpointctl`).
- `rootfs-diff.tar`: All files modified in the container's writable rootfs layer relative to the base image.
- `bind.mounts`, `config.dump`, `spec.dump`: Container metadata and mount records needed for sandboxed restore outside Kubernetes.
- `dump.log` and `stats-dump`: CRIU diagnostic log and page/timing statistics.
- **Exclusions & Sensitivity**: External attached volumes/devices are excluded from the checkpoint archive. Because the archive contains **all process memory pages** (including in-memory secrets, keys, and tokens), node checkpoint directories and exported archives must be strictly access-controlled.

## 3. Spec-Gen Invariants and Test Targets (F483)

- **Checkpoint API & Authorization Test Targets**:
  1. Verify an identity holding `create` on `nodes/checkpoint` (and NO `nodes/proxy` access) can invoke `POST /checkpoint/<ns>/<pod>/<container>`, while an identity lacking `nodes/checkpoint` receives `403 Forbidden`.
  2. Verify the target container remains in `Running` state with the same container ID and restart count after a successful checkpoint operation.
  3. Verify the generated archive path matches `/var/lib/kubelet/checkpoints/checkpoint-<pod>_<ns>-<container>-<timestamp>.tar` and contains `checkpoint/`, `rootfs-diff.tar`, `config.dump`, and `spec.dump`.
  4. Verify requests targeting a non-existent pod/container or a stopped container fail cleanly without leaving partial/corrupted archives.
- **Primary Source**: Kubernetes Documentation, *Kubelet Checkpoint API* (KEP-2008; `ContainerCheckpoint` feature gate) -- https://kubernetes.io/docs/reference/node/kubelet-checkpoint-api/
