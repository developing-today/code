# Kubernetes KEP-4192: Move Storage Version Migrator In-Tree

- **Track / Cells**: Track F (`F790-F792`)
- **Batch**: `21513-b596` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Kubernetes KEP-4192 -- Move Storage Version Migrator In-Tree](https://github.com/kubernetes/enhancements/tree/master/keps/sig-api-machinery/4192-storage-version-migrator)

## 1. Problem Statement and Background

In Kubernetes, `kube-apiserver` stores API objects in etcd using a single configured **storage version** (for built-in resources or CustomResourceDefinitions) and encrypts secrets/resources at rest using the active encryption provider or KMS key. However, changing a CRD's storage version or rotating an etcd encryption key only affects **newly written** objects; untouched existing objects remain persisted in etcd under older schema versions or legacy encryption keys until rewritten.

Previously, migrating existing objects required deploying and operating an out-of-tree `kubernetes-sigs/kube-storage-version-migrator` component. KEP-4192 (SIG API Machinery) brings the **Storage Version Migrator (SVM)** in-tree as a built-in API and `kube-controller-manager` controller so cluster upgrades and encryption-at-rest key rotations can safely rewrite stored objects using standard Kubernetes primitives.

## 2. Core API: `StorageVersionMigration`

KEP-4192 introduces the cluster-scoped `StorageVersionMigration` resource under `storagemigration.k8s.io`:

- **`spec.resource`**: Identifies the target `GroupResource` (`group`, `resource`) to migrate (e.g., `secrets` in core group `""`, or a CRD resource).
- **`spec.continueToken`**: Optional pagination cursor managed by the controller to resume interrupted list/rewrite passes across large collections.
- **`status.resourceVersion`**: Captures the fresh list `resourceVersion` observed at migration start so the controller knows the upper bound of objects requiring migration (objects created or modified after this RV are already written with the latest storage version and encryption key).
- **`status.conditions`**: Standard Kubernetes conditions (`Running`, `Succeeded`, `Failed`) reporting lifecycle progress and terminal outcomes.

## 3. In-Tree Controller Workflow

Running inside `kube-controller-manager` behind the `StorageVersionMigrator` feature gate, the controller executes a conflict-safe, idempotent rewrite loop:

1. **Snapshot `resourceVersion`**: Records a fresh `resourceVersion` in `status.resourceVersion` and sets `Running=True`.
2. **Paginated scan**: Lists objects of `spec.resource` in bounded pages (using `limit` and `continue`) to avoid overwhelming `kube-apiserver` or etcd memory.
3. **No-op rewrite (`PATCH` / `PUT`)**: For each object whose `resourceVersion` predates the migration watermark, issues an empty/no-op update or server-side write that forces `kube-apiserver` to re-encode the object in the current storage version and re-encrypt it with the active KMS/encryption-at-rest key.
4. **Optimistic concurrency safety**: If a concurrent client modifies an object during migration, the resulting `409 Conflict` means the object was already rewritten at a newer `resourceVersion` and can safely be skipped without overwriting user changes.
5. **Completion**: Once all pages are processed, marks `Succeeded=True` and `Running=False`.

## 4. Operational Use Cases and Safeguards

- **Safe CRD version deprecation**: Before removing a deprecated schema version from a CRD's `spec.versions`, operators run a `StorageVersionMigration` for that CRD and confirm `Succeeded=True`, guaranteeing zero stale-version objects remain in etcd.
- **KMS / encryption-at-rest key rotation**: After adding a new primary encryption key to `kube-apiserver`'s `EncryptionConfiguration`, running `StorageVersionMigration` across encrypted resources (such as `secrets`) re-encrypts all persisted entries before retiring the old key.
- **Garbage collection and rate limiting**: Controller client QPS/burst throttling protects control-plane latency during large cluster migrations.

## 5. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary KEP URL resolves (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-api-machinery/4192-storage-version-migrator`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.
