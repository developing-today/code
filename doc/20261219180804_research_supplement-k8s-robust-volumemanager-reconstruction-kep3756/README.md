# Research Supplement: Kubernetes KEP-3756 -- Robust VolumeManager Reconstruction After Kubelet Restart (F538-F540)

- **Batch**: `21513-b406` (`code-producer-seat`)
- **Track**: Track F (`F538-F540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `8e9c9fcb75d1720e78df70117cc0a27db7df041d`
- **Primary Sources**:
  - Kubernetes Enhancements KEP-3756 README: https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/3756-volume-reconstruction/README.md?plain=1
  - Kubernetes Enhancements Tracking Issue #3756 (`NewVolumeManagerReconstruction` GA): https://github.com/kubernetes/enhancements/issues/3756

## 1. Specification Summary

**KEP-3756** (_Robust VolumeManager reconstruction after kubelet restart_, SIG Storage, graduated to **GA** via `NewVolumeManagerReconstruction`) redesigns how the kubelet's `VolumeManager` rebuilds its **Actual State of the World (ASW)** after a kubelet restart so that mounted volumes are accurately discovered before any unmount or cleanup decisions run.

## 2. Startup Reconciliation Flow

1. **OS-First ASW Reconstruction (Uncertain State)**: On startup, before relying on network calls to the API server, kubelet inspects the host OS and `/var/lib/kubelet/pods` to reconstruct **all** mounted volumes into ASW marked as _uncertain_.
2. **Parallel DSW Population and API Enrichment**: In parallel, the Desired State of the World Populator (DSWP) populates DSW from the API server and static pods. Once API server connectivity is available, reconstructed ASW entries are enriched with API metadata (such as `node.status`), and reconstructed volumes are reported once to `node.status.volumesInUse`.
3. **Guarded Unmount and Orphan Cleanup**: Only **after** DSW is fully populated and reconciled with `node.status` does `VolumeManager` invoke `unmountVolumes()` (`TearDown` for pod-local mounts in ASW but not DSW) and `unmountDetachDevices()` (`UnmountDevice` for global mounts in ASW but not DSW). If reconstruction fails for a volume directory, kubelet cannot invoke the volume plugin directly, so it attempts a best-effort unmount and orphan directory cleanup while surfacing reconstruction and orphan-cleanup metrics.
4. **Node-Local Scope & Version Skew Safety**: Because the change is strictly local to kubelet startup reconciliation and alters no Kubernetes API objects or on-disk mount layouts, it introduces no version-skew coupling with other cluster components.

## 3. Relevance to `developing-today/code`

- **Crash-Recovery State Reconciliation**: KEP-3756's "scan local OS reality first into an uncertain actual-state table, wait for full desired-state population, then reconcile deletions" pattern prevents destructive premature cleanup after daemon restarts -- directly applicable to local-first storage daemons, workspace mount/cache managers, and sandbox lifecycle controllers.
