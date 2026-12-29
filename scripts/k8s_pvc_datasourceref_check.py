#!/usr/bin/env python3
"""Kubernetes PVC dataSourceRef admission checks (#27132).

A PersistentVolumeClaim ``spec.dataSourceRef`` names a volume
populator source. Two admission rules keep that safe:

* Custom populators must have a registered handler for their
  (apiGroup, kind); an unregistered kind would leave the PVC pending
  forever (or be claimed by whoever registers later). Native kinds
  (VolumeSnapshot, PersistentVolumeClaim) need no handler.
* A cross-namespace dataSourceRef must be paired with a
  ReferenceGrant *in the source namespace* allowing PVCs from the
  claim's namespace to reference that kind (and name, when the grant
  restricts names). Same-namespace references need no grant.
"""

import sys

# (apiGroup, kind) pairs handled natively by Kubernetes/external
# snapshotter; no custom populator registration required.
NATIVE_SOURCES = frozenset(
    {
        ("snapshot.storage.k8s.io", "VolumeSnapshot"),
        ("", "PersistentVolumeClaim"),
    }
)


def _meta(obj):
    meta = obj.get("metadata") or {}
    return meta.get("name", "?"), meta.get("namespace", "default")


def _grant_allows(grant, pvc_namespace, group, kind, name):
    """True if a ReferenceGrant permits this cross-namespace ref."""
    spec = grant.get("spec") or {}
    from_ok = any(
        f.get("group", "") == ""
        and f.get("kind") == "PersistentVolumeClaim"
        and f.get("namespace") == pvc_namespace
        for f in spec.get("from") or []
    )
    if not from_ok:
        return False
    for to in spec.get("to") or []:
        if to.get("group", "") != group or to.get("kind") != kind:
            continue
        if to.get("name") is not None and to["name"] != name:
            continue
        return True
    return False


def check_pvc(pvc, grants, registered_populators=frozenset()):
    """Admission errors for one PVC manifest."""
    errors = []
    name, namespace = _meta(pvc)
    spec = pvc.get("spec") or {}
    ref = spec.get("dataSourceRef")
    if spec.get("dataSource") and ref:
        errors.append(
            f"PVC {namespace}/{name}: dataSource and dataSourceRef "
            "are mutually exclusive"
        )
    if not ref:
        return errors
    group = ref.get("apiGroup") or ""
    kind = ref.get("kind")
    ref_name = ref.get("name")
    ref_namespace = ref.get("namespace") or namespace
    if not kind or not ref_name:
        errors.append(f"PVC {namespace}/{name}: dataSourceRef requires kind and name")
        return errors
    if (group, kind) not in NATIVE_SOURCES and (
        group,
        kind,
    ) not in registered_populators:
        errors.append(
            f"PVC {namespace}/{name}: no registered volume populator "
            f"handler for {group or 'core'}/{kind}; register the "
            "populator before admitting claims against it"
        )
    if ref_namespace != namespace:
        paired = any(
            _meta(g)[1] == ref_namespace
            and _grant_allows(g, namespace, group, kind, ref_name)
            for g in grants
        )
        if not paired:
            errors.append(
                f"PVC {namespace}/{name}: cross-namespace "
                f"dataSourceRef to {ref_namespace}/{ref_name} "
                f"({group or 'core'}/{kind}) has no ReferenceGrant "
                f"in source namespace {ref_namespace!r} allowing "
                f"PVCs from {namespace!r}"
            )
    return errors


def audit(manifests, registered_populators=frozenset()):
    """Audit a manifest list -> {'namespace/name': errors} for PVCs."""
    grants = [m for m in manifests if m.get("kind") == "ReferenceGrant"]
    findings = {}
    for manifest in manifests:
        if manifest.get("kind") != "PersistentVolumeClaim":
            continue
        errors = check_pvc(manifest, grants, registered_populators)
        if errors:
            name, namespace = _meta(manifest)
            findings[f"{namespace}/{name}"] = errors
    return findings


def _pvc(name, ns, ref):
    return {
        "kind": "PersistentVolumeClaim",
        "metadata": {"name": name, "namespace": ns},
        "spec": {"dataSourceRef": ref},
    }


def _self_check():
    snap = {
        "apiGroup": "snapshot.storage.k8s.io",
        "kind": "VolumeSnapshot",
        "name": "snap-1",
    }
    assert audit([_pvc("a", "app", snap)]) == {}
    cross = dict(snap, namespace="backups")
    assert audit([_pvc("a", "app", cross)])
    grant = {
        "kind": "ReferenceGrant",
        "metadata": {"name": "g", "namespace": "backups"},
        "spec": {
            "from": [
                {"group": "", "kind": "PersistentVolumeClaim", "namespace": "app"}
            ],
            "to": [{"group": "snapshot.storage.k8s.io", "kind": "VolumeSnapshot"}],
        },
    }
    assert audit([_pvc("a", "app", cross), grant]) == {}
    custom = {"apiGroup": "pop.example.com", "kind": "Seed", "name": "s"}
    assert audit([_pvc("a", "app", custom)])
    assert (
        audit(
            [_pvc("a", "app", custom)],
            registered_populators={("pop.example.com", "Seed")},
        )
        == {}
    )
    print("k8s_pvc_datasourceref_check: ok")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
