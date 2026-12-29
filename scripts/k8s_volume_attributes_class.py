#!/usr/bin/env python3
"""VolumeAttributesClass reconciliation check (issue #25270).

Reads PVC spec.volumeAttributesClassName vs
status.currentVolumeAttributesClassName and
status.modifyVolumeStatus.status (Pending / InProgress /
Infeasible). Divergence inside the grace period is normal
modification progress; divergence past it alerts, and Infeasible
is always surfaced distinctly from in-progress states because it
needs operator action, not patience.
"""

VALID_STATUSES = ("Pending", "InProgress", "Infeasible")
DEFAULT_GRACE_SECONDS = 900


def evaluate_pvc(pvc, now_epoch, grace_seconds=DEFAULT_GRACE_SECONDS):
    """Return (state, findings) for one PVC dict.

    state is one of: converged, modifying, diverged, infeasible,
    unknown. findings is a list of human-readable alert strings;
    empty means no alert.
    """
    spec = pvc.get("spec") or {}
    status = pvc.get("status") or {}
    desired = spec.get("volumeAttributesClassName")
    current = status.get("currentVolumeAttributesClassName")
    modify = status.get("modifyVolumeStatus") or {}
    mstatus = modify.get("status")
    name = (pvc.get("metadata") or {}).get("name", "<unnamed>")

    if desired is None and current is None and mstatus is None:
        return "converged", []
    if mstatus is not None and mstatus not in VALID_STATUSES:
        return "unknown", [
            f"{name}: unrecognized modifyVolumeStatus.status "
            f"{mstatus!r} (expected one of {VALID_STATUSES})"
        ]
    if mstatus == "Infeasible":
        target = modify.get("targetVolumeAttributesClassName", desired)
        return "infeasible", [
            f"{name}: volume modification to {target!r} is "
            "Infeasible; operator action required (distinct from "
            "in-progress modification)"
        ]
    if desired == current:
        if mstatus in ("Pending", "InProgress"):
            return "modifying", [
                f"{name}: modifyVolumeStatus {mstatus} but current "
                "class already equals desired; stale status"
            ]
        return "converged", []

    # Desired != current: a modification should be under way.
    if mstatus is None:
        return "diverged", [
            f"{name}: currentVolumeAttributesClassName {current!r} "
            f"diverges from spec {desired!r} with no "
            "modifyVolumeStatus; controller not acting"
        ]
    started = modify.get("startedAtEpoch")
    if started is None:
        return "modifying", []
    age = now_epoch - started
    if age > grace_seconds:
        return "diverged", [
            f"{name}: class divergence ({current!r} -> {desired!r}) "
            f"in {mstatus} for {age:.0f}s, beyond "
            f"{grace_seconds}s grace period"
        ]
    return "modifying", []


def evaluate_all(pvcs, now_epoch, grace_seconds=DEFAULT_GRACE_SECONDS):
    """Aggregate: returns dict state -> [names], plus all findings."""
    by_state = {}
    findings = []
    for pvc in pvcs:
        state, found = evaluate_pvc(pvc, now_epoch, grace_seconds)
        name = (pvc.get("metadata") or {}).get("name", "<unnamed>")
        by_state.setdefault(state, []).append(name)
        findings.extend(found)
    return by_state, findings


def main():
    now = 1_000_000
    fixture = [
        {
            "metadata": {"name": "ok"},
            "spec": {"volumeAttributesClassName": "gold"},
            "status": {"currentVolumeAttributesClassName": "gold"},
        },
        {
            "metadata": {"name": "stuck"},
            "spec": {"volumeAttributesClassName": "gold"},
            "status": {
                "currentVolumeAttributesClassName": "silver",
                "modifyVolumeStatus": {
                    "status": "InProgress",
                    "startedAtEpoch": now - 3600,
                },
            },
        },
        {
            "metadata": {"name": "bad"},
            "spec": {"volumeAttributesClassName": "gold"},
            "status": {
                "currentVolumeAttributesClassName": "silver",
                "modifyVolumeStatus": {"status": "Infeasible"},
            },
        },
    ]
    by_state, findings = evaluate_all(fixture, now)
    assert by_state["converged"] == ["ok"]
    assert by_state["diverged"] == ["stuck"]
    assert by_state["infeasible"] == ["bad"]
    for line in findings:
        print("ALERT", line)
    print(
        "k8s-volume-attributes-class ok: fixture states "
        f"{ {k: len(v) for k, v in sorted(by_state.items())} }"
    )


if __name__ == "__main__":
    main()
