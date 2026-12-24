#!/usr/bin/env python3
"""Kubernetes VolumeAttributesClass reconciliation check (#25270).

When a PVC's spec.volumeAttributesClassName changes, the external
resizer drives modifyVolumeStatus through Pending -> InProgress until
status.currentVolumeAttributesClassName converges, or reports
Infeasible.  Divergence between spec and current with no status, an
Infeasible status, or a Pending/InProgress that outlives its budget
are all alertable: the workload is silently running on the old volume
attributes (e.g. throughput/IOPS class) while believing otherwise.
"""

from __future__ import annotations

import json
import sys

DEFAULT_BUDGET_SECONDS = 1800
VALID_STATUSES = {"Pending", "InProgress", "Infeasible"}


def check_pvc(pvc: dict, *, budget_seconds: int = DEFAULT_BUDGET_SECONDS) -> dict:
    """pvc keys: name, spec_class, current_class,
    modify_status (None|Pending|InProgress|Infeasible),
    diverging_seconds (how long spec != current)."""
    name = pvc.get("name", "<unnamed>")
    spec = pvc.get("spec_class")
    current = pvc.get("current_class")
    status = pvc.get("modify_status")
    age = pvc.get("diverging_seconds") or 0
    alerts: list[dict] = []

    def add(sev, code, msg):
        alerts.append({"severity": sev, "code": code, "pvc": name, "message": msg})

    if status is not None and status not in VALID_STATUSES:
        add(
            "error",
            "unknown-modify-status",
            f"modifyVolumeStatus.status {status!r} is not one of "
            f"{sorted(VALID_STATUSES)}",
        )
    if spec == current:
        if status is not None:
            add(
                "warning",
                "stale-modify-status",
                "spec and current class agree but modifyVolumeStatus "
                f"still reports {status}",
            )
        return {"pvc": name, "converged": True, "alerts": alerts}

    # Diverging: spec != current.
    if status == "Infeasible":
        add(
            "error",
            "modify-infeasible",
            f"volume modification to {spec!r} is Infeasible; current "
            f"class remains {current!r} and needs operator action",
        )
    elif status is None:
        add(
            "error",
            "divergence-without-status",
            f"spec class {spec!r} != current {current!r} with no "
            "modifyVolumeStatus; the resizer is not acting",
        )
    elif age > budget_seconds:
        add(
            "error",
            "modify-over-budget",
            f"modification {status} for {age}s, over the "
            f"{budget_seconds}s budget (spec {spec!r}, current "
            f"{current!r})",
        )
    return {"pvc": name, "converged": False, "alerts": alerts}


def check_all(pvcs: list[dict], **kw) -> list[dict]:
    return [check_pvc(p, **kw) for p in pvcs]


def main(argv: list[str]) -> int:
    pvcs = (
        json.loads(argv[1])
        if len(argv) > 1
        else [
            {
                "name": "data-0",
                "spec_class": "gold",
                "current_class": "gold",
                "modify_status": None,
                "diverging_seconds": 0,
            },
            {
                "name": "data-1",
                "spec_class": "gold",
                "current_class": "silver",
                "modify_status": "InProgress",
                "diverging_seconds": 120,
            },
        ]
    )
    bad = False
    for result in check_all(pvcs):
        for a in result["alerts"]:
            print(f"{a['severity']}: {a['code']}: {a['pvc']}: {a['message']}")
            bad = bad or a["severity"] == "error"
    if not bad:
        print("ok: no divergence alerts")
    return 1 if bad else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
