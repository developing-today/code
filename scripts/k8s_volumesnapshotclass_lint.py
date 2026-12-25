#!/usr/bin/env python3
"""CSI VolumeSnapshotClass lint — issue #25736.

Cluster manifests must have at most one default VolumeSnapshotClass
per CSI driver (annotation snapshot.storage.kubernetes.io/
is-default-class), a valid deletionPolicy, and Retain on
backup/disaster-recovery classes so deleting a VolumeSnapshot cannot
destroy the backup content.
"""

from __future__ import annotations

DEFAULT_ANNOTATION = "snapshot.storage.kubernetes.io/is-default-class"
_BACKUP_MARKERS = ("backup", "disaster", "dr-", "-dr", "restore")


def _is_backup_class(cls: dict) -> bool:
    meta = cls.get("metadata") or {}
    haystacks = [str(meta.get("name", "")).lower()]
    for mapping in (meta.get("labels") or {}, meta.get("annotations") or {}):
        haystacks += [f"{k}={v}".lower() for k, v in mapping.items()]
    return any(marker in h for h in haystacks for marker in _BACKUP_MARKERS)


def lint(classes) -> list[str]:
    errors: list[str] = []
    defaults: dict[str, str] = {}
    names: set[str] = set()
    for cls in classes:
        meta = cls.get("metadata") or {}
        name = meta.get("name")
        if not name:
            errors.append("VolumeSnapshotClass without metadata.name")
            continue
        if name in names:
            errors.append(f"duplicate VolumeSnapshotClass name {name!r}")
        names.add(name)
        driver = cls.get("driver")
        if not driver or not isinstance(driver, str):
            errors.append(f"{name}: missing CSI driver")
            driver = ""
        policy = cls.get("deletionPolicy")
        if policy not in ("Delete", "Retain"):
            errors.append(
                f"{name}: deletionPolicy must be Delete or Retain, got {policy!r}"
            )
        elif _is_backup_class(cls) and policy != "Retain":
            errors.append(f"{name}: backup/DR class must use deletionPolicy: Retain")
        annotations = meta.get("annotations") or {}
        is_default = str(annotations.get(DEFAULT_ANNOTATION, "")).lower()
        if is_default not in ("", "true", "false"):
            errors.append(f"{name}: {DEFAULT_ANNOTATION} must be 'true' or 'false'")
        elif is_default == "true" and driver:
            if driver in defaults:
                errors.append(
                    f"driver {driver}: multiple default VolumeSnapshotClasses "
                    f"({defaults[driver]}, {name})"
                )
            else:
                defaults[driver] = name
    return errors


def _self_check() -> None:
    good = [
        {
            "metadata": {
                "name": "backup-retain",
                "annotations": {DEFAULT_ANNOTATION: "true"},
            },
            "driver": "ebs.csi.aws.com",
            "deletionPolicy": "Retain",
        }
    ]
    assert lint(good) == []
    print("k8s_volumesnapshotclass_lint self-check ok")


if __name__ == "__main__":
    _self_check()
