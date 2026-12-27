# Cozystack version and upgrade policy

This policy covers the version pin and upgrade acceptance criterion in
[cluster epic #1087](https://github.com/developing-today/code/issues/1087).
It applies before the first install as well as every later upgrade. The
readiness gate in `scripts/cluster_cozystack_readiness.py` enforces the
machine-checkable parts of this policy.

## Selecting and recording a pin

- Treat Cozystack `v1.6.4` as the research baseline only. Recheck the
  supported Cozystack, Talos, and TALM versions when the first cluster is
  ready; this document does not assert that `v1.6.4` is still supported.
- Select a stable release that the chosen Talos and TALM versions support.
  Record the exact `major.minor.patch` release in the committed Cozystack
  configuration and use the TALM preset path. Never deploy `latest`, a
  range, or another floating version.
- Keep the version pin and the declarative configuration in Git. Do not
  create hand-built cluster state as a substitute for committed config.

## Upgrade rules

1. Start only when Talos bootstrap and cluster interconnect are complete,
   the committed configuration validates, and the current nodes are
   healthy. Record the current and target exact versions in the change.
2. Back up the etcd state and the committed configuration before changing
   the pin. Verify that the backup is usable before proceeding.
3. Upgrade only to a newer version in the same major release, at most one
   minor version ahead of the current pin. Patch upgrades within that
   boundary are allowed. Do not skip a minor release or cross a major
   release under this policy.
4. Use the supported Cozystack/TALM staged upgrade procedure. Pause at
   each stage and verify API, dashboard, storage, and networking health
   with recorded evidence before continuing.
5. Schedule the change in a documented maintenance window. If a stage
   fails, stop the rollout, restore the previous committed pin, and use
   the verified etcd backup to return to the recorded pre-upgrade state.
   Re-run the health checks before declaring recovery complete.

The readiness gate must pass for both install and upgrade plans. An
upgrade plan must include the exact current version, target version,
verified nodes and health evidence, plus the backup, staged-rollout,
maintenance-window, and rollback fields. Any future policy change should
update this document and the readiness gate together.
