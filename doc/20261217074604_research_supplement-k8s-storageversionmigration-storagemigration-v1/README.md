# Research Supplement: Kubernetes `StorageVersionMigration` (`storagemigration.k8s.io/v1`)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b289` / `offset-producer-seat` / Track F (`F382`-`F384`)
- **Primary Sources**:
  - [StorageVersionMigration - Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/storagemigration/storage-version-migration-v1/)
  - [Migrate Kubernetes Objects Using Storage Version Migration - Kubernetes](https://kubernetes.io/docs/tasks/manage-kubernetes-objects/storage-version-migration/)

## 1. API Schema and In-Tree Controller Mechanics

`StorageVersionMigration` (`apiVersion: storagemigration.k8s.io/v1`, governed by the `StorageVersionMigrator` feature gate and KEP-4192 moving migration in-tree from `migration.k8s.io` to `storagemigration.k8s.io`) triggers a control-plane rewrite of all stored etcd objects for a target resource to its latest storage version and active at-rest encryption key:

- **`spec.resource` (`GroupResource`, immutable)**: Identifies the target API `group` (e.g. `""` for core resources or `"example.com"` for CRDs) and `resource` plural name.
- **`status.resourceVersion`**: Populated when `kube-controller-manager` first observes the `StorageVersionMigration` object, capturing the current resource version of the target resource to compare against the garbage-collector cache during migration.
- **`status.conditions`**: Standard Kubernetes conditions (`Running`, `Succeeded`, `Failed`) carrying `status` (`True`/`False`/`Unknown`), `reason`, `message`, `lastTransitionTime`, and `observedGeneration`. Operators wait for completion with `kubectl wait --for=condition=Succeeded storageversionmigration.storagemigration.k8s.io/<name>`.

## 2. Operational Requirements and Primary Use Cases

1. **Integer `resourceVersion` Requirement**: The target resource MUST expose integer resource versions. All built-in Kubernetes resources and CustomResourceDefinitions satisfy this invariant, whereas custom aggregated API servers with non-integer resource versions will fail migration.
2. **At-Rest Encryption Key Rotation**: After rotating the primary key in `EncryptionConfiguration` (`apiserver.config.k8s.io/v1`) with `--encryption-provider-config-automatic-reload=true`, submitting a `StorageVersionMigration` forces list-and-update rewrites so pre-existing etcd records re-encrypt under the new key prefix (for example, moving from `key1` to `key2`).
3. **CRD Preferred Storage Schema Upgrades**: When a CRD transitions its `storage: true` version from `v1` to `v2`, running a `StorageVersionMigration` rewrites previously stored `v1` custom resources in etcd to `v2` so `v1` can eventually be retired safely.
4. **Upgrade / Downgrade Hygiene**: Keep `StorageVersionMigrator=true` during upgrades; prior to downgrading with the gate disabled, remove any remaining `StorageVersionMigration` objects.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify both Kubernetes documentation URLs resolve and match the `storagemigration.k8s.io/v1` specification above.
