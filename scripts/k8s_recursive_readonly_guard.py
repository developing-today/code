#!/usr/bin/env python3
"""Guard Kubernetes recursive read-only mounts, KEP-3857 (#26936).

recursiveReadOnly=Enabled only takes effect on a readOnly mount, is
incompatible with subPath/subPathExpr and with Bidirectional mount
propagation, and silently does nothing on runtimes/kernels without
mount_setattr support -- so a rollout checklist must pin the runtime
support evidence, not just the field.  Disabled on a mount the
workload believes is sealed is a finding, not a default.
"""

import sys

SUPPORTED = {"containerd>=1.7", "cri-o>=1.25"}


def audit(spec):
    f = []
    for m in spec.get("volume_mounts", []):
        name = m.get("name", "?")
        rro = m.get("recursive_read_only")
        if rro not in (None, "Enabled", "Disabled", "IfPossible"):
            f.append(
                f"ERROR: mount {name} recursiveReadOnly={rro!r} not Enabled/Disabled/IfPossible"
            )
        if rro == "Enabled" and not m.get("read_only"):
            f.append(
                f"ERROR: mount {name} recursiveReadOnly=Enabled without readOnly=true has no effect"
            )
        if rro == "Enabled" and (m.get("sub_path") or m.get("sub_path_expr")):
            f.append(
                f"ERROR: mount {name} recursiveReadOnly=Enabled is incompatible with subPath/subPathExpr"
            )
        if rro == "Enabled" and m.get("mount_propagation") == "Bidirectional":
            f.append(
                f"ERROR: mount {name} recursiveReadOnly=Enabled with Bidirectional propagation is rejected"
            )
        if m.get("sealed_expected") and rro != "Enabled":
            f.append(
                f"ERROR: mount {name} expected sealed but recursiveReadOnly={rro!r}"
            )
        if rro == "IfPossible" and m.get("sealed_expected"):
            f.append(
                f"WARN: mount {name} IfPossible may silently mount writable-submounts on old runtimes"
            )
    if any(
        m.get("recursive_read_only") == "Enabled" for m in spec.get("volume_mounts", [])
    ):
        if spec.get("runtime") not in SUPPORTED and not spec.get(
            "runtime_support_evidence"
        ):
            f.append(
                "ERROR: recursiveReadOnly=Enabled without runtime support evidence (mount_setattr)"
            )
        if spec.get("kernel_version") and tuple(spec["kernel_version"]) < (5, 12):
            f.append(
                f"ERROR: kernel {spec['kernel_version']} predates mount_setattr (5.12)"
            )
    if not spec.get("volume_mounts"):
        f.append("WARN: no volume mounts audited")
    return f


def _self_check():
    good = {
        "runtime": "containerd>=1.7",
        "kernel_version": [6, 8],
        "volume_mounts": [
            {
                "name": "cfg",
                "read_only": True,
                "recursive_read_only": "Enabled",
                "mount_propagation": "HostToContainer",
                "sealed_expected": True,
            }
        ],
    }
    assert audit(good) == [], audit(good)
    bad = {
        "volume_mounts": [
            {"name": "cfg", "recursive_read_only": "Enabled", "sub_path": "x"}
        ]
    }
    assert len(audit(bad)) >= 3, audit(bad)
    print("k8s_recursive_readonly_guard self-check ok")


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        _self_check()
    else:
        print(__doc__)
