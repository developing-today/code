# Research Supplement: Kubernetes KEP-2008 -- Forensic Container Checkpointing

- **Batch / Track**: `21513-b463` / Track F (`F613-F615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes KEP-2008 Design Document: https://github.com/kubernetes/enhancements/blob/master/keps/sig-node/2008-forensic-container-checkpointing/README.md
  - Kubernetes Enhancements Issue `#2008`: https://github.com/kubernetes/enhancements/issues/2008

## 1. Purpose and Forensic Workflow

KEP-2008 extends the Container Runtime Interface (CRI) and the kubelet API so cluster operators can snapshot a running container's state into a checkpoint archive without alerting or terminating the workload. The live container continues running uninterrupted, while the archive can be copied off the node and restored in an isolated sandboxed container engine for post-incident forensic inspection.

## 2. Kubelet Checkpoint API and CRI Integration

- **Endpoint**: `POST /checkpoint/{namespace}/{pod}/{container}` (optional `timeout` query parameter in seconds; defaults to the CRI timeout when `0` or omitted; duration scales with the container's memory footprint).
- **Status codes**:
  - `200 OK`: Checkpoint archive created and written beneath kubelet's `--root-dir` (default `/var/lib/kubelet/checkpoints/*.tar`).
  - `401 Unauthorized`: Caller lacks kubelet authorization.
  - `404 Not Found`: Either the `ContainerCheckpoint` feature gate is disabled or the target `{namespace}/{pod}/{container}` does not exist.
  - `500 Internal Server Error`: CRI runtime failed to checkpoint or does not implement the `CheckpointContainer` CRI RPC (`CheckpointContainerRequest`).
- **Workload isolation invariant**: A failed checkpoint request returns an error without breaking or restarting the running container.

## 3. Runtime Dependencies and Operational Controls

- **Host CRIU requirement**: Container runtimes (such as `containerd` or `CRI-O`) rely on CRIU (Checkpoint/Restore In Userspace) installed on the worker node to dump process memory and kernel state.
- **Disk hygiene**: Checkpoint archives are written uncompressed by default under `/var/lib/kubelet/checkpoints`; cluster administrators must monitor disk consumption and purge stale archives.
- **Graduation lifecycle**: Introduced as Alpha in Kubernetes 1.25 (`ContainerCheckpoint` feature gate), graduated to Beta via `kubernetes#123215`, and tracked toward GA in `enhancements#5090`.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No cluster manifests, runtime code, or build configurations are modified.
