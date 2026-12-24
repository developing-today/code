# Runbook -- `StorageVersionMigration` for CRD upgrades and KMS rotation (#27192)

Companion to the research supplement in this directory
(`README.md`, batch 21513-b289 Track F). Standardizes how
`storagemigration.k8s.io/v1` `StorageVersionMigration` objects are
used for the two jobs they exist for:

1. rewriting stored objects after a CRD's preferred (`storage: true`)
   version changes, so the old version can be retired;
2. re-encrypting stored objects after an at-rest encryption (KMS)
   key rotation, so no etcd record remains under the old key.

## Scope and divergence

Code search on 2026-12-24 found no `StorageVersionMigration`
manifest or automation in `developing-today/code` outside research
supplements (this one and the KEP-4192 supplement). No cluster
procedure in this repo performs storage migration today. This
runbook binds the first one: ad-hoc `kubectl` rewrites
(`kubectl get ... -o yaml | kubectl replace -f -` loops) are not an
acceptable substitute once the in-tree migrator is available.

## Preconditions (check before creating any migration object)

- [ ] `StorageVersionMigrator` feature gate enabled on
      kube-apiserver and kube-controller-manager, and the
      `storagemigration.k8s.io/v1` API is served
      (`kubectl api-resources | grep storageversionmigrations`).
- [ ] Integer `resourceVersion` pre-check: the target resource must
      expose integer resource versions. Built-in resources and CRDs
      do; custom aggregated API servers may not, and migration
      against them fails. Confirm the target is a built-in or CRD
      resource before proceeding; for aggregated APIs, stop and use
      that server's own migration path.
- [ ] For CRD upgrades: the new version is already served and marked
      `storage: true`, conversion webhooks (if any) handle both
      directions, and clients writing the old version are drained
      or known to be converted on write.
- [ ] For KMS rotation: the new key is already primary in
      `EncryptionConfiguration` and apiservers have reloaded it
      (`--encryption-provider-config-automatic-reload=true` or a
      rolling restart). Migrating before the new key is primary
      re-encrypts under the old key and proves nothing.
- [ ] etcd snapshot taken, or the cluster's normal backup confirmed
      current. Migration rewrites every stored object of the target
      resource; treat it as a bulk write.
- [ ] Load awareness: migration is a list-and-update sweep. On large
      resources, schedule it off-peak and watch apiserver request
      latency and etcd compaction during the run.

## Procedure

Create one object per target resource. `spec.resource` is immutable;
a wrong group/resource means delete and recreate, not edit.

```yaml
apiVersion: storagemigration.k8s.io/v1
kind: StorageVersionMigration
metadata:
  name: migrate-<resource>-<yyyymmdd>
spec:
  resource:
    group: example.com   # "" for core resources
    resource: widgets    # plural name
```

Then wait for the terminal condition instead of polling by eye:

```sh
kubectl wait --for=condition=Succeeded \
  storageversionmigration.storagemigration.k8s.io/migrate-<resource>-<yyyymmdd> \
  --timeout=30m
```

- `status.resourceVersion` is populated when the controller first
  observes the object; it records the resource version the sweep
  started from. Record it in the change notes -- it is the evidence
  boundary for "everything stored before this point was rewritten".
- `Running` for a long time on a large resource is normal; `Failed`
  is not. On `Failed`, read `status.conditions[].message` before
  retrying: the common causes are non-integer resource versions
  (aggregated API), RBAC gaps for the controller, and the target
  resource being deleted mid-sweep. Fix the cause, delete the
  failed object, and create a fresh one; do not leave a `Failed`
  object in place as documentation.
- Objects created during the sweep are stored at the current
  storage version / key by the normal write path; no second pass is
  needed for them.

## Verification after Succeeded

- CRD upgrade: confirm no stored objects remain at the old version
  before removing it from `spec.versions`. Only after a `Succeeded`
  migration (and a client audit) may the old version be dropped;
  dropping it first strands stored objects that can no longer be
  converted.
- KMS rotation: the old key may be removed from
  `EncryptionConfiguration` only after every resource that was
  encrypted under it has a `Succeeded` migration. Removing the key
  while records still reference it makes those records unreadable.
  Keep a checklist of migrated resources in the rotation change;
  "the migration ran" for one resource says nothing about others.
- Spot-check one known object with `kubectl get <resource> <name>
  -o yaml` and confirm it round-trips at the new version.

## Cleanup and downgrade hygiene

- Delete `StorageVersionMigration` objects after verification; they
  are one-shot triggers, not standing configuration. Leftover
  objects confuse the next operator about whether a migration is
  pending.
- Keep `StorageVersionMigrator=true` through upgrades. Before any
  downgrade that disables the gate, delete all remaining
  `StorageVersionMigration` objects first -- objects of an unserved
  API become undeletable clutter and can block namespace/cluster
  teardown.
- Automation (GitOps, operators, scripts) that creates these
  objects MUST also wait on `condition=Succeeded` with a timeout
  and surface `Failed` as an error. Fire-and-forget creation is
  forbidden: both use cases (version retirement, key removal) are
  unsafe until the sweep is known complete.

Refs #27192, #21513, #18437, #20785.
